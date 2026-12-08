use open_shen_lua::mlua::{self, Lua, Table, Value, Variadic};
use tracing::{debug, warn};

use crate::bind::cx::ScriptCx;
use crate::bind::{bind, bind_function};
use crate::error::ScriptError;

pub(super) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "PrintContextLog", print_context_log)?;
    bind(lua, lib, "PrintGroupWarning", print_group_warning)?;
    // `PrintLog` takes no context, while most 7.1-era call sites pass one.
    let print_log = lua.create_function(|_, args: Variadic<Value>| {
        let message = args
            .iter()
            .rev()
            .find_map(|arg| arg.as_string().map(|text| text.to_string_lossy()));
        debug!("ScriptLib.PrintLog: {}", message.unwrap_or_default());

        Ok(0)
    })?;

    bind_function(lib, "PrintLog", print_log)
}

/// `debug!`: scripts log on every trigger, so `info!` would drown the server log.
fn print_context_log(cx: &mut ScriptCx, message: String) -> Result<i64, ScriptError> {
    let frame = &cx.frame;
    debug!("group {} {}: {message}", frame.group_id, frame.function);

    Ok(0)
}

fn print_group_warning(cx: &mut ScriptCx, message: String) -> Result<i64, ScriptError> {
    let frame = &cx.frame;
    warn!("group {} {}: {message}", frame.group_id, frame.function);

    Ok(0)
}
