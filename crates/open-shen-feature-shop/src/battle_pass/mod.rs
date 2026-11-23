//! The battle pass: seasons from the calendar, levels and points, missions and reward claims.

pub(crate) mod handlers;
pub mod points;
pub(crate) mod purchase;
pub mod schedule;

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_resources::BattlePassMissionRefresh;
use open_shen_types::{RewardId, UnixMillis};

pub use handlers::{buy_levels, unlock_paid};
pub use schedule::{BattlePassWindows, RawSeasonEntry, Season, apply_battle_pass_windows};

/// Official `BattlePassUnlockStatus`; the extra product is `Paid` plus `BattlePass::extra_taken`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Track {
    #[default]
    Free,
    Paid,
}

impl Track {
    pub fn code(self) -> u32 {
        match self {
            Self::Free => 1,
            Self::Paid => 2,
        }
    }

    pub fn of(code: u32) -> Option<Self> {
        match code {
            1 => Some(Self::Free),
            2 => Some(Self::Paid),
            _ => None,
        }
    }
}

/// One claimed reward, as official `BattlePassRewardTag`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct RewardTag {
    pub level: u32,
    pub track: Track,
    pub reward_id: RewardId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MissionStatus {
    Unfinished,
    Finished,
    PointTaken,
}

impl MissionStatus {
    pub fn code(self) -> u32 {
        match self {
            Self::Unfinished => 1,
            Self::Finished => 2,
            Self::PointTaken => 3,
        }
    }

    pub fn of(code: u32) -> Option<Self> {
        match code {
            1 => Some(Self::Unfinished),
            2 => Some(Self::Finished),
            3 => Some(Self::PointTaken),
            _ => None,
        }
    }
}

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct BattlePass {
    /// The calendar entry running now; a new id restarts the pass even on the same row.
    pub season_id: Option<u32>,
    pub schedule_id: Option<u32>,
    pub level: u32,
    /// Points inside the current level.
    pub point: u32,
    pub cycle_points: u32,
    pub track: Track,
    /// Official `is_extra_paid_reward_taken`: the extra or upgrade product was bought.
    pub extra_taken: bool,
    pub taken: BTreeSet<RewardTag>,
    pub viewed: bool,
    pub mail_sent: bool,
    pub missions: BTreeMap<u32, MissionStatus>,
    /// The daily and cycle missions' last refresh.
    pub last_refresh: UnixMillis,
    /// The week start the cross-schedule watchers were last restarted for.
    pub weekly_refresh: UnixMillis,
    /// Official `cross_schedule_weekly_watcher_set_`: restarted weekly, season or not.
    pub cross_watchers: BTreeSet<u32>,
    /// 7.2's chosen plan by tier (an option's 1-based position); absent keeps the default.
    pub reward_plans: BTreeMap<u32, u32>,
}

/// Official `BattlePassMissionRefreshType` codes, also the client's `mission_type`.
pub fn refresh_code(refresh: BattlePassMissionRefresh) -> u32 {
    match refresh {
        BattlePassMissionRefresh::Daily | BattlePassMissionRefresh::Unknown => 0,
        BattlePassMissionRefresh::Cycle => 1,
        BattlePassMissionRefresh::Schedule => 2,
        BattlePassMissionRefresh::CycleCrossSchedule => 3,
    }
}
