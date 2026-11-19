//! The game's admin subjects: ops for its players, raw lines, announcements, the table refresh.

use std::sync::Arc;
use std::time::Duration;

use open_shen_ecs::prelude::{PlayerIndex, Recipient, send};
use open_shen_proto::game::{AnnounceData, ServerAnnounceNotify};
use open_shen_transport::admin::{
    AdminCommandReq, AdminCommandRsp, AdminError, Caller, RunCommandReq, RunCommandRsp,
    ServerAnnounce,
};
use open_shen_transport::catalogue::game;
use open_shen_transport::{BrokerError, Delivery, Request, Service, Subscription};
use open_shen_types::{PermissionSet, Retcode, Uid, UnixMillis};
use tokio::task::JoinHandle;
use tokio::time::MissedTickBehavior;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
use tracing::debug;

use super::exec::exec;
use super::handle::{Console, LineCall};
use crate::runtime::{RuntimeEnv, WorldError};

/// How often the region's command table is fetched from node.
const REFRESH_EVERY: Duration = Duration::from_secs(30);

struct Subjects {
    commands: Service<AdminCommandReq, AdminCommandRsp>,
    runs: Service<RunCommandReq, RunCommandRsp>,
    announces: Subscription<ServerAnnounce>,
}

/// Serves until `stop`, then waits for the requests in flight.
pub(crate) async fn start(
    console: Arc<Console>,
    stop: CancellationToken,
) -> Result<JoinHandle<()>, BrokerError> {
    let broker = &console.env.broker;
    let id = broker.identity().id;
    let commands = broker.route_to(&game::ADMIN_COMMAND, id);
    let runs = broker.route_to(&game::ADMIN_RUN, id);
    let announces = broker.topic(&game::SERVER_ANNOUNCE);
    let subjects = Subjects {
        commands: broker.serve(&commands, Delivery::Fanout).await?,
        runs: broker.serve(&runs, Delivery::Fanout).await?,
        announces: broker.subscribe(&announces, Delivery::Fanout).await?,
    };

    Ok(tokio::spawn(serve(console, subjects, stop)))
}

/// Each request runs on its own: a line on `admin.run` routes back to this game's `admin.command`.
async fn serve(console: Arc<Console>, mut subjects: Subjects, stop: CancellationToken) {
    let tasks = TaskTracker::new();
    let mut refresh = tokio::time::interval(REFRESH_EVERY);
    refresh.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        let console = console.clone();
        tokio::select! {
            () = stop.cancelled() => break,
            Some(request) = subjects.commands.next() => {
                tasks.spawn(async move { on_command(&console.env, request).await });
            }
            Some(request) = subjects.runs.next() => {
                tasks.spawn(async move { on_run(&console, request).await });
            }
            Some(announce) = subjects.announces.next() => {
                tasks.spawn(async move { announce_to_all(&console.env, &announce.message).await });
            }
            _ = refresh.tick() => {
                tasks.spawn(async move { console.refresh().await });
            }
        }
    }
    tasks.close();
    tasks.wait().await;
}

async fn on_command(env: &RuntimeEnv, request: Request<AdminCommandReq, AdminCommandRsp>) {
    let reply = match command(env, &request.message).await {
        Ok(output) => AdminCommandRsp {
            retcode: Retcode::SUCC.0,
            output,
            ..AdminCommandRsp::default()
        },
        Err(error) => error.to_command_rsp(),
    };
    if let Err(error) = request.reply(&reply).await {
        debug!("admin command reply dropped: {error}");
    }
}

/// On the world holding `uid`; a player who left is `NotHere`, so the router locates again.
pub(crate) async fn command(
    env: &RuntimeEnv,
    request: &AdminCommandReq,
) -> Result<Vec<String>, AdminError> {
    let uid = Uid(request.uid);
    let op = request.op.clone().unwrap_or_default();
    let world = env.login.locator.world_of(uid).ok_or(AdminError::NotHere)?;
    let ran = world
        .run(move |cx| {
            let player = cx.world.resource::<PlayerIndex>().get(uid);
            let player = player.ok_or(AdminError::NotHere)?;
            exec(cx.world, player, &op).map_err(AdminError::from)
        })
        .await;

    match ran {
        Ok(outcome) => outcome,
        Err(WorldError::Gone(_)) => Err(AdminError::NotHere),
        Err(error) => Err(AdminError::Internal(error.to_string())),
    }
}

async fn on_run(console: &Console, request: Request<RunCommandReq, RunCommandRsp>) {
    let reply = match run(console, &request.message).await {
        Ok(output) => RunCommandRsp {
            retcode: Retcode::SUCC.0,
            output,
            ..RunCommandRsp::default()
        },
        Err(error) => error.to_run_rsp(),
    };
    if let Err(error) = request.reply(&reply).await {
        debug!("admin run reply dropped: {error}");
    }
}

/// The line is checked against the set the router carried, the token's own.
pub(crate) async fn run(
    console: &Console,
    request: &RunCommandReq,
) -> Result<Vec<String>, AdminError> {
    let caller_info = request.caller.clone().unwrap_or_default();
    let caller = Caller::try_from(&caller_info)?;
    let permissions = PermissionSet::parse(&request.permissions)
        .map_err(|error| AdminError::BadArgument(format!("permissions: {error}")))?;
    let call = LineCall {
        caller,
        permissions: &permissions,
        remembered: (request.target_uid != 0).then_some(Uid(request.target_uid)),
        lang: None,
        line: &request.line,
    };

    console.outcome(call).await.0
}

/// One notify per world, to every player in it; a world that stopped meanwhile is skipped.
async fn announce_to_all(env: &RuntimeEnv, announce: &ServerAnnounce) {
    let notify = announce_notify(announce, env.clock.now());
    let mut worlds = Vec::new();
    for (_, entry) in env.login.locator.entries() {
        if !worlds
            .iter()
            .any(|seen: &crate::runtime::WorldHandle| seen.id() == entry.world.id())
        {
            worlds.push(entry.world);
        }
    }
    for world in worlds {
        let notify = notify.clone();
        let sent = world
            .run(move |cx| send(cx.world, Recipient::World { except: None }, notify))
            .await;
        if let Err(error) = sent {
            debug!("announcement skipped a world: {error}");
        }
    }
}

/// Which text field the 7.2 client draws is an in-game check, so both carry the text.
pub(crate) fn announce_notify(announce: &ServerAnnounce, now: UnixMillis) -> ServerAnnounceNotify {
    let begin = u32::try_from(now.0 / 1000).unwrap_or(u32::MAX);
    let data = AnnounceData {
        config_id: announce.config_id,
        center_system_text: announce.text.clone(),
        count_down_text: announce.text.clone(),
        begin_time: begin,
        end_time: begin.saturating_add(announce.seconds),
        center_system_frequency: 1,
        count_down_frequency: 1,
        ..AnnounceData::default()
    };
    ServerAnnounceNotify {
        announce_data_list: vec![data],
        ..ServerAnnounceNotify::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::Packet;
    use open_shen_resources::Lang;
    use open_shen_transport::Context;
    use open_shen_transport::admin::{AdminOp, CallerInfo, GrantItemsOp, admin_op};

    use super::*;
    use crate::config::LoginSaveConfig;
    use crate::runtime::testing::{Harness, Sent, empty_registry, env, login_registry, within};

    #[tokio::test]
    async fn a_command_for_a_uid_not_here_is_not_here() {
        let env = env(empty_registry());
        let request = AdminCommandReq {
            uid: 100_000_001,
            caller: Some(CallerInfo::default()),
            op: Some(AdminOp {
                op: Some(admin_op::Op::GrantItems(GrantItemsOp::default())),
                ..AdminOp::default()
            }),
            ..AdminCommandReq::default()
        };

        assert_eq!(command(&env, &request).await, Err(AdminError::NotHere));
    }

    #[tokio::test]
    async fn run_command_checks_the_tokens_permissions() {
        let console = Console::new(env(empty_registry()), Lang::En, Duration::from_secs(10));
        let request = |permissions: &str| RunCommandReq {
            caller: Some(CallerInfo::from(&Caller::Token("ops".to_owned()))),
            permissions: permissions.to_owned(),
            target_uid: 100_000_001,
            line: "give 202 5".to_owned(),
            ..RunCommandReq::default()
        };

        let refused = run(&console, &request("command.give")).await;

        let others = AdminError::PermissionDenied("command.give.others".to_owned());
        assert_eq!(refused, Err(others));
        let unparsable = run(&console, &request("Command..Give")).await;
        assert!(matches!(unparsable, Err(AdminError::BadArgument(_))));
    }

    #[tokio::test(start_paused = true)]
    async fn an_announcement_reaches_every_online_player_once() {
        let mut harness = Harness::new(login_registry(), LoginSaveConfig::default()).await;
        harness.log_in_new(1, 100_000_001).await;
        harness.log_in_new(2, 100_000_002).await;
        let env = harness.env.clone();
        let console = Arc::new(Console::new(env, Lang::En, Duration::from_secs(10)));
        let stop = CancellationToken::new();
        let serving = start(console, stop.clone()).await.unwrap();
        let announce = ServerAnnounce {
            text: "Restart in five minutes".to_owned(),
            seconds: 30,
            ..ServerAnnounce::default()
        };
        let broker = &harness.env.broker;
        let topic = broker.topic(&game::SERVER_ANNOUNCE);

        broker
            .publish(&topic, &announce, &Context::new_trace())
            .await
            .unwrap();

        let mut reached = Vec::new();
        let next = Duration::from_secs(1);
        while let Ok(sent) = tokio::time::timeout(next, harness.gate.next_sent()).await {
            if let Sent::Packet(session, Packet::ServerAnnounceNotify(_), _) = sent {
                reached.push(session);
            }
        }
        reached.sort_unstable();
        assert_eq!(reached, [1, 2]);
        stop.cancel();
        within(serving).await.unwrap();
    }

    #[test]
    fn an_announcement_runs_from_now_for_its_seconds_in_both_text_fields() {
        let announce = ServerAnnounce {
            text: "Restart in five minutes".to_owned(),
            seconds: 30,
            config_id: 77,
            ..ServerAnnounce::default()
        };

        let notify = announce_notify(&announce, UnixMillis(1_700_000_000_500));

        let [data] = notify.announce_data_list.as_slice() else {
            panic!("one announcement expected");
        };
        assert_eq!(data.config_id, 77);
        assert_eq!(data.center_system_text, "Restart in five minutes");
        assert_eq!(data.count_down_text, "Restart in five minutes");
        assert_eq!(
            (data.begin_time, data.end_time),
            (1_700_000_000, 1_700_000_030)
        );
        assert_eq!(
            (data.center_system_frequency, data.count_down_frequency),
            (1, 1)
        );
    }
}
