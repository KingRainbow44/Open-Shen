use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    RoleCombatTakeOneOffRewardReq, RoleCombatTakeOneOffRewardRsp, RoleCombatTakeRewardReq,
    RoleCombatTakeRewardRsp, RoleCombatTakeStarRewardReq, RoleCombatTakeStarRewardRsp,
};
use open_shen_types::Retcode;
use tracing::debug;

use crate::handlers::page_season;

pub(crate) fn on_take_star_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    _req: RoleCombatTakeStarRewardReq,
) -> RoleCombatTakeStarRewardRsp {
    RoleCombatTakeStarRewardRsp {
        retcode: claim(world, ctx, "star").0,
        ..RoleCombatTakeStarRewardRsp::default()
    }
}

pub(crate) fn on_take_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    _req: RoleCombatTakeRewardReq,
) -> RoleCombatTakeRewardRsp {
    RoleCombatTakeRewardRsp {
        retcode: claim(world, ctx, "round").0,
        ..RoleCombatTakeRewardRsp::default()
    }
}

pub(crate) fn on_take_one_off_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    _req: RoleCombatTakeOneOffRewardReq,
) -> RoleCombatTakeOneOffRewardRsp {
    RoleCombatTakeOneOffRewardRsp {
        retcode: claim(world, ctx, "one-off").0,
        ..RoleCombatTakeOneOffRewardRsp::default()
    }
}

/// Nothing is claimable: which rows a season's record opens is not recovered (082).
fn claim(world: &World, ctx: &HandlerCtx, tab: &str) -> Retcode {
    let retcode = page_season(world, ctx.player)
        .err()
        .unwrap_or(Retcode::ROLE_COMBAT_NOT_RECORD);
    debug!(
        "{} cannot take the Theater's {tab} rewards: {retcode:?}",
        ctx.uid
    );

    retcode
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    fn claims(harness: &mut Harness) -> [i32; 3] {
        let star = RoleCombatTakeStarRewardReq {
            id_list: vec![1],
            ..RoleCombatTakeStarRewardReq::default()
        };

        let round = RoleCombatTakeRewardReq {
            id_list: vec![1],
            ..RoleCombatTakeRewardReq::default()
        };

        let one_off = RoleCombatTakeOneOffRewardReq {
            id_list: vec![1],
            ..RoleCombatTakeOneOffRewardReq::default()
        };

        let star: RoleCombatTakeStarRewardRsp = harness.request(star);
        let round: RoleCombatTakeRewardRsp = harness.request(round);
        let one_off: RoleCombatTakeOneOffRewardRsp = harness.request(one_off);

        assert!(star.taken_id_list.is_empty());

        [star.retcode, round.retcode, one_off.retcode]
    }

    #[test]
    fn every_claim_is_answered_with_nothing_recorded_in_an_open_season() {
        let mut harness = Harness::new();

        let retcodes = claims(&mut harness);

        assert_eq!(retcodes, [Retcode::ROLE_COMBAT_NOT_RECORD.0; 3]);
        assert!(theater_kinds(&harness.sent()).is_empty());
    }

    #[test]
    fn every_claim_is_refused_while_closed_or_off_season() {
        let mut closed = Harness::new();
        closed.close_theater();
        let mut off_season = Harness::new();
        off_season.set_now(at("2027-01-15 12:00:00"));
        let cases = [
            (closed, Retcode::OPEN_STATE_NOT_OPEN),
            (off_season, Retcode::ROLE_COMBAT_SCHEDULE_NOT_MEET),
        ];

        for (mut harness, retcode) in cases {
            let retcodes = claims(&mut harness);

            assert_eq!(retcodes, [retcode.0; 3]);
        }
    }
}
