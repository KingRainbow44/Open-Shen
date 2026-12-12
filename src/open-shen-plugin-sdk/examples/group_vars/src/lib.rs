//! Reads a scene group's variable through `script.call` and answers it with `groupvar`.

use open_shen_plugin_sdk::commands::ArgValue;
use open_shen_plugin_sdk::prelude::*;
use open_shen_plugin_sdk::script::{self, LuaValue, LuaValues};

struct GroupVars;

impl Plugin for GroupVars {
    fn init(cx: &Init) -> Result<(), String> {
        cx.command(
            CommandSpec::new("groupvar")
                .summary("Shows a variable of a scene group")
                .targets_player()
                .arg("group", ArgKind::Int)
                .arg("name", ArgKind::Word),
        )?;
        Ok(())
    }

    fn on_command(call: CommandCall) -> CommandReply {
        let mut group = None;
        let mut name = None;
        for arg in call.args {
            match arg.value {
                ArgValue::Int(id) => group = Some(id),
                ArgValue::Word(word) => name = Some(word),
                _ => {}
            }
        }
        let (Some(group), Some(name)) = (group, name) else {
            return CommandReply::error("Name a group and a variable.");
        };

        let args = LuaValues {
            values: vec![LuaValue::Text(name.clone()), LuaValue::Integer(group)],
            tables: Vec::new(),
        };
        match script::call("GetGroupVariableValueByGroup", &args) {
            Ok(LuaValues { values, .. }) => match values.first() {
                Some(LuaValue::Integer(value)) => {
                    CommandReply::line(&format!("Group {group} {name} = {value}"))
                }
                _ => CommandReply::error("The call answered no number."),
            },
            Err(error) => CommandReply::error(&format!("The call failed: {error:?}")),
        }
    }
}

export_plugin!(GroupVars);
