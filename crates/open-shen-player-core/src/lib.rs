//! The player side's core: profile, properties, open states and the player's own clocks.

pub mod avatar;
pub mod basic;
pub mod event;
pub mod intent;
pub mod proto;

use open_shen_ecs::plugin::{Plugin, Registrar};

pub const PLUGIN: Plugin = Plugin {
    name: "player-core",
    api: 1,
    build,
};

fn build(registrar: &mut Registrar) {
    basic::register(registrar);
    avatar::register(registrar);
}
