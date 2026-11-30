use open_shen_ecs::prelude::*;
use open_shen_types::{DungeonId, Uid};

use crate::enter::QuitReason;

/// At the instance's creation, before the transfer lands, and again on every in-place restart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DungeonStarted {
    pub scene: Entity,
    pub dungeon_id: DungeonId,
    pub players: Vec<Uid>,
}

impl Event for DungeonStarted {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DungeonLeft {
    pub uid: Uid,
    pub dungeon_id: DungeonId,
    pub reason: QuitReason,
}

impl Event for DungeonLeft {}

/// Official `DungeonOpenStatueEvent`, after the claim's items were granted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DungeonStatueClaimed {
    pub uid: Uid,
    pub dungeon_id: DungeonId,
}

impl Event for DungeonStatueClaimed {}
