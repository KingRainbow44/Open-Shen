//! `TowerProgress`, the official `cur_level_record`: the chosen teams and the level to fight.

use open_shen_ecs::prelude::*;
use open_shen_types::{Guid, UnixMillis};

use crate::{TowerBuffId, TowerFloorId};

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct TowerProgress {
    pub floor: Option<TowerFloorId>,
    /// The next level to fight, 1 to 3.
    pub level_index: u32,
    /// One team per half, in tower team id order.
    pub teams: Vec<Vec<Guid>>,
    pub buffs: Vec<TowerBuffId>,
    pub state: RunState,
    /// A rollover found the run inside a level on a schedule floor; it resets once out of it.
    pub reset_pending: bool,
    /// Runtime only: the last accepted `TowerTeamSelectReq`.
    pub last_team_select: UnixMillis,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RunState {
    #[default]
    Idle,
    TeamsChosen,
    InLevel,
}
