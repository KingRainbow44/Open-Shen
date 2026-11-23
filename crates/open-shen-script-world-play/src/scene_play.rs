//! The scene play battle calls, official `BaseScenePlayBattle`, which no 7.2 player can start.

use open_shen_lua::mlua::{self, Lua, Table, Value};
use open_shen_script::{OrZero, ScriptCx, ScriptError, bind};
use open_shen_types::GroupId;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "PrestartScenePlayBattle", prestart)?;
    bind(
        lua,
        lib,
        "CreateScenePlayGeneralRewardGadget",
        create_reward,
    )?;
    bind(lua, lib, "FailScenePlayBattle", battle_call)?;
    bind(lua, lib, "GetScenePlayBattleProgress", battle_call)?;
    bind(lua, lib, "GetScenePlayBattleStage", battle_call)?;
    bind(
        lua,
        lib,
        "GetScenePlayBattleStageBeginProgress",
        battle_call,
    )?;
    bind(lua, lib, "GetScenePlayBattleType", battle_read)?;
    bind(lua, lib, "GetScenePlayBattleHostUid", battle_read)?;
    bind(lua, lib, "AddScenePlayBattleProgress", add_progress)?;
    bind(lua, lib, "GetScenePlayBattleUidValue", get_uid_value)?;
    bind(lua, lib, "SetScenePlayBattleUidValue", set_uid_value)?;
    bind(lua, lib, "ScenePlayBattleUidOp", uid_op)?;
    bind(
        lua,
        lib,
        "SetScenePlayBattlePlayTeamEntityGadgetId",
        set_team_entity_gadget,
    )
}

fn prestart(cx: &mut ScriptCx, params: Table) -> Result<i64, ScriptError> {
    Err(no_battle(cx, params.get("group_id").unwrap_or_default()))
}

fn create_reward(cx: &mut ScriptCx, params: Table) -> Result<i64, ScriptError> {
    Err(no_battle(cx, params.get("group_id").unwrap_or_default()))
}

fn battle_call(cx: &mut ScriptCx, group_id: u32) -> Result<i64, ScriptError> {
    Err(no_battle(cx, group_id))
}

fn battle_read(cx: &mut ScriptCx, group_id: u32) -> Result<OrZero, ScriptError> {
    Err(no_battle(cx, group_id))
}

/// `BigAster.lua` adds its team's Aster energy, a float, so the progress is read as one.
fn add_progress(
    cx: &mut ScriptCx,
    (group_id, _add_progress): (u32, f64),
) -> Result<i64, ScriptError> {
    Err(no_battle(cx, group_id))
}

fn get_uid_value(
    cx: &mut ScriptCx,
    (group_id, _uid, _key): (u32, u32, String),
) -> Result<i64, ScriptError> {
    Err(no_battle(cx, group_id))
}

fn set_uid_value(
    cx: &mut ScriptCx,
    (group_id, _uid, _key, _value): (u32, u32, String, i64),
) -> Result<i64, ScriptError> {
    Err(no_battle(cx, group_id))
}

/// Official's nine arguments: `(group_id, config_id, {uid}, op, param_str, {param}, {target},
/// param_index, param_duration)`.
type UidOpArguments = (u32, u32, Value, u32, String, Value, Value, u32, u32);

fn uid_op(cx: &mut ScriptCx, arguments: UidOpArguments) -> Result<i64, ScriptError> {
    Err(no_battle(cx, arguments.0))
}

fn set_team_entity_gadget(
    cx: &mut ScriptCx,
    (group_id, _gadget_id): (u32, u32),
) -> Result<i64, ScriptError> {
    Err(no_battle(cx, group_id))
}

/// Official `findScenePlayBattlePtr`'s miss; a zero `group_id` names the frame's group.
fn no_battle(cx: &ScriptCx, group_id: u32) -> ScriptError {
    let group = match group_id {
        0 => cx.frame.group_id,
        other => GroupId(other),
    };
    ScriptError::BadArgument {
        name: "group_id",
        message: format!("group {group} has no scene play battle"),
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::*;

    const NAMES: [&str; 13] = [
        "PrestartScenePlayBattle",
        "FailScenePlayBattle",
        "AddScenePlayBattleProgress",
        "GetScenePlayBattleProgress",
        "GetScenePlayBattleStage",
        "GetScenePlayBattleStageBeginProgress",
        "GetScenePlayBattleType",
        "GetScenePlayBattleHostUid",
        "GetScenePlayBattleUidValue",
        "SetScenePlayBattleUidValue",
        "ScenePlayBattleUidOp",
        "SetScenePlayBattlePlayTeamEntityGadgetId",
        "CreateScenePlayGeneralRewardGadget",
    ];

    #[test]
    fn every_scene_play_battle_name_is_bound_before_its_first_call() {
        let mut body = String::from(
            "local held = {}\nfor name in pairs(ScriptLib) do held[name] = true end\n",
        );
        for name in NAMES {
            body += &format!("Record(context, held['{name}'] == true)\n");
        }

        assert_eq!(Harness::new(&body).call(), ["true"; 13]);
    }

    #[test]
    fn scene_play_battle_calls_answer_officials_failure_without_a_battle() {
        let mut body = String::new();
        for group in [0, 9, 133_001_413] {
            body += &format!(
                "Record(context, ScriptLib.PrestartScenePlayBattle(context, \
                   {{ group_id = {group}, progress_stage = {{ 100, 200 }}, duration = 300 }}))\n\
                 Record(context, ScriptLib.FailScenePlayBattle(context, {group}))\n\
                 Record(context, ScriptLib.AddScenePlayBattleProgress(context, {group}, 30))\n\
                 Record(context, ScriptLib.AddScenePlayBattleProgress(context, {group}, -30))\n\
                 Record(context, ScriptLib.GetScenePlayBattleProgress(context, {group}))\n\
                 Record(context, ScriptLib.GetScenePlayBattleStage(context, {group}))\n\
                 Record(context, ScriptLib.GetScenePlayBattleStageBeginProgress(context, {group}))\n\
                 Record(context, ScriptLib.GetScenePlayBattleType(context, {group}))\n\
                 Record(context, ScriptLib.GetScenePlayBattleHostUid(context, {group}))\n\
                 Record(context, ScriptLib.GetScenePlayBattleUidValue(context, {group}, 1, 'e'))\n\
                 Record(context, ScriptLib.SetScenePlayBattleUidValue(context, {group}, 1, 'e', 5))\n\
                 Record(context, ScriptLib.ScenePlayBattleUidOp(context, {group}, 91, {{ 1 }}, 1, \
                   'clear_energy', {{}}, {{}}, 0, 0))\n\
                 Record(context, ScriptLib.SetScenePlayBattlePlayTeamEntityGadgetId(context, \
                   {group}, 70900361))\n\
                 Record(context, ScriptLib.CreateScenePlayGeneralRewardGadget(context, \
                   {{ group_id = {group}, config_id = 92 }}))\n"
            );
        }
        let answers = [
            "-1", "-1", "-1", "-1", "-1", "-1", "-1", "0", "0", "-1", "-1", "-1", "-1", "-1",
        ];

        assert_eq!(Harness::new(&body).call(), answers.repeat(3));
    }

    #[test]
    fn scene_play_battle_calls_answer_the_same_for_wrong_arguments() {
        let body = "Record(context, ScriptLib.AddScenePlayBattleProgress(context, 133001413, 2.5))\n\
             Record(context, ScriptLib.PrestartScenePlayBattle(context, 9))\n\
             Record(context, ScriptLib.ScenePlayBattleUidOp(context, 9, 91, {}, 1, 'x', {}, {}, 0, 0))\n\
             Record(context, ScriptLib.ScenePlayBattleUidOp(context, 0, 0, { 1 }, 1, 'x', {}))\n\
             Record(context, ScriptLib.GetScenePlayBattleType(context, 'nine'))\n\
             Record(context, ScriptLib.GetScenePlayBattleUidValue(context, 9, 1))";

        assert_eq!(
            Harness::new(body).call(),
            ["-1", "-1", "-1", "-1", "0", "-1"]
        );
    }
}
