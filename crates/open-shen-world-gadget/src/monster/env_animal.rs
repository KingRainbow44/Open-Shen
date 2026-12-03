//! Official `MonsterEnvAnimalComp`: catching a crab, frog or lizard through `GadgetInteractReq`.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::Retcode;
use open_shen_resources::AnimalEntity;
use open_shen_types::{GadgetId, Uid};
use open_shen_world_scene::entity::despawn_entities;

use crate::gadget::{PICKUP, notify_dead, record_left};
use crate::interact::{
    InteractEffect, InteractKind, InteractOp, InteractPlan, InteractReward, ItemLimit, within_reach,
};
use crate::monster::{Monster, MonsterKind, leaving_with};

/// Any monster but an env animal answers `FAIL`, as official `Monster::interact` with no taker.
pub(crate) fn plan(
    world: &World,
    player: Entity,
    uid: Uid,
    monster: Entity,
    op: InteractOp,
) -> Result<InteractPlan, Retcode> {
    within_reach(world, player, monster)?;
    let held = world
        .get::<Monster>(monster)
        .ok_or(Retcode::ENTITY_NOT_EXIST)?;
    if held.kind != MonsterKind::EnvAnimal {
        return Err(Retcode::FAIL);
    }
    let mut plan = InteractPlan {
        uid,
        gadget: monster,
        gadget_id: GadgetId(0),
        kind: InteractKind::EnvAnimal,
        op,
        cost: None,
        reward: InteractReward::None,
        effect: InteractEffect::None,
        chain_buff: None,
    };
    if op == InteractOp::Start {
        return Ok(plan);
    }
    let data = world.resource::<GameData>().0.clone();
    let key = (AnimalEntity::Monster, held.monster_id.0);
    let row = data
        .monster()
        .env_animal_gathers
        .get(key)
        .ok_or(Retcode::FAIL)?;
    let items = row
        .gather_items
        .iter()
        .filter(|item| item.count > 0)
        .copied()
        .collect();
    plan.reward = InteractReward::Items {
        items,
        limit: ItemLimit::EnvAnimal,
    };
    plan.effect = InteractEffect::Capture;
    Ok(plan)
}

/// Dead until a refresh, as official `Group::delEntity`, but no kill event.
pub(crate) fn capture(world: &mut World, monster: Entity) {
    record_left(world, monster);
    notify_dead(world, monster);
    let leaving = leaving_with(world, monster);
    despawn_entities(world, &leaving, PICKUP);
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{
        DropHintNotify, LifeStateChangeNotify, SceneEntityDisappearNotify, VisionType,
    };
    use open_shen_types::{ConfigId, GadgetId, ItemCount, LifeState, MonsterId, Vec3};
    use open_shen_world_group::group::{Group, MemberKind};
    use open_shen_world_group::load::{UnloadReason, unload_group};
    use open_shen_world_group::records::GroupRecords;
    use open_shen_world_group::suite::{ChestRecords, set_suite};
    use open_shen_world_scene::entity::Transform;

    use super::*;
    use crate::interact::{
        self, EnvAnimalCaught, GadgetInteracted, InteractEffect, InteractKind, InteractReward,
        ItemLimit,
    };
    use crate::monster::death::MonsterDied;
    use crate::testing::{HILI, Harness, LIZARD, LIZARD_TAIL, OWNER, ROWLESS_ANIMAL};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    fn group(monster_id: MonsterId) -> String {
        format!(
            "monsters = {{ {{ config_id = 1, monster_id = {monster_id}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             triggers = {{ {{ config_id = 11, name = \"died\", \
               event = EventType.EVENT_ANY_MONSTER_DIE, source = \"\", \
               action = \"action_died\", trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1 }}, triggers = {{ \"died\" }}, rand_weight = 100 }} }}\n\
             function action_died(context, evt) Record(context, \"died \" .. evt.param1) end\n"
        )
    }

    fn loaded(monster_id: MonsterId) -> (Harness, Entity, Entity) {
        let source = group(monster_id);
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let monster = harness.monster(group, 1).expect("spawned by the builder");
        harness.log();
        harness.sent::<SceneEntityDisappearNotify>();
        (harness, group, monster)
    }

    fn try_catch(
        harness: &Harness,
        monster: Entity,
        op: InteractOp,
    ) -> Result<InteractPlan, Retcode> {
        let player = harness.player(OWNER);
        let id = harness.entity_id(monster);
        interact::plan(&harness.world, player, id, op)
    }

    #[test]
    fn catching_an_env_animal_plans_its_gather_items() {
        let (harness, _, lizard) = loaded(LIZARD);
        let planned = try_catch(&harness, lizard, InteractOp::Finish).unwrap();
        assert_eq!(planned.kind, InteractKind::EnvAnimal);
        assert_eq!(planned.effect, InteractEffect::Capture);
        assert_eq!(planned.gadget, lizard);
        assert_eq!(planned.gadget_id, GadgetId(0));
        let tail = ItemCount {
            item: LIZARD_TAIL,
            count: 1,
        };
        let expected = InteractReward::Items {
            items: vec![tail],
            limit: ItemLimit::EnvAnimal,
        };
        assert_eq!(planned.reward, expected);
        let started = try_catch(&harness, lizard, InteractOp::Start).unwrap();
        assert_eq!(started.effect, InteractEffect::None);
        assert_eq!(started.reward, InteractReward::None);
    }

    #[test]
    fn catching_an_env_animal_removes_it_with_a_pickup_and_records_no_kill() {
        let (mut harness, group, lizard) = loaded(LIZARD);
        let id = harness.entity_id(lizard);
        let planned = try_catch(&harness, lizard, InteractOp::Finish).unwrap();
        interact::apply(&mut harness.world, planned);
        assert!(harness.world.get_entity(lizard).is_err());
        assert!(harness.monster(group, 1).is_none());
        let died = harness.sent::<LifeStateChangeNotify>();
        assert_eq!(died.len(), 1);
        assert_eq!(
            (died[0].1.entity_id, died[0].1.life_state),
            (id.raw(), LifeState::Dead.code())
        );
        let gone = harness.sent::<SceneEntityDisappearNotify>();
        assert_eq!(gone.len(), 1);
        assert_eq!(gone[0].1.entity_list, [id.raw()]);
        assert_eq!(gone[0].1.disappear_type, VisionType::PICKUP);
        harness.settle();
        assert!(harness.log().is_empty());
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(records.dead.contains(&(MemberKind::Monster, ConfigId(1))));
        assert!(records.oneoff_dead.is_empty());
        assert!(harness.events::<MonsterDied>().is_empty());
        assert!(harness.events::<GadgetInteracted>().is_empty());
    }

    #[test]
    fn a_caught_env_animal_tells_its_catcher_its_monster_id() {
        let (mut harness, _, lizard) = loaded(LIZARD);
        let planned = try_catch(&harness, lizard, InteractOp::Finish).unwrap();
        interact::apply(&mut harness.world, planned);
        harness.settle();

        let caught = EnvAnimalCaught {
            uid: OWNER,
            animal_id: LIZARD.0,
        };
        assert_eq!(harness.events::<EnvAnimalCaught>(), [caught]);
    }

    #[test]
    fn a_caught_env_animal_hints_its_items_to_the_catcher_at_its_position() {
        let (mut harness, _, lizard) = loaded(LIZARD);
        let at = harness.world.get::<Transform>(lizard).unwrap().pos;
        let planned = try_catch(&harness, lizard, InteractOp::Finish).unwrap();
        interact::apply(&mut harness.world, planned);

        let hints = harness.sent::<DropHintNotify>();
        let [(to, hint)] = &hints[..] else {
            panic!("one drop hint: {hints:?}");
        };
        assert_eq!(*to, Recipient::Player(OWNER));
        assert_eq!(hint.item_id_list, [LIZARD_TAIL.0]);
        assert_eq!(hint.position, Some(to_vector(at)));
    }

    #[test]
    fn a_caught_env_animal_stays_gone_through_a_reload_until_a_refresh() {
        let (mut harness, group, lizard) = loaded(LIZARD);
        let scene = harness.world.get::<Group>(group).unwrap().key.scene;
        let planned = try_catch(&harness, lizard, InteractOp::Finish).unwrap();
        interact::apply(&mut harness.world, planned);
        harness.settle();
        unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
        harness.settle();
        let group = match harness.group(scene, 7) {
            Some(group) => group,
            None => harness.load(scene, 7),
        };
        assert!(harness.monster(group, 1).is_none());
        set_suite(&mut harness.world, group, 1, ChestRecords::Keep).unwrap();
        harness.tick();
        assert!(harness.monster(group, 1).is_some());
    }

    #[test]
    fn a_monster_that_is_not_an_env_animal_refuses_with_fail() {
        let (harness, _, hili) = loaded(HILI);
        for op in [InteractOp::Start, InteractOp::Finish] {
            let refused = try_catch(&harness, hili, op).unwrap_err();
            assert_eq!(refused, Retcode::FAIL, "{op:?}");
        }
    }

    #[test]
    fn an_env_animal_without_a_monster_gather_row_refuses_with_fail() {
        let (harness, _, animal) = loaded(ROWLESS_ANIMAL);
        let refused = try_catch(&harness, animal, InteractOp::Finish).unwrap_err();
        assert_eq!(refused, Retcode::FAIL);
    }

    #[test]
    fn an_env_animal_beyond_the_reject_distance_answers_distance_long() {
        let source = group(LIZARD);
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let lizard = harness.monster(group, 1).expect("spawned by the builder");
        harness.walk(avatar, Vec3::new(150.0, 0.0, 200.5));
        let refused = try_catch(&harness, lizard, InteractOp::Finish).unwrap_err();
        assert_eq!(refused, Retcode::DISTANCE_LONG);
    }
}
