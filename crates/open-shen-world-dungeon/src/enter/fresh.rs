//! An entry off the instance the player stands in, into a new scene when it is the same one.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::VisionType;
use open_shen_types::{DungeonId, Retcode, SceneId};
use open_shen_world_ability::{
    AppliedModifier, GlobalValues, Modifiers, ServerGlobalValues, remove_modifier,
};
use open_shen_world_group::challenge::SceneDungeonType;
use open_shen_world_group::load::AwaitsArrival;
use open_shen_world_group::persist::DeadGroups;
use open_shen_world_scene::entity::{VisionContext, despawn_entities};
use open_shen_world_scene::scene::{reinstate_scene, retire_scene, scene_entity};
use open_shen_world_scene::team::entities::mp_level;

use crate::def::DungeonDef;
use crate::enter::{EnterPlan, RestartReason, ReturnPoint, check_restart, enter};
use crate::error::DungeonError;
use crate::instance::{DungeonScene, InstanceTimers, dungeon_of};

/// An instance left for the next or a retry, taken off its scene so `enter` lets the player go.
pub(crate) struct Left {
    pub(crate) scene: Entity,
    pub(crate) instance: DungeonScene,
    pub(crate) kind: Option<SceneDungeonType>,
    pub(crate) back: Option<ReturnPoint>,
}

/// Joining hook: a retry's first arrival finds a level that knows nothing of the lost run.
///
/// Not at the retry itself, as the lost run's client goes on sending until it leaves.
pub(crate) fn on_joining(world: &mut World, _: Entity, scene_id: SceneId) {
    let Some(scene) = scene_entity(world, scene_id) else {
        return;
    };
    if world.get::<AwaitsArrival>(scene).is_none() {
        return;
    }

    if let Some(level) = mp_level(world, scene) {
        let remove = VisionContext { kind: VisionType::REMOVE, param: 0 };
        despawn_entities(world, &[level], remove);
    }

    let modifiers: Vec<_> = world
        .get::<Modifiers>(scene)
        .into_iter()
        .flat_map(Modifiers::iter)
        .map(AppliedModifier::key)
        .collect();
    for modifier in modifiers {
        remove_modifier(world, scene, modifier);
    }
    world
        .entity_mut(scene)
        .remove::<(GlobalValues, ServerGlobalValues)>();
}

/// The dungeon the player stands in again, as a new scene.
///
/// Its client loads the level anew, which a restart in place spares it. The old run goes unsettled.
pub fn enter_again(world: &mut World, player: Entity) -> Result<Entity, DungeonError> {
    let scene = check_restart(world, player, RestartReason::Reenter)?;
    let instance = world
        .get::<DungeonScene>(scene)
        .ok_or(DungeonError::NotInDungeon)?;
    let (id, quit_to) = (instance.def.id, instance.quit_to);
    if instance.players.len() > 1 {
        return Err(DungeonError::Refused(id, Retcode::FAIL));
    }

    let plan = EnterPlan {
        dungeon_id: id,
        entry_point: instance.entry_point,
        arrival: None,
        players: vec![player],
    };
    let left = leave(world, player);
    let (scene, left) = enter_off(world, plan, left)?;

    if let Some(left) = left {
        cancel_timers(world, &left.instance.timers);
        if let Some(back) = left.back {
            world.entity_mut(player).insert(back);
        }
    }

    if let Some(mut fresh) = world.get_mut::<DungeonScene>(scene) {
        fresh.quit_to = quit_to;
    }

    Ok(scene)
}

pub(crate) fn leave(world: &mut World, player: Entity) -> Option<Left> {
    let scene = dungeon_of(world, player)?;
    let back = world.get::<ReturnPoint>(player).copied();
    let mut entity = world.entity_mut(scene);
    let instance = entity.take::<DungeonScene>()?;
    let kind = entity.take::<SceneDungeonType>();

    Some(Left { scene, instance, kind, back })
}

/// Enters `plan` and hands `left` back, or puts it back when the entry is refused.
pub(crate) fn enter_off(
    world: &mut World,
    plan: EnterPlan,
    left: Option<Left>,
) -> Result<(Entity, Option<Left>), DungeonError> {
    // A new scene is made on entry, so a retry leaves this one for a fresh instance.
    let retired = left
        .as_ref()
        .filter(|left| scene_of(world, plan.dungeon_id) == Some(left.instance.def.scene_id))
        .map(|left| left.scene);
    if let Some(scene) = retired {
        retire_scene(world, scene);
    }

    // `create` forgets the id's dead groups, which the old instance keeps if this is refused.
    let dead = retired.and_then(|_| owner_dead_groups(world));

    match enter(world, plan) {
        Ok(scene) => Ok((scene, left)),
        Err(error) => {
            undo_leave(world, retired, dead, left);
            Err(error)
        }
    }
}

/// Puts the instance left back, as a refused entry found it.
fn undo_leave(
    world: &mut World,
    retired: Option<Entity>,
    dead: Option<(Entity, DeadGroups)>,
    left: Option<Left>,
) {
    if let Some(scene) = retired {
        reinstate_scene(world, scene);
    }

    if let Some((owner, dead)) = dead {
        world.entity_mut(owner).insert(dead);
    }

    if let Some(left) = left {
        put_back(world, left);
    }
}

fn owner_dead_groups(world: &World) -> Option<(Entity, DeadGroups)> {
    let owner = world.resource::<WorldOwner>().uid;
    let player = world.resource::<PlayerIndex>().get(owner)?;
    let dead = world.get::<DeadGroups>(player)?.clone();

    Some((player, dead))
}

pub(crate) fn scene_of(world: &World, dungeon_id: DungeonId) -> Option<SceneId> {
    let def = DungeonDef::resolve(world.resource::<GameData>(), dungeon_id).ok()?;
    Some(def.scene_id)
}

pub(crate) fn put_back(world: &mut World, left: Left) {
    let mut entity = world.entity_mut(left.scene);
    entity.insert(left.instance);

    if let Some(kind) = left.kind {
        entity.insert(kind);
    }
}

pub(crate) fn cancel_timers(world: &mut World, timers: &InstanceTimers) {
    for timer in [timers.time_limit, timers.countdown].into_iter().flatten() {
        cancel(world, timer);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{EnterType, PlayerEnterSceneNotify};
    use open_shen_world_scene::enter::begin_transfer;
    use open_shen_world_scene::enter::{TransferDest, TransferReason};

    use super::*;
    use crate::instance::DungeonPhase;
    use crate::settle::DungeonSettled;
    use crate::testing::*;

    #[test]
    fn an_entry_again_moves_into_a_new_scene_unsettled_and_keeps_its_way_back() {
        let mut harness = Harness::new();
        let old = harness.enter(OWNER, FIGHT);
        let player = harness.player(OWNER);
        let back = harness.world.get::<ReturnPoint>(player).copied();
        harness.sent::<PlayerEnterSceneNotify>();

        let fresh = enter_again(&mut harness.world, player).unwrap();
        harness.settle();
        let (_, notify) = harness.sent::<PlayerEnterSceneNotify>().remove(0);
        harness.arrive(OWNER);

        assert_eq!(notify.r#type, EnterType::ENTER_DUNGEON);
        assert_ne!(fresh, old);
        assert!(harness.world.get_entity(old).is_err());
        assert_eq!(dungeon_of(&harness.world, player), Some(fresh));
        assert_eq!(harness.instance().phase, DungeonPhase::Running);
        assert_eq!(harness.world.get::<ReturnPoint>(player).copied(), back);
        assert!(harness.events::<DungeonSettled>().is_empty());
    }

    #[test]
    fn a_refused_entry_again_leaves_the_old_run_running() {
        let mut harness = Harness::new();
        let old = harness.enter(OWNER, FIGHT);
        let player = harness.player(OWNER);
        let dest = TransferDest::Born { scene_id: DUNGEON_SCENE };
        begin_transfer(&mut harness.world, player, dest, TransferReason::Gm).unwrap();

        let refused = enter_again(&mut harness.world, player);

        assert!(refused.is_err());
        assert_eq!(dungeon_of(&harness.world, player), Some(old));
        assert_eq!(harness.instance().phase, DungeonPhase::Running);
    }
}
