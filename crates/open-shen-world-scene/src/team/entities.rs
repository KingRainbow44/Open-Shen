use open_shen_ecs::prelude::*;
use open_shen_proto::game::{PlayTeamEntityInfo, VisionType};
use open_shen_types::{EntityCategory, GadgetId, Uid};

use crate::aoi::Visibility;
use crate::authority::{Authority, AuthorityRule};
use crate::entity::{PlayerOwned, SpawnId, SpawnSpec, Transform, VisionContext, spawn_entities};
use crate::error::SceneError;
use crate::ids::{InScene, sort_by_entity_id};
use crate::info::{ServerEntity, build_entity_info, run_spawned_hooks};

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TeamEntity {
    pub owner: Uid,
}

/// Official `PlayTeamEntity`: a scene play battle's entity per player, never in anyone's view.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayTeamEntity {
    pub owner: Uid,
    pub gadget: GadgetId,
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

/// Official `Scene::addPlayTeamEntity`; the caller gives it its gadget config's abilities.
pub fn spawn_play_team_entity(
    world: &mut World,
    scene: Entity,
    owner: Uid,
    gadget: GadgetId,
) -> Result<Entity, SceneError> {
    let entity = spawn_hidden(
        world,
        scene,
        EntityCategory::PlayTeamEntity,
        AuthorityRule::Owner(owner),
    )?;
    world
        .entity_mut(entity)
        .insert((PlayTeamEntity { owner, gadget }, PlayerOwned(owner)));
    Ok(entity)
}

/// Official `Scene::notifyAllPlayTeamEntity`'s entities, by entity id.
pub fn play_team_entities(world: &World, scene: Entity) -> Vec<Entity> {
    let Some(mut held) = world.try_query::<(Entity, &PlayTeamEntity, &InScene)>() else {
        return Vec::new();
    };
    let mut entities: Vec<Entity> = held
        .iter(world)
        .filter(|(_, _, in_scene)| in_scene.scene == scene)
        .map(|(entity, _, _)| entity)
        .collect();
    sort_by_entity_id(world, &mut entities);
    entities
}

/// Official `PlayTeamEntity::toClient`.
pub fn play_team_entity_info(world: &World, entity: Entity) -> Option<PlayTeamEntityInfo> {
    let team = world.get::<PlayTeamEntity>(entity)?;
    let entity_id = world.get::<InScene>(entity)?.id.raw();
    let authority = world.get::<Authority>(entity).map_or(0, |peer| peer.0.0);
    let ability_info = build_entity_info(world, entity)
        .entity_authority_info
        .and_then(|authority| authority.ability_info);

    Some(PlayTeamEntityInfo {
        entity_id,
        player_uid: team.owner.0,
        authority_peer_id: authority,
        gadget_config_id: team.gadget.0,
        ability_info,
        ..PlayTeamEntityInfo::default()
    })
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
