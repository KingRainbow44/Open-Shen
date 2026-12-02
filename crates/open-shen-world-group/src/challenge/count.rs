//! The pack's `ChallengeCount` rows: counts no group trigger feeds, where the Lua is missing.

use open_shen_ecs::prelude::*;
use open_shen_lua::GroupScript;
use open_shen_resources::{ChallengeCount, ChallengeCountEvent, ChallengeCountRow, Table};
use open_shen_types::ConfigId;
use tracing::debug;

use crate::challenge::cond::Cond;
use crate::challenge::kind::CondKind;
use crate::challenge::{ChallengeSlots, all_indices, apply, slots, with_cond};
use crate::consts::EventType;
use crate::event::GroupEvent;
use crate::group::Group;
use crate::trigger::TriggerTable;

/// A die or state change, named by the member's monster or gadget id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Seen {
    event: ChallengeCountEvent,
    id: u32,
    state: Option<u32>,
}

/// Whose member the event is, seen from the challenge's group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Whose {
    Own,
    Other,
}

/// After a group handled `event`: its own challenges, then every other group's of the scene.
pub(crate) fn on_group_event(world: &mut World, group: Entity, event: &GroupEvent) {
    let Some(held) = world.get::<Group>(group) else {
        return;
    };
    let Some(seen) = seen(&held.script, event) else {
        return;
    };
    let scene = held.key.scene;

    let Some(data) = world.get_resource::<GameData>().map(|data| data.0.clone()) else {
        return;
    };
    let Some(rows) = data.try_dungeon().map(|dungeon| &dungeon.challenge_counts) else {
        return;
    };
    if rows.is_empty() {
        return;
    }

    count(world, group, rows, seen, Whose::Own);
    for other in challenge_groups(world, scene) {
        if other != group {
            count(world, other, rows, seen, Whose::Other);
        }
    }
}

/// `param1` names the member, except a state change's: the state in 1, the member in 2.
fn seen(script: &GroupScript, event: &GroupEvent) -> Option<Seen> {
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

    Some(Seen { event, id, state })
}

fn raises(count: &ChallengeCount, seen: Seen, whose: Whose) -> bool {
    let whose_matches = count.other_group == (whose == Whose::Other);
    let seen_matches = (count.event, count.param, count.state) == (seen.event, seen.id, seen.state);
    whose_matches && seen_matches
}

/// The scene's groups holding a challenge.
fn challenge_groups(world: &mut World, scene: Entity) -> Vec<Entity> {
    let mut query = world.query::<(Entity, &Group, &ChallengeSlots)>();
    query
        .iter(world)
        .filter(|(_, held, slots)| held.key.scene == scene && !slots.challenges.is_empty())
        .map(|(group, _, _)| group)
        .collect()
}

/// One count on the first trigger or Lua condition of each running challenge `seen` raises.
fn count(
    world: &mut World,
    group: Entity,
    rows: &Table<ChallengeCountRow>,
    seen: Seen,
    whose: Whose,
) {
    for index in all_indices(world, group) {
        let Some(challenge) = slots(world, group).and_then(|slots| slots.get(index)) else {
            continue;
        };
        let raised = rows
            .get(challenge.id.0)
            .is_some_and(|row| row.counts.iter().any(|count| raises(count, seen, whose)));
        let counted = challenge
            .conds
            .iter()
            .position(|cond| matches!(cond.kind, CondKind::Trigger | CondKind::Lua));
        let Some(position) = counted.filter(|_| raised && challenge.start_ms.is_some()) else {
            continue;
        };
        if fed_by_its_triggers(world, group, &challenge.conds[position]) {
            continue;
        }

        let Some(effects) = with_cond(world, group, index, position, Cond::on_table_count) else {
            continue;
        };
        debug!("challenge {} of {group} counted by {seen:?}", index.0);
        apply(world, group, index, position, effects);
    }
}

/// A trigger of the group's own that `cond` counts already feeds it.
fn fed_by_its_triggers(world: &World, group: Entity, cond: &Cond) -> bool {
    let Some(table) = world.get::<TriggerTable>(group) else {
        return false;
    };
    table.scripts().any(|script| {
        let event = u32::try_from(script.event).unwrap_or(0);
        cond.counts_trigger(&[event], script.tag.as_deref().unwrap_or_default())
    })
}

#[cfg(test)]
mod tests {
    use open_shen_lua::ScriptEvent;
    use open_shen_proto::game::ChallengeDataNotify;
    use open_shen_types::Vec3;

    use super::*;
    use crate::challenge::{
        ChallengeFinished, ChallengeId, ChallengeIndex, ChallengeResult, begin,
    };
    use crate::testing::{Harness, OWNER, Setup};

    const SPOT: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    const TRIGGER_FED: u32 = 22;
    const LUA_FED: u32 = 23;
    const OTHER_GROUP_FED: u32 = 24;
    /// The state the test row 22 counts gadget 42 entering.
    const COUNTED_STATE: i64 = 201;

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

    /// A group whose own trigger counts its challenge, tag 7 on any gadget death.
    const COUNTING: &str = r#"
gadgets = { { config_id = 1, gadget_id = 41, pos = { x = 154, y = 0, z = 150 }, level = 1 } }
triggers = {
    { config_id = 11, name = "smashed", event = EventType.EVENT_ANY_GADGET_DIE, source = "", trigger_count = 0, tag = "7" },
}
init_config = { suite = 1 }
suites = { { gadgets = { 1 }, triggers = { "smashed" }, rand_weight = 100 } }
"#;

    struct Groups {
        harness: Harness,
        stub: Entity,
        neighbour: Entity,
        counting: Entity,
    }

    fn groups() -> Groups {
        let setup = Setup {
            groups: &[(8, SPOT, STUB), (9, SPOT, NEIGHBOUR), (10, SPOT, COUNTING)],
            ..Setup::default()
        };
        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, SPOT);
        harness.avatar(OWNER, scene, SPOT);
        harness.tick();
        let loaded = |id| harness.group(scene, id).expect("loaded around the anchor");
        let (stub, neighbour, counting) = (loaded(8), loaded(9), loaded(10));
        Groups {
            harness,
            stub,
            neighbour,
            counting,
        }
    }

    impl Groups {
        fn begin(&mut self, group: Entity, id: u32, params: &[u32]) {
            let (index, id) = (ChallengeIndex(1), ChallengeId(id));
            begin(&mut self.harness.world, group, index, id, params.to_vec()).unwrap();
            self.harness.settle();
            self.harness.sent::<ChallengeDataNotify>();
        }

        fn gadget_died(&mut self, group: Entity, config: i64) {
            let evt = ScriptEvent {
                param1: config,
                ..ScriptEvent::default()
            };
            self.harness.raise(group, EventType::AnyGadgetDie, evt);
        }

        fn monster_died(&mut self, group: Entity, config: i64) {
            let evt = ScriptEvent {
                param1: config,
                ..ScriptEvent::default()
            };
            self.harness.raise(group, EventType::AnyMonsterDie, evt);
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

    fn count(event: ChallengeCountEvent, param: u32, state: Option<u32>) -> ChallengeCount {
        ChallengeCount {
            event,
            param,
            state,
            other_group: false,
        }
    }

    fn seen(event: ChallengeCountEvent, id: u32, state: Option<u32>) -> Seen {
        Seen { event, id, state }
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

        assert!(raises(&died, gadget_died, Whose::Own));
        assert!(!raises(&died, another_gadget_died, Whose::Own));
        assert!(!raises(&died, monster_died, Whose::Own));
        assert!(raises(&state, entered, Whose::Own));
        assert!(!raises(&state, entered_another, Whose::Own));
    }

    #[test]
    fn an_other_group_count_matches_only_another_group_s_member() {
        let own = count(ChallengeCountEvent::MonsterDie, 43, None);
        let other = ChallengeCount {
            other_group: true,
            ..own
        };
        let died = seen(ChallengeCountEvent::MonsterDie, 43, None);

        assert!(raises(&own, died, Whose::Own));
        assert!(!raises(&own, died, Whose::Other));
        assert!(raises(&other, died, Whose::Other));
        assert!(!raises(&other, died, Whose::Own));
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
    fn another_group_s_member_counts_only_toward_an_other_group_count() {
        let mut groups = groups();
        let (stub, neighbour) = (groups.stub, groups.neighbour);
        groups.begin(stub, OTHER_GROUP_FED, &[0, 0, 3]);

        groups.gadget_died(stub, 1);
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
}
