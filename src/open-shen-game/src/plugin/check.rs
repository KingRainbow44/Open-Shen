//! Checks answered by plugins: world checks by their world instances, `command.run` by the service.

use std::sync::Arc;
use std::time::Duration;

use open_shen_command_dispatch::{Attempt, BoxFuture, Ran};
use open_shen_commands::Status;
use open_shen_commands::parse::command_name;
use open_shen_ecs::checks::{ChatChannel, Check, Checks, Verdict};
use open_shen_ecs::prelude::World;
use open_shen_i18n::Locale;
use open_shen_plugin_host::wit::events::{
    ChatChannel as WitChannel, ChatLine as WitLine, Check as WitCheck, CheckKind, CommandAttempt,
    CommandResult, Event, EventKind, GachaRequest, Replacement, SceneEnterRequest,
    Verdict as WitVerdict,
};
use open_shen_plugin_host::wit::types::CommandStatus;
use open_shen_transport::admin::{AdminError, Caller};
use open_shen_types::Uid;
use tokio::sync::oneshot;

use super::bridge::wit_vec;
use super::reads::MESSAGE_CHARS;
use super::world::call;
use super::{GamePlugins, PluginWorld};
use crate::commands::server::plugin::NAME;

/// Past this a service instance's verdict on a command counts as lost, and the line runs.
const COMMAND_CHECK_WAIT: Duration = Duration::from_secs(1);

pub(super) fn install(world: &mut World) {
    world.insert_resource(Checks { ask });
}

/// Asks each answering world instance, highest priority first, until one denies.
fn ask(world: &mut World, check: &Check) -> Verdict {
    let Some(plugins) = world.get_resource::<PluginWorld>() else {
        return Verdict::Allow;
    };
    let plugins = Arc::clone(plugins.plugins());
    let checkers = plugins.checkers(kind_of(check));
    if checkers.is_empty() {
        return Verdict::Allow;
    }

    let mut asked = wit_check(check);
    let mut replaced = false;
    for plugin in checkers {
        // A trap, a timeout or a plugin already mid-call allows.
        let verdict = call(world, plugin, |instance| instance.on_check(&asked));
        match verdict {
            Some(WitVerdict::Deny(reason)) => {
                tell_refused(world, uid_of(check), &reason);
                return Verdict::Deny(reason);
            }
            Some(WitVerdict::Replace(Replacement::Text(text))) => {
                if let WitCheck::ChatSend(line) = &mut asked {
                    line.text = text;
                    replaced = true;
                }
            }
            Some(WitVerdict::Allow | WitVerdict::Replace(_)) | None => {}
        }
    }

    match asked {
        WitCheck::ChatSend(line) if replaced => Verdict::Replace(line.text),
        _ => Verdict::Allow,
    }
}

fn kind_of(check: &Check) -> CheckKind {
    match check {
        Check::SceneEnter(_) => CheckKind::SceneEnter,
        Check::ChatSend(_) => CheckKind::ChatSend,
        Check::GachaPull(_) => CheckKind::GachaPull,
    }
}

fn uid_of(check: &Check) -> Uid {
    match check {
        Check::SceneEnter(enter) => enter.uid,
        Check::ChatSend(line) => line.uid,
        Check::GachaPull(pull) => pull.uid,
    }
}

pub(super) fn wit_check(check: &Check) -> WitCheck {
    match check {
        Check::SceneEnter(enter) => WitCheck::SceneEnter(SceneEnterRequest {
            uid: enter.uid.0,
            from_scene: enter.from.0,
            to_scene: enter.to.0,
            pos: wit_vec(enter.pos),
            reason: enter.reason,
        }),
        Check::ChatSend(line) => WitCheck::ChatSend(WitLine {
            uid: line.uid.0,
            channel: match line.channel {
                ChatChannel::Private(to) => WitChannel::Private(to.0),
                ChatChannel::World => WitChannel::World,
            },
            text: line.text.clone(),
        }),
        Check::GachaPull(pull) => WitCheck::GachaPull(GachaRequest {
            uid: pull.uid.0,
            schedule_id: pull.schedule_id,
            gacha_type: pull.gacha_type,
            times: pull.times,
        }),
    }
}

/// The refusal as a line from the server contact, in the player's language.
#[cfg(feature = "feature-social")]
fn tell_refused(world: &mut World, uid: Uid, reason: &str) {
    use open_shen_ecs::prelude::PlayerIndex;
    use open_shen_feature_social::chat::contact;

    use crate::login::language::{ClientLanguage, text_map};

    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    let locale = world
        .get::<ClientLanguage>(player)
        .and_then(|language| text_map(language.0))
        .map(Locale::from)
        .unwrap_or_default();

    contact::reply(world, player, &refused(locale, reason));
}

#[cfg(not(feature = "feature-social"))]
fn tell_refused(_: &mut World, _: Uid, _: &str) {}

fn refused(locale: Locale, reason: &str) -> String {
    let reason: String = reason.chars().take(MESSAGE_CHARS).collect();

    locale.format("plugin-refused", &[("reason", reason.into())])
}

/// Asks the `command.run` checkers before `call` but for `plugin`, then raises `command.executed`.
pub(crate) fn admit(
    plugins: Arc<GamePlugins>,
    locale: Locale,
    attempt: Attempt,
    call: BoxFuture<Ran>,
) -> BoxFuture<Ran> {
    Box::pin(async move {
        let asked = CommandAttempt {
            caller: match attempt.caller {
                Caller::Player(uid) => Some(uid.0),
                Caller::Console { .. } | Caller::Token(_) | Caller::Plugin(_) => None,
            },
            target: attempt.target.map(|uid| uid.0),
            line: attempt.line,
        };
        let plugin_admin =
            command_name(&asked.line).is_some_and(|name| name.eq_ignore_ascii_case(NAME));
        if !plugin_admin && let Some(reason) = refused_command(&plugins, &asked).await {
            return Err(AdminError::BadArgument(refused(locale, &reason)));
        }

        let ran = call.await;
        plugins.raise(EventKind::CommandExecuted, || {
            Event::CommandExecuted(CommandResult {
                caller: asked.caller,
                target: asked.target,
                line: asked.line,
                status: status_of(&ran),
            })
        });

        ran
    })
}

/// The first denial, asking each answering service instance in turn.
async fn refused_command(plugins: &GamePlugins, attempt: &CommandAttempt) -> Option<String> {
    let checkers = plugins.checkers(CheckKind::CommandRun);
    for plugin in checkers {
        let id = plugins.host.plugins()[plugin].id();
        let Some(service) = plugins.host.service(id) else {
            continue;
        };

        let (answer, verdict) = oneshot::channel();
        let check = WitCheck::CommandRun(attempt.clone());
        let posted = service.run(move |instance| {
            let _ = answer.send(instance.on_check(&check));
        });
        if posted.is_err() {
            continue;
        }

        // A lost or late verdict allows, as a trap does.
        if let Ok(Ok(WitVerdict::Deny(reason))) =
            tokio::time::timeout(COMMAND_CHECK_WAIT, verdict).await
        {
            return Some(reason);
        }
    }

    None
}

fn status_of(ran: &Ran) -> CommandStatus {
    match ran {
        Ok(reply) => match reply.status {
            Status::Success => CommandStatus::Success,
            Status::Info => CommandStatus::Info,
            Status::Warning => CommandStatus::Warning,
            Status::Error => CommandStatus::Error,
        },
        Err(_) => CommandStatus::Error,
    }
}

#[cfg(test)]
mod tests {
    use open_shen_commands::Reply;
    use open_shen_ecs::checks::{self, ChatLine, GachaPull, SceneEnter};
    use open_shen_ecs::prelude::spawn_player;
    use open_shen_types::{SceneId, Vec3};

    use super::*;
    use crate::plugin::testing::{CHECKS, Fixtures, GREETER, NOTHING, world};

    const UID: Uid = Uid(10_001);

    fn chat(text: &str) -> Check {
        let channel = ChatChannel::World;
        Check::ChatSend(ChatLine { uid: UID, channel, text: text.to_owned() })
    }

    /// Plugins `filters` as `(id, config, priority)`, all `chat_filter`, in a world of their own.
    fn filtered(test: &str, filters: &[(&str, &str, i32)]) -> World {
        let fixtures =
            filters
                .iter()
                .fold(Fixtures::new(test), |fixtures, &(id, config, priority)| {
                    fixtures
                        .add(id, "chat_filter", CHECKS, priority)
                        .configured(id, config)
                });
        let (mut world, _) = world(&fixtures.load(), NOTHING);
        spawn_player(&mut world, UID).unwrap();

        world
    }

    fn created(world: &mut World, plugin: usize) -> bool {
        world.resource_mut::<PluginWorld>().is_created(plugin)
    }

    #[test]
    fn the_first_deny_stops_the_chain() {
        let mut world = filtered(
            "deny-stops",
            &[("first", "deny spoiler", 5), ("last", "", 1)],
        );

        let verdict = checks::ask(&mut world, &chat("a spoiler"));

        assert_eq!(verdict, Verdict::Deny("spoiler is not allowed".to_owned()));
        assert!(created(&mut world, 0));
        assert!(!created(&mut world, 1));
    }

    #[test]
    fn a_replaced_line_is_what_the_next_plugin_is_asked() {
        let filters = [
            ("stars", "replace spoiler ***", 5),
            ("hidden", "replace *** [hidden]", 1),
        ];
        let mut world = filtered("replace-carries", &filters);

        let verdict = checks::ask(&mut world, &chat("a spoiler"));

        assert_eq!(verdict, Verdict::Replace("a [hidden]".to_owned()));
    }

    #[test]
    fn a_trapping_or_spinning_plugin_allows_and_the_next_is_still_asked() {
        let filters = [
            ("panics", "panic spoiler", 5),
            ("spins", "spin spoiler", 3),
            ("last", "replace spoiler ok", 1),
        ];
        let mut world = filtered("trap-allows", &filters);

        let verdict = checks::ask(&mut world, &chat("spoiler"));

        assert_eq!(verdict, Verdict::Replace("ok".to_owned()));
        assert!(created(&mut world, 1));
    }

    #[test]
    fn a_plugin_that_subscribed_to_no_check_is_never_asked() {
        let fixtures = Fixtures::new("unsubscribed")
            .add("greeter", "greeter", GREETER, 9)
            .add("filter", "chat_filter", CHECKS, 1)
            .configured("filter", "deny gacha");
        let (mut world, _) = world(&fixtures.load(), NOTHING);
        let pull = GachaPull {
            uid: UID,
            schedule_id: 1,
            gacha_type: 301,
            times: 1,
        };

        let verdict = checks::ask(&mut world, &Check::GachaPull(pull));

        assert_eq!(verdict, Verdict::Deny("gacha is not allowed".to_owned()));
        assert!(!created(&mut world, 0));
    }

    #[test]
    fn a_scene_entry_is_asked_with_its_destination() {
        let mut world = filtered("scene-enter", &[("filter", "deny scene 1001", 0)]);
        let enter = |to| SceneEnter {
            uid: UID,
            from: SceneId(3),
            to,
            pos: Vec3::ZERO,
            reason: 0,
        };

        let dungeon = checks::ask(&mut world, &Check::SceneEnter(enter(SceneId(1001))));
        let world_scene = checks::ask(&mut world, &Check::SceneEnter(enter(SceneId(3))));

        assert_eq!(
            dungeon,
            Verdict::Deny("scene 1001 is not allowed".to_owned())
        );
        assert_eq!(world_scene, Verdict::Allow);
    }

    #[cfg(feature = "feature-social")]
    #[test]
    fn a_denied_player_hears_why_from_the_contact() {
        use open_shen_ecs::prelude::{Outbox, Recipient};
        use open_shen_proto::Packet;
        use open_shen_proto::game::chat_info::Content;

        let mut world = filtered("deny-told", &[("filter", "deny spoiler", 0)]);

        checks::ask(&mut world, &chat("spoiler"));

        let told: Vec<String> = world
            .resource_mut::<Outbox>()
            .take()
            .into_iter()
            .filter(|outbound| outbound.to == Recipient::Player(UID))
            .filter_map(|outbound| match outbound.packet {
                Packet::PrivateChatNotify(notify) => notify.chat_info?.content,
                _ => None,
            })
            .filter_map(|content| match content {
                Content::Text(text) => Some(text),
                _ => None,
            })
            .collect();
        assert_eq!(
            told,
            ["A server plugin refused this: spoiler is not allowed"]
        );
    }

    #[test]
    fn a_long_reason_is_cut_like_a_system_message() {
        let reason = "x".repeat(MESSAGE_CHARS + 1);

        let told = refused(Locale::EnUs, &reason);

        assert!(told.contains(&reason[..MESSAGE_CHARS]));
        assert!(!told.contains(&reason));
    }

    fn attempt(line: &str) -> Attempt {
        Attempt {
            caller: Caller::Player(UID),
            target: None,
            line: line.to_owned(),
            language: None,
        }
    }

    /// The line's answer, and whether its call ran.
    async fn admitted(plugins: &Arc<GamePlugins>, line: &str) -> (Ran, bool) {
        let ran = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let marked = Arc::clone(&ran);
        let call: BoxFuture<Ran> = Box::pin(async move {
            marked.store(true, std::sync::atomic::Ordering::Release);
            Ok(Reply::success("done"))
        });

        let answer = admit(Arc::clone(plugins), Locale::EnUs, attempt(line), call).await;

        (answer, ran.load(std::sync::atomic::Ordering::Acquire))
    }

    #[tokio::test]
    async fn a_denied_command_never_runs_and_answers_the_reason() {
        let fixtures = Fixtures::new("command-run")
            .add("filter", "chat_filter", CHECKS, 0)
            .configured("filter", "deny kill");
        let plugins = fixtures.load();

        let (refused, refused_ran) = admitted(&plugins, "kill all").await;
        let (allowed, allowed_ran) = admitted(&plugins, "give 202 10").await;

        let reason = "A server plugin refused this: kill is not allowed".to_owned();
        assert_eq!(refused, Err(AdminError::BadArgument(reason)));
        assert!(!refused_ran);
        assert_eq!(allowed, Ok(Reply::success("done")));
        assert!(allowed_ran);
    }

    #[tokio::test]
    async fn no_plugin_can_refuse_the_plugin_command() {
        let fixtures = Fixtures::new("command-run-plugin")
            .add("filter", "chat_filter", CHECKS, 0)
            .configured("filter", "deny filter");
        let plugins = fixtures.load();

        for line in ["plugin disable filter", "/PLUGIN reload filter"] {
            let (answer, ran) = admitted(&plugins, line).await;

            assert_eq!(answer, Ok(Reply::success("done")), "{line}");
            assert!(ran, "{line}");
        }
        let (_, ran) = admitted(&plugins, "give filter").await;
        assert!(!ran);
    }

    #[tokio::test(start_paused = true)]
    async fn a_verdict_later_than_its_wait_allows_the_command() {
        let fixtures = Fixtures::new("check-late")
            .add("filter", "chat_filter", CHECKS, 0)
            .configured("filter", "deny kill");
        let plugins = fixtures.load();
        let (release, held) = std::sync::mpsc::channel::<()>();
        let id = plugins.host.plugins()[0].id().clone();
        let service = plugins.host.service(&id).unwrap();
        let blocker = move |_: &mut _| {
            let _ = held.recv();
        };
        service.run(blocker).unwrap();

        let (answer, ran) = admitted(&plugins, "kill all").await;
        release.send(()).unwrap();

        assert_eq!(answer, Ok(Reply::success("done")));
        assert!(ran);
    }
}
