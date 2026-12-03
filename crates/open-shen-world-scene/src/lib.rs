//! World state, scenes, entity ids, peers and authority, combat invocations, movement and time.

pub mod aoi;
pub mod area;
pub mod area_play;
pub mod authority;
pub mod avatar_route;
pub mod climate;
pub mod climate_rates;
pub mod config;
pub mod cutscene;
pub mod enter;
pub mod entity;
pub mod error;
pub mod events;
pub mod forecast;
pub mod ids;
pub mod info;
pub mod invoke;
pub mod kind;
pub mod level_config;
pub mod location;
pub mod movement;
pub mod peer;
pub mod persist;
pub mod players;
pub mod proto;
pub mod room_lock;
pub mod scene;
pub mod spring;
pub mod tags;
pub mod team;
pub mod time;
pub mod transfer_guard;
pub mod unexpected_pos;
pub mod weather;
pub mod world;

mod plugin;
#[cfg(test)]
mod testing;

pub use plugin::{BIG_WORLD_MAIN_SCENE, PLUGIN, default_main_scene};
