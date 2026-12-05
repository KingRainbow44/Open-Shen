//! The pack's `ChallengeCount` rows: counts a group's own triggers and Lua leave unmade.

use open_shen_ecs::prelude::*;
use open_shen_resources::{ChallengeCount, ChallengeCountEvent, ChallengeCountRow, Table};
use open_shen_types::{ConfigId, GroupId};
use tracing::debug;

use crate::challenge::cond::Cond;
use crate::challenge::kind::CondKind;
use crate::challenge::{Challenge, ChallengeIndex, apply, slots, with_cond};
use crate::consts::EventType;
use crate::event::GroupEvent;
use crate::group::{Group, GroupIndex};
use crate::trigger::TriggerTable;

/// A die or state change, named by the member's monster or gadget id and its group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Seen {
    event: ChallengeCountEvent,
    id: u32,
    state: Option<u32>,
    group: GroupId,
}

/// One count an event raises, taken before the member's group handles the event.
pub(crate) struct Raised {
    group: Entity,
    index: ChallengeIndex,
    trans_no: String,
    position: usize,
    before: Option<u32>,
}

/// Before a group handles `event`: the counts it raises on the scene's running challenges.
pub(crate) fn raised_by(world: &World, group: Entity, event: &GroupEvent) -> Vec<Raised> {
    let rows = world
        .get_resource::<GameData>()
        .and_then(|data| data.0.try_dungeon())
        .map(|dungeon| &dungeon.challenge_counts)
        .filter(|rows| !rows.is_empty());
    let (Some(rows), Some(held)) = (rows, world.get::<Group>(group)) else {
        return Vec::new();
    };
    let Some(seen) = seen(held, event).filter(|seen| named(rows, *seen)) else {
        return Vec::new();
    };

    let groups = world.resource::<GroupIndex>().of_scene(held.key.scene);

    groups
        .into_iter()
        .flat_map(|(_, challenge_group)| raised_in(world, challenge_group, rows, seen))
        .collect()
}

/// After the group handled it: each count its own triggers and Lua did not make for it.
pub(crate) fn feed(world: &mut World, raised: Vec<Raised>) {
    for count in raised {
        if !unmoved(world, &count) {
            continue;
        }
        let (group, index, position) = (count.group, count.index, count.position);
        let run = (index, count.trans_no.as_str());
        let Some(effects) = with_cond(world, group, run, position, Cond::on_table_count) else {
            continue;
        };
        debug!("challenge {} of {group} counted from the table", index.0);
        apply(world, group, run, position, effects);
    }
}

/// Still the run `count` was taken from, its condition unmoved by the group's triggers or Lua.
fn unmoved(world: &World, count: &Raised) -> bool {
    slots(world, count.group)
        .and_then(|slots| slots.get(count.index))
        .filter(|challenge| challenge.trans_no == count.trans_no)
        .and_then(|challenge| challenge.conds.get(count.position))
        .is_some_and(|cond| cond.notify_value() == count.before)
}

/// The counts `seen` raises on `group`'s running challenges, one per condition.
fn raised_in(
    world: &World,
    group: Entity,
    rows: &Table<ChallengeCountRow>,
    seen: Seen,
) -> Vec<Raised> {
    let (Some(held), Some(slots)) = (world.get::<Group>(group), slots(world, group)) else {
        return Vec::new();
    };
    let running = slots
        .challenges
        .values()
        .filter(|run| run.start_ms.is_some());

    let mut raised: Vec<Raised> = Vec::new();
    for challenge in running {
        let Some(row) = rows.get(challenge.id.0) else {
            continue;
        };
        let positions = row
            .counts
            .iter()
            .filter(|count| raises(count, seen, held.key.group))
            .filter_map(|count| counted_cond(challenge, count.param_index));
        for position in positions {
            let cond = &challenge.conds[position];
            let repeated = raised
                .iter()
                .any(|done| done.index == challenge.index && done.position == position);
            if repeated || fed_on_another_event(world, group, cond, seen.event) {
                continue;
            }
            raised.push(Raised {
                group,
                index: challenge.index,
                trans_no: challenge.trans_no.clone(),
                position,
                before: cond.notify_value(),
            });
        }
    }

    raised
}

/// The `Trigger` or `Lua` condition at `param_index`; no challenge type composes two.
fn counted_cond(challenge: &Challenge, param_index: u32) -> Option<usize> {
    challenge.conds.iter().position(|cond| {
        matches!(cond.kind, CondKind::Trigger | CondKind::Lua) && cond.param_index == param_index
    })
}

/// A trigger of the group's own counts `cond` on another event than the member's, raised later.
fn fed_on_another_event(
    world: &World,
    group: Entity,
    cond: &Cond,
    member: ChallengeCountEvent,
) -> bool {
    let Some(table) = world.get::<TriggerTable>(group) else {
        return false;
    };
    let member = i64::from(event_type(member).code());
    table.scripts().any(|script| {
        let event = u32::try_from(script.event).unwrap_or(0);
        let tag = script.tag.as_deref().unwrap_or_default();
        script.event != member && cond.counts_trigger(&[event], tag)
    })
}

fn event_type(event: ChallengeCountEvent) -> EventType {
    match event {
        ChallengeCountEvent::MonsterDie => EventType::AnyMonsterDie,
        ChallengeCountEvent::GadgetDie => EventType::AnyGadgetDie,
        ChallengeCountEvent::GadgetState => EventType::GadgetStateChange,
    }
}

/// `param1` names the member, except a state change's: the state in 1, the member in 2.
fn seen(held: &Group, event: &GroupEvent) -> Option<Seen> {
    let script = &held.script;
    let evt = &event.evt;
    let config = |param: i64| ConfigId(u32::try_from(param).unwrap_or(0));
    let gadget_id = |param: i64| {
        let config = config(param);
        let gadget = script
            .gadgets
            .iter()
            .find(|gadget| gadget.config_id == config)?;
        Some(gadget.gadget_id.0)
    };
    let (event, id, state) = match event.kind {
        EventType::AnyMonsterDie => {
            let config = config(evt.param1);
            let monster = script
                .monsters
                .iter()
                .find(|monster| monster.config_id == config)?;
            (ChallengeCountEvent::MonsterDie, monster.monster_id.0, None)
        }
        EventType::AnyGadgetDie => (ChallengeCountEvent::GadgetDie, gadget_id(evt.param1)?, None),
        EventType::GadgetStateChange => {
            let state = u32::try_from(evt.param1).ok()?;
            let id = gadget_id(evt.param2)?;
            (ChallengeCountEvent::GadgetState, id, Some(state))
        }
        _ => return None,
    };

    Some(Seen {
        event,
        id,
        state,
        group: held.key.group,
    })
}

fn names(count: &ChallengeCount, seen: Seen) -> bool {
    (count.event, count.param, count.state) == (seen.event, seen.id, seen.state)
}

/// `count` raised by `seen`, on a challenge of `challenge_group`.
fn raises(count: &ChallengeCount, seen: Seen, challenge_group: GroupId) -> bool {
    let member_group = count.other_group.unwrap_or(challenge_group);
    names(count, seen) && seen.group == member_group
}

fn named(rows: &Table<ChallengeCountRow>, seen: Seen) -> bool {
    rows.iter()
        .any(|row| row.counts.iter().any(|count| names(count, seen)))
}

#[cfg(test)]
mod tests {
    use open_shen_lua::ScriptEvent;
    use open_shen_proto::game::ChallengeDataNotify;
    use open_shen_types::Vec3;

    use super::*;
    use crate::challenge::{ChallengeFinished, ChallengeId, ChallengeResult, add_progress, begin};
    use crate::event::GroupTarget;
    use crate::testing::{Harness, OWNER, Setup};

    const SPOT: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    const TRIGGER_FED: u32 = 22;
    const LUA_FED: u32 = 23;
    const OTHER_GROUP_FED: u32 = 24;
    const AVOID_FED: u32 = 25;
    const INDEX: ChallengeIndex = ChallengeIndex(1);
    /// The state the test row 22 counts gadget 42 entering.
    const COUNTED_STATE: i64 = 201;
    const OWN: GroupId = GroupId(8);
    const NEIGHBOUR_GROUP: GroupId = GroupId(9);

    /// A group whose Lua holds members and nothing else.
    const STUB: &str = r#"
monsters = { { config_id = 3, monster_id = 43, pos = { x = 150, y = 0, z = 150 }, level = 1 } }
gadgets = {
    { config_id = 1, gadget_id = 41, pos = { x = 151, y = 0, z = 150 }, level = 1 },
    { config_id = 2, gadget_id = 42, pos = { x = 152, y = 0, z = 150 }, level = 1 },
}
init_config = { suite = 1 }
suites = { { monsters = { 3 }, gadgets = { 1, 2 }, rand_weight = 100 } }
"#;

    const NEIGHBOUR: &str = r#"
gadgets = { { config_id = 1, gadget_id = 41, pos = { x = 153, y = 0, z = 150 }, level = 1 } }
init_config = { suite = 1 }
suites = { { gadgets = { 1 }, rand_weight = 100 } }
"#;

    /// Its own trigger counts its challenge, tag 7 on the death of gadget 1 alone.
    const COUNTING: &str = r#"
gadgets = {
    { config_id = 1, gadget_id = 41, pos = { x = 154, y = 0, z = 150 }, level = 1 },
    { config_id = 2, gadget_id = 41, pos = { x = 155, y = 0, z = 150 }, level = 1 },
}
triggers = {
    { config_id = 11, name = "smashed", event = EventType.EVENT_ANY_GADGET_DIE, source = "", condition = "condition_first", trigger_count = 0, tag = "7" },
}
init_config = { suite = 1 }
suites = { { gadgets = { 1, 2 }, triggers = { "smashed" }, rand_weight = 100 } }
function condition_first(context, evt) return evt.param1 == 1 end
"#;

    /// Its own trigger counts its challenge on a variable change, tag 8.
    const VARIABLE: &str = r#"
gadgets = { { config_id = 1, gadget_id = 41, pos = { x = 156, y = 0, z = 150 }, level = 1 } }
triggers = {
    { config_id = 11, name = "counted", event = EventType.EVENT_VARIABLE_CHANGE, source = "smashed", trigger_count = 0, tag = "8" },
}
init_config = { suite = 1 }
suites = { { gadgets = { 1 }, triggers = { "counted" }, rand_weight = 100 } }
"#;

    struct Groups {
        harness: Harness,
        stub: Entity,
        neighbour: Entity,
        counting: Entity,
        variable: Entity,
    }

    fn groups() -> Groups {
        let setup = Setup {
            groups: &[
                (8, SPOT, STUB),
                (9, SPOT, NEIGHBOUR),
                (10, SPOT, COUNTING),
                (11, SPOT, VARIABLE),
            ],
            ..Setup::default()
        };
        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, SPOT);
        harness.avatar(OWNER, scene, SPOT);
        harness.tick();

        let loaded = |id| harness.group(scene, id).expect("loaded around the anchor");
        let (stub, neighbour) = (loaded(8), loaded(9));
        let (counting, variable) = (loaded(10), loaded(11));

        Groups {
            harness,
            stub,
            neighbour,
            counting,
            variable,
        }
    }

    impl Groups {
        fn begin(&mut self, group: Entity, id: u32, params: &[u32]) {
            let id = ChallengeId(id);
            begin(&mut self.harness.world, group, INDEX, id, params.to_vec()).unwrap();
            self.harness.settle();
            self.harness.sent::<ChallengeDataNotify>();
        }

        fn gadget_died(&mut self, group: Entity, config: i64) {
            self.harness
                .raise(group, EventType::AnyGadgetDie, died(config));
        }

        fn monster_died(&mut self, group: Entity, config: i64) {
            self.harness
                .raise(group, EventType::AnyMonsterDie, died(config));
        }

        fn gadget_state(&mut self, group: Entity, config: i64, state: i64) {
            let evt = ScriptEvent {
                param1: state,
                param2: config,
                ..ScriptEvent::default()
            };
            self.harness.raise(group, EventType::GadgetStateChange, evt);
        }

        fn counted(&mut self) -> Vec<u32> {
            let sent = self.harness.sent::<ChallengeDataNotify>();
            sent.into_iter().map(|(_, notify)| notify.value).collect()
        }

        fn results(&self) -> Vec<ChallengeResult> {
            let finished = self.harness.events::<ChallengeFinished>();
            finished.into_iter().map(|done| done.result).collect()
        }
    }

    fn died(config: i64) -> ScriptEvent {
        ScriptEvent {
            param1: config,
            ..ScriptEvent::default()
        }
    }

    fn count(event: ChallengeCountEvent, param: u32, state: Option<u32>) -> ChallengeCount {
        ChallengeCount {
            event,
            param,
            state,
            param_index: 1,
            other_group: None,
        }
    }

    fn seen(event: ChallengeCountEvent, id: u32, state: Option<u32>) -> Seen {
        Seen {
            event,
            id,
            state,
            group: OWN,
        }
    }

    #[test]
    fn a_count_matches_its_event_its_id_and_its_state() {
        let died = count(ChallengeCountEvent::GadgetDie, 41, None);
        let state = count(ChallengeCountEvent::GadgetState, 42, Some(201));
        let gadget_died = seen(ChallengeCountEvent::GadgetDie, 41, None);
        let another_gadget_died = seen(ChallengeCountEvent::GadgetDie, 42, None);
        let monster_died = seen(ChallengeCountEvent::MonsterDie, 41, None);
        let entered = seen(ChallengeCountEvent::GadgetState, 42, Some(201));
        let entered_another = seen(ChallengeCountEvent::GadgetState, 42, Some(202));

        assert!(raises(&died, gadget_died, OWN));
        assert!(!raises(&died, another_gadget_died, OWN));
        assert!(!raises(&died, monster_died, OWN));
        assert!(raises(&state, entered, OWN));
        assert!(!raises(&state, entered_another, OWN));
    }

    #[test]
    fn an_other_group_count_matches_only_a_member_of_the_group_it_names() {
        let own = count(ChallengeCountEvent::MonsterDie, 43, None);
        let other = ChallengeCount {
            other_group: Some(NEIGHBOUR_GROUP),
            ..own
        };
        let died_at_home = seen(ChallengeCountEvent::MonsterDie, 43, None);
        let died_next_door = Seen {
            group: NEIGHBOUR_GROUP,
            ..died_at_home
        };
        let died_elsewhere = Seen {
            group: GroupId(10),
            ..died_at_home
        };

        assert!(raises(&own, died_at_home, OWN));
        assert!(!raises(&own, died_next_door, OWN));
        assert!(raises(&other, died_next_door, OWN));
        assert!(!raises(&other, died_elsewhere, OWN));
        assert!(!raises(&other, died_at_home, OWN));
    }

    #[test]
    fn a_stub_group_s_challenge_counts_its_gadget_s_death_and_state() {
        let mut groups = groups();
        let stub = groups.stub;
        groups.begin(stub, TRIGGER_FED, &[0, 0, 3]);

        groups.gadget_died(stub, 1);
        assert_eq!(groups.counted(), [1]);
        groups.gadget_state(stub, 2, COUNTED_STATE + 1);
        groups.monster_died(stub, 3);
        groups.gadget_died(stub, 2);
        assert!(groups.counted().is_empty());
        groups.gadget_state(stub, 2, COUNTED_STATE);
        assert_eq!(groups.counted(), [2]);
        assert!(groups.results().is_empty());

        groups.gadget_died(stub, 1);
        assert_eq!(groups.counted(), [3]);
        assert_eq!(groups.results(), [ChallengeResult::Success]);
    }

    #[test]
    fn a_lua_count_challenge_counts_its_monster_s_death() {
        let mut groups = groups();
        let stub = groups.stub;
        groups.begin(stub, LUA_FED, &[2]);

        groups.monster_died(stub, 3);
        groups.gadget_died(stub, 1);
        assert_eq!(groups.counted(), [1]);
        groups.monster_died(stub, 3);
        assert_eq!(groups.counted(), [2]);
        assert_eq!(groups.results(), [ChallengeResult::Success]);
    }

    #[test]
    fn only_the_named_group_s_member_counts_toward_an_other_group_count() {
        let mut groups = groups();
        let (stub, neighbour, counting) = (groups.stub, groups.neighbour, groups.counting);
        groups.begin(stub, OTHER_GROUP_FED, &[0, 0, 3]);

        groups.gadget_died(stub, 1);
        groups.gadget_died(counting, 2);
        assert!(groups.counted().is_empty());
        groups.gadget_died(neighbour, 1);
        assert_eq!(groups.counted(), [1]);
    }

    #[test]
    fn an_own_group_count_ignores_another_group_s_member() {
        let mut groups = groups();
        let (stub, neighbour) = (groups.stub, groups.neighbour);
        groups.begin(stub, TRIGGER_FED, &[0, 0, 3]);

        groups.gadget_died(neighbour, 1);
        assert!(groups.counted().is_empty());
    }

    #[test]
    fn a_group_whose_trigger_counts_the_challenge_is_counted_once() {
        let mut groups = groups();
        let counting = groups.counting;
        let any_gadget_die = EventType::AnyGadgetDie.code();
        groups.begin(counting, TRIGGER_FED, &[any_gadget_die, 7, 3]);

        groups.gadget_died(counting, 1);
        assert_eq!(groups.counted(), [1]);
    }

    #[test]
    fn a_member_its_group_s_trigger_condition_refuses_is_counted_by_the_table() {
        let mut groups = groups();
        let counting = groups.counting;
        let any_gadget_die = EventType::AnyGadgetDie.code();
        groups.begin(counting, TRIGGER_FED, &[any_gadget_die, 7, 3]);

        groups.gadget_died(counting, 2);
        assert_eq!(groups.counted(), [1]);
        groups.gadget_died(counting, 1);
        assert_eq!(groups.counted(), [2]);
    }

    #[test]
    fn a_group_whose_trigger_counts_another_event_is_left_to_that_trigger() {
        let mut groups = groups();
        let variable = groups.variable;
        let variable_change = EventType::VariableChange.code();
        groups.begin(variable, TRIGGER_FED, &[variable_change, 8, 3]);

        groups.gadget_died(variable, 1);
        assert!(groups.counted().is_empty());
    }

    #[test]
    fn lua_progress_on_the_same_event_is_not_counted_again() {
        let mut groups = groups();
        let stub = groups.stub;
        groups.begin(stub, LUA_FED, &[3]);
        let event = GroupEvent::new(EventType::AnyMonsterDie, GroupTarget::Group(stub), died(3));

        let raised = raised_by(&groups.harness.world, stub, &event);
        add_progress(&mut groups.harness.world, stub, INDEX, 1).unwrap();
        feed(&mut groups.harness.world, raised);
        groups.harness.settle();

        assert_eq!(groups.counted(), [1]);
    }

    #[test]
    fn the_event_that_starts_a_challenge_does_not_count_toward_it() {
        let mut groups = groups();
        let stub = groups.stub;
        let event = GroupEvent::new(EventType::AnyGadgetDie, GroupTarget::Group(stub), died(1));

        let raised = raised_by(&groups.harness.world, stub, &event);
        groups.begin(stub, TRIGGER_FED, &[0, 0, 3]);
        feed(&mut groups.harness.world, raised);
        groups.harness.settle();
        assert!(groups.counted().is_empty());

        groups.gadget_died(stub, 1);
        assert_eq!(groups.counted(), [1]);
    }

    #[test]
    fn a_finished_challenge_counts_no_more() {
        let mut groups = groups();
        let stub = groups.stub;
        groups.begin(stub, TRIGGER_FED, &[0, 0, 1]);

        groups.gadget_died(stub, 1);
        assert_eq!(groups.counted(), [1]);
        groups.gadget_died(stub, 1);
        assert!(groups.counted().is_empty());
        assert_eq!(groups.results(), [ChallengeResult::Success]);
    }

    #[test]
    fn a_count_feeds_the_condition_its_param_index_names() {
        let mut groups = groups();
        let stub = groups.stub;
        groups.begin(stub, AVOID_FED, &[0, 0, 2, 0, 0, 2]);

        groups.monster_died(stub, 3);
        assert_eq!(groups.counted(), [1]);
        groups.gadget_died(stub, 1);
        assert!(groups.counted().is_empty());

        let world = &groups.harness.world;
        let challenge = slots(world, stub)
            .and_then(|slots| slots.get(INDEX))
            .unwrap();
        let (avoided, succeeded) = (&challenge.conds[0], &challenge.conds[1]);
        assert_eq!((avoided.param_index, avoided.notify_value()), (1, Some(1)));
        assert_eq!(
            (succeeded.param_index, succeeded.notify_value()),
            (0, Some(1))
        );
    }
}
