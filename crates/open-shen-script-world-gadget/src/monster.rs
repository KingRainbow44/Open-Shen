use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_lua::MonsterScript;
use open_shen_lua::mlua::{self, Lua, MultiValue, Table, Value};
use open_shen_proto::game::MonsterBornType;
use open_shen_resources::ZONE_AMBUSH_MONSTER;
use open_shen_script::{OrZero, ScriptCx, ScriptError, bind};
use open_shen_types::{ConfigId, EntityId, GroupId, UnixMillis, Vec3};
use open_shen_world_gadget::{Monster, force_alert};
use open_shen_world_group::group::{Group, GroupMembers, MemberKind};
use open_shen_world_group::records::GroupRecords;
use open_shen_world_group::spawn::{SpawnSource, spawn_member_with_values};
use open_shen_world_group::tide::pool::{
    PointFilter, PoolFill, PoolTideSpec, clear_pool_tide, finish_pool_tide, pause_pool_tide,
    resume_pool_tide, start_pool_tide,
};
use open_shen_world_group::{
    GroupError, finish_tide, kill_tide, member, pause_tide, resume_tide, start_tide,
};
use open_shen_world_scene::area::CurrentArea;
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::scene::SceneRoot;
use open_shen_world_scene::team::current_avatar;
use tracing::debug;

use crate::gadget::{bad, global_values, missing, own_config_id, vector};

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "CreateMonster", create_monster)?;
    bind(
        lua,
        lib,
        "CreateMonsterByConfigIdByPos",
        create_monster_by_config_id_by_pos,
    )?;
    bind(
        lua,
        lib,
        "CreateMonsterByConfigIdByPosByBornType",
        create_monster_by_config_id_by_pos_by_born_type,
    )?;
    bind(
        lua,
        lib,
        "CreateMonsterFaceAvatar",
        create_monster_face_avatar,
    )?;
    bind(lua, lib, "GetGroupMonsterCount", get_group_monster_count)?;
    bind(
        lua,
        lib,
        "GetGroupMonsterCountByGroupId",
        get_group_monster_count_by_group_id,
    )?;
    bind(
        lua,
        lib,
        "GetGroupAliveMonsterList",
        get_group_alive_monster_list,
    )?;
    bind(
        lua,
        lib,
        "GetMonsterAffixListByConfigId",
        get_monster_affix_list_by_config_id,
    )?;
    bind(lua, lib, "GetMonsterConfigId", get_monster_config_id)?;
    bind(
        lua,
        lib,
        "GetMonsterIdByEntityId",
        get_monster_id_by_entity_id,
    )?;
    bind(
        lua,
        lib,
        "SetMonsterBattleByGroup",
        set_monster_battle_by_group,
    )?;
    bind(
        lua,
        lib,
        "CreateMonsterWithGlobalValue",
        create_monster_with_global_value,
    )?;
    bind(lua, lib, "AutoMonsterTide", auto_monster_tide)?;
    bind(lua, lib, "PauseAutoMonsterTide", pause_auto_monster_tide)?;
    bind(lua, lib, "ContinueAutoMonster", continue_auto_monster)?;
    bind(lua, lib, "EndMonsterTide", end_monster_tide)?;
    bind(lua, lib, "KillMonsterTide", kill_monster_tide)?;
    bind(lua, lib, "AutoPoolMonsterTide", auto_pool_monster_tide)?;
    bind(
        lua,
        lib,
        "PauseAutoPoolMonsterTide",
        pause_auto_pool_monster_tide,
    )?;
    bind(
        lua,
        lib,
        "ResumeAutoPoolMonsterTide",
        resume_auto_pool_monster_tide,
    )?;
    bind(lua, lib, "EndPoolMonsterTide", end_pool_monster_tide)?;
    bind(lua, lib, "ClearPoolMonsterTide", clear_pool_monster_tide)?;
    bind(lua, lib, "GetMonsterID", get_monster_id)
}

/// What a script may change about a monster's entry.
#[derive(Debug)]
struct MonsterParam {
    config_id: ConfigId,
    /// 0 keeps the entry's level.
    level: u32,
    /// Empty keeps the entry's affixes.
    affixes: Vec<u32>,
    pos: Option<Vec3>,
    rot: Option<Vec3>,
    /// NONE keeps the default, a non-zero born type overrides it.
    born: MonsterBornType,
    /// Server global values set on the spawned monster.
    values: BTreeMap<String, f32>,
}

/// Spawns waiting on `CreateMonster`'s `delay_time`, keyed by the timer payload.
#[derive(Resource, Debug, Default)]
pub(crate) struct DelayedMonsters {
    next: u64,
    pending: HashMap<u64, Delayed>,
}

#[derive(Debug)]
struct Delayed {
    group: Entity,
    /// `GroupRecords::last_refresh` when scheduled.
    ///
    /// A refresh drops pending delays.
    refreshed: UnixMillis,
    param: MonsterParam,
}

/// Takes `{config_id, delay_time, level, affix_list, pos, rot, server_global_value}`.
fn create_monster(cx: &mut ScriptCx, params: Table) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    let config_id = required::<u32>(&params, "config_id")?;
    // What its Lua makes of 1.5 is unknown, so we truncate.
    let delay_s = required::<f64>(&params, "delay_time")? as u64;
    let param = MonsterParam {
        config_id: ConfigId(config_id),
        level: params
            .get::<Option<u32>>("level")
            .ok()
            .flatten()
            .unwrap_or(0),
        affixes: params
            .get::<Option<Vec<u32>>>("affix_list")
            .ok()
            .flatten()
            .unwrap_or_default(),
        pos: optional_vector(&params, "pos")?,
        rot: optional_vector(&params, "rot")?,
        born: MonsterBornType::NONE,
        values: params
            .get::<Option<BTreeMap<String, f32>>>("server_global_value")
            .map_err(|error| bad("server_global_value", &error))?
            .unwrap_or_default(),
    };

    if dead_oneoff(cx.world, group, param.config_id) {
        return Ok(0);
    }

    if delay_s == 0 {
        spawn(cx.world, group, &param)?;
    } else {
        schedule_spawn(cx.world, group, param, Duration::from_secs(delay_s))?;
    }

    Ok(0)
}

/// Takes `(config_id, {key = value})`.
///
/// A dead one-off is 0 before the values are read.
fn create_monster_with_global_value(
    cx: &mut ScriptCx,
    (config_id, values): (u32, Value),
) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    let config_id = ConfigId(config_id);
    if dead_oneoff(cx.world, group, config_id) {
        return Ok(0);
    }

    let param = MonsterParam {
        config_id,
        level: 0,
        affixes: Vec::new(),
        pos: None,
        rot: None,
        born: MonsterBornType::NONE,
        values: global_values(values)?,
    };

    spawn(cx.world, group, &param)?;

    Ok(0)
}

/// The default born type.
///
/// -2 reads -1.
fn create_monster_by_config_id_by_pos(
    cx: &mut ScriptCx,
    (config_id, pos, rot): (u32, Option<Table>, Option<Table>),
) -> Result<i64, ScriptError> {
    let born = MonsterBornType::DEFAULT.0 as u32;
    let created = create_monster_by_config_id_by_pos_by_born_type(cx, (config_id, pos, rot, born))?;

    Ok(if created == 0 { 0 } else { -1 })
}

/// A live member is -2, a dead one-off 0 with no spawn.
fn create_monster_by_config_id_by_pos_by_born_type(
    cx: &mut ScriptCx,
    (config_id, pos, rot, born_type): (u32, Option<Table>, Option<Table>, u32),
) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    let param = MonsterParam {
        config_id: ConfigId(config_id),
        level: 0,
        affixes: Vec::new(),
        pos: Some(vector("pos", pos.as_ref())?),
        rot: Some(vector("rot", rot.as_ref())?),
        born: MonsterBornType(born_type as i32),
        values: BTreeMap::new(),
    };

    if member(cx.world, group, MemberKind::Monster, param.config_id).is_some() {
        return Ok(-2);
    }

    if dead_oneoff(cx.world, group, param.config_id) {
        return Ok(0);
    }

    spawn(cx.world, group, &param)?;

    Ok(0)
}

/// `{entity_id, monsters, ranges = {near, far}, angle}`: each monster in front of the entity.
fn create_monster_face_avatar(cx: &mut ScriptCx, params: Table) -> Result<i64, ScriptError> {
    let owner = cx.world.resource::<PlayerIndex>().get(cx.frame.owner_uid);
    let scene = cx
        .world
        .get::<SceneRoot>(cx.frame.scene)
        .map(|root| root.id);
    let (Ok(group), Some(owner), Some(scene_id)) = (cx.group(), owner, scene) else {
        return Ok(FaceAvatarRefusal::NoContext.code());
    };

    let entity = match params.get::<Option<u32>>("entity_id").ok().flatten() {
        Some(0) => current_avatar(cx.world, owner),
        Some(id) => cx.scene_entity(EntityId::from_raw(id)),
        None => None,
    };

    let Some(facing) = entity.and_then(|entity| cx.world.get::<Transform>(entity).copied()) else {
        return Ok(FaceAvatarRefusal::NoEntity.code());
    };

    let angle = params.get::<Option<f32>>("angle").ok().flatten();
    let Some(angle) = angle.filter(|angle| *angle > f32::EPSILON && *angle <= 360.0) else {
        return Ok(FaceAvatarRefusal::BadShape.code());
    };

    let monsters = params.get::<Option<Vec<u32>>>("monsters").ok().flatten();
    let Some(monsters) =
        monsters.filter(|ids| ids.iter().all(|&id| in_script(cx.world, group, id)))
    else {
        return Ok(FaceAvatarRefusal::BadMonsters.code());
    };

    let ranges = params.get::<Option<Vec<f32>>>("ranges").ok().flatten();
    let Some(&[near, far]) = ranges.as_deref() else {
        return Ok(FaceAvatarRefusal::BadShape.code());
    };

    if far - near <= f32::EPSILON {
        return Ok(FaceAvatarRefusal::BadShape.code());
    }

    let area = cx
        .world
        .get::<CurrentArea>(owner)
        .map_or(0, |area| area.level1.0);
    let data = cx.world.resource::<GameData>().0.clone();
    let zones = data.scene().environment_zones.get(&scene_id);
    let mut spawns = Vec::with_capacity(monsters.len());
    for config_id in monsters {
        let placed = face_placement(
            &mut cx.world.resource_mut::<WorldRng>(),
            facing,
            angle,
            near,
            far,
        );
        let zoned = zones.and_then(|zones| zones.find(area, placed.pos, ZONE_AMBUSH_MONSTER));
        if zoned.is_none() {
            debug!(
                "CreateMonsterFaceAvatar: {:?} is in no ambush zone of area {area}",
                placed.pos
            );
            return Ok(FaceAvatarRefusal::NoZone.code());
        }

        spawns.push(MonsterParam {
            config_id: ConfigId(config_id),
            level: 0,
            affixes: Vec::new(),
            pos: Some(placed.pos),
            rot: Some(placed.rot),
            born: MonsterBornType::RANDOM,
            values: BTreeMap::new(),
        });
    }

    for param in &spawns {
        if let Err(error) = spawn(cx.world, group, param) {
            debug!("CreateMonsterFaceAvatar {}: {error}", param.config_id);
        }
    }

    Ok(0)
}

/// The refusals of a face-avatar spawn.
#[derive(Clone, Copy, Debug)]
enum FaceAvatarRefusal {
    NoContext,
    NoEntity,
    BadMonsters,
    BadShape,
    NoZone,
}

impl FaceAvatarRefusal {
    const fn code(self) -> i64 {
        match self {
            Self::NoContext => -5,
            Self::NoEntity => -1,
            Self::BadMonsters => -2,
            Self::BadShape => -3,
            Self::NoZone => -4,
        }
    }
}

fn in_script(world: &World, group: Entity, config_id: u32) -> bool {
    world.get::<Group>(group).is_some_and(|held| {
        held.script
            .monsters
            .iter()
            .any(|monster| monster.config_id == ConfigId(config_id))
    })
}

/// `length` in `[near, far)` from `facing`, `angle / 2` either side of its yaw, turned to face it.
fn face_placement(
    rng: &mut WorldRng,
    facing: Transform,
    angle: f32,
    near: f32,
    far: f32,
) -> Transform {
    let offset = unit(rng) * angle - angle / 2.0;
    let length = near + unit(rng) * (far - near);
    let mut yaw = facing.rot.y + offset + 180.0;
    if yaw > 360.0 {
        yaw -= 360.0;
    }

    let radians = yaw.to_radians();
    let pos = Vec3::new(
        facing.pos.x - radians.sin() * length,
        facing.pos.y,
        facing.pos.z - radians.cos() * length,
    );

    Transform { pos, rot: Vec3::new(0.0, yaw, 0.0) }
}

/// In `[0, 1)`: 24 bits, since an `f32` rounds a full `u32` ratio up to 1.
fn unit(rng: &mut WorldRng) -> f32 {
    (rng.next_u32() >> 8) as f32 / (1u32 << 24) as f32
}

/// Answers 0 without a group.
fn get_group_monster_count(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
    Ok(cx.group().map_or(0, |group| monster_count(cx.world, group)))
}

/// Answers 0 for a group that is not registered.
fn get_group_monster_count_by_group_id(
    cx: &mut ScriptCx,
    group_id: u32,
) -> Result<i64, ScriptError> {
    let group = cx.load_group_or_own(GroupId(group_id));
    Ok(group.map_or(0, |group| monster_count(cx.world, group)))
}

/// Lists the alive config ids in entity id order.
fn get_group_alive_monster_list(cx: &mut ScriptCx, group_id: u32) -> Result<Vec<u32>, ScriptError> {
    let group = cx.load_group_in_scene(GroupId(group_id))?;
    let Some(members) = cx.world.get::<GroupMembers>(group) else {
        return Ok(Vec::new());
    };

    let mut alive: Vec<(Option<EntityId>, u32)> = members
        .of_kind(MemberKind::Monster)
        .map(|(config_id, monster)| (cx.entity_id(monster), config_id.0))
        .collect();
    alive.sort_unstable_by_key(|(id, _)| id.map(EntityId::raw));

    Ok(alive.into_iter().map(|(_, config_id)| config_id).collect())
}

fn get_monster_affix_list_by_config_id(
    cx: &mut ScriptCx,
    (group_id, config_id): (u32, u32),
) -> Result<Vec<u32>, ScriptError> {
    let monster = find_monster(cx, GroupId(group_id), ConfigId(config_id))?;
    Ok(cx
        .world
        .get::<Monster>(monster)
        .map(|state| state.affixes.clone())
        .unwrap_or_default())
}

fn get_monster_config_id(cx: &mut ScriptCx, params: Table) -> Result<i64, ScriptError> {
    Ok(own_config_id(cx, &params, "monster_eid"))
}

/// Answers 0 for an entity that is not a monster.
fn get_monster_id_by_entity_id(cx: &mut ScriptCx, entity_id: u32) -> Result<i64, ScriptError> {
    let monster = cx.scene_entity(EntityId::from_raw(entity_id));
    Ok(monster
        .and_then(|monster| cx.world.get::<Monster>(monster))
        .map_or(0, |state| state.monster_id.0.into()))
}

/// Stands in for `GetMonsterID`, which 3.4 does not bind: answers 0 for any id.
fn get_monster_id(_: &mut ScriptCx, _: MultiValue) -> Result<OrZero, ScriptError> {
    Ok(OrZero(0))
}

/// Sets a monster's battle from `(config_id, group_id)`: group id 0 finds nothing.
fn set_monster_battle_by_group(
    cx: &mut ScriptCx,
    (config_id, group_id): (u32, u32),
) -> Result<i64, ScriptError> {
    let group = cx.load_group_in_scene(GroupId(group_id))?;
    let monster = member(cx.world, group, MemberKind::Monster, ConfigId(config_id)).ok_or(
        ScriptError::NoEntity {
            group_id: GroupId(group_id),
            config_id: ConfigId(config_id),
        },
    )?;

    force_alert(cx.world, monster);

    Ok(0)
}

fn monster_count(world: &World, group: Entity) -> i64 {
    world.get::<GroupMembers>(group).map_or(0, |members| {
        members.of_kind(MemberKind::Monster).count() as i64
    })
}

pub(crate) fn find_monster(
    cx: &mut ScriptCx,
    group_id: GroupId,
    config_id: ConfigId,
) -> Result<Entity, ScriptError> {
    let group = cx.load_group_or_own(group_id)?;
    member(cx.world, group, MemberKind::Monster, config_id).ok_or(ScriptError::NoEntity {
        group_id: if group_id.0 == 0 {
            cx.frame.group_id
        } else {
            group_id
        },
        config_id,
    })
}

fn dead_oneoff(world: &World, group: Entity, config_id: ConfigId) -> bool {
    world.get::<GroupRecords>(group).is_some_and(|records| {
        records
            .oneoff_dead
            .contains_key(&(MemberKind::Monster, config_id))
    })
}

/// A live member or a dead one-off refuses, -1 to Lua.
fn spawn(world: &mut World, group: Entity, param: &MonsterParam) -> Result<Entity, ScriptError> {
    let refused =
        |message: &str| ScriptError::BadArgument { name: "config_id", message: message.into() };
    if member(world, group, MemberKind::Monster, param.config_id).is_some() {
        return Err(refused("already spawned"));
    }

    if dead_oneoff(world, group, param.config_id) {
        return Err(refused("a dead one-off"));
    }

    let held = world
        .get::<Group>(group)
        .ok_or(GroupError::NotAGroup(group))?;
    let mut script: MonsterScript = held
        .script
        .monsters
        .iter()
        .find(|monster| monster.config_id == param.config_id)
        .cloned()
        .ok_or(GroupError::NoSuchConfig { group: held.key.group, config: param.config_id })?;
    script.pos = param.pos.unwrap_or(script.pos);
    script.rot = param.rot.unwrap_or(script.rot);
    if !param.affixes.is_empty() {
        script.affix.clone_from(&param.affixes);
    }

    let level = if param.level == 0 {
        script.level
    } else {
        param.level
    };

    let source = SpawnSource::ScriptMonster {
        script: &script,
        born: param.born,
        level_route_id: 0,
    };

    let monster = spawn_member_with_values(world, group, level, source, &param.values)?;

    Ok(monster)
}

/// A timer on the scene's game clock, owned by the group.
fn schedule_spawn(
    world: &mut World,
    group: Entity,
    param: MonsterParam,
    delay: Duration,
) -> Result<(), ScriptError> {
    let scene = world
        .get::<Group>(group)
        .ok_or(GroupError::NotAGroup(group))?
        .key
        .scene;
    let refreshed = world
        .get::<GroupRecords>(group)
        .map(|records| records.last_refresh)
        .unwrap_or_default();
    forget_unloaded(world);

    let mut delayed = world.resource_mut::<DelayedMonsters>();
    delayed.next += 1;
    let payload = delayed.next;
    let spec = TimerSpec {
        clock: Clock::Game(scene),
        delay,
        repeat: Repeat::Once,
        owner: group,
        callback: spawn_delayed,
        payload,
    };

    schedule(world, spec).map_err(GroupError::from)?;

    let entry = Delayed { group, refreshed, param };
    world
        .resource_mut::<DelayedMonsters>()
        .pending
        .insert(payload, entry);

    Ok(())
}

fn spawn_delayed(world: &mut World, fired: Fired) {
    let Some(delayed) = world
        .resource_mut::<DelayedMonsters>()
        .pending
        .remove(&fired.payload)
    else {
        return;
    };

    let config_id = delayed.param.config_id;
    let refreshed = world
        .get::<GroupRecords>(delayed.group)
        .map(|records| records.last_refresh)
        .unwrap_or_default();
    if refreshed != delayed.refreshed {
        debug!("delayed CreateMonster {config_id} dropped: its group refreshed");
        return;
    }

    if let Err(error) = spawn(world, delayed.group, &delayed.param) {
        debug!("delayed CreateMonster {config_id}: {error}");
    }
}

/// A timer whose group unloaded never fires, so its entry goes here instead.
fn forget_unloaded(world: &mut World) {
    let gone: Vec<u64> = world
        .resource::<DelayedMonsters>()
        .pending
        .iter()
        .filter(|(_, delayed)| world.get_entity(delayed.group).is_err())
        .map(|(payload, _)| *payload)
        .collect();
    let mut delayed = world.resource_mut::<DelayedMonsters>();
    for payload in gone {
        delayed.pending.remove(&payload);
    }
}

pub(crate) fn required<T: mlua::FromLua>(
    params: &Table,
    name: &'static str,
) -> Result<T, ScriptError> {
    let value: Option<T> = params.get(name).map_err(|error| bad(name, &error))?;
    value.ok_or_else(|| missing(name))
}

/// A present `pos` or `rot` that does not read as `{x, y, z}` fails the call.
fn optional_vector(params: &Table, name: &'static str) -> Result<Option<Vec3>, ScriptError> {
    let table: Option<Table> = params.get(name).map_err(|error| bad(name, &error))?;
    table.map(|table| vector(name, Some(&table))).transpose()
}

/// Takes `(tide_index, group_id, config_ids, total, min_alive, max_alive)`.
///
/// Group id 0 finds nothing.
fn auto_monster_tide(
    cx: &mut ScriptCx,
    (index, group_id, config_ids, total, min_alive, max_alive): (u32, u32, Vec<u32>, u32, u32, u32),
) -> Result<i64, ScriptError> {
    let group = cx.load_group_in_scene(GroupId(group_id))?;
    if config_ids.is_empty() {
        return Err(ScriptError::BadArgument {
            name: "monster_config_id_vec",
            message: "empty".into(),
        });
    }

    // A tide that could need more monsters alive than it has config ids is refused.
    if !usize::try_from(max_alive).is_ok_and(|max| max <= config_ids.len()) {
        return Err(ScriptError::BadArgument {
            name: "max_monster_count",
            message: format!("{max_alive} is above the {} config ids", config_ids.len()),
        });
    }

    let configs = config_ids.into_iter().map(ConfigId).collect();
    start_tide(cx.world, group, index, configs, total, min_alive, max_alive)?;

    Ok(0)
}

/// Takes `(group_id, tide_index)`.
///
/// Group id 0 finds nothing.
fn pause_auto_monster_tide(
    cx: &mut ScriptCx,
    (group_id, index): (u32, u32),
) -> Result<i64, ScriptError> {
    let group = cx.load_group_in_scene(GroupId(group_id))?;
    tide_status(pause_tide(cx.world, group, index), index)
}

/// Takes `(group_id, tide_index)`.
///
/// Refills at once.
fn continue_auto_monster(
    cx: &mut ScriptCx,
    (group_id, index): (u32, u32),
) -> Result<i64, ScriptError> {
    let group = cx.load_group_in_scene(GroupId(group_id))?;
    tide_status(resume_tide(cx.world, group, index), index)
}

/// Takes `(group_id, tide_index, end_type)`.
///
/// `end_type` is `MONSTER_TIDE_OVER`'s `param1`.
fn end_monster_tide(
    cx: &mut ScriptCx,
    (group_id, index, end_type): (u32, u32, u32),
) -> Result<i64, ScriptError> {
    let group = cx.load_group_in_scene(GroupId(group_id))?;
    // Passed on as signed.
    let end_type = end_type as i32;

    tide_status(finish_tide(cx.world, group, index, end_type), index)
}

/// Takes `(group_id, tide_index)`.
///
/// Group id 0 is the own group here, unlike the other tide calls.
fn kill_monster_tide(cx: &mut ScriptCx, (group_id, index): (u32, u32)) -> Result<i64, ScriptError> {
    let group = cx.load_group_or_own(GroupId(group_id))?;
    tide_status(kill_tide(cx.world, group, index), index)
}

/// Takes `(tide_index, group_id, pool_list, point_array_id, point_id_list, ...)`.
///
/// The rest are `affix_list` and `param_table`.
fn auto_pool_monster_tide(
    cx: &mut ScriptCx,
    (index, group_id, pools, point_array, _, affix, params): PoolTideArgs,
) -> Result<i64, ScriptError> {
    let group = cx.load_group_or_own(GroupId(group_id))?;
    // Route-bound pool tides are unbuilt, though tower defense group 242006033 asks for one.
    if point_array != 0 {
        return Err(ScriptError::BadArgument {
            name: "point_array_id",
            message: "pool tide monster routes are unbuilt".into(),
        });
    }

    let count = |name: &'static str| -> Result<u32, ScriptError> {
        let value: Option<u32> = params.get(name).map_err(|error| bad(name, &error))?;
        value.ok_or_else(|| missing(name))
    };

    let (total, min_alive, max_alive) = (
        count("total_count")?,
        count("min_count")?,
        count("max_count")?,
    );
    let values = match params.get::<Value>("sgv_map") {
        Ok(Value::Nil) => BTreeMap::new(),
        Ok(values) => global_values(values)?,
        Err(error) => return Err(bad("sgv_map", &error)),
    };

    let fill = pool_fill(&params)?;
    let filter = pool_filter(&params)?;

    let bound = u32::try_from(pools.len()).unwrap_or(u32::MAX);
    if bound == 0 {
        return Err(missing("pool_list"));
    }

    let pick = cx.world.resource_mut::<WorldRng>().below(bound);
    let spec = PoolTideSpec {
        pool: pools[pick as usize],
        affix,
        filter,
        ordered: table_flag(&params, "is_ordered"),
        total,
        min_alive,
        max_alive,
        values,
        fill,
    };

    start_pool_tide(cx.world, group, index, spec)?;

    Ok(0)
}

type PoolTideArgs = (u32, u32, Vec<u32>, u32, Value, Vec<u32>, Table);

/// A bad optional key reads as 0.
fn table_number(params: &Table, name: &str) -> u32 {
    params.get::<Option<u32>>(name).ok().flatten().unwrap_or(0)
}

/// A bad optional key reads as false.
fn table_flag(params: &Table, name: &str) -> bool {
    params
        .get::<Option<bool>>(name)
        .ok()
        .flatten()
        .unwrap_or(false)
}

/// The fill rule of a pool tide: on a death unless `fill_time` asks for a timer.
fn pool_fill(params: &Table) -> Result<PoolFill, ScriptError> {
    match (
        table_number(params, "fill_time"),
        table_number(params, "fill_count"),
    ) {
        (0, _) => Ok(PoolFill::OnDeath),
        (_, 0) => Err(ScriptError::BadArgument {
            name: "fill_count",
            message: "0 with a fill_time".into(),
        }),
        (every_s, count) => Ok(PoolFill::OnTimer { every_s, count }),
    }
}

/// The point filter of a pool tide from its `tag` and `is_tag_bit_match`.
fn pool_filter(params: &Table) -> Result<PointFilter, ScriptError> {
    match (
        table_number(params, "tag"),
        table_flag(params, "is_tag_bit_match"),
    ) {
        (0, false) => Ok(PointFilter::Any),
        (0, true) => Ok(PointFilter::BitMatch),
        (tag, false) => Ok(PointFilter::Tag(tag)),
        (_, true) => Err(ScriptError::BadArgument {
            name: "is_tag_bit_match",
            message: "set with a tag".into(),
        }),
    }
}

/// Takes `(group_id, tide_index)`.
///
/// Group id 0 finds nothing.
fn pause_auto_pool_monster_tide(
    cx: &mut ScriptCx,
    (group_id, index): (u32, u32),
) -> Result<i64, ScriptError> {
    let group = cx.load_group_in_scene(GroupId(group_id))?;
    tide_status(pause_pool_tide(cx.world, group, index), index)
}

/// Takes `(group_id, tide_index)`.
///
/// Refills at once, a timer tide only once due.
fn resume_auto_pool_monster_tide(
    cx: &mut ScriptCx,
    (group_id, index): (u32, u32),
) -> Result<i64, ScriptError> {
    let group = cx.load_group_in_scene(GroupId(group_id))?;
    tide_status(resume_pool_tide(cx.world, group, index), index)
}

/// Takes `(group_id, tide_index)`.
///
/// Answers 0 for a missing or finished tide.
fn end_pool_monster_tide(
    cx: &mut ScriptCx,
    (group_id, index): (u32, u32),
) -> Result<i64, ScriptError> {
    let group = cx.load_group_in_scene(GroupId(group_id))?;
    finish_pool_tide(cx.world, group, index);

    Ok(0)
}

/// Takes `(group_id, tide_index)`.
///
/// Answers 0 for a missing tide.
fn clear_pool_monster_tide(
    cx: &mut ScriptCx,
    (group_id, index): (u32, u32),
) -> Result<i64, ScriptError> {
    let group = cx.load_group_in_scene(GroupId(group_id))?;
    clear_pool_tide(cx.world, group, index);

    Ok(0)
}

fn tide_status(done: bool, index: u32) -> Result<i64, ScriptError> {
    if !done {
        return Err(ScriptError::BadArgument {
            name: "tide_index",
            message: format!("no tide {index} in that state"),
        });
    }

    Ok(0)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_ecs::prelude::{ChildOf, Entity};
    use open_shen_lua::ScriptEvent;
    use open_shen_proto::game::{
        MonsterBornType, ServerGlobalValueChangeNotify, scene_entity_info,
    };
    use open_shen_resources::key_hash;
    use open_shen_types::{ConfigId, EntityCategory, EntityId, SceneId, Vec3};
    use open_shen_world_ability::dynamic_value;
    use open_shen_world_combat::{HpReason, kill};
    use open_shen_world_gadget::Monster;
    use open_shen_world_group::challenge::{ChallengeIndex, is_running};
    use open_shen_world_group::consts::EventType;
    use open_shen_world_group::group::MemberKind;
    use open_shen_world_group::records::GroupRecords;
    use open_shen_world_group::suite::{ChestRecords, set_suite};
    use open_shen_world_scene::area::CurrentArea;
    use open_shen_world_scene::entity::Transform;
    use open_shen_world_scene::ids::{AreaId, InScene};
    use open_shen_world_scene::info::build_entity_info;
    use open_shen_world_scene::team::{CurrentAvatar, OnField};

    use crate::testing::{AMBUSH_AREA, HILI, Harness, KILL_COUNT, PLAIN};

    fn own_group(body: &str) -> String {
        let monster = |config: u32, extra: &str| {
            format!(
                "{{ config_id = {config}, monster_id = {HILI}, \
                   pos = {{ x = 150, y = 0, z = 150 }}, level = 5{extra} }},\n"
            )
        };
        format!(
            "monsters = {{\n{}{}{}{}{}}}\n\
             gadgets = {{ {{ config_id = 1, gadget_id = {PLAIN}, \
               pos = {{ x = 151, y = 0, z = 150 }}, level = 1 }} }}\n\
             triggers = {{\n\
               {{ config_id = 100, name = \"call\", event = EventType.EVENT_LUA_NOTIFY, \
                  source = \"\", action = \"action_call\", trigger_count = 0 }},\n\
               {{ config_id = 101, name = \"died\", event = EventType.EVENT_ANY_MONSTER_DIE, \
                  source = \"\", condition = \"condition_died\", action = \"\", \
                  trigger_count = 0 }},\n\
             }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 10 }}, gadgets = {{ 1 }}, \
               triggers = {{ \"call\", \"died\" }}, rand_weight = 100 }} }}\n\
             function condition_died(context, evt)\n\
               Record(context, 'died ' .. ScriptLib.GetGroupMonsterCount(context))\n\
               return false\n\
             end\n\
             function action_call(context, evt)\n{body}\nend\n",
            monster(10, ""),
            monster(11, ""),
            monster(12, ", isOneoff = true"),
            monster(13, ""),
            monster(14, ""),
        )
    }

    fn other_group() -> String {
        format!(
            "monsters = {{ {{ config_id = 1, monster_id = {HILI}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1 }}, rand_weight = 100 }} }}\n"
        )
    }

    fn harness(body: &str) -> (Harness, Entity, Entity) {
        let own = own_group(body);
        let other = other_group();
        let mut harness = Harness::new(&[(7, own.as_str()), (8, other.as_str())]);
        let own = harness.load(7);
        let other = harness.load(8);

        (harness, own, other)
    }

    fn entity_id(harness: &Harness, entity: Entity) -> i64 {
        harness
            .world
            .get::<InScene>(entity)
            .unwrap()
            .id
            .raw()
            .into()
    }

    #[test]
    fn auto_monster_tide_starts_a_tide_in_the_named_group() {
        let (mut harness, own, _) = harness(
            "Record(context, ScriptLib.AutoMonsterTide(context, 1, 7, { 11, 13 }, 4, 1, 2))\n\
             Record(context, ScriptLib.AutoMonsterTide(context, 1, 7, { 14 }, 4, 1, 1))\n\
             Record(context, ScriptLib.AutoMonsterTide(context, 2, 7, { 14 }, 4, 1, 2))\n\
             Record(context, ScriptLib.AutoMonsterTide(context, 3, 7, {}, 4, 0, 0))\n\
             Record(context, ScriptLib.AutoMonsterTide(context, 4, 0, { 14 }, 1, 1, 1))\n\
             Record(context, ScriptLib.AutoMonsterTide(context, 5, 7, 14, 1, 1, 1))",
        );

        harness.notify(own);

        assert_eq!(harness.log(), ["0", "-1", "-1", "-1", "-1", "-1"]);
        assert!(harness.monster(own, 11).is_some());
        assert!(harness.monster(own, 13).is_some());
        assert!(harness.monster(own, 14).is_none());
    }

    #[test]
    fn a_paused_tide_refills_only_once_continued() {
        let (mut harness, own, _) = harness(
            "step = (step or 0) + 1\n\
             if step == 1 then\n\
               ScriptLib.AutoMonsterTide(context, 1, 7, { 11, 13 }, 0, 1, 1)\n\
               Record(context, ScriptLib.PauseAutoMonsterTide(context, 7, 1))\n\
               Record(context, ScriptLib.PauseAutoMonsterTide(context, 7, 1))\n\
               Record(context, ScriptLib.PauseAutoMonsterTide(context, 0, 1))\n\
               ScriptLib.KillEntityByConfigId(context, { config_id = 11, \
                 entity_type = EntityType.MONSTER })\n\
             else\n\
               Record(context, ScriptLib.ContinueAutoMonster(context, 7, 1))\n\
               Record(context, ScriptLib.ContinueAutoMonster(context, 7, 1))\n\
               Record(context, ScriptLib.ContinueAutoMonster(context, 7, 2))\n\
               Record(context, ScriptLib.ContinueAutoMonster(context, 0, 1))\n\
             end",
        );

        harness.notify(own);
        let paused = harness.monster(own, 13);
        harness.notify(own);

        assert!(paused.is_none());
        assert!(harness.monster(own, 13).is_some());
        let log = harness.log();
        let calls: Vec<&String> = log
            .iter()
            .filter(|line| !line.starts_with("died"))
            .collect();
        assert_eq!(calls, ["0", "-1", "-1", "0", "-1", "-1", "-1"]);
    }

    #[test]
    fn an_ended_tide_stops_and_a_killed_one_takes_its_monsters_without_a_death() {
        let (mut harness, own, _) = harness(
            "ScriptLib.AutoMonsterTide(context, 1, 7, { 11, 13 }, 0, 2, 2)\n\
             Record(context, ScriptLib.EndMonsterTide(context, 7, 1, 3))\n\
             Record(context, ScriptLib.EndMonsterTide(context, 7, 1, 3))\n\
             Record(context, ScriptLib.EndMonsterTide(context, 0, 1, 3))\n\
             Record(context, ScriptLib.KillMonsterTide(context, 0, 1))\n\
             Record(context, ScriptLib.KillMonsterTide(context, 7, 1))\n\
             Record(context, ScriptLib.KillMonsterTide(context, 9, 1))",
        );

        harness.notify(own);

        assert_eq!(harness.log(), ["0", "-1", "-1", "0", "-1", "-1"]);
        assert!(harness.monster(own, 11).is_none());
        assert!(harness.monster(own, 13).is_none());
    }

    fn pool_group(body: &str) -> String {
        format!(
            "points = {{\n\
               {{ config_id = 21, pos = {{ x = 150, y = 0, z = 150 }}, tag = 2 }},\n\
               {{ config_id = 22, pos = {{ x = 152, y = 0, z = 150 }}, tag = 2 }},\n\
             }}\n\
             triggers = {{\n\
               {{ config_id = 100, name = \"call\", event = EventType.EVENT_LUA_NOTIFY, \
                  source = \"\", action = \"action_call\", trigger_count = 0 }},\n\
             }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ triggers = {{ \"call\" }}, rand_weight = 100 }} }}\n\
             function action_call(context, evt)\n{body}\nend\n"
        )
    }

    #[test]
    fn pool_monster_tides_start_pause_resume_end_and_clear_as_official() {
        use std::collections::BTreeMap;
        use std::sync::Arc;

        use open_shen_lua::{MonsterPoolScript, MonsterScript};
        use open_shen_world_group::tide::pool::MonsterPools;

        let params = "{ total_count = 4, min_count = 1, max_count = 1, tag = 2 }";
        let body = format!(
            "Record(context, ScriptLib.AutoPoolMonsterTide(context, 1, 0, {{ 5 }}, 0, {{}}, {{}}, {params}))\n\
             Record(context, ScriptLib.GetGroupMonsterCount(context))\n\
             Record(context, ScriptLib.AutoPoolMonsterTide(context, 2, 7, {{ 5 }}, 0, {{}}, {{}}, \
               {{ total_count = 4, min_count = 1, max_count = 2, tag = 2 }}))\n\
             Record(context, ScriptLib.AutoPoolMonsterTide(context, 3, 7, {{ 6 }}, 0, {{}}, {{}}, {params}))\n\
             Record(context, ScriptLib.AutoPoolMonsterTide(context, 3, 7, {{ 5 }}, 0, {{}}, {{}}, \
               {{ total_count = 4, min_count = 1 }}))\n\
             Record(context, ScriptLib.AutoPoolMonsterTide(context, 3, 7, {{ 5 }}, 0, {{}}, {{}}, \
               {{ total_count = 4, min_count = 1, max_count = 1, tag = 2, is_tag_bit_match = true }}))\n\
             Record(context, ScriptLib.AutoPoolMonsterTide(context, 3, 7, {{ 5 }}, 9, {{ 1 }}, {{}}, {params}))\n\
             Record(context, ScriptLib.AutoPoolMonsterTide(context, 3, 7, {{ 5 }}, 0, {{}}, {{}}, \
               {{ total_count = 4, min_count = 1, max_count = 1, tag = 2, fill_time = 5 }}))\n\
             Record(context, ScriptLib.AutoPoolMonsterTide(context, 3, 7, {{ 5 }}, 0, {{}}, {{}}, \
               {{ total_count = 4, min_count = 1, max_count = 1, tag = 2, fill_time = 5, fill_count = 1 }}))\n\
             Record(context, ScriptLib.PauseAutoPoolMonsterTide(context, 7, 1))\n\
             Record(context, ScriptLib.PauseAutoPoolMonsterTide(context, 7, 1))\n\
             Record(context, ScriptLib.ResumeAutoPoolMonsterTide(context, 0, 1))\n\
             Record(context, ScriptLib.ResumeAutoPoolMonsterTide(context, 7, 1))\n\
             Record(context, ScriptLib.EndPoolMonsterTide(context, 7, 9))\n\
             Record(context, ScriptLib.ClearPoolMonsterTide(context, 9, 1))\n\
             Record(context, ScriptLib.ClearPoolMonsterTide(context, 7, 1))\n\
             Record(context, ScriptLib.ClearPoolMonsterTide(context, 7, 1))"
        );
        let source = pool_group(&body);
        let mut harness = Harness::new(&[(7, source.as_str())]);
        let monster = MonsterScript {
            config_id: ConfigId(0),
            monster_id: HILI,
            pos: Vec3::ZERO,
            rot: Vec3::ZERO,
            level: 1,
            area_id: None,
            room: 0,
            drop_id: None,
            drop_tag: None,
            pose_id: None,
            affix: Vec::new(),
            is_oneoff: false,
            persistent: false,
            disable_wander: false,
            is_elite: false,
            is_light_config: false,
            title_id: None,
            special_name_id: None,
            ai_config_id: None,
            vision_level: None,
            tag: 2,
            kill_score: 0,
            guest_ban_drop: 0,
            ban_excel_drop: false,
            climate_area_id: 0,
            server_global_values: BTreeMap::new(),
            mark_flag: 0,
        };

        let pool = MonsterPoolScript {
            pool_id: 5,
            monsters: vec![monster.clone(), monster],
        };

        let pools = BTreeMap::from([(5, pool)]);
        harness.world.insert_resource(MonsterPools(Arc::new(pools)));
        let own = harness.load(7);

        harness.notify(own);

        let expected = [
            "0", "1", "-1", "-1", "-1", "-1", "-1", "-1", "0", "0", "-1", "-1", "0", "0", "-1",
            "0", "0",
        ];
        assert_eq!(harness.log(), expected);
        assert!(harness.monster(own, 21).is_none());
    }

    #[test]
    fn create_monster_spawns_once_and_skips_a_dead_one_off() {
        let (mut harness, own, _) = harness(
            "Record(context, ScriptLib.CreateMonster(context, { config_id = 11, delay_time = 0 }))\n\
             Record(context, ScriptLib.CreateMonster(context, { config_id = 11, delay_time = 0 }))\n\
             Record(context, ScriptLib.CreateMonster(context, { config_id = 12, delay_time = 0 }))\n\
             Record(context, ScriptLib.CreateMonster(context, { config_id = 99, delay_time = 0 }))\n\
             Record(context, ScriptLib.CreateMonster(context, { config_id = 13 }))\n\
             Record(context, ScriptLib.CreateMonster(context, { delay_time = 0 }))",
        );
        harness
            .world
            .get_mut::<GroupRecords>(own)
            .unwrap()
            .oneoff_dead
            .insert((MemberKind::Monster, ConfigId(12)), 0);
        harness.notify(own);
        assert_eq!(harness.log(), ["0", "-1", "0", "-1", "-1", "-1"]);
        assert!(harness.monster(own, 11).is_some());
        assert!(harness.monster(own, 12).is_none());
        assert!(harness.monster(own, 13).is_none());
    }

    #[test]
    fn a_created_monster_is_saved_and_comes_back_when_its_group_loads_again() {
        let (mut harness, own, _) = harness(
            "Record(context, ScriptLib.CreateMonster(context, { config_id = 11, delay_time = 0 }))",
        );
        harness.notify(own);
        assert_eq!(harness.log(), ["0"]);
        harness.unload(own);
        let own = harness.load(7);
        assert!(harness.monster(own, 10).is_some());
        assert!(harness.monster(own, 11).is_some());
    }

    #[test]
    fn create_monster_takes_the_level_affixes_and_place_it_is_given() {
        let (mut harness, own, _) = harness(
            "Record(context, ScriptLib.CreateMonster(context, { config_id = 11, delay_time = 0, \
               level = 30, affix_list = { 1001 }, pos = { x = 1, y = 2, z = 3 }, \
               rot = { x = 0, y = 90, z = 0 } }))\n\
             Record(context, ScriptLib.CreateMonster(context, { config_id = 13, delay_time = 0, \
               pos = { x = 1 } }))\n\
             Record(context, ScriptLib.CreateMonster(context, { config_id = 13, delay_time = 0, \
               server_global_value = 5 }))\n\
             Record(context, ScriptLib.CreateMonster(context, { config_id = 14, delay_time = 0, \
               affix_list = 7, server_global_value = { SGV_Alert = 1 } }))",
        );

        harness.notify(own);
        assert_eq!(harness.log(), ["0", "-1", "-1", "0"]);

        let monster = harness.monster(own, 11).unwrap();
        let state = harness.world.get::<Monster>(monster).unwrap();
        assert_eq!(
            (state.level, state.affixes.as_slice()),
            (30, &[1001, 9009][..])
        );

        let transform = harness.world.get::<Transform>(monster).unwrap();
        assert_eq!(transform.pos, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(transform.rot, Vec3::new(0.0, 90.0, 0.0));

        let plain = harness.monster(own, 14).unwrap();
        let state = harness.world.get::<Monster>(plain).unwrap();
        assert_eq!((state.level, state.affixes.as_slice()), (5, &[9009][..]));
        assert!(harness.monster(own, 13).is_none());

        let alert = dynamic_value(&harness.world, plain, key_hash("SGV_Alert"));
        assert_eq!(alert, Some(1.0));
        assert_eq!(harness.sent_count::<ServerGlobalValueChangeNotify>(), 0);
    }

    #[test]
    fn create_monster_with_global_value_sets_them_on_the_new_monster() {
        let (mut harness, own, _) = harness(
            "Record(context, ScriptLib.CreateMonsterWithGlobalValue(context, 11, { SGV_Stage = 2 }))\n\
             Record(context, ScriptLib.CreateMonsterWithGlobalValue(context, 11, {}))\n\
             Record(context, ScriptLib.CreateMonsterWithGlobalValue(context, 12, 5))\n\
             Record(context, ScriptLib.CreateMonsterWithGlobalValue(context, 13, 5))\n\
             Record(context, ScriptLib.CreateMonsterWithGlobalValue(context, 99, {}))",
        );
        harness
            .world
            .get_mut::<GroupRecords>(own)
            .unwrap()
            .oneoff_dead
            .insert((MemberKind::Monster, ConfigId(12)), 0);

        harness.notify(own);

        assert_eq!(harness.log(), ["0", "-1", "0", "-1", "-1"]);
        let monster = harness.monster(own, 11).unwrap();
        let stage = dynamic_value(&harness.world, monster, key_hash("SGV_Stage"));
        assert_eq!(stage, Some(2.0));
        assert_eq!(harness.sent_count::<ServerGlobalValueChangeNotify>(), 0);
        assert!(harness.monster(own, 12).is_none());
        assert!(harness.monster(own, 13).is_none());
    }

    #[test]
    fn a_delayed_monster_spawns_on_the_scene_clock() {
        let (mut harness, own, _) = harness(
            "Record(context, ScriptLib.CreateMonster(context, { config_id = 11, delay_time = 2 }))\n\
             Record(context, ScriptLib.CreateMonster(context, { config_id = 13, delay_time = 1.5 }))",
        );
        harness.notify(own);
        assert_eq!(harness.log(), ["0", "0"]);
        assert!(harness.monster(own, 11).is_none());
        assert!(harness.monster(own, 13).is_none());
        harness.advance(Duration::from_secs(1));
        assert!(harness.monster(own, 11).is_none());
        assert!(harness.monster(own, 13).is_some(), "1.5 truncates to 1 s");
        harness.advance(Duration::from_secs(1));
        assert!(harness.monster(own, 11).is_some());
    }

    #[test]
    fn a_refresh_drops_a_delayed_monster() {
        let (mut harness, own, _) = harness(
            "Record(context, ScriptLib.CreateMonster(context, { config_id = 11, delay_time = 3 }))",
        );
        harness.notify(own);
        harness.advance(Duration::from_secs(1));
        set_suite(&mut harness.world, own, 1, ChestRecords::Keep).unwrap();
        harness.advance(Duration::from_secs(3));
        assert_eq!(harness.log(), ["0"]);
        assert!(harness.monster(own, 11).is_none());
    }

    #[test]
    fn an_unloaded_group_never_spawns_its_delayed_monster() {
        let (mut harness, own, _) = harness(
            "Record(context, ScriptLib.CreateMonster(context, { config_id = 11, delay_time = 2 }))",
        );
        harness.notify(own);
        harness.unload(own);
        let own = harness.load(7);
        harness.advance(Duration::from_secs(3));
        assert!(harness.monster(own, 11).is_none());
    }

    #[test]
    fn a_delayed_monster_spawns_after_a_refresh_it_followed() {
        let (mut harness, own, _) = harness(
            "Record(context, ScriptLib.CreateMonster(context, { config_id = 11, delay_time = 2 }))",
        );
        harness.advance(Duration::from_secs(1));
        set_suite(&mut harness.world, own, 1, ChestRecords::Keep).unwrap();
        harness.notify(own);
        harness.advance(Duration::from_secs(2));
        assert_eq!(harness.log(), ["0"]);
        assert!(harness.monster(own, 11).is_some());
    }

    #[test]
    fn create_monster_by_pos_needs_a_place_and_refuses_a_live_one() {
        let (mut harness, own, _) = harness(
            "Record(context, ScriptLib.CreateMonsterByConfigIdByPos(context, 11, \
               { x = 1, y = 2, z = 3 }, { x = 0, y = 45, z = 0 }))\n\
             Record(context, ScriptLib.CreateMonsterByConfigIdByPos(context, 11, \
               { x = 1, y = 2, z = 3 }, { x = 0, y = 45, z = 0 }))\n\
             Record(context, ScriptLib.CreateMonsterByConfigIdByPos(context, 13, nil, \
               { x = 0, y = 45, z = 0 }))\n\
             Record(context, ScriptLib.CreateMonsterByConfigIdByPos(context, 12, \
               { x = 1, y = 2, z = 3 }, { x = 0, y = 45, z = 0 }))",
        );
        harness
            .world
            .get_mut::<GroupRecords>(own)
            .unwrap()
            .oneoff_dead
            .insert((MemberKind::Monster, ConfigId(12)), 0);
        harness.notify(own);
        assert_eq!(harness.log(), ["0", "-1", "-1", "0"]);
        let monster = harness.monster(own, 11).unwrap();
        let transform = harness.world.get::<Transform>(monster).unwrap();
        assert_eq!(transform.pos, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(transform.rot, Vec3::new(0.0, 45.0, 0.0));
        assert!(harness.monster(own, 12).is_none());
    }

    #[test]
    fn create_monster_by_born_type_appears_with_that_born_type() {
        let (mut harness, own, _) = harness(
            "Record(context, ScriptLib.CreateMonsterByConfigIdByPosByBornType(context, 11, \
               { x = 1, y = 2, z = 3 }, { x = 0, y = 45, z = 0 }, 2))\n\
             Record(context, ScriptLib.CreateMonsterByConfigIdByPosByBornType(context, 11, \
               { x = 1, y = 2, z = 3 }, { x = 0, y = 45, z = 0 }, 2))\n\
             Record(context, ScriptLib.CreateMonsterByConfigIdByPos(context, 13, \
               { x = 1, y = 2, z = 3 }, { x = 0, y = 45, z = 0 }))",
        );
        harness.notify(own);
        assert_eq!(harness.log(), ["0", "-2", "0"]);
        let born = |config| {
            let monster = harness.monster(own, config).unwrap();
            match build_entity_info(&harness.world, monster).entity {
                Some(scene_entity_info::Entity::Monster(info)) => info.born_type,
                _ => panic!("no monster member"),
            }
        };

        assert_eq!(born(11), MonsterBornType::RANDOM);
        assert_eq!(born(13), MonsterBornType::DEFAULT);
    }

    /// Owner in level-1 area `area` with `avatar` current.
    ///
    /// A `call` may name `g`, gadget 1's id.
    fn face_avatar(area: u32, avatar: Option<Transform>, calls: &[&str]) -> (Harness, Entity) {
        let body: Vec<String> = calls
            .iter()
            .map(|call| {
                format!("Record(context, ScriptLib.CreateMonsterFaceAvatar(context, {{ {call} }}))")
            })
            .collect();
        let body = format!(
            "local g = ScriptLib.GetEntityIdByConfigId(context, 1)\n{}",
            body.join("\n")
        );
        let (mut harness, own, _) = harness(&body);
        let area = CurrentArea {
            scene: SceneId(3),
            level1: AreaId(area),
            level2: AreaId(0),
        };

        let player = harness.player();
        harness.world.entity_mut(player).insert(area);
        if let Some(transform) = avatar {
            let weapon_id = EntityId::new(EntityCategory::Weapon, 1).unwrap();
            let field = OnField { slot: 0, weapon_id };
            let avatar = (field, CurrentAvatar, transform, ChildOf(player));
            harness.world.spawn(avatar);
        }

        harness.notify(own);

        (harness, own)
    }

    #[test]
    fn create_monster_face_avatar_places_each_monster_in_front_of_the_entity() {
        let (mut harness, own) = face_avatar(
            AMBUSH_AREA,
            None,
            &["entity_id = g, monsters = { 13, 14 }, ranges = { 5, 10 }, angle = 90"],
        );

        assert_eq!(harness.log(), ["0"]);
        let gadget = harness.gadget(own, 1).unwrap();
        let from = harness.world.get::<Transform>(gadget).unwrap().pos;
        for config in [13, 14] {
            let monster = harness.monster(own, config).unwrap();
            let placed = *harness.world.get::<Transform>(monster).unwrap();
            let (dx, dz) = (placed.pos.x - from.x, placed.pos.z - from.z);
            let length = dx.hypot(dz);
            assert!((5.0..10.0).contains(&length), "{config} at {length}");
            assert_eq!(placed.pos.y, from.y);
            // The gadget faces yaw 0, so each monster stands ahead of it, turned back to face it.
            assert!(
                (135.0..225.0).contains(&placed.rot.y),
                "{config} yaw {}",
                placed.rot.y
            );
            assert!(dz > 0.0);
            let born = match build_entity_info(&harness.world, monster).entity {
                Some(scene_entity_info::Entity::Monster(info)) => info.born_type,
                _ => panic!("no monster member"),
            };

            assert_eq!(born, MonsterBornType::RANDOM);
        }
    }

    #[test]
    fn entity_zero_places_the_monsters_in_front_of_the_owners_current_avatar() {
        let from = Vec3::new(100.0, 5.0, 100.0);
        let avatar = Transform { pos: from, rot: Vec3::new(0.0, 90.0, 0.0) };
        let (mut harness, own) = face_avatar(
            AMBUSH_AREA,
            Some(avatar),
            &["entity_id = 0, monsters = { 13, 14 }, ranges = { 5, 10 }, angle = 90"],
        );

        assert_eq!(harness.log(), ["0"]);
        for config in [13, 14] {
            let monster = harness.monster(own, config).unwrap();
            let placed = *harness.world.get::<Transform>(monster).unwrap();
            let (dx, dz) = (placed.pos.x - from.x, placed.pos.z - from.z);
            let length = dx.hypot(dz);
            assert!((5.0..10.0).contains(&length), "{config} at {length}");
            assert_eq!(placed.pos.y, from.y);
            // The avatar faces +x at yaw 90, so each monster stands east of it, turned west.
            assert!(dx > 0.0, "{config} at dx {dx}");
            assert!(
                (225.0..315.0).contains(&placed.rot.y),
                "{config} yaw {}",
                placed.rot.y
            );
        }
    }

    #[test]
    fn create_monster_face_avatar_answers_official_codes() {
        let (mut harness, own) = face_avatar(
            AMBUSH_AREA,
            None,
            &[
                "monsters = { 13 }, ranges = { 5, 10 }, angle = 90",
                "entity_id = 0, monsters = { 13 }, ranges = { 5, 10 }, angle = 90",
                "entity_id = 999999, monsters = { 13 }, ranges = { 5, 10 }, angle = 90",
                "entity_id = g, monsters = { 13 }, ranges = { 5, 10 }, angle = 0",
                "entity_id = g, monsters = { 13 }, ranges = { 5, 10 }, angle = 400",
                "entity_id = g, monsters = { 99 }, ranges = { 5, 10 }, angle = 90",
                "entity_id = g, monsters = 5, ranges = { 5, 10 }, angle = 90",
                "entity_id = g, monsters = { 13 }, ranges = { 10, 5 }, angle = 90",
                "entity_id = g, monsters = { 13 }, ranges = { 5 }, angle = 90",
                "entity_id = g, monsters = { 10 }, ranges = { 5, 10 }, angle = 90",
            ],
        );

        let codes = ["-1", "-1", "-1", "-3", "-3", "-2", "-2", "-3", "-3", "0"];
        assert_eq!(harness.log(), codes);
        assert!(harness.monster(own, 13).is_none());

        let (mut harness, own) = face_avatar(
            AMBUSH_AREA + 1,
            None,
            &["entity_id = g, monsters = { 13, 14 }, ranges = { 5, 10 }, angle = 90"],
        );
        assert_eq!(harness.log(), ["-4"]);
        assert!(harness.monster(own, 13).is_none());
        assert!(harness.monster(own, 14).is_none());
    }

    #[test]
    fn monster_counts_drop_a_killed_monster_before_its_die_triggers_run() {
        let (mut harness, own, _) = harness(
            "Record(context, ScriptLib.GetGroupMonsterCount(context))\n\
             Record(context, ScriptLib.GetGroupMonsterCountByGroupId(context, 0))\n\
             Record(context, ScriptLib.GetGroupMonsterCountByGroupId(context, 8))\n\
             Record(context, ScriptLib.GetGroupMonsterCountByGroupId(context, 9))\n\
             ScriptLib.CreateMonster(context, { config_id = 11, delay_time = 0 })\n\
             Record(context, table.concat(ScriptLib.GetGroupAliveMonsterList(context, 7), ' '))\n\
             Record(context, #ScriptLib.GetGroupAliveMonsterList(context, 0))\n\
             ScriptLib.KillEntityByConfigId(context, { config_id = 10, \
               entity_type = EntityType.MONSTER })\n\
             Record(context, ScriptLib.GetGroupMonsterCount(context))",
        );
        harness.notify(own);
        assert_eq!(
            harness.log(),
            ["1", "1", "1", "0", "10 11", "0", "1", "died 1"]
        );
    }

    #[test]
    fn monster_getters_read_the_monster_behind_an_id() {
        let (mut harness, own, other) = harness(
            "local eid = ScriptLib.GetEntityIdByConfigId(context, 10)\n\
             Record(context, ScriptLib.GetMonsterIdByEntityId(context, eid))\n\
             Record(context, ScriptLib.GetMonsterIdByEntityId(context, \
               ScriptLib.GetEntityIdByConfigId(context, 1)))\n\
             Record(context, ScriptLib.GetMonsterConfigId(context, { monster_eid = eid }))\n\
             Record(context, ScriptLib.GetMonsterConfigId(context, { monster_eid = evt.param1 }))\n\
             Record(context, ScriptLib.GetMonsterIdByEntityId(context, evt.param1))\n\
             Record(context, table.concat(ScriptLib.GetMonsterAffixListByConfigId(context, 0, 10), ' '))\n\
             Record(context, #ScriptLib.GetMonsterAffixListByConfigId(context, 8, 1))\n\
             Record(context, #ScriptLib.GetMonsterAffixListByConfigId(context, 0, 99))\n\
             Record(context, ScriptLib.SetMonsterBattleByGroup(context, 10, 7))\n\
             Record(context, ScriptLib.SetMonsterBattleByGroup(context, 99, 7))\n\
             Record(context, ScriptLib.SetMonsterBattleByGroup(context, 10, 0))",
        );
        let other_monster = harness.monster(other, 1).unwrap();
        let evt = ScriptEvent {
            param1: entity_id(&harness, other_monster),
            ..ScriptEvent::default()
        };

        harness.raise(own, EventType::LuaNotify, evt);
        let hili = HILI.0.to_string();
        assert_eq!(
            harness.log(),
            [
                &hili, "0", "10", "0", &hili, "9009", "1", "0", "0", "-1", "-1"
            ]
        );
    }

    #[test]
    fn get_monster_id_is_bound_and_answers_zero_even_for_a_live_monster() {
        let (mut harness, own, _) = harness(
            "local eid = ScriptLib.GetEntityIdByConfigId(context, 10)\n\
             Record(context, ScriptLib.GetMonsterID(context, eid))",
        );
        harness.notify(own);
        assert_eq!(harness.log(), ["0"]);
    }

    /// Monsters 10 and 11.
    ///
    /// The call runs `script_kill` on 10, then starts a one-kill challenge.
    fn kill_count_group(script_kill: &str) -> String {
        format!(
            "monsters = {{\n\
               {{ config_id = 10, monster_id = {HILI}, pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }},\n\
               {{ config_id = 11, monster_id = {HILI}, pos = {{ x = 151, y = 0, z = 150 }}, level = 1 }},\n\
             }}\n\
             triggers = {{\n\
               {{ config_id = 100, name = \"call\", event = EventType.EVENT_LUA_NOTIFY, \
                  source = \"\", action = \"action_call\", trigger_count = 0 }},\n\
               {{ config_id = 101, name = \"won\", event = EventType.EVENT_CHALLENGE_SUCCESS, \
                  source = \"1\", action = \"action_won\" }},\n\
             }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 10, 11 }}, triggers = {{ \"call\", \"won\" }}, \
               rand_weight = 100 }} }}\n\
             function action_call(context, evt)\n\
               {script_kill}\n\
               ScriptLib.ActiveChallenge(context, 1, {KILL_COUNT}, 7, 1, 0, 0)\n\
               return 0\n\
             end\n\
             function action_won(context, evt) Record(context, 'won') return 0 end\n"
        )
    }

    #[test]
    fn a_script_kill_before_the_challenge_its_action_starts_does_not_count_toward_it() {
        kill_count_challenge(
            "ScriptLib.KillEntityByConfigId(context, { config_id = 10, \
               entity_type = EntityType.MONSTER })",
        );
    }

    #[test]
    fn a_script_hp_kill_before_the_challenge_its_action_starts_does_not_count_toward_it() {
        kill_count_challenge("ScriptLib.SetMonsterHp(context, 0, 10, 0.000001)");
    }

    fn kill_count_challenge(script_kill: &str) {
        let source = kill_count_group(script_kill);
        let mut harness = Harness::new(&[(7, source.as_str())]);
        let own = harness.load(7);
        let (first, second) = (
            harness.monster(own, 10).unwrap(),
            harness.monster(own, 11).unwrap(),
        );
        harness.give_hp(first, 10.0);
        harness.give_hp(second, 10.0);

        harness.notify(own);

        assert_eq!(harness.monster(own, 10), None);
        assert!(is_running(&harness.world, own, ChallengeIndex(1)));
        assert!(harness.log().is_empty());

        kill(&mut harness.world, second, HpReason::SubAvatar, None);
        harness.settle();

        assert!(!is_running(&harness.world, own, ChallengeIndex(1)));
        assert_eq!(harness.log(), ["won"]);
    }
}
