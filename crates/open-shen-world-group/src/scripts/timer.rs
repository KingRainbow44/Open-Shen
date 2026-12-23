use std::collections::HashMap;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_types::GroupId;
use tracing::warn;

use crate::consts::EventType;
use crate::error::GroupError;
use crate::event::{GroupEvent, GroupTarget, raise};
use crate::group::Group;

/// Neither kind is saved.
///
/// Unloading cancels both.
#[derive(Resource, Default)]
pub struct ScriptTimers {
    next: u64,
    slots: HashMap<u64, ScriptTimerSlot>,
}

#[derive(Debug)]
pub enum ScriptTimerSlot {
    Timer {
        group: Entity,
        name: String,
        timer: TimerId,
    },
    Axis(TimeAxis),
}

#[derive(Debug)]
pub struct TimeAxis {
    pub group: Entity,
    pub name: String,
    /// Cumulative milliseconds, the first above 0, none below the one before.
    pub points_ms: Vec<u32>,
    pub repeat: AxisRepeat,
    /// 0-based index of the cue waited for.
    pub cue: usize,
    /// Finished rounds.
    pub loops: u32,
    pub run: AxisRun,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AxisRun {
    Waiting {
        timer: TimerId,
        due_ms: u64,
    },
    Paused {
        remaining: Duration,
    },
    /// The cue before an equal point fired: the axis stays but is never cued again.
    Stalled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AxisRepeat {
    Once,
    Loop,
}

impl ScriptTimers {
    fn find(&self, group: Entity, name: &str, axis: bool) -> Option<u64> {
        self.slots
            .iter()
            .find(|(_, slot)| match slot {
                ScriptTimerSlot::Timer { group: owner, name: held, .. } => {
                    !axis && *owner == group && held == name
                }
                ScriptTimerSlot::Axis(time_axis) => {
                    axis && time_axis.group == group && time_axis.name == name
                }
            })
            .map(|(id, _)| *id)
    }

    fn allocate(&mut self) -> u64 {
        self.next += 1;
        self.next
    }
}

/// A second timer of the same name replaces the first.
///
/// Fires `TIMER_EVENT` on the scene clock.
pub fn create_timer(
    world: &mut World,
    group: Entity,
    name: &str,
    delay: Duration,
) -> Result<(), GroupError> {
    cancel_timer(world, group, name);
    let scene = scene_of(world, group)?;
    let slot = world.resource_mut::<ScriptTimers>().allocate();
    let timer = schedule_on(world, scene, group, delay, slot, on_timer)?;
    let entry = ScriptTimerSlot::Timer { group, name: name.to_owned(), timer };
    world
        .resource_mut::<ScriptTimers>()
        .slots
        .insert(slot, entry);

    Ok(())
}

pub fn cancel_timer(world: &mut World, group: Entity, name: &str) -> bool {
    let Some(slot) = world.resource::<ScriptTimers>().find(group, name, false) else {
        return false;
    };
    if let Some(ScriptTimerSlot::Timer { timer, .. }) =
        world.resource_mut::<ScriptTimers>().slots.remove(&slot)
    {
        cancel(world, timer);
    }

    true
}

/// Cue `i` raises `TIME_AXIS_PASS { source_name: name, param1: i }`, 1-based.
pub fn init_time_axis(
    world: &mut World,
    group: Entity,
    name: &str,
    points_ms: &[u32],
    repeat: AxisRepeat,
) -> Result<(), GroupError> {
    let group_id = group_id_of(world, group)?;
    let starts_above_zero = points_ms.first().is_some_and(|first| *first > 0);
    if !starts_above_zero || points_ms.windows(2).any(|pair| pair[0] > pair[1]) {
        return Err(GroupError::AxisPoints(group_id));
    }

    end_time_axis(world, group, name);
    let scene = scene_of(world, group)?;
    let slot = world.resource_mut::<ScriptTimers>().allocate();
    let delay = Duration::from_millis(points_ms[0].into());
    let timer = schedule_on(world, scene, group, delay, slot, on_axis_cue)?;
    let due_ms = clock_ms(world, scene) + millis(delay);
    let axis = TimeAxis {
        group,
        name: name.to_owned(),
        points_ms: points_ms.to_vec(),
        repeat,
        cue: 0,
        loops: 0,
        run: AxisRun::Waiting { timer, due_ms },
    };

    world
        .resource_mut::<ScriptTimers>()
        .slots
        .insert(slot, ScriptTimerSlot::Axis(axis));

    Ok(())
}

pub fn end_time_axis(world: &mut World, group: Entity, name: &str) -> bool {
    let Some(slot) = world.resource::<ScriptTimers>().find(group, name, true) else {
        return false;
    };
    if let Some(ScriptTimerSlot::Axis(axis)) =
        world.resource_mut::<ScriptTimers>().slots.remove(&slot)
        && let AxisRun::Waiting { timer, .. } = axis.run
    {
        cancel(world, timer);
    }

    true
}

/// Ends every time axis, while plain timers stay.
pub fn end_all_time_axes(world: &mut World, group: Entity) {
    let names: Vec<String> = world
        .resource::<ScriptTimers>()
        .slots
        .values()
        .filter_map(|slot| match slot {
            ScriptTimerSlot::Axis(axis) if axis.group == group => Some(axis.name.clone()),
            _ => None,
        })
        .collect();
    for name in names {
        end_time_axis(world, group, &name);
    }
}

/// Keeps the remaining delay of the cue waited for.
pub fn pause_time_axis(world: &mut World, group: Entity, name: &str) -> bool {
    let Some((slot, AxisRun::Waiting { timer, due_ms }, scene)) = axis_run(world, group, name)
    else {
        return false;
    };

    cancel(world, timer);
    let remaining = Duration::from_millis(due_ms.saturating_sub(clock_ms(world, scene)));
    set_run(world, slot, AxisRun::Paused { remaining });

    true
}

pub fn continue_time_axis(world: &mut World, group: Entity, name: &str) -> bool {
    let Some((slot, AxisRun::Paused { remaining }, scene)) = axis_run(world, group, name) else {
        return false;
    };

    let Ok(timer) = schedule_on(world, scene, group, remaining, slot, on_axis_cue) else {
        return false;
    };

    let due_ms = clock_ms(world, scene) + millis(remaining);
    set_run(world, slot, AxisRun::Waiting { timer, due_ms });

    true
}

/// Whether a plain timer of the group still runs, time axes left out.
pub(crate) fn has_group_timer(world: &World, group: Entity) -> bool {
    world
        .resource::<ScriptTimers>()
        .slots
        .values()
        .any(|slot| matches!(slot, ScriptTimerSlot::Timer { group: owner, .. } if *owner == group))
}

/// Unload: every timer and time axis of the group goes.
pub(crate) fn cancel_group_timers(world: &mut World, group: Entity) {
    let mut timers = world.resource_mut::<ScriptTimers>();
    let mine: Vec<u64> = timers
        .slots
        .iter()
        .filter(|(_, slot)| match slot {
            ScriptTimerSlot::Timer { group: owner, .. } => *owner == group,
            ScriptTimerSlot::Axis(axis) => axis.group == group,
        })
        .map(|(id, _)| *id)
        .collect();
    let mut cancelled = Vec::new();
    for id in mine {
        match timers.slots.remove(&id) {
            Some(ScriptTimerSlot::Timer { timer, .. }) => cancelled.push(timer),
            Some(ScriptTimerSlot::Axis(TimeAxis {
                run: AxisRun::Waiting { timer, .. }, ..
            })) => cancelled.push(timer),
            _ => {}
        }
    }

    for timer in cancelled {
        cancel(world, timer);
    }
}

fn on_timer(world: &mut World, fired: Fired) {
    let Some(ScriptTimerSlot::Timer { group, name, .. }) = world
        .resource_mut::<ScriptTimers>()
        .slots
        .remove(&fired.payload)
    else {
        return;
    };
    let evt = ScriptEvent { source_name: name, ..ScriptEvent::default() };
    raise(
        world,
        GroupEvent::new(EventType::TimerEvent, GroupTarget::Group(group), evt),
    );
}

/// Cues, then raises the event.
///
/// An equal next point stalls it silently.
fn on_axis_cue(world: &mut World, fired: Fired) {
    let slot = fired.payload;
    let Some(ScriptTimerSlot::Axis(mut axis)) =
        world.resource_mut::<ScriptTimers>().slots.remove(&slot)
    else {
        return;
    };

    let group = axis.group;
    let passed = axis.cue + 1;
    let next = match (passed == axis.points_ms.len(), axis.repeat) {
        (true, AxisRepeat::Once) => None,
        (true, AxisRepeat::Loop) => {
            axis.loops += 1;
            Some((0, axis.points_ms[0]))
        }
        (false, _) => Some((passed, axis.points_ms[passed] - axis.points_ms[axis.cue])),
    };

    if let Some((_, 0)) = next {
        axis.run = AxisRun::Stalled;
        insert_axis(world, slot, axis);
        return;
    }

    let owner = world.resource::<WorldOwner>().uid;
    let evt = ScriptEvent {
        source_name: axis.name.clone(),
        param1: i64::try_from(passed).unwrap_or(i64::MAX),
        param2: axis.loops.into(),
        uid: Some(owner),
        ..ScriptEvent::default()
    };

    raise(
        world,
        GroupEvent::new(EventType::TimeAxisPass, GroupTarget::Group(group), evt),
    );

    let Some((cue, gap_ms)) = next else {
        return;
    };

    let Ok(scene) = scene_of(world, group) else {
        return;
    };

    let delay = Duration::from_millis(gap_ms.into());
    let timer = match schedule_on(world, scene, group, delay, slot, on_axis_cue) {
        Ok(timer) => timer,
        Err(error) => {
            warn!("time axis {}: {error}", axis.name);
            return;
        }
    };

    let due_ms = clock_ms(world, scene) + millis(delay);
    axis.cue = cue;
    axis.run = AxisRun::Waiting { timer, due_ms };
    insert_axis(world, slot, axis);
}

fn insert_axis(world: &mut World, slot: u64, axis: TimeAxis) {
    world
        .resource_mut::<ScriptTimers>()
        .slots
        .insert(slot, ScriptTimerSlot::Axis(axis));
}

fn axis_run(world: &World, group: Entity, name: &str) -> Option<(u64, AxisRun, Entity)> {
    let timers = world.resource::<ScriptTimers>();
    let slot = timers.find(group, name, true)?;
    let Some(ScriptTimerSlot::Axis(axis)) = timers.slots.get(&slot) else {
        return None;
    };

    Some((slot, axis.run, scene_of(world, group).ok()?))
}

fn set_run(world: &mut World, slot: u64, run: AxisRun) {
    if let Some(ScriptTimerSlot::Axis(axis)) =
        world.resource_mut::<ScriptTimers>().slots.get_mut(&slot)
    {
        axis.run = run;
    }
}

fn schedule_on(
    world: &mut World,
    scene: Entity,
    group: Entity,
    delay: Duration,
    payload: u64,
    callback: TimerFn,
) -> Result<TimerId, GroupError> {
    let spec = TimerSpec {
        clock: Clock::Game(scene),
        delay,
        repeat: Repeat::Once,
        owner: group,
        callback,
        payload,
    };
    Ok(schedule(world, spec)?)
}

fn clock_ms(world: &World, scene: Entity) -> u64 {
    world
        .get::<PausableClock>(scene)
        .map_or(0, PausableClock::now_ms)
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

fn scene_of(world: &World, group: Entity) -> Result<Entity, GroupError> {
    Ok(world
        .get::<Group>(group)
        .ok_or(GroupError::NotAGroup(group))?
        .key
        .scene)
}

pub(crate) fn group_id_of(world: &World, group: Entity) -> Result<GroupId, GroupError> {
    Ok(world
        .get::<Group>(group)
        .ok_or(GroupError::NotAGroup(group))?
        .key
        .group)
}

#[cfg(test)]
mod tests {
    use open_shen_types::Vec3;

    use super::*;
    use crate::load::{GroupLoadConfig, UnloadReason, unload_group};
    use crate::testing::{Harness, Setup};

    const GROUP: &str = r#"
triggers = {
    { config_id = 11, name = "timer", event = EventType.EVENT_TIMER_EVENT, source = "", action = "action_timer", trigger_count = 0 },
    { config_id = 12, name = "axis", event = EventType.EVENT_TIME_AXIS_PASS, source = "", action = "action_axis", trigger_count = 0 },
}
init_config = { suite = 1 }
suites = { { triggers = { "timer", "axis" }, rand_weight = 100 } }
function action_timer(context, evt) Record(context, "timer " .. evt.source_name) end
function action_axis(context, evt)
    Record(context, "axis " .. evt.source_name .. " " .. evt.param1 .. " " .. evt.param2 .. " " .. evt.uid)
end
"#;

    fn loaded() -> (Harness, Entity) {
        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), GROUP)],
            config: GroupLoadConfig {
                unload_delay: secs(3600),
                ..GroupLoadConfig::default()
            },
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        harness.log();

        (harness, group)
    }

    fn secs(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    #[test]
    fn a_group_timer_raises_timer_event_with_its_name() {
        let (mut harness, group) = loaded();
        create_timer(&mut harness.world, group, "bell", secs(5)).unwrap();
        harness.advance(secs(4));
        assert!(harness.log().is_empty());
        harness.advance(secs(1));
        assert_eq!(harness.log(), ["7 timer bell"]);
    }

    #[test]
    fn a_second_timer_with_the_same_name_replaces_the_first() {
        let (mut harness, group) = loaded();
        create_timer(&mut harness.world, group, "bell", secs(2)).unwrap();
        create_timer(&mut harness.world, group, "bell", secs(5)).unwrap();
        harness.advance(secs(3));
        assert!(harness.log().is_empty());
        harness.advance(secs(2));
        assert_eq!(harness.log(), ["7 timer bell"]);
    }

    #[test]
    fn time_axis_points_must_start_above_zero_and_never_decrease() {
        let (mut harness, group) = loaded();
        for points in [&[][..], &[0], &[0, 1000], &[3000, 2000]] {
            let error = init_time_axis(&mut harness.world, group, "a", points, AxisRepeat::Once);
            assert!(
                matches!(error, Err(GroupError::AxisPoints(_))),
                "{points:?}"
            );
        }

        let equal = init_time_axis(
            &mut harness.world,
            group,
            "b",
            &[1000, 1000],
            AxisRepeat::Once,
        );
        assert!(equal.is_ok());
    }

    #[test]
    fn a_time_axis_cue_fires_after_its_milliseconds() {
        let (mut harness, group) = loaded();
        init_time_axis(
            &mut harness.world,
            group,
            "a",
            &[500, 1500],
            AxisRepeat::Once,
        )
        .unwrap();
        harness.advance(secs(1));
        assert_eq!(harness.log(), ["7 axis a 1 0 1"]);
        harness.advance(secs(1));
        assert_eq!(harness.log(), ["7 axis a 2 0 1"]);
    }

    #[test]
    fn a_looping_time_axis_restarts_after_its_last_cue() {
        let (mut harness, group) = loaded();
        init_time_axis(
            &mut harness.world,
            group,
            "a",
            &[1000, 3000],
            AxisRepeat::Loop,
        )
        .unwrap();
        for _ in 0..4 {
            harness.advance(secs(1));
        }

        assert_eq!(
            harness.log(),
            ["7 axis a 1 0 1", "7 axis a 2 1 1", "7 axis a 1 1 1"]
        );
    }

    /// The cue returns -1 before the event when the next point is equal.
    #[test]
    fn equal_points_stall_the_axis_at_the_cue_before_them() {
        let (mut harness, group) = loaded();
        let points = [1000, 1000, 2000];
        init_time_axis(&mut harness.world, group, "a", &points, AxisRepeat::Once).unwrap();
        harness.advance(secs(5));
        assert!(harness.log().is_empty());
        assert!(!pause_time_axis(&mut harness.world, group, "a"));
        assert!(end_time_axis(&mut harness.world, group, "a"));
    }

    #[test]
    fn a_paused_time_axis_keeps_its_remaining_delay() {
        let (mut harness, group) = loaded();
        init_time_axis(&mut harness.world, group, "a", &[4000], AxisRepeat::Once).unwrap();
        harness.advance(secs(3));
        assert!(pause_time_axis(&mut harness.world, group, "a"));
        harness.advance(secs(10));
        assert!(harness.log().is_empty());
        assert!(continue_time_axis(&mut harness.world, group, "a"));
        harness.advance(secs(1));
        assert_eq!(harness.log(), ["7 axis a 1 0 1"]);
        harness.advance(secs(10));
        assert!(harness.log().is_empty());
    }

    #[test]
    fn end_all_time_axes_ends_every_axis_and_leaves_the_timers() {
        let (mut harness, group) = loaded();
        init_time_axis(&mut harness.world, group, "a", &[1000], AxisRepeat::Loop).unwrap();
        init_time_axis(&mut harness.world, group, "b", &[2000], AxisRepeat::Once).unwrap();
        create_timer(&mut harness.world, group, "bell", secs(3)).unwrap();
        end_all_time_axes(&mut harness.world, group);
        harness.advance(secs(5));
        assert_eq!(harness.log(), ["7 timer bell"]);
        assert!(!end_time_axis(&mut harness.world, group, "a"));
    }

    #[test]
    fn unloading_a_group_cancels_its_timers() {
        let (mut harness, group) = loaded();
        create_timer(&mut harness.world, group, "bell", secs(1)).unwrap();
        init_time_axis(&mut harness.world, group, "a", &[1000], AxisRepeat::Loop).unwrap();
        unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
        harness.settle();
        assert!(harness.world.resource::<ScriptTimers>().slots.is_empty());
        harness.advance(secs(5));
        assert!(
            !harness
                .log()
                .iter()
                .any(|line| line.contains("timer") || line.contains("axis"))
        );
    }
}
