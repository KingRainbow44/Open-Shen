//! The `feature-activity/activities` save part.

use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_types::{PointId, SceneId, UnixMillis};

use crate::ids::{ActivityCondId, ActivityId, ActivityScheduleId};
use crate::proto::{
    ActivitiesCompBin, ActivityRecordBin, CondOverrideBin, CondStateBin, ScenePointBin,
};
use crate::record::{
    Activities, ActivityPhase, ActivityRecord, BannerState, CondActive, CondState, OpenAnim,
};

pub const ACTIVITIES: PersistEntry = PersistEntry {
    tag: "feature-activity/activities",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<Activities>(cx),
    save,
    load,
};

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let activities = cx.root().get::<Activities>().cloned().unwrap_or_default();
    to_bin(&activities).encode(out);

    Ok(())
}

fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let activities = from_bin(ActivitiesCompBin::decode(bytes)?);
    cx.world().entity_mut(root).insert(activities);

    Ok(())
}

fn to_bin(activities: &Activities) -> ActivitiesCompBin {
    let records = activities.records.iter();
    ActivitiesCompBin {
        records: records
            .map(|(id, record)| record_bin(*id, record))
            .collect(),
        ..ActivitiesCompBin::default()
    }
}

fn record_bin(activity: ActivityId, record: &ActivityRecord) -> ActivityRecordBin {
    let conds = record.conds.iter().map(|(id, state)| CondStateBin {
        cond_id: id.0,
        state: match state {
            CondState::Unmet => 1,
            CondState::Met => 2,
            CondState::Expired => 3,
        },
        ..CondStateBin::default()
    });
    let overrides = record
        .cond_overrides
        .iter()
        .map(|(id, active)| CondOverrideBin {
            cond_id: id.0,
            active: *active == CondActive::Active,
            ..CondOverrideBin::default()
        });

    ActivityRecordBin {
        activity_id: activity.0,
        schedule_id: record.schedule_id.0,
        phase: match record.phase {
            ActivityPhase::Open => 1,
            ActivityPhase::Settled => 2,
        },
        begin_ms: record.begin.0,
        end_ms: record.end.0,
        conds: conds.collect(),
        taken_watchers: record.taken_watchers.iter().copied().collect(),
        finished_watchers: record.finished_watchers.iter().copied().collect(),
        score: record.score,
        taken_score_rewards: record.taken_score_rewards.clone(),
        open_anim_played: record.open_anim == OpenAnim::Played,
        banner_cleared: record.banner == BannerState::Cleared,
        start_world_level: record.start_world_level,
        selected_avatar_reward: record.selected_avatar_reward.unwrap_or(0),
        detail: record.detail.clone(),
        cond_overrides: overrides.collect(),
        push_tips: record.push_tips.iter().copied().collect(),
        quest_contents: record
            .quest_contents
            .iter()
            .map(|(&key, &count)| (key, count))
            .collect(),
        activated_sales: record.activated_sales.iter().copied().collect(),
        notify_mail_sent: record.notify_mail_sent,
        score_limit: record.score_limit,
        content_closed: record.content_closed,
        disabled_transfer_points: record
            .disabled_transfer_points
            .iter()
            .map(|&(scene, point)| ScenePointBin {
                scene_id: scene.0,
                point_id: point.0,
                ..ScenePointBin::default()
            })
            .collect(),
        view_marks: record.view_marks.clone(),
        ..ActivityRecordBin::default()
    }
}

/// A phase or cond state this build does not know reads as settled or unmet.
fn from_bin(bin: ActivitiesCompBin) -> Activities {
    let records = bin.records.into_iter().map(|record| {
        let id = ActivityId(record.activity_id);
        (id, record_from_bin(record))
    });

    Activities { records: records.collect() }
}

fn record_from_bin(bin: ActivityRecordBin) -> ActivityRecord {
    let conds = bin.conds.into_iter().map(|cond| {
        let state = match cond.state {
            2 => CondState::Met,
            3 => CondState::Expired,
            _ => CondState::Unmet,
        };
        (ActivityCondId(cond.cond_id), state)
    });
    let overrides = bin.cond_overrides.into_iter().map(|cond| {
        let active = if cond.active {
            CondActive::Active
        } else {
            CondActive::Inactive
        };
        (ActivityCondId(cond.cond_id), active)
    });

    ActivityRecord {
        schedule_id: ActivityScheduleId(bin.schedule_id),
        phase: if bin.phase == 1 {
            ActivityPhase::Open
        } else {
            ActivityPhase::Settled
        },
        begin: UnixMillis(bin.begin_ms),
        end: UnixMillis(bin.end_ms),
        conds: conds.collect(),
        taken_watchers: bin.taken_watchers.into_iter().collect(),
        finished_watchers: bin.finished_watchers.into_iter().collect(),
        score: bin.score,
        score_limit: bin.score_limit,
        taken_score_rewards: bin.taken_score_rewards,
        open_anim: if bin.open_anim_played {
            OpenAnim::Played
        } else {
            OpenAnim::Pending
        },
        banner: if bin.banner_cleared {
            BannerState::Cleared
        } else {
            BannerState::Shown
        },
        start_world_level: bin.start_world_level,
        selected_avatar_reward: (bin.selected_avatar_reward != 0)
            .then_some(bin.selected_avatar_reward),
        detail: bin.detail,
        cond_overrides: overrides.collect(),
        push_tips: bin.push_tips.into_iter().collect(),
        quest_contents: bin.quest_contents.into_iter().collect(),
        activated_sales: bin.activated_sales.into_iter().collect(),
        notify_mail_sent: bin.notify_mail_sent,
        content_closed: bin.content_closed,
        disabled_transfer_points: bin
            .disabled_transfer_points
            .into_iter()
            .map(|pair| (SceneId(pair.scene_id), PointId(pair.point_id)))
            .collect(),
        view_marks: bin.view_marks,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::*;

    /// Activity 5072 on schedule 9, open from 1000 to 2000, cond 3 met, score 40.
    const GOLDEN: &[u8] = b"\x0a\x15\x08\xd0\x27\x10\x09\x18\x01\x20\xe8\x07\x28\xd0\x0f\x32\
        \x04\x08\x03\x10\x02\x40\x28";

    fn small() -> Activities {
        let mut record =
            ActivityRecord::new(ActivityScheduleId(9), UnixMillis(1000), UnixMillis(2000));
        record.conds.insert(ActivityCondId(3), CondState::Met);
        record.score = 40;
        record.open_anim = OpenAnim::Pending;
        Activities {
            records: BTreeMap::from([(ActivityId(5072), record)]),
        }
    }

    fn full() -> Activities {
        let record = ActivityRecord {
            schedule_id: ActivityScheduleId(12),
            phase: ActivityPhase::Settled,
            begin: UnixMillis(5_000),
            end: UnixMillis(9_000),
            conds: BTreeMap::from([
                (ActivityCondId(1), CondState::Unmet),
                (ActivityCondId(2), CondState::Expired),
            ]),
            taken_watchers: BTreeSet::from([15_001, 15_002]),
            finished_watchers: BTreeSet::from([15_001, 15_003]),
            score: 7,
            score_limit: 1_200,
            taken_score_rewards: vec![5_001],
            open_anim: OpenAnim::Played,
            banner: BannerState::Cleared,
            start_world_level: 8,
            selected_avatar_reward: Some(31),
            detail: vec![1, 2, 3],
            cond_overrides: BTreeMap::from([(ActivityCondId(2), CondActive::Inactive)]),
            push_tips: BTreeSet::from([2_014_001, 2_014_003]),
            quest_contents: BTreeMap::from([(4_008_106, 1)]),
            activated_sales: BTreeSet::from([8]),
            notify_mail_sent: true,
            content_closed: true,
            disabled_transfer_points: BTreeSet::from([(SceneId(3), PointId(357))]),
            view_marks: vec![1, 6],
        };
        let mut activities = small();
        activities.records.insert(ActivityId(6001), record);

        activities
    }

    #[test]
    fn activities_round_trip_through_the_save_part() {
        let mut bytes = Vec::new();
        to_bin(&full()).encode(&mut bytes);
        let loaded = from_bin(ActivitiesCompBin::decode(&bytes[..]).unwrap());
        assert_eq!(loaded, full());
    }

    #[test]
    fn activities_part_matches_the_golden_bytes() {
        let mut bytes = Vec::new();
        to_bin(&small()).encode(&mut bytes);
        assert_eq!(bytes, GOLDEN);
        assert_eq!(
            from_bin(ActivitiesCompBin::decode(GOLDEN).unwrap()),
            small()
        );
    }

    #[test]
    fn a_record_for_an_activity_missing_from_the_pack_is_written_back_unchanged() {
        let unknown = ActivityRecordBin {
            activity_id: 99_999,
            schedule_id: 4,
            phase: 2,
            detail: vec![9],
            ..ActivityRecordBin::default()
        };

        let bin = ActivitiesCompBin {
            records: vec![unknown],
            ..ActivitiesCompBin::default()
        };

        let mut bytes = Vec::new();
        bin.encode(&mut bytes);

        let mut again = Vec::new();
        to_bin(&from_bin(ActivitiesCompBin::decode(&bytes[..]).unwrap())).encode(&mut again);

        assert_eq!(again, bytes);
    }
}
