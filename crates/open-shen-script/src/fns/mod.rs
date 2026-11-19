//! The core's bindings, one file per class.

mod authority;
mod challenge;
mod client;
mod entity;
mod group;
mod log;
mod player;
mod region;
mod scene;

use open_shen_lua::mlua::{self, Lua, Table};

use crate::error::ScriptError;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    log::install(lua, lib)?;
    authority::install(lua, lib)?;
    challenge::install(lua, lib)?;
    client::install(lua, lib)?;
    entity::install(lua, lib)?;
    group::install(lua, lib)?;
    player::install(lua, lib)?;
    region::install(lua, lib)?;
    scene::install(lua, lib)?;
    crate::exec::install(lua, lib)?;
    crate::gadget::install(lua, lib)
}

/// Official status functions return 0 on success and -1 on failure.
fn status(done: bool) -> i64 {
    if done { 0 } else { -1 }
}

fn bad(name: &'static str, error: &mlua::Error) -> ScriptError {
    ScriptError::BadArgument {
        name,
        message: error.to_string(),
    }
}
