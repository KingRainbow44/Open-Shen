//! Gadgets: the entity kind, its state machine, interactions, chests, gather points, worktops.

pub mod chest;
pub mod consts;
pub mod error;
pub mod gadget;
pub mod gather;
pub mod interact;
pub mod persist;
pub mod proto;
pub mod state;
pub mod worktop;

#[cfg(test)]
mod testing;

use open_shen_ecs::prelude::*;
use open_shen_world_group::VmInstallers;
use open_shen_world_group::spawn::MemberBuilders;
use open_shen_world_scene::info::InfoHooks;

pub use consts::{GADGET_STATE, GadgetState, GadgetType, SANDBOX_TABLES};
pub use error::{GadgetError, SpawnError};
pub use gadget::{Gadget, GadgetSpawn, GadgetStateComp, Interactable, spawn_gadget};
pub use state::{GadgetStateChanged, gadget_state, revert_to_script, set_interactable, set_state};
pub use worktop::{del_option, set_options};

pub const PLUGIN: Plugin = Plugin {
    name: "world-gadget",
    api: 1,
    build,
};

fn build(r: &mut Registrar) {
    r.add(open_shen_world_group::PLUGIN);
    r.init_world(init);
    r.tick(|schedule| {
        schedule.add_systems(chest::drop_unloaded_chests.in_set(Phase::World));
    });
    r.on_request(worktop::select_option);
    r.on_player(PlayerPhase::Leaving, interact::flush_logs);
    r.persist(persist::GADGET_PARTS);
}

fn init(world: &mut World, _: &WorldInit) {
    world.insert_resource(MemberBuilders {
        spawn: gadget::build_member,
        revert: state::revert_to_script,
        remove: gadget::remove_member,
        alive: gadget::is_alive,
    });
    world
        .resource_mut::<VmInstallers>()
        .0
        .push(consts::install_tables);
    world
        .resource_mut::<InfoHooks>()
        .entity
        .push(gadget::scene_gadget_info);
    let data = world.resource::<GameData>().0.clone();
    let distance = interact::InteractDistance::from_const_values(&data.item().const_values);
    world.insert_resource(distance);
    world.init_resource::<interact::InteractLogLimit>();
    world.init_resource::<gather::GatherConfig>();
    gather::schedule_respawns(world);
}
