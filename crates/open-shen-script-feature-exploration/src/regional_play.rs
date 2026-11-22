use open_shen_lua::mlua::{self, Lua, Table, Value};
use open_shen_script::{ScriptCx, ScriptError, bind};

use crate::owner::scene_owner;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "AddRegionalPlayVarValue", add_var)?;
    bind(lua, lib, "ChangeDeathZone", change_death_zone)?;
    bind(lua, lib, "GetDeathZoneStatus", death_zone_status)?;
    bind(lua, lib, "GetRegionalPlayVarValue", var_value)?;
    bind(lua, lib, "SetDarkPressureLevel", set_dark_pressure_level)?;
    bind(lua, lib, "SetRegionalPlayVarValue", set_var)
}

fn death_zone_status(cx: &mut ScriptCx, death_zone_id: u32) -> Result<i64, ScriptError> {
    zone_owner(cx, death_zone_id)?;
    Err(no_zone(death_zone_id))
}

/// Official skips a nil or non-table param, or no `is_open`, with 0; a non-boolean one throws.
fn change_death_zone(
    cx: &mut ScriptCx,
    (death_zone_id, param): (u32, Value),
) -> Result<i64, ScriptError> {
    zone_owner(cx, death_zone_id)?;

    let is_open = match param {
        Value::Table(param) => param.get::<Value>("is_open").unwrap_or(Value::Nil),
        _ => Value::Nil,
    };

    match is_open {
        Value::Nil => Ok(0),
        Value::Boolean(_) => Err(no_zone(death_zone_id)),
        other => Err(ScriptError::BadArgument {
            name: "is_open",
            message: format!("a {} is no boolean", other.type_name()),
        }),
    }
}

/// Id 0 is the frame's group's zone, found only through the config; any other needs the owner.
fn zone_owner(cx: &ScriptCx, death_zone_id: u32) -> Result<(), ScriptError> {
    if death_zone_id == 0 {
        cx.group()?;
        return Err(no_zone(death_zone_id));
    }
    scene_owner(cx).map(drop)
}

fn no_zone(death_zone_id: u32) -> ScriptError {
    ScriptError::BadArgument {
        name: "death_zone_id",
        message: format!("{death_zone_id} is in no death zone config, which is server-only"),
    }
}

/// No play ever sets a var, so an online uid reads 0.0 like an offline one.
fn var_value(_cx: &mut ScriptCx, _args: (u32, u32)) -> Result<f32, ScriptError> {
    Ok(0.0)
}

fn set_var(
    _cx: &mut ScriptCx,
    (_uid, var_type, _value): (u32, u32, f32),
) -> Result<i64, ScriptError> {
    Err(no_play(var_type))
}

/// Official adds or subtracts through the same set, which fails, and refuses 0 before it.
fn add_var(
    _cx: &mut ScriptCx,
    (_uid, var_type, _value): (u32, u32, f32),
) -> Result<i64, ScriptError> {
    Err(no_play(var_type))
}

fn no_play(var_type: u32) -> ScriptError {
    ScriptError::BadArgument {
        name: "var_type",
        message: format!("no regional play owns {var_type}: the play config is server-only"),
    }
}

/// Official needs the player's last regional play to be Michiae Matsuri's, and none is created.
fn set_dark_pressure_level(_cx: &mut ScriptCx, _level: u32) -> Result<i64, ScriptError> {
    Err(ScriptError::BadArgument {
        name: "context",
        message: "the player has no regional play: the play config is server-only".into(),
    })
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::{PlayerIndex, PlayerUid};

    use crate::testing::{Harness, OWNER};

    #[test]
    fn death_zone_status_is_minus_one_for_the_groups_zone_and_any_id() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.GetDeathZoneStatus(context, 0))
             Record(context, ScriptLib.GetDeathZoneStatus(context, 330111))",
        );

        assert_eq!(harness.call(), ["-1", "-1"]);
    }

    #[test]
    fn change_death_zone_is_0_only_for_an_id_without_is_open() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.ChangeDeathZone(context, 0, { is_open = false }))
             Record(context, ScriptLib.ChangeDeathZone(context, 0, {}))
             Record(context, ScriptLib.ChangeDeathZone(context, 330111, { is_open = true }))
             Record(context, ScriptLib.ChangeDeathZone(context, 330111, { is_open = 1 }))
             Record(context, ScriptLib.ChangeDeathZone(context, 330111, {}))
             Record(context, ScriptLib.ChangeDeathZone(context, 330111, nil))",
        );

        assert_eq!(harness.call(), ["-1", "-1", "-1", "-1", "0", "0"]);
    }

    #[test]
    fn change_death_zone_is_minus_one_without_the_scene_owner() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.ChangeDeathZone(context, 330111, {}))
             Record(context, ScriptLib.GetDeathZoneStatus(context, 330111))",
        );
        let owner = harness.world.resource::<PlayerIndex>().get(OWNER).unwrap();
        harness.world.entity_mut(owner).remove::<PlayerUid>();

        assert_eq!(harness.call(), ["-1", "-1"]);
    }

    #[test]
    fn regional_play_vars_read_a_float_0_and_refuse_every_write() {
        let mut harness = Harness::new(
            "Record(context, '' .. ScriptLib.GetRegionalPlayVarValue(context, 1, 2501))
             Record(context, '' .. ScriptLib.GetRegionalPlayVarValue(context, 99, 2501))
             Record(context, '' .. ScriptLib.GetRegionalPlayVarValue(context, 'x', 2501))
             Record(context, ScriptLib.SetRegionalPlayVarValue(context, 1, 2501, 10))
             Record(context, ScriptLib.AddRegionalPlayVarValue(context, 1, 2501, 100))
             Record(context, ScriptLib.AddRegionalPlayVarValue(context, 1, 2501, -5))
             Record(context, ScriptLib.AddRegionalPlayVarValue(context, 1, 2501, 0))",
        );

        assert_eq!(
            harness.call(),
            ["0.0", "0.0", "0.0", "-1", "-1", "-1", "-1"]
        );
    }

    #[test]
    fn set_dark_pressure_level_is_minus_one() {
        let mut harness =
            Harness::new("Record(context, ScriptLib.SetDarkPressureLevel(context, 2))");

        assert_eq!(harness.call(), ["-1"]);
    }
}
