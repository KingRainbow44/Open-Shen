//! `WidgetState`: the per-kind detail official keeps on each widget, flattened per player.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_types::{ItemId, SceneId, UnixMillis, Vec3};

use crate::avatar_net::AvatarNets;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnchorPoint {
    pub id: u32,
    pub scene: SceneId,
    pub pos: Vec3,
    pub rot: Vec3,
    pub end: UnixMillis,
}

/// A detector's hint circle: the gather point it found, by group and config id.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DetectorHint {
    /// The 7.2 client files the circle under this scene's map; 0 for a hint saved before it.
    pub scene: SceneId,
    pub centre: Vec3,
    pub group: u32,
    pub config: u32,
}

#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct WidgetState {
    pub anchors: Vec<AnchorPoint>,
    pub last_anchor_use: Option<UnixMillis>,
    pub last_bonfire_use: Option<UnixMillis>,
    /// Official lunch box slot type (1 revive, 2 heal) to the food in it.
    pub lunch_box: BTreeMap<u32, ItemId>,
    /// One-off gather point detectors by material.
    pub detectors: BTreeMap<ItemId, DetectorHint>,
    pub sky_crystal: Option<DetectorHint>,
    /// Client collectors by material, the points each holds.
    pub collectors: BTreeMap<ItemId, u32>,
    pub backgrounds: BTreeSet<ItemId>,
    pub shield: u32,
    pub next_widget_id: u32,
    /// Attach ability group widgets whose second group is on; unsaved, as official.
    pub attached_groups: BTreeSet<ItemId>,
    /// Capture widgets a shared cooldown armed, official `skill_flag_`.
    pub capture_skill: BTreeSet<ItemId>,
    /// Official `last_use_toy_hit_tree_flag_`: a quick use allows one tree request; unsaved.
    pub hit_tree_armed: bool,
    pub avatar_nets: AvatarNets,
}

impl WidgetState {
    pub fn next_id(&mut self) -> u32 {
        self.next_widget_id += 1;
        self.next_widget_id
    }
}
