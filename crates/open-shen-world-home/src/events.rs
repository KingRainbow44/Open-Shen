use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_types::{AvatarId, ItemId, SceneId, Uid, UnixMillis};

use crate::shop::DjinnSpot;

/// After an arrangement update applied; 075 recounts arranged furniture and companions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HomeArrangementChanged {
    pub owner: Uid,
    pub module_id: u32,
    pub scene_id: SceneId,
    /// Across every scene of the module.
    pub furniture_counts: BTreeMap<ItemId, u32>,
    /// Across every scene of the module.
    pub placed_avatars: Vec<AvatarId>,
    /// Suite id and guid of each suite of the scene that may summon a companion.
    pub suites_with_avatar: Vec<(u32, u32)>,
    pub unlocked_blocks: Vec<u32>,
    /// The module's room, as official `HomeModuleSnapshotBin.cur_room_scene_id`.
    pub room_scene: SceneId,
    /// The module's exterior blocks in block order, locked ones included.
    pub block_comfort: Vec<u32>,
    pub room_comfort: u32,
}

impl Event for HomeArrangementChanged {}

/// Routed to the owner's player side, where 075 keeps its copy of the trust rank.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HomeLevelChanged {
    pub owner: Uid,
    pub level: u32,
    pub exp: u64,
}

impl Event for HomeLevelChanged {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModuleComfort {
    pub module_id: u32,
    pub comfort: u32,
}

/// Only the owner edits, so the owner is in the world when this fires.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HomeComfortChanged {
    pub owner: Uid,
    pub modules: Vec<ModuleComfort>,
}

impl Event for HomeComfortChanged {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HomeVisitorEntered {
    pub owner: Uid,
    pub uid: Uid,
}

impl Event for HomeVisitorEntered {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HomeVisitorLeft {
    pub owner: Uid,
    pub uid: Uid,
}

impl Event for HomeVisitorLeft {}

/// After edit mode ended and the card refreshed; the game saves the home on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HomeOwnerLeft {
    pub owner: Uid,
}

impl Event for HomeOwnerLeft {}

/// 033 moves the kicked visitor out of the home.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HomeVisitorKicked {
    pub owner: Uid,
    pub uid: Uid,
}

impl Event for HomeVisitorKicked {}

/// 075's `shop::on_refreshed` keeps the owner's copy from this.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HomeShopRefreshed {
    pub owner: Uid,
    pub refresh: UnixMillis,
    /// Module id and the merchant's spot in it.
    pub djinn: Vec<(u32, DjinnSpot)>,
}

impl Event for HomeShopRefreshed {}

/// Official `HomePlantComp::gather`; 032 reports 075's two home gather watchers for `uid`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HomePlantGathered {
    pub owner: Uid,
    pub uid: Uid,
    /// The field furniture the crop grew in.
    pub furniture_id: ItemId,
    pub home_gather_id: u32,
}

impl Event for HomePlantGathered {}
