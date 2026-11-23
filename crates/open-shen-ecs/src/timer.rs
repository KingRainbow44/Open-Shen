use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use open_shen_types::UnixMillis;

use crate::clock::{ClockState, PausableClock, WallClock};
use crate::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TimerId(u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clock {
    Wall,
    /// The entity holding the `PausableClock`.
    Game(Entity),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeat {
    Once,
    Every(Duration),
}

pub type TimerFn = fn(&mut World, Fired);

#[derive(Clone, Copy, Debug)]
pub struct TimerSpec {
    pub clock: Clock,
    pub delay: Duration,
    pub repeat: Repeat,
    pub owner: Entity,
    pub callback: TimerFn,
    pub payload: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct Fired {
    pub id: TimerId,
    pub owner: Entity,
    pub payload: u64,
    pub late: Duration,
}

/// Runtime state only: a timer that must survive a save is rescheduled on spawn.
#[derive(Resource, Default)]
pub struct Timers {
    next_id: u64,
    wall: BTreeMap<(UnixMillis, TimerId), TimerSpec>,
    game: HashMap<Entity, BTreeMap<(u64, TimerId), TimerSpec>>,
    index: HashMap<TimerId, Due>,
}

#[derive(Clone, Copy, Debug)]
enum Due {
    Wall(UnixMillis),
    Game { clock: Entity, at_ms: u64 },
}

#[derive(Debug, thiserror::Error)]
pub enum TimerError {
    #[error("{0} has no PausableClock")]
    NoClock(Entity),
    #[error("a repeating timer needs a non-zero period")]
    ZeroPeriod,
}

pub fn schedule(world: &mut World, spec: TimerSpec) -> Result<TimerId, TimerError> {
    if spec.repeat == Repeat::Every(Duration::ZERO) {
        return Err(TimerError::ZeroPeriod);
    }
    let due = match spec.clock {
        Clock::Wall => Due::Wall(
            world
                .resource::<WallClock>()
                .now()
                .saturating_add(spec.delay),
        ),
        Clock::Game(clock) => {
            let now = world.resource::<WallClock>().now();
            let game_now = world
                .get::<PausableClock>(clock)
                .ok_or(TimerError::NoClock(clock))?
                .projected_ms(now);
            Due::Game {
                clock,
                at_ms: game_now.saturating_add(millis(spec.delay)),
            }
        }
    };
    let mut timers = world.resource_mut::<Timers>();
    let id = TimerId(timers.next_id);
    timers.next_id += 1;
    timers.insert(id, due, spec);
    Ok(id)
}

pub fn cancel(world: &mut World, id: TimerId) -> bool {
    world.resource_mut::<Timers>().remove(id).is_some()
}

/// Wall time of the earliest due timer; paused clocks contribute nothing.
pub fn next_deadline(world: &World) -> Option<UnixMillis> {
    earliest(world, None).map(|(at, _)| at)
}

/// Fires every timer due at `WallClock::now`, earliest first, calling `after_each` after each one.
pub fn fire_due(world: &mut World, after_each: &mut dyn FnMut(&mut World)) -> u32 {
    drop_dead_clocks(world);
    // Ids at or past the watermark were scheduled by a callback and wait for the next pass.
    let watermark = TimerId(world.resource::<Timers>().next_id);
    let mut fired = 0;
    loop {
        let now = world.resource::<WallClock>().now();
        let Some((at, id)) = earliest(world, Some(watermark)) else {
            break;
        };
        if at > now {
            break;
        }
        let mut timers = world.resource_mut::<Timers>();
        let (due, spec) = timers
            .remove(id)
            .expect("earliest returns a scheduled timer");
        if world.get_entity(spec.owner).is_err() {
            continue;
        }
        if let Repeat::Every(period) = spec.repeat {
            let next = match due {
                Due::Wall(at) => Due::Wall(UnixMillis(next_after(at.0, now.0, period))),
                Due::Game { clock, at_ms } => {
                    let game_now = world
                        .get::<PausableClock>(clock)
                        .expect("earliest skips timers whose clock is gone")
                        .projected_ms(now);
                    Due::Game {
                        clock,
                        at_ms: next_after(at_ms, game_now, period),
                    }
                }
            };
            world.resource_mut::<Timers>().insert(id, next, spec);
        }
        let event = Fired {
            id,
            owner: spec.owner,
            payload: spec.payload,
            late: now.saturating_since(at),
        };
        (spec.callback)(world, event);
        fired += 1;
        after_each(world);
    }
    fired
}

impl Timers {
    fn insert(&mut self, id: TimerId, due: Due, spec: TimerSpec) {
        match due {
            Due::Wall(at) => {
                self.wall.insert((at, id), spec);
            }
            Due::Game { clock, at_ms } => {
                self.game
                    .entry(clock)
                    .or_default()
                    .insert((at_ms, id), spec);
            }
        }
        self.index.insert(id, due);
    }

    /// Wall deadlines only: game clocks count on from their own anchors.
    pub(crate) fn rewind(&mut self, back: Duration) {
        for ((at, id), spec) in std::mem::take(&mut self.wall) {
            let at = at.saturating_sub(back);
            self.wall.insert((at, id), spec);
            self.index.insert(id, Due::Wall(at));
        }
    }

    fn remove(&mut self, id: TimerId) -> Option<(Due, TimerSpec)> {
        let due = self.index.remove(&id)?;
        let spec = match due {
            Due::Wall(at) => self.wall.remove(&(at, id)),
            Due::Game { clock, at_ms } => {
                let timers = self.game.get_mut(&clock)?;
                let spec = timers.remove(&(at_ms, id));
                if timers.is_empty() {
                    self.game.remove(&clock);
                }
                spec
            }
        };
        spec.map(|spec| (due, spec))
    }
}

/// Wall deadline and id of the earliest timer below `watermark`, by deadline then schedule order.
fn earliest(world: &World, watermark: Option<TimerId>) -> Option<(UnixMillis, TimerId)> {
    let below = |id: TimerId| watermark.is_none_or(|mark| id < mark);
    let now = world.resource::<WallClock>().now();
    let timers = world.resource::<Timers>();

    let mut best = timers.wall.keys().find(|(_, id)| below(*id)).copied();
    for (clock, game_timers) in &timers.game {
        let Some(clock) = world.get::<PausableClock>(*clock) else {
            continue;
        };
        if clock.state() == ClockState::Paused {
            continue;
        }
        let Some((at_ms, id)) = game_timers.keys().find(|(_, id)| below(*id)) else {
            continue;
        };
        let game_now = clock.projected_ms(now);
        let at = if *at_ms >= game_now {
            UnixMillis(now.0.saturating_add(at_ms - game_now))
        } else {
            UnixMillis(now.0.saturating_sub(game_now - at_ms))
        };
        if best.is_none_or(|current| (at, *id) < current) {
            best = Some((at, *id));
        }
    }
    best
}

fn drop_dead_clocks(world: &mut World) {
    let dead: Vec<TimerId> = {
        let timers = world.resource::<Timers>();
        timers
            .game
            .iter()
            .filter(|(clock, _)| world.get::<PausableClock>(**clock).is_none())
            .flat_map(|(_, game_timers)| game_timers.keys().map(|(_, id)| *id))
            .collect()
    };
    let mut timers = world.resource_mut::<Timers>();
    for id in dead {
        timers.remove(id);
    }
}

/// First `due + k * period` strictly after `now`, so a long sleep fires once, not in a burst.
fn next_after(due: u64, now: u64, period: Duration) -> u64 {
    let period = millis(period).max(1);
    let periods = now.saturating_sub(due) / period + 1;
    due.saturating_add(periods.saturating_mul(period))
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Resource, Default)]
    struct Log(Vec<(u64, Duration)>);

    fn record(world: &mut World, fired: Fired) {
        world
            .resource_mut::<Log>()
            .0
            .push((fired.payload, fired.late));
    }

    fn world(now: u64) -> (World, Entity) {
        let mut world = World::new();
        world.insert_resource(WallClock::new(UnixMillis(now)));
        world.init_resource::<Timers>();
        world.init_resource::<Log>();
        let owner = world.spawn_empty().id();
        (world, owner)
    }

    fn wall(owner: Entity, delay_ms: u64, payload: u64) -> TimerSpec {
        TimerSpec {
            clock: Clock::Wall,
            delay: Duration::from_millis(delay_ms),
            repeat: Repeat::Once,
            owner,
            callback: record,
            payload,
        }
    }

    fn set_now(world: &mut World, now: u64) {
        world.resource_mut::<WallClock>().set(UnixMillis(now));
    }

    fn fire(world: &mut World) -> u32 {
        fire_due(world, &mut |_| {})
    }

    fn payloads(world: &World) -> Vec<u64> {
        world
            .resource::<Log>()
            .0
            .iter()
            .map(|(payload, _)| *payload)
            .collect()
    }

    #[test]
    fn a_rewound_wall_clock_keeps_each_wall_timer_s_delay() {
        let (mut world, owner) = world(10_000);
        schedule(&mut world, wall(owner, 300, 1)).unwrap();
        schedule(&mut world, wall(owner, 500, 2)).unwrap();

        rewind_wall_clock(&mut world, UnixMillis(4_000));
        let next = next_deadline(&world);
        set_now(&mut world, 4_300);
        let first = fire(&mut world);
        set_now(&mut world, 4_500);
        let second = fire(&mut world);

        assert_eq!(next, Some(UnixMillis(4_300)));
        assert_eq!((first, second), (1, 1));
        assert_eq!(payloads(&world), [1, 2]);
    }

    #[test]
    fn wall_timers_fire_in_deadline_order() {
        let (mut world, owner) = world(1_000);
        schedule(&mut world, wall(owner, 300, 3)).unwrap();
        schedule(&mut world, wall(owner, 100, 1)).unwrap();
        schedule(&mut world, wall(owner, 200, 2)).unwrap();
        schedule(&mut world, wall(owner, 900, 9)).unwrap();
        assert_eq!(next_deadline(&world), Some(UnixMillis(1_100)));

        set_now(&mut world, 1_350);
        let mut after_each = 0;
        assert_eq!(fire_due(&mut world, &mut |_| after_each += 1), 3);
        assert_eq!(after_each, 3);
        assert_eq!(payloads(&world), [1, 2, 3]);
        assert_eq!(world.resource::<Log>().0[0].1, Duration::from_millis(250));
        assert_eq!(next_deadline(&world), Some(UnixMillis(1_900)));
    }

    #[test]
    fn timers_with_equal_deadlines_fire_in_schedule_order() {
        let (mut world, owner) = world(0);
        for payload in [5, 4, 6] {
            schedule(&mut world, wall(owner, 10, payload)).unwrap();
        }
        let clock = world.spawn(PausableClock::new(0, UnixMillis(0))).id();
        schedule(
            &mut world,
            TimerSpec {
                clock: Clock::Game(clock),
                ..wall(owner, 10, 7)
            },
        )
        .unwrap();

        set_now(&mut world, 10);
        fire(&mut world);
        assert_eq!(payloads(&world), [5, 4, 6, 7]);
    }

    #[test]
    fn game_timers_wait_while_their_clock_is_paused() {
        let (mut world, owner) = world(0);
        let clock = world.spawn(PausableClock::new(0, UnixMillis(0))).id();
        schedule(
            &mut world,
            TimerSpec {
                clock: Clock::Game(clock),
                ..wall(owner, 1_000, 1)
            },
        )
        .unwrap();

        world
            .get_mut::<PausableClock>(clock)
            .unwrap()
            .pause(UnixMillis(500));
        set_now(&mut world, 5_000);
        assert_eq!(fire(&mut world), 0);

        world
            .get_mut::<PausableClock>(clock)
            .unwrap()
            .resume(UnixMillis(5_000));
        assert_eq!(next_deadline(&world), Some(UnixMillis(5_500)));
        set_now(&mut world, 5_499);
        assert_eq!(fire(&mut world), 0);
        set_now(&mut world, 5_500);
        assert_eq!(fire(&mut world), 1);
    }

    #[test]
    fn a_paused_clock_fires_nothing_until_it_resumes() {
        let (mut world, owner) = world(0);
        let clock = world.spawn(PausableClock::new(0, UnixMillis(0))).id();
        let game = |delay_ms, payload| TimerSpec {
            clock: Clock::Game(clock),
            ..wall(owner, delay_ms, payload)
        };
        schedule(&mut world, game(100, 1)).unwrap();

        set_now(&mut world, 150);
        world
            .get_mut::<PausableClock>(clock)
            .unwrap()
            .pause(UnixMillis(150));
        schedule(&mut world, game(0, 2)).unwrap();
        set_now(&mut world, 900);
        assert_eq!(next_deadline(&world), None);
        assert_eq!(fire(&mut world), 0);

        world
            .get_mut::<PausableClock>(clock)
            .unwrap()
            .resume(UnixMillis(1_000));
        set_now(&mut world, 1_000);
        assert_eq!(fire(&mut world), 2);
        assert_eq!(payloads(&world), [1, 2]);
    }

    #[test]
    fn a_timer_scheduled_during_fire_due_waits_for_the_next_pass() {
        fn reschedule(world: &mut World, fired: Fired) {
            record(world, fired);
            schedule(world, wall(fired.owner, 0, fired.payload + 1)).unwrap();
        }

        let (mut world, owner) = world(0);
        schedule(
            &mut world,
            TimerSpec {
                callback: reschedule,
                ..wall(owner, 0, 1)
            },
        )
        .unwrap();

        assert_eq!(fire(&mut world), 1);
        assert_eq!(payloads(&world), [1]);
        assert_eq!(fire(&mut world), 1);
        assert_eq!(payloads(&world), [1, 2]);
    }

    #[test]
    fn a_repeating_timer_fires_once_after_a_long_sleep() {
        let (mut world, owner) = world(0);
        schedule(
            &mut world,
            TimerSpec {
                repeat: Repeat::Every(Duration::from_millis(100)),
                ..wall(owner, 100, 1)
            },
        )
        .unwrap();

        set_now(&mut world, 1_050);
        assert_eq!(fire(&mut world), 1);
        assert_eq!(next_deadline(&world), Some(UnixMillis(1_100)));
        set_now(&mut world, 1_100);
        assert_eq!(fire(&mut world), 1);
    }

    #[test]
    fn a_repeating_game_timer_skips_to_the_first_future_multiple() {
        let (mut world, owner) = world(0);
        let clock = world.spawn(PausableClock::new(0, UnixMillis(0))).id();
        schedule(
            &mut world,
            TimerSpec {
                clock: Clock::Game(clock),
                repeat: Repeat::Every(Duration::from_millis(100)),
                ..wall(owner, 100, 1)
            },
        )
        .unwrap();

        set_now(&mut world, 450);
        assert_eq!(fire(&mut world), 1);
        assert_eq!(next_deadline(&world), Some(UnixMillis(500)));
    }

    #[test]
    fn a_timer_whose_owner_was_despawned_never_fires() {
        let (mut world, owner) = world(0);
        schedule(&mut world, wall(owner, 10, 1)).unwrap();
        world.despawn(owner);

        set_now(&mut world, 100);
        assert_eq!(fire(&mut world), 0);
        assert!(payloads(&world).is_empty());
        assert_eq!(next_deadline(&world), None);
    }

    #[test]
    fn timers_on_a_despawned_clock_are_dropped() {
        let (mut world, owner) = world(0);
        let clock = world.spawn(PausableClock::new(0, UnixMillis(0))).id();
        let id = schedule(
            &mut world,
            TimerSpec {
                clock: Clock::Game(clock),
                ..wall(owner, 10, 1)
            },
        )
        .unwrap();
        world.despawn(clock);

        set_now(&mut world, 100);
        assert_eq!(fire(&mut world), 0);
        assert!(!cancel(&mut world, id));
    }

    #[test]
    fn a_cancelled_timer_never_fires() {
        let (mut world, owner) = world(0);
        let id = schedule(&mut world, wall(owner, 10, 1)).unwrap();
        schedule(&mut world, wall(owner, 20, 2)).unwrap();
        assert!(cancel(&mut world, id));
        assert!(!cancel(&mut world, id));

        set_now(&mut world, 100);
        fire(&mut world);
        assert_eq!(payloads(&world), [2]);
    }

    #[test]
    fn a_repeating_timer_can_cancel_itself_from_its_callback() {
        fn cancel_self(world: &mut World, fired: Fired) {
            record(world, fired);
            assert!(cancel(world, fired.id));
        }

        let (mut world, owner) = world(0);
        schedule(
            &mut world,
            TimerSpec {
                repeat: Repeat::Every(Duration::from_millis(10)),
                callback: cancel_self,
                ..wall(owner, 10, 1)
            },
        )
        .unwrap();

        set_now(&mut world, 10);
        assert_eq!(fire(&mut world), 1);
        assert_eq!(next_deadline(&world), None);
    }

    #[test]
    fn next_deadline_ignores_paused_clocks() {
        let (mut world, owner) = world(0);
        let clock = world.spawn(PausableClock::new(0, UnixMillis(0))).id();
        schedule(
            &mut world,
            TimerSpec {
                clock: Clock::Game(clock),
                ..wall(owner, 100, 1)
            },
        )
        .unwrap();
        schedule(&mut world, wall(owner, 500, 2)).unwrap();
        assert_eq!(next_deadline(&world), Some(UnixMillis(100)));

        world
            .get_mut::<PausableClock>(clock)
            .unwrap()
            .pause(UnixMillis(0));
        assert_eq!(next_deadline(&world), Some(UnixMillis(500)));
    }

    #[test]
    fn scheduling_on_an_entity_without_a_clock_fails() {
        let (mut world, owner) = world(0);
        assert!(matches!(
            schedule(
                &mut world,
                TimerSpec {
                    clock: Clock::Game(owner),
                    ..wall(owner, 10, 1)
                },
            ),
            Err(TimerError::NoClock(entity)) if entity == owner
        ));
    }

    #[test]
    fn a_zero_period_repeating_timer_is_refused() {
        let (mut world, owner) = world(0);
        assert!(matches!(
            schedule(
                &mut world,
                TimerSpec {
                    repeat: Repeat::Every(Duration::ZERO),
                    ..wall(owner, 10, 1)
                },
            ),
            Err(TimerError::ZeroPeriod)
        ));
        assert_eq!(next_deadline(&world), None);
    }
}
