//! The base activity requests and the login burst.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    ActivityBannerClearReq, ActivityBannerClearRsp, ActivityPlayOpenAnimNotify,
    ActivityScheduleInfoNotify, ActivitySelectAvatarCardReq, ActivitySelectAvatarCardRsp,
    ActivityTakeScoreRewardReq, ActivityTakeScoreRewardRsp, ActivityTakeWatcherRewardReq,
    ActivityTakeWatcherRewardRsp, GetActivityInfoReq, GetActivityInfoRsp,
};
use open_shen_types::Retcode;

use crate::calendar::ActivityCalendar;
use crate::ids::ActivityId;
use crate::info::{activity_info, schedule_list};
use crate::record::{Activities, ActivityRecord, BannerState, OpenAnim};
use crate::score::take_score_reward;
use crate::send_to;
use crate::watcher::take_watcher_reward;

/// Rank 2300 of the login burst: every entry that has not ended.
pub(crate) fn notify_schedule(world: &mut World, player: Entity) {
    let now = world.resource::<WallClock>().now();
    let activity_schedule_list = schedule_list(world.resource::<ActivityCalendar>(), now);
    let notify = ActivityScheduleInfoNotify {
        activity_schedule_list,
        ..ActivityScheduleInfoNotify::default()
    };
    send_to(world, player, notify);
}

/// Ids the player holds no record of are skipped.
pub(crate) fn on_get_activity_info(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GetActivityInfoReq,
) -> GetActivityInfoRsp {
    let ids = req.activity_id_list.into_iter().map(ActivityId);
    let activity_info_list = ids
        .filter_map(|activity| activity_info(world, ctx.player, activity))
        .collect();

    GetActivityInfoRsp {
        activity_info_list,
        ..GetActivityInfoRsp::default()
    }
}

pub(crate) fn on_take_watcher_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ActivityTakeWatcherRewardReq,
) -> ActivityTakeWatcherRewardRsp {
    let activity = ActivityId(req.activity_id);
    let taken = take_watcher_reward(world, ctx.player, activity, req.watcher_id);

    ActivityTakeWatcherRewardRsp {
        activity_id: req.activity_id,
        watcher_id: req.watcher_id,
        retcode: taken.err().unwrap_or(Retcode::SUCC).0,
        ..ActivityTakeWatcherRewardRsp::default()
    }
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

/// Official `setBannerCleared`.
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

/// Stores the choice; the reward it picks is a kind's to grant.
pub(crate) fn on_select_avatar_card(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ActivitySelectAvatarCardReq,
) -> ActivitySelectAvatarCardRsp {
    let retcode = match open_record(world, ctx.player, ActivityId(req.activity_id)) {
        None => Retcode::ACTIVITY_CLOSE,
        Some(record) => {
            record.selected_avatar_reward = Some(req.reward_id);
            Retcode::SUCC
        }
    };

    ActivitySelectAvatarCardRsp {
        activity_id: req.activity_id,
        reward_id: req.reward_id,
        retcode: retcode.0,
        ..ActivitySelectAvatarCardRsp::default()
    }
}

/// Official `onActivityPlayOpenAnimNotify`: the client played the opening animation.
pub(crate) fn on_play_open_anim(
    world: &mut World,
    ctx: &HandlerCtx,
    notify: ActivityPlayOpenAnimNotify,
) {
    if let Some(record) = open_record(world, ctx.player, ActivityId(notify.activity_id)) {
        record.open_anim = OpenAnim::Played;
    }
}

fn open_record(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
) -> Option<&mut ActivityRecord> {
    let activities = world.get_mut::<Activities>(player)?.into_inner();
    activities
        .records
        .get_mut(&activity)
        .filter(|record| record.is_open())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    #[test]
    fn activity_info_lists_the_record_and_skips_unknown_ids() {
        let mut harness = Harness::open(BANNER);
        let req = GetActivityInfoReq {
            activity_id_list: vec![BANNER, 4242],
            ..GetActivityInfoReq::default()
        };

        let ctx = harness.ctx();
        let rsp = on_get_activity_info(&mut harness.world, &ctx, req);

        let info = &rsp.activity_info_list[..];
        assert_eq!(info.len(), 1);
        assert_eq!((info[0].activity_id, info[0].activity_type), (BANNER, 2100));
        assert!(!info[0].is_starting && !info[0].is_finished);
        assert_eq!(info[0].watcher_info_list.len(), 2);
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
}
