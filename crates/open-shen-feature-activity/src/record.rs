//! Per-player activity records.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_types::{PointId, SceneId, UnixMillis};
use tracing::warn;

use crate::ids::{ActivityCondId, ActivityId, ActivityScheduleId};

#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct Activities {
    pub(crate) records: BTreeMap<ActivityId, ActivityRecord>,
}

impl Activities {
    pub fn get(&self, activity: ActivityId) -> Option<&ActivityRecord> {
        self.records.get(&activity)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&ActivityId, &ActivityRecord)> {
        self.records.iter()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActivityRecord {
    pub schedule_id: ActivityScheduleId,
    pub phase: ActivityPhase,
    /// The calendar entry's window, kept in step while its schedule stays open.
    pub begin: UnixMillis,
    pub end: UnixMillis,
    pub conds: BTreeMap<ActivityCondId, CondState>,
    pub taken_watchers: BTreeSet<u32>,
    /// Official `finished_watcher_id_set_`: a watcher here never finishes again this schedule.
    pub finished_watchers: BTreeSet<u32>,
    pub score: u32,
    /// Official `score_limit_`: 0 until a `SET_SCORE_LIMIT` exec names a limit row.
    pub score_limit: u32,
    /// `NewActivityScoreRewardExcelConfigData` ids in claim order, as official's vector.
    pub taken_score_rewards: Vec<u32>,
    pub open_anim: OpenAnim,
    pub banner: BannerState,
    pub start_world_level: u32,
    pub selected_avatar_reward: Option<u32>,
    /// The kind's own bytes; the base never reads them.
    pub detail: Vec<u8>,
    /// Official `cond_state_map_`, set by quest execs and `MODIFY_ACTIVITY_COND_DEFAULT`.
    pub cond_overrides: BTreeMap<ActivityCondId, CondActive>,
    /// Recorded push tips ids; all `START`, as 7.2 has no request that reads one.
    pub push_tips: BTreeSet<u32>,
    /// Official `quest_content_map_`: key to count, read by quest `ACTIVITY_TRIGGER_UPDATE`.
    pub quest_contents: BTreeMap<u32, u32>,
    /// `NewActivitySaleExcelConfigData` ids the cond execs switched on.
    pub activated_sales: BTreeSet<u32>,
    /// Official `is_notify_mail_sent_`: `SEND_MAIL` runs once per schedule.
    pub notify_mail_sent: bool,
    /// Official `is_common_content_closed_`, set by the `COMMON_CLOSE_CONTENT` exec.
    pub content_closed: bool,
    /// Official `disable_transfer_point_interaction_set_`: scene and point.
    pub disabled_transfer_points: BTreeSet<(SceneId, PointId)>,
}

impl ActivityRecord {
    pub fn new(schedule_id: ActivityScheduleId, begin: UnixMillis, end: UnixMillis) -> Self {
        Self {
            schedule_id,
            phase: ActivityPhase::Open,
            begin,
            end,
            conds: BTreeMap::new(),
            taken_watchers: BTreeSet::new(),
            finished_watchers: BTreeSet::new(),
            score: 0,
            score_limit: 0,
            taken_score_rewards: Vec::new(),
            open_anim: OpenAnim::Pending,
            banner: BannerState::Shown,
            start_world_level: 0,
            selected_avatar_reward: None,
            detail: Vec::new(),
            cond_overrides: BTreeMap::new(),
            push_tips: BTreeSet::new(),
            quest_contents: BTreeMap::new(),
            activated_sales: BTreeSet::new(),
            notify_mail_sent: false,
            content_closed: false,
            disabled_transfer_points: BTreeSet::new(),
        }
    }

    pub fn is_open(&self) -> bool {
        self.phase == ActivityPhase::Open
    }

    /// Official `isOpening`; before the first calendar an open record may be past its end.
    pub fn is_opening(&self, now: UnixMillis) -> bool {
        self.is_open() && self.begin <= now && now < self.end
    }

    /// Official `isWatcherFinished`: finished or taken.
    pub fn is_watcher_finished(&self, id: u32) -> bool {
        self.finished_watchers.contains(&id) || self.taken_watchers.contains(&id)
    }

    /// Ascending ids of the conds in `state`.
    pub fn conds_in(&self, state: CondState) -> Vec<u32> {
        let matching = self.conds.iter().filter(|(_, held)| **held == state);
        matching.map(|(id, _)| id.0).collect()
    }
}

/// A kind's `detail` bytes as `M`; unreadable bytes read as a fresh `M`.
pub(crate) fn read_detail<M: Message>(
    world: &World,
    player: Entity,
    activity: ActivityId,
) -> Option<M> {
    let record = world.get::<Activities>(player)?.get(activity)?;
    let detail = M::decode(&record.detail[..]).unwrap_or_else(|error| {
        warn!("activity {activity:?}: unreadable detail, read as fresh: {error}");
        M::default()
    });
    Some(detail)
}

pub(crate) fn write_detail<M: Message>(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    detail: &M,
) {
    if let Some(mut activities) = world.get_mut::<Activities>(player)
        && let Some(record) = activities.records.get_mut(&activity)
    {
        record.detail = detail.encode_to_vec();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivityPhase {
    Open,
    Settled,
}

/// A cond is only `Expired` after it was `Met`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CondState {
    Unmet,
    Met,
    Expired,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenAnim {
    Pending,
    Played,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BannerState {
    Shown,
    Cleared,
}

/// Quest execs `ACTIVE_`/`INACTIVE_ACTIVITY_COND_STATE` and `MODIFY_ACTIVITY_COND_DEFAULT`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CondActive {
    Active,
    Inactive,
}
