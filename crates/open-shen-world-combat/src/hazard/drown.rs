//! `SceneEntityDrownReq`: a monster the client saw drown dies.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{Retcode, SceneEntityDrownReq, SceneEntityDrownRsp};
use open_shen_types::{EntityCategory, EntityId};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::EntityKind;
use open_shen_world_scene::ids::entity_by_id;
use tracing::debug;

use crate::hp::{Blocked, HpChange, HpOutcome, HpReason};
use crate::life::kill::{KillHooks, kill, on_killed};

/// Answers a drowned report without echoing `entity_id`.
///
/// The client resends until it dies.
pub(crate) fn on_drown(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SceneEntityDrownReq,
) -> SceneEntityDrownRsp {
    SceneEntityDrownRsp {
        retcode: drown(world, ctx.player, EntityId::from_raw(req.entity_id)).0,
        ..SceneEntityDrownRsp::default()
    }
}

/// Kills a drowned monster.
///
/// Avatars and gadgets answer `SUCC` untouched: an avatar drowns by its stamina.
fn drown(world: &mut World, player: Entity, id: EntityId) -> Retcode {
    let Some(scene) = world
        .get::<ScenePresence>(player)
        .map(|presence| presence.scene)
    else {
        return Retcode::FAIL;
    };

    let Some(entity) = entity_by_id(world, scene, id) else {
        return Retcode::ENTITY_NOT_EXIST;
    };

    let kind = world.get::<EntityKind>(entity).map(|kind| kind.0);
    if kind != Some(EntityCategory::Monster) {
        return Retcode::SUCC;
    }

    if is_boss(world, entity) {
        debug!("boss {id:?} reported drowned, left alive");
        return Retcode::SUCC;
    }

    let outcome = kill(world, entity, HpReason::SubDrawn, None);

    // No HP to take, so straight to the death pipeline that removes it with `VISION_DIE`.
    if outcome == HpOutcome::Unchanged(Blocked::NotACreature) {
        on_killed(world, entity, &HpChange::new(0.0, HpReason::SubDrawn));
    }

    Retcode::SUCC
}

pub(crate) fn is_boss(world: &World, monster: Entity) -> bool {
    world
        .get_resource::<KillHooks>()
        .and_then(|hooks| hooks.monster_is_boss)
        .is_some_and(|is_boss| is_boss(world, monster))
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game;
    use open_shen_types::{EntityCategory, FightProp, LifeState, PlayerDieType};
    use open_shen_world_scene::enter::ScenePresence;
    use open_shen_world_scene::entity::EntityKind;
    use open_shen_world_scene::ids::InScene;

    use super::*;
    use crate::life::Life;
    use crate::life::kill::{CreatureDied, KillHooks};
    use crate::props::FightProps;
    use crate::props::testing::with_base;
    use crate::testing::{OWNER, Scene};

    fn drown_rsp(scene: &mut Scene, entity_id: u32) -> SceneEntityDrownRsp {
        let ctx = HandlerCtx {
            uid: OWNER,
            player: scene.player,
            client_seq: Default::default(),
            sent_ms: None,
        };
        let req = SceneEntityDrownReq { entity_id, ..SceneEntityDrownReq::default() };

        on_drown(&mut scene.world, &ctx, req)
    }

    fn drown(scene: &mut Scene, entity_id: u32) -> i32 {
        drown_rsp(scene, entity_id).retcode
    }

    fn monster(scene: &mut Scene) -> Entity {
        let monster = scene.monster(with_base(&[(FightProp::BaseHp, 1000.0)]));
        scene.show(monster);

        monster
    }

    fn life(scene: &Scene, entity: Entity) -> LifeState {
        scene.world.get::<Life>(entity).unwrap().state
    }

    #[test]
    fn a_drowned_monster_dies_with_the_drown_die_type() {
        let mut scene = Scene::new();
        let monster = monster(&mut scene);
        let id = scene.entity_id(monster);

        assert_eq!(drown(&mut scene, id), Retcode::SUCC.0);

        let life = scene.world.get::<Life>(monster).unwrap();
        assert_eq!(
            (life.state, life.die_type),
            (LifeState::Dead, PlayerDieType::Drawn)
        );
        let [(_, died)] = scene
            .sent::<game::LifeStateChangeNotify>()
            .try_into()
            .unwrap();
        assert_eq!(
            (died.entity_id, died.die_type),
            (id, game::PlayerDieType::DRAWN)
        );
    }

    #[test]
    fn the_response_carries_the_retcode_and_no_entity_id() {
        let mut scene = Scene::new();
        let monster = monster(&mut scene);
        let id = scene.entity_id(monster);

        let rsp = drown_rsp(&mut scene, id);

        assert_eq!((rsp.retcode, rsp.entity_id), (Retcode::SUCC.0, 0));
    }

    #[test]
    fn a_second_request_for_a_dead_monster_kills_nothing() {
        let mut scene = Scene::new();
        let monster = monster(&mut scene);
        let id = scene.entity_id(monster);
        drown(&mut scene, id);
        scene.events::<CreatureDied>();
        scene.clear();

        assert_eq!(drown(&mut scene, id), Retcode::SUCC.0);

        assert!(scene.kinds().is_empty());
        assert!(scene.events::<CreatureDied>().is_empty());
    }

    #[test]
    fn a_monster_without_hp_goes_through_the_death_pipeline() {
        let mut scene = Scene::new();
        let monster = monster(&mut scene);
        let id = scene.entity_id(monster);
        scene.world.entity_mut(monster).remove::<FightProps>();

        assert_eq!(drown(&mut scene, id), Retcode::SUCC.0);

        let [died] = scene.events::<CreatureDied>().try_into().unwrap();
        assert_eq!(
            (died.entity, died.reason, died.killer),
            (monster, HpReason::SubDrawn, None)
        );
    }

    #[test]
    fn a_monster_of_another_scene_is_refused_as_not_existing() {
        let mut scene = Scene::new();
        let monster = monster(&mut scene);
        let id = scene.world.get::<InScene>(monster).unwrap().id;
        let elsewhere = scene.world.spawn_empty().id();
        scene
            .world
            .entity_mut(monster)
            .insert(InScene { scene: elsewhere, id });

        let retcode = drown(&mut scene, id.raw());

        assert_eq!(retcode, Retcode::ENTITY_NOT_EXIST.0);
        assert_eq!(life(&scene, monster), LifeState::Alive);
    }

    #[test]
    fn an_avatar_or_a_gadget_is_left_alone() {
        let mut scene = Scene::new();
        let avatar = scene.avatar(with_base(&[(FightProp::BaseHp, 1000.0)]));
        let gadget = scene.monster(with_base(&[(FightProp::BaseHp, 1000.0)]));
        scene
            .world
            .entity_mut(gadget)
            .insert(EntityKind(EntityCategory::Gadget));

        for entity in [avatar, gadget] {
            let id = scene.entity_id(entity);

            assert_eq!(drown(&mut scene, id), Retcode::SUCC.0);

            assert_eq!(life(&scene, entity), LifeState::Alive);
        }
    }

    #[test]
    fn a_boss_is_left_alone() {
        let mut scene = Scene::new();
        let monster = monster(&mut scene);
        let id = scene.entity_id(monster);
        scene.world.insert_resource(KillHooks {
            monster_is_boss: Some(|_, _| true),
            ..KillHooks::default()
        });

        assert_eq!(drown(&mut scene, id), Retcode::SUCC.0);

        assert_eq!(life(&scene, monster), LifeState::Alive);
    }

    #[test]
    fn a_player_outside_any_scene_fails() {
        let mut scene = Scene::new();
        let monster = monster(&mut scene);
        let id = scene.entity_id(monster);
        scene
            .world
            .entity_mut(scene.player)
            .remove::<ScenePresence>();

        assert_eq!(drown(&mut scene, id), Retcode::FAIL.0);

        assert_eq!(life(&scene, monster), LifeState::Alive);
    }
}
