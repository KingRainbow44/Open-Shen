//! Sign-in and op activity schedules from the pack; no sign-in or bonus record is kept.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    BonusActivityInfoReq, BonusActivityInfoRsp, BonusOpActivityInfo, GetBonusActivityRewardReq,
    GetBonusActivityRewardRsp, GetSignInRewardReq, GetSignInRewardRsp, ItemParam,
    OpActivityDataNotify, OpActivityInfo, OpActivityStateNotify, OpActivityTagBriefInfo,
    SignInData, SignInInfo, SignInInfoReq, SignInInfoRsp, op_activity_info,
};
use open_shen_resources::{
    ActivityScheduleRow, OpActivityTables, SignInCondType, SignInDayRow, SignInScheduleRow,
    TypeName,
};
use open_shen_types::{Retcode, UnixMillis};

use crate::info::secs;
use crate::send_to;

/// Official `OpActivityTagBriefInfo.op_activity_type` of a sign-in; 2 is a bonus activity.
const SIGN_IN_TAG: u32 = 1;

/// The game's burst ranks; a test pins them to its table.
pub(crate) const RANK_SIGN_IN: LoginRank = LoginRank(2700);
pub(crate) const RANK_OP_ACTIVITY: LoginRank = LoginRank(4900);

pub(crate) fn register(r: &mut Registrar) {
    r.on_request(on_sign_in_info);
    r.on_request(on_get_sign_in_reward);
    r.on_request(on_bonus_activity_info);
    r.on_request(on_get_bonus_activity_reward);
    r.login_notify(RANK_SIGN_IN, notify_sign_in_tags);
    r.login_notify(RANK_OP_ACTIVITY, notify_op_activities);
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

/// Official `PlayerOpActivityComp::notifyAllData`.
fn notify_op_activities(world: &mut World, player: Entity) {
    let now = world.resource::<WallClock>().now();
    let data = world.resource::<GameData>().0.clone();
    let notify = OpActivityDataNotify {
        op_activity_info_list: op_activity_infos(&data.activity().op, now),
        ..OpActivityDataNotify::default()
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
fn on_get_sign_in_reward(
    _: &mut World,
    _: &HandlerCtx,
    _: GetSignInRewardReq,
) -> GetSignInRewardRsp {
    GetSignInRewardRsp {
        retcode: Retcode::OP_ACTIVITY_NOT_OPEN.0,
        ..GetSignInRewardRsp::default()
    }
}

fn on_bonus_activity_info(
    _: &mut World,
    _: &HandlerCtx,
    _: BonusActivityInfoReq,
) -> BonusActivityInfoRsp {
    BonusActivityInfoRsp::default()
}

fn on_get_bonus_activity_reward(
    _: &mut World,
    _: &HandlerCtx,
    _: GetBonusActivityRewardReq,
) -> GetBonusActivityRewardRsp {
    GetBonusActivityRewardRsp {
        retcode: Retcode::OP_ACTIVITY_NOT_OPEN.0,
        ..GetBonusActivityRewardRsp::default()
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

/// Official `fillOpActivityInfoList` with no bonus spent.
pub(crate) fn op_activity_infos(tables: &OpActivityTables, now: UnixMillis) -> Vec<OpActivityInfo> {
    let schedules = tables.op_activity_schedules.iter();
    let open = schedules.filter(|row| is_open(row.begin_time, row.end_time, now));
    open.filter_map(|row| op_activity_info(tables, row))
        .collect()
}

fn op_activity_info(
    tables: &OpActivityTables,
    row: &ActivityScheduleRow,
) -> Option<OpActivityInfo> {
    let activity = tables.op_activities.get(row.activity_id)?;
    let bonus = BonusOpActivityInfo {
        left_bonus_count: activity.bonus_value,
        ..BonusOpActivityInfo::default()
    };
    Some(OpActivityInfo {
        activity_id: row.activity_id,
        schedule_id: row.schedule_id,
        begin_time: secs(row.begin_time),
        end_time: secs(row.end_time),
        detail: Some(op_activity_info::Detail::BonusInfo(bonus)),
        ..OpActivityInfo::default()
    })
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

/// Official `findActive*Schedules`: open from the begin up to, not at, the end.
fn is_open(begin: UnixMillis, end: UnixMillis, now: UnixMillis) -> bool {
    begin <= now && now < end
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{
        MultiTable, OpActivityRow, SignInCond, SignInCondRow, SignInDayRow, Table,
    };
    use open_shen_types::{ItemCount, ItemId};

    use super::*;
    use crate::testing::*;

    const HOUR_MS: u64 = 3_600_000;

    fn sign_in(schedule_id: u32, config_id: u32, begin: u64, end: u64) -> SignInScheduleRow {
        SignInScheduleRow {
            schedule_id,
            config_id,
            begin_time: UnixMillis(begin),
            end_time: UnixMillis(end),
        }
    }

    fn op(schedule_id: u32, activity_id: u32, begin: u64, end: u64) -> ActivityScheduleRow {
        ActivityScheduleRow {
            schedule_id,
            activity_id,
            begin_time: UnixMillis(begin),
            end_time: UnixMillis(end),
        }
    }

    fn level_cond(config_id: u32, level: u32) -> SignInCondRow {
        let cond = SignInCond {
            kind: TypeName::Known(SignInCondType::PlayerLevel),
            param_list: vec![level, 0],
        };
        SignInCondRow {
            config_id,
            cond_list: vec![cond],
        }
    }

    fn day(config_id: u32, day_count: u32, item: u32) -> SignInDayRow {
        let reward = ItemCount {
            item: ItemId(item),
            count: day_count * 5,
        };
        SignInDayRow {
            config_id,
            day_count,
            reward_item_list: vec![reward],
        }
    }

    /// 1001 needs level 10, 1002 level 40; 1003 has a 3.4 type 7.2 never uses, 1004 no params.
    fn tables(sign_ins: Vec<SignInScheduleRow>, ops: Vec<ActivityScheduleRow>) -> OpActivityTables {
        let unknown = SignInCond {
            kind: TypeName::Unknown("SIGN_IN_COND_AVATAR_NUM".into()),
            param_list: vec![4],
        };
        let conds = vec![
            level_cond(1001, 10),
            level_cond(1002, 40),
            SignInCondRow {
                config_id: 1003,
                cond_list: vec![unknown],
            },
            SignInCondRow {
                config_id: 1004,
                cond_list: vec![SignInCond {
                    kind: TypeName::Known(SignInCondType::PlayerLevel),
                    param_list: Vec::new(),
                }],
            },
        ];
        let days = vec![
            day(1001, 2, 104_012),
            day(1001, 1, 104_002),
            day(1002, 1, 223),
        ];
        let activity = |op_activity_id| OpActivityRow {
            op_activity_id,
            bonus_value: 3,
        };

        OpActivityTables {
            sign_in_schedules: Table::from_rows("sign-ins", sign_ins).unwrap(),
            op_activity_schedules: Table::from_rows("ops", ops).unwrap(),
            sign_in_conds: Table::from_rows("conds", conds).unwrap(),
            sign_in_days: MultiTable::from_rows("days", days),
            op_activities: Table::from_rows("activities", vec![activity(201), activity(202)])
                .unwrap(),
        }
    }

    #[test]
    fn a_sign_in_tag_names_each_open_schedule_whose_conds_hold() {
        let rows = vec![
            sign_in(1, 1001, BEGIN.0, BEGIN.0 + DAY_MS),
            sign_in(2, 1002, BEGIN.0, BEGIN.0 + DAY_MS),
            sign_in(3, 1003, BEGIN.0, BEGIN.0 + DAY_MS),
            sign_in(4, 1001, NOW.0 + HOUR_MS, NOW.0 + DAY_MS),
        ];
        let tables = tables(rows, Vec::new());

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
        let tables = tables(rows, Vec::new());

        let tags = sign_in_tags(&tables, 60, NOW);
        let infos = sign_in_infos(&tables, 60, NOW);

        assert!(tags.is_empty());
        assert!(infos.is_empty());
    }

    #[test]
    fn a_window_opens_at_its_begin_and_closes_at_its_end() {
        let tables = tables(vec![sign_in(1, 1001, NOW.0, NOW.0 + HOUR_MS)], Vec::new());

        let at_begin = sign_in_tags(&tables, 30, NOW);
        let before_end = sign_in_tags(&tables, 30, UnixMillis(NOW.0 + HOUR_MS - 1));
        let at_end = sign_in_tags(&tables, 30, UnixMillis(NOW.0 + HOUR_MS));

        assert_eq!((at_begin.len(), before_end.len(), at_end.len()), (1, 1, 0));
    }

    #[test]
    fn an_open_sign_in_lists_its_window_and_each_day_reward_in_day_order() {
        let (begin, end) = (BEGIN.0, BEGIN.0 + 7 * DAY_MS);
        let tables = tables(vec![sign_in(1_001_001, 1001, begin, end)], Vec::new());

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
        let tables = tables(rows, Vec::new());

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
        let tables = tables(rows, Vec::new());

        let infos = sign_in_infos(&tables, 1, NOW);
        let after_all = sign_in_infos(&tables, 1, UnixMillis(NOW.0 + DAY_MS));

        let ids: Vec<u32> = infos.iter().map(|info| info.schedule_id).collect();
        assert_eq!(ids, [2, 3]);
        assert!(infos.iter().all(|info| !info.is_cond_satisfied));
        assert!(after_all.is_empty());
    }

    #[test]
    fn an_open_op_activity_lists_its_window_and_a_full_bonus_count() {
        let (begin, end) = (BEGIN.0, BEGIN.0 + DAY_MS);
        let rows = vec![
            op(201_001, 201, begin, end),
            op(202_001, 202, NOW.0 + 1, end),
        ];
        let tables = tables(Vec::new(), rows);

        let infos = op_activity_infos(&tables, NOW);

        let bonus = BonusOpActivityInfo {
            left_bonus_count: 3,
            ..BonusOpActivityInfo::default()
        };
        let info = OpActivityInfo {
            activity_id: 201,
            schedule_id: 201_001,
            begin_time: secs(UnixMillis(begin)),
            end_time: secs(UnixMillis(end)),
            detail: Some(op_activity_info::Detail::BonusInfo(bonus)),
            ..OpActivityInfo::default()
        };
        assert_eq!(infos, [info]);
    }

    #[test]
    fn sign_in_info_answers_an_empty_list() {
        let mut harness = Harness::new();

        let ctx = harness.ctx();
        let rsp = on_sign_in_info(&mut harness.world, &ctx, SignInInfoReq::default());

        assert!(rsp.sign_in_info_list.is_empty());
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
    }

    #[test]
    fn bonus_activity_info_answers_an_empty_list() {
        let mut harness = Harness::new();

        let ctx = harness.ctx();
        let rsp = on_bonus_activity_info(&mut harness.world, &ctx, BonusActivityInfoReq::default());

        assert!(rsp.bonus_activity_info_list.is_empty());
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
    }

    #[test]
    fn sign_in_and_bonus_rewards_answer_not_open() {
        let mut harness = Harness::new();
        let ctx = harness.ctx();

        let sign_in =
            on_get_sign_in_reward(&mut harness.world, &ctx, GetSignInRewardReq::default());
        let bonus = on_get_bonus_activity_reward(
            &mut harness.world,
            &ctx,
            GetBonusActivityRewardReq::default(),
        );

        assert_eq!(sign_in.retcode, Retcode::OP_ACTIVITY_NOT_OPEN.0);
        assert_eq!(bonus.retcode, Retcode::OP_ACTIVITY_NOT_OPEN.0);
    }

    #[test]
    fn the_burst_ranks_match_the_game_table() {
        let burst = include_str!("../../../src/open-shen-game/src/login/burst.rs");

        for (name, rank) in [("SIGN_IN", RANK_SIGN_IN), ("OP_ACTIVITY", RANK_OP_ACTIVITY)] {
            let line = format!("pub const RANK_{name}: LoginRank = LoginRank({});", rank.0);
            assert!(burst.contains(&line), "{line}");
        }
    }
}
