//! The `ScriptLib` bindings whose state lives in world-ability.

mod lent;
mod skill;
#[cfg(test)]
mod testing;
mod update;
mod values;

use open_shen_ecs::prelude::*;
use open_shen_lua::{LuaError, Vm};
use open_shen_world_group::VmInstallers;

pub const PLUGIN: Plugin = Plugin { name: "script-world-ability", api: 1, build };

fn build(r: &mut Registrar) {
    r.add(open_shen_script::PLUGIN);
    r.add(open_shen_world_ability::PLUGIN);
    r.init_world(init);
}

/// Runs after the core's `init`, so `ScriptLib` exists when this installer binds into it.
fn init(world: &mut World, _: &WorldInit) {
    world.resource_mut::<VmInstallers>().0.push(install);
}

fn install(vm: &mut Vm) -> Result<(), LuaError> {
    let lua = vm.lua();
    open_shen_script::script_lib(lua)
        .and_then(|lib| {
            lent::install(lua, &lib)?;
            skill::install(lua, &lib)?;
            update::install(lua, &lib)?;
            values::install(lua, &lib)
        })
        .map_err(|error| LuaError::Runtime {
            path: "ScriptLib".into(),
            message: error.to_string(),
        })
}
