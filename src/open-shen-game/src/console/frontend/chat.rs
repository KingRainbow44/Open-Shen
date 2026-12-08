//! The chat frontend: lines a player sends the server contact, answered as lines from it.

use open_shen_ecs::prelude::{Component, Entity, PlayerIndex, Resource, World};
use open_shen_feature_social::chat::contact::{self, ContactMessage, ContactProfile};
use open_shen_proto::game::LanguageType;
use open_shen_resources::Lang;
use open_shen_transport::admin::Caller;
use open_shen_types::{AvatarId, Uid};
use tokio::sync::mpsc::{self, error::TrySendError};
use tracing::debug;

use crate::config::ConsoleConfig;
use crate::console::handle::{Console, LineCall};
use crate::console::{Executed, TargetChange};
use crate::login::LoginEpoch;
use crate::login::language::ClientLanguage;
use crate::runtime::{RuntimeEnv, defer};

const MESSAGE_CHARS: usize = 500;
const MAX_MESSAGES: usize = 10;
const TRUNCATED: &str = "\n... (truncated)";
/// Lines one player may have waiting behind the one their worker runs.
const QUEUED_LINES: usize = 4;
const BUSY: &str = "busy: wait for the last answer";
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

/// One player's remembered `target`, kept by that player's chat worker.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct TargetMemory(Option<Uid>);

impl TargetMemory {
    pub(crate) fn get(self) -> Option<Uid> {
        self.0
    }

    pub(crate) fn apply(&mut self, change: TargetChange) {
        match change {
            TargetChange::Keep => {}
            TargetChange::Set(uid) => self.0 = Some(uid),
            TargetChange::Clear => self.0 = None,
        }
    }
}

pub(crate) fn contact_profile(config: &ConsoleConfig) -> ContactProfile {
    ContactProfile {
        nickname: config.contact_name.clone(),
        signature: SIGNATURE.to_owned(),
        head_avatar_id: AvatarId(config.contact_avatar_id),
        name_card_id: config.contact_name_card_id,
    }
}

/// `NONE` and values the schema does not name have no text map.
pub(crate) fn text_map(language: LanguageType) -> Option<Lang> {
    let lang = match language {
        LanguageType::EN => Lang::En,
        LanguageType::SC => Lang::Chs,
        LanguageType::TC => Lang::Cht,
        LanguageType::FR => Lang::Fr,
        LanguageType::DE => Lang::De,
        LanguageType::ES => Lang::Es,
        LanguageType::PT => Lang::Pt,
        LanguageType::RU => Lang::Ru,
        LanguageType::JP => Lang::Jp,
        LanguageType::KR => Lang::Kr,
        LanguageType::TH => Lang::Th,
        LanguageType::VN => Lang::Vi,
        LanguageType::ID => Lang::Id,
        LanguageType::TR => Lang::Tr,
        LanguageType::IT => Lang::It,
        _ => return None,
    };
    Some(lang)
}

/// Output lines joined by `\n` into messages of at most `MESSAGE_CHARS` characters.
pub(crate) fn split_reply(lines: &[String]) -> Vec<String> {
    let mut messages = Vec::new();
    let mut open: Option<(String, usize)> = None;
    for piece in lines.iter().flat_map(|line| cut(line)) {
        let chars = piece.chars().count();
        match &mut open {
            Some((message, used)) if *used + 1 + chars <= MESSAGE_CHARS => {
                message.push('\n');
                message.push_str(piece);
                *used += 1 + chars;
            }
            _ => {
                if let Some((full, _)) = open.replace((piece.to_owned(), chars)) {
                    messages.push(full);
                }
            }
        }
    }

    messages.extend(open.map(|(message, _)| message));

    if messages.len() > MAX_MESSAGES {
        messages.truncate(MAX_MESSAGES);
        let last = messages.last_mut().expect("MAX_MESSAGES is not zero");
        let keep = MESSAGE_CHARS - TRUNCATED.chars().count();
        if let Some((at, _)) = last.char_indices().nth(keep) {
            last.truncate(at);
        }

        last.push_str(TRUNCATED);
    }

    messages
}

/// A line in pieces of at most `MESSAGE_CHARS` characters, an empty line being one empty piece.
fn cut(line: &str) -> Vec<&str> {
    let mut pieces = Vec::new();
    let mut rest = line;
    loop {
        let end = rest
            .char_indices()
            .nth(MESSAGE_CHARS)
            .map_or(rest.len(), |(at, _)| at);
        let (piece, tail) = rest.split_at(end);
        pieces.push(piece);
        if tail.is_empty() {
            return pieces;
        }

        rest = tail;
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
        let executed = match env.console.get() {
            Some(console) => run_line(&console, uid, epoch, &line, target.get()).await,
            None => Some(Executed {
                lines: vec!["error: the game is not serving".to_owned()],
                target: TargetChange::Keep,
            }),
        };

        let Some(executed) = executed else {
            debug!("chat command from {uid}, whose login ended, dropped");
            continue;
        };

        target.apply(executed.target);
        answer(&env, uid, epoch, split_reply(&executed.lines)).await;
    }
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
    remembered: Option<Uid>,
) -> Option<Executed> {
    let online = console.env.login.locator.get(uid);
    let online = online.filter(|online| online.epoch == epoch)?;
    let names = console.env.data.names();
    let lang = line
        .language
        .and_then(text_map)
        .filter(|lang| names.has(*lang));
    let call = LineCall {
        caller: Caller::Player(uid),
        permissions: &online.permissions,
        remembered,
        lang,
        line: &line.text,
    };

    Some(console.execute(call).await)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use open_shen_ecs::prelude::{Outbox, SignalQueue, WallClock, spawn_player};
    use open_shen_feature_social::chat::contact::ContactChat;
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
    fn long_output_is_split_into_500_character_messages() {
        let wide = "é".repeat(300);
        let long = "x".repeat(1200);

        let short = split_reply(&lines(&["give 202 1", "", "tp 1 2 3"]));
        let wide = split_reply(&[wide.clone(), wide.clone()]);
        let long = split_reply(&[long]);

        assert_eq!(short, ["give 202 1\n\ntp 1 2 3"]);
        assert_eq!(wide, ["é".repeat(300), "é".repeat(300)]);
        let sizes: Vec<_> = long.iter().map(|message| message.chars().count()).collect();
        assert_eq!(sizes, [500, 500, 200]);
    }

    #[test]
    fn output_past_ten_messages_is_truncated() {
        let full = vec!["y".repeat(500); 11];

        let messages = split_reply(&full);

        assert_eq!(messages.len(), 10);
        assert_eq!(messages[8], "y".repeat(500));
        let last = &messages[9];
        assert!(last.ends_with("\n... (truncated)"), "{last}");
        assert_eq!(last.chars().count(), 500);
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
    fn a_target_is_remembered_until_target_off() {
        let mut memory = TargetMemory::default();

        memory.apply(TargetChange::Set(Uid(100_000_002)));
        memory.apply(TargetChange::Keep);
        let kept = memory.get();
        memory.apply(TargetChange::Clear);

        assert_eq!(kept, Some(Uid(100_000_002)));
        assert_eq!(memory.get(), None);
    }

    #[test]
    fn every_client_language_reads_its_own_text_map() {
        let expected = [
            (LanguageType::EN, Lang::En),
            (LanguageType::SC, Lang::Chs),
            (LanguageType::TC, Lang::Cht),
            (LanguageType::FR, Lang::Fr),
            (LanguageType::DE, Lang::De),
            (LanguageType::ES, Lang::Es),
            (LanguageType::PT, Lang::Pt),
            (LanguageType::RU, Lang::Ru),
            (LanguageType::JP, Lang::Jp),
            (LanguageType::KR, Lang::Kr),
            (LanguageType::TH, Lang::Th),
            (LanguageType::VN, Lang::Vi),
            (LanguageType::ID, Lang::Id),
            (LanguageType::TR, Lang::Tr),
            (LanguageType::IT, Lang::It),
        ];
        for (language, lang) in expected {
            assert_eq!(text_map(language), Some(lang), "{language:?}");
        }

        assert_eq!(text_map(LanguageType::NONE), None);
        assert_eq!(text_map(LanguageType(99)), None);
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
        online(&env, 1, "command.give");
        let console = Console::new(env, Lang::En, Duration::from_secs(10));
        let login = epoch(1);

        let help = run_line(&console, UID, login, &typed("help"), None).await;
        let others = typed("give 202 5 @100000002");
        let others = run_line(&console, UID, login, &others, None).await;
        let spawn = typed("spawn gadget 70210101");
        let spawn = run_line(&console, UID, login, &spawn, None).await;

        let (help, others, spawn) = (help.unwrap(), others.unwrap(), spawn.unwrap());
        assert!(help.lines.iter().any(|line| line.starts_with("give")));
        assert!(!help.lines.iter().any(|line| line.starts_with("spawn")));
        assert!(
            others.lines[0].contains("command.give.others"),
            "{others:?}"
        );
        assert!(spawn.lines[0].contains("command.spawn"));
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
                on_contact_message(cx.world, message("target 100000002"));
                on_contact_message(cx.world, message("give 202 1"));
            })
            .await
            .unwrap();

        let answers = answers(&world, 2).await;
        assert_eq!(answers[0], "target set to 100000002");
        assert!(answers[1].contains("command.give.others"), "{answers:?}");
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
                on_contact_message(cx.world, message("target 100000002"));
            })
            .await
            .unwrap();

        assert_eq!(answers(&world, 1).await, ["target set to 100000002"]);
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
                on_contact_message(cx.world, message("target 100000002"));
            })
            .await
            .unwrap();
        answers(&world, 1).await;

        online(&env, 2, "command.give");
        world
            .run(|cx| {
                let player = cx.world.resource::<PlayerIndex>().get(UID).unwrap();
                on_login(cx.world, player);
                on_contact_message(cx.world, message("target 100000003"));
            })
            .await
            .unwrap();

        assert_eq!(answers(&world, 2).await[1], "target set to 100000003");
    }
}
