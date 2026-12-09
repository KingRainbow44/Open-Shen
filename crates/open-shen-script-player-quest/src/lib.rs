//! The `ScriptLib` bindings whose state lives in player-quest, and world-scene's quest check.

mod giving;
mod quest;
#[cfg(test)]
mod testing;
mod var_writer;

use open_shen_ecs::prelude::*;
use open_shen_lua::{LuaError, Vm};
use open_shen_world_group::VmInstallers;
use open_shen_world_group::event::GroupEventHooks;
use open_shen_world_scene::scene::tags::QuestTalkHook;

pub const PLUGIN: Plugin = Plugin { name: "script-player-quest", api: 1, build };

fn build(r: &mut Registrar) {
    r.add(open_shen_script::PLUGIN);
    r.add(open_shen_player_quest::PLUGIN);
    r.init_world(init);
    r.on_event(giving::on_gadget_giving_changed);
}

/// Runs after the core's `init`, so `ScriptLib` exists when this installer binds into it.
fn init(world: &mut World, _: &WorldInit) {
    world.resource_mut::<VmInstallers>().0.push(install);
    world
        .resource_mut::<GroupEventHooks>()
        .0
        .push(var_writer::on_group_event);
    world.insert_resource(QuestTalkHook(Some(quest::runs_quest_talk)));
}

fn install(vm: &mut Vm) -> Result<(), LuaError> {
    let lua = vm.lua();
    open_shen_script::script_lib(lua)
        .and_then(|lib| {
            quest::install(lua, &lib)?;
            giving::install(lua, &lib)
        })
        .map_err(|error| LuaError::Runtime {
            path: "ScriptLib".into(),
            message: error.to_string(),
        })
}
