//! The `ScriptLib` bindings whose state lives in feature-activity.

mod activity;
mod aster;
mod bundle_play;
mod crystal_link;
mod dig;
mod effigy;
mod exhibition;
mod expedition;
mod find_hilichurl;
mod fleur_fair;
mod fungus_fighter;
mod graven;
mod hide_and_seek;
mod mist_trial;
mod roguelike;
#[cfg(test)]
mod testing;
mod treasure_map;
mod winter_camp;

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::exhibition::ExhibitionReads;
use open_shen_lua::{LuaError, Vm};
use open_shen_world_group::VmInstallers;

pub const PLUGIN: Plugin = Plugin {
    name: "script-feature-activity",
    api: 1,
    build,
};

fn build(r: &mut Registrar) {
    r.add(open_shen_script::PLUGIN);
    r.add(open_shen_feature_activity::PLUGIN);
    r.add(open_shen_world_dungeon::PLUGIN);
    r.init_world(init);
    r.on_event(exhibition::on_challenge_started);
    r.on_event(exhibition::on_challenge_finished);
    r.on_event(exhibition::on_gallery_started);
    r.on_event(exhibition::on_gallery_settled);
    r.on_event(exhibition::on_dungeon_started);
    r.on_event(exhibition::on_entered_scene);
}

/// Runs after the core's `init`, so `ScriptLib` exists when this installer binds into it.
fn init(world: &mut World, _: &WorldInit) {
    world.resource_mut::<VmInstallers>().0.push(install);
    world.init_resource::<exhibition::ExhibitionPlays>();
    world.insert_resource(ExhibitionReads {
        cur_dungeon: exhibition::cur_dungeon,
    });
}

fn install(vm: &mut Vm) -> Result<(), LuaError> {
    let lua = vm.lua();
    open_shen_script::script_lib(lua)
        .and_then(|lib| {
            activity::install(lua, &lib)?;
            aster::install(lua, &lib)?;
            bundle_play::install(lua, &lib)?;
            crystal_link::install(lua, &lib)?;
            dig::install(lua, &lib)?;
            effigy::install(lua, &lib)?;
            exhibition::install(lua, &lib)?;
            expedition::install(lua, &lib)?;
            find_hilichurl::install(lua, &lib)?;
            fleur_fair::install(lua, &lib)?;
            fungus_fighter::install(lua, &lib)?;
            graven::install(lua, &lib)?;
            hide_and_seek::install(lua, &lib)?;
            mist_trial::install(lua, &lib)?;
            roguelike::install(lua, &lib)?;
            treasure_map::install(lua, &lib)?;
            winter_camp::install(lua, &lib)
        })
        .map_err(|error| LuaError::Runtime {
            path: "ScriptLib".into(),
            message: error.to_string(),
        })
}
