use open_shen_ecs::prelude::*;
use open_shen_proto::game::VisionType;
use open_shen_types::{EntityCategory, Uid};

use crate::aoi::Visibility;
use crate::authority::AuthorityRule;
use crate::entity::{PlayerOwned, SpawnId, SpawnSpec, Transform, VisionContext, spawn_entities};
use crate::error::SceneError;
use crate::ids::InScene;
use crate::info::{ServerEntity, run_spawned_hooks};

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TeamEntity {
    pub owner: Uid,
}

/// One per scene, despawned with it.
#[derive(Component, Clone, Copy, Debug)]
pub struct MpLevelEntity;

/// A fresh team entity per scene entry; spawned hooks run before the burst names it.
pub(crate) fn spawn_team_entity(
    world: &mut World,
    player: Entity,
    scene: Entity,
) -> Result<Entity, SceneError> {
    let uid = world
        .get::<PlayerUid>(player)
        .ok_or(SceneError::NotInScene(player))?
        .0;
    let team = spawn_hidden(
        world,
        scene,
        EntityCategory::Team,
        AuthorityRule::Owner(uid),
    )?;
    world
        .entity_mut(team)
        .insert((TeamEntity { owner: uid }, PlayerOwned(uid)));
    run_spawned_hooks(world, team, ServerEntity::Team);
    Ok(team)
}

pub(crate) fn ensure_mp_level(world: &mut World, scene: Entity) -> Result<Entity, SceneError> {
    if let Some(held) = mp_level(world, scene) {
        return Ok(held);
    }
    let level = spawn_hidden(world, scene, EntityCategory::MpLevel, AuthorityRule::Host)?;
    world.entity_mut(level).insert(MpLevelEntity);
    run_spawned_hooks(world, level, ServerEntity::MpLevel);
    Ok(level)
}

pub(crate) fn mp_level(world: &World, scene: Entity) -> Option<Entity> {
    let mut levels = world.try_query_filtered::<(Entity, &InScene), With<MpLevelEntity>>()?;
    levels
        .iter(world)
        .find(|(_, in_scene)| in_scene.scene == scene)
        .map(|(level, _)| level)
}

pub(crate) fn team_entity(world: &World, uid: Uid, scene: Entity) -> Option<Entity> {
    let mut teams = world.try_query::<(Entity, &TeamEntity, &InScene)>()?;
    teams
        .iter(world)
        .find(|(_, team, in_scene)| team.owner == uid && in_scene.scene == scene)
        .map(|(team, _, _)| team)
}

fn spawn_hidden(
    world: &mut World,
    scene: Entity,
    category: EntityCategory,
    authority: AuthorityRule,
) -> Result<Entity, SceneError> {
    let spec = SpawnSpec {
        scene,
        category,
        transform: Transform::default(),
        visibility: Visibility::Hidden,
        authority,
        id: SpawnId::Allocate,
    };
    let born = VisionContext {
        kind: VisionType::BORN,
        param: 0,
    };
    Ok(spawn_entities(world, vec![(None, spec)], born)?[0])
}
