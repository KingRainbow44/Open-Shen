pub mod trigger;

pub(crate) mod ability;
pub(crate) mod packet;

use std::collections::HashMap;
use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_types::{ConfigId, GroupId, SceneId, Uid};
use tracing::{trace, warn};

use crate::consts::EventType;
use crate::event::trigger::{TriggerTable, evaluate};
use crate::group::{Group, GroupIndex, GroupLife, Handling};

#[derive(Clone, Debug)]
pub struct GroupEvent {
    pub kind: EventType,
    pub target: GroupTarget,
    pub evt: ScriptEvent,
}

impl GroupEvent {
    /// `evt.event_type` is always `kind.code()`.
    pub fn new(kind: EventType, target: GroupTarget, mut evt: ScriptEvent) -> Self {
        evt.event_type = kind.code().into();
        Self { kind, target, evt }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupTarget {
    Group(Entity),
    /// Every active group of the scene with a trigger for the event, in ascending group id.
    Scene(Entity),
}

/// Private: the queued half of `raise`.
#[derive(Debug)]
pub(crate) struct GroupDispatch(pub GroupEvent);

impl Event for GroupDispatch {
    const COUNTS_TOWARD_CAP: bool = false;
}

/// A group's loop handles 501 events and clears the rest.
const EVENTS_PER_LOOP: u32 = 501;

/// Events each group handled this settle round.
///
/// A loop ends once the signal queue drains.
#[derive(Resource, Default)]
pub(crate) struct LoopCounts(HashMap<Entity, u32>);

pub(crate) fn end_loops(mut counts: ResMut<LoopCounts>) {
    counts.0.clear();
}

/// Queued behind whatever is running.
///
/// Dropped for an unloading or muted group.
pub fn raise(world: &mut World, event: GroupEvent) {
    if let GroupTarget::Group(group) = event.target
        && !accepts_events(world, group)
    {
        trace!("{:?} for {group} dropped: unloading or muted", event.kind);
        return;
    }
    emit(world, GroupDispatch(event));
}

/// `raise`, but run now unless Lua or the group's trigger loop runs, as `Group::handleEvent`.
pub fn raise_now(world: &mut World, event: GroupEvent) {
    if let GroupTarget::Group(group) = event.target
        && !accepts_events(world, group)
    {
        trace!("{:?} for {group} dropped: unloading or muted", event.kind);
        return;
    }
    handle_now(world, event);
}

/// Runs now unless Lua or the group's trigger loop runs, then queues.
///
/// Skips the muted filter.
pub(crate) fn handle_now(world: &mut World, event: GroupEvent) {
    if crate::scripts::vm::lua_running(world) || in_trigger_loop(world, event.target) {
        emit(world, GroupDispatch(event));
    } else {
        dispatch(world, &event);
    }
}

/// Groups inside `evaluate`, innermost last.
///
/// Their events are cached.
#[derive(Resource, Default)]
pub(crate) struct TriggerLoops(Vec<Entity>);

/// A scene-wide event waits for any group's loop.
fn in_trigger_loop(world: &World, target: GroupTarget) -> bool {
    let looping = &world.resource::<TriggerLoops>().0;
    match target {
        GroupTarget::Group(group) => looping.contains(&group),
        GroupTarget::Scene(_) => !looping.is_empty(),
    }
}

pub(crate) fn on_dispatch(world: &mut World, dispatched: &GroupDispatch) {
    dispatch(world, &dispatched.0);
}

/// Steps another crate runs once a group has handled an event, triggers or not.
#[derive(Resource, Default)]
pub struct GroupEventHooks(pub Vec<fn(&mut World, GroupId, &GroupEvent)>);

pub(crate) fn dispatch(world: &mut World, event: &GroupEvent) {
    let groups = match event.target {
        GroupTarget::Group(group) => vec![group],
        GroupTarget::Scene(scene) => scene_listeners(world, scene, event.kind),
    };

    for group in groups {
        let Some(group_id) = world.get::<Group>(group).map(|held| held.key.group) else {
            continue;
        };

        if !count_in_loop(world, group, event.kind) {
            continue;
        }

        let raised = crate::challenge::count::raised_by(world, group, event);
        world.resource_mut::<TriggerLoops>().0.push(group);
        let evaluated = evaluate(world, group, event);
        world.resource_mut::<TriggerLoops>().0.pop();
        if let Err(error) = evaluated {
            warn!("{:?} on {group}: {error}", event.kind);
        }

        crate::challenge::count::feed(world, raised);

        let hooks = world.resource::<GroupEventHooks>().0.clone();
        for hook in hooks {
            hook(world, group_id, event);
        }
    }
}

/// Whether the event counts in the loop: false past the loop cap.
///
/// Only events the group has a trigger for count.
fn count_in_loop(world: &mut World, group: Entity, kind: EventType) -> bool {
    let listens = world
        .get::<TriggerTable>(group)
        .is_some_and(|table| table.listens_to(kind));
    if !listens {
        return true;
    }

    let mut counts = world.resource_mut::<LoopCounts>();
    let count = counts.0.entry(group).or_default();
    *count += 1;
    if *count <= EVENTS_PER_LOOP {
        return true;
    }

    if *count == EVENTS_PER_LOOP + 1 {
        let group_id = world.get::<Group>(group).map(|held| held.key.group);
        warn!("{kind:?} for group {group_id:?} dropped: {EVENTS_PER_LOOP} events in one loop");
    }

    false
}

fn accepts_events(world: &World, group: Entity) -> bool {
    world
        .get::<Group>(group)
        .is_some_and(|group| group.life == GroupLife::Active && group.handling == Handling::Running)
}

fn scene_listeners(world: &World, scene: Entity, kind: EventType) -> Vec<Entity> {
    world
        .resource::<GroupIndex>()
        .of_scene(scene)
        .into_iter()
        .map(|(_, group)| group)
        .filter(|group| accepts_events(world, *group))
        .filter(|group| {
            world
                .get::<TriggerTable>(*group)
                .is_some_and(|table| table.listens_to(kind))
        })
        .collect()
}

/// Quest content `TRIGGER_FIRE`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupTriggerFired {
    pub owner: Uid,
    pub uid: Option<Uid>,
    pub scene_id: SceneId,
    pub group_id: GroupId,
    pub trigger_config_id: ConfigId,
    pub trigger_name: Arc<str>,
}

// One per handled group event, so the per group loop cap bounds it too.
impl Event for GroupTriggerFired {
    const COUNTS_TOWARD_CAP: bool = false;
}

/// Quest content `CLEAR_GROUP_MONSTER`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupMonstersCleared {
    pub scene_id: SceneId,
    pub group_id: GroupId,
    pub uid: Option<Uid>,
}

impl Event for GroupMonstersCleared {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupsReplaced {
    pub scene_id: SceneId,
    pub new: GroupId,
    pub old: Vec<GroupId>,
}

impl Event for GroupsReplaced {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionMove {
    Enter,
    Leave,
}

/// Group regions only.
///
/// Routed to quest facts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerEnteredRegion {
    pub uid: Uid,
    pub scene_id: SceneId,
    pub group_id: GroupId,
    pub region_config_id: ConfigId,
    pub movement: RegionMove,
}

impl Event for PlayerEnteredRegion {}

/// From `MarkPlayerAction`.
///
/// `area_id` 0 without one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerActionMarked {
    pub uid: Uid,
    pub group_id: GroupId,
    pub area_id: u32,
    pub params: [u32; 3],
}

impl Event for PlayerActionMarked {}

#[cfg(test)]
mod tests {
    use open_shen_types::Vec3;

    use super::*;
    use crate::group::{Handling, MemberKind};
    use crate::load::{UnloadReason, unload_group};
    use crate::suite::SuiteState;
    use crate::testing::{Harness, Setup};

    const GROUP: &str = r#"
gadgets = {
    { config_id = 1, gadget_id = 1, pos = { x = 150, y = 0, z = 150 }, level = 1 },
    { config_id = 2, gadget_id = 2, pos = { x = 160, y = 0, z = 150 }, level = 1 },
}
variables = { { config_id = 1, name = "x", value = 0 } }
triggers = {
    { config_id = 11, name = "set", event = EventType.EVENT_TIMER_EVENT, source = "set", action = "action_set", trigger_count = 0 },
    { config_id = 12, name = "changed", event = EventType.EVENT_VARIABLE_CHANGE, source = "x", action = "action_changed", trigger_count = 0 },
    { config_id = 13, name = "notified", event = EventType.EVENT_LUA_NOTIFY, source = "", action = "action_notified", trigger_count = 0 },
    { config_id = 14, name = "will_unload", event = EventType.EVENT_GROUP_WILL_UNLOAD, source = "", action = "action_will_unload", trigger_count = 0 },
    { config_id = 15, name = "will_refresh", event = EventType.EVENT_GROUP_WILL_REFRESH, source = "", action = "action_will_refresh", trigger_count = 0 },
    { config_id = 16, name = "to_two", event = EventType.EVENT_TIMER_EVENT, source = "two", action = "action_to_two", trigger_count = 0 },
    { config_id = 17, name = "twice", event = EventType.EVENT_TIMER_EVENT, source = "twice", action = "action_twice", trigger_count = 0 },
}
init_config = { suite = 1 }
suites = {
    { gadgets = { 1 }, triggers = { "set", "changed", "notified", "will_unload", "will_refresh", "to_two", "twice" }, rand_weight = 100 },
    { gadgets = { 2 }, triggers = { "will_refresh" }, rand_weight = 100 },
    { gadgets = { 2 }, rand_weight = 100 },
}
function action_set(context, evt) SetVar(context, "x", 1) Record(context, "after set") end
function action_changed(context, evt) Record(context, "changed") end
function action_notified(context, evt) Record(context, "notified") end
function action_will_unload(context, evt) Record(context, "will unload") end
function action_will_refresh(context, evt) Record(context, "will refresh") end
function action_to_two(context, evt) SetSuite(context, 2) Record(context, "asked") end
function action_twice(context, evt) SetSuite(context, 2) SetSuite(context, 3) end
"#;

    const LOOPING: &str = r#"
variables = { { config_id = 1, name = "x", value = 0 } }
triggers = {
    { config_id = 11, name = "go", event = EventType.EVENT_TIMER_EVENT, source = "go", action = "action_go", trigger_count = 0 },
    { config_id = 12, name = "again", event = EventType.EVENT_VARIABLE_CHANGE, source = "x", action = "action_again", trigger_count = 0 },
    { config_id = 13, name = "notified", event = EventType.EVENT_LUA_NOTIFY, source = "", action = "action_notified", trigger_count = 0 },
}
init_config = { suite = 1 }
suites = { { triggers = { "go", "again", "notified" }, rand_weight = 100 } }
function action_go(context, evt) SetVar(context, "x", 1) end
function action_again(context, evt) SetVar(context, "x", evt.param1 + 1) Record(context, "again") end
function action_notified(context, evt) Record(context, "notified") end
"#;

    fn harness() -> (Harness, Entity) {
        let setup = Setup {
            groups: &[
                (8, Vec3::new(150.0, 0.0, 150.0), GROUP),
                (9, Vec3::new(150.0, 0.0, 150.0), GROUP),
            ],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let group = harness.load(scene, 8);
        harness.log();

        (harness, group)
    }

    fn timer(harness: &mut Harness, group: Entity, source: &str) -> Vec<String> {
        let evt = ScriptEvent {
            source_name: source.to_owned(),
            ..ScriptEvent::default()
        };
        harness.raise(group, EventType::TimerEvent, evt);

        harness.log()
    }

    fn notify(harness: &mut Harness, group: Entity) -> Vec<String> {
        harness.raise(group, EventType::LuaNotify, ScriptEvent::default());
        harness.log()
    }

    #[test]
    fn events_raised_by_an_action_run_after_it() {
        let (mut harness, group) = harness();
        assert_eq!(
            timer(&mut harness, group, "set"),
            ["8 after set", "8 changed"]
        );
    }

    #[test]
    fn a_burst_past_the_settle_cap_reaches_every_trigger() {
        let (mut harness, eight) = harness();
        let scene = harness.world.get::<Group>(eight).unwrap().key.scene;
        let nine = harness.load(scene, 9);
        harness.log();

        for _ in 0..450 {
            for group in [eight, nine] {
                let notify = GroupEvent::new(
                    EventType::LuaNotify,
                    GroupTarget::Group(group),
                    ScriptEvent::default(),
                );
                raise(&mut harness.world, notify);
            }
        }

        harness.settle();

        assert_eq!(harness.log().len(), 900);
    }

    #[test]
    fn a_group_handles_501_events_in_one_loop_then_drops_the_rest() {
        let setup = Setup {
            groups: &[(8, Vec3::new(150.0, 0.0, 150.0), LOOPING)],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let group = harness.load(scene, 8);
        harness.log();

        let looped = timer(&mut harness, group, "go");
        let notified = notify(&mut harness, group);

        assert_eq!(looped.len(), 500);
        assert_eq!(notified, ["8 notified"]);
    }

    #[test]
    fn events_for_a_muted_group_are_dropped() {
        let (mut harness, group) = harness();
        harness.world.get_mut::<Group>(group).unwrap().handling = Handling::Muted;
        assert!(timer(&mut harness, group, "set").is_empty());
    }

    #[test]
    fn a_scene_target_reaches_groups_in_id_order() {
        let (mut harness, eight) = harness();
        let scene = harness.world.get::<Group>(eight).unwrap().key.scene;

        unload_group(&mut harness.world, eight, UnloadReason::OutOfRange);
        harness.settle();
        harness.load(scene, 9);
        harness.load(scene, 8);
        harness.log();

        let notify = GroupEvent::new(
            EventType::LuaNotify,
            GroupTarget::Scene(scene),
            ScriptEvent::default(),
        );

        raise(&mut harness.world, notify);
        harness.settle();

        assert_eq!(harness.log(), ["8 notified", "9 notified"]);
    }

    #[test]
    fn will_unload_is_handled_before_members_are_removed() {
        let (mut harness, group) = harness();
        unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
        harness.settle();
        let log = harness.log();
        assert_eq!(log[0], "8 will unload");
        assert!(log[1].starts_with("remove Silent"), "{log:?}");
        assert!(harness.world.get_entity(group).is_err());
    }

    #[test]
    fn a_refresh_requested_from_lua_switches_before_the_action_goes_on() {
        let (mut harness, group) = harness();

        let log = timer(&mut harness, group, "two");

        assert!(log[0].starts_with("remove Refresh"), "{log:?}");
        assert_eq!(log[1..], ["spawn gadget 2", "8 asked", "8 will refresh"]);
        assert_eq!(harness.world.get::<SuiteState>(group).unwrap().main, 2);
    }

    #[test]
    fn a_second_lua_refresh_in_the_same_call_switches_again() {
        let (mut harness, group) = harness();
        timer(&mut harness, group, "twice");
        assert_eq!(harness.world.get::<SuiteState>(group).unwrap().main, 3);
        assert!(harness.member(group, MemberKind::Gadget, 2).is_some());
    }
}
