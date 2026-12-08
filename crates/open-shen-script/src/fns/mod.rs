//! The core's bindings, grouped by what they act on.

mod authority;
mod chain;
mod challenge;
mod client;
mod entity;
mod group;
mod log;
mod player;
mod region;
mod scene;

use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, Table};

use crate::bind::cx::ScriptCx;
use crate::error::ScriptError;

pub(crate) use chain::on_chain_level_changed;
pub use group::refresh_group;
pub(crate) use scene::level_tag::LevelTagCooldown;
pub(crate) use scene::on_cut_scene_ended;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    log::install(lua, lib)?;
    authority::install(lua, lib)?;
    player::avatar_route::install(lua, lib)?;
    chain::install(lua, lib)?;
    challenge::install(lua, lib)?;
    client::install(lua, lib)?;
    entity::install(lua, lib)?;
    scene::force::install(lua, lib)?;
    group::install(lua, lib)?;
    scene::level_tag::install(lua, lib)?;
    player::install(lua, lib)?;
    scene::points::install(lua, lib)?;
    region::install(lua, lib)?;
    scene::install(lua, lib)?;
    player::vision::install(lua, lib)?;
    crate::call::exec::install(lua, lib)?;

    crate::call::gadget::install(lua, lib)
}

/// The world owner, while in this world.
fn owner_player(cx: &ScriptCx) -> Result<Entity, ScriptError> {
    let uid = cx.frame.owner_uid;
    cx.world
        .resource::<PlayerIndex>()
        .get(uid)
        .ok_or(ScriptError::NoPlayer(uid))
}

/// Status functions return 0 on success and -1 on failure.
fn status(done: bool) -> i64 {
    if done { 0 } else { -1 }
}

fn bad(name: &'static str, error: &mlua::Error) -> ScriptError {
    ScriptError::BadArgument { name, message: error.to_string() }
}
