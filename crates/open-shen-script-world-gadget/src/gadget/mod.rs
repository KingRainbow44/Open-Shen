pub(crate) mod platform;
pub(crate) mod play;
pub(crate) mod vehicle;

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_lua::GadgetScript;
use open_shen_lua::mlua::{self, Lua, Table, Value};
use open_shen_player_quest::{QuestTrigger, trigger};
use open_shen_script::{ScriptCx, ScriptError, bind};
use open_shen_types::{ConfigId, EntityId, GroupId, SceneId, Vec3};
use open_shen_world_ability::level_bank;
use open_shen_world_gadget::gadget::consts::GadgetState;
use open_shen_world_gadget::gather::Gather;
use open_shen_world_gadget::interact::worktop::Worktop;
use open_shen_world_gadget::spawn::wave::wave_layout;
use open_shen_world_gadget::{
    Gadget, GadgetError, Gear, Interactable, PlayerBuilt, del_option, gadget_state, reset_state,
    set_interactable, set_options, set_state, set_talk_state,
};
use open_shen_world_group::group::{FromGroup, Group, GroupMembers, MemberKind};
use open_shen_world_group::records::GroupRecords;
use open_shen_world_group::spawn::{RemoveMode, SpawnSource, spawn_member_with_values};
use open_shen_world_group::suite::suite_script;
use open_shen_world_group::{GroupError, member, remove_by_config, spawn_by_config};
use open_shen_world_scene::entity::{ConfigRef, Transform};
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::scene::SceneRoot;
use tracing::debug;

use crate::monster::required;

/// The points of one puzzle stand 4 m apart, and what's built on one can stand off its middle.
const BUILT_ON_RADIUS: f32 = 1.5;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(
        lua,
        lib,
        "SetGadgetStateByConfigId",
        set_gadget_state_by_config_id,
    )?;
    bind(
        lua,
        lib,
        "SetGroupGadgetStateByConfigId",
        set_group_gadget_state_by_config_id,
    )?;
    bind(
        lua,
        lib,
        "GetGadgetStateByConfigId",
        get_gadget_state_by_config_id,
    )?;
    bind(lua, lib, "CarryGadget", carry_gadget)?;
    bind(lua, lib, "PutBackGadget", put_back_gadget)?;
    bind(lua, lib, "GetBuiltGadgetId", get_built_gadget_id)?;
    bind(lua, lib, "ChangeGroupGadget", change_group_gadget)?;
    bind(
        lua,
        lib,
        "SetGadgetTalkByConfigId",
        set_gadget_talk_by_config_id,
    )?;
    bind(lua, lib, "CreateGadget", create_gadget)?;
    bind(
        lua,
        lib,
        "CreateGadgetWithGlobalValue",
        create_gadget_with_global_value,
    )?;
    bind(
        lua,
        lib,
        "CreateGadgetByParamTable",
        create_gadget_by_param_table,
    )?;
    bind(lua, lib, "CreateGather", create_gather)?;
    bind(lua, lib, "GetGatherConfigIdList", get_gather_config_id_list)?;
    bind(
        lua,
        lib,
        "SetGadgetEnableInteract",
        set_gadget_enable_interact,
    )?;
    bind(
        lua,
        lib,
        "SetWorktopOptionsByGroupId",
        set_worktop_options_by_group_id,
    )?;
    bind(
        lua,
        lib,
        "DelWorktopOptionByGroupId",
        del_worktop_option_by_group_id,
    )?;
    bind(
        lua,
        lib,
        "CheckRemainGadgetCountByGroupId",
        check_remain_gadget_count_by_group_id,
    )?;
    bind(
        lua,
        lib,
        "CreateGadgetByConfigIdByPos",
        create_gadget_by_config_id_by_pos,
    )?;
    bind(lua, lib, "CreateGadgetWave", create_gadget_wave)?;
    bind(lua, lib, "SetWorktopOptions", set_worktop_options)?;
    bind(lua, lib, "DelWorktopOption", del_worktop_option)?;
    bind(
        lua,
        lib,
        "NotifyQuestWorktopSelection",
        notify_quest_worktop_selection,
    )?;
    bind(lua, lib, "GetGadgetConfigId", get_gadget_config_id)?;
    bind(lua, lib, "GetNpcConfigId", get_npc_config_id)?;
    bind(
        lua,
        lib,
        "GetGadgetIdByEntityId",
        get_gadget_id_by_entity_id,
    )?;
    bind(
        lua,
        lib,
        "ResetGadgetStateByConfigId",
        reset_gadget_state_by_config_id,
    )
}

fn set_gadget_state_by_config_id(
    cx: &mut ScriptCx,
    (config_id, state): (u32, u32),
) -> Result<i64, ScriptError> {
    set_group_gadget_state_by_config_id(cx, (0, config_id, state))
}

/// Sets the state and resets its start time, own group only.
fn reset_gadget_state_by_config_id(
    cx: &mut ScriptCx,
    (config_id, state): (u32, u32),
) -> Result<i64, ScriptError> {
    let gadget = find_gadget(cx, 0, config_id)?;
    reset_state(cx.world, gadget, state).map_err(|error| refused(cx, 0, config_id, error))?;

    Ok(0)
}

fn set_group_gadget_state_by_config_id(
    cx: &mut ScriptCx,
    (group_id, config_id, state): (u32, u32, u32),
) -> Result<i64, ScriptError> {
    let gadget = find_gadget(cx, group_id, config_id)?;
    set_state(cx.world, gadget, state).map_err(|error| refused(cx, group_id, config_id, error))?;

    Ok(0)
}

fn get_gadget_state_by_config_id(
    cx: &mut ScriptCx,
    (group_id, config_id): (u32, u32),
) -> Result<i64, ScriptError> {
    let gadget = find_gadget(cx, group_id, config_id)?;
    gadget_state(cx.world, gadget)
        .map(i64::from)
        .ok_or_else(|| no_entity(cx, group_id, config_id))
}

/// Changes a group gadget from `{config_id, state, ..}`.
///
/// The gear fields set a `Gear`'s maxima and last times.
fn change_group_gadget(cx: &mut ScriptCx, params: Table) -> Result<i64, ScriptError> {
    let config_id = required_config_id(&params)?;
    let gadget = find_gadget(cx, 0, config_id)?;
    // A field it cannot read is skipped instead of failing the call.
    let read = |key: &str| params.get::<Option<u32>>(key).ok().flatten();
    if let Some(state) = read("state") {
        set_state(cx.world, gadget, state).map_err(|error| refused(cx, 0, config_id, error))?;
    }

    if let Some(mut held) = cx.world.get_mut::<Gear>(gadget) {
        let gear: &mut Gear = &mut held;
        let fields = [
            (&mut gear.max_start_value, "start_value"),
            (&mut gear.start_last_time, "start_last_time"),
            (&mut gear.max_stop_value, "stop_value"),
            (&mut gear.stop_last_time, "stop_last_time"),
        ];
        for (field, key) in fields {
            if let Some(value) = read(key) {
                *field = value;
            }
        }
    }

    Ok(0)
}

/// Sets a gadget's talk state by config id: group id 0 answers -1, not the calling group.
fn set_gadget_talk_by_config_id(
    cx: &mut ScriptCx,
    (group_id, config_id, talk): (u32, u32, u32),
) -> Result<i64, ScriptError> {
    let group = cx.load_group_in_scene(GroupId(group_id))?;
    let gadget = member(cx.world, group, MemberKind::Gadget, ConfigId(config_id))
        .ok_or_else(|| no_entity(cx, group_id, config_id))?;
    set_talk_state(cx.world, gadget, talk)
        .map_err(|error| refused(cx, group_id, config_id, error))?;

    Ok(0)
}

/// Takes `{config_id, gather_id}`.
///
/// Any live member or a dead one-off is -1.
fn create_gather(cx: &mut ScriptCx, params: Table) -> Result<i64, ScriptError> {
    let config_id = ConfigId(required_config_id(&params)?);
    // Required, then unused: 3.4's `createGadget` takes the script's `point_type`.
    let gather_id: Option<u32> = params
        .get("gather_id")
        .map_err(|error| bad("gather_id", &error))?;
    gather_id.ok_or_else(|| missing("gather_id"))?;
    let group = cx.group()?;

    let refused =
        |message: &str| ScriptError::BadArgument { name: "config_id", message: message.into() };
    if member(cx.world, group, MemberKind::Gadget, config_id).is_some() {
        return Err(refused("already spawned"));
    }

    let dead = cx.world.get::<GroupRecords>(group).is_some_and(|records| {
        records
            .oneoff_dead
            .contains_key(&(MemberKind::Gadget, config_id))
    });

    if dead {
        return Err(refused("a dead one-off"));
    }

    spawn_by_config(cx.world, group, MemberKind::Gadget, config_id)?;

    Ok(0)
}

/// Takes `{config_id}`.
///
/// A dead one-off is 0 with no spawn, a live one -1.
fn create_gadget(cx: &mut ScriptCx, params: Table) -> Result<i64, ScriptError> {
    let config_id = ConfigId(required_config_id(&params)?);
    let group = cx.group()?;
    let dead = cx.world.get::<GroupRecords>(group).is_some_and(|records| {
        records
            .oneoff_dead
            .contains_key(&(MemberKind::Gadget, config_id))
    });

    if dead {
        return Ok(0);
    }

    if member(cx.world, group, MemberKind::Gadget, config_id).is_some() {
        return Err(ScriptError::BadArgument {
            name: "config_id",
            message: "already spawned".into(),
        });
    }

    spawn_by_config(cx.world, group, MemberKind::Gadget, config_id)?;

    Ok(0)
}

/// Takes `(config_id, {key = value})`.
///
/// A dead one-off is 0 before the values are read.
fn create_gadget_with_global_value(
    cx: &mut ScriptCx,
    (config_id, values): (u32, Value),
) -> Result<i64, ScriptError> {
    let config_id = ConfigId(config_id);
    let group = cx.group()?;
    if dead_oneoff_gadget(cx.world, group, config_id) {
        return Ok(0);
    }

    let values = global_values(values)?;
    if member(cx.world, group, MemberKind::Gadget, config_id).is_some() {
        return Err(already_spawned());
    }

    spawn_script_gadget(cx.world, group, config_id, None, &values)?;

    Ok(0)
}

/// Takes `{config_id, pos, rot, sgv_key, sgv_value}`, all required.
fn create_gadget_by_param_table(cx: &mut ScriptCx, params: Table) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    let config_id = ConfigId(required_config_id(&params)?);
    let pos: Table = required(&params, "pos")?;
    let rot: Table = required(&params, "rot")?;
    let keys: Vec<String> = required(&params, "sgv_key")?;
    let values: Vec<f32> = required(&params, "sgv_value")?;
    if dead_oneoff_gadget(cx.world, group, config_id) {
        return Ok(0);
    }

    let pos = vector("pos", Some(&pos))?;
    let rot = vector("rot", Some(&rot))?;
    if keys.len() != values.len() || keys.len() > MAX_PARAM_TABLE_VALUES {
        return Err(ScriptError::BadArgument {
            name: "sgv_key",
            message: format!("{} keys for {} values", keys.len(), values.len()),
        });
    }

    if member(cx.world, group, MemberKind::Gadget, config_id).is_some() {
        return Err(already_spawned());
    }

    let values = keys.into_iter().zip(values).collect();
    spawn_script_gadget(cx.world, group, config_id, Some((pos, rot)), &values)?;

    Ok(0)
}

/// More server global values than this are refused.
const MAX_PARAM_TABLE_VALUES: usize = 100;

/// Reads the global values, kept in key order.
pub(crate) fn global_values(values: Value) -> Result<BTreeMap<String, f32>, ScriptError> {
    let Value::Table(table) = values else {
        return Err(ScriptError::BadArgument {
            name: "value_table",
            message: format!("a {} is no table", values.type_name()),
        });
    };

    table
        .pairs::<String, f32>()
        .collect::<mlua::Result<_>>()
        .map_err(|error| bad("value_table", &error))
}

fn dead_oneoff_gadget(world: &World, group: Entity, config_id: ConfigId) -> bool {
    world.get::<GroupRecords>(group).is_some_and(|records| {
        records
            .oneoff_dead
            .contains_key(&(MemberKind::Gadget, config_id))
    })
}

fn already_spawned() -> ScriptError {
    ScriptError::BadArgument {
        name: "config_id",
        message: "already spawned".into(),
    }
}

fn set_gadget_enable_interact(
    cx: &mut ScriptCx,
    (group_id, config_id, enable): (u32, u32, bool),
) -> Result<i64, ScriptError> {
    let gadget = find_gadget(cx, group_id, config_id)?;
    let value = Interactable::from_enabled(enable);
    set_interactable(cx.world, gadget, value)
        .map_err(|error| refused(cx, group_id, config_id, error))?;

    Ok(0)
}

fn set_worktop_options_by_group_id(
    cx: &mut ScriptCx,
    (group_id, config_id, options): (u32, u32, Table),
) -> Result<i64, ScriptError> {
    let gadget = find_gadget(cx, group_id, config_id)?;
    let options = option_list(&options)?;
    set_options(cx.world, gadget, &options)
        .map_err(|error| refused(cx, group_id, config_id, error))?;

    Ok(0)
}

fn del_worktop_option_by_group_id(
    cx: &mut ScriptCx,
    (group_id, config_id, option): (u32, u32, u32),
) -> Result<i64, ScriptError> {
    let gadget = find_gadget(cx, group_id, config_id)?;
    del_option(cx.world, gadget, option)
        .map_err(|error| refused(cx, group_id, config_id, error))?;

    Ok(0)
}

/// `(config_id, bank_id, stuff)`: the context player carries the own group's gadget.
///
/// The gadget itself stays, its own ability takes it off the ground.
fn carry_gadget(
    cx: &mut ScriptCx,
    (config_id, bank_id, stuff): (u32, u32, String),
) -> Result<i64, ScriptError> {
    let Some(uid) = cx.frame.uid else {
        return Err(ScriptError::BadArgument { name: "context", message: "no uid".into() });
    };

    let player = cx
        .world
        .resource::<PlayerIndex>()
        .get(uid)
        .ok_or(ScriptError::NoPlayer(uid))?;
    let group = cx.frame.group_id;
    find_gadget(cx, group.0, config_id)?;

    let gadget = ConfigRef { group, config: ConfigId(config_id) };
    if !level_bank::carry(cx.world, player, (bank_id, &stuff), gadget) {
        let message = format!("level bank {bank_id} takes no {stuff} now");
        return Err(ScriptError::BadArgument { name: "stuff", message });
    }

    Ok(0)
}

/// `(config_id)`: whoever carries the own group's gadget has their hands free again.
///
/// Needs no player, as a timer or an unload puts a gadget back too.
fn put_back_gadget(cx: &mut ScriptCx, config_id: u32) -> Result<i64, ScriptError> {
    let gadget = ConfigRef {
        group: cx.frame.group_id,
        config: ConfigId(config_id),
    };
    level_bank::put_back(cx.world, gadget);

    Ok(0)
}

/// Fetches the gadget id of what a player built on the own group's gadget, 0 for nothing.
fn get_built_gadget_id(cx: &mut ScriptCx, config_id: u32) -> Result<i64, ScriptError> {
    let point = find_gadget(cx, cx.frame.group_id.0, config_id)?;
    let Some(at) = cx.world.get::<Transform>(point).map(|at| at.pos) else {
        return Ok(0);
    };

    let scene = cx.frame.scene;
    let mut built = cx
        .world
        .query_filtered::<(&Gadget, &Transform, &InScene), With<PlayerBuilt>>();
    let nearest = built
        .iter(cx.world)
        .filter(|(_, _, held)| held.scene == scene)
        .map(|(gadget, stands, _)| (stands.pos.distance(at), gadget.gadget_id.0))
        .filter(|(distance, _)| *distance <= BUILT_ON_RADIUS)
        .min_by(|one, other| one.0.total_cmp(&other.0));

    Ok(nearest.map_or(0, |(_, gadget)| gadget.into()))
}

/// Checks the context player and a worktop gadget, then tells that player's quests.
fn notify_quest_worktop_selection(
    cx: &mut ScriptCx,
    (group_id, config_id): (u32, u32),
) -> Result<i64, ScriptError> {
    let Some(uid) = cx.frame.uid else {
        return Err(ScriptError::BadArgument { name: "context", message: "no uid".into() });
    };

    let player = cx
        .world
        .resource::<PlayerIndex>()
        .get(uid)
        .ok_or(ScriptError::NoPlayer(uid))?;
    let gadget = find_gadget(cx, group_id, config_id)?;
    if cx.world.get::<Worktop>(gadget).is_none() {
        let error = GadgetError::NotAWorktop(gadget);
        return Err(refused(cx, group_id, config_id, error));
    }

    let scene_id = cx
        .world
        .get::<SceneRoot>(cx.frame.scene)
        .map_or(SceneId(0), |root| root.id);
    let selected = QuestTrigger::WorktopSelect {
        scene_id,
        group_id: GroupId(group_id),
        config_id: ConfigId(config_id),
    };

    trigger(cx.world, player, selected);

    Ok(0)
}

/// Takes `{group_id, gadget_id = {..}}`.
///
/// Without `gadget_id` every gadget member counts.
fn check_remain_gadget_count_by_group_id(
    cx: &mut ScriptCx,
    params: Table,
) -> Result<i64, ScriptError> {
    let group_id: Option<u32> = params
        .get("group_id")
        .map_err(|error| bad("group_id", &error))?;
    let group = cx.load_group_in_scene(GroupId(group_id.ok_or_else(|| missing("group_id"))?))?;
    // A bare number is no set either.
    let wanted: Option<BTreeSet<u32>> = params
        .get("gadget_id")
        .map_err(|error| bad("gadget_id", &error))?;
    let wanted = wanted.unwrap_or_default();

    let Some(members) = cx.world.get::<GroupMembers>(group) else {
        return Ok(0);
    };

    let count = members
        .of_kind(MemberKind::Gadget)
        .filter_map(|(_, gadget)| cx.world.get::<Gadget>(gadget))
        .filter(|gadget| wanted.is_empty() || wanted.contains(&gadget.gadget_id.0))
        .count();

    Ok(count as i64)
}

/// Takes `(config_id, pos, rot)`.
///
/// A live gadget is -2 and a dead one-off 0.
fn create_gadget_by_config_id_by_pos(
    cx: &mut ScriptCx,
    (config_id, pos, rot): (u32, Option<Table>, Option<Table>),
) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    let pos = vector("pos", pos.as_ref())?;
    let rot = vector("rot", rot.as_ref())?;
    let config_id = ConfigId(config_id);
    if member(cx.world, group, MemberKind::Gadget, config_id).is_some() {
        return Ok(-2);
    }

    let dead = cx.world.get::<GroupRecords>(group).is_some_and(|records| {
        records
            .oneoff_dead
            .contains_key(&(MemberKind::Gadget, config_id))
    });

    if dead {
        return Ok(0);
    }

    let place = Some((pos, rot));
    spawn_script_gadget(cx.world, group, config_id, place, &BTreeMap::new())?;

    Ok(0)
}

/// Kills the suite's live gadgets, then lays them out round the config's gadget.
fn create_gadget_wave(
    cx: &mut ScriptCx,
    (config_id, suite, offset_y, bounding, size): (u32, u32, i64, Table, Table),
) -> Result<i64, ScriptError> {
    // A negative Lua offset wraps as unsigned, then reads back signed.
    let offset_y = offset_y as u32;
    let group = cx.group()?;
    let bounding = vector("bunding_box_size", Some(&bounding))?;
    let size = vector("gadget_size", Some(&size))?;
    let center = member(cx.world, group, MemberKind::Gadget, ConfigId(config_id))
        .and_then(|gadget| cx.world.get::<Transform>(gadget).copied())
        .ok_or(ScriptError::NoEntity {
            group_id: cx.frame.group_id,
            config_id: ConfigId(config_id),
        })?;
    let held = cx
        .world
        .get::<Group>(group)
        .ok_or(ScriptError::NoGroup(cx.frame.group_id))?;
    let wave: BTreeSet<ConfigId> = suite_script(&held.script, suite)
        .ok_or_else(|| ScriptError::BadArgument {
            name: "suite_index",
            message: format!("no suite {suite}"),
        })?
        .gadgets
        .iter()
        .copied()
        .collect();
    let mut rng = cx.world.resource_mut::<WorldRng>();
    let layout = wave_layout(bounding, size, center.pos, offset_y, wave.len(), &mut rng)
        .ok_or_else(|| ScriptError::BadArgument {
            name: "bunding_box_size",
            message: format!("{} gadgets do not fit", wave.len()),
        })?;

    for config in &wave {
        remove_by_config(
            cx.world,
            group,
            MemberKind::Gadget,
            *config,
            RemoveMode::KillIfAlive,
        );
    }

    for (config, pos) in wave.into_iter().zip(layout) {
        // A dead one-off and a config still in the group are refused.
        if member(cx.world, group, MemberKind::Gadget, config).is_some()
            || dead_oneoff_gadget(cx.world, group, config)
        {
            debug!("gadget wave: gadget {config} not created again");
            continue;
        }

        let place = Some((pos, center.rot));
        if let Err(error) = spawn_script_gadget(cx.world, group, config, place, &BTreeMap::new()) {
            debug!("gadget wave: {error}");
        }
    }

    Ok(0)
}

/// The group script's gadget, at `place` (pos, rot) when given, with `values` in its appear.
fn spawn_script_gadget(
    world: &mut World,
    group: Entity,
    config_id: ConfigId,
    place: Option<(Vec3, Vec3)>,
    values: &BTreeMap<String, f32>,
) -> Result<Entity, GroupError> {
    let held = world
        .get::<Group>(group)
        .ok_or(GroupError::NotAGroup(group))?;
    let mut script: GadgetScript = held
        .script
        .gadgets
        .iter()
        .find(|gadget| gadget.config_id == config_id)
        .cloned()
        .ok_or(GroupError::NoSuchConfig { group: held.key.group, config: config_id })?;
    if let Some((pos, rot)) = place {
        script.pos = pos;
        script.rot = rot;
    }

    let level = script.level;
    let source = SpawnSource::Gadget(&script);

    spawn_member_with_values(world, group, level, source, values)
}

/// Sets the worktop options of `context.source_entity_id`'s gadget.
///
/// Outside a gadget call it falls back to the calling gadget.
fn set_worktop_options(cx: &mut ScriptCx, options: Table) -> Result<i64, ScriptError> {
    let gadget = source_gadget(cx)?;
    let options = option_list(&options)?;
    set_options(cx.world, gadget, &options).map_err(source_refused)?;

    Ok(0)
}

fn del_worktop_option(cx: &mut ScriptCx, option: u32) -> Result<i64, ScriptError> {
    let gadget = source_gadget(cx)?;
    del_option(cx.world, gadget, option).map_err(source_refused)?;

    Ok(0)
}

fn get_gadget_config_id(cx: &mut ScriptCx, params: Table) -> Result<i64, ScriptError> {
    Ok(own_config_id(cx, &params, "gadget_eid"))
}

/// The frame group's gathers whose `owner` is the calling gadget.
fn get_gather_config_id_list(cx: &mut ScriptCx, (): ()) -> Result<Vec<u32>, ScriptError> {
    let Ok(caller) = cx.context_gadget() else {
        debug!("GetGatherConfigIdList outside a gadget call answers no gathers");
        return Ok(Vec::new());
    };

    let (Ok(group), Some(caller)) = (cx.group(), cx.world.get::<FromGroup>(caller)) else {
        return Ok(Vec::new());
    };

    let Some(held) = cx.world.get::<Group>(group) else {
        return Ok(Vec::new());
    };

    let owner = Some(caller.config_id);
    let owned = held
        .script
        .gadgets
        .iter()
        .filter(|gadget| gadget.owner == owner);
    let ready = owned.filter(|gadget| {
        let member = member(cx.world, group, MemberKind::Gadget, gadget.config_id);
        member.is_some_and(|gather| {
            let unpicked = gadget_state(cx.world, gather) == Some(GadgetState::DEFAULT);
            unpicked && cx.world.get::<Gather>(gather).is_some()
        })
    });

    Ok(ready.map(|gadget| gadget.config_id.0).collect())
}

fn get_npc_config_id(cx: &mut ScriptCx, params: Table) -> Result<i64, ScriptError> {
    Ok(own_config_id(cx, &params, "npc_eid"))
}

/// Answers 0 for an entity that is not a gadget.
fn get_gadget_id_by_entity_id(cx: &mut ScriptCx, entity_id: u32) -> Result<i64, ScriptError> {
    let gadget = cx.scene_entity(EntityId::from_raw(entity_id));
    Ok(gadget
        .and_then(|gadget| cx.world.get::<Gadget>(gadget))
        .map_or(0, |gadget| gadget.gadget_id.0.into()))
}

/// An own-group member of any kind answers, else 0.
pub(crate) fn own_config_id(cx: &ScriptCx, params: &Table, key: &'static str) -> i64 {
    let (Ok(group), Ok(Some(entity_id))) = (cx.group(), params.get::<Option<u32>>(key)) else {
        return 0;
    };

    cx.scene_entity(EntityId::from_raw(entity_id))
        .and_then(|entity| cx.world.get::<FromGroup>(entity))
        .filter(|from| from.group == group)
        .map_or(0, |from| from.config_id.0.into())
}

/// Reads a `{x, y, z}` vector with every axis.
pub(crate) fn vector(name: &'static str, table: Option<&Table>) -> Result<Vec3, ScriptError> {
    let table = table.ok_or_else(|| missing(name))?;
    let axis = |axis: &str| -> Result<f32, ScriptError> {
        let value: Option<f32> = table.get(axis).map_err(|error| bad(name, &error))?;
        value.ok_or_else(|| ScriptError::BadArgument { name, message: format!("no {axis}") })
    };

    Ok(Vec3::new(axis("x")?, axis("y")?, axis("z")?))
}

fn source_gadget(cx: &ScriptCx) -> Result<Entity, ScriptError> {
    cx.frame
        .source_entity
        .and_then(|id| cx.scene_entity(id))
        .ok_or_else(|| ScriptError::BadArgument {
            name: "context",
            message: "no source entity".into(),
        })
}

fn source_refused(error: GadgetError) -> ScriptError {
    ScriptError::BadArgument { name: "context", message: error.to_string() }
}

/// Reads the option ids here, so a bad entry answers -1 rather than a Lua error.
fn option_list(options: &Table) -> Result<Vec<u32>, ScriptError> {
    options
        .sequence_values()
        .collect::<mlua::Result<_>>()
        .map_err(|error| bad("option_table", &error))
}

pub(crate) fn find_gadget(
    cx: &mut ScriptCx,
    group_id: u32,
    config_id: u32,
) -> Result<Entity, ScriptError> {
    let group = cx.load_group_or_own(GroupId(group_id))?;
    member(cx.world, group, MemberKind::Gadget, ConfigId(config_id))
        .ok_or_else(|| no_entity(cx, group_id, config_id))
}

fn no_entity(cx: &ScriptCx, group_id: u32, config_id: u32) -> ScriptError {
    let group_id = if group_id == 0 {
        cx.frame.group_id
    } else {
        GroupId(group_id)
    };
    ScriptError::NoEntity { group_id, config_id: ConfigId(config_id) }
}

fn refused(cx: &ScriptCx, group_id: u32, config_id: u32, error: GadgetError) -> ScriptError {
    match error {
        GadgetError::NotAGadget(_) => no_entity(cx, group_id, config_id),
        GadgetError::NotAWorktop(_)
        | GadgetError::NotAPlatform(_)
        | GadgetError::NotAGear(_)
        | GadgetError::NotAMonster(_)
        | GadgetError::NotACurveGadget(_)
        | GadgetError::UnknownRoute(_)
        | GadgetError::FixedRoute(_)
        | GadgetError::Started(_) => {
            ScriptError::BadArgument { name: "config_id", message: error.to_string() }
        }
    }
}

fn required_config_id(params: &Table) -> Result<u32, ScriptError> {
    let config_id: Option<u32> = params
        .get("config_id")
        .map_err(|error| bad("config_id", &error))?;
    config_id.ok_or_else(|| missing("config_id"))
}

pub(crate) fn missing(name: &'static str) -> ScriptError {
    ScriptError::BadArgument { name, message: "missing".into() }
}

pub(crate) fn bad(name: &'static str, error: &mlua::Error) -> ScriptError {
    ScriptError::BadArgument { name, message: error.to_string() }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::time::Duration;

    use open_shen_ecs::prelude::Entity;
    use open_shen_lua::ScriptEvent;
    use open_shen_proto::game::ServerGlobalValueChangeNotify;
    use open_shen_resources::key_hash;
    use open_shen_types::{ConfigId, EntityId, GroupId, Guid, Vec3};
    use open_shen_world_ability::dynamic_value;
    use open_shen_world_combat::{HpReason, Life, kill};
    use open_shen_world_gadget::gather::Gather;
    use open_shen_world_gadget::interact::worktop::Worktop;
    use open_shen_world_gadget::{
        Gear, Interactable, PlayerBuilt, TalkState, gadget_state, set_state, state_begin_time,
    };
    use open_shen_world_group::challenge::{ChallengeIndex, is_running};
    use open_shen_world_group::consts::EventType;
    use open_shen_world_group::group::{FromGroup, Group, MemberKind};
    use open_shen_world_group::records::GroupRecords;
    use open_shen_world_scene::entity::Transform;
    use open_shen_world_scene::ids::InScene;

    use crate::controller::execute_gadget_lua;
    use crate::testing::{
        FLOWER, FLOWER_POINT, GEAR, Harness, OWNER, PLAIN, TRIGGER_IN_TIME, WORKTOP,
    };

    fn own_group(body: &str) -> String {
        format!(
            "gadgets = {{\n\
               {{ config_id = 1, gadget_id = {PLAIN}, pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }},\n\
               {{ config_id = 2, gadget_id = {WORKTOP}, pos = {{ x = 151, y = 0, z = 150 }}, level = 1 }},\n\
               {{ config_id = 3, gadget_id = {PLAIN}, pos = {{ x = 152, y = 0, z = 150 }}, level = 1 }},\n\
               {{ config_id = 4, gadget_id = {PLAIN}, pos = {{ x = 153, y = 0, z = 150 }}, level = 1, \
                  isOneoff = true }},\n\
               {{ config_id = 5, gadget_id = {GEAR}, pos = {{ x = 154, y = 0, z = 150 }}, \
                  level = 1 }},\n\
               {{ config_id = 6, gadget_id = {FLOWER}, pos = {{ x = 155, y = 0, z = 150 }}, \
                  level = 1, point_type = {FLOWER_POINT} }},\n\
             }}\n\
             triggers = {{ {{ config_id = 100, name = \"call\", event = EventType.EVENT_LUA_NOTIFY, \
               source = \"\", action = \"action_call\", trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1, 2 }}, triggers = {{ \"call\" }}, rand_weight = 100 }} }}\n\
             function action_call(context, evt)\n{body}\nend\n"
        )
    }

    fn other_group() -> String {
        format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {PLAIN}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}\n"
        )
    }

    fn harness(body: &str) -> Harness {
        let own = own_group(body);
        let other = other_group();

        Harness::new(&[(7, own.as_str()), (8, other.as_str())])
    }

    #[test]
    fn state_bindings_find_the_gadget_in_the_own_or_the_named_group() {
        let mut harness = harness(
            "Record(context, ScriptLib.SetGadgetStateByConfigId(context, 1, 201))\n\
             Record(context, ScriptLib.GetGadgetStateByConfigId(context, 0, 1))\n\
             Record(context, ScriptLib.SetGroupGadgetStateByConfigId(context, 8, 1, 202))\n\
             Record(context, ScriptLib.GetGadgetStateByConfigId(context, 8, 1))\n\
             Record(context, ScriptLib.SetGadgetEnableInteract(context, 7, 1, false))\n\
             Record(context, ScriptLib.GetGadgetStateByConfigId(context, 7, 3))\n\
             Record(context, ScriptLib.SetGadgetStateByConfigId(context, 3, 201))\n\
             Record(context, ScriptLib.SetGroupGadgetStateByConfigId(context, 9, 1, 201))",
        );
        let own = harness.load(7);
        let other = harness.load(8);
        harness.notify(own);
        assert_eq!(
            harness.log(),
            ["0", "201", "0", "202", "0", "-1", "-1", "-1"]
        );
        let gadget = harness.gadget(own, 1).unwrap();
        assert_eq!(gadget_state(&harness.world, gadget), Some(201));
        assert_eq!(
            harness.world.get::<Interactable>(gadget),
            Some(&Interactable::Disabled)
        );
        let gadget = harness.gadget(other, 1).unwrap();
        assert_eq!(gadget_state(&harness.world, gadget), Some(202));
    }

    #[test]
    fn a_by_group_call_loads_a_registered_group_first() {
        let mut harness = harness(
            "Record(context, ScriptLib.SetGroupGadgetStateByConfigId(context, 8, 1, 202))\n\
             Record(context, ScriptLib.GetGroupMonsterCountByGroupId(context, 8))",
        );
        let own = harness.load(7);
        harness.notify(own);
        assert_eq!(harness.log(), ["0", "0"]);
        let mut groups = harness.world.query::<(Entity, &Group)>();
        let other = groups
            .iter(&harness.world)
            .find(|(_, group)| group.key.group == GroupId(8))
            .map(|(entity, _)| entity);
        let gadget = harness.gadget(other.unwrap(), 1).unwrap();
        assert_eq!(gadget_state(&harness.world, gadget), Some(202));
    }

    #[test]
    fn change_group_gadget_sets_the_state_only_when_given() {
        let mut harness = harness(
            "Record(context, ScriptLib.ChangeGroupGadget(context, { config_id = 1, state = 201 }))\n\
             Record(context, ScriptLib.ChangeGroupGadget(context, { config_id = 1 }))\n\
             Record(context, ScriptLib.GetGadgetStateByConfigId(context, 0, 1))\n\
             Record(context, ScriptLib.ChangeGroupGadget(context, { state = 202 }))\n\
             Record(context, ScriptLib.ChangeGroupGadget(context, { config_id = 3, state = 202 }))",
        );
        let own = harness.load(7);
        harness.notify(own);
        assert_eq!(harness.log(), ["0", "0", "201", "-1", "-1"]);
    }

    #[test]
    fn change_group_gadget_sets_the_gear_maxima_and_last_times() {
        let mut harness = harness(
            "Record(context, ScriptLib.CreateGadget(context, { config_id = 5 }))\n\
             Record(context, ScriptLib.ChangeGroupGadget(context, { config_id = 5, \
               start_value = 3, start_last_time = 4, stop_value = 5, stop_last_time = 6 }))\n\
             Record(context, ScriptLib.ChangeGroupGadget(context, { config_id = 1, \
               start_value = 3 }))",
        );
        let own = harness.load(7);
        harness.notify(own);
        assert_eq!(harness.log(), ["0", "0", "0"]);
        let gear = harness.gadget(own, 5).unwrap();
        let expected = Gear {
            max_start_value: 3,
            start_last_time: 4,
            max_stop_value: 5,
            stop_last_time: 6,
            ..Gear::default()
        };

        assert_eq!(harness.world.get::<Gear>(gear), Some(&expected));
    }

    #[test]
    fn reset_gadget_state_restarts_the_state_clock_on_the_same_state() {
        let mut harness = harness(
            "Record(context, ScriptLib.ResetGadgetStateByConfigId(context, 1, 0))\n\
             Record(context, ScriptLib.ResetGadgetStateByConfigId(context, 3, 0))",
        );
        let own = harness.load(7);
        let gadget = harness.gadget(own, 1).unwrap();
        let spawned = state_begin_time(&harness.world, gadget).unwrap();
        harness.advance(Duration::from_secs(5));
        harness.notify(own);
        assert_eq!(harness.log(), ["0", "-1"]);
        assert_eq!(state_begin_time(&harness.world, gadget), Some(spawned + 5));
    }

    #[test]
    fn create_gather_needs_both_keys_and_refuses_a_live_or_dead_point() {
        let mut harness = harness(&format!(
            "Record(context, ScriptLib.CreateGather(context, {{ config_id = 6 }}))\n\
             Record(context, ScriptLib.CreateGather(context, {{ config_id = 6, \
               gather_id = {FLOWER_POINT} }}))\n\
             Record(context, ScriptLib.CreateGather(context, {{ config_id = 6, \
               gather_id = {FLOWER_POINT} }}))\n\
             Record(context, ScriptLib.CreateGather(context, {{ config_id = 6, gather_id = 5 }}))\n\
             Record(context, ScriptLib.CreateGather(context, {{ config_id = 4, gather_id = 5 }}))\n\
             Record(context, ScriptLib.CreateGather(context, {{ config_id = 99, gather_id = 5 }}))"
        ));
        let own = harness.load(7);
        let mut records = harness.world.get_mut::<GroupRecords>(own).unwrap();
        records
            .oneoff_dead
            .insert((MemberKind::Gadget, ConfigId(4)), 0);
        harness.notify(own);
        assert_eq!(harness.log(), ["-1", "0", "-1", "-1", "-1", "-1"]);
        let point = harness.gadget(own, 6).unwrap();
        let gather = harness.world.get::<Gather>(point).unwrap();
        assert_eq!(gather.point_type, FLOWER_POINT);
        assert!(harness.gadget(own, 4).is_none());
    }

    #[test]
    fn set_gadget_talk_finds_the_gadget_in_the_named_group_only() {
        let mut harness = harness(
            "Record(context, ScriptLib.SetGadgetTalkByConfigId(context, 8, 1, 6800101))\n\
             Record(context, ScriptLib.SetGadgetTalkByConfigId(context, 7, 1, 6800102))\n\
             Record(context, ScriptLib.SetGadgetTalkByConfigId(context, 0, 1, 5))\n\
             Record(context, ScriptLib.SetGadgetTalkByConfigId(context, 7, 3, 5))\n\
             Record(context, ScriptLib.SetGadgetTalkByConfigId(context, 9, 1, 5))",
        );
        let own = harness.load(7);
        let other = harness.load(8);
        harness.notify(own);
        assert_eq!(harness.log(), ["0", "0", "-1", "-1", "-1"]);
        let talk = |group| {
            let gadget = harness.gadget(group, 1).unwrap();
            harness.world.get::<TalkState>(gadget).copied()
        };

        assert_eq!(talk(other), Some(TalkState(6800101)));
        assert_eq!(talk(own), Some(TalkState(6800102)));
    }

    fn global_value(harness: &Harness, entity: Entity, key: &str) -> Option<f32> {
        dynamic_value(&harness.world, entity, key_hash(key))
    }

    #[test]
    fn create_gadget_with_global_value_sets_them_on_the_new_gadget() {
        let mut harness = harness(
            "Record(context, ScriptLib.CreateGadgetWithGlobalValue(context, 3, { SGV_A = 2 }))\n\
             Record(context, ScriptLib.CreateGadgetWithGlobalValue(context, 3, {}))\n\
             Record(context, ScriptLib.CreateGadgetWithGlobalValue(context, 4, 5))\n\
             Record(context, ScriptLib.CreateGadgetWithGlobalValue(context, 5, 5))\n\
             Record(context, ScriptLib.CreateGadgetWithGlobalValue(context, 99, {}))",
        );
        let own = harness.load(7);
        let mut records = harness.world.get_mut::<GroupRecords>(own).unwrap();
        records
            .oneoff_dead
            .insert((MemberKind::Gadget, ConfigId(4)), 0);

        harness.notify(own);

        assert_eq!(harness.log(), ["0", "-1", "0", "-1", "-1"]);
        let gadget = harness.gadget(own, 3).unwrap();
        assert_eq!(global_value(&harness, gadget, "SGV_A"), Some(2.0));
        assert_eq!(harness.sent_count::<ServerGlobalValueChangeNotify>(), 0);
        assert!(harness.gadget(own, 4).is_none());
        assert!(harness.gadget(own, 5).is_none());
    }

    #[test]
    fn create_gadget_by_param_table_needs_every_key_and_matching_value_lists() {
        let mut harness = harness(
            "local function create(t) return ScriptLib.CreateGadgetByParamTable(context, t) end\n\
             local pos, rot = { x = 1, y = 2, z = 3 }, { x = 0, y = 90, z = 0 }\n\
             Record(context, create({ config_id = 3, pos = pos, rot = rot, \
               sgv_key = { 'SGV_B' }, sgv_value = { 4 } }))\n\
             Record(context, create({ config_id = 3, pos = pos, rot = rot, \
               sgv_key = {}, sgv_value = {} }))\n\
             Record(context, create({ config_id = 4, pos = { x = 1 }, rot = rot, \
               sgv_key = {}, sgv_value = {} }))\n\
             Record(context, create({ config_id = 5, pos = pos, rot = rot }))\n\
             Record(context, create({ config_id = 5, pos = pos, rot = rot, \
               sgv_key = { 'SGV_B' }, sgv_value = {} }))\n\
             Record(context, create({ config_id = 5, pos = { x = 1 }, rot = rot, \
               sgv_key = {}, sgv_value = {} }))\n\
             local keys, values = {}, {}\n\
             for i = 1, 101 do keys[i] = 'SGV_K' .. i; values[i] = i end\n\
             Record(context, create({ config_id = 5, pos = pos, rot = rot, \
               sgv_key = keys, sgv_value = values }))",
        );
        let own = harness.load(7);
        let mut records = harness.world.get_mut::<GroupRecords>(own).unwrap();
        records
            .oneoff_dead
            .insert((MemberKind::Gadget, ConfigId(4)), 0);

        harness.notify(own);

        assert_eq!(harness.log(), ["0", "-1", "0", "-1", "-1", "-1", "-1"]);
        let gadget = harness.gadget(own, 3).unwrap();
        let transform = harness.world.get::<Transform>(gadget).unwrap();
        assert_eq!(transform.pos, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(transform.rot, Vec3::new(0.0, 90.0, 0.0));
        assert_eq!(global_value(&harness, gadget, "SGV_B"), Some(4.0));
        assert_eq!(harness.sent_count::<ServerGlobalValueChangeNotify>(), 0);
        assert!(harness.gadget(own, 5).is_none());
    }

    #[test]
    fn create_gadget_refuses_a_live_gadget_and_skips_a_dead_one_off() {
        let mut harness = harness(
            "Record(context, ScriptLib.CreateGadget(context, { config_id = 3 }))\n\
             Record(context, ScriptLib.CreateGadget(context, { config_id = 3 }))\n\
             Record(context, ScriptLib.CreateGadget(context, { config_id = 4 }))\n\
             Record(context, ScriptLib.CreateGadget(context, { config_id = 99 }))\n\
             Record(context, ScriptLib.CreateGadget(context, {}))",
        );
        let own = harness.load(7);
        let mut records = harness.world.get_mut::<GroupRecords>(own).unwrap();
        records
            .oneoff_dead
            .insert((MemberKind::Gadget, ConfigId(4)), 0);
        harness.notify(own);
        assert_eq!(harness.log(), ["0", "-1", "0", "-1", "-1"]);
        assert!(harness.gadget(own, 3).is_some());
        assert!(harness.gadget(own, 4).is_none());
    }

    fn eid(harness: &Harness, entity: Entity) -> Option<EntityId> {
        harness
            .world
            .get::<InScene>(entity)
            .map(|in_scene| in_scene.id)
    }

    #[test]
    fn a_point_names_only_what_a_player_built_on_it() {
        let mut harness = harness(
            "ScriptLib.CreateGadget(context, { config_id = 5 })\n\
             Record(context, ScriptLib.GetBuiltGadgetId(context, 1))\n\
             Record(context, ScriptLib.GetBuiltGadgetId(context, 5))\n\
             Record(context, ScriptLib.GetBuiltGadgetId(context, 99))",
        );
        let own = harness.load(7);
        let other = harness.load(8);
        harness.notify(own);
        assert_eq!(harness.log(), ["0", "0", "-1"]);

        let on_the_point = harness.gadget(other, 1).unwrap();
        let built = PlayerBuilt { owner: OWNER, guid: Guid(1) };
        harness.world.entity_mut(on_the_point).insert(built);
        harness.notify(own);

        assert_eq!(harness.log(), [PLAIN.to_string().as_str(), "0", "-1"]);
    }

    #[test]
    fn put_back_gadget_needs_no_player_and_answers_0_for_one_nobody_carries() {
        let mut harness = harness("Record(context, ScriptLib.PutBackGadget(context, 1))");
        let own = harness.load(7);

        harness.notify(own);

        assert_eq!(harness.log(), ["0"]);
    }

    #[test]
    fn check_remain_gadget_count_counts_every_gadget_or_the_listed_ids() {
        let mut harness = harness(&format!(
            "Record(context, ScriptLib.CheckRemainGadgetCountByGroupId(context, {{ group_id = 7 }}))\n\
             Record(context, ScriptLib.CheckRemainGadgetCountByGroupId(context, \
               {{ group_id = 7, gadget_id = {{ {PLAIN} }} }}))\n\
             Record(context, ScriptLib.CheckRemainGadgetCountByGroupId(context, \
               {{ group_id = 7, gadget_id = {PLAIN} }}))\n\
             Record(context, ScriptLib.CheckRemainGadgetCountByGroupId(context, {{ group_id = 8 }}))\n\
             Record(context, ScriptLib.CheckRemainGadgetCountByGroupId(context, {{ group_id = 0 }}))\n\
             Record(context, ScriptLib.CheckRemainGadgetCountByGroupId(context, {{}}))"
        ));
        let own = harness.load(7);
        harness.load(8);
        harness.notify(own);
        assert_eq!(harness.log(), ["2", "1", "-1", "1", "-1", "-1"]);
    }

    #[test]
    fn create_gadget_by_pos_places_it_and_refuses_a_live_one() {
        let mut harness = harness(
            "Record(context, ScriptLib.CreateGadgetByConfigIdByPos(context, 3, \
               { x = 1, y = 2, z = 3 }, { x = 0, y = 90, z = 0 }))\n\
             Record(context, ScriptLib.CreateGadgetByConfigIdByPos(context, 3, \
               { x = 1, y = 2, z = 3 }, { x = 0, y = 90, z = 0 }))\n\
             Record(context, ScriptLib.CreateGadgetByConfigIdByPos(context, 4, \
               { x = 1, y = 2, z = 3 }, { x = 0, y = 90, z = 0 }))\n\
             Record(context, ScriptLib.CreateGadgetByConfigIdByPos(context, 99, \
               { x = 1, y = 2, z = 3 }, { x = 0, y = 90, z = 0 }))\n\
             Record(context, ScriptLib.CreateGadgetByConfigIdByPos(context, 4, \
               { x = 1 }, { x = 0, y = 90, z = 0 }))",
        );
        let own = harness.load(7);
        let mut records = harness.world.get_mut::<GroupRecords>(own).unwrap();
        records
            .oneoff_dead
            .insert((MemberKind::Gadget, ConfigId(4)), 0);
        harness.notify(own);
        assert_eq!(harness.log(), ["0", "-2", "0", "-1", "-1"]);
        let gadget = harness.gadget(own, 3).unwrap();
        let transform = harness.world.get::<Transform>(gadget).unwrap();
        assert_eq!(transform.pos, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(transform.rot, Vec3::new(0.0, 90.0, 0.0));
        assert!(harness.gadget(own, 4).is_none());
    }

    #[test]
    fn a_gadget_wave_lays_the_suite_out_in_the_box_and_kills_the_last_wave() {
        let wave = own_group(
            "Record(context, ScriptLib.CreateGadgetWave(context, 1, 2, 3, \
               { x = 4, y = 2, z = 4 }, { x = 2, y = 2, z = 2 }))\n\
             Record(context, ScriptLib.CreateGadgetWave(context, 9, 2, 0, \
               { x = 4, y = 2, z = 4 }, { x = 2, y = 2, z = 2 }))\n\
             Record(context, ScriptLib.CreateGadgetWave(context, 1, 9, 0, \
               { x = 4, y = 2, z = 4 }, { x = 2, y = 2, z = 2 }))\n\
             Record(context, ScriptLib.CreateGadgetWave(context, 1, 2, 0, \
               { x = 2, y = 2, z = 2 }, { x = 2, y = 2, z = 2 }))\n\
             Record(context, ScriptLib.CreateGadgetWave(context, 1, 2, 0, \
               { x = 4, y = 2 }, { x = 2, y = 2, z = 2 }))",
        )
        .replace(
            "rand_weight = 100 } }",
            "rand_weight = 100 }, { gadgets = { 3, 5 }, rand_weight = 100 } }",
        );
        let mut harness = Harness::new(&[(7, wave.as_str())]);
        let own = harness.load(7);
        harness.notify(own);
        assert_eq!(harness.log(), ["0", "-1", "-1", "-1", "-1"]);

        let mut cells = Vec::new();
        for config in [3, 5] {
            let gadget = harness.gadget(own, config).unwrap();
            let transform = harness.world.get::<Transform>(gadget).unwrap();
            let (x, z) = (transform.pos.x as i32, transform.pos.z as i32);
            cells.push((x, z));
            let lifted = if z == 151 { 4.0 } else { 3.0 };
            assert_eq!(transform.pos.y, lifted);
        }

        assert_ne!(cells[0], cells[1]);
        let inside = [149, 151];
        assert!(
            cells
                .iter()
                .all(|(x, z)| inside.contains(x) && inside.contains(z))
        );

        let plain = harness.gadget(own, 3).unwrap();
        let first = harness.world.get::<Transform>(plain).unwrap().pos;
        let gear = harness.gadget(own, 5).unwrap();
        harness.give_hp(gear, 10.0);
        harness.notify(own);
        harness.log();
        let respawned = harness
            .gadget(own, 5)
            .expect("wave respawns the killed gear");
        assert_ne!(respawned, gear);
        assert_eq!(members_of(&mut harness, own, 5), 1);
        assert_eq!(harness.gadget(own, 3), Some(plain));
        assert_eq!(harness.world.get::<Transform>(plain).unwrap().pos, first);
        assert_eq!(members_of(&mut harness, own, 3), 1);
    }

    fn two_gadget_wave(offset_y: i32) -> String {
        own_group(&format!(
            "Record(context, ScriptLib.CreateGadgetWave(context, 1, 2, {offset_y}, \
               {{ x = 4, y = 2, z = 4 }}, {{ x = 2, y = 2, z = 2 }}))"
        ))
        .replace(
            "rand_weight = 100 } }",
            "rand_weight = 100 }, { gadgets = { 3, 4 }, rand_weight = 100 } }",
        )
    }

    #[test]
    fn a_gadget_wave_skips_a_dead_one_off() {
        let wave = two_gadget_wave(0);
        let mut harness = Harness::new(&[(7, wave.as_str())]);
        let own = harness.load(7);
        let mut records = harness.world.get_mut::<GroupRecords>(own).unwrap();
        records
            .oneoff_dead
            .insert((MemberKind::Gadget, ConfigId(4)), 0);

        harness.notify(own);

        assert_eq!(harness.log(), ["0"]);
        assert!(harness.gadget(own, 3).is_some());
        assert!(harness.gadget(own, 4).is_none());
    }

    #[test]
    fn a_negative_wave_offset_lowers_the_wave() {
        let wave = two_gadget_wave(-2);
        let mut harness = Harness::new(&[(7, wave.as_str())]);
        let own = harness.load(7);

        harness.notify(own);

        assert_eq!(harness.log(), ["0"]);
        for config in [3, 4] {
            let gadget = harness.gadget(own, config).unwrap();
            let lowered = harness.world.get::<Transform>(gadget).unwrap().pos.y;
            assert!([-2.0, -1.0].contains(&lowered), "y {lowered}");
        }
    }

    /// Every live entity the group spawned for gadget `config`, in its members or not.
    fn members_of(harness: &mut Harness, group: Entity, config: u32) -> usize {
        harness
            .world
            .query::<&FromGroup>()
            .iter(&harness.world)
            .filter(|from| {
                from.group == group
                    && from.kind == MemberKind::Gadget
                    && from.config_id == ConfigId(config)
            })
            .count()
    }

    #[test]
    fn source_worktop_calls_act_on_the_event_source_gadget() {
        let mut harness = harness(
            "Record(context, ScriptLib.SetWorktopOptions(context, { 7, 8 }))\n\
             Record(context, ScriptLib.DelWorktopOption(context, 7))",
        );
        let own = harness.load(7);
        let worktop = harness.gadget(own, 2).unwrap();
        let plain = harness.gadget(own, 1).unwrap();
        for source in [eid(&harness, worktop), eid(&harness, plain), None] {
            let evt = ScriptEvent { source_eid: source, ..ScriptEvent::default() };
            harness.raise(own, EventType::LuaNotify, evt);
        }

        assert_eq!(harness.log(), ["0", "0", "-1", "-1", "-1", "-1"]);
        let options = &harness.world.get::<Worktop>(worktop).unwrap().options;
        assert_eq!(options, &BTreeSet::from([8]));
    }

    #[test]
    fn config_id_getters_answer_only_for_an_own_group_member() {
        let mut harness = harness(
            "local eid = ScriptLib.GetEntityIdByConfigId(context, 1)\n\
             Record(context, ScriptLib.GetGadgetConfigId(context, { gadget_eid = eid }))\n\
             Record(context, ScriptLib.GetNpcConfigId(context, { npc_eid = eid }))\n\
             Record(context, ScriptLib.GetGadgetConfigId(context, { gadget_eid = evt.param1 }))\n\
             Record(context, ScriptLib.GetGadgetConfigId(context, {}))\n\
             Record(context, ScriptLib.GetGadgetIdByEntityId(context, eid))\n\
             Record(context, ScriptLib.GetGadgetIdByEntityId(context, evt.param1))\n\
             Record(context, ScriptLib.GetGadgetIdByEntityId(context, 12345))\n\
             Record(context, ScriptLib.ResetGadgetStateByConfigId(context, 1, 201))\n\
             Record(context, ScriptLib.ResetGadgetStateByConfigId(context, 99, 201))",
        );
        let own = harness.load(7);
        let other = harness.load(8);
        let foreign = harness.gadget(other, 1).unwrap();
        let evt = ScriptEvent {
            param1: eid(&harness, foreign).unwrap().raw().into(),
            ..ScriptEvent::default()
        };

        harness.raise(own, EventType::LuaNotify, evt);
        let plain = PLAIN.0.to_string();
        assert_eq!(
            harness.log(),
            ["1", "1", "0", "0", &plain, &plain, "0", "0", "-1"]
        );
        let gadget = harness.gadget(own, 1).unwrap();
        assert_eq!(gadget_state(&harness.world, gadget), Some(201));
    }

    #[test]
    fn notify_quest_worktop_selection_needs_the_context_player_and_a_worktop() {
        let mut harness = harness(
            "Record(context, ScriptLib.NotifyQuestWorktopSelection(context, 0, 2))\n\
             Record(context, ScriptLib.NotifyQuestWorktopSelection(context, 0, 1))\n\
             Record(context, ScriptLib.NotifyQuestWorktopSelection(context, 0, 9))",
        );
        let own = harness.load(7);
        let evt = ScriptEvent { uid: Some(OWNER), ..ScriptEvent::default() };
        harness.raise(own, EventType::LuaNotify, evt);
        assert_eq!(harness.log(), ["0", "-1", "-1"]);

        harness.notify(own);
        assert_eq!(harness.log(), ["-1", "-1", "-1"]);
    }

    #[test]
    fn worktop_bindings_refuse_a_gadget_without_a_worktop_and_a_bad_option() {
        let mut harness = harness(
            "Record(context, ScriptLib.SetWorktopOptionsByGroupId(context, 0, 2, { 7, 8 }))\n\
             Record(context, ScriptLib.DelWorktopOptionByGroupId(context, 7, 2, 7))\n\
             Record(context, ScriptLib.SetWorktopOptionsByGroupId(context, 0, 1, { 7 }))\n\
             Record(context, ScriptLib.DelWorktopOptionByGroupId(context, 0, 1, 7))\n\
             Record(context, ScriptLib.SetWorktopOptionsByGroupId(context, 0, 2, { 9, 'x' }))",
        );
        let own = harness.load(7);
        harness.notify(own);
        assert_eq!(harness.log(), ["0", "0", "-1", "-1", "-1"]);
        let worktop = harness.gadget(own, 2).unwrap();
        let options = &harness.world.get::<Worktop>(worktop).unwrap().options;
        assert_eq!(options, &BTreeSet::from([8]));
    }

    /// Gadget 1's controller records its gather list.
    ///
    /// 2, 3, 4 and 6 name it as their owner.
    #[test]
    fn the_gather_list_holds_the_callers_owned_gathers_in_their_default_state() {
        let tree = "function OnClientExecuteReq(context, a, b, c)\n\
            Record(context, table.concat(ScriptLib.GetGatherConfigIdList(context), ','))\nend";
        let pos = "pos = { x = 150, y = 0, z = 150 }, level = 1";
        let flower = format!("gadget_id = {FLOWER}, {pos}, point_type = {FLOWER_POINT}");
        let group = format!(
            "gadgets = {{\n\
               {{ config_id = 1, gadget_id = {PLAIN}, {pos} }},\n\
               {{ config_id = 2, {flower}, owner = 1 }},\n\
               {{ config_id = 3, {flower}, owner = 1 }},\n\
               {{ config_id = 4, gadget_id = {GEAR}, {pos}, owner = 1 }},\n\
               {{ config_id = 5, {flower} }},\n\
               {{ config_id = 6, {flower}, owner = 1 }},\n\
             }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1, 2, 3, 4, 5 }}, rand_weight = 100 }} }}\n"
        );
        let controllers = [(PLAIN, "tree", tree)];
        let mut harness = Harness::with_controllers(&[(7, group.as_str())], &controllers);
        let loaded = harness.load(7);
        let tree = harness.gadget(loaded, 1).unwrap();
        let picked = harness.gadget(loaded, 3).unwrap();

        execute_gadget_lua(&mut harness.world, tree, None, [0, 0, 0]);
        set_state(&mut harness.world, picked, 201).unwrap();
        execute_gadget_lua(&mut harness.world, tree, None, [0, 0, 0]);

        assert_eq!(harness.log(), ["2,3", "2"]);
    }

    #[test]
    fn a_policy_kill_keeps_a_suite_gadget_leaving_without_a_death_dead() {
        let mut harness = harness(
            "ScriptLib.KillGroupEntity(context, { kill_policy = GroupKillPolicy.GROUP_KILL_GADGET })",
        );
        let own = harness.load(7);
        let gadget = harness.gadget(own, 1).unwrap();
        harness.world.entity_mut(gadget).insert(Life::ALIVE);

        harness.notify(own);

        assert_eq!(harness.gadget(own, 1), None);
        assert!(harness.gadget(own, 2).is_some());
        let records = harness.world.get::<GroupRecords>(own).unwrap();
        let dead: Vec<_> = records.dead.iter().copied().collect();
        assert_eq!(dead, [(MemberKind::Gadget, ConfigId(1))]);
    }

    /// Group 133001565's barrel challenge: `script_kill` takes the worktop, then the gear starts.
    fn barrel_group(script_kill: &str) -> String {
        format!(
            "gadgets = {{\n\
               {{ config_id = 1, gadget_id = {WORKTOP}, pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }},\n\
               {{ config_id = 2, gadget_id = {GEAR}, pos = {{ x = 151, y = 0, z = 150 }}, level = 1 }},\n\
               {{ config_id = 3, gadget_id = {PLAIN}, pos = {{ x = 152, y = 0, z = 150 }}, level = 1 }},\n\
             }}\n\
             triggers = {{\n\
               {{ config_id = 100, name = \"option\", event = EventType.EVENT_LUA_NOTIFY, \
                  source = \"\", action = \"action_option\", trigger_count = 0 }},\n\
               {{ config_id = 101, name = \"gear\", event = EventType.EVENT_GADGET_STATE_CHANGE, \
                  source = \"\", action = \"action_gear\", trigger_count = 0 }},\n\
               {{ config_id = 102, name = \"died\", event = EventType.EVENT_ANY_GADGET_DIE, \
                  source = \"\", action = \"\", trigger_count = 0, tag = \"874\" }},\n\
               {{ config_id = 103, name = \"won\", event = EventType.EVENT_CHALLENGE_SUCCESS, \
                  source = \"874\", action = \"action_won\" }},\n\
             }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1, 2, 3 }}, \
               triggers = {{ \"option\", \"gear\", \"died\", \"won\" }}, rand_weight = 100 }} }}\n\
             function action_option(context, evt)\n\
               {script_kill}\n\
               ScriptLib.SetGadgetStateByConfigId(context, 2, GadgetState.GearStart)\n\
               return 0\n\
             end\n\
             function action_gear(context, evt)\n\
               ScriptLib.ActiveChallenge(context, 874, {TRIGGER_IN_TIME}, 15, 2, 874, 1)\n\
               return 0\n\
             end\n\
             function action_won(context, evt) Record(context, 'won') return 0 end\n"
        )
    }

    #[test]
    fn a_script_kill_before_the_challenge_it_leads_to_does_not_count_toward_it() {
        barrel_challenge("ScriptLib.KillEntityByConfigId(context, { config_id = 1 })");
    }

    #[test]
    fn a_script_hp_kill_before_the_challenge_it_leads_to_does_not_count_toward_it() {
        barrel_challenge("ScriptLib.SetGadgetHp(context, 0, 1, 0.000001)");
    }

    fn barrel_challenge(script_kill: &str) {
        let source = barrel_group(script_kill);
        let mut harness = Harness::new(&[(7, source.as_str())]);
        let own = harness.load(7);
        let (worktop, barrel) = (
            harness.gadget(own, 1).unwrap(),
            harness.gadget(own, 3).unwrap(),
        );
        harness.give_hp(worktop, 10.0);
        harness.give_hp(barrel, 10.0);

        harness.notify(own);

        assert_eq!(harness.gadget(own, 1), None);
        assert!(is_running(&harness.world, own, ChallengeIndex(874)));
        assert!(harness.log().is_empty());

        kill(&mut harness.world, barrel, HpReason::SubAvatar, None);
        harness.settle();

        assert!(!is_running(&harness.world, own, ChallengeIndex(874)));
        assert_eq!(harness.log(), ["won"]);
    }
}
