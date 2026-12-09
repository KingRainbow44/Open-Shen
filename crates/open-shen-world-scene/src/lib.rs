//! World state, scenes, entity ids, peers and authority, combat invocations, movement and time.

pub mod aoi;
pub mod area;
pub mod authority;
pub mod climate;
pub mod commands;
pub mod config;
pub mod enter;
pub mod entity;
pub mod error;
pub mod events;
pub mod ids;
pub mod info;
pub mod invoke;
pub mod kind;
pub mod movement;
pub mod peer;
pub mod persist;
pub mod proto;
pub mod scene;
pub mod team;
pub mod weather;
pub mod world;

mod plugin;
#[cfg(test)]
mod testing;

pub use plugin::{BIG_WORLD_MAIN_SCENE, PLUGIN, default_main_scene};
