//! The gadget play calls, official `GadgetPlayComp`, which no 7.2 gadget can hold.

use open_shen_lua::mlua::{self, Lua, Table, Value};
use open_shen_script::{OrZero, ScriptCx, ScriptError, bind};

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "StartGadgetPlay", play_call)?;
    bind(lua, lib, "StopGadgetPlay", play_call)?;
    bind(lua, lib, "GetGadgetPlayProgress", play_call)?;
    bind(lua, lib, "GetGadgetPlayStage", play_call)?;
    bind(lua, lib, "GetGadgetPlayStageBeginProgress", play_call)?;
    bind(lua, lib, "AddGadgetPlayProgress", add_gadget_play_progress)?;
    bind(lua, lib, "GetGadgetPlayUidValue", get_gadget_play_uid_value)?;
    bind(lua, lib, "SetGadgetPlayUidValue", set_gadget_play_uid_value)?;
    bind(lua, lib, "GadgetPlayUidOp", gadget_play_uid_op)
}

fn play_call(_: &mut ScriptCx, (group_id, config_id): (u32, u32)) -> Result<i64, ScriptError> {
    Err(no_play(group_id, config_id))
}

fn add_gadget_play_progress(
    _: &mut ScriptCx,
    (group_id, config_id, _add_progress): (u32, u32, i32),
) -> Result<i64, ScriptError> {
    Err(no_play(group_id, config_id))
}

fn get_gadget_play_uid_value(
    _: &mut ScriptCx,
    (group_id, config_id, _uid, _key): (u32, u32, u32, String),
) -> Result<OrZero, ScriptError> {
    Err(no_play(group_id, config_id))
}

fn set_gadget_play_uid_value(
    _: &mut ScriptCx,
    (group_id, config_id, _uid, _key, _value): (u32, u32, u32, String, u32),
) -> Result<i64, ScriptError> {
    Err(no_play(group_id, config_id))
}

fn gadget_play_uid_op(
    _: &mut ScriptCx,
    (group_id, config_id, _uids, _op, _param_str, _params): (u32, u32, Value, u32, String, Value),
) -> Result<i64, ScriptError> {
    Err(no_play(group_id, config_id))
}

/// Official `findGadgetComp` misses: only a server-only config adds the component.
fn no_play(group_id: u32, config_id: u32) -> ScriptError {
    // Config id 0 is the calling gadget in official, whatever the group id says.
    let message = match config_id {
        0 => "the calling gadget has no gadget play".to_owned(),
        _ => format!("gadget {config_id} of group {group_id} has no gadget play"),
    };

    ScriptError::BadArgument {
        name: "config_id",
        message,
    }
}

#[cfg(test)]
mod tests {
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

    /// Group 7 with plain gadget 1; its `LUA_NOTIFY` action runs `body`.
    fn run(body: &str) -> Vec<String> {
        let group = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {PLAIN}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             triggers = {{ {{ config_id = 100, name = \"call\", \
               event = EventType.EVENT_LUA_NOTIFY, source = \"\", action = \"action_call\", \
               trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, triggers = {{ \"call\" }}, rand_weight = 100 }} }}\n\
             function action_call(context, evt)\n{body}\nend\n"
        );
        let mut harness = Harness::new(&[(7, group.as_str())]);
        let loaded = harness.load(7);
        harness.notify(loaded);
        harness.log()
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
}
