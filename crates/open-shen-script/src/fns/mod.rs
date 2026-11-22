//! The core's bindings, one file per class.

mod authority;
mod avatar_route;
mod chain;
mod challenge;
mod client;
mod entity;
mod force;
mod group;
mod level_tag;
mod log;
mod player;
mod points;
mod region;
mod scene;
mod vision;

use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, Table};

use crate::cx::ScriptCx;
use crate::error::ScriptError;

pub(crate) use chain::on_chain_level_changed;
pub use group::refresh_group;
pub(crate) use level_tag::LevelTagCooldown;
pub(crate) use scene::on_cut_scene_ended;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    log::install(lua, lib)?;
    authority::install(lua, lib)?;
    avatar_route::install(lua, lib)?;
    chain::install(lua, lib)?;
    challenge::install(lua, lib)?;
    client::install(lua, lib)?;
    entity::install(lua, lib)?;
    force::install(lua, lib)?;
    group::install(lua, lib)?;
    level_tag::install(lua, lib)?;
    player::install(lua, lib)?;
    points::install(lua, lib)?;
    region::install(lua, lib)?;
    scene::install(lua, lib)?;
    vision::install(lua, lib)?;
    crate::exec::install(lua, lib)?;
    crate::gadget::install(lua, lib)
}

/// Official `Scene::getOwnPlayer`: the world owner, while in this world.
fn owner_player(cx: &ScriptCx) -> Result<Entity, ScriptError> {
    let uid = cx.frame.owner_uid;
    cx.world
        .resource::<PlayerIndex>()
        .get(uid)
        .ok_or(ScriptError::NoPlayer(uid))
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
