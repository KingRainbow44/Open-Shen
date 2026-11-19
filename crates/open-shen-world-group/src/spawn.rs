use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};

use open_shen_ecs::prelude::*;
use open_shen_lua::{GadgetScript, MonsterScript, NpcScript, RegionScript};
use open_shen_proto::game::{MonsterBornType, VisionType};
use open_shen_types::{ConfigId, EntityCategory, GroupId};
use open_shen_world_ability::seed_server_global_values;
use open_shen_world_scene::aoi::Visibility;
use open_shen_world_scene::authority::AuthorityRule;
use open_shen_world_scene::entity::{
    SpawnId, SpawnSpec as SceneSpawnSpec, Transform, VisionContext, despawn_entities,
    spawn_entities,
};
use open_shen_world_scene::error::SceneError;
use tracing::warn;

use crate::error::GroupError;
use crate::group::{FromGroup, Group, GroupMembers, MemberKind};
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
    /// A `ScriptLib` create (official `is_from_script`); `born` NONE keeps the default.
    ScriptMonster {
        script: &'a MonsterScript,
        born: MonsterBornType,
    },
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
            Self::Monster(_) | Self::ScriptMonster { .. } | Self::TideMonster { .. } => {
                MemberKind::Monster
            }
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
    /// Whether `KillIfAlive` kills it; official kills only a `LIFE_ALIVE` creature with HP.
    pub alive: fn(&World, Entity) -> bool,
    /// A gadget's state, `None` for anything else.
    pub state: fn(&World, Entity) -> Option<u32>,
    /// Official `Gadget::setState`; the current state is a no-op.
    pub set_state: fn(&mut World, Entity, u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoveMode {
    Silent,
    /// Dies when `MemberBuilders::alive` says so, no drops; anything else leaves, no death.
    Kill,
    /// `Kill` when `MemberBuilders::alive` says so; anything else stays in its group.
    KillIfAlive,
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
    let entity = placeholder(world, group, group_id, &source)?;
    let spec = SpawnSpec {
        entity,
        scene,
        group,
        group_id,
        config_id: config_of(&source),
        level,
        source,
        vision_type,
    };
    build(world, spec)
}

/// `spawn_member` in the group's scene, its `SGV_` values in the appear as official's create param.
pub fn spawn_member_with_values(
    world: &mut World,
    group: Entity,
    level: u32,
    source: SpawnSource,
    values: &BTreeMap<String, f32>,
) -> Result<Entity, GroupError> {
    let held = world
        .get::<Group>(group)
        .ok_or(GroupError::NotAGroup(group))?;
    let (scene, group_id) = (held.key.scene, held.key.group);
    let vision_type = held.entry.vision_type.unwrap_or_default();

    let entity = placeholder(world, group, group_id, &source)?;
    seed_server_global_values(world, entity, values);

    let spec = SpawnSpec {
        entity,
        scene,
        group,
        group_id,
        config_id: config_of(&source),
        level,
        source,
        vision_type,
    };
    build(world, spec)
}

/// The `FromGroup` entity a builder spawns onto; refused up front when no builder would run.
fn placeholder(
    world: &mut World,
    group: Entity,
    group_id: GroupId,
    source: &SpawnSource,
) -> Result<Entity, GroupError> {
    let config_id = config_of(source);
    let kind = source.kind();
    if kind != MemberKind::Region && world.get_resource::<MemberBuilders>().is_none() {
        return Err(spawn_error(group_id, config_id, SpawnError::NoBuilders));
    }

    let from = FromGroup {
        group,
        group_id,
        config_id,
        kind,
    };
    Ok(world.spawn(from).id())
}

fn build(world: &mut World, spec: SpawnSpec) -> Result<Entity, GroupError> {
    let builders = world.get_resource::<MemberBuilders>().copied();
    let built = match (&spec.source, builders) {
        (SpawnSource::Region(region), _) => spawn_region(world, &spec, region),
        (_, Some(builders)) => (builders.spawn)(world, &spec),
        (_, None) => unreachable!("checked by `placeholder`"),
    };
    let spawned = match built {
        Ok(spawned) => spawned,
        Err(error) => {
            if let Ok(placeholder) = world.get_entity_mut(spec.entity) {
                placeholder.despawn();
            }
            return Err(spawn_error(spec.group_id, spec.config_id, error));
        }
    };

    let key = (spec.source.kind(), spec.config_id);
    if let Some(mut members) = world.get_mut::<GroupMembers>(spec.group) {
        members.0.insert(key, spawned);
    }

    Ok(spawned)
}

/// Drops it from `GroupMembers` first, so a die event raised by the builder sees it gone.
pub fn remove_member(world: &mut World, member: Entity, mode: RemoveMode) {
    let Some(from) = world.get::<FromGroup>(member).copied() else {
        return;
    };
    if mode == RemoveMode::KillIfAlive && !is_alive(world, member) {
        return;
    }
    let key = (from.kind, from.config_id);
    if let Some(mut members) = world.get_mut::<GroupMembers>(from.group)
        && members.0.get(&key) == Some(&member)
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

/// Regions never live; without builders nothing does.
fn is_alive(world: &World, member: Entity) -> bool {
    world.get::<ScriptRegion>(member).is_none()
        && world
            .get_resource::<MemberBuilders>()
            .is_some_and(|builders| (builders.alive)(world, member))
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
        SpawnSource::Monster(script)
        | SpawnSource::ScriptMonster { script, .. }
        | SpawnSource::TideMonster { script, .. } => script.config_id,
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

#[cfg(test)]
mod tests {
    use open_shen_types::Vec3;

    use super::*;
    use crate::records::GroupRecords;
    use crate::testing::{Harness, Setup};

    const GROUP: &str = r#"
monsters = { { config_id = 1, monster_id = 1, pos = { x = 150, y = 0, z = 150 }, level = 1 } }
gadgets = { { config_id = 2, gadget_id = 2, pos = { x = 150, y = 0, z = 160 }, level = 1 } }
regions = { { config_id = 3, shape = RegionShape.SPHERE, radius = 5, pos = { x = 150, y = 0, z = 150 } } }
init_config = { suite = 1 }
suites = { { monsters = { 1 }, gadgets = { 2 }, regions = { 3 }, rand_weight = 100 } }
"#;

    #[test]
    fn kill_if_alive_kills_a_living_member_and_leaves_the_rest_in_its_group() {
        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), GROUP)],
            ..Setup::default()
        };
        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        harness.log();
        let monster = harness.member(group, MemberKind::Monster, 1).unwrap();
        let gadget = harness.member(group, MemberKind::Gadget, 2).unwrap();
        let region = harness.member(group, MemberKind::Region, 3).unwrap();
        for member in [monster, gadget, region] {
            remove_member(&mut harness.world, member, RemoveMode::KillIfAlive);
        }
        harness.settle();
        assert_eq!(harness.log(), [format!("remove KillIfAlive {monster}")]);
        assert!(harness.member(group, MemberKind::Monster, 1).is_none());
        assert_eq!(harness.member(group, MemberKind::Gadget, 2), Some(gadget));
        assert_eq!(harness.member(group, MemberKind::Region, 3), Some(region));
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(records.dead.contains(&(MemberKind::Monster, ConfigId(1))));
    }
}
