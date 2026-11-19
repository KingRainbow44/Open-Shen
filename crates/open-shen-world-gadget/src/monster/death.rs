//! The death pipeline in official `Monster::onDie` order, without the combat and drop steps.

use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_types::{ConfigId, GroupId, MonsterId, Uid, Vec3};
use open_shen_world_group::challenge;
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::FromGroup;
use open_shen_world_group::records::{DeathKind, on_member_died};
use open_shen_world_scene::entity::{Transform, despawn_entities};
use open_shen_world_scene::ids::InScene;

use crate::gadget::DIE;
use crate::monster::{Monster, MonsterKind, with_weapons};

/// The kill event quests (`KillMonster`) and the watcher read; ids are 0 outside any group.
#[derive(Clone, Debug, PartialEq)]
pub struct MonsterDied {
    pub scene: Entity,
    pub pos: Vec3,
    pub killer: Option<Uid>,
    pub monster_id: MonsterId,
    pub group_id: GroupId,
    pub config_id: ConfigId,
    /// The killer, else the world owner, until 042's hate list names the engaged players.
    pub owners: Vec<Uid>,
    pub kind: MonsterKind,
}

impl Event for MonsterDied {}

/// Kills a living monster at once; a monster already gone or not in a scene is left alone.
pub fn kill_monster(world: &mut World, monster: Entity, killer: Option<Uid>) {
    let (Some(state), Some(in_scene)) = (
        world.get::<Monster>(monster).cloned(),
        world.get::<InScene>(monster).copied(),
    ) else {
        return;
    };
    let pos = world
        .get::<Transform>(monster)
        .map_or(Vec3::ZERO, |at| at.pos);
    let from = world.get::<FromGroup>(monster).copied();
    let owners = vec![killer.unwrap_or(world.resource::<WorldOwner>().uid)];
    let died = MonsterDied {
        scene: in_scene.scene,
        pos,
        killer,
        monster_id: state.monster_id,
        group_id: from.map_or(GroupId(0), |from| from.group_id),
        config_id: from.map_or(ConfigId(0), |from| from.config_id),
        owners,
        kind: state.kind,
    };
    emit(world, died);
    let event = |param2: i64| ScriptEvent {
        param1: from.map_or(0, |from| from.config_id.0.into()),
        param2,
        param4: state.kind.code().into(),
        source_eid: Some(in_scene.id),
        ..ScriptEvent::default()
    };
    let killer_uid = killer.map_or(0, |uid| uid.0.into());
    if let Some(from) = from {
        let before = event(killer_uid);
        let target = GroupTarget::Group(from.group);
        raise(
            world,
            GroupEvent::new(EventType::MonsterDieBeforeLeaveScene, target, before),
        );
    }
    if let Some(from) = from {
        challenge::on_monster_died(world, from);
    }
    let leaving = with_weapons(world, monster);
    despawn_entities(world, &leaving, DIE);
    let Some(from) = from else {
        return;
    };
    on_member_died(world, monster, from, DeathKind::Killed);
    // `param2` is official `kill_self_type`, none outside 043's kill-self.
    let died = ScriptEvent {
        uid: killer,
        ..event(0)
    };
    let target = GroupTarget::Group(from.group);
    raise(
        world,
        GroupEvent::new(EventType::AnyMonsterDie, target, died),
    );
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{SceneEntityDisappearNotify, VisionType};
    use open_shen_world_group::challenge::{ChallengeId, ChallengeIndex, begin};
    use open_shen_world_group::group::MemberKind;
    use open_shen_world_group::records::GroupRecords;
    use open_shen_world_group::spawn::{RemoveMode, remove_member};

    use super::*;
    use crate::testing::{HILI, Harness, OWNER, WEAPON_HILI};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    fn camp(monster_id: MonsterId) -> String {
        format!(
            "monsters = {{ {{ config_id = 1, monster_id = {monster_id}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }}, \
               {{ config_id = 2, monster_id = {HILI}, pos = {{ x = 150, y = 0, z = 155 }}, \
               level = 1 }} }}\n\
             triggers = {{ \
               {{ config_id = 11, name = \"before\", \
                 event = EventType.EVENT_MONSTER_DIE_BEFORE_LEAVE_SCENE, source = \"\", \
                 action = \"action_before\", trigger_count = 0 }}, \
               {{ config_id = 12, name = \"died\", event = EventType.EVENT_ANY_MONSTER_DIE, \
                 source = \"\", action = \"action_died\", trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1, 2 }}, triggers = {{ \"before\", \"died\" }}, \
               rand_weight = 100 }} }}\n\
             function action_before(context, evt) \
               Record(context, \"before \" .. evt.param1 .. \" \" .. evt.param4 .. \" \" .. evt.uid) end\n\
             function action_died(context, evt) \
               Record(context, \"died \" .. evt.param1 .. \" \" .. evt.param2 .. \" \" .. evt.param4 \
                 .. \" \" .. evt.uid) end\n"
        )
    }

    fn loaded(monster_id: MonsterId) -> (Harness, Entity, Entity) {
        let source = camp(monster_id);
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let monster = harness.monster(group, 1).expect("spawned by the builder");
        harness.log();
        harness.sent::<SceneEntityDisappearNotify>();
        (harness, group, monster)
    }

    #[test]
    fn a_killed_monster_raises_die_before_leave_scene_then_any_monster_die() {
        let (mut harness, _, monster) = loaded(HILI);
        kill_monster(&mut harness.world, monster, None);
        harness.settle();
        assert_eq!(harness.log(), ["7 before 1 1 0", "7 died 1 0 1 0"]);
    }

    #[test]
    fn a_killed_monster_disappears_with_its_weapons_as_a_death() {
        let (mut harness, group, monster) = loaded(WEAPON_HILI);
        let id = harness.entity_id(monster).raw();
        let weapon = harness.world.get::<Monster>(monster).unwrap().weapons[0];
        kill_monster(&mut harness.world, monster, Some(OWNER));
        assert!(harness.world.get_entity(monster).is_err());
        assert!(harness.world.get_entity(weapon).is_err());
        assert_eq!(harness.monster(group, 1), None);
        let gone: Vec<SceneEntityDisappearNotify> = harness
            .sent::<SceneEntityDisappearNotify>()
            .into_iter()
            .map(|(_, notify)| notify)
            .collect();
        assert_eq!(gone.len(), 1);
        assert_eq!(gone[0].entity_list, [id]);
        assert_eq!(gone[0].disappear_type, VisionType::DIE);
        assert!(harness.log().is_empty(), "group events wait for the settle");
    }

    #[test]
    fn a_killed_monster_is_recorded_dead_and_the_kill_event_names_its_owners() {
        let (mut harness, group, monster) = loaded(HILI);
        kill_monster(&mut harness.world, monster, None);
        harness.settle();
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(records.dead.contains(&(MemberKind::Monster, ConfigId(1))));
        let died = harness.events::<MonsterDied>();
        assert_eq!(died.len(), 1);
        assert_eq!(died[0].killer, None);
        assert_eq!(died[0].owners, [OWNER]);
        assert_eq!(
            (died[0].monster_id, died[0].group_id, died[0].config_id),
            (HILI, GroupId(7), ConfigId(1))
        );
        assert_eq!(died[0].pos, AT);
    }

    #[test]
    fn the_killer_owns_the_kill_and_rides_on_any_monster_die() {
        let (mut harness, _, monster) = loaded(HILI);
        kill_monster(&mut harness.world, monster, Some(OWNER));
        harness.settle();
        let died = harness.events::<MonsterDied>();
        assert_eq!(
            (died[0].killer, died[0].owners.as_slice()),
            (Some(OWNER), &[OWNER][..])
        );
        let owner = OWNER.0;
        assert_eq!(
            harness.log(),
            ["7 before 1 1 0".to_owned(), format!("7 died 1 0 1 {owner}")]
        );
    }

    #[test]
    fn kill_if_alive_kills_a_group_monster_through_the_pipeline() {
        let (mut harness, group, monster) = loaded(HILI);
        remove_member(&mut harness.world, monster, RemoveMode::KillIfAlive);
        harness.settle();
        assert_eq!(harness.monster(group, 1), None);
        assert_eq!(harness.log(), ["7 before 1 1 0", "7 died 1 0 1 0"]);
        assert_eq!(harness.events::<MonsterDied>().len(), 1);
    }

    #[test]
    fn a_second_kill_of_the_same_monster_does_nothing() {
        let (mut harness, _, monster) = loaded(HILI);
        kill_monster(&mut harness.world, monster, None);
        kill_monster(&mut harness.world, monster, None);
        harness.settle();
        assert_eq!(harness.events::<MonsterDied>().len(), 1);
        assert_eq!(harness.log().len(), 2);
    }

    #[test]
    fn a_challenge_counts_the_kill_of_the_last_member_in_sight() {
        let source = format!(
            "monsters = {{ {{ config_id = 1, monster_id = {HILI}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             triggers = {{ \
               {{ config_id = 11, name = \"won\", event = EventType.EVENT_CHALLENGE_SUCCESS, \
                 source = \"\", action = \"action_won\", trigger_count = 0 }}, \
               {{ config_id = 12, name = \"lost\", event = EventType.EVENT_CHALLENGE_FAIL, \
                 source = \"\", action = \"action_lost\", trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1 }}, triggers = {{ \"won\", \"lost\" }}, \
               rand_weight = 100 }} }}\n\
             function action_won(context, evt) Record(context, \"won\") end\n\
             function action_lost(context, evt) Record(context, \"lost\") end\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let monster = harness.monster(group, 1).expect("spawned by the builder");
        let (index, id) = (ChallengeIndex(1), ChallengeId(1));
        begin(&mut harness.world, group, index, id, vec![7, 1, 0, 0]).unwrap();
        harness.settle();
        harness.log();
        kill_monster(&mut harness.world, monster, None);
        harness.settle();
        assert_eq!(harness.log(), ["7 won"]);
    }
}
