//! The base activity requests and the login burst.

pub(crate) mod stubs;

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    ActionReasonType, ActivityBannerClearReq, ActivityBannerClearRsp, ActivityInfoNotify,
    ActivityPlayOpenAnimNotify, ActivityScheduleInfoNotify, ActivitySelectAvatarCardReq,
    ActivitySelectAvatarCardRsp, ActivityTakeAllScoreRewardReq, ActivityTakeAllScoreRewardRsp,
    ActivityTakeScoreRewardReq, ActivityTakeScoreRewardRsp, ActivityTakeWatcherRewardBatchReq,
    ActivityTakeWatcherRewardBatchRsp, ActivityTakeWatcherRewardReq, ActivityTakeWatcherRewardRsp,
    BeyondActivityTakeWatcherRewardBatchReq, BeyondActivityTakeWatcherRewardBatchRsp,
    BeyondActivityTakeWatcherRewardReq, BeyondActivityTakeWatcherRewardRsp, GetActivityInfoReq,
    GetActivityInfoRsp, GetActivityScheduleReq, GetActivityScheduleRsp, ItemParam,
    SetActivityViewMarkReq,
};
use open_shen_resources::ResourcePack;
use open_shen_types::{ItemCount, Retcode};
use tracing::debug;

use crate::activities::ley_line;
use crate::avatar::selection::select_avatar_card;
use crate::calendar::ActivityCalendar;
use crate::calendar::lifecycle::FinishedAtLogin;
use crate::ids::{ActivityId, ActivityScheduleId};
use crate::info::{activity_info, schedule_list};
use crate::progress::score::{take_all_score_rewards, take_score_reward};
use crate::progress::watcher::take_watcher_reward;
use crate::record::{Activities, ActivityRecord, BannerState, OpenAnim};
use crate::sale;
use crate::send_to;
use crate::world::transfer_point;

/// Rank 2300 of the login burst: what the login settled or removed, then every entry not ended.
pub(crate) fn notify_schedule(world: &mut World, player: Entity) {
    let finished = world.entity_mut(player).take::<FinishedAtLogin>();
    for activity_info in finished.map(|held| held.0).unwrap_or_default() {
        let notify = ActivityInfoNotify {
            activity_info: Some(activity_info),
            ..ActivityInfoNotify::default()
        };
        send_to(world, player, notify);
    }

    let now = world.resource::<WallClock>().now();
    let activity_schedule_list = schedule_list(world.resource::<ActivityCalendar>(), now);
    let notify = ActivityScheduleInfoNotify {
        activity_schedule_list,
        ..ActivityScheduleInfoNotify::default()
    };

    send_to(world, player, notify);
}

/// The schedule request's list, as in the login notify.
///
/// Neither drops a far begin yet.
pub(crate) fn on_get_activity_schedule(
    world: &mut World,
    _: &HandlerCtx,
    _: GetActivityScheduleReq,
) -> GetActivityScheduleRsp {
    let now = world.resource::<WallClock>().now();

    GetActivityScheduleRsp {
        activity_schedule_list: schedule_list(world.resource::<ActivityCalendar>(), now),
        ..GetActivityScheduleRsp::default()
    }
}

/// Opening records only.
///
/// The client drops the ids left out.
pub(crate) fn on_get_activity_info(world: &mut World, ctx: &HandlerCtx, req: GetActivityInfoReq) {
    let now = world.resource::<WallClock>().now();
    let opening = |activity: &ActivityId| {
        let record = world
            .get::<Activities>(ctx.player)
            .and_then(|activities| activities.get(*activity));
        record.is_some_and(|record| record.is_opening(now))
    };

    let ids = req.activity_id_list.into_iter().map(ActivityId);
    let opened: Vec<ActivityId> = ids.filter(opening).collect();
    let activity_info_list = opened
        .iter()
        .filter_map(|&activity| activity_info(world, ctx.player, activity))
        .collect();
    let sales = sale::activated_in(world, ctx.player, &opened);
    let disabled_points = transfer_point::disabled_in(world, ctx.player, &opened);

    let rsp = GetActivityInfoRsp {
        activity_info_list,
        activated_sale_id_list: sales.into_iter().collect(),
        disable_transfer_point_interaction_list: disabled_points,
        ..GetActivityInfoRsp::default()
    };

    world.resource_mut::<Outbox>().respond(ctx, rsp);

    ley_line::notify_reliquaries_after_info(world, ctx.player, &opened);
}

/// A closed activity's reply carries no ids.
pub(crate) fn on_take_watcher_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ActivityTakeWatcherRewardReq,
) -> ActivityTakeWatcherRewardRsp {
    let activity = ActivityId(req.activity_id);
    if open_record(world, ctx.player, activity).is_none() {
        return ActivityTakeWatcherRewardRsp {
            retcode: Retcode::ACTIVITY_CLOSE.0,
            ..ActivityTakeWatcherRewardRsp::default()
        };
    }

    let reason = ActionReasonType::ACTIVITY_WATCHER;
    let taken = take_watcher_reward(world, ctx.player, activity, req.watcher_id, reason);

    ActivityTakeWatcherRewardRsp {
        activity_id: req.activity_id,
        watcher_id: req.watcher_id,
        retcode: taken.err().unwrap_or(Retcode::SUCC).0,
        ..ActivityTakeWatcherRewardRsp::default()
    }
}

/// Claims what it can.
///
/// An empty list fails.
pub(crate) fn on_take_watcher_reward_batch(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ActivityTakeWatcherRewardBatchReq,
) -> ActivityTakeWatcherRewardBatchRsp {
    let activity = ActivityId(req.activity_id);
    let mut rsp = ActivityTakeWatcherRewardBatchRsp {
        activity_id: req.activity_id,
        ..ActivityTakeWatcherRewardBatchRsp::default()
    };

    if open_record(world, ctx.player, activity).is_none() {
        rsp.retcode = Retcode::ACTIVITY_CLOSE.0;
        return rsp;
    }

    let reason = ActionReasonType::ACTIVITY_WATCHER_BATCH;
    let mut items = Vec::new();
    for &watcher_id in &req.watcher_id_list {
        match take_watcher_reward(world, ctx.player, activity, watcher_id, reason) {
            Ok(granted) => {
                rsp.watcher_id_list.push(watcher_id);
                items.extend(granted);
            }
            Err(retcode) => debug!("batch claim of watcher {watcher_id} refused: {retcode:?}"),
        }
    }

    let data = world.resource::<GameData>().0.clone();
    rsp.item_list = merged(&data, &items);
    rsp.retcode = if req.watcher_id_list.is_empty() {
        Retcode::FAIL.0
    } else {
        Retcode::SUCC.0
    };

    rsp
}

/// Refuses each claim: no Beyond activity is ever open here.
pub(crate) fn on_take_beyond_watcher_reward(
    _: &mut World,
    _: &HandlerCtx,
    req: BeyondActivityTakeWatcherRewardReq,
) -> BeyondActivityTakeWatcherRewardRsp {
    BeyondActivityTakeWatcherRewardRsp {
        retcode: Retcode::ACTIVITY_CLOSE.0,
        activity_id: req.activity_id,
        watcher_id: req.watcher_id,
        ..BeyondActivityTakeWatcherRewardRsp::default()
    }
}

/// Refuses each claim: no Beyond activity is ever open here.
pub(crate) fn on_take_beyond_watcher_reward_batch(
    _: &mut World,
    _: &HandlerCtx,
    req: BeyondActivityTakeWatcherRewardBatchReq,
) -> BeyondActivityTakeWatcherRewardBatchRsp {
    BeyondActivityTakeWatcherRewardBatchRsp {
        retcode: Retcode::ACTIVITY_CLOSE.0,
        activity_id: req.activity_id,
        ..BeyondActivityTakeWatcherRewardBatchRsp::default()
    }
}

/// Other items as given, then materials summed by ascending id.
fn merged(data: &ResourcePack, items: &[ItemCount]) -> Vec<ItemParam> {
    let param = |item_id, count| ItemParam { item_id, count, ..ItemParam::default() };
    let mut params = Vec::new();
    let mut materials: BTreeMap<u32, u32> = BTreeMap::new();
    for line in items {
        if data.item().materials.contains(line.item) {
            let count = materials.entry(line.item.0).or_default();
            *count = count.saturating_add(line.count);
        } else {
            params.push(param(line.item.0, line.count));
        }
    }

    for (item, count) in materials {
        params.push(param(item, count));
    }

    params
}

pub(crate) fn on_take_score_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ActivityTakeScoreRewardReq,
) -> ActivityTakeScoreRewardRsp {
    let activity = ActivityId(req.activity_id);
    let taken = take_score_reward(world, ctx.player, activity, req.reward_config_id);

    ActivityTakeScoreRewardRsp {
        activity_id: req.activity_id,
        reward_config_id: req.reward_config_id,
        retcode: taken.err().unwrap_or(Retcode::SUCC).0,
        ..ActivityTakeScoreRewardRsp::default()
    }
}

/// Answers every row taken so far, not only this claim.
pub(crate) fn on_take_all_score_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ActivityTakeAllScoreRewardReq,
) -> ActivityTakeAllScoreRewardRsp {
    let activity = ActivityId(req.activity_id);
    if let Err(retcode) = take_all_score_rewards(world, ctx.player, activity) {
        return ActivityTakeAllScoreRewardRsp {
            retcode: retcode.0,
            ..ActivityTakeAllScoreRewardRsp::default()
        };
    }

    let record = world
        .get::<Activities>(ctx.player)
        .and_then(|activities| activities.get(activity));
    let reward_config_list = record
        .map(|record| record.taken_score_rewards.clone())
        .unwrap_or_default();

    ActivityTakeAllScoreRewardRsp {
        reward_config_list,
        ..ActivityTakeAllScoreRewardRsp::default()
    }
}

/// Marks an activity's banner cleared, refusing a closed activity or a banner already cleared.
pub(crate) fn on_banner_clear(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ActivityBannerClearReq,
) -> ActivityBannerClearRsp {
    let retcode = match open_record(world, ctx.player, ActivityId(req.activity_id)) {
        None => Retcode::ACTIVITY_CLOSE,
        Some(record) if record.banner == BannerState::Cleared => {
            Retcode::ACTIVITY_BANNER_ALREADY_CLEARED
        }
        Some(record) => {
            record.banner = BannerState::Cleared;
            Retcode::SUCC
        }
    };

    ActivityBannerClearRsp {
        activity_id: req.activity_id,
        schedule_id: req.schedule_id,
        retcode: retcode.0,
        ..ActivityBannerClearRsp::default()
    }
}

/// Only an open activity's answer echoes the pick.
pub(crate) fn on_select_avatar_card(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ActivitySelectAvatarCardReq,
) -> ActivitySelectAvatarCardRsp {
    let activity = ActivityId(req.activity_id);
    if open_record(world, ctx.player, activity).is_none() {
        return ActivitySelectAvatarCardRsp {
            retcode: Retcode::ACTIVITY_CLOSE.0,
            ..ActivitySelectAvatarCardRsp::default()
        };
    }

    let retcode = select_avatar_card(world, ctx.player, activity, req.reward_id);

    ActivitySelectAvatarCardRsp {
        activity_id: req.activity_id,
        reward_id: req.reward_id,
        retcode: retcode.0,
        ..ActivitySelectAvatarCardRsp::default()
    }
}

/// The client played the opening animation.
pub(crate) fn on_play_open_anim(
    world: &mut World,
    ctx: &HandlerCtx,
    notify: ActivityPlayOpenAnimNotify,
) {
    if let Some(record) = open_record(world, ctx.player, ActivityId(notify.activity_id)) {
        record.open_anim = OpenAnim::Played;
    }
}

/// The client opened an activity page, or a part of it.
///
/// Sends nothing back: the client marks its own copy and only reads ours at the next login.
pub(crate) fn on_set_view_mark(world: &mut World, ctx: &HandlerCtx, req: SetActivityViewMarkReq) {
    let now = world.resource::<WallClock>().now();
    let Some(mut activities) = world.get_mut::<Activities>(ctx.player) else {
        return;
    };

    let schedule = ActivityScheduleId(req.schedule_id);
    let mut records = activities.records.values_mut();
    let record = records.find(|record| record.schedule_id == schedule && record.is_opening(now));
    let Some(record) = record else {
        return debug!("view mark of schedule {schedule:?}, which is not open");
    };

    if !record.add_view_mark(req.index, req.view_mark) {
        debug!("view mark index {} of {schedule:?} refused", req.index);
    }
}

fn open_record(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
) -> Option<&mut ActivityRecord> {
    let now = world.resource::<WallClock>().now();
    let activities = world.get_mut::<Activities>(player)?.into_inner();

    activities
        .records
        .get_mut(&activity)
        .filter(|record| record.is_opening(now))
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActivityUpdateWatcherNotify;
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::progress::score::{add_score, set_score_limit};
    use crate::record::ActivityPhase;
    use crate::testing::*;

    #[test]
    fn the_schedule_request_answers_the_notifys_list() {
        let mut harness = Harness::open(BANNER);

        let rsp: GetActivityScheduleRsp = harness.request(GetActivityScheduleReq::default().into());

        let now = harness.world.resource::<WallClock>().now();
        let listed = schedule_list(harness.world.resource::<ActivityCalendar>(), now);
        assert_eq!(rsp.retcode, 0);
        assert_eq!(rsp.activity_schedule_list, listed);
        assert_eq!(listed[0].activity_id, BANNER);
    }

    #[test]
    fn activity_info_lists_the_record_and_skips_unknown_ids() {
        let mut harness = Harness::open(BANNER);
        let req = GetActivityInfoReq {
            activity_id_list: vec![BANNER, 4242],
            ..GetActivityInfoReq::default()
        };

        let rsp: GetActivityInfoRsp = harness.request(req.into());

        let info = &rsp.activity_info_list[..];
        assert_eq!(info.len(), 1);
        assert_eq!((info[0].activity_id, info[0].activity_type), (BANNER, 2100));
        assert!(!info[0].is_starting && !info[0].is_finished);
        assert_eq!(info[0].watcher_info_list.len(), 3);
    }

    #[test]
    fn activity_info_leaves_out_a_settled_record() {
        let mut harness = Harness::open(BANNER);
        harness.apply_next(Vec::new());
        assert_eq!(harness.record(BANNER).phase, ActivityPhase::Settled);
        let req = GetActivityInfoReq {
            activity_id_list: vec![BANNER],
            ..GetActivityInfoReq::default()
        };

        let rsp: GetActivityInfoRsp = harness.request(req.into());

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert!(rsp.activity_info_list.is_empty());
    }

    #[test]
    fn activity_info_leaves_out_a_record_past_its_end_before_the_first_calendar() {
        let mut before = Harness::new();
        let end = UnixMillis(NOW.0 + 3_600_000);
        before.apply_next(vec![entry(1, BANNER, BEGIN, end)]);

        let mut harness = Harness::restored(&before.extract());
        harness
            .world
            .resource_mut::<WallClock>()
            .set(UnixMillis(end.0 + 1));

        let req = GetActivityInfoReq {
            activity_id_list: vec![BANNER],
            ..GetActivityInfoReq::default()
        };

        let rsp: GetActivityInfoRsp = harness.request(req.into());

        assert!(harness.record(BANNER).is_open());
        assert!(rsp.activity_info_list.is_empty());
    }

    #[test]
    fn a_batch_claim_takes_the_finished_watchers_and_merges_their_items() {
        let mut harness = Harness::open(BANNER);
        harness.progress(0);
        let req = ActivityTakeWatcherRewardBatchReq {
            activity_id: BANNER,
            watcher_id_list: vec![WATCHER, AUTO_WATCHER, MIXED_WATCHER],
            ..ActivityTakeWatcherRewardBatchReq::default()
        };

        let rsp: ActivityTakeWatcherRewardBatchRsp = harness.request(req.into());

        assert_eq!((rsp.retcode, rsp.activity_id), (Retcode::SUCC.0, BANNER));
        assert_eq!(rsp.watcher_id_list, [WATCHER, MIXED_WATCHER]);
        let items: Vec<(u32, u32)> = rsp.item_list.iter().map(|p| (p.item_id, p.count)).collect();
        assert_eq!(items, [(GEM.0, 13), (MARKET_QUEST_ITEM.0, 1)]);
        assert_eq!(harness.count(GEM), 13);
    }

    #[test]
    fn a_claim_and_a_batch_claim_send_no_watcher_notify() {
        let mut harness = Harness::open(BANNER);
        harness.progress(0);
        harness.sent();
        let watcher = ActivityTakeWatcherRewardReq {
            activity_id: BANNER,
            watcher_id: WATCHER,
            ..ActivityTakeWatcherRewardReq::default()
        };

        let batch = ActivityTakeWatcherRewardBatchReq {
            activity_id: BANNER,
            watcher_id_list: vec![MIXED_WATCHER],
            ..ActivityTakeWatcherRewardBatchReq::default()
        };

        let watcher: ActivityTakeWatcherRewardRsp = harness.request(watcher.into());
        let batch: ActivityTakeWatcherRewardBatchRsp = harness.request(batch.into());

        assert_eq!(
            (watcher.retcode, batch.retcode),
            (Retcode::SUCC.0, Retcode::SUCC.0)
        );
        assert_eq!(batch.watcher_id_list, [MIXED_WATCHER]);
        assert!(harness.sent_of::<ActivityUpdateWatcherNotify>().is_empty());
    }

    #[test]
    fn a_record_past_its_end_refuses_claims_before_the_first_calendar() {
        let mut before = Harness::new();
        let end = UnixMillis(NOW.0 + 3_600_000);
        before.apply_next(vec![entry(1, BANNER, BEGIN, end)]);
        before.progress(0);
        let held = before.record(BANNER);

        let mut harness = Harness::restored(&before.extract());
        let past_end = UnixMillis(end.0 + 1);
        harness.world.resource_mut::<WallClock>().set(past_end);

        let watcher = ActivityTakeWatcherRewardReq {
            activity_id: BANNER,
            watcher_id: WATCHER,
            ..ActivityTakeWatcherRewardReq::default()
        };

        let batch = ActivityTakeWatcherRewardBatchReq {
            activity_id: BANNER,
            watcher_id_list: vec![WATCHER],
            ..ActivityTakeWatcherRewardBatchReq::default()
        };

        let score = ActivityTakeScoreRewardReq {
            activity_id: BANNER,
            reward_config_id: SCORE_100,
            ..ActivityTakeScoreRewardReq::default()
        };

        let watcher: ActivityTakeWatcherRewardRsp = harness.request(watcher.into());
        let batch: ActivityTakeWatcherRewardBatchRsp = harness.request(batch.into());
        let score: ActivityTakeScoreRewardRsp = harness.request(score.into());

        let close = Retcode::ACTIVITY_CLOSE.0;
        let retcodes = (watcher.retcode, batch.retcode, score.retcode);
        assert_eq!(retcodes, (close, close, close));
        assert_eq!(harness.record(BANNER), held);
        assert_eq!(harness.count(GEM), 0);
    }

    #[test]
    fn a_batch_claim_of_a_closed_activity_or_no_watcher_fails() {
        let mut harness = Harness::open(BANNER);
        let closed = ActivityTakeWatcherRewardBatchReq {
            activity_id: OTHER,
            watcher_id_list: vec![OTHER_WATCHER],
            ..ActivityTakeWatcherRewardBatchReq::default()
        };

        let empty = ActivityTakeWatcherRewardBatchReq {
            activity_id: BANNER,
            ..ActivityTakeWatcherRewardBatchReq::default()
        };

        let closed: ActivityTakeWatcherRewardBatchRsp = harness.request(closed.into());
        let empty: ActivityTakeWatcherRewardBatchRsp = harness.request(empty.into());

        assert_eq!(closed.retcode, Retcode::ACTIVITY_CLOSE.0);
        assert_eq!(empty.retcode, Retcode::FAIL.0);
    }

    #[test]
    fn a_claim_of_a_closed_activity_leaves_its_ids_unset() {
        let mut harness = Harness::open(BANNER);
        let closed = ActivityTakeWatcherRewardReq {
            activity_id: OTHER,
            watcher_id: OTHER_WATCHER,
            ..ActivityTakeWatcherRewardReq::default()
        };

        let unfinished = ActivityTakeWatcherRewardReq {
            activity_id: BANNER,
            watcher_id: WATCHER,
            ..ActivityTakeWatcherRewardReq::default()
        };

        let batch = ActivityTakeWatcherRewardBatchReq {
            activity_id: OTHER,
            watcher_id_list: vec![OTHER_WATCHER],
            ..ActivityTakeWatcherRewardBatchReq::default()
        };

        let closed: ActivityTakeWatcherRewardRsp = harness.request(closed.into());
        let unfinished: ActivityTakeWatcherRewardRsp = harness.request(unfinished.into());
        let batch: ActivityTakeWatcherRewardBatchRsp = harness.request(batch.into());

        let close = Retcode::ACTIVITY_CLOSE.0;
        let not_finished = Retcode::ACTIVITY_WATCHER_REWARD_NOT_FINISHED.0;
        let ids =
            |rsp: &ActivityTakeWatcherRewardRsp| (rsp.retcode, rsp.activity_id, rsp.watcher_id);
        assert_eq!(ids(&closed), (close, 0, 0));
        assert_eq!(ids(&unfinished), (not_finished, BANNER, WATCHER));
        assert_eq!((batch.retcode, batch.activity_id), (close, OTHER));
    }

    #[test]
    fn a_banner_clears_once() {
        let mut harness = Harness::open(BANNER);
        let req = ActivityBannerClearReq {
            activity_id: BANNER,
            ..ActivityBannerClearReq::default()
        };

        let ctx = harness.ctx();
        let first = on_banner_clear(&mut harness.world, &ctx, req.clone());
        let ctx = harness.ctx();
        let second = on_banner_clear(&mut harness.world, &ctx, req);

        assert_eq!(first.retcode, Retcode::SUCC.0);
        assert_eq!(second.retcode, Retcode::ACTIVITY_BANNER_ALREADY_CLEARED.0);
    }

    #[test]
    fn the_open_animation_counts_as_played_once_the_client_says_so() {
        let mut harness = Harness::open(BANNER);
        let notify = ActivityPlayOpenAnimNotify {
            activity_id: BANNER,
            ..ActivityPlayOpenAnimNotify::default()
        };

        let ctx = harness.ctx();
        on_play_open_anim(&mut harness.world, &ctx, notify);

        assert_eq!(harness.record(BANNER).open_anim, OpenAnim::Played);
    }

    #[test]
    fn the_played_opening_and_the_cleared_banner_ride_the_activity_info() {
        let mut harness = Harness::open(BANNER);
        let req = GetActivityInfoReq {
            activity_id_list: vec![BANNER],
            ..GetActivityInfoReq::default()
        };

        let played = ActivityPlayOpenAnimNotify {
            activity_id: BANNER,
            ..ActivityPlayOpenAnimNotify::default()
        };

        let cleared = ActivityBannerClearReq {
            activity_id: BANNER,
            ..ActivityBannerClearReq::default()
        };

        let before: GetActivityInfoRsp = harness.request(req.clone().into());
        let ctx = harness.ctx();
        on_play_open_anim(&mut harness.world, &ctx, played);
        on_banner_clear(&mut harness.world, &ctx, cleared);
        let after: GetActivityInfoRsp = harness.request(req.into());

        let flags = |rsp: &GetActivityInfoRsp| {
            let info = &rsp.activity_info_list[0];
            (info.is_play_open_anim, info.is_banner_cleared)
        };

        assert_eq!(flags(&before), (false, false));
        assert_eq!(flags(&after), (true, true));
    }

    fn view_mark(schedule_id: u32, index: u32, view_mark: u64) -> SetActivityViewMarkReq {
        SetActivityViewMarkReq {
            schedule_id,
            index,
            view_mark,
            ..SetActivityViewMarkReq::default()
        }
    }

    #[test]
    fn viewed_pages_ride_the_activity_info_after_a_relog() {
        let mut harness = Harness::open(BANNER);
        harness.deliver(view_mark(1, 1, 4).into());
        harness.deliver(view_mark(1, 1, 1).into());

        let mut harness = Harness::restored(&harness.extract());
        harness.apply_next(vec![month(1, BANNER)]);
        let req = GetActivityInfoReq {
            activity_id_list: vec![BANNER],
            ..GetActivityInfoReq::default()
        };

        let rsp: GetActivityInfoRsp = harness.request(req.into());

        assert_eq!(rsp.activity_info_list[0].view_mark_list, [0, 5]);
    }

    #[test]
    fn a_view_mark_of_a_schedule_not_open_or_a_forged_index_is_dropped() {
        let mut harness = Harness::open(BANNER);

        harness.deliver(view_mark(9, 0, 1).into());
        harness.deliver(view_mark(1, u32::MAX, 1).into());

        assert!(harness.record(BANNER).view_marks.is_empty());
    }

    #[test]
    fn take_all_answers_every_taken_row_in_claim_order_and_pays_the_reached_ones() {
        let mut harness = Harness::open(BANNER);
        let (world, player) = (&mut harness.world, harness.player);
        set_score_limit(world, player, ActivityId(BANNER), SCORE_LIMIT_300);
        add_score(world, player, ActivityId(BANNER), 250);
        take_score_reward(world, player, ActivityId(BANNER), SCORE_200).unwrap();

        let req = ActivityTakeAllScoreRewardReq {
            activity_id: BANNER,
            ..ActivityTakeAllScoreRewardReq::default()
        };

        let rsp: ActivityTakeAllScoreRewardRsp = harness.request(req.into());

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(rsp.reward_config_list, [SCORE_200, SCORE_100]);
        assert_eq!(harness.count(GEM), 15);
    }

    #[test]
    fn take_all_with_nothing_reached_answers_the_earlier_rows_and_pays_nothing() {
        let mut harness = Harness::open(BANNER);
        let (world, player) = (&mut harness.world, harness.player);
        set_score_limit(world, player, ActivityId(BANNER), SCORE_LIMIT_300);
        add_score(world, player, ActivityId(BANNER), 150);
        take_score_reward(world, player, ActivityId(BANNER), SCORE_100).unwrap();

        let gems = harness.count(GEM);
        let req = ActivityTakeAllScoreRewardReq {
            activity_id: BANNER,
            ..ActivityTakeAllScoreRewardReq::default()
        };

        let rsp: ActivityTakeAllScoreRewardRsp = harness.request(req.into());

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(rsp.reward_config_list, [SCORE_100]);
        assert_eq!(harness.count(GEM), gems);
    }

    #[test]
    fn take_all_refuses_a_closed_activity_and_fails_one_without_score_rows() {
        let mut harness = Harness::open(OTHER);
        let closed = ActivityTakeAllScoreRewardReq {
            activity_id: BANNER,
            ..ActivityTakeAllScoreRewardReq::default()
        };

        let rowless = ActivityTakeAllScoreRewardReq {
            activity_id: OTHER,
            ..ActivityTakeAllScoreRewardReq::default()
        };

        let closed: ActivityTakeAllScoreRewardRsp = harness.request(closed.into());
        let rowless: ActivityTakeAllScoreRewardRsp = harness.request(rowless.into());

        assert_eq!(closed.retcode, Retcode::ACTIVITY_CLOSE.0);
        assert_eq!(rowless.retcode, Retcode::FAIL.0);
    }
}
