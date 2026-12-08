//! The `ScriptLib` bindings whose state lives in feature-exploration, on the scene owner.

mod open_world;
mod owner;
#[cfg(test)]
mod testing;

use open_shen_ecs::prelude::*;
use open_shen_lua::{LuaError, Vm};
use open_shen_world_group::VmInstallers;

pub const PLUGIN: Plugin = Plugin { name: "script-feature-exploration", api: 1, build };

fn build(registrar: &mut Registrar) {
    registrar.add(open_shen_script::PLUGIN);
    registrar.add(open_shen_feature_exploration::PLUGIN);
    registrar.init_world(init);
}

/// Runs after the core's `init`, so `ScriptLib` exists when this installer binds into it.
fn init(world: &mut World, _: &WorldInit) {
    world.resource_mut::<VmInstallers>().0.push(install);
}

fn install(vm: &mut Vm) -> Result<(), LuaError> {
    let lua = vm.lua();
    open_shen_script::script_lib(lua)
        .and_then(|lib| {
            open_world::blossom::install(lua, &lib)?;
            open_world::fishing::install(lua, &lib)?;
            open_world::group_link::install(lua, &lib)?;
            open_world::hunting::install(lua, &lib)?;
            owner::install(lua, &lib)?;
            open_world::region_search::install(lua, &lib)?;
            open_world::regional_play::install(lua, &lib)
        })
        .map_err(|error| LuaError::Runtime {
            path: "ScriptLib".into(),
            message: error.to_string(),
        })
}
