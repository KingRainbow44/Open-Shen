use std::sync::atomic::{AtomicBool, Ordering};

use open_shen_ecs::prelude::*;
use open_shen_lua::{GadgetScript, MonsterScript, NpcScript, RegionScript};
use open_shen_proto::game::VisionType;
use open_shen_types::{ConfigId, EntityCategory, GroupId};
use open_shen_world_scene::aoi::Visibility;
use open_shen_world_scene::authority::AuthorityRule;
use open_shen_world_scene::entity::{
    SpawnId, SpawnSpec as SceneSpawnSpec, Transform, VisionContext, despawn_entities,
    spawn_entities,
};
use open_shen_world_scene::error::SceneError;
use tracing::warn;

use crate::error::GroupError;
use crate::group::{FromGroup, GroupMembers, MemberKind};
use crate::region::{RegionMembers, ScriptRegion};

/// What a builder spawns; `entity` already carries `FromGroup` and is the one to spawn onto.
pub struct SpawnSpec<'a> {
    pub entity: Entity,
    pub scene: Entity,
    pub group: Entity,
    pub group_id: GroupId,
    pub config_id: ConfigId,
    pub level: u32,
    pub source: SpawnSource<'a>,
    /// The block entry's `vision_type`; 0 when absent.
    pub vision_type: u32,
}

pub enum SpawnSource<'a> {
    Monster(&'a MonsterScript),
    Gadget(&'a GadgetScript),
    Npc(&'a NpcScript),
    TideMonster {
        script: &'a MonsterScript,
        tide: u32,
    },
    Region(&'a RegionScript),
}

impl SpawnSource<'_> {
    pub fn kind(&self) -> MemberKind {
        match self {
            Self::Monster(_) | Self::TideMonster { .. } => MemberKind::Monster,
            Self::Gadget(_) => MemberKind::Gadget,
            Self::Npc(_) => MemberKind::Npc,
            Self::Region(_) => MemberKind::Region,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SpawnError {
    #[error("no {table} row {id}")]
    NoRow { table: &'static str, id: u32 },
    #[error("region shape {0} is unknown")]
    UnknownShape(i64),
    #[error("no member builders: no gadget plugin is registered")]
    NoBuilders,
    #[error(transparent)]
    Scene(#[from] SceneError),
}

/// Inserted by world-gadget's `init_world`; monsters, gadgets and NPCs are built there.
#[derive(Resource, Clone, Copy)]
pub struct MemberBuilders {
    pub spawn: fn(&mut World, &SpawnSpec) -> Result<Entity, SpawnError>,
    pub revert: fn(&mut World, Entity, &GadgetScript),
    pub remove: fn(&mut World, Entity, RemoveMode),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoveMode {
    Silent,
    /// Dies: die events raised, no drops.
    Kill,
}

pub(crate) const MEET: VisionContext = VisionContext {
    kind: VisionType::MEET,
    param: 0,
};

pub(crate) const MISS: VisionContext = VisionContext {
    kind: VisionType::MISS,
    param: 0,
};

/// Records the member in `GroupMembers`; regions are built here, the rest by `MemberBuilders`.
pub fn spawn_member(
    world: &mut World,
    scene: Entity,
    group: Entity,
    group_id: GroupId,
    level: u32,
    vision_type: u32,
    source: SpawnSource,
) -> Result<Entity, GroupError> {
    let config_id = config_of(&source);
    let kind = source.kind();
    let builders = world.get_resource::<MemberBuilders>().copied();
    if kind != MemberKind::Region && builders.is_none() {
        return Err(spawn_error(group_id, config_id, SpawnError::NoBuilders));
    }
    let entity = world
        .spawn(FromGroup {
            group,
            group_id,
            config_id,
        })
        .id();
    let spec = SpawnSpec {
        entity,
        scene,
        group,
        group_id,
        config_id,
        level,
        source,
        vision_type,
    };
    let built = match (&spec.source, builders) {
        (SpawnSource::Region(region), _) => spawn_region(world, &spec, region),
        (_, Some(builders)) => (builders.spawn)(world, &spec),
        (_, None) => unreachable!("checked above"),
    };
    let spawned = match built {
        Ok(spawned) => spawned,
        Err(error) => {
            if let Ok(placeholder) = world.get_entity_mut(entity) {
                placeholder.despawn();
            }
            return Err(spawn_error(group_id, config_id, error));
        }
    };
    if let Some(mut members) = world.get_mut::<GroupMembers>(group) {
        members.0.insert((kind, config_id), spawned);
    }
    Ok(spawned)
}

/// Drops it from `GroupMembers` first, so a die event raised by the builder sees it gone.
pub fn remove_member(world: &mut World, member: Entity, mode: RemoveMode) {
    let Some(from) = world.get::<FromGroup>(member).copied() else {
        return;
    };
    let kind = world
        .get::<GroupMembers>(from.group)
        .and_then(|members| members.kind_of(member));
    if let Some(key) = kind
        && let Some(mut members) = world.get_mut::<GroupMembers>(from.group)
    {
        members.0.remove(&key);
    }
    if world.get::<ScriptRegion>(member).is_some() {
        despawn_entities(world, &[member], MISS);
        return;
    }
    match world.get_resource::<MemberBuilders>().copied() {
        Some(builders) => (builders.remove)(world, member, mode),
        None => despawn_entities(world, &[member], MISS),
    }
}

/// Once per process: a server without a gadget plugin loads triggers and regions only.
pub(crate) fn warn_without_builders(world: &World) {
    static WARNED: AtomicBool = AtomicBool::new(false);
    if world.get_resource::<MemberBuilders>().is_none() && !WARNED.swap(true, Ordering::Relaxed) {
        warn!("no member builders registered, groups load triggers and regions only");
    }
}

fn spawn_region(
    world: &mut World,
    spec: &SpawnSpec,
    script: &RegionScript,
) -> Result<Entity, SpawnError> {
    let region = ScriptRegion::from_script(script).ok_or(SpawnError::UnknownShape(script.shape))?;
    let scene_spec = SceneSpawnSpec {
        scene: spec.scene,
        category: EntityCategory::Region,
        transform: Transform {
            pos: script.pos,
            rot: Default::default(),
        },
        visibility: Visibility::Hidden,
        authority: AuthorityRule::Host,
        id: SpawnId::Allocate,
    };
    let spawned = spawn_entities(world, vec![(Some(spec.entity), scene_spec)], MEET)?[0];
    world
        .entity_mut(spawned)
        .insert((region, RegionMembers::default()));
    Ok(spawned)
}

fn config_of(source: &SpawnSource) -> ConfigId {
    match source {
        SpawnSource::Monster(script) | SpawnSource::TideMonster { script, .. } => script.config_id,
        SpawnSource::Gadget(script) => script.config_id,
        SpawnSource::Npc(script) => script.config_id,
        SpawnSource::Region(script) => script.config_id,
    }
}

fn spawn_error(group: GroupId, config: ConfigId, source: SpawnError) -> GroupError {
    GroupError::Spawn {
        group,
        config,
        source,
    }
}
