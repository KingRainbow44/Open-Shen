//! Defines each `ScriptLib` name its config lists, answering the sum of the integers and the group.

use open_shen_plugin_sdk::prelude::*;
use open_shen_plugin_sdk::script::{LuaValue, LuaValues, ScriptContext};

struct ScriptDefine;

impl Plugin for ScriptDefine {
    fn init(cx: &Init) -> Result<(), String> {
        let names = cx.config().split(',').map(str::trim);
        for name in names.filter(|name| !name.is_empty()) {
            cx.define(name)?;
        }

        Ok(())
    }

    fn on_script_call(
        _name: String,
        cx: ScriptContext,
        args: LuaValues,
    ) -> Result<LuaValues, String> {
        let sum = args
            .values
            .iter()
            .map(|value| match value {
                LuaValue::Integer(value) => *value,
                _ => 0,
            })
            .sum();
        let values = vec![LuaValue::Integer(sum), LuaValue::Integer(cx.group_id.into())];

        Ok(LuaValues { values, tables: Vec::new() })
    }
}

export_plugin!(ScriptDefine);
