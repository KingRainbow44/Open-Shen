use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{PropValue, WorldDataNotify, prop_value};
use open_shen_types::{SceneId, Uid, Vec3};
use tracing::debug;

use crate::ids::LevelTagId;
use crate::players::world_player_info;
use crate::spring::SpringPool;
use crate::tags::SceneTagOp;
use crate::time::{self, TimeLock};
use crate::weather::{WeatherAreas, WeatherLock};

/// `WorldDataNotify` prop keys (Grasscutter): world level, then the multiplayer flag.
pub(crate) const WORLD_PROP_LEVEL: u32 = 1;
pub const WORLD_PROP_IS_MP: u32 = 2;

#[derive(Resource, Debug)]
pub struct WorldState {
    pub owner: Uid,
    pub mode: WorldMode,
    /// Scene 3 in a big world; None in a home world, whose main scene the owner picks.
    pub main_scene: Option<SceneId>,
    pub root: Entity,
    /// What the owner last asked for; it counts only in `WorldMode::Single`.
    pub owner_pause: ClockState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorldMode {
    Single,
    Multi,
}

/// The owner's persisted per-world state, on the owner's player entity (`WorldOwner` scope).
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct OwnedWorld {
    pub scenes: BTreeMap<SceneId, OwnedScene>,
    pub level_tags: BTreeSet<LevelTagId>,
    pub game_ms: u64,
    pub game_lock: TimeLock,
    pub weather_lock: WeatherLock,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OwnedScene {
    pub owner_location: Option<SceneLocation>,
    /// Applied in order over the defaults.
    pub tag_ops: Vec<SceneTagOp>,
    /// Absent until a weather or climate area of the scene changes.
    pub weather_areas: Option<WeatherAreas>,
    /// Official `PlayerRoomScene`'s lock; only a room scene other than the main one takes it.
    pub room_locked: bool,
    pub spring: SpringPool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SceneLocation {
    pub pos: Vec3,
    pub rot: Vec3,
    pub last_valid_pos: Vec3,
    pub last_valid_rot: Vec3,
}

/// Carries the game `PausableClock`.
#[derive(Component, Clone, Copy, Debug)]
pub struct WorldRoot;

/// Absent while the owner is not in this world, as a home world whose owner is out visiting.
pub fn owned_world(world: &World) -> Option<&OwnedWorld> {
    let owner = world.resource::<WorldState>().owner;
    let player = world.resource::<PlayerIndex>().get(owner)?;
    world.get::<OwnedWorld>(player)
}

pub fn owned_world_mut(world: &mut World) -> Option<Mut<'_, OwnedWorld>> {
    let owner = world.resource::<WorldState>().owner;
    let player = world.resource::<PlayerIndex>().get(owner)?;
    world.get_mut::<OwnedWorld>(player)
}

/// A pause counts only in single mode, so switching modes can stop or restart the clocks.
pub fn set_mode(world: &mut World, mode: WorldMode) {
    let mut state = world.resource_mut::<WorldState>();
    if state.mode == mode {
        return;
    }
    debug!("world of {} is now {mode:?}", state.owner);
    state.mode = mode;
    time::sync_clocks(world);
}

/// Official `setIsInMpMode`'s `notifyWorldPropData`: the multiplayer flag alone.
pub fn notify_mp_mode(world: &mut World, to: Recipient) {
    let is_mp = i64::from(world.resource::<WorldState>().mode == WorldMode::Multi);
    let notify = WorldDataNotify {
        world_prop_map: [(WORLD_PROP_IS_MP, world_prop(is_mp, WORLD_PROP_IS_MP))].into(),
        ..WorldDataNotify::default()
    };
    send(world, to, notify);
}

/// Official `notifyAllPlayerInfo`: every world player, in peer order.
pub fn notify_world_players(world: &mut World, to: Recipient) {
    let notify = world_player_info(world);
    send(world, to, notify);
}

pub(crate) fn world_prop(value: i64, ty: u32) -> PropValue {
    PropValue {
        r#type: ty,
        val: value,
        value: Some(prop_value::Value::Ival(value)),
        ..PropValue::default()
    }
}
