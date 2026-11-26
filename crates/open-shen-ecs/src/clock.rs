use std::time::Duration;

use bevy_ecs::query::QueryState;
use open_shen_types::UnixMillis;

use crate::prelude::*;

#[derive(Resource, Clone, Copy, Debug)]
pub struct WallClock {
    now: UnixMillis,
}

impl WallClock {
    pub fn new(now: UnixMillis) -> Self {
        Self { now }
    }

    pub fn now(&self) -> UnixMillis {
        self.now
    }

    /// Ignores a value earlier than the current one.
    pub fn set(&mut self, now: UnixMillis) {
        self.now = self.now.max(now);
    }
}

/// Game time that stops while paused, as the official `PausableTimerMgr` counts it.
#[derive(Component, Clone, Copy, Debug)]
pub struct PausableClock {
    game_ms: u64,
    state: ClockState,
    last_wall: UnixMillis,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockState {
    Running,
    Paused,
}

impl PausableClock {
    pub fn new(game_ms: u64, now: UnixMillis) -> Self {
        Self {
            game_ms,
            state: ClockState::Running,
            last_wall: now,
        }
    }

    pub fn now_ms(&self) -> u64 {
        self.game_ms
    }

    pub fn state(&self) -> ClockState {
        self.state
    }

    pub fn pause(&mut self, now: UnixMillis) {
        self.advance(now);
        self.state = ClockState::Paused;
    }

    pub fn resume(&mut self, now: UnixMillis) {
        self.advance(now);
        self.state = ClockState::Running;
    }

    /// Game time at wall time `now`, without moving the clock.
    pub(crate) fn projected_ms(&self, now: UnixMillis) -> u64 {
        match self.state {
            ClockState::Running => {
                let elapsed = now.0.saturating_sub(self.last_wall.0);
                self.game_ms.saturating_add(elapsed)
            }
            ClockState::Paused => self.game_ms,
        }
    }

    fn advance(&mut self, now: UnixMillis) {
        self.game_ms = self.projected_ms(now);
        self.last_wall = self.last_wall.max(now);
    }

    fn rewind(&mut self, back: Duration) {
        self.last_wall = self.last_wall.saturating_sub(back);
    }
}

/// Emitted by `rewind_wall_clock`, for state stamped in wall time that a timer delay can't carry.
#[derive(Debug)]
pub struct WallClockRewound {
    pub back: Duration,
}

impl WallClockRewound {
    /// Rounded down, so a seconds stamp moved back by it never ends early.
    pub fn back_secs(&self) -> u32 {
        u32::try_from(self.back.as_secs()).unwrap_or(u32::MAX)
    }
}

impl Event for WallClockRewound {}

/// Queued by the runtime when the admin offset moved either way, for what clients clock from.
#[derive(Debug)]
pub struct WallClockShifted;

impl Event for WallClockShifted {}

/// Kept across wakes: building the query on every wake cost more than the clocks it moves.
#[derive(Resource)]
struct ClockQuery(QueryState<&'static mut PausableClock>);

/// Brings every running clock up to `WallClock::now`.
pub fn advance_clocks(world: &mut World) {
    let now = world.resource::<WallClock>().now();
    if !world.contains_resource::<ClockQuery>() {
        let query = world.query::<&mut PausableClock>();
        world.insert_resource(ClockQuery(query));
    }

    world.resource_scope(|world, mut clocks: Mut<ClockQuery>| {
        for mut clock in clocks.0.iter_mut(world) {
            clock.advance(now);
        }
    });
}

/// Moves the wall clock back to `now`, wall timers and clock anchors with it; returns how far.
pub fn rewind_wall_clock(world: &mut World, now: UnixMillis) -> Duration {
    let back = world.resource::<WallClock>().now().saturating_since(now);
    if back.is_zero() {
        return back;
    }

    world.insert_resource(WallClock::new(now));
    if let Some(mut timers) = world.get_resource_mut::<Timers>() {
        timers.rewind(back);
    }
    let mut clocks = world.query::<&mut PausableClock>();
    for mut clock in clocks.iter_mut(world) {
        clock.rewind(back);
    }
    if let Some(mut queue) = world.get_resource_mut::<SignalQueue>() {
        queue.event(WallClockRewound { back });
    }

    back
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_paused_clock_does_not_count_the_pause() {
        let mut world = World::new();
        world.insert_resource(WallClock::new(UnixMillis(1_000)));
        let entity = world.spawn(PausableClock::new(50, UnixMillis(1_000))).id();
        let clock = |world: &World| *world.get::<PausableClock>(entity).unwrap();

        world.resource_mut::<WallClock>().set(UnixMillis(1_300));
        advance_clocks(&mut world);
        assert_eq!(clock(&world).now_ms(), 350);

        world
            .get_mut::<PausableClock>(entity)
            .unwrap()
            .pause(UnixMillis(1_400));
        world.resource_mut::<WallClock>().set(UnixMillis(9_000));
        advance_clocks(&mut world);
        assert_eq!(clock(&world).now_ms(), 450);
        assert_eq!(clock(&world).state(), ClockState::Paused);

        world
            .get_mut::<PausableClock>(entity)
            .unwrap()
            .resume(UnixMillis(9_000));
        world.resource_mut::<WallClock>().set(UnixMillis(9_100));
        advance_clocks(&mut world);
        assert_eq!(clock(&world).now_ms(), 550);
        assert_eq!(clock(&world).state(), ClockState::Running);
    }

    #[test]
    fn projected_time_matches_an_advance_without_moving_the_clock() {
        let mut clock = PausableClock::new(0, UnixMillis(100));
        assert_eq!(clock.projected_ms(UnixMillis(250)), 150);
        assert_eq!(clock.now_ms(), 0);
        clock.pause(UnixMillis(200));
        assert_eq!(clock.projected_ms(UnixMillis(900)), 100);
    }

    #[test]
    fn a_rewound_wall_clock_keeps_running_clocks_counting() {
        let mut world = World::new();
        world.insert_resource(WallClock::new(UnixMillis(10_000)));
        let entity = world.spawn(PausableClock::new(50, UnixMillis(10_000))).id();

        let back = rewind_wall_clock(&mut world, UnixMillis(4_000));
        world.resource_mut::<WallClock>().set(UnixMillis(4_100));
        advance_clocks(&mut world);

        assert_eq!(back, Duration::from_secs(6));
        assert_eq!(world.resource::<WallClock>().now(), UnixMillis(4_100));
        assert_eq!(world.get::<PausableClock>(entity).unwrap().now_ms(), 150);
        assert_eq!(
            rewind_wall_clock(&mut world, UnixMillis(9_000)),
            Duration::ZERO
        );
    }

    #[test]
    fn only_a_clock_that_moved_back_queues_the_rewound_event() {
        let mut world = World::new();
        world.insert_resource(WallClock::new(UnixMillis(10_000)));
        world.init_resource::<SignalQueue>();

        rewind_wall_clock(&mut world, UnixMillis(12_000));
        let unmoved = world.resource::<SignalQueue>().is_empty();
        rewind_wall_clock(&mut world, UnixMillis(4_000));

        assert!(unmoved);
        assert!(!world.resource::<SignalQueue>().is_empty());
    }

    #[test]
    fn wall_clock_ignores_a_time_in_the_past() {
        let mut clock = WallClock::new(UnixMillis(500));
        clock.set(UnixMillis(400));
        assert_eq!(clock.now(), UnixMillis(500));
        clock.set(UnixMillis(600));
        assert_eq!(clock.now(), UnixMillis(600));
    }
}
