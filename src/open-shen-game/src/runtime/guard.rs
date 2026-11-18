use std::any::Any;
use std::collections::VecDeque;
use std::time::Duration;

use open_shen_proto::MessageKind;
use tokio::time::Instant;

/// Requests the client waits on behind a loading screen; a panic in one kicks the session.
const KICK_ON_PANIC: [MessageKind; 5] = [
    MessageKind::PlayerLoginReq,
    MessageKind::EnterSceneReadyReq,
    MessageKind::SceneInitFinishReq,
    MessageKind::EnterSceneDoneReq,
    MessageKind::PostEnterSceneReq,
];

pub(crate) fn kicks_on_panic(kind: MessageKind) -> bool {
    KICK_ON_PANIC.contains(&kind)
}

pub(crate) fn panic_message(payload: &(dyn Any + Send)) -> &str {
    if let Some(text) = payload.downcast_ref::<&str>() {
        return text;
    }
    match payload.downcast_ref::<String>() {
        Some(text) => text,
        None => "non-string panic payload",
    }
}

/// Panics inside a sliding window; the world stops once `limit` of them land in it.
pub(crate) struct PanicWindow {
    limit: u32,
    window: Duration,
    recent: VecDeque<Instant>,
}

impl PanicWindow {
    pub(crate) fn new(limit: u32, window: Duration) -> Self {
        Self {
            limit,
            window,
            recent: VecDeque::new(),
        }
    }

    /// True once this panic makes `limit` within the window.
    pub(crate) fn record(&mut self, now: Instant) -> bool {
        while let Some(&oldest) = self.recent.front()
            && now.duration_since(oldest) > self.window
        {
            self.recent.pop_front();
        }
        self.recent.push_back(now);
        self.recent.len() >= self.limit as usize
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_ecs::prelude::{
        Event, HandlerCtx, IntoScheduleConfigs, Phase, Registrar, Registry, ResMut, Resource,
        Schedule, World, emit, spawn_player,
    };
    use open_shen_proto::game::{EnterSceneReadyReq, EnterSceneReadyRsp, PingReq, PingRsp};
    use open_shen_transport::tunnel::{CloseReason, OutFrame, TunnelEvent};
    use open_shen_types::{ClientSeq, Uid};

    use super::*;
    use crate::runtime::testing::{Link, big, env, env_with, in_world, spawn_reader, within};
    use crate::runtime::{RuntimeConfig, WorldError};

    #[test]
    fn the_panic_window_counts_only_panics_inside_it() {
        let start = Instant::now();
        let mut window = PanicWindow::new(3, Duration::from_secs(60));
        assert!(!window.record(start));
        assert!(!window.record(start + Duration::from_secs(10)));
        assert!(!window.record(start + Duration::from_secs(61)));
        assert!(window.record(start + Duration::from_secs(62)));
    }

    #[test]
    fn a_panic_message_reads_str_and_string_payloads() {
        let text: Box<dyn Any + Send> = Box::new("static");
        let owned: Box<dyn Any + Send> = Box::new(String::from("owned"));
        let other: Box<dyn Any + Send> = Box::new(7_u8);
        assert_eq!(panic_message(&*text), "static");
        assert_eq!(panic_message(&*owned), "owned");
        assert_eq!(panic_message(&*other), "non-string panic payload");
    }

    #[derive(Debug)]
    struct Echo;

    impl Event for Echo {}

    #[derive(Resource, Default)]
    struct Heard(u32);

    #[derive(Resource, Default)]
    struct Runs {
        first: u32,
        second: u32,
        panic_once: bool,
    }

    fn ping_panics(world: &mut World, _: &HandlerCtx, _: PingReq) -> PingRsp {
        emit(world, Echo);
        panic!("ping handler");
    }

    fn enter_panics(_: &mut World, _: &HandlerCtx, _: EnterSceneReadyReq) -> EnterSceneReadyRsp {
        panic!("enter handler");
    }

    fn heard(world: &mut World, _: &Echo) {
        world.resource_mut::<Heard>().0 += 1;
    }

    fn first(mut runs: ResMut<Runs>) {
        runs.first += 1;
        if std::mem::take(&mut runs.panic_once) {
            panic!("first system");
        }
    }

    fn second(mut runs: ResMut<Runs>) {
        runs.second += 1;
    }

    fn tick_systems(schedule: &mut Schedule) {
        schedule.add_systems(first.in_set(Phase::World));
        schedule.add_systems(second.in_set(Phase::Feature));
    }

    fn registry() -> Registry {
        let mut registrar = Registrar::new();
        registrar.init_world(|world, _| {
            world.init_resource::<Heard>();
            world.init_resource::<Runs>();
        });
        registrar.on_request(ping_panics);
        registrar.on_request(enter_panics);
        registrar.on_event(heard);
        registrar.tick(tick_systems);
        registrar.finish().unwrap()
    }

    fn frame<M: Into<open_shen_proto::Packet>>(message: M, seq: u32) -> OutFrame {
        OutFrame::encode(&message.into(), ClientSeq(seq))
    }

    #[tokio::test(start_paused = true)]
    async fn a_panicking_handler_does_not_stop_the_world() {
        let config = RuntimeConfig {
            panic_limit: 2,
            ..RuntimeConfig::default()
        };
        let env = env_with(registry(), config);
        let mut link = Link::new().await;
        let (gate, game_end) = link.gate(2).await;
        let reader = spawn_reader(game_end, &env);
        let world = in_world(&env, &gate, 7, 10001).await;

        gate.send(7, &[frame(PingReq::default(), 1)]);
        within(async {
            while world.run(|cx| cx.stats().panics).await.unwrap() == 0 {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await;
        assert_eq!(world.run(|cx| cx.stats().panics).await.unwrap(), 1);
        assert_eq!(world.run(|cx| cx.key()).await.unwrap(), big(10001));
        env.shutdown.cancel();
        within(reader).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn signals_left_by_a_panic_are_cleared() {
        let env = env(registry());
        let world = env.directory.get_or_start(big(10001), &env);
        world
            .run(|cx| {
                spawn_player(cx.world, Uid(10001)).unwrap();
            })
            .await
            .unwrap();
        let panicked = world
            .run(|cx| {
                emit(cx.world, Echo);
                panic!("call");
            })
            .await;
        assert!(matches!(panicked, Err(WorldError::Panicked(_))));
        let heard = world
            .run(|cx| cx.world.resource::<Heard>().0)
            .await
            .unwrap();
        assert_eq!(heard, 0);
    }

    #[tokio::test(start_paused = true)]
    async fn the_tick_schedule_runs_every_system_after_a_panic() {
        let env = env(registry());
        let world = env.directory.get_or_start(big(10001), &env);
        world
            .run(|cx| {
                spawn_player(cx.world, Uid(10001)).unwrap();
                cx.world.resource_mut::<Runs>().panic_once = true;
            })
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(350)).await;
        let (first, second, panics) = world
            .run(|cx| {
                let runs = cx.world.resource::<Runs>();
                (runs.first, runs.second, cx.stats().panics)
            })
            .await
            .unwrap();
        assert_eq!(panics, 1);
        assert_eq!((first, second), (3, 2));
    }

    #[tokio::test(start_paused = true)]
    async fn three_panics_within_a_minute_stop_the_world() {
        let env = env(registry());
        let world = env.directory.get_or_start(big(10001), &env);
        world
            .run(|cx| {
                spawn_player(cx.world, Uid(10001)).unwrap();
            })
            .await
            .unwrap();
        for _ in 0..2 {
            assert!(world.run(|_| panic!("call")).await.is_err());
        }
        tokio::time::sleep(Duration::from_secs(61)).await;
        assert!(world.run(|_| panic!("call")).await.is_err());
        assert!(world.run(|cx| cx.key()).await.is_ok());

        assert!(world.run(|_| panic!("call")).await.is_err());
        assert!(world.run(|_| panic!("call")).await.is_err());
        within(async {
            while !world.is_stopped() {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await;
        assert!(env.directory.get(big(10001)).is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn a_panicking_run_call_returns_panicked() {
        let env = env(registry());
        let world = env.directory.get_or_start(big(10001), &env);
        let result: Result<(), _> = world.run(|_| panic!("call")).await;
        assert!(matches!(result, Err(WorldError::Panicked(key)) if key == big(10001)));
    }

    #[tokio::test(start_paused = true)]
    async fn a_panic_in_a_scene_entry_request_kicks_its_session() {
        let env = env(registry());
        let mut link = Link::new().await;
        let (mut gate, game_end) = link.gate(2).await;
        let reader = spawn_reader(game_end, &env);
        let world = in_world(&env, &gate, 7, 10001).await;

        gate.send(7, &[frame(EnterSceneReadyReq::default(), 1)]);
        match gate.next().await {
            TunnelEvent::Closed { session, reason } => {
                assert_eq!(session, gate.key(7).session);
                assert_eq!(reason, CloseReason::ServerKick);
            }
            other => panic!("expected Closed, got {other:?}"),
        }
        assert!(env.sessions.route(gate.key(7)).is_none());
        let attached = world.run(|cx| cx.is_attached(Uid(10001))).await.unwrap();
        assert!(!attached);
        env.shutdown.cancel();
        within(reader).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_panic_in_another_request_leaves_the_session_open() {
        let config = RuntimeConfig {
            panic_limit: 10,
            ..RuntimeConfig::default()
        };
        let env = env_with(registry(), config);
        let mut link = Link::new().await;
        let (gate, game_end) = link.gate(2).await;
        let reader = spawn_reader(game_end, &env);
        let world = in_world(&env, &gate, 7, 10001).await;

        gate.send(7, &[frame(PingReq::default(), 1)]);
        within(async {
            while world.run(|cx| cx.stats().panics).await.unwrap() == 0 {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await;
        assert!(env.sessions.route(gate.key(7)).is_some());
        let attached = world.run(|cx| cx.is_attached(Uid(10001))).await.unwrap();
        assert!(attached);
        env.shutdown.cancel();
        within(reader).await.unwrap();
    }
}
