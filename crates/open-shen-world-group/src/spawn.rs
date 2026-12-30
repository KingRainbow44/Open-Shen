use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};

use bevy_ecs::bundle::Bundle;
use open_shen_ecs::prelude::*;
use open_shen_lua::{GadgetScript, MonsterScript, NpcScript, RegionScript};
use open_shen_proto::game::{MonsterBornType, VisionType};
use open_shen_types::{ConfigId, EntityCategory, GroupId};
use open_shen_world_ability::seed_server_global_values;
use open_shen_world_scene::aoi::{GroupVisionType, SpawnRoom, Visibility};
use open_shen_world_scene::authority::AuthorityRule;
use open_shen_world_scene::entity::{
    SpawnId, SpawnSpec as SceneSpawnSpec, Transform, VisionContext, despawn_entities,
    spawn_entities,
};
use open_shen_world_scene::error::SceneError;
use tracing::warn;

use crate::error::GroupError;
use crate::group::{FromGroup, Group, GroupMembers, MemberKind};
use crate::records::GroupRecords;
use crate::region::{RegionMembers, ScriptRegion};

/// What a builder spawns.
///
/// `entity` already carries `FromGroup` and is the one to spawn onto.
pub struct SpawnSpec<'a> {
    pub entity: Entity,
    pub scene: Entity,
    pub group: Entity,
    pub group_id: GroupId,
    pub config_id: ConfigId,
    pub level: u32,
    pub source: SpawnSource<'a>,
    /// The block entry's `vision_type`.
    ///
    /// 0 when absent.
    pub vision_type: u32,
}

pub enum SpawnSource<'a> {
    Monster(&'a MonsterScript),
    /// A `ScriptLib` create.
    ///
    /// `born` NONE keeps the default.
    ScriptMonster {
        script: &'a MonsterScript,
        born: MonsterBornType,
        /// A client-walked level route.
        ///
        /// 0 for none.
        level_route_id: u32,
    },
    Gadget(&'a GadgetScript),
    Npc(&'a NpcScript),
    TideMonster {
        script: &'a MonsterScript,
        tide: u32,
    },
    /// A pool tide's monster, bound to a group point.
    ///
    /// Not marked as script-made.
    PoolMonster(&'a MonsterScript),
    Region(&'a RegionScript),
}

impl SpawnSource<'_> {
    pub fn kind(&self) -> MemberKind {
        match self {
            Self::Monster(_)
            | Self::ScriptMonster { .. }
            | Self::TideMonster { .. }
            | Self::PoolMonster(_) => MemberKind::Monster,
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

/// Inserted by world-gadget's `init_world`.
///
/// Monsters, gadgets and NPCs are built there.
#[derive(Resource, Clone, Copy)]
pub struct MemberBuilders {
    pub spawn: fn(&mut World, &SpawnSpec) -> Result<Entity, SpawnError>,
    /// False when it cannot revert in place.
    ///
    /// It is rebuilt.
    pub revert: fn(&mut World, Entity, &GadgetScript) -> bool,
    pub remove: fn(&mut World, Entity, RemoveMode),
    /// Does `KillIfAlive` kill it?
    ///
    /// It does a gadget without HP, but never an NPC.
    pub killable: fn(&World, Entity) -> bool,
    /// A gadget's state, `None` for anything else.
    pub state: fn(&World, Entity) -> Option<u32>,
    /// The current state is a no-op.
    pub set_state: fn(&mut World, Entity, u32),
    /// A monster route's point array and point id at a reach event index, for `PLATFORM_ARRIVAL`.
    pub arrival_point: fn(&World, Entity, i64) -> Option<(u32, u32)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoveMode {
    Silent,
    /// `Silent`, but leaving with `VISION_REFRESH`.
    Refresh,
    /// A monster, or a gadget with HP, dies, no drops.
    ///
    /// Anything else leaves, no die event.
    Kill,
    /// Dies when `MemberBuilders::killable` says so.
    ///
    /// Anything else stays in its group.
    KillIfAlive,
}

pub(crate) const MEET: VisionContext = VisionContext { kind: VisionType::MEET, param: 0 };

pub(crate) const MISS: VisionContext = VisionContext { kind: VisionType::MISS, param: 0 };

/// Records the member in `GroupMembers`.
///
/// Regions are built here, the rest by `MemberBuilders`.
pub fn spawn_member(
    world: &mut World,
    scene: Entity,
    group: Entity,
    group_id: GroupId,
    level: u32,
    vision_type: u32,
    source: SpawnSource,
) -> Result<Entity, GroupError> {
    let entity = placeholder(world, group, group_id, vision_type, &source)?;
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

/// Like `spawn_member` in the group's scene, with its `SGV_` values in the appear.
pub fn spawn_member_with_values(
    world: &mut World,
    group: Entity,
    level: u32,
    source: SpawnSource,
    values: &BTreeMap<String, f32>,
) -> Result<Entity, GroupError> {
    spawn_seeded(world, group, level, source, |world, entity| {
        seed_server_global_values(world, entity, values);
    })
}

/// `spawn_member` in the group's scene, `extra` on the member before its appear.
pub(crate) fn spawn_member_with(
    world: &mut World,
    group: Entity,
    level: u32,
    source: SpawnSource,
    extra: impl Bundle,
) -> Result<Entity, GroupError> {
    spawn_seeded(world, group, level, source, |world, entity| {
        world.entity_mut(entity).insert(extra);
    })
}

fn spawn_seeded(
    world: &mut World,
    group: Entity,
    level: u32,
    source: SpawnSource,
    seed: impl FnOnce(&mut World, Entity),
) -> Result<Entity, GroupError> {
    let held = world
        .get::<Group>(group)
        .ok_or(GroupError::NotAGroup(group))?;
    let (scene, group_id) = (held.key.scene, held.key.group);
    let vision_type = held.entry.vision_type.unwrap_or_default();

    let entity = placeholder(world, group, group_id, vision_type, &source)?;
    seed(world, entity);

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

/// The `FromGroup` entity a builder spawns onto.
///
/// Refused up front when no builder would run.
fn placeholder(
    world: &mut World,
    group: Entity,
    group_id: GroupId,
    vision_type: u32,
    source: &SpawnSource,
) -> Result<Entity, GroupError> {
    let config_id = config_of(source);
    let kind = source.kind();
    if kind != MemberKind::Region && world.get_resource::<MemberBuilders>().is_none() {
        return Err(spawn_error(group_id, config_id, SpawnError::NoBuilders));
    }

    let from = FromGroup { group, group_id, config_id, kind };
    let mut entity = world.spawn((from, SpawnRoom(room_of(source))));
    // An NPC and a region carry no `group_vision_type`.
    let typed = matches!(kind, MemberKind::Monster | MemberKind::Gadget);
    if typed && vision_type != 0 {
        entity.insert(GroupVisionType(vision_type));
    }

    let entity = entity.id();
    if let Some(values) = values_of(source).filter(|values| !values.is_empty()) {
        seed_server_global_values(world, entity, values);
    }

    Ok(entity)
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

    // The dead record is dropped on every create.
    if let Some(mut records) = world.get_mut::<GroupRecords>(spec.group) {
        records.dead.remove(&key);
    }

    Ok(spawned)
}

/// Takes a member out of its group alive: the group neither unloads it nor counts its death.
pub fn release_member(world: &mut World, member: Entity) -> Option<FromGroup> {
    let from = world.entity_mut(member).take::<FromGroup>()?;
    leave_members(world, member, from);

    Some(from)
}

fn leave_members(world: &mut World, member: Entity, from: FromGroup) {
    let key = (from.kind, from.config_id);
    if let Some(mut members) = world.get_mut::<GroupMembers>(from.group)
        && members.0.get(&key) == Some(&member)
    {
        members.0.remove(&key);
    }
}

/// Drops it from `GroupMembers` first, so a die event raised by the builder sees it gone.
pub fn remove_member(world: &mut World, member: Entity, mode: RemoveMode) {
    let Some(from) = world.get::<FromGroup>(member).copied() else {
        return;
    };

    if mode == RemoveMode::KillIfAlive && !is_killable(world, member) {
        return;
    }

    leave_members(world, member, from);
    if world.get::<ScriptRegion>(member).is_some() {
        despawn_entities(world, &[member], MISS);
        return;
    }

    match world.get_resource::<MemberBuilders>().copied() {
        Some(builders) => (builders.remove)(world, member, mode),
        None => despawn_entities(world, &[member], MISS),
    }
}

/// Regions are never killed.
///
/// Without builders nothing is.
fn is_killable(world: &World, member: Entity) -> bool {
    world.get::<ScriptRegion>(member).is_none()
        && world
            .get_resource::<MemberBuilders>()
            .is_some_and(|builders| (builders.killable)(world, member))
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
        transform: Transform { pos: script.pos, rot: Default::default() },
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
        | SpawnSource::TideMonster { script, .. }
        | SpawnSource::PoolMonster(script) => script.config_id,
        SpawnSource::Gadget(script) => script.config_id,
        SpawnSource::Npc(script) => script.config_id,
        SpawnSource::Region(script) => script.config_id,
    }
}

/// Copies the config's `room_id`.
///
/// A region's is not parsed yet.
fn room_of(source: &SpawnSource) -> u32 {
    match source {
        SpawnSource::Monster(script)
        | SpawnSource::ScriptMonster { script, .. }
        | SpawnSource::TideMonster { script, .. }
        | SpawnSource::PoolMonster(script) => script.room,
        SpawnSource::Gadget(script) => script.room,
        SpawnSource::Npc(script) => script.room,
        SpawnSource::Region(_) => 0,
    }
}

/// The `SGV_` values the member's own script line names.
const fn values_of<'a>(source: &SpawnSource<'a>) -> Option<&'a BTreeMap<String, f32>> {
    match source {
        SpawnSource::Monster(script)
        | SpawnSource::ScriptMonster { script, .. }
        | SpawnSource::TideMonster { script, .. }
        | SpawnSource::PoolMonster(script) => Some(&script.server_global_values),
        SpawnSource::Gadget(script) => Some(&script.server_global_values),
        SpawnSource::Npc(_) | SpawnSource::Region(_) => None,
    }
}

fn spawn_error(group: GroupId, config: ConfigId, source: SpawnError) -> GroupError {
    GroupError::Spawn { group, config, source }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use open_shen_proto::game::{
        SceneEntityAppearNotify, SceneEntityInfo, ServerGlobalValueChangeNotify,
        ability_scalar_value_entry, ability_string,
    };
    use open_shen_types::Vec3;
    use open_shen_world_ability::{ServerGlobalValues, ability_sync_state, key_hash};
    use open_shen_world_scene::aoi::{add_group_vision_types, move_room, viewers_of};
    use open_shen_world_scene::info::InfoHooks;

    use super::*;
    use crate::api::{spawn_by_config, spawn_by_config_with};
    use crate::testing::{Harness, OWNER, Setup};

    const GROUP: &str = r#"
monsters = { { config_id = 1, monster_id = 1, pos = { x = 150, y = 0, z = 150 }, level = 1 } }
gadgets = { { config_id = 2, gadget_id = 2, pos = { x = 150, y = 0, z = 160 }, level = 1 } }
regions = { { config_id = 3, shape = RegionShape.SPHERE, radius = 5, pos = { x = 150, y = 0, z = 150 } } }
init_config = { suite = 1 }
suites = { { monsters = { 1 }, gadgets = { 2 }, regions = { 3 }, rand_weight = 100 } }
"#;

    const ROOM_GROUP: &str = r#"
gadgets = {
	{ config_id = 1, gadget_id = 2, pos = { x = 150, y = 0, z = 160 }, level = 1, room = 2 },
	{ config_id = 2, gadget_id = 2, pos = { x = 150, y = 0, z = 160 }, level = 1 }
}
init_config = { suite = 1 }
suites = { { gadgets = { 1, 2 }, rand_weight = 100 } }
"#;

    #[test]
    fn a_group_gadget_in_room_2_is_seen_only_by_an_avatar_in_room_2() {
        let at = Vec3::new(150.0, 0.0, 150.0);
        let setup = Setup { groups: &[(7, at, ROOM_GROUP)], ..Setup::default() };
        let mut harness = Harness::new(setup);
        let room = harness.room();
        harness.enter(OWNER, room, at);
        let avatar = harness.avatar(OWNER, room, at);
        let group = harness.load(room, 7);
        let in_room = harness.member(group, MemberKind::Gadget, 1).unwrap();
        let in_lobby = harness.member(group, MemberKind::Gadget, 2).unwrap();
        harness.tick();
        assert!(viewers_of(&harness.world, in_room).is_empty());
        assert_eq!(viewers_of(&harness.world, in_lobby), [OWNER]);

        move_room(&mut harness.world, avatar, 2);
        harness.tick();

        assert_eq!(viewers_of(&harness.world, in_room), [OWNER]);
        assert!(viewers_of(&harness.world, in_lobby).is_empty());
    }

    const VISION_GROUP: &str = r#"
monsters = { { config_id = 1, monster_id = 1, pos = { x = 150, y = 0, z = 150 }, level = 1 } }
gadgets = { { config_id = 2, gadget_id = 2, pos = { x = 150, y = 0, z = 160 }, level = 1 } }
npcs = { { config_id = 3, npc_id = 3, pos = { x = 150, y = 0, z = 170 } } }
init_config = { suite = 1 }
suites = { { monsters = { 1 }, gadgets = { 2 }, npcs = { 3 }, rand_weight = 100 } }
"#;

    #[test]
    fn a_vision_type_groups_monster_and_gadget_show_once_the_player_holds_its_type() {
        let at = Vec3::new(150.0, 0.0, 150.0);
        let setup = Setup {
            groups: &[(7, at, VISION_GROUP)],
            entry_keys: &[(7, "vision_type = 9")],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let player = harness.enter(OWNER, scene, at);
        harness.avatar(OWNER, scene, at);
        let group = harness.load(scene, 7);
        let monster = harness.member(group, MemberKind::Monster, 1).unwrap();
        let gadget = harness.member(group, MemberKind::Gadget, 2).unwrap();
        let npc = harness.member(group, MemberKind::Npc, 3).unwrap();
        harness.tick();
        assert!(viewers_of(&harness.world, monster).is_empty());
        assert!(viewers_of(&harness.world, gadget).is_empty());
        assert_eq!(viewers_of(&harness.world, npc), [OWNER]);

        add_group_vision_types(&mut harness.world, player, &BTreeSet::from([9]));
        harness.tick();

        assert_eq!(viewers_of(&harness.world, monster), [OWNER]);
        assert_eq!(viewers_of(&harness.world, gadget), [OWNER]);
    }

    #[test]
    fn kill_if_alive_kills_monsters_and_gadgets_and_leaves_a_region_in_its_group() {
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
        let killed = [monster, gadget].map(|member| format!("remove KillIfAlive {member}"));
        assert_eq!(harness.log(), killed);
        assert!(harness.member(group, MemberKind::Monster, 1).is_none());
        assert!(harness.member(group, MemberKind::Gadget, 2).is_none());
        assert_eq!(harness.member(group, MemberKind::Region, 3), Some(region));
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(records.dead.contains(&(MemberKind::Monster, ConfigId(1))));
    }

    #[test]
    fn a_spawn_drops_the_members_dead_record() {
        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), GROUP)],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        for kind in [MemberKind::Monster, MemberKind::Gadget] {
            let config = if kind == MemberKind::Monster { 1 } else { 2 };
            let member = harness.member(group, kind, config).unwrap();
            harness.kill(member);
        }

        let dead = |harness: &Harness| harness.world.get::<GroupRecords>(group).unwrap().dead.len();
        assert_eq!(dead(&harness), 2);

        spawn_by_config(&mut harness.world, group, MemberKind::Monster, ConfigId(1)).unwrap();
        harness.settle();
        assert_eq!(dead(&harness), 1);

        let script = harness.world.get::<Group>(group).unwrap().script.clone();
        let source = SpawnSource::Gadget(&script.gadgets[0]);
        let values = BTreeMap::new();
        spawn_member_with_values(&mut harness.world, group, 1, source, &values).unwrap();
        harness.settle();
        assert_eq!(dead(&harness), 0);
    }

    const CREATED: &str = r#"
monsters = { { config_id = 4, monster_id = 4, pos = { x = 150, y = 0, z = 150 }, level = 1 } }
regions = { { config_id = 5, shape = 99, radius = 5, pos = { x = 150, y = 0, z = 150 } } }
init_config = { suite = 1 }
suites = { { rand_weight = 100 } }
"#;

    /// Stands in for world-ability's entity hook, which this harness does not register.
    fn ability_info(world: &World, entity: Entity, info: &mut SceneEntityInfo) {
        let authority = info.entity_authority_info.get_or_insert_default();
        authority.ability_info = Some(ability_sync_state(world, entity));
    }

    fn created() -> (Harness, Entity) {
        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), CREATED)],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let hooks = &mut harness.world.resource_mut::<InfoHooks>().entity;
        hooks.push(ability_info);
        harness.enter(OWNER, scene, Vec3::new(150.0, 0.0, 150.0));
        harness.avatar(OWNER, scene, Vec3::new(150.0, 0.0, 150.0));
        let group = harness.load(scene, 7);

        (harness, group)
    }

    #[test]
    fn values_spawn_on_the_member_and_reach_its_appear_without_a_change_notify() {
        let (mut harness, group) = created();
        harness.sent::<SceneEntityAppearNotify>();
        let script = harness.world.get::<Group>(group).unwrap().script.clone();
        let values = BTreeMap::from([("SGV_X".to_owned(), 2.0), ("Other".to_owned(), 1.0)]);

        let source = SpawnSource::Monster(&script.monsters[0]);
        let monster =
            spawn_member_with_values(&mut harness.world, group, 1, source, &values).unwrap();
        harness.settle();

        assert_eq!(harness.member(group, MemberKind::Monster, 4), Some(monster));
        let held = harness.world.get::<ServerGlobalValues>(monster).unwrap();
        let held: Vec<_> = held.iter().collect();
        assert_eq!(held, [(key_hash("SGV_X"), 2.0)]);
        let appears = harness.sent::<SceneEntityAppearNotify>();
        let [(_, appear)] = appears.as_slice() else {
            panic!("one appear, got {appears:?}");
        };

        let ability = appear.entity_list[0]
            .entity_authority_info
            .as_ref()
            .and_then(|authority| authority.ability_info.as_ref())
            .unwrap();
        let sent: Vec<_> = ability
            .sgv_dynamic_value_map
            .iter()
            .map(|entry| (entry.key.clone().unwrap().r#type, entry.value.clone()))
            .collect();
        let hash = ability_string::Type::Hash(key_hash("SGV_X").0.0);
        let value = ability_scalar_value_entry::Value::FloatValue(2.0);
        assert_eq!(sent, [(Some(hash), Some(value))]);
        assert!(harness.sent::<ServerGlobalValueChangeNotify>().is_empty());
    }

    #[test]
    fn a_members_own_script_values_are_held_from_its_spawn() {
        const VALUED: &str = r#"
monsters = { { config_id = 4, monster_id = 4, pos = { x = 150, y = 0, z = 150 }, level = 1,
    server_global_value_config = { ["SGV_X"] = 2, ["SGV_Y"] = 0.5 } } }
gadgets = { { config_id = 5, gadget_id = 5, pos = { x = 150, y = 0, z = 150 }, level = 1,
    server_global_value_config = { ["SGV_X"] = 3 } } }
init_config = { suite = 1 }
suites = { { monsters = { 4 }, gadgets = { 5 }, rand_weight = 100 } }
"#;
        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), VALUED)],
            ..Setup::default()
        };
        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);

        let value = |kind, config, key| {
            let member = harness.member(group, kind, config).unwrap();
            let values = harness.world.get::<ServerGlobalValues>(member).unwrap();
            values
                .iter()
                .find(|(held, _)| *held == key_hash(key))
                .map(|(_, value)| value)
        };
        assert_eq!(value(MemberKind::Monster, 4, "SGV_X"), Some(2.0));
        assert_eq!(value(MemberKind::Monster, 4, "SGV_Y"), Some(0.5));
        assert_eq!(value(MemberKind::Gadget, 5, "SGV_X"), Some(3.0));
    }

    #[derive(Component)]
    struct Marked;

    /// Stands in for a feature's entity hook that reads a component given at the spawn.
    fn marked_info(world: &World, entity: Entity, info: &mut SceneEntityInfo) {
        if world.get::<Marked>(entity).is_some() {
            info.life_state = MARKED_LIFE_STATE;
        }
    }

    const MARKED_LIFE_STATE: u32 = 7;

    #[test]
    fn a_component_given_to_the_spawn_rides_in_the_members_first_appear() {
        let (mut harness, group) = created();
        let hooks = &mut harness.world.resource_mut::<InfoHooks>().entity;
        hooks.push(marked_info);
        harness.sent::<SceneEntityAppearNotify>();

        let kind = MemberKind::Monster;
        let monster = spawn_by_config_with(&mut harness.world, group, kind, ConfigId(4), Marked);
        let monster = monster.unwrap();
        harness.settle();

        assert!(harness.world.get::<Marked>(monster).is_some());
        let appears = harness.sent::<SceneEntityAppearNotify>();
        let [(_, appear)] = appears.as_slice() else {
            panic!("one appear, got {appears:?}");
        };

        assert_eq!(appear.entity_list[0].life_state, MARKED_LIFE_STATE);
    }

    #[derive(Component)]
    struct Remarked;

    #[test]
    fn a_held_member_refuses_a_spawn_with_a_component_and_keeps_its_own() {
        let (mut harness, group) = created();
        let kind = MemberKind::Monster;
        let monster = spawn_by_config_with(&mut harness.world, group, kind, ConfigId(4), Marked);
        let monster = monster.unwrap();

        let again = spawn_by_config_with(&mut harness.world, group, kind, ConfigId(4), Remarked);

        assert!(matches!(
            again,
            Err(GroupError::MemberExists { config: ConfigId(4), .. })
        ));
        assert!(harness.world.get::<Remarked>(monster).is_none());
        let plain = spawn_by_config(&mut harness.world, group, kind, ConfigId(4));
        assert_eq!(plain.unwrap(), monster);
    }

    #[test]
    fn a_failed_build_despawns_the_seeded_placeholder() {
        let (mut harness, group) = created();
        let script = harness.world.get::<Group>(group).unwrap().script.clone();
        let values = BTreeMap::from([("SGV_X".to_owned(), 2.0)]);

        let source = SpawnSource::Region(&script.regions[0]);
        let spawned = spawn_member_with_values(&mut harness.world, group, 1, source, &values);

        assert!(spawned.is_err());
        let mut seeded = harness.world.query::<&ServerGlobalValues>();
        assert_eq!(seeded.iter(&harness.world).count(), 0);
        assert!(harness.member(group, MemberKind::Region, 5).is_none());
    }
}
