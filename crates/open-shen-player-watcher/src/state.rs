use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_resources::{TRIGGER_PARAM_COUNT, TriggerConfig, TypeName, WatcherTriggerType};
use open_shen_types::UnixMillis;

use crate::counters::UpgradeCounters;
use crate::stats::Records;

/// The table a watcher row comes from. Saved by code: never renumber.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum WatcherKind {
    Achievement = 1,
    Activity = 2,
    BattlePass = 3,
    Investigation = 4,
    Global = 5,
    World = 6,
    H5Activity = 7,
    Reunion = 8,
    ReunionV2 = 9,
    MpPlay = 10,
    TrialAvatar = 11,
    Beyond = 12,
    BonusActivity = 13,
    /// `ReunionV2WPWatcherExcelConfigData`: the Reunion Gifts tasks.
    ReunionV2Gift = 14,
}

impl WatcherKind {
    pub const ALL: [Self; 14] = [
        Self::Achievement,
        Self::Activity,
        Self::BattlePass,
        Self::Investigation,
        Self::Global,
        Self::World,
        Self::H5Activity,
        Self::Reunion,
        Self::ReunionV2,
        Self::MpPlay,
        Self::TrialAvatar,
        Self::Beyond,
        Self::BonusActivity,
        Self::ReunionV2Gift,
    ];

    pub const fn code(self) -> u32 {
        self as u32
    }

    pub fn from_code(code: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.code() == code)
    }
}

/// A row id is unique only inside its table, so the key carries the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WatcherId {
    pub kind: WatcherKind,
    pub id: u32,
}

impl WatcherId {
    pub const fn new(kind: WatcherKind, id: u32) -> Self {
        Self { kind, id }
    }
}

/// The shared `triggerConfig` plus `progress` of every watcher table row.
#[derive(Clone, Debug, PartialEq)]
pub struct WatcherConfig {
    pub trigger: TypeName<WatcherTriggerType>,
    /// `paramList`, empty strings for unused slots.
    pub params: [Box<str>; TRIGGER_PARAM_COUNT],
    /// The target; 0, as official, is finished the moment it is added.
    pub progress: u32,
}

impl WatcherConfig {
    pub fn new(trigger: &TriggerConfig, progress: u32) -> Self {
        Self {
            trigger: trigger.trigger.clone(),
            params: trigger.params.clone(),
            progress,
        }
    }

    /// The slot as an id; `None` when it is empty or not a number.
    pub fn param(&self, slot: usize) -> Option<u32> {
        self.params.get(slot)?.trim().parse().ok()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WatcherStatus {
    InProgress,
    Finished,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WatcherProgress {
    pub cur: u32,
    pub total: u32,
    pub status: WatcherStatus,
}

/// Official `var_map_`, saved with the progress; the AND boss watcher keeps its kills here.
pub type Vars = BTreeMap<u32, i32>;

/// Official `isFinished` has no stored flag: a watcher is done while `cur` reaches its target.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WatcherState {
    pub config: Arc<WatcherConfig>,
    pub cur: u32,
    pub vars: Vars,
    /// Runtime only: when an add made it new, `None` when it came back from the save.
    pub added_at: Option<UnixMillis>,
}

impl WatcherState {
    pub fn is_finished(&self) -> bool {
        self.cur >= self.config.progress
    }

    pub fn progress(&self) -> WatcherProgress {
        let status = if self.is_finished() {
            WatcherStatus::Finished
        } else {
            WatcherStatus::InProgress
        };
        WatcherProgress {
            cur: self.cur,
            total: self.config.progress,
            status,
        }
    }
}

#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct Watchers {
    pub(crate) active: BTreeMap<WatcherId, WatcherState>,
    /// Saved progress no owner has re-added yet; saved again as it is.
    pub(crate) dormant: BTreeMap<WatcherId, Saved>,
    pub(crate) finished_global: BTreeSet<u32>,
    pub(crate) taken_world: BTreeSet<u32>,
    pub(crate) counters: UpgradeCounters,
    pub(crate) records: Records,
    pub(crate) announced: Announced,
}

/// A watcher's progress while it is not live.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Saved {
    pub cur: u32,
    pub vars: Vars,
}

/// Runtime only: until the login burst lists every watcher, change notifies stay unsent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Announced {
    #[default]
    No,
    Yes,
}

/// Active watchers by trigger type; a kind outside `WatcherTriggerType` is never indexed.
#[derive(Component, Clone, Debug, Default)]
pub(crate) struct WatcherIndex(pub BTreeMap<WatcherTriggerType, BTreeSet<WatcherId>>);

impl WatcherIndex {
    pub fn ids(&self, kind: WatcherTriggerType) -> Vec<WatcherId> {
        self.0
            .get(&kind)
            .map(|ids| ids.iter().copied().collect())
            .unwrap_or_default()
    }

    pub fn holds(&self, kind: WatcherTriggerType) -> bool {
        self.0.get(&kind).is_some_and(|ids| !ids.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(params: [&str; 5]) -> WatcherConfig {
        WatcherConfig {
            trigger: TypeName::Known(WatcherTriggerType::FinishQuestAnd),
            params: params.map(Box::from),
            progress: 2,
        }
    }

    #[test]
    fn a_kind_code_round_trips() {
        for kind in WatcherKind::ALL {
            assert_eq!(WatcherKind::from_code(kind.code()), Some(kind));
        }
        assert_eq!(WatcherKind::from_code(0), None);
    }

    #[test]
    fn params_read_as_ids() {
        let config = config(["35101,35102", "7", "", "x", ""]);

        assert_eq!(config.param(0), None);
        assert_eq!(config.param(1), Some(7));
        assert_eq!(config.param(2), None);
        assert_eq!(config.param(3), None);
    }

    #[test]
    fn a_zero_target_stays_zero() {
        let trigger = TriggerConfig::default();

        assert_eq!(WatcherConfig::new(&trigger, 0).progress, 0);
    }
}
