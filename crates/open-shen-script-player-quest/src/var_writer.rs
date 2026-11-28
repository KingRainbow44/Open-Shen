use open_shen_ecs::prelude::*;
use open_shen_player_quest::vars::{quest_global_var, set_global_var};
use open_shen_resources::{GroupVarEvent, GroupVarOp, GroupVarWriterRow};
use open_shen_types::GroupId;
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::GroupEvent;
use tracing::debug;

/// `GroupEventHooks`: matching rows write the world owner's var, as official Lua's quest writes go.
pub(crate) fn on_group_event(world: &mut World, group_id: GroupId, event: &GroupEvent) {
    let data = world.resource::<GameData>().0.clone();
    let rows = data.quest().group_var_writers.get(group_id);
    if rows.is_empty() {
        return;
    }

    let uid = world.resource::<WorldOwner>().uid;
    let Some(owner) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };

    for row in rows.iter().filter(|row| fires(row, event)) {
        let current = quest_global_var(world, owner, row.var_id);
        let value = match row.op {
            GroupVarOp::Set => row.value,
            GroupVarOp::Add => current.wrapping_add(row.value),
        };
        debug!(
            "group {} sets global var {} to {value}",
            group_id.0, row.var_id
        );
        set_global_var(world, owner, row.var_id, value);
    }
}

/// `evt.param1` is the member, except a gadget state change's: state in 1, member in 2.
fn fires(row: &GroupVarWriterRow, event: &GroupEvent) -> bool {
    let member = i64::from(row.config_id.0);
    let evt = &event.evt;
    match (row.event, event.kind) {
        (GroupVarEvent::GadgetState, EventType::GadgetStateChange) => {
            evt.param2 == member && evt.param1 == i64::from(row.param)
        }
        (GroupVarEvent::MonsterDie, EventType::AnyMonsterDie)
        | (GroupVarEvent::GadgetDie, EventType::AnyGadgetDie)
        | (GroupVarEvent::MonsterLive, EventType::AnyMonsterLive)
        | (GroupVarEvent::GadgetCreate, EventType::GadgetCreate) => evt.param1 == member,
        (GroupVarEvent::GroupLoad, EventType::GroupLoad) => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use open_shen_lua::ScriptEvent;
    use open_shen_player_quest::vars::quest_global_var;
    use open_shen_types::Uid;
    use open_shen_world_group::consts::EventType;

    use crate::testing::{GUEST, Harness, OWNER, WRITTEN_ON_LOAD};

    fn global(harness: &Harness, uid: Uid, key: u32) -> i32 {
        quest_global_var(&harness.world, harness.player(uid), key)
    }

    fn gadget_state(harness: &mut Harness, config_id: i64, state: i64) {
        let evt = ScriptEvent {
            param1: state,
            param2: config_id,
            ..ScriptEvent::default()
        };
        harness.raise(EventType::GadgetStateChange, evt);
    }

    fn on_member(harness: &mut Harness, kind: EventType, config_id: i64) {
        let evt = ScriptEvent {
            param1: config_id,
            ..ScriptEvent::default()
        };
        harness.raise(kind, evt);
    }

    #[test]
    fn a_gadget_entering_the_row_s_state_sets_the_owner_s_global_var() {
        let mut harness = Harness::new("");

        gadget_state(&mut harness, 5, 201);
        gadget_state(&mut harness, 5, 201);

        assert_eq!(global(&harness, OWNER, 7006702), 1);
    }

    #[test]
    fn another_state_or_another_gadget_writes_nothing() {
        let mut harness = Harness::new("");

        gadget_state(&mut harness, 5, 202);
        gadget_state(&mut harness, 701, 201);

        assert_eq!(global(&harness, OWNER, 7006702), 0);
        assert_eq!(global(&harness, OWNER, 90700002), 0);
    }

    #[test]
    fn an_add_row_adds_its_value_each_time_it_fires() {
        let mut harness = Harness::new("");

        gadget_state(&mut harness, 701, 202);
        gadget_state(&mut harness, 701, 202);

        assert_eq!(global(&harness, OWNER, 90700002), 2);
    }

    #[test]
    fn death_live_and_create_rows_match_the_member_the_event_names() {
        let mut harness = Harness::new("");

        on_member(&mut harness, EventType::AnyMonsterDie, 9);
        on_member(&mut harness, EventType::AnyGadgetDie, 5);
        on_member(&mut harness, EventType::AnyMonsterLive, 9);
        on_member(&mut harness, EventType::GadgetCreate, 701);

        assert_eq!(global(&harness, OWNER, 7609101), 1);
        assert_eq!(global(&harness, OWNER, 101), 2);
        assert_eq!(global(&harness, OWNER, 102), 3);
        assert_eq!(global(&harness, OWNER, 103), 4);
    }

    #[test]
    fn a_row_fires_only_on_its_own_event_kind() {
        let mut harness = Harness::new("");

        on_member(&mut harness, EventType::AnyGadgetDie, 9);
        on_member(&mut harness, EventType::AnyMonsterDie, 5);
        on_member(&mut harness, EventType::GadgetCreate, 9);

        for key in [7609101, 101, 102, 103] {
            assert_eq!(global(&harness, OWNER, key), 0, "{key}");
        }
    }

    #[test]
    fn a_group_load_row_writes_as_the_group_loads() {
        let harness = Harness::new("");

        assert_eq!(global(&harness, OWNER, WRITTEN_ON_LOAD), 5);
    }

    #[test]
    fn a_guest_s_event_writes_the_owner_s_var_and_leaves_the_guest_s() {
        let mut harness = Harness::new("");
        harness.add_guest();
        let scene = harness.scene();
        harness.enter(OWNER, scene);
        harness.enter(GUEST, scene);

        let evt = ScriptEvent {
            param1: 201,
            param2: 5,
            uid: Some(GUEST),
            ..ScriptEvent::default()
        };
        harness.raise(EventType::GadgetStateChange, evt);

        assert_eq!(global(&harness, OWNER, 7006702), 1);
        assert_eq!(global(&harness, GUEST, 7006702), 0);
    }
}
