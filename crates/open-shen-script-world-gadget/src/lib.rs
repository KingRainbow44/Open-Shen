//! The `ScriptLib` bindings whose state lives in world-gadget.

mod context;
mod controller;
mod env_animal;
mod gadget;
mod hp;
mod monster;
mod platform;
mod play;
#[cfg(test)]
mod testing;
mod vehicle;

use open_shen_ecs::prelude::*;
use open_shen_lua::{LuaError, Vm};
use open_shen_resources::ActionKind;
use open_shen_world_ability::Executors;
use open_shen_world_gadget::{GadgetDieHooks, MonsterDieHooks};
use open_shen_world_group::VmInstallers;

pub const PLUGIN: Plugin = Plugin {
    name: "script-world-gadget",
    api: 1,
    build,
};

fn build(r: &mut Registrar) {
    r.add(open_shen_script::PLUGIN);
    r.add(open_shen_world_gadget::PLUGIN);
    r.init_world(init);
    r.on_request(controller::on_execute_gadget_lua_req);
    r.on_event(controller::on_creature_hurt);
    r.on_event(controller::on_gear_ticked);
    r.on_event(play::on_stage_changed);
}

/// Runs after the core's `init`, so `ScriptLib` exists when this installer binds into it.
fn init(world: &mut World, _: &WorldInit) {
    world.init_resource::<monster::DelayedMonsters>();
    world
        .resource_mut::<Executors>()
        .action(
            ActionKind::ExecuteGadgetLua,
            controller::execute_gadget_lua_action,
        )
        .expect("one executor per ability action kind");
    world
        .resource_mut::<GadgetDieHooks>()
        .0
        .push(controller::on_gadget_die);
    world
        .resource_mut::<MonsterDieHooks>()
        .0
        .push(controller::on_monster_die);
    world.resource_mut::<VmInstallers>().0.push(install);
}

fn install(vm: &mut Vm) -> Result<(), LuaError> {
    let lua = vm.lua();
    open_shen_script::script_lib(lua)
        .and_then(|lib| {
            context::install(lua, &lib)?;
            controller::install(lua, &lib)?;
            env_animal::install(lua, &lib)?;
            gadget::install(lua, &lib)?;
            hp::install(lua, &lib)?;
            monster::install(lua, &lib)?;
            platform::install(lua, &lib)?;
            play::install(lua, &lib)?;
            vehicle::install(lua, &lib)
        })
        .map_err(|error| LuaError::Runtime {
            path: "ScriptLib".into(),
            message: error.to_string(),
        })
}
