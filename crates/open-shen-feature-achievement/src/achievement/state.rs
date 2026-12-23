use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AchievementId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GoalId(pub u32);

/// Saved by code, which is the client's `Achievement.Status`.
///
/// Unfinished is no entry at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Status {
    Finished = 2,
    RewardTaken = 3,
}

impl Status {
    pub const fn code(self) -> u32 {
        self as u32
    }

    pub const fn from_code(code: u32) -> Option<Self> {
        match code {
            2 => Some(Self::Finished),
            3 => Some(Self::RewardTaken),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub status: Status,
    pub finished_at_secs: u32,
}

#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct Achievements {
    pub entries: BTreeMap<AchievementId, Entry>,
    pub taken_goals: BTreeSet<GoalId>,
}

/// Every finished achievement, its reward taken or not.
pub fn finished_count(world: &World, player: Entity) -> u32 {
    world
        .get::<Achievements>(player)
        .map_or(0, |state| state.entries.len() as u32)
}
