//! Op activity schedules from the pack; no bonus record is kept.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, boundaries_crossed};
use open_shen_proto::game::{
    BonusActivityInfoReq, BonusActivityInfoRsp, BonusOpActivityInfo, GetBonusActivityRewardReq,
    GetBonusActivityRewardRsp, OpActivityDataNotify, OpActivityInfo, op_activity_info,
};
use open_shen_resources::{ActivityScheduleRow, OpActivityTables};
use open_shen_types::{Retcode, UnixMillis};

use crate::info::secs;
use crate::send_to;

/// The game's burst rank; a test pins it to its table.
pub(crate) const RANK_OP_ACTIVITY: LoginRank = LoginRank(4900);

pub(crate) fn register(r: &mut Registrar) {
    r.on_request(on_bonus_activity_info);
    r.on_request(on_get_bonus_activity_reward);
    r.login_notify(RANK_OP_ACTIVITY, notify_op_activities);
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

/// Official `findActive*Schedules`: open from the begin up to, not at, the end.
pub(crate) fn is_open(begin: UnixMillis, end: UnixMillis, now: UnixMillis) -> bool {
    begin <= now && now < end
}

/// Official `isSameDay` over the region's reset, either way round.
pub(crate) fn same_day(first: UnixMillis, second: UnixMillis, rules: DailyRules) -> bool {
    boundaries_crossed(first, second, rules) == 0 && boundaries_crossed(second, first, rules) == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sign_in::RANK_SIGN_IN;
    use crate::testing::*;

    #[test]
    fn an_open_op_activity_lists_its_window_and_a_full_bonus_count() {
        let (begin, end) = (BEGIN.0, BEGIN.0 + DAY_MS);
        let rows = vec![
            op(201_001, 201, begin, end),
            op(202_001, 202, NOW.0 + 1, end),
        ];
        let tables = op_tables(Vec::new(), rows);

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
    fn bonus_activity_info_answers_an_empty_list() {
        let mut harness = Harness::new();

        let ctx = harness.ctx();
        let rsp = on_bonus_activity_info(&mut harness.world, &ctx, BonusActivityInfoReq::default());

        assert!(rsp.bonus_activity_info_list.is_empty());
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
    }

    #[test]
    fn bonus_rewards_answer_not_open() {
        let mut harness = Harness::new();

        let ctx = harness.ctx();
        let req = GetBonusActivityRewardReq::default();
        let bonus = on_get_bonus_activity_reward(&mut harness.world, &ctx, req);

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
