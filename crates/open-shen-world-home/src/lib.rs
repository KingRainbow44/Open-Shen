//! The home world: arrangement, comfort, edit mode, visitors, plants, frames and the merchant.

pub mod arrangement;
pub mod bgm;
pub mod comfort;
pub mod crops;
pub mod custom_tree;
pub mod defaults;
pub mod edit;
pub mod error;
pub mod events;
pub mod fish;
pub mod frames;
pub mod galleries;
pub mod groups;
mod handlers;
pub mod marks;
pub mod module;
pub mod persist;
pub mod plant;
pub mod proto;
pub mod records;
pub mod root;
pub mod scenes;
pub mod shop;
pub mod spawn;
pub mod summon;
pub mod validate;
pub mod visitors;

#[cfg(test)]
mod testing;

use open_shen_ecs::prelude::*;
use open_shen_world_scene::info::InfoHooks;

pub use error::{ArrangementError, HomeError};
pub use events::{
    HomeArrangementChanged, HomeComfortChanged, HomeLevelChanged, HomeOwnerLeft, HomePlantGathered,
    HomeShopRefreshed, HomeVisitorEntered, HomeVisitorKicked, HomeVisitorLeft, ModuleComfort,
};
pub use handlers::{notify_after_init, notify_field};
pub use root::{
    HomeExpReason, HomeLevel, add_home_exp, basic_info, home_root, notify_basic_info, restore_home,
};
pub use shop::{HomeShopPools, HomeWeekClock};
pub use validate::ArrangementFacts;

pub const PLUGIN: Plugin = Plugin {
    name: "world-home",
    api: 1,
    build,
};

fn build(r: &mut Registrar) {
    r.add(open_shen_world_play::PLUGIN);
    r.init_world(init);
    for entry in persist::ENTRIES {
        r.persist(entry);
    }
    r.on_request(handlers::on_change_bgm);
    r.on_request(handlers::on_change_edit_mode);
    r.on_request(handlers::on_clear_group_record);
    r.on_request(handlers::on_enter_edit_mode_finish);
    r.on_request(handlers::on_get_arrangement);
    r.on_request(handlers::on_get_group_record);
    r.on_request(handlers::on_get_online_status);
    r.on_request(handlers::on_kick);
    r.on_request(handlers::on_plant_weed);
    r.on_request(handlers::on_save_no_change);
    r.on_request(handlers::on_scene_jump);
    r.on_request(handlers::on_summon_event);
    r.on_request(handlers::on_summon_finish);
    r.on_request(handlers::on_transfer);
    r.on_request(handlers::on_update_picture_frame);
    r.on_notify(handlers::on_get_basic_info);
    r.on_event(crops::on_clock_rewound);
    r.on_event(crops::on_gathered);
    r.on_event(galleries::on_left_scene);
    r.on_event(module::on_left_scene);
    r.on_event(visitors::on_entered_scene);
    r.on_player(PlayerPhase::Leaving, visitors::on_leaving);
}

fn init(world: &mut World, init: &WorldInit) {
    if init.kind != WorldKind::Home {
        return;
    }
    init_resources(world);
    root::spawn_root(world, init.owner);
    galleries::register(world);
    shop::start_timer(world);
    world
        .resource_mut::<InfoHooks>()
        .joined
        .push(visitors::on_world_enter);
}

/// The game preset may insert these first; a world without them gets the defaults.
pub(crate) fn init_resources(world: &mut World) {
    world.init_resource::<HomeWeekClock>();
    world.init_resource::<HomeShopPools>();
}
