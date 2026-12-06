//! The `ScriptLib` bindings whose state lives in world-play.

mod ability;
mod fleur_fair;
mod gallery;
mod hide_and_seek;
mod kinds;
mod multistage;
mod scene_play;
mod seal;
#[cfg(test)]
mod testing;
mod tower_defense;

use open_shen_ecs::prelude::*;
use open_shen_lua::{LuaError, Vm};
use open_shen_script::CurPlayGroups;
use open_shen_world_group::VmInstallers;

pub const PLUGIN: Plugin = Plugin {
    name: "script-world-play",
    api: 1,
    build,
};

fn build(r: &mut Registrar) {
    r.add(open_shen_script::PLUGIN);
    r.add(open_shen_world_play::PLUGIN);
    r.init_world(init);
}

/// Runs after the core's `init`, so `ScriptLib` exists when this installer binds into it.
fn init(world: &mut World, _: &WorldInit) {
    world.resource_mut::<VmInstallers>().0.push(install);
    world.insert_resource(CurPlayGroups {
        gallery_control: Some(open_shen_world_play::gallery::control_groups),
        scene_play: Some(open_shen_world_play::scene_play::server_lua_call_groups),
    });
}

fn install(vm: &mut Vm) -> Result<(), LuaError> {
    let lua = vm.lua();
    open_shen_script::script_lib(lua)
        .and_then(|lib| {
            ability::install(lua, &lib)?;
            fleur_fair::install(lua, &lib)?;
            gallery::install(lua, &lib)?;
            hide_and_seek::install(lua, &lib)?;
            kinds::install(lua, &lib)?;
            multistage::install(lua, &lib)?;
            scene_play::install(lua, &lib)?;
            seal::install(lua, &lib)?;
            tower_defense::install(lua, &lib)
        })
        .map_err(|error| LuaError::Runtime {
            path: "ScriptLib".into(),
            message: error.to_string(),
        })
}
