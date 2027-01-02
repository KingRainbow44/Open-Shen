//! `ActivityInfo` and `ActivityScheduleInfo`, as sent to the client.

pub(crate) mod coin;
pub mod push_tips;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, last_boundary};
use open_shen_player_core::item;
use open_shen_proto::game::{
    ActivityCoinInfoNotify, ActivityInfo, ActivityInfoNotify, ActivityPushTipsData,
    ActivityPushTipsState, ActivityScheduleInfo,
};
use open_shen_types::UnixMillis;

use crate::calendar::ActivityCalendar;
use crate::ids::ActivityId;
use crate::info::coin::owned_coins;
use crate::kind::{client_code, kind_of};
use crate::progress::watcher::{record_watchers, watcher_info};
use crate::record::{Activities, ActivityPhase, BannerState, CondState, OpenAnim};

/// `None` for an activity the player holds no record of.
///
/// `is_starting` is the start notify's.
pub(crate) fn activity_info(
    world: &World,
    player: Entity,
    activity: ActivityId,
) -> Option<ActivityInfo> {
    let record = world.get::<Activities>(player)?.get(activity)?;
    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().activities.get(activity.0)?;
    let codes = open_shen_proto::client_codes(data.codec().name);
    let rules = *world.resource::<DailyRules>();
    let kind = kind_of(world, &row.activity_type);
    let finished = record.phase == ActivityPhase::Settled;
    // A finished info never ends after now: finished means the schedule ended.
    let end = if finished {
        record.end.min(world.resource::<WallClock>().now())
    } else {
        record.end
    };

    let watcher_info_list = if finished {
        Vec::new()
    } else {
        let watchers = &data.activity().watchers;
        let listed = (kind.listed_watchers)(world, player, activity);
        let own = record_watchers(world, player, &data, row);
        let live = listed
            .iter()
            .chain(&own)
            .filter(|&&id| watchers.get(id).is_some_and(|w| !w.is_disuse));

        live.filter_map(|&id| watcher_info(world, player, activity, id))
            .collect()
    };

    let mut activity_coin_map = owned_coins(row, |coin| item::count(world, player, coin));
    activity_coin_map.extend((kind.coins)(world, player, activity));

    Some(ActivityInfo {
        activity_id: activity.0,
        schedule_id: record.schedule_id.0,
        activity_type: client_code(&row.activity_type, codes).unwrap_or(0),
        begin_time: secs(record.begin),
        end_time: secs(end),
        first_day_start_time: secs(first_day_start(record.begin, rules)),
        is_finished: finished,
        is_common_content_closed: record.content_closed,
        meet_cond_list: record.conds_in(CondState::Met),
        expire_cond_list: record.conds_in(CondState::Expired),
        watcher_info_list,
        cur_score: record.score,
        score_limit: record.score_limit,
        taken_reward_list: record.taken_score_rewards.clone(),
        is_play_open_anim: record.open_anim == OpenAnim::Played,
        is_banner_cleared: record.banner == BannerState::Cleared,
        selected_avatar_reward_id: record.selected_avatar_reward.unwrap_or(0),
        detail: (kind.detail)(world, player, activity),
        activity_coin_map,
        activity_push_tips_data_list: record.push_tips.iter().map(started_tip).collect(),
        view_mark_list: record.view_marks.clone(),
        ..ActivityInfo::default()
    })
}

/// The record's `ActivityInfoNotify`.
pub(crate) fn send_info(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(info) = activity_info(world, player, activity) else {
        return;
    };
    let notify = ActivityInfoNotify {
        activity_info: Some(info),
        ..ActivityInfoNotify::default()
    };
    crate::send_to(world, player, notify);
}

/// Sends an activity's coin info to the player.
pub(crate) fn send_coin_info(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(info) = activity_info(world, player, activity) else {
        return;
    };
    let notify = ActivityCoinInfoNotify {
        activity_id: info.activity_id,
        schedule_id: info.schedule_id,
        activity_coin_map: info.activity_coin_map,
        ..ActivityCoinInfoNotify::default()
    };
    crate::send_to(world, player, notify);
}

fn started_tip(&activity_push_tips_id: &u32) -> ActivityPushTipsData {
    ActivityPushTipsData {
        activity_push_tips_id,
        state: ActivityPushTipsState::START,
        ..ActivityPushTipsData::default()
    }
}

/// Every entry that has not ended, for the schedule notify.
pub(crate) fn schedule_list(
    calendar: &ActivityCalendar,
    now: UnixMillis,
) -> Vec<ActivityScheduleInfo> {
    let entries = calendar.now_and_future(now);
    entries
        .map(|entry| ActivityScheduleInfo {
            activity_id: entry.activity_id.0,
            schedule_id: entry.schedule_id.0,
            begin_time: secs(entry.begin),
            end_time: secs(entry.end),
            is_open: entry.is_open_at(now),
            ..ActivityScheduleInfo::default()
        })
        .collect()
}

/// The reset boundary at or before `begin`.
fn first_day_start(begin: UnixMillis, rules: DailyRules) -> UnixMillis {
    last_boundary(begin, rules)
}

pub(crate) fn secs(at: UnixMillis) -> u32 {
    u32::try_from(at.as_secs()).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_day_starts_at_the_reset_before_the_begin() {
        let rules = DailyRules::default();
        let at_reset = UnixMillis(1_794_974_400_000);
        assert_eq!(first_day_start(at_reset, rules), at_reset);
        assert_eq!(
            first_day_start(UnixMillis(at_reset.0 + 3_600_000), rules),
            at_reset
        );
    }
}
