use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use open_shen_ecs::prelude::*;
use open_shen_lua::{LuaError, ScriptEvent, TriggerScript};
use open_shen_types::{ConfigId, EntityCategory};
use tracing::{debug, error, warn};

use crate::consts::EventType;
use crate::error::GroupError;
use crate::event::{GroupEvent, GroupTriggerFired};
use crate::group::Group;
use crate::vm::{ErrorThrottle, TriggerCall, call_action, call_condition};

#[derive(Component, Debug, Default)]
pub struct TriggerTable {
    /// Names in byte order, as official.
    by_event: BTreeMap<EventType, BTreeSet<String>>,
    slots: HashMap<String, TriggerSlot>,
}

#[derive(Debug)]
pub struct TriggerSlot {
    pub script: Arc<TriggerScript>,
    /// Suites that hold it.
    pub suites: BTreeSet<u32>,
    pub count: u32,
}

impl TriggerTable {
    pub fn slot(&self, name: &str) -> Option<&TriggerSlot> {
        self.slots.get(name)
    }

    pub fn listens_to(&self, kind: EventType) -> bool {
        self.by_event
            .get(&kind)
            .is_some_and(|names| !names.is_empty())
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// A second suite holding the trigger only adds itself to `suites`.
    pub(crate) fn add(&mut self, script: &TriggerScript, suite: u32, count: u32) {
        if let Some(slot) = self.slots.get_mut(&script.name) {
            slot.suites.insert(suite);
            return;
        }
        match EventType::from_code(script.event) {
            Some(kind) => {
                self.by_event
                    .entry(kind)
                    .or_default()
                    .insert(script.name.clone());
            }
            None => {
                static UNKNOWN: AtomicU32 = AtomicU32::new(0);
                let seen = UNKNOWN.fetch_add(1, Ordering::Relaxed) + 1;
                if seen == 1 || seen.is_power_of_two() {
                    warn!(
                        "trigger {} has unknown event {}, it never fires ({seen} so far)",
                        script.name, script.event
                    );
                }
            }
        }
        let slot = TriggerSlot {
            script: Arc::new(script.clone()),
            suites: BTreeSet::from([suite]),
            count,
        };
        self.slots.insert(script.name.clone(), slot);
    }

    /// Drops `suite` from every slot; a slot no suite holds any more goes.
    pub(crate) fn remove_suite(&mut self, suite: u32) {
        let mut gone = Vec::new();
        for (name, slot) in &mut self.slots {
            slot.suites.remove(&suite);
            if slot.suites.is_empty() {
                gone.push(name.clone());
            }
        }
        for name in gone {
            self.remove(&name);
        }
    }

    /// Official deletes triggers by name, so a default one `keep` refuses stops being held.
    pub(crate) fn drop_defaults(&mut self, keep: impl Fn(&str) -> bool) {
        let mut gone = Vec::new();
        for (name, slot) in &mut self.slots {
            if !keep(name) && slot.suites.remove(&NO_SUITE) && slot.suites.is_empty() {
                gone.push(name.clone());
            }
        }
        for name in gone {
            self.remove(&name);
        }
    }

    pub(crate) fn clear(&mut self) {
        self.by_event.clear();
        self.slots.clear();
    }

    /// The entity types its region triggers listen for, by `matches_source`'s rule.
    pub(crate) fn region_sources(&self) -> RegionSources {
        let mut sources = RegionSources::default();
        let region_events = [EventType::EnterRegion, EventType::LeaveRegion];
        let names = region_events
            .iter()
            .filter_map(|kind| self.by_event.get(kind))
            .flatten();
        for name in names {
            let Some(slot) = self.slots.get(name) else {
                continue;
            };
            let source = slot.script.source.as_str();
            if source == "0" {
                sources.any = true;
            } else if let Ok(kind) = source.parse::<u8>() {
                sources.kinds.insert(kind);
            }
        }

        sources
    }

    /// Live counts by trigger config id, for the save.
    pub(crate) fn counts(&self) -> BTreeMap<ConfigId, u32> {
        self.slots
            .values()
            .filter(|slot| slot.count > 0)
            .map(|slot| (slot.script.config_id, slot.count))
            .collect()
    }

    fn remove(&mut self, name: &str) {
        if let Some(slot) = self.slots.remove(name)
            && let Some(kind) = EventType::from_code(slot.script.event)
            && let Some(names) = self.by_event.get_mut(&kind)
        {
            names.remove(name);
        }
    }
}

/// Official `Group::addDefaultTrigger`: a script trigger by name, held by no suite, count 0.
pub fn add_default_trigger(world: &mut World, group: Entity, name: &str) -> Result<(), GroupError> {
    let held = world
        .get::<Group>(group)
        .ok_or(GroupError::NotAGroup(group))?;
    let group_id = held.key.group;
    let Some(script) = held
        .script
        .triggers
        .iter()
        .find(|trigger| trigger.name == name)
    else {
        return Err(GroupError::NoSuchTrigger {
            group: group_id,
            name: name.to_owned(),
        });
    };

    let script = script.clone();
    let mut table = world
        .get_mut::<TriggerTable>(group)
        .ok_or(GroupError::NotAGroup(group))?;
    if table.slot(name).is_some() {
        return Err(GroupError::TriggerExists {
            group: group_id,
            name: name.to_owned(),
        });
    }
    table.add(&script, NO_SUITE, 0);

    Ok(())
}

/// The suite a default trigger is held by: none, so it goes only by name (`drop_defaults`).
const NO_SUITE: u32 = 0;

/// Entity types a group's region triggers name; avatars are always tracked besides.
#[derive(Debug, Default)]
pub(crate) struct RegionSources {
    pub any: bool,
    pub kinds: BTreeSet<u8>,
}

impl RegionSources {
    pub(crate) fn tracks(&self, kind: EntityCategory) -> bool {
        kind == EntityCategory::Avatar || self.any || self.kinds.contains(&kind.code())
    }
}

/// Official `isTriggerEventMatch` and `isRegionEventMatch`.
pub(crate) fn matches_source(kind: EventType, source: &str, evt: &ScriptEvent) -> bool {
    match kind {
        EventType::EnterRegion | EventType::LeaveRegion => match source {
            "" => evt.param2 == i64::from(EntityCategory::Avatar.code()),
            "0" => true,
            number => number.parse::<i64>().is_ok_and(|kind| kind == evt.param2),
        },
        _ => source.is_empty() || source == evt.source_name,
    }
}

/// Official `internalHandleEvent`: every condition runs before the first action; returns fires.
pub fn evaluate(world: &mut World, group: Entity, event: &GroupEvent) -> Result<u32, GroupError> {
    let collected = collect(world, group, event)?;
    let mut fired = 0;
    for script in collected {
        let held = world
            .get::<TriggerTable>(group)
            .is_some_and(|table| table.slots.contains_key(&script.name));
        if !held {
            continue;
        }
        if let Some(action) = &script.action {
            let target = TriggerCall {
                trigger: &script.name,
                function: action,
            };
            match call_action(world, group, target, &event.evt) {
                Ok(0) => {}
                Ok(result) => debug!("{action} returned {result}"),
                Err(error) => {
                    log_call_failure(world, &error, action);
                    continue;
                }
            }
        }
        let Some(group_ref) = world.get::<Group>(group) else {
            break;
        };
        let fired_event = GroupTriggerFired {
            owner: world.resource::<WorldOwner>().uid,
            uid: event.evt.uid,
            scene_id: group_ref.scene_id,
            group_id: group_ref.key.group,
            trigger_config_id: script.config_id,
            trigger_name: script.name.as_str().into(),
        };
        if let Some(mut table) = world.get_mut::<TriggerTable>(group)
            && let Some(slot) = table.slots.get_mut(&script.name)
        {
            slot.count += 1;
        }
        emit(world, fired_event);
        fired += 1;
    }
    Ok(fired)
}

fn collect(
    world: &mut World,
    group: Entity,
    event: &GroupEvent,
) -> Result<Vec<Arc<TriggerScript>>, GroupError> {
    let table = world
        .get::<TriggerTable>(group)
        .ok_or(GroupError::NotAGroup(group))?;
    let candidates: Vec<(Arc<TriggerScript>, u32)> = table
        .by_event
        .get(&event.kind)
        .into_iter()
        .flatten()
        .filter_map(|name| table.slots.get(name))
        .map(|slot| (slot.script.clone(), slot.count))
        .collect();
    let owner = world.resource::<WorldOwner>().uid;
    let mut collected = Vec::new();
    for (script, count) in candidates {
        if script.trigger_count > 0 && count >= script.trigger_count {
            continue;
        }
        if script.forbid_guest && event.evt.uid.is_some_and(|uid| uid != owner) {
            continue;
        }
        if !matches_source(event.kind, &script.source, &event.evt) {
            continue;
        }
        if let Some(condition) = &script.condition {
            let target = TriggerCall {
                trigger: &script.name,
                function: condition,
            };
            match call_condition(world, group, target, &event.evt) {
                Ok(true) => {}
                Ok(false) => continue,
                Err(error) => {
                    log_call_failure(world, &error, condition);
                    continue;
                }
            }
        }
        collected.push(script);
    }
    Ok(collected)
}

/// A spent budget is `error!` (likely an infinite loop); either way only this call fails.
fn log_call_failure(world: &mut World, error: &GroupError, function: &str) {
    let GroupError::Lua(group_id, lua) = error else {
        warn!("{function}: {error}");
        return;
    };
    let Some(count) = world
        .get_resource_or_init::<ErrorThrottle>()
        .hit(*group_id, function)
    else {
        return;
    };
    match lua {
        LuaError::Budget { .. } => error!("{error} ({count} so far)"),
        _ => warn!("{error} ({count} so far)"),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_lua::VmLimits;
    use open_shen_types::{Uid, Vec3};

    use super::*;
    use crate::suite::{add_extra_suite, go_to_suite, remove_extra_suite};
    use crate::testing::{Harness, OWNER, Recorded, Setup};

    const GROUP: &str = r#"
triggers = {
    { config_id = 11, name = "order_b", event = EventType.EVENT_TIMER_EVENT, source = "order", condition = "condition_order_b", action = "action_order_b", trigger_count = 0 },
    { config_id = 12, name = "order_a", event = EventType.EVENT_TIMER_EVENT, source = "order", condition = "condition_order_a", action = "action_order_a", trigger_count = 0 },
    { config_id = 13, name = "twice", event = EventType.EVENT_TIMER_EVENT, source = "twice", action = "action_twice", trigger_count = 2 },
    { config_id = 14, name = "forever", event = EventType.EVENT_TIMER_EVENT, source = "forever", action = "action_forever", trigger_count = 0 },
    { config_id = 15, name = "boom", event = EventType.EVENT_TIMER_EVENT, source = "boom", action = "action_boom" },
    { config_id = 16, name = "host_only", event = EventType.EVENT_TIMER_EVENT, source = "host", action = "action_host", trigger_count = 0, forbid_guest = true },
    { config_id = 17, name = "bad_condition", event = EventType.EVENT_TIMER_EVENT, source = "bad", condition = "condition_boom", action = "action_bad", trigger_count = 0 },
    { config_id = 18, name = "a_remover", event = EventType.EVENT_TIMER_EVENT, source = "remove", action = "action_remover", trigger_count = 0 },
    { config_id = 19, name = "b_removed", event = EventType.EVENT_TIMER_EVENT, source = "remove", condition = "condition_removed", action = "action_removed", trigger_count = 0 },
    { config_id = 20, name = "spin", event = EventType.EVENT_TIMER_EVENT, source = "spin", action = "action_spin", trigger_count = 0 },
    { config_id = 21, name = "unknown", event = 9999, source = "", action = "action_unknown", trigger_count = 0 },
}
init_config = { suite = 1 }
suites = {
    { triggers = { "order_b", "order_a", "twice", "forever", "boom", "host_only", "bad_condition", "a_remover", "spin", "unknown" }, rand_weight = 100 },
    { triggers = { "b_removed" }, rand_weight = 100 },
}
function condition_order_a(context, evt) Record(context, "condition a") return true end
function condition_order_b(context, evt) Record(context, "condition b") return true end
function action_order_a(context, evt) Record(context, "action a") end
function action_order_b(context, evt) Record(context, "action b") end
function action_twice(context, evt) Record(context, "twice") end
function action_forever(context, evt) Record(context, "forever") end
function action_boom(context, evt) Record(context, "boom") error("boom") end
function action_host(context, evt) Record(context, "host") end
function condition_boom(context, evt) error("bad") end
function action_bad(context, evt) Record(context, "bad") end
function action_remover(context, evt) Record(context, "remover") RemoveExtraSuite(context, 2) end
function condition_removed(context, evt) Record(context, "condition removed") return true end
function action_removed(context, evt) Record(context, "removed") end
function action_spin(context, evt) Record(context, "spin") while true do end end
function action_unknown(context, evt) Record(context, "unknown") end
"#;

    fn harness(limits: VmLimits) -> (Harness, Entity) {
        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), GROUP)],
            limits,
            ..Setup::default()
        };
        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        harness.log();
        (harness, group)
    }

    fn fire(harness: &mut Harness, group: Entity, source: &str, uid: Option<Uid>) -> Vec<String> {
        let evt = ScriptEvent {
            source_name: source.to_owned(),
            uid,
            ..ScriptEvent::default()
        };
        harness.raise(group, EventType::TimerEvent, evt);
        harness.log()
    }

    fn fired(harness: &Harness) -> Vec<String> {
        harness
            .events::<GroupTriggerFired>()
            .into_iter()
            .map(|fired| fired.trigger_name.to_string())
            .collect()
    }

    fn region_event(param2: i64) -> ScriptEvent {
        ScriptEvent {
            param2,
            ..ScriptEvent::default()
        }
    }

    #[test]
    fn an_empty_region_source_matches_only_avatars() {
        assert!(matches_source(EventType::EnterRegion, "", &region_event(1)));
        assert!(!matches_source(
            EventType::LeaveRegion,
            "",
            &region_event(2)
        ));
    }

    #[test]
    fn a_zero_region_source_matches_any_entity_type() {
        for param2 in [1, 2, 4] {
            assert!(matches_source(
                EventType::EnterRegion,
                "0",
                &region_event(param2)
            ));
        }
    }

    #[test]
    fn a_numeric_region_source_matches_that_entity_type() {
        assert!(matches_source(
            EventType::EnterRegion,
            "2",
            &region_event(2)
        ));
        assert!(!matches_source(
            EventType::EnterRegion,
            "2",
            &region_event(1)
        ));
        assert!(!matches_source(
            EventType::EnterRegion,
            "monster",
            &region_event(2)
        ));
    }

    #[test]
    fn a_non_region_source_must_equal_the_event_source_name() {
        let evt = ScriptEvent {
            source_name: "lever".to_owned(),
            ..ScriptEvent::default()
        };
        assert!(matches_source(EventType::GadgetStateChange, "", &evt));
        assert!(matches_source(EventType::GadgetStateChange, "lever", &evt));
        assert!(!matches_source(EventType::GadgetStateChange, "gate", &evt));
    }

    #[test]
    fn triggers_are_evaluated_in_name_order() {
        let (mut harness, group) = harness(VmLimits::default());
        fire(&mut harness, group, "order", None);
        assert_eq!(fired(&harness), ["order_a", "order_b"]);
    }

    #[test]
    fn every_condition_runs_before_the_first_action() {
        let (mut harness, group) = harness(VmLimits::default());
        let log = fire(&mut harness, group, "order", None);
        assert_eq!(
            log,
            ["7 condition a", "7 condition b", "7 action a", "7 action b"]
        );
    }

    #[test]
    fn a_trigger_removed_by_an_earlier_action_does_not_fire() {
        let (mut harness, group) = harness(VmLimits::default());
        add_extra_suite(&mut harness.world, group, 2).unwrap();
        let log = fire(&mut harness, group, "remove", None);
        assert_eq!(log, ["7 condition removed", "7 remover"]);
        assert_eq!(fired(&harness), ["a_remover"]);
    }

    #[test]
    fn a_trigger_stops_after_its_trigger_count() {
        let (mut harness, group) = harness(VmLimits::default());
        for _ in 0..3 {
            fire(&mut harness, group, "twice", None);
        }
        assert_eq!(fired(&harness), ["twice", "twice"]);
        let table = harness.world.get::<TriggerTable>(group).unwrap();
        assert_eq!(table.slot("twice").unwrap().count, 2);
    }

    #[test]
    fn a_trigger_count_of_zero_is_unlimited() {
        let (mut harness, group) = harness(VmLimits::default());
        for _ in 0..3 {
            fire(&mut harness, group, "forever", None);
        }
        assert_eq!(fired(&harness).len(), 3);
    }

    #[test]
    fn a_failing_action_does_not_increment_the_count() {
        let (mut harness, group) = harness(VmLimits::default());
        assert_eq!(fire(&mut harness, group, "boom", None), ["7 boom"]);
        assert_eq!(fire(&mut harness, group, "boom", None), ["7 boom"]);
        assert!(fired(&harness).is_empty());
        let table = harness.world.get::<TriggerTable>(group).unwrap();
        assert_eq!(table.slot("boom").unwrap().count, 0);
    }

    #[test]
    fn a_forbid_guest_trigger_ignores_a_guest_uid() {
        let (mut harness, group) = harness(VmLimits::default());
        assert!(fire(&mut harness, group, "host", Some(Uid(2))).is_empty());
        assert_eq!(fire(&mut harness, group, "host", Some(OWNER)), ["7 host"]);
    }

    #[test]
    fn a_condition_error_reads_as_false() {
        let (mut harness, group) = harness(VmLimits::default());
        assert!(fire(&mut harness, group, "bad", None).is_empty());
        assert!(
            harness
                .world
                .get_resource::<Recorded<GroupTriggerFired>>()
                .is_none()
        );
    }

    #[test]
    fn a_budget_error_fails_only_that_call_and_the_trigger_stays_enabled() {
        let limits = VmLimits {
            instructions_per_call: 50_000,
            ..VmLimits::default()
        };
        let (mut harness, group) = harness(limits);
        assert_eq!(fire(&mut harness, group, "spin", None), ["7 spin"]);
        assert_eq!(fire(&mut harness, group, "spin", None), ["7 spin"]);
        assert_eq!(fire(&mut harness, group, "forever", None), ["7 forever"]);
        assert_eq!(fired(&harness), ["forever"]);
    }

    #[test]
    fn a_default_trigger_joins_the_table_once_and_only_from_the_script() {
        let (mut harness, group) = harness(VmLimits::default());
        add_default_trigger(&mut harness.world, group, "b_removed").unwrap();
        let table = harness.world.get::<TriggerTable>(group).unwrap();
        assert_eq!(table.slot("b_removed").unwrap().count, 0);
        let again = add_default_trigger(&mut harness.world, group, "b_removed").unwrap_err();
        assert!(matches!(again, GroupError::TriggerExists { .. }), "{again}");
        let missing = add_default_trigger(&mut harness.world, group, "nope").unwrap_err();
        assert!(
            matches!(missing, GroupError::NoSuchTrigger { .. }),
            "{missing}"
        );
        let log = fire(&mut harness, group, "remove", None);
        assert_eq!(log, ["7 condition removed", "7 remover"]);
    }

    #[test]
    fn removing_a_suite_drops_a_default_trigger_it_lists_by_name() {
        let (mut harness, group) = harness(VmLimits::default());
        let held = |harness: &Harness| {
            let table = harness.world.get::<TriggerTable>(group).unwrap();
            table.slot("b_removed").is_some()
        };
        add_default_trigger(&mut harness.world, group, "b_removed").unwrap();
        remove_extra_suite(&mut harness.world, group, 2).unwrap();
        assert!(!held(&harness));

        add_default_trigger(&mut harness.world, group, "b_removed").unwrap();
        add_extra_suite(&mut harness.world, group, 2).unwrap();
        remove_extra_suite(&mut harness.world, group, 2).unwrap();
        assert!(!held(&harness));
    }

    #[test]
    fn going_to_the_main_suite_drops_a_default_trigger_it_does_not_list() {
        let (mut harness, group) = harness(VmLimits::default());
        add_default_trigger(&mut harness.world, group, "b_removed").unwrap();
        go_to_suite(&mut harness.world, group, 1).unwrap();
        let table = harness.world.get::<TriggerTable>(group).unwrap();
        assert!(table.slot("b_removed").is_none());
        assert!(table.slot("twice").is_some());
    }

    #[test]
    fn an_unknown_event_code_never_matches_a_trigger() {
        let (mut harness, group) = harness(VmLimits::default());
        let table = harness.world.get::<TriggerTable>(group).unwrap();
        assert!(table.slot("unknown").is_some());
        for kind in EventType::ALL {
            harness.raise(group, *kind, ScriptEvent::default());
        }
        assert!(!harness.log().contains(&"7 unknown".to_owned()));
    }
}
