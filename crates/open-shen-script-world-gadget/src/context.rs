//! The `ScriptLib` functions on the context gadget of a controller call, official `getGadgetPtr`.

use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_script::{OrZero, ScriptCx, ScriptError, bind};
use open_shen_world_gadget::{
    GadgetError, GearSet, GearValue, gadget_state, gear_value, reset_state, set_gear_value,
    set_state, state_begin_time,
};
use open_shen_world_group::group::{FromGroup, Group};

use crate::monster::required;

const SUBFIELD_NAME: &str = "subfield_name";

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(
        lua,
        lib,
        "GetContextGadgetConfigId",
        get_context_gadget_config_id,
    )?;
    bind(
        lua,
        lib,
        "GetContextGadgetEntityId",
        get_context_gadget_entity_id,
    )?;
    bind(lua, lib, "GetGadgetState", get_gadget_state)?;
    bind(lua, lib, "SetGadgetState", set_gadget_state)?;
    bind(lua, lib, "ResetGadgetState", reset_gadget_state)?;
    bind(
        lua,
        lib,
        "GetGadgetStateBeginTime",
        get_gadget_state_begin_time,
    )?;
    bind(lua, lib, "GetGadgetArguments", get_gadget_arguments)?;
    bind(lua, lib, "GetGearStartValue", get_gear_start_value)?;
    bind(lua, lib, "GetGearStopValue", get_gear_stop_value)?;
    bind(lua, lib, "SetGearStartValue", set_gear_start_value)?;
    bind(lua, lib, "SetGearStopValue", set_gear_stop_value)?;
    bind(lua, lib, "DropSubfield", drop_subfield)
}

/// 0 for a gadget outside any group, as official `Entity::getConfigId`.
fn get_context_gadget_config_id(cx: &mut ScriptCx, (): ()) -> Result<OrZero, ScriptError> {
    let gadget = cx.context_gadget()?;
    let config_id = cx
        .world
        .get::<FromGroup>(gadget)
        .map_or(0, |from| from.config_id.0);
    Ok(OrZero(config_id.into()))
}

fn get_context_gadget_entity_id(cx: &mut ScriptCx, (): ()) -> Result<OrZero, ScriptError> {
    let gadget = cx.context_gadget()?;
    Ok(OrZero(cx.entity_id(gadget).map_or(0, i64::from)))
}

fn get_gadget_state(cx: &mut ScriptCx, (): ()) -> Result<OrZero, ScriptError> {
    let gadget = cx.context_gadget()?;
    Ok(OrZero(gadget_state(cx.world, gadget).map_or(0, i64::from)))
}

/// Official `setState(state, is_update_start_time = false)`.
fn set_gadget_state(cx: &mut ScriptCx, state: u32) -> Result<i64, ScriptError> {
    let gadget = cx.context_gadget()?;
    set_state(cx.world, gadget, state).map_err(refused)?;
    Ok(0)
}

fn reset_gadget_state(cx: &mut ScriptCx, state: u32) -> Result<i64, ScriptError> {
    let gadget = cx.context_gadget()?;
    reset_state(cx.world, gadget, state).map_err(refused)?;
    Ok(0)
}

fn get_gadget_state_begin_time(cx: &mut ScriptCx, (): ()) -> Result<OrZero, ScriptError> {
    let gadget = cx.context_gadget()?;
    Ok(OrZero(
        state_begin_time(cx.world, gadget).map_or(0, i64::from),
    ))
}

/// The script's `arguments`, official `GadgetScriptConfig::argument_vec`; none outside a group.
fn get_gadget_arguments(cx: &mut ScriptCx, (): ()) -> Result<Vec<u32>, ScriptError> {
    let gadget = cx.context_gadget()?;
    let Some(from) = cx.world.get::<FromGroup>(gadget) else {
        return Ok(Vec::new());
    };
    let arguments = cx
        .world
        .get::<Group>(from.group)
        .and_then(|group| {
            group
                .script
                .gadgets
                .iter()
                .find(|script| script.config_id == from.config_id)
        })
        .map(|script| script.arguments.clone());
    Ok(arguments.unwrap_or_default())
}

fn get_gear_start_value(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
    get_gear(cx, GearValue::Start)
}

fn get_gear_stop_value(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
    get_gear(cx, GearValue::Stop)
}

fn set_gear_start_value(cx: &mut ScriptCx, value: i32) -> Result<i64, ScriptError> {
    set_gear(cx, GearValue::Start, value)
}

fn set_gear_stop_value(cx: &mut ScriptCx, value: i32) -> Result<i64, ScriptError> {
    set_gear(cx, GearValue::Stop, value)
}

/// A gadget without a `Gear` reads 0, as official.
fn get_gear(cx: &mut ScriptCx, which: GearValue) -> Result<i64, ScriptError> {
    let gadget = cx.context_gadget()?;
    Ok(gear_value(cx.world, gadget, which).map_or(0, i64::from))
}

/// Official takes an `int32_t` and stores it as `uint32_t`; no `Gear` is 0, unchanged is 1.
fn set_gear(cx: &mut ScriptCx, which: GearValue, value: i32) -> Result<i64, ScriptError> {
    let gadget = cx.context_gadget()?;
    let stored = value as u32;
    Ok(match set_gear_value(cx.world, gadget, which, stored) {
        Ok(GearSet::Changed) | Err(_) => 0,
        Ok(GearSet::Unchanged) => 1,
    })
}

/// Official `ScriptLib::DropSubfield` on the context gadget, else monster: 0 once dropped, else -1.
fn drop_subfield(cx: &mut ScriptCx, params: Table) -> Result<i64, ScriptError> {
    let name: String = required(&params, SUBFIELD_NAME)?;
    if name.is_empty() {
        return Err(ScriptError::BadArgument {
            name: SUBFIELD_NAME,
            message: "empty".into(),
        });
    }

    let entity = cx.context_gadget().or_else(|_| cx.context_monster())?;
    open_shen_world_gadget::drop_subfield(cx.world, entity, &name).map_err(|error| {
        ScriptError::BadArgument {
            name: SUBFIELD_NAME,
            message: error.to_string(),
        }
    })?;

    Ok(0)
}

fn refused(error: GadgetError) -> ScriptError {
    ScriptError::BadArgument {
        name: "context",
        message: error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_lua::ScriptEvent;
    use open_shen_proto::game::Retcode;
    use open_shen_types::SceneId;
    use open_shen_world_gadget::{Gear, SubfieldDropCount, gadget_state, state_begin_time};
    use open_shen_world_group::consts::EventType;
    use open_shen_world_scene::enter::ScenePresence;
    use open_shen_world_scene::kind::SceneKind;

    use crate::controller::execute_gadget_lua;
    use crate::testing::controller_harness;

    #[test]
    fn the_getters_read_the_context_gadget() {
        let (mut harness, group) = controller_harness("");
        let plain = harness.gadget(group, 1).unwrap();
        assert_eq!(
            execute_gadget_lua(&mut harness.world, plain, [1, 0, 0]),
            Retcode::SUCC
        );
        let begin = state_begin_time(&harness.world, plain).unwrap();
        let id = harness.entity_id(plain);
        let expected = ["1".to_owned(), i64::from(id).to_string(), "0".to_owned()]
            .into_iter()
            .chain(["2 4 5".to_owned(), begin.to_string()]);
        assert_eq!(harness.log(), expected.collect::<Vec<_>>());
    }

    #[test]
    fn set_keeps_the_state_clock_and_reset_restarts_it() {
        let (mut harness, group) = controller_harness("");
        let plain = harness.gadget(group, 1).unwrap();
        execute_gadget_lua(&mut harness.world, plain, [2, 0, 0]);
        assert_eq!(harness.log(), ["0", "201"]);
        let set_at = state_begin_time(&harness.world, plain).unwrap();

        harness.advance(Duration::from_secs(5));
        execute_gadget_lua(&mut harness.world, plain, [2, 0, 0]);
        assert_eq!(state_begin_time(&harness.world, plain), Some(set_at));
        execute_gadget_lua(&mut harness.world, plain, [3, 0, 0]);
        assert_eq!(gadget_state(&harness.world, plain), Some(201));
        assert_eq!(state_begin_time(&harness.world, plain), Some(set_at + 5));
    }

    #[test]
    fn drop_subfield_refuses_a_missing_name_then_drops_up_to_the_max_count() {
        let (mut harness, group) = controller_harness(
            "Record(context, ScriptLib.DropSubfield(context, { subfield_name = 'Ore_Dig' }))",
        );
        let player = harness.player();
        let presence = ScenePresence {
            scene: harness.scene(),
            scene_id: SceneId(3),
            kind: SceneKind::BigWorld,
        };
        harness.world.entity_mut(player).insert(presence);
        let plain = harness.gadget(group, 1).unwrap();

        execute_gadget_lua(&mut harness.world, plain, [11, 0, 0]);
        assert_eq!(harness.log(), ["-1", "-1", "0", "-1"]);
        assert_eq!(
            harness.world.get::<SubfieldDropCount>(plain),
            Some(&SubfieldDropCount(1))
        );

        harness.notify(group);
        assert_eq!(harness.log(), ["-1"]);
    }

    #[test]
    fn drop_subfield_refuses_an_empty_name_even_with_nobody_in_the_scene() {
        let (mut harness, group) = controller_harness("");
        let plain = harness.gadget(group, 1).unwrap();

        execute_gadget_lua(&mut harness.world, plain, [11, 0, 0]);
        assert_eq!(harness.log(), ["-1", "-1", "0", "0"]);
        assert_eq!(harness.world.get::<SubfieldDropCount>(plain), None);
    }

    #[test]
    fn gear_values_set_and_read_back_and_a_gadget_without_a_gear_reads_zero() {
        let (mut harness, group) = controller_harness("");
        let gear = harness.gadget(group, 2).unwrap();
        let plain = harness.gadget(group, 1).unwrap();
        harness.world.get_mut::<Gear>(gear).unwrap().max_start_value = 5;
        execute_gadget_lua(&mut harness.world, gear, [4, 3, 0]);
        assert_eq!(harness.log(), ["0", "3", "1", "0"]);
        execute_gadget_lua(&mut harness.world, plain, [4, 3, 1]);
        assert_eq!(harness.log(), ["0", "0", "0", "0"]);
    }

    #[test]
    fn outside_a_controller_call_there_is_no_context_gadget() {
        let (mut harness, group) = controller_harness(
            "Record(context, ScriptLib.GetGadgetState(context))\n\
             Record(context, ScriptLib.SetGadgetState(context, 201))\n\
             Record(context, ScriptLib.ResetGadgetState(context, 201))\n\
             Record(context, ScriptLib.GetGearStartValue(context))\n\
             Record(context, ScriptLib.SetGearStopValue(context, 1))\n\
             Record(context, ScriptLib.GetContextGadgetConfigId(context))\n\
             Record(context, ScriptLib.GetContextGadgetEntityId(context))\n\
             Record(context, ScriptLib.GetGadgetStateBeginTime(context))\n\
             Record(context, #ScriptLib.GetGadgetArguments(context))\n\
             Record(context, ScriptLib.GadgetLuaNotifyGroup(context, 1, 2, 3))",
        );
        harness.raise(group, EventType::LuaNotify, ScriptEvent::default());
        assert_eq!(
            harness.log(),
            ["0", "-1", "-1", "-1", "-1", "0", "0", "0", "0", "-1"]
        );
    }
}
