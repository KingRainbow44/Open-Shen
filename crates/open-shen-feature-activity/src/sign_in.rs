//! Sign-in schedules from the pack; no sign-in record is kept.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    GetSignInRewardReq, GetSignInRewardRsp, ItemParam, OpActivityStateNotify,
    OpActivityTagBriefInfo, SignInData, SignInInfo, SignInInfoReq, SignInInfoRsp,
};
use open_shen_resources::{
    OpActivityTables, SignInCondType, SignInDayRow, SignInScheduleRow, TypeName,
};
use open_shen_types::{Retcode, UnixMillis};

use crate::info::secs;
use crate::op::is_open;
use crate::send_to;

/// Official `OpActivityTagBriefInfo.op_activity_type` of a sign-in; 2 is a bonus activity.
const SIGN_IN_TAG: u32 = 1;

/// The game's burst rank; a test pins it to its table.
pub(crate) const RANK_SIGN_IN: LoginRank = LoginRank(2700);

pub(crate) fn register(r: &mut Registrar) {
    r.on_request(on_sign_in_info);
    r.on_request(on_get_sign_in_reward);
    r.login_notify(RANK_SIGN_IN, notify_sign_in_tags);
}

/// Official `notifyAllOpActivityTagBriefInfo`, sent even when nothing is open.
fn notify_sign_in_tags(world: &mut World, player: Entity) {
    let level = world.get::<PlayerLevel>(player).map_or(0, |level| level.0);
    let now = world.resource::<WallClock>().now();
    let data = world.resource::<GameData>().0.clone();

    let notify = OpActivityStateNotify {
        opened_op_activity_info_list: sign_in_tags(&data.activity().op, level, now),
        ..OpActivityStateNotify::default()
    };
    send_to(world, player, notify);
}

fn on_sign_in_info(world: &mut World, ctx: &HandlerCtx, _: SignInInfoReq) -> SignInInfoRsp {
    let level = world
        .get::<PlayerLevel>(ctx.player)
        .map_or(0, |level| level.0);
    let now = world.resource::<WallClock>().now();
    let data = world.resource::<GameData>().0.clone();
    SignInInfoRsp {
        sign_in_info_list: sign_in_infos(&data.activity().op, level, now),
        ..SignInInfoRsp::default()
    }
}

/// No sign-in record is kept, so no day can be claimed.
pub(crate) fn on_get_sign_in_reward(
    _: &mut World,
    _: &HandlerCtx,
    _: GetSignInRewardReq,
) -> GetSignInRewardRsp {
    GetSignInRewardRsp {
        retcode: Retcode::OP_ACTIVITY_NOT_OPEN.0,
        ..GetSignInRewardRsp::default()
    }
}

/// Official `getOpActivityTagBriefInfoVec`'s sign-in tags: each open schedule whose conds hold.
pub(crate) fn sign_in_tags(
    tables: &OpActivityTables,
    level: u32,
    now: UnixMillis,
) -> Vec<OpActivityTagBriefInfo> {
    let open = tables
        .sign_in_schedules
        .iter()
        .filter(|row| sign_in_open(row, now));
    let held = open.filter(|row| conds_hold(tables, row.config_id, level));
    held.map(|row| OpActivityTagBriefInfo {
        config_id: row.config_id,
        op_activity_type: SIGN_IN_TAG,
        ..OpActivityTagBriefInfo::default()
    })
    .collect()
}

/// Official `getCurOrNextSignInInfo`: the open schedules, else those open at the next change.
pub(crate) fn sign_in_infos(
    tables: &OpActivityTables,
    level: u32,
    now: UnixMillis,
) -> Vec<SignInInfo> {
    let schedules = &tables.sign_in_schedules;
    let open: Vec<&SignInScheduleRow> = schedules
        .iter()
        .filter(|row| sign_in_open(row, now))
        .collect();
    if !open.is_empty() {
        let held = open
            .into_iter()
            .filter(|row| conds_hold(tables, row.config_id, level));
        let held = held.map(|row| SignInInfo {
            is_cond_satisfied: true,
            ..sign_in_info(tables, row)
        });
        return held.collect();
    }

    let changes = schedules
        .iter()
        .flat_map(|row| [row.begin_time, row.end_time]);
    let Some(next) = changes.filter(|&at| at > now).min() else {
        return Vec::new();
    };
    let opening = schedules.iter().filter(|row| sign_in_open(row, next));

    opening.map(|row| sign_in_info(tables, row)).collect()
}

/// Official `findSignIdRewardItemConfig` for each day; the record fields stay empty.
fn sign_in_info(tables: &OpActivityTables, row: &SignInScheduleRow) -> SignInInfo {
    let mut days: Vec<&SignInDayRow> = tables.sign_in_days.get(row.config_id).iter().collect();
    days.sort_by_key(|day| day.day_count);
    SignInInfo {
        schedule_id: row.schedule_id,
        config_id: row.config_id,
        begin_time: secs(row.begin_time),
        end_time: secs(row.end_time),
        signin_data_list: days.into_iter().map(sign_in_data).collect(),
        ..SignInInfo::default()
    }
}

fn sign_in_data(day: &SignInDayRow) -> SignInData {
    let rewards = day.reward_item_list.iter().map(|reward| ItemParam {
        item_id: reward.item.0,
        count: reward.count,
        ..ItemParam::default()
    });
    SignInData {
        day_count: day.day_count,
        reward_item_list: rewards.collect(),
        ..SignInData::default()
    }
}

/// Official `isOpenCondSatisfied` for the player level; no params or a 3.4 type 7.2 lacks fails.
fn conds_hold(tables: &OpActivityTables, config_id: u32, level: u32) -> bool {
    let Some(row) = tables.sign_in_conds.get(config_id) else {
        return false;
    };

    row.cond_list.iter().all(|cond| {
        let Some(&param) = cond.param_list.first() else {
            return false;
        };
        match cond.kind {
            TypeName::Known(SignInCondType::PlayerLevel) => param <= level,
            TypeName::Unknown(_) => false,
        }
    })
}

fn sign_in_open(row: &SignInScheduleRow, now: UnixMillis) -> bool {
    is_open(row.begin_time, row.end_time, now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    const HOUR_MS: u64 = 3_600_000;

    #[test]
    fn a_sign_in_tag_names_each_open_schedule_whose_conds_hold() {
        let rows = vec![
            sign_in(1, 1001, BEGIN.0, BEGIN.0 + DAY_MS),
            sign_in(2, 1002, BEGIN.0, BEGIN.0 + DAY_MS),
            sign_in(3, 1003, BEGIN.0, BEGIN.0 + DAY_MS),
            sign_in(4, 1001, NOW.0 + HOUR_MS, NOW.0 + DAY_MS),
        ];
        let tables = op_tables(rows, Vec::new());

        let tags = sign_in_tags(&tables, 30, NOW);

        let tag = OpActivityTagBriefInfo {
            config_id: 1001,
            op_activity_type: SIGN_IN_TAG,
            has_reward: false,
            ..OpActivityTagBriefInfo::default()
        };
        assert_eq!(tags, [tag]);
        assert!(sign_in_tags(&tables, 9, NOW).is_empty());
    }

    #[test]
    fn a_level_cond_without_params_is_unmet() {
        let rows = vec![sign_in(1, 1004, BEGIN.0, BEGIN.0 + DAY_MS)];
        let tables = op_tables(rows, Vec::new());

        let tags = sign_in_tags(&tables, 60, NOW);
        let infos = sign_in_infos(&tables, 60, NOW);

        assert!(tags.is_empty());
        assert!(infos.is_empty());
    }

    #[test]
    fn a_window_opens_at_its_begin_and_closes_at_its_end() {
        let tables = op_tables(vec![sign_in(1, 1001, NOW.0, NOW.0 + HOUR_MS)], Vec::new());

        let at_begin = sign_in_tags(&tables, 30, NOW);
        let before_end = sign_in_tags(&tables, 30, UnixMillis(NOW.0 + HOUR_MS - 1));
        let at_end = sign_in_tags(&tables, 30, UnixMillis(NOW.0 + HOUR_MS));

        assert_eq!((at_begin.len(), before_end.len(), at_end.len()), (1, 1, 0));
    }

    #[test]
    fn an_open_sign_in_lists_its_window_and_each_day_reward_in_day_order() {
        let (begin, end) = (BEGIN.0, BEGIN.0 + 7 * DAY_MS);
        let tables = op_tables(vec![sign_in(1_001_001, 1001, begin, end)], Vec::new());

        let infos = sign_in_infos(&tables, 30, NOW);

        let data = |day_count, item_id| SignInData {
            day_count,
            reward_item_list: vec![ItemParam {
                item_id,
                count: day_count * 5,
                ..ItemParam::default()
            }],
            ..SignInData::default()
        };
        let info = SignInInfo {
            schedule_id: 1_001_001,
            config_id: 1001,
            begin_time: secs(UnixMillis(begin)),
            end_time: secs(UnixMillis(end)),
            signin_data_list: vec![data(1, 104_002), data(2, 104_012)],
            is_cond_satisfied: true,
            ..SignInInfo::default()
        };
        assert_eq!(infos, [info]);
    }

    #[test]
    fn with_a_sign_in_open_only_the_open_ones_whose_conds_hold_are_listed() {
        let rows = vec![
            sign_in(1, 1001, BEGIN.0, BEGIN.0 + DAY_MS),
            sign_in(2, 1002, BEGIN.0, BEGIN.0 + DAY_MS),
            sign_in(3, 1001, NOW.0 + HOUR_MS, NOW.0 + DAY_MS),
        ];
        let tables = op_tables(rows, Vec::new());

        let infos = sign_in_infos(&tables, 30, NOW);
        let too_low = sign_in_infos(&tables, 9, NOW);

        let ids: Vec<u32> = infos.iter().map(|info| info.schedule_id).collect();
        assert_eq!(ids, [1]);
        assert!(too_low.is_empty());
    }

    #[test]
    fn with_none_open_the_schedules_open_at_the_next_change_are_listed_whatever_their_conds() {
        let rows = vec![
            sign_in(1, 1001, BEGIN.0, NOW.0),
            sign_in(2, 1002, NOW.0 + HOUR_MS, NOW.0 + DAY_MS),
            sign_in(3, 1001, NOW.0 + HOUR_MS, NOW.0 + 2 * HOUR_MS),
            sign_in(4, 1001, NOW.0 + 2 * HOUR_MS, NOW.0 + DAY_MS),
        ];
        let tables = op_tables(rows, Vec::new());

        let infos = sign_in_infos(&tables, 1, NOW);
        let after_all = sign_in_infos(&tables, 1, UnixMillis(NOW.0 + DAY_MS));

        let ids: Vec<u32> = infos.iter().map(|info| info.schedule_id).collect();
        assert_eq!(ids, [2, 3]);
        assert!(infos.iter().all(|info| !info.is_cond_satisfied));
        assert!(after_all.is_empty());
    }

    #[test]
    fn sign_in_info_answers_an_empty_list() {
        let mut harness = Harness::new();

        let ctx = harness.ctx();
        let rsp = on_sign_in_info(&mut harness.world, &ctx, SignInInfoReq::default());

        assert!(rsp.sign_in_info_list.is_empty());
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
    }
}
