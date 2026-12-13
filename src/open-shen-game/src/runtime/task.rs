use std::any::Any;
use std::collections::HashMap;
use std::future::poll_fn;
use std::hash::{BuildHasher, RandomState};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::pin;
use std::sync::atomic::AtomicU32;
use std::task::Poll;
use std::time::Duration;

#[cfg(all(feature = "world-home", feature = "feature-home"))]
use open_shen_ecs::prelude::WorldKind;
use open_shen_ecs::prelude::{
    LastPing, Mut, PlayerIndex, SettleReport, SignalQueue, WallClock, WallClockShifted, World,
    WorldInit, WorldParts, advance_clocks, emit, fire_due, next_deadline, rewind_wall_clock,
    settle,
};
use open_shen_transport::tunnel::CloseReason;
use open_shen_types::Uid;
use open_shen_world_scene::aoi::AoiStats;
use tokio::sync::mpsc;
use tokio::time::{Instant, Interval, MissedTickBehavior, interval_at, sleep_until};
use tracing::{debug, debug_span, error, field, info, warn};

use super::guard::{PanicWindow, kicks_on_panic, panic_message};
use super::input::{Deferred, WorldCall};
use super::laps::{faults_since, major_faults};
use super::stats::{self, throttle};
use super::trim;
use super::{
    InboundPacket, RuntimeEnv, SessionRef, WorldCx, WorldHandle, WorldInput, WorldKey, WorldStats,
    WorldTaskId,
};
use crate::commands::Commands;
use crate::multi::ServerCalls;
use crate::save::cadence::LastSave;
use crate::save::{self, LeaveReason};

const SUMMARY_EVERY: Duration = Duration::from_secs(60);

pub(super) struct WorldTask {
    pub(super) key: WorldKey,
    pub(super) id: WorldTaskId,
    pub(super) parts: WorldParts,
    pub(super) sessions: HashMap<Uid, SessionRef>,
    pub(super) stats: WorldStats,
    pub(super) env: RuntimeEnv,
    aoi_seen: AoiStats,
    rx: mpsc::Receiver<WorldInput>,
    state: TaskState,
    stop_reason: CloseReason,
    panics: PanicWindow,
    last_summary: Instant,
    /// The admin offset at the last wake, so a raised one can carry the ping stamps with it.
    offset_seen: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TaskState {
    Running,
    Sleeping { since: Instant },
    Stopping,
}

impl WorldTask {
    fn new(handle: WorldHandle, rx: mpsc::Receiver<WorldInput>, env: RuntimeEnv) -> Self {
        let (key, id) = (handle.key(), handle.id());
        let seed = RandomState::new().hash_one(key);
        debug!("world {key:?} seeded with {seed}");
        let init = WorldInit {
            owner: key.owner,
            kind: key.kind,
            seed,
            data: env.data.clone(),
            now: env.clock.now(),
        };

        let parts = env.registry.new_world(&init, &|world| {
            env.preset.insert(world);
            world.insert_resource(Commands(env.commands.get()));
            let calls = ServerCalls::new(env.broker.clone(), handle.clone(), env.login.tasks());
            world.insert_resource(calls);
            #[cfg(any(
                feature = "feature-activity",
                feature = "feature-gacha",
                feature = "feature-shop"
            ))]
            world.insert_resource(env.calendar.clone());
            #[cfg(feature = "feature-gacha")]
            world.insert_resource(env.gacha.clone());
            #[cfg(feature = "plugins")]
            if let Some(plugins) = &env.plugins {
                plugins.attach(world, handle.clone());
            }
        });

        let config = &env.config;
        let panics = PanicWindow::new(config.panic_limit, config.panic_window());
        let now = Instant::now();

        Self {
            key,
            id,
            parts,
            sessions: HashMap::new(),
            stats: WorldStats::default(),
            aoi_seen: AoiStats::default(),
            rx,
            state: TaskState::Sleeping { since: now },
            stop_reason: CloseReason::ServerKick,
            panics,
            last_summary: now,
            offset_seen: env.clock.offset_ms(),
            env,
        }
    }

    pub(super) fn cx(&mut self) -> WorldCx<'_> {
        WorldCx {
            world: &mut self.parts.world,
            registry: &self.env.registry,
            sessions: &mut self.sessions,
            stats: &mut self.stats,
            react: &mut self.parts.react,
            key: self.key,
            id: self.id,
            env: &self.env,
        }
    }

    async fn run(mut self) {
        info!("world started");
        let period = self.env.config.tick_period();
        let mut tick = interval_at(Instant::now() + period, period);
        tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let shutdown = self.env.shutdown.clone();
        loop {
            self.follow_players(&mut tick);
            let running = self.state == TaskState::Running;
            let deadline = self.timer_deadline().filter(|_| running);
            let idle_until = match self.state {
                TaskState::Sleeping { since } => {
                    Some(since + self.env.config.idle_unload(self.key.kind))
                }
                _ => None,
            };

            // Timers and ticks first, so a packet flood cannot starve them.
            tokio::select! {
                biased;
                () = shutdown.cancelled() => {
                    self.stop_reason = CloseReason::ServerShutdown;
                    // Closed first, so the last moves and leaves run and nothing more arrives.
                    self.rx.close();
                    self.run_queued();
                    break;
                }
                () = sleep_until(deadline.unwrap_or_else(Instant::now)), if deadline.is_some() => {
                    self.on_timers();
                }
                scheduled = tick.tick(), if running => {
                    stats::tick_lateness(Instant::now().saturating_duration_since(scheduled));
                    self.on_tick();
                    // An overrun tick is due again at once, so the inbox gets its turn here.
                    if !self.run_queued() {
                        break;
                    }
                }
                () = sleep_until(idle_until.unwrap_or_else(Instant::now)), if idle_until.is_some() => {
                    if !self.on_idle() {
                        break;
                    }
                }
                input = self.rx.recv() => if !self.on_input(input) {
                    break;
                },
                () = tokio::task::yield_now(), if self.has_deferred() => self.on_deferred(),
            }

            self.count_aoi();
            if self.state == TaskState::Stopping {
                break;
            }
        }

        self.stop();
        self.count_aoi();
        info!("world stopped");
    }

    /// False when the input asks the world to stop.
    fn on_input(&mut self, input: Option<WorldInput>) -> bool {
        match input {
            Some(WorldInput::Packet(packet)) => self.on_packet(packet),
            Some(WorldInput::Run(call)) => self.on_call(call),
            Some(WorldInput::Shutdown) | None => return false,
        }
        true
    }

    /// Only what is queued now, so a flood refilling the inbox cannot starve the next tick.
    fn run_queued(&mut self) -> bool {
        for _ in 0..self.rx.len() {
            if self.state == TaskState::Stopping {
                break;
            }

            let Ok(input) = self.rx.try_recv() else {
                break;
            };

            if !self.on_input(Some(input)) {
                return false;
            }
        }

        true
    }

    fn follow_players(&mut self, tick: &mut Interval) {
        let present = !self.parts.world.resource::<PlayerIndex>().is_empty();
        match (self.state, present) {
            (TaskState::Sleeping { .. }, true) => {
                self.state = TaskState::Running;
                tick.reset();
            }
            (TaskState::Running, false) => {
                self.state = TaskState::Sleeping { since: Instant::now() }
            }
            _ => {}
        }
    }

    fn count_aoi(&mut self) {
        if let Some(now) = self.parts.world.get_resource::<AoiStats>() {
            stats::aoi_growth(&mut self.aoi_seen, now);
        }
    }

    fn timer_deadline(&self) -> Option<Instant> {
        let at = next_deadline(&self.parts.world)?;
        Some(self.env.clock.instant_at(at))
    }

    /// A lowered admin offset takes the world back too, so its timers and checks keep running.
    fn begin_wake(&mut self) {
        let now = self.env.clock.now();
        let world = &mut self.parts.world;
        let offset = self.env.clock.offset_ms();
        let moved = offset.saturating_sub(self.offset_seen);
        self.offset_seen = offset;
        // Before the rewind's resends, so the client holds the new clock when rebased times land.
        if moved != 0 {
            emit(world, WallClockShifted);
        }

        let back = rewind_wall_clock(world, now);
        if !back.is_zero() {
            rewind_stamps(world, back);
        }

        if let Ok(raised) = u64::try_from(moved)
            && raised > 0
        {
            advance_pings(world, Duration::from_millis(raised));
        }

        world.resource_mut::<WallClock>().set(now);
        advance_clocks(world);

        #[cfg(feature = "plugins")]
        if self.env.plugins.is_some() {
            crate::plugin::wake(world);
            let commands = self.env.commands.get();
            let swapped = world
                .get_resource::<Commands>()
                .is_some_and(|held| !std::sync::Arc::ptr_eq(&held.0, &commands));
            if swapped {
                world.insert_resource(Commands(commands));
            }
        }
    }

    fn on_packet(&mut self, packet: InboundPacket) {
        static SLOW: AtomicU32 = AtomicU32::new(0);
        let (uid, kind, received) = (packet.uid, packet.kind, packet.received);
        let _span = debug_span!("input", uid = uid.0, kind = kind.name()).entered();
        self.begin_wake();
        self.stats.input();
        let faults = major_faults();
        let panicked = self
            .guarded("packet", |task| task.dispatch(packet))
            .is_none();
        self.flush();
        if panicked && kicks_on_panic(kind) {
            self.cx().kick(uid, CloseReason::ServerKick);
        }

        let elapsed = received.elapsed();
        stats::input_seconds(elapsed);
        if elapsed > self.env.config.slow_input() {
            self.stats.slow_input();
            if let Some(count) = throttle(&SLOW) {
                warn!(
                    "{} took {elapsed:?} to handle ({count} slow so far{})",
                    kind.name(),
                    faults_since(faults)
                );
            }
        }

        self.drain_deferred();
    }

    fn on_call(&mut self, call: WorldCall) {
        static SLOW: AtomicU32 = AtomicU32::new(0);
        let _span = debug_span!("call").entered();
        let (started, faults) = (Instant::now(), major_faults());
        self.begin_wake();
        self.guarded("call", |task| {
            call(&mut task.cx());
            task.settle();
        });

        self.flush();
        self.report_slow(&SLOW, "a world call", started.elapsed(), faults);
        self.drain_deferred();
    }

    fn on_timers(&mut self) {
        static SLOW: AtomicU32 = AtomicU32::new(0);
        let span = debug_span!("timers", count = field::Empty).entered();
        let (started, faults) = (Instant::now(), major_faults());
        self.begin_wake();
        if let Some(fired) = self.guarded("timers", Self::fire_timers) {
            span.record("count", fired);
        }

        self.flush();
        self.report_slow(&SLOW, "a timer wake", started.elapsed(), faults);
        self.drain_deferred();
    }

    fn on_tick(&mut self) {
        static SLOW: AtomicU32 = AtomicU32::new(0);
        let _span = debug_span!("tick").entered();
        let (started, faults) = (Instant::now(), major_faults());
        self.begin_wake();
        self.stats.tick();
        self.guarded("tick", |task| {
            task.fire_timers();
            task.parts.tick.run(&mut task.parts.world);
            task.settle();
        });

        self.flush();
        stats::tick_seconds(started.elapsed(), self.env.config.tick_period());
        self.report_slow(&SLOW, "a tick", started.elapsed(), faults);
        self.drain_deferred();
        if self.last_summary.elapsed() >= SUMMARY_EVERY {
            self.last_summary = Instant::now();
            debug!("world stats: {:?}", self.stats);
        }
    }

    fn fire_timers(&mut self) -> u32 {
        let Self { parts, env, stats, .. } = self;
        let WorldParts { world, react, .. } = parts;
        let routes = env.registry.routes();
        let limits = env.config.settle_limits();
        let fired = fire_due(world, &mut |world| {
            record_settle(stats, settle(world, routes, react, limits));
        });

        stats.timers_fired(fired);

        fired
    }

    pub(super) fn settle(&mut self) {
        self.cx().settle();
    }

    /// Runs `body`, or recovers from its panic and counts it toward the limit.
    fn guarded<T>(&mut self, wake: &str, body: impl FnOnce(&mut Self) -> T) -> Option<T> {
        let deferred = self.deferred().map_or(0, |mut calls| calls.len());
        let payload = match catch_unwind(AssertUnwindSafe(|| body(self))) {
            Ok(value) => return Some(value),
            Err(payload) => payload,
        };

        self.recover(wake, &*payload, deferred);

        None
    }

    /// Drops the signals and the deferred calls the panicking body left, keeping older calls.
    fn recover(&mut self, wake: &str, payload: &(dyn Any + Send), deferred: usize) {
        error!("panic in {wake}: {}", panic_message(payload));
        self.stats.panic();
        self.parts.world.resource_mut::<SignalQueue>().clear();
        if let Some(mut calls) = self.deferred() {
            calls.truncate(deferred);
        }

        // bevy keeps a system's completed bit when it unwinds, so a reused schedule skips it.
        self.parts.tick = self.env.registry.build_tick();
        self.parts.react = self.env.registry.build_react();
        if self.panics.record(Instant::now()) {
            error!("too many panics, stopping the world");
            self.state = TaskState::Stopping;
        }
    }

    pub(super) fn flush(&mut self) {
        self.cx().flush();
    }

    /// At most `max_signals` calls, so a closure that defers itself cannot hold the world.
    fn drain_deferred(&mut self) {
        static SLOW: AtomicU32 = AtomicU32::new(0);
        for _ in 0..self.env.config.max_signals {
            if self.state == TaskState::Stopping {
                break;
            }

            let Some(call) = self.next_deferred() else {
                break;
            };

            let (started, faults) = (Instant::now(), major_faults());
            self.guarded("deferred", |task| {
                call(&mut task.cx());
                task.settle();
            });

            self.flush();
            self.report_slow(&SLOW, "a deferred call", started.elapsed(), faults);
        }
    }

    /// The input warning counts queueing too, and this one is the wake's own time on the worker.
    fn report_slow(&self, slow: &AtomicU32, wake: &str, elapsed: Duration, faults: Option<u64>) {
        if elapsed <= self.env.config.slow_input() {
            return;
        }

        if let Some(count) = throttle(slow) {
            let faults = faults_since(faults);
            warn!("{wake} took {elapsed:?} ({count} slow so far{faults})");
        }
    }

    fn has_deferred(&mut self) -> bool {
        self.deferred().is_some_and(|mut calls| calls.len() > 0)
    }

    /// The calls a capped drain left, as a wake of their own.
    fn on_deferred(&mut self) {
        self.begin_wake();
        self.drain_deferred();
    }

    fn next_deferred(&mut self) -> Option<WorldCall> {
        self.deferred()?.pop()
    }

    fn deferred(&mut self) -> Option<Mut<'_, Deferred>> {
        self.parts.world.get_resource_mut::<Deferred>()
    }

    /// False when the world stops.
    ///
    /// A queued input runs first, and a later hand-out restarts the wait.
    fn on_idle(&mut self) -> bool {
        let TaskState::Sleeping { since } = self.state else {
            return true;
        };

        let directory = self.env.directory.clone();
        let (mut queued, mut later) = (None, None);
        let unlisted = directory.unlist_if(self.key, self.id, |handed_out| {
            later = handed_out.filter(|&at| at > since);
            if later.is_some() {
                return false;
            }

            queued = self.rx.try_recv().ok();
            if queued.is_none() {
                self.rx.close();
            }

            queued.is_none()
        });

        if let Some(since) = later {
            self.state = TaskState::Sleeping { since };
            return true;
        }

        !unlisted && self.on_input(queued)
    }

    fn stop(&mut self) {
        // Closed first, so `get_or_start` stops handing out this handle.
        self.rx.close();
        let reason = match self.stop_reason {
            CloseReason::ServerShutdown => LeaveReason::Shutdown,
            other => LeaveReason::Kick(other),
        };

        let mut present: Vec<Uid> = self
            .parts
            .world
            .resource::<PlayerIndex>()
            .iter()
            .map(|(uid, _)| uid)
            .collect();
        // The owner first: its leave dissolves the world and sends each guest home.
        present.sort_by_key(|uid| *uid != self.key.owner);
        for uid in present {
            self.guarded("stop", |task| {
                save::leave_stopping_world(&mut task.cx(), uid, reason);
                task.settle();
            });
        }

        #[cfg(all(feature = "world-home", feature = "feature-home"))]
        if self.key.kind == WorldKind::Home {
            self.guarded("stop", |task| {
                crate::coop::home::save::on_stop(&mut task.cx())
            });
        }

        let (attached, kick): (Vec<Uid>, _) =
            (self.sessions.keys().copied().collect(), self.stop_reason);
        for uid in attached {
            self.cx().kick(uid, kick);
        }

        self.flush();
        self.env.directory.remove(self.key, self.id);
        #[cfg(feature = "plugins")]
        if let Some(plugins) = &self.env.plugins {
            plugins.world_stopped(self.id.get(), self.key.owner);
        }
    }
}

pub(super) fn record_settle(stats: &mut WorldStats, report: SettleReport) {
    stats.signals(report.signals);
    if let Some(trip) = report.tripped {
        stats.guard_trip();
        error!("settle guard tripped: {trip:?}");
    }
}

/// Builds the world and runs it, cleaning up here a panic in either outside every wake guard.
pub(super) async fn supervise(
    handle: WorldHandle,
    rx: mpsc::Receiver<WorldInput>,
    env: RuntimeEnv,
) {
    let (key, id) = (handle.key(), handle.id());
    stats::world_started(key.kind);
    let task_env = env.clone();
    let mut run = pin!(async move { WorldTask::new(handle, rx, task_env).run().await });
    let finished = poll_fn(
        |cx| match catch_unwind(AssertUnwindSafe(|| run.as_mut().poll(cx))) {
            Ok(Poll::Pending) => Poll::Pending,
            Ok(Poll::Ready(())) => Poll::Ready(Ok(())),
            Err(payload) => Poll::Ready(Err(payload)),
        },
    )
    .await;
    if let Err(payload) = finished {
        error!(
            "world task died outside its guard: {}",
            panic_message(&*payload)
        );
        env.directory.remove(key, id);
        env.sessions.kick_world(id, CloseReason::ServerKick);
        for (uid, online) in env.login.locator.remove_world(id) {
            save::enter_save_wait(&env, uid, &online, None);
        }
    }

    stats::world_stopped(key.kind);
    trim::after_world_stop(env.shutdown.clone());
}

/// The save and ping checks' stamps, which compare against `WallClock` like a timer does.
fn rewind_stamps(world: &mut World, back: Duration) {
    let mut saves = world.query::<&mut LastSave>();
    for mut last in saves.iter_mut(world) {
        last.0 = last.0.saturating_sub(back);
    }

    let mut pings = world.query::<&mut LastPing>();
    for mut last in pings.iter_mut(world) {
        last.0 = last.0.saturating_sub(back);
    }
}

/// The ping timeout reads the game clock, so a raised offset would time out every session.
fn advance_pings(world: &mut World, by: Duration) {
    let mut pings = world.query::<&mut LastPing>();
    for mut last in pings.iter_mut(world) {
        last.0 = last.0.saturating_add(by);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;
    use std::sync::{Arc, Mutex};

    use open_shen_ecs::prelude::{
        Clock, Event, Fired, Outbox, Recipient, Registrar, Registry, Repeat, Resource, TimerSpec,
        WallClockRewound, World, WorldKind, emit, schedule, send, spawn_player,
    };
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::{PlayerNicknameNotify, ServerTimeNotify};
    use open_shen_transport::proto::PlayerPresence;
    use open_shen_transport::tunnel::{MAX_FRAME, TunnelEvent};
    use open_shen_types::{AccountId, PermissionSet, UnixMillis};
    use tokio::sync::oneshot;

    use super::*;
    use crate::config::LoginSaveConfig;
    use crate::login::{LoginEpoch, OnlineEntry};
    use crate::runtime::testing::{
        Harness, Link, big, empty_registry, env, env_with, in_world, spawn_reader, until, within,
    };
    use crate::runtime::{RuntimeConfig, WorldHandle, defer};
    use crate::save::queue::{AfterAck, AggregateKey, ProfileSummary, SaveBody, SaveJob};

    #[derive(Resource, Default)]
    struct Fires(Vec<UnixMillis>);

    #[derive(Debug)]
    struct Ping;

    impl Event for Ping {}

    fn fired(world: &mut World, _: Fired) {
        let now = world.resource::<WallClock>().now();
        world.resource_mut::<Fires>().0.push(now);
    }

    fn pong(world: &mut World, _: &Ping) {
        emit(world, Ping);
    }

    fn registry() -> Registry {
        let mut registrar = Registrar::new();
        registrar.init_world(|world, _| {
            world.init_resource::<Fires>();
        });

        registrar.on_event(pong);

        registrar.finish().unwrap()
    }

    async fn add_player(world: &WorldHandle, uid: u32) {
        world
            .run(move |cx| {
                spawn_player(cx.world, Uid(uid)).unwrap();
            })
            .await
            .unwrap();
    }

    /// A wall timer `delay` from now, owned by a fresh entity, returning when it is due.
    async fn add_timer(world: &WorldHandle, delay: Duration) -> UnixMillis {
        world
            .run(move |cx| {
                let owner = cx.world.spawn_empty().id();
                let spec = TimerSpec {
                    clock: Clock::Wall,
                    delay,
                    repeat: Repeat::Once,
                    owner,
                    callback: fired,
                    payload: 0,
                };
                schedule(cx.world, spec).unwrap();
                cx.world.resource::<WallClock>().now().saturating_add(delay)
            })
            .await
            .unwrap()
    }

    async fn ticks(world: &WorldHandle) -> u64 {
        world.run(|cx| cx.stats().ticks).await.unwrap()
    }

    async fn fires(world: &WorldHandle) -> Vec<UnixMillis> {
        world
            .run(|cx| cx.world.resource::<Fires>().0.clone())
            .await
            .unwrap()
    }

    #[tokio::test(start_paused = true)]
    async fn a_world_with_players_ticks_ten_times_per_second() {
        let env = env(registry());
        let world = env.directory.get_or_start(big(1), &env);
        add_player(&world, 1).await;
        tokio::time::sleep(Duration::from_millis(1_050)).await;
        assert_eq!(ticks(&world).await, 10);
    }

    fn overrun() {
        std::thread::sleep(Duration::from_millis(25));
    }

    // Real time on several workers: the tick blocks its worker for longer than its period.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_tick_that_overruns_its_period_still_lets_inputs_through() {
        let mut registrar = Registrar::new();
        registrar.tick(|schedule| {
            schedule.add_systems(overrun);
        });

        let config = RuntimeConfig { tick_hz: 50, ..RuntimeConfig::default() };
        let env = env_with(registrar.finish().unwrap(), config);
        // Keeps the timer driver current, so an overdue tick is ready the moment it is polled.
        let driver = tokio::spawn(async {
            loop {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        });

        let world = env.directory.get_or_start(big(1), &env);
        add_player(&world, 1).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        for _ in 0..3 {
            assert_eq!(within(world.run(|cx| cx.key())).await.unwrap(), big(1));
        }

        driver.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn a_world_without_players_neither_ticks_nor_fires_timers() {
        let env = env(registry());
        let world = env.directory.get_or_start(big(1), &env);
        let due = add_timer(&world, Duration::from_millis(500)).await;
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert_eq!(ticks(&world).await, 0);
        assert!(fires(&world).await.is_empty());

        add_player(&world, 1).await;
        tokio::time::sleep(Duration::from_millis(1)).await;
        let fired = fires(&world).await;
        assert_eq!(
            fired.len(),
            1,
            "a due timer fires once on the first wake after"
        );
        assert!(fired[0] > due);
    }

    #[tokio::test(start_paused = true)]
    async fn a_due_timer_fires_between_ticks_at_its_deadline() {
        let env = env(registry());
        let world = env.directory.get_or_start(big(1), &env);
        add_player(&world, 1).await;
        let due = add_timer(&world, Duration::from_millis(150)).await;
        tokio::time::sleep(Duration::from_millis(160)).await;
        assert_eq!(fires(&world).await, [due]);
        assert_eq!(ticks(&world).await, 1);
    }

    const HOUR_MS: i64 = 3_600_000;

    #[tokio::test(start_paused = true)]
    async fn a_running_world_follows_a_lowered_offset_and_keeps_firing_timers() {
        let env = env(registry());
        let world = env.directory.get_or_start(big(1), &env);
        add_player(&world, 1).await;
        env.clock.set_offset_ms(HOUR_MS);
        let due = add_timer(&world, Duration::from_secs(5)).await;

        env.clock.set_offset_ms(0);
        tokio::time::sleep(Duration::from_millis(5_150)).await;

        let fired = fires(&world).await;
        assert_eq!(fired.len(), 1);
        assert!(fired[0] <= env.clock.now() && fired[0] < due);
    }

    #[tokio::test(start_paused = true)]
    async fn the_save_and_ping_stamps_follow_a_lowered_offset() {
        let env = env(registry());
        let world = env.directory.get_or_start(big(1), &env);
        add_player(&world, 1).await;
        env.clock.set_offset_ms(HOUR_MS);
        world
            .run(|cx| {
                let now = cx.world.resource::<WallClock>().now();
                let player = cx.world.resource::<PlayerIndex>().get(Uid(1)).unwrap();
                cx.world
                    .entity_mut(player)
                    .insert((LastSave(now), LastPing(now)));
            })
            .await
            .unwrap();

        env.clock.set_offset_ms(0);
        let (now, saved, pinged) = world
            .run(|cx| {
                let now = cx.world.resource::<WallClock>().now();
                let player = cx.world.resource::<PlayerIndex>().get(Uid(1)).unwrap();
                let saved = cx.world.get::<LastSave>(player).unwrap().0;
                let pinged = cx.world.get::<LastPing>(player).unwrap().0;
                (now, saved, pinged)
            })
            .await
            .unwrap();

        assert!(saved <= now && pinged <= now);
    }

    #[tokio::test(start_paused = true)]
    async fn a_raised_offset_leaves_the_ping_stamp_as_fresh_as_it_was() {
        let env = env(registry());
        let world = env.directory.get_or_start(big(1), &env);
        add_player(&world, 1).await;
        world
            .run(|cx| {
                let now = cx.world.resource::<WallClock>().now();
                let player = cx.world.resource::<PlayerIndex>().get(Uid(1)).unwrap();
                cx.world.entity_mut(player).insert(LastPing(now));
            })
            .await
            .unwrap();

        env.clock.set_offset_ms(169 * HOUR_MS);
        let (now, pinged) = world
            .run(|cx| {
                let now = cx.world.resource::<WallClock>().now();
                let player = cx.world.resource::<PlayerIndex>().get(Uid(1)).unwrap();
                (now, cx.world.get::<LastPing>(player).unwrap().0)
            })
            .await
            .unwrap();

        assert!(now.saturating_since(pinged) < Duration::from_secs(1));
    }

    #[derive(Resource, Default)]
    struct Shifts(u32);

    fn shifted(world: &mut World, _: &WallClockShifted) {
        world.resource_mut::<Shifts>().0 += 1;
    }

    /// The count after a wake of its own, whose settle delivers what that wake queued.
    async fn shifts(world: &WorldHandle) -> u32 {
        world.run(|_| ()).await.unwrap();
        world
            .run(|cx| cx.world.resource::<Shifts>().0)
            .await
            .unwrap()
    }

    #[tokio::test(start_paused = true)]
    async fn a_changed_offset_queues_one_shift_event_either_way() {
        let mut registrar = Registrar::new();
        registrar.init_world(|world, _| {
            world.init_resource::<Shifts>();
        });

        registrar.on_event(shifted);
        let env = env(registrar.finish().unwrap());
        let world = env.directory.get_or_start(big(1), &env);
        add_player(&world, 1).await;
        let unmoved = shifts(&world).await;

        env.clock.set_offset_ms(HOUR_MS);
        let raised = shifts(&world).await;
        env.clock.set_offset_ms(0);
        let lowered = shifts(&world).await;
        let kept = shifts(&world).await;

        assert_eq!((unmoved, raised, lowered, kept), (0, 1, 2, 2));
    }

    #[derive(Resource, Default)]
    struct ClockEvents(Vec<&'static str>);

    fn shift_seen(world: &mut World, _: &WallClockShifted) {
        world.resource_mut::<ClockEvents>().0.push("shifted");
    }

    fn rewind_seen(world: &mut World, _: &WallClockRewound) {
        world.resource_mut::<ClockEvents>().0.push("rewound");
    }

    #[tokio::test(start_paused = true)]
    async fn a_lowered_offset_queues_the_shift_before_the_rewind() {
        let mut registrar = Registrar::new();
        registrar.init_world(|world, _| {
            world.init_resource::<ClockEvents>();
        });

        registrar.on_event(shift_seen);
        registrar.on_event(rewind_seen);
        let env = env(registrar.finish().unwrap());
        let world = env.directory.get_or_start(big(1), &env);
        add_player(&world, 1).await;

        env.clock.set_offset_ms(HOUR_MS);
        world.run(|_| ()).await.unwrap();
        env.clock.set_offset_ms(0);
        world.run(|_| ()).await.unwrap();
        let seen = world
            .run(|cx| cx.world.resource::<ClockEvents>().0.clone())
            .await
            .unwrap();

        assert_eq!(seen, ["shifted", "shifted", "rewound"]);
    }

    #[tokio::test(start_paused = true)]
    async fn an_empty_world_stops_after_the_unload_delay() {
        let env = env(empty_registry());
        let world = env.directory.get_or_start(big(1), &env);
        tokio::time::sleep(Duration::from_millis(29_900)).await;
        assert!(!world.is_stopped());
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(world.is_stopped());
        assert!(env.directory.get(big(1)).is_none());
    }

    // Called directly: no paused schedule has the deadline and a queued call ready in one poll.
    #[tokio::test(start_paused = true)]
    async fn a_call_queued_at_the_unload_deadline_is_answered() {
        let env = env(empty_registry());
        let listed = env.directory.get_or_start(big(1), &env);
        let (tx, rx) = mpsc::channel(1);
        let mut task = WorldTask::new(listed, rx, env.clone());
        let (reply, answer) = oneshot::channel();
        let call: WorldCall = Box::new(move |cx| reply.send(cx.key()).unwrap());
        assert!(tx.try_send(WorldInput::Run(call)).is_ok());

        assert!(task.on_idle());
        assert_eq!(answer.await.unwrap(), big(1));
        assert!(!task.on_idle());
        assert!(tx.is_closed());
    }

    #[tokio::test(start_paused = true)]
    async fn a_world_handed_out_before_its_unload_deadline_takes_the_call() {
        let env = env(empty_registry());
        let world = env.directory.get_or_start(big(1), &env);
        tokio::time::sleep(Duration::from_millis(29_990)).await;
        let again = env.directory.get_or_start(big(1), &env);
        assert_eq!(again.id(), world.id());
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(again.run(|cx| cx.key()).await.unwrap(), big(1));
    }

    #[tokio::test(start_paused = true)]
    async fn inputs_queued_before_process_shutdown_run_before_the_world_stops() {
        let env = env(empty_registry());
        let world = env.directory.get_or_start(big(1), &env);
        let mut answer = pin!(world.run(|cx| cx.key()));
        poll_fn(|cx| {
            assert!(answer.as_mut().poll(cx).is_pending());
            Poll::Ready(())
        })
        .await;
        env.shutdown.cancel();
        assert_eq!(within(answer).await.unwrap(), big(1));
    }

    #[tokio::test(start_paused = true)]
    async fn a_world_stopping_on_a_deferred_panic_runs_no_more_deferred_calls() {
        let config = RuntimeConfig { panic_limit: 1, ..RuntimeConfig::default() };
        let env = env_with(empty_registry(), config);
        let world = env.directory.get_or_start(big(1), &env);
        let ran = Arc::new(Mutex::new(false));
        let flag = ran.clone();
        world
            .run(move |cx| {
                defer(cx.world, |_| panic!("deferred"));
                defer(cx.world, move |_| *flag.lock().unwrap() = true);
            })
            .await
            .unwrap();
        until(|| world.is_stopped()).await;
        assert!(!*ran.lock().unwrap());
    }

    #[tokio::test(start_paused = true)]
    async fn an_empty_home_world_runs_until_600_seconds_without_a_player() {
        let env = env(empty_registry());
        let home = WorldKey { kind: WorldKind::Home, owner: Uid(1) };
        let world = env.directory.get_or_start(home, &env);
        add_player(&world, 1).await;
        tokio::time::sleep(Duration::from_secs(100)).await;
        world
            .run(|cx| {
                let player = cx.world.resource::<PlayerIndex>().get(Uid(1)).unwrap();
                cx.world.despawn(player);
            })
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(599_900)).await;
        assert!(!world.is_stopped());
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(world.is_stopped());
    }

    #[tokio::test(start_paused = true)]
    async fn attaching_a_player_wakes_a_sleeping_world() {
        let env = env(registry());
        let world = env.directory.get_or_start(big(1), &env);
        tokio::time::sleep(Duration::from_secs(10)).await;
        assert_eq!(ticks(&world).await, 0);
        add_player(&world, 1).await;
        tokio::time::sleep(Duration::from_millis(350)).await;
        assert_eq!(ticks(&world).await, 3);
    }

    #[tokio::test(start_paused = true)]
    async fn a_player_held_for_reconnect_keeps_the_world_running() {
        let env = env(registry());
        let world = env.directory.get_or_start(big(1), &env);
        add_player(&world, 1).await;
        tokio::time::sleep(Duration::from_secs(60)).await;
        assert!(!world.is_stopped());
        let attached = world.run(|cx| cx.is_attached(Uid(1))).await.unwrap();
        assert!(!attached);
        assert!(ticks(&world).await >= 599);
    }

    #[tokio::test(start_paused = true)]
    async fn a_guard_trip_is_counted_and_the_world_keeps_running() {
        let config = RuntimeConfig { max_signals: 5, ..RuntimeConfig::default() };
        let env = env_with(registry(), config);
        let world = env.directory.get_or_start(big(1), &env);
        world.run(|cx| emit(cx.world, Ping)).await.unwrap();
        let stats = world.run(|cx| cx.stats().clone()).await.unwrap();
        assert_eq!(stats.guard_trips, 1);
        assert_eq!(stats.signals, 5);
    }

    const REQUEUES: u32 = 1000;

    fn requeue(world: &mut World, runs: Arc<AtomicU32>) {
        defer(world, move |cx| {
            if runs.fetch_add(1, Ordering::Relaxed) + 1 < REQUEUES {
                requeue(cx.world, runs);
            }
        });
    }

    #[tokio::test(start_paused = true)]
    async fn a_self_deferring_closure_cannot_keep_its_world_from_its_inbox() {
        let config = RuntimeConfig { max_signals: 5, ..RuntimeConfig::default() };
        let env = env_with(empty_registry(), config);
        let world = env.directory.get_or_start(big(1), &env);
        let runs = Arc::new(AtomicU32::new(0));

        let counter = runs.clone();
        world
            .run(move |cx| requeue(cx.world, counter))
            .await
            .unwrap();
        let seen = world.run(move |_| runs.load(Ordering::Relaxed)).await;

        let seen = seen.unwrap();
        assert!(
            seen < REQUEUES,
            "{seen} deferred calls ran before the next input"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_closure_deferred_by_a_panicking_call_never_runs() {
        let env = env(empty_registry());
        let world = env.directory.get_or_start(big(1), &env);
        let ran = Arc::new(Mutex::new(false));
        let flag = ran.clone();
        let panicked = world
            .run(move |cx| {
                defer(cx.world, move |_| *flag.lock().unwrap() = true);
                panic!("call");
            })
            .await;
        assert!(panicked.is_err());
        world.run(|_| ()).await.unwrap();
        assert!(!*ran.lock().unwrap());
    }

    #[tokio::test(start_paused = true)]
    async fn a_deferred_closure_runs_after_the_flush_in_push_order() {
        let env = env(empty_registry());
        let world = env.directory.get_or_start(big(1), &env);
        let order = Arc::new(Mutex::new(Vec::new()));
        let log = order.clone();
        world
            .run(move |cx| {
                let (first, second) = (log.clone(), log.clone());
                defer(cx.world, move |cx| {
                    let flushed = cx.world.resource::<Outbox>().is_empty();
                    first.lock().unwrap().push(("first", flushed));
                    let third = first.clone();
                    defer(cx.world, move |_| {
                        third.lock().unwrap().push(("third", true))
                    });
                });
                defer(cx.world, move |_| {
                    second.lock().unwrap().push(("second", true))
                });
                let notify = ServerTimeNotify::default();
                send(cx.world, Recipient::Player(Uid(1)), notify);
                log.lock().unwrap().push(("call", true));
            })
            .await
            .unwrap();
        within(async {
            while order.lock().unwrap().len() < 4 {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await;
        let order = order.lock().unwrap().clone();
        assert_eq!(
            order,
            [
                ("call", true),
                ("first", true),
                ("second", true),
                ("third", true)
            ]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_world_dying_outside_its_guard_drops_its_players_from_the_locator() {
        let mut registrar = Registrar::new();
        registrar.init_world(|_, _| panic!("world construction failed"));
        let env = env(registrar.finish().unwrap());
        let world = env.directory.get_or_start(big(10001), &env);
        let online = OnlineEntry {
            world: world.clone(),
            session: None,
            epoch: LoginEpoch::new(1).unwrap(),
            account: AccountId(1),
            permissions: PermissionSet::empty(),
            created_at: UnixMillis(0),
            account_updated_at: Default::default(),
            operator: None,
        };

        env.login.locator.insert(Uid(10001), online);
        within(world.finished()).await;
        assert!(env.login.locator.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_world_dying_outside_its_guard_reports_its_players_to_node() {
        let mut registrar = Registrar::new();
        registrar.init_world(|_, _| panic!("world construction failed"));
        let config = LoginSaveConfig::default();
        let mut harness = Harness::new(registrar.finish().unwrap(), config).await;
        let saving = SaveJob {
            key: AggregateKey::Player(Uid(10001)),
            version: open_shen_data::DataVersion(3),
            body: SaveBody::Player {
                envelope: Arc::default(),
                summary: ProfileSummary::default(),
            },
            after_ack: AfterAck::Nothing,
        };

        harness.env.saves.submit(saving);
        let _in_flight = harness.dbgate.next_save().await;
        let world = harness.env.directory.get_or_start(big(10001), &harness.env);
        for uid in [10001, 10002] {
            let online = OnlineEntry {
                world: world.clone(),
                session: None,
                epoch: LoginEpoch::new(5).unwrap(),
                account: AccountId(uid),
                permissions: PermissionSet::empty(),
                created_at: UnixMillis(0),
                account_updated_at: Default::default(),
                operator: None,
            };
            harness.env.login.locator.insert(Uid(uid), online);
        }

        within(world.finished()).await;
        let mut statuses = Vec::new();
        for _ in 0..2 {
            let status = harness.node.next_status().await;
            statuses.push((status.uid, status.presence, status.login_epoch));
        }

        statuses.sort_by_key(|&(uid, ..)| uid);
        let expected = [
            (10001, PlayerPresence::SAVE_WAIT, 5),
            (10002, PlayerPresence::OFFLINE, 5),
        ];
        assert_eq!(statuses, expected);
        let waiting = harness.env.login.waits.get(Uid(10001)).unwrap();
        assert_eq!(waiting.version, open_shen_data::DataVersion(3));
    }

    #[tokio::test(start_paused = true)]
    async fn a_world_dying_with_only_a_block_save_queued_still_holds_its_player() {
        let mut registrar = Registrar::new();
        registrar.init_world(|_, _| panic!("world construction failed"));
        let config = LoginSaveConfig::default();
        let mut harness = Harness::new(registrar.finish().unwrap(), config).await;
        harness.dbgate.hold_block_saves();
        let saving = SaveJob {
            key: AggregateKey::Block(Uid(10001), open_shen_types::BlockId(4)),
            version: open_shen_data::DataVersion(2),
            body: SaveBody::Block(Arc::default()),
            after_ack: AfterAck::Nothing,
        };

        harness.env.saves.submit(saving);
        let _in_flight = harness.dbgate.next_block_save().await;
        let world = harness.env.directory.get_or_start(big(10001), &harness.env);
        let online = OnlineEntry {
            world: world.clone(),
            session: None,
            epoch: LoginEpoch::new(5).unwrap(),
            account: AccountId(10001),
            permissions: PermissionSet::empty(),
            created_at: UnixMillis(0),
            account_updated_at: Default::default(),
            operator: None,
        };

        harness.env.login.locator.insert(Uid(10001), online);
        within(world.finished()).await;
        let status = harness.node.next_status().await;
        assert_eq!(status.presence, PlayerPresence::SAVE_WAIT);
        let waiting = harness.env.login.waits.get(Uid(10001)).unwrap();
        assert!(waiting.envelope.is_none() && waiting.player_acked);
    }

    #[tokio::test(start_paused = true)]
    async fn an_oversize_frame_kicks_only_its_receivers_and_keeps_the_tunnel() {
        let env = env(empty_registry());
        let mut link = Link::new().await;
        let (mut gate, game_end) = link.gate(2).await;
        let reader = spawn_reader(game_end, &env);
        let first = in_world(&env, &gate, 7, 10001).await;
        let second = in_world(&env, &gate, 8, 10002).await;

        first
            .run(|cx| {
                let to = || Recipient::Player(Uid(10001));
                send(cx.world, to(), ServerTimeNotify::default());
                let nickname = "x".repeat(MAX_FRAME as usize);
                let notify = PlayerNicknameNotify { nickname, ..Default::default() };
                send(cx.world, to(), notify);
                send(cx.world, to(), ServerTimeNotify::default());
            })
            .await
            .unwrap();
        match gate.next().await {
            TunnelEvent::Frame { session, kind, .. } => {
                assert_eq!(session, gate.key(7).session);
                assert_eq!(kind, MessageKind::ServerTimeNotify);
            }
            other => panic!("expected the frame before the oversize one, got {other:?}"),
        }

        match gate.next().await {
            TunnelEvent::Closed { session, reason } => {
                assert_eq!(session, gate.key(7).session);
                assert_eq!(reason, CloseReason::ServerKick);
            }
            other => panic!("expected Closed, got {other:?}"),
        }

        assert!(env.sessions.route(gate.key(7)).is_none());
        let attached = first.run(|cx| cx.is_attached(Uid(10001))).await.unwrap();
        assert!(!attached);

        second
            .run(|cx| {
                let notify = ServerTimeNotify::default();
                send(cx.world, Recipient::Player(Uid(10002)), notify);
            })
            .await
            .unwrap();
        match gate.next().await {
            TunnelEvent::Frame { session, .. } => assert_eq!(session, gate.key(8).session),
            other => panic!("expected a frame on the same tunnel, got {other:?}"),
        }

        assert!(!gate.tx.is_closed());
        env.shutdown.cancel();
        within(reader).await.unwrap();
    }
}
