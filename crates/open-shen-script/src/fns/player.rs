use open_shen_lua::mlua::{self, Lua, MultiValue, Table};
use tracing::trace;

use crate::bind::bind;
use crate::cx::ScriptCx;
use crate::error::ScriptError;

pub(super) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "MarkPlayerAction", mark_action)?;
    bind(lua, lib, "MarkGroupLuaAction", mark_action)
}

/// Official telemetry only.
fn mark_action(cx: &mut ScriptCx, args: MultiValue) -> Result<i64, ScriptError> {
    trace!("group {} marked an action: {args:?}", cx.frame.group_id);
    Ok(0)
}
