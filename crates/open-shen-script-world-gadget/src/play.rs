//! The gadget play calls over world-gadget's `GadgetPlay`, official `GadgetPlayComp`.

use open_shen_ecs::prelude::*;
use open_shen_lua::CallArg;
use open_shen_lua::mlua::{self, Lua, Table, Value};
use open_shen_script::{OrZero, ScriptCx, ScriptError, bind, call_gadget};
use open_shen_types::Uid;
use open_shen_world_gadget::PlayError;
use open_shen_world_gadget::play::{self, GadgetPlay, GadgetPlayStageChanged, UidOp};
use tracing::debug;

use crate::controller::gadget_call;
use crate::gadget::find_gadget;

const ON_PLAY_STAGE_CHANGE: &str = "OnPlayStageChange";

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "StartGadgetPlay", start_gadget_play)?;
    bind(lua, lib, "StopGadgetPlay", stop_gadget_play)?;
    bind(lua, lib, "GetGadgetPlayProgress", get_gadget_play_progress)?;
    bind(lua, lib, "GetGadgetPlayStage", get_gadget_play_stage)?;
    bind(lua, lib, "GetGadgetPlayStageBeginProgress", get_stage_begin)?;
    bind(lua, lib, "AddGadgetPlayProgress", add_gadget_play_progress)?;
    bind(lua, lib, "GetGadgetPlayUidValue", get_gadget_play_uid_value)?;
    bind(lua, lib, "SetGadgetPlayUidValue", set_gadget_play_uid_value)?;
    bind(lua, lib, "GadgetPlayUidOp", gadget_play_uid_op)
}

fn start_gadget_play(
    cx: &mut ScriptCx,
    (group_id, config_id): (u32, u32),
) -> Result<i64, ScriptError> {
    let gadget = play_gadget(cx, group_id, config_id)?;
    play::start(cx.world, gadget).map_err(refused)?;
    Ok(0)
}

fn stop_gadget_play(
    cx: &mut ScriptCx,
    (group_id, config_id): (u32, u32),
) -> Result<i64, ScriptError> {
    let gadget = play_gadget(cx, group_id, config_id)?;
    play::stop(cx.world, gadget).map_err(refused)?;
    Ok(0)
}

fn get_gadget_play_progress(
    cx: &mut ScriptCx,
    (group_id, config_id): (u32, u32),
) -> Result<i64, ScriptError> {
    read_play(cx, group_id, config_id, |held| held.progress)
}

fn get_gadget_play_stage(
    cx: &mut ScriptCx,
    (group_id, config_id): (u32, u32),
) -> Result<i64, ScriptError> {
    read_play(cx, group_id, config_id, GadgetPlay::stage)
}

fn get_stage_begin(
    cx: &mut ScriptCx,
    (group_id, config_id): (u32, u32),
) -> Result<i64, ScriptError> {
    read_play(cx, group_id, config_id, GadgetPlay::stage_begin)
}

/// Official refuses a zero amount before it looks for the gadget.
fn add_gadget_play_progress(
    cx: &mut ScriptCx,
    (group_id, config_id, amount): (u32, u32, i32),
) -> Result<i64, ScriptError> {
    if amount == 0 {
        return Err(ScriptError::BadArgument {
            name: "add_progress",
            message: "zero".to_owned(),
        });
    }

    let gadget = play_gadget(cx, group_id, config_id)?;
    play::add_progress(cx.world, gadget, amount).map_err(refused)?;

    Ok(0)
}

/// Official answers 0 without a play, -1 for a value past the int32 range.
fn get_gadget_play_uid_value(
    cx: &mut ScriptCx,
    (group_id, config_id, uid, key): (u32, u32, u32, String),
) -> Result<OrZero, ScriptError> {
    let gadget = play_gadget(cx, group_id, config_id)?;
    match play::uid_value(cx.world, gadget, Uid(uid), &key) {
        Ok(value) => Ok(OrZero(value.into())),
        Err(PlayError::ValueTooLarge(_)) => Ok(OrZero(-1)),
        Err(error) => Err(refused(error)),
    }
}

fn set_gadget_play_uid_value(
    cx: &mut ScriptCx,
    (group_id, config_id, uid, key, value): (u32, u32, u32, String, u32),
) -> Result<i64, ScriptError> {
    let gadget = play_gadget(cx, group_id, config_id)?;
    play::set_uid_value(cx.world, gadget, Uid(uid), &key, value).map_err(refused)?;
    Ok(0)
}

fn gadget_play_uid_op(
    cx: &mut ScriptCx,
    (group_id, config_id, uids, op, param_str, params): (u32, u32, Value, u32, String, Value),
) -> Result<i64, ScriptError> {
    let gadget = play_gadget(cx, group_id, config_id)?;
    let op = UidOp {
        uids: u32_list("uid_list", uids)?,
        op,
        param_str,
        params: u32_list("param_list", params)?,
    };
    play::notify_uid_op(cx.world, gadget, op).map_err(refused)?;
    Ok(0)
}

/// Official `findGadgetComp`: config id 0 is the calling gadget, whatever the group id says.
fn play_gadget(cx: &mut ScriptCx, group_id: u32, config_id: u32) -> Result<Entity, ScriptError> {
    let gadget = match config_id {
        0 => cx.context_gadget()?,
        _ => find_gadget(cx, group_id, config_id)?,
    };
    play::play(cx.world, gadget).map_err(refused)?;
    Ok(gadget)
}

fn read_play(
    cx: &mut ScriptCx,
    group_id: u32,
    config_id: u32,
    read: fn(&GadgetPlay) -> u32,
) -> Result<i64, ScriptError> {
    let gadget = play_gadget(cx, group_id, config_id)?;
    let held = play::play(cx.world, gadget).map_err(refused)?;
    Ok(read(held).into())
}

fn u32_list(name: &'static str, value: Value) -> Result<Vec<u32>, ScriptError> {
    let Value::Table(table) = value else {
        return Err(ScriptError::BadArgument {
            name,
            message: "not a table".to_owned(),
        });
    };
    table
        .sequence_values()
        .collect::<mlua::Result<_>>()
        .map_err(|error| ScriptError::BadArgument {
            name,
            message: error.to_string(),
        })
}

fn refused(error: PlayError) -> ScriptError {
    ScriptError::BadArgument {
        name: "config_id",
        message: error.to_string(),
    }
}

/// Official `onStageChange`: the controller's `OnPlayStageChange(context, old, cur, final)`.
pub(crate) fn on_stage_changed(world: &mut World, changed: &GadgetPlayStageChanged) {
    let Some(call) = gadget_call(world, changed.gadget) else {
        return;
    };
    let args = [changed.old_stage, changed.cur_stage, changed.final_stage]
        .map(|stage| CallArg::Int(stage.into()));
    if let Err(error) = call_gadget(world, &call, ON_PLAY_STAGE_CHANGE, &args) {
        debug!("{ON_PLAY_STAGE_CHANGE} on {}: {error}", changed.gadget);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::*;
    use open_shen_world_gadget::play::MpPlayRead;

    use crate::testing::{Harness, PLAIN};

    const NAMES: [&str; 9] = [
        "StartGadgetPlay",
        "StopGadgetPlay",
        "AddGadgetPlayProgress",
        "GetGadgetPlayProgress",
        "GetGadgetPlayStage",
        "GetGadgetPlayStageBeginProgress",
        "GetGadgetPlayUidValue",
        "SetGadgetPlayUidValue",
        "GadgetPlayUidOp",
    ];

    /// The stage changes `PLAIN`'s controller hears.
    const STAGE_PROBE: &str = "\
function OnPlayStageChange(context, old_stage, cur_stage, final_stage)
    Record(context, 'stage ' .. old_stage .. ' ' .. cur_stage .. ' ' .. final_stage .. ' '
        .. context.group_id)
end
";

    /// Group 7: plain gadget 1, crucible gadget 2 when `crucible`; `LUA_NOTIFY` runs `body`.
    fn harness(body: &str, crucible: bool) -> Harness {
        let config = if crucible {
            "crucible_config = { duration = 300, start_cd = 3, progress_stage = { 0, 300, 3300 }, \
             mp_play_id = 33 }"
        } else {
            ""
        };
        let group = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {PLAIN}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }}, \
               {{ config_id = 2, gadget_id = {PLAIN}, \
               pos = {{ x = 151, y = 0, z = 150 }}, level = 1, {config} }} }}\n\
             triggers = {{ {{ config_id = 100, name = \"call\", \
               event = EventType.EVENT_LUA_NOTIFY, source = \"\", action = \"action_call\", \
               trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1, 2 }}, triggers = {{ \"call\" }}, rand_weight = 100 }} }}\n\
             function action_call(context, evt)\n{body}\nend\n"
        );
        let controllers = [(PLAIN, "stage_probe", STAGE_PROBE)];
        Harness::with_controllers(&[(7, group.as_str())], &controllers)
    }

    fn run(body: &str) -> Vec<String> {
        let mut harness = harness(body, false);
        let loaded = harness.load(7);
        harness.notify(loaded);
        harness.log()
    }

    fn mp_play_33_open(_: &World, _: Entity, mp_play_id: u32) -> Option<u32> {
        (mp_play_id == 33).then_some(0)
    }

    #[test]
    fn every_gadget_play_name_is_bound_before_its_first_call() {
        let mut body = String::from(
            "local held = {}\nfor name in pairs(ScriptLib) do held[name] = true end\n",
        );
        for name in NAMES {
            body += &format!("Record(context, held['{name}'] == true)\n");
        }
        assert_eq!(run(&body), ["true"; 9]);
    }

    #[test]
    fn gadget_play_calls_answer_officials_failure_for_a_gadget_without_a_play() {
        let mut body = String::new();
        for at in ["0, 0", "0, 1", "7, 1", "7, 99"] {
            body += &format!(
                "Record(context, ScriptLib.StartGadgetPlay(context, {at}))\n\
                 Record(context, ScriptLib.StopGadgetPlay(context, {at}))\n\
                 Record(context, ScriptLib.AddGadgetPlayProgress(context, {at}, 300))\n\
                 Record(context, ScriptLib.AddGadgetPlayProgress(context, {at}, -1000))\n\
                 Record(context, ScriptLib.GetGadgetPlayProgress(context, {at}))\n\
                 Record(context, ScriptLib.GetGadgetPlayStage(context, {at}))\n\
                 Record(context, ScriptLib.GetGadgetPlayStageBeginProgress(context, {at}))\n\
                 Record(context, ScriptLib.GetGadgetPlayUidValue(context, {at}, 1, 'Fire'))\n\
                 Record(context, ScriptLib.SetGadgetPlayUidValue(context, {at}, 1, 'Fire', 5))\n\
                 Record(context, ScriptLib.GadgetPlayUidOp(context, {at}, {{1}}, 1, \
                   'clear_energy', {{}}))\n"
            );
        }
        let answers = ["-1", "-1", "-1", "-1", "-1", "-1", "-1", "0", "-1", "-1"];
        assert_eq!(run(&body), answers.repeat(4));
    }

    #[test]
    fn gadget_play_uid_op_is_minus_one_for_an_empty_uid_list_and_wrong_arguments() {
        let log = run(
            "Record(context, ScriptLib.GadgetPlayUidOp(context, 0, 1, {}, 1, 'x', {}))\n\
             Record(context, ScriptLib.GadgetPlayUidOp(context, 0, 0, {1, 2}, 10, 3))\n\
             Record(context, ScriptLib.AddGadgetPlayProgress(context, 0, 1, 0))\n\
             Record(context, ScriptLib.GetGadgetPlayUidValue(context, 0, 1, 'one', 'Fire'))\n\
             Record(context, ScriptLib.SetGadgetPlayUidValue(context, 0, 1, 1, 'Fire', -5))",
        );
        assert_eq!(log, ["-1", "-1", "-1", "0", "-1"]);
    }

    #[test]
    fn a_crucible_gadgets_play_starts_with_its_mp_play_runs_and_stops() {
        let body = "\
            Record(context, ScriptLib.StartGadgetPlay(context, 7, 2))\n\
            Record(context, ScriptLib.SetGadgetPlayUidValue(context, 7, 2, 1, 'Fire', 5))\n\
            Record(context, ScriptLib.GetGadgetPlayUidValue(context, 7, 2, 1, 'Fire'))\n\
            Record(context, ScriptLib.AddGadgetPlayProgress(context, 7, 2, 400))\n\
            Record(context, ScriptLib.GetGadgetPlayProgress(context, 7, 2))\n\
            Record(context, ScriptLib.GetGadgetPlayStage(context, 7, 2))\n\
            Record(context, ScriptLib.GetGadgetPlayStageBeginProgress(context, 7, 2))\n\
            Record(context, ScriptLib.AddGadgetPlayProgress(context, 7, 2, -101))\n\
            Record(context, ScriptLib.GetGadgetPlayStage(context, 7, 2))\n\
            Record(context, ScriptLib.GadgetPlayUidOp(context, 7, 2, {1}, 1, 'clear_energy', {}))\n\
            Record(context, ScriptLib.StopGadgetPlay(context, 7, 2))\n\
            Record(context, ScriptLib.StopGadgetPlay(context, 7, 2))\n\
            Record(context, ScriptLib.GetGadgetPlayUidValue(context, 7, 2, 1, 'Fire'))";
        let mut closed = harness(body, true);
        let mut open = harness(body, true);
        open.world.insert_resource(MpPlayRead(mp_play_33_open));

        let loaded = closed.load(7);
        closed.notify(loaded);
        let loaded = open.load(7);
        open.notify(loaded);
        open.settle();

        let without_mp_play = closed.log();
        assert_eq!(without_mp_play[..2], ["-1", "0"]);
        assert_eq!(without_mp_play[3], "-1");
        let log = open.log();
        let calls = [
            "0", "0", "5", "0", "400", "1", "300", "0", "0", "0", "0", "-1", "0",
        ];
        assert_eq!(log[..calls.len()], calls);
        assert_eq!(log[calls.len()..], ["stage 0 1 2 7", "stage 1 0 2 7"]);
    }

    #[test]
    fn adding_zero_progress_answers_minus_one_even_on_a_started_play() {
        let body = "\
            Record(context, ScriptLib.StartGadgetPlay(context, 7, 2))\n\
            Record(context, ScriptLib.AddGadgetPlayProgress(context, 7, 2, 0))\n\
            Record(context, ScriptLib.AddGadgetPlayProgress(context, 7, 2, 400))\n\
            Record(context, ScriptLib.GetGadgetPlayProgress(context, 7, 2))";
        let mut harness = harness(body, true);
        harness.world.insert_resource(MpPlayRead(mp_play_33_open));

        let loaded = harness.load(7);
        harness.notify(loaded);

        assert_eq!(harness.log()[..4], ["0", "-1", "0", "400"]);
    }
}
