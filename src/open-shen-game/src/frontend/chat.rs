//! The chat frontend: lines a player sends the server contact, answered as lines from it.

use open_shen_command_dispatch::{Line, Remembers};
use open_shen_commands::{HelpLayout, PlayerSpec, Text, render};
use open_shen_ecs::prelude::{Component, Entity, PlayerIndex, Resource, World};
use open_shen_feature_social::chat::contact::{self, ContactMessage, ContactProfile};
use open_shen_proto::game::LanguageType;
use open_shen_resources::Lang;
use open_shen_transport::admin::Caller;
use open_shen_types::{AvatarId, Uid};
use tokio::sync::mpsc::{self, error::TrySendError};
use tracing::debug;

use crate::commands::Executed;
use crate::commands::line::{Console, TargetMemory, not_serving};
use crate::config::ConsoleConfig;
use crate::login::LoginEpoch;
use crate::login::language::{ClientLanguage, text_map};
use crate::runtime::{RuntimeEnv, defer};

/// Lines one player may have waiting behind the one their worker runs.
const QUEUED_LINES: usize = 4;
const BUSY: &str = "Too many lines are waiting for an answer. Wait for an answer, then send this \
                    line again.";
const SIGNATURE: &str = "Type help";

/// Chat frontend switch, `[game.console] chat`, that drops every `ContactMessage` when off.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ChatFrontend {
    pub enabled: bool,
}

/// The way to the player's chat worker, which ends once this is gone: logout or a new login.
#[derive(Component)]
struct ContactLines(mpsc::Sender<ChatLine>);

#[derive(Debug)]
struct ChatLine {
    text: String,
    language: Option<LanguageType>,
}

pub(crate) fn contact_profile(config: &ConsoleConfig) -> ContactProfile {
    ContactProfile {
        nickname: config.contact_name.clone(),
        signature: SIGNATURE.to_owned(),
        head_avatar_id: AvatarId(config.contact_avatar_id),
        name_card_id: config.contact_name_card_id,
    }
}

/// Queues the line for the player's worker, starting one for a first line or a dead worker.
pub(crate) fn on_contact_message(world: &mut World, message: ContactMessage) {
    let uid = message.uid;
    let enabled = world
        .get_resource::<ChatFrontend>()
        .is_some_and(|chat| chat.enabled);
    if !enabled {
        debug!("chat command from {uid} ignored, [game.console] chat is off");
        return;
    }

    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };

    let language = world
        .get::<ClientLanguage>(player)
        .map(|language| language.0);
    let line = ChatLine { text: message.text, language };
    let line = match world.get::<ContactLines>(player) {
        Some(ContactLines(lines)) => match lines.try_send(line) {
            Ok(()) => return,
            Err(TrySendError::Full(_)) => return contact::reply(world, player, BUSY),
            Err(TrySendError::Closed(line)) => line,
        },
        None => line,
    };

    start_worker(world, player, uid, line);
}

/// Drops the player's chat worker on any login, a rebind included, so the next line starts fresh.
pub(crate) fn on_login(world: &mut World, player: Entity) {
    world.entity_mut(player).remove::<ContactLines>();
}

fn start_worker(world: &mut World, player: Entity, uid: Uid, first: ChatLine) {
    let (lines, queued) = mpsc::channel(QUEUED_LINES);
    lines
        .try_send(first)
        .expect("a new channel has room for its first line");
    world.entity_mut(player).insert(ContactLines(lines));

    defer(world, move |cx| {
        let env = cx.env();
        let Some(online) = env.login.locator.get(uid) else {
            return;
        };

        let serve = serve_lines(env.clone(), uid, online.epoch, queued);
        env.audits.spawn(serve);
    });
}

/// One line at a time, so a `target` reaches the next line and answers keep line order.
async fn serve_lines(
    env: RuntimeEnv,
    uid: Uid,
    epoch: LoginEpoch,
    mut lines: mpsc::Receiver<ChatLine>,
) {
    let mut target = TargetMemory::default();
    while let Some(line) = lines.recv().await {
        let remembered = target.get();
        let executed = match env.console.get() {
            Some(console) => run_line(&console, uid, epoch, &line, remembered).await,
            None => Some(not_serving()),
        };

        let Some(executed) = executed else {
            debug!("chat command from {uid}, whose login ended, dropped");
            continue;
        };

        target.apply(executed.target);

        let locale = crate::frontend::gm_talk::locale(&env, line.language);
        let ending = remembered.filter(|_| executed.remembered).map(aimed_at);
        let messages = match ending {
            Some(ending) => render::unity_rich_ending(&executed.reply, &ending, locale),
            None => render::unity_rich(&executed.reply, locale),
        };
        answer(&env, uid, epoch, messages).await;
    }
}

/// `Commands aim at @100000002.`, ending a reply that used the remembered target.
fn aimed_at(target: PlayerSpec) -> Text {
    Text::new()
        .muted("Commands aim at ")
        .player(target)
        .muted(".")
}

/// On the player's world now, which may not be the one the line came from.
async fn answer(env: &RuntimeEnv, uid: Uid, epoch: LoginEpoch, messages: Vec<String>) {
    let online = env.login.locator.get(uid);
    let Some(online) = online.filter(|online| online.epoch == epoch) else {
        debug!("chat answer for {uid}, whose login ended, dropped");
        return;
    };

    let sent = online
        .world
        .run(move |cx| {
            let player = cx.world.resource::<PlayerIndex>().get(uid)?;
            for message in &messages {
                contact::reply(cx.world, player, message);
            }
            Some(())
        })
        .await;

    if !matches!(sent, Ok(Some(()))) {
        debug!("chat answer for {uid}, who left the world, dropped");
    }
}

/// Runs one chat line as the player's login `epoch`.
///
/// Permissions are read per line, so a grant counts from the next one.
/// `None` once the login has ended.
async fn run_line(
    console: &Console,
    uid: Uid,
    epoch: LoginEpoch,
    line: &ChatLine,
    remembered: Option<PlayerSpec>,
) -> Option<Executed> {
    let online = console.env.login.locator.get(uid);
    let online = online.filter(|online| online.epoch == epoch)?;
    let lang = line.language.and_then(text_map);
    let line = Line {
        caller: Caller::Player(uid),
        permissions: &online.permissions,
        remembered,
        remembers: Remembers::Target,
        language: lang.map(Lang::suffix),
        help: HelpLayout::Chat,
        text: &line.text,
    };

    Some(console.execute(line).await)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use open_shen_ecs::prelude::{Outbox, SignalQueue, WallClock, spawn_player};
    use open_shen_feature_social::chat::contact::ContactChat;
    use open_shen_i18n::Locale;
    use open_shen_proto::Packet;
    use open_shen_proto::game::chat_info::Content;
    use open_shen_types::{PermissionSet, UnixMillis};

    use super::*;
    use crate::login::OnlineEntry;
    use crate::runtime::testing::{big, empty_registry, env, within};

    const UID: Uid = Uid(100_000_001);

    fn lines(texts: &[&str]) -> Vec<String> {
        texts.iter().map(|text| (*text).to_owned()).collect()
    }

    fn chat_world(enabled: bool) -> (World, Entity) {
        let mut world = World::new();
        world.init_resource::<Outbox>();
        world.init_resource::<SignalQueue>();
        world.insert_resource(WallClock::new(UnixMillis(1_795_003_200_000)));
        world.insert_resource(ChatFrontend { enabled });
        let player = spawn_player(&mut world, UID).unwrap();

        (world, player)
    }

    fn message(text: &str) -> ContactMessage {
        ContactMessage { uid: UID, text: text.to_owned() }
    }

    fn line_text(line: &open_shen_proto::game::ChatInfo) -> &str {
        match &line.content {
            Some(Content::Text(text)) => text,
            _ => "",
        }
    }

    #[test]
    fn the_contact_profile_is_filled_from_config() {
        let config: ConsoleConfig = toml::from_str(
            "contact_name = \"Paimon\"\ncontact_avatar_id = 10000007\ncontact_name_card_id = 210001",
        )
        .unwrap();

        let profile = contact_profile(&config);

        let expected = ContactProfile {
            nickname: "Paimon".to_owned(),
            signature: "Type help".to_owned(),
            head_avatar_id: AvatarId(10_000_007),
            name_card_id: 210_001,
        };

        assert_eq!(profile, expected);
    }

    #[test]
    fn a_contact_message_with_chat_off_is_ignored() {
        let (mut world, player) = chat_world(false);

        on_contact_message(&mut world, message("help"));

        assert!(world.get::<ContactLines>(player).is_none());
        assert!(world.resource_mut::<Outbox>().take().is_empty());
    }

    #[test]
    fn a_first_contact_message_starts_the_worker() {
        let (mut world, player) = chat_world(true);

        on_contact_message(&mut world, message("help"));

        assert!(world.get::<ContactLines>(player).is_some());
    }

    #[test]
    fn a_full_line_queue_answers_busy() {
        let (mut world, player) = chat_world(true);
        let (lines, _queued) = mpsc::channel(1);
        let waiting = ChatLine { text: "help".to_owned(), language: None };
        lines.try_send(waiting).unwrap();
        world.entity_mut(player).insert(ContactLines(lines));

        on_contact_message(&mut world, message("help"));

        let sent = world.resource_mut::<Outbox>().take();
        let [sent] = sent.as_slice() else {
            panic!("one answer expected");
        };

        let Packet::PrivateChatNotify(notify) = &sent.packet else {
            panic!("a chat line expected");
        };

        assert_eq!(line_text(notify.chat_info.as_ref().unwrap()), BUSY);
    }

    const AIMED: &str = "<color=#8A8A8A>Commands aim at </color><color=#2DB89D>@100000002</color>\
                         <color=#8A8A8A>.</color>";

    /// The `target` reply in chat, the sentence green and the target in the player color.
    fn now_aiming(uid: u32) -> String {
        format!(
            "<color=#5DAE3B>Commands now aim at </color><color=#2DB89D>@{uid}</color>\
             <color=#5DAE3B>.</color>"
        )
    }

    fn epoch(epoch: u64) -> LoginEpoch {
        LoginEpoch::new(epoch).unwrap()
    }

    fn online(env: &RuntimeEnv, login: u64, permissions: &str) {
        let entry = OnlineEntry {
            world: env.directory.get_or_start(big(UID.0), env),
            session: None,
            epoch: epoch(login),
            account: open_shen_types::AccountId(1),
            permissions: PermissionSet::parse(permissions).unwrap(),
            created_at: UnixMillis(0),
            account_updated_at: Default::default(),
            operator: None,
        };
        env.login.locator.insert(UID, entry);
    }

    fn typed(text: &str) -> ChatLine {
        ChatLine {
            text: text.to_owned(),
            language: Some(LanguageType::EN),
        }
    }

    #[tokio::test]
    async fn a_chat_line_is_checked_against_the_players_online_permissions() {
        let env = env(empty_registry());
        online(&env, 1, "command.heal");
        let console = Console::new(env, Lang::En, Duration::from_secs(10));
        let login = epoch(1);

        let help = run_line(&console, UID, login, &typed("help"), None).await;
        let others = typed("heal @100000002");
        let others = run_line(&console, UID, login, &others, None).await;
        let kick = typed("kick @s");
        let kick = run_line(&console, UID, login, &kick, None).await;

        let (help, others, kick) = (help.unwrap(), others.unwrap(), kick.unwrap());
        let (help, others, kick) = (help.lines(), others.lines(), kick.lines());
        assert!(help.iter().any(|line| line.starts_with("heal")));
        assert!(!help.iter().any(|line| line.starts_with("kick")));
        assert!(others[0].contains("command.heal.others"), "{others:?}");
        assert!(kick[0].contains("no command called \"kick\""), "{kick:?}");
    }

    #[tokio::test]
    async fn a_line_is_answered_in_the_client_language_even_when_the_pack_has_no_names_in_it() {
        let env = env(empty_registry());
        online(&env, 1, "");
        let console = Console::new(env, Lang::En, Duration::from_secs(10));
        let line = ChatLine {
            text: "kick @s".to_owned(),
            language: Some(LanguageType::DE),
        };

        let kick = run_line(&console, UID, epoch(1), &line, None)
            .await
            .unwrap();
        let german =
            Locale::DeDe.format("commands-error-unknown-command", &[("name", "kick".into())]);

        assert!(kick.lines()[0].contains(&german), "{:?}", kick.lines());
    }

    /// The contact's lines to the player so far, once there are `count`.
    async fn answers(world: &crate::runtime::WorldHandle, count: usize) -> Vec<String> {
        within(async {
            loop {
                let lines = world
                    .run(|cx| {
                        let player = cx.world.resource::<PlayerIndex>().get(UID).unwrap();
                        let chat = cx.world.get::<ContactChat>(player);
                        chat.map(|chat| chat.last(usize::MAX)).unwrap_or_default()
                    })
                    .await
                    .unwrap();
                if lines.len() >= count {
                    return lines
                        .iter()
                        .map(|line| line_text(line).to_owned())
                        .collect();
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await
    }

    #[tokio::test]
    async fn a_players_lines_are_answered_in_order_in_their_world() {
        let env = env(empty_registry());
        online(&env, 1, "command.give");
        let console = Arc::new(Console::new(env.clone(), Lang::En, Duration::from_secs(10)));
        env.console.attach(&console);
        let world = env.login.locator.world_of(UID).unwrap();

        world
            .run(|cx| {
                cx.world.insert_resource(ChatFrontend { enabled: true });
                spawn_player(cx.world, UID).unwrap();
                on_contact_message(cx.world, message("target @100000002"));
                on_contact_message(cx.world, message("give 202 1"));
            })
            .await
            .unwrap();

        let answers = answers(&world, 2).await;
        assert_eq!(answers[0], now_aiming(100_000_002));
        assert!(answers[1].contains("command.give.others"), "{answers:?}");
        assert!(answers[1].ends_with(AIMED), "{answers:?}");
    }

    #[tokio::test]
    async fn a_line_typing_its_own_target_does_not_end_on_the_remembered_one() {
        let env = env(empty_registry());
        online(&env, 1, "command.give");
        let console = Arc::new(Console::new(env.clone(), Lang::En, Duration::from_secs(10)));
        env.console.attach(&console);
        let world = env.login.locator.world_of(UID).unwrap();

        world
            .run(|cx| {
                cx.world.insert_resource(ChatFrontend { enabled: true });
                spawn_player(cx.world, UID).unwrap();
                on_contact_message(cx.world, message("target @100000002"));
                on_contact_message(cx.world, message("give @100000002 202 1"));
            })
            .await
            .unwrap();

        let answers = answers(&world, 2).await;
        assert!(answers[1].contains("command.give.others"), "{answers:?}");
        assert!(!answers[1].contains("Commands aim at"), "{answers:?}");
    }

    #[tokio::test]
    async fn only_a_line_leaving_its_target_out_is_marked_as_using_the_remembered_one() {
        let env = env(empty_registry());
        online(&env, 1, "command.give");
        let console = Console::new(env, Lang::En, Duration::from_secs(10));
        let (login, remembered) = (epoch(1), Some(PlayerSpec::Uid(Uid(100_000_002))));

        let mut ran = Vec::new();
        let lines = [
            "give 202 1",
            "give @100000002 202 1",
            "help",
            "gvie 202 1",
            "heal",
        ];
        for text in lines {
            let executed = run_line(&console, UID, login, &typed(text), remembered).await;
            ran.push(executed.unwrap().remembered);
        }

        assert_eq!(ran, [true, false, false, false, false]);
    }

    #[tokio::test]
    async fn a_dead_worker_is_replaced_by_the_next_line() {
        let env = env(empty_registry());
        online(&env, 1, "command.give");
        let console = Arc::new(Console::new(env.clone(), Lang::En, Duration::from_secs(10)));
        env.console.attach(&console);
        let world = env.login.locator.world_of(UID).unwrap();

        world
            .run(|cx| {
                cx.world.insert_resource(ChatFrontend { enabled: true });
                let player = spawn_player(cx.world, UID).unwrap();
                let (dead, _) = mpsc::channel(QUEUED_LINES);
                cx.world.entity_mut(player).insert(ContactLines(dead));
                on_contact_message(cx.world, message("target @100000002"));
            })
            .await
            .unwrap();

        assert_eq!(answers(&world, 1).await, [now_aiming(100_000_002)]);
    }

    #[tokio::test]
    async fn a_worker_from_an_earlier_login_neither_runs_nor_answers() {
        let env = env(empty_registry());
        online(&env, 2, "command.give");
        let console = Console::new(env.clone(), Lang::En, Duration::from_secs(10));
        let world = env.login.locator.world_of(UID).unwrap();
        world
            .run(|cx| spawn_player(cx.world, UID).unwrap())
            .await
            .unwrap();

        let stale = run_line(&console, UID, epoch(1), &typed("help"), None).await;
        answer(&env, UID, epoch(1), lines(&["stale"])).await;
        answer(&env, UID, epoch(2), lines(&["fresh"])).await;

        assert_eq!(stale, None);
        assert_eq!(answers(&world, 1).await, ["fresh"]);
    }

    #[tokio::test]
    async fn a_rebound_login_gets_a_worker_of_its_own() {
        let env = env(empty_registry());
        online(&env, 1, "command.give");
        let console = Arc::new(Console::new(env.clone(), Lang::En, Duration::from_secs(10)));
        env.console.attach(&console);
        let world = env.login.locator.world_of(UID).unwrap();
        world
            .run(|cx| {
                cx.world.insert_resource(ChatFrontend { enabled: true });
                spawn_player(cx.world, UID).unwrap();
                on_contact_message(cx.world, message("target @100000002"));
            })
            .await
            .unwrap();
        answers(&world, 1).await;

        online(&env, 2, "command.give");
        world
            .run(|cx| {
                let player = cx.world.resource::<PlayerIndex>().get(UID).unwrap();
                on_login(cx.world, player);
                on_contact_message(cx.world, message("target @100000003"));
            })
            .await
            .unwrap();

        assert_eq!(answers(&world, 2).await[1], now_aiming(100_000_003));
    }
}
