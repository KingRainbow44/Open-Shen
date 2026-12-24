use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{self, ActionReason};
use open_shen_proto::game::{
    ActionReasonType, RoleCombatTakeOneOffRewardReq, RoleCombatTakeOneOffRewardRsp,
    RoleCombatTakeRewardReq, RoleCombatTakeRewardRsp, RoleCombatTakeStarRewardReq,
    RoleCombatTakeStarRewardRsp,
};
use open_shen_resources::RoleCombatScheduleRow;
use open_shen_resources::formula::reward;
use open_shen_types::{Retcode, RewardId};
use tracing::{debug, warn};

use crate::handlers::{notify_detail, page_season};
use crate::record::{SeasonRecord, record_of};

/// The round rewards of the season's best run: the rounds, then the arcana acts of round 10.
pub(crate) fn on_take_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: RoleCombatTakeRewardReq,
) -> RoleCombatTakeRewardRsp {
    let season = match page_season(world, ctx.player) {
        Ok(season) => season,
        Err(retcode) => {
            return RoleCombatTakeRewardRsp {
                retcode: retcode.0,
                ..RoleCombatTakeRewardRsp::default()
            };
        }
    };

    let mut record = record_of(world, ctx.player, season.schedule);
    let rounds = record.claimable_rounds(&req.id_list);
    let mut tarots = record.claimable_tarots(&req.extra_id_list);
    // Only round 10 pays them, so an earlier claim must not mark them taken.
    let round = record.best_round;
    tarots.retain(|tarot| reward_row(world, &season.row, round, *tarot).is_some());
    if rounds.is_empty() && tarots.is_empty() {
        return RoleCombatTakeRewardRsp {
            retcode: Retcode::ROLE_COMBAT_NOT_RECORD.0,
            ..RoleCombatTakeRewardRsp::default()
        };
    }

    let rows = rounds.iter().map(|round| (*round, 0));
    for (round, tarot) in rows.chain(tarots.iter().map(|tarot| (record.best_round, *tarot))) {
        grant(world, ctx.player, &season.row, round, tarot);
    }

    record.taken_rounds.extend(&rounds);
    record.taken_tarots.extend(&tarots);
    world.entity_mut(ctx.player).insert(record);
    notify_detail(world, ctx.player);

    RoleCombatTakeRewardRsp {
        retcode: Retcode::SUCC.0,
        taken_id_list: rounds,
        taken_extra_id_list: tarots,
        ..RoleCombatTakeRewardRsp::default()
    }
}

impl SeasonRecord {
    /// The asked rounds the best run reached, each once.
    fn claimable_rounds(&self, asked: &[u32]) -> Vec<u32> {
        claimable(asked, self.best_round, &self.taken_rounds)
    }

    fn claimable_tarots(&self, asked: &[u32]) -> Vec<u32> {
        claimable(asked, self.tarot_count, &self.taken_tarots)
    }
}

fn claimable(asked: &[u32], reached: u32, taken: &[u32]) -> Vec<u32> {
    let mut ids: Vec<u32> = asked
        .iter()
        .copied()
        .filter(|id| (1..=reached).contains(id) && !taken.contains(id))
        .collect();
    ids.sort_unstable();
    ids.dedup();

    ids
}

fn grant(
    world: &mut World,
    player: Entity,
    season: &RoleCombatScheduleRow,
    round: u32,
    tarot: u32,
) {
    let data = world.resource::<GameData>().0.clone();
    let Some(reward_id) = reward_row(world, season, round, tarot) else {
        warn!("the Theater has no reward for round {round}, arcana act {tarot}");
        return;
    };

    match reward::items(&data, reward_id) {
        Ok(items) => {
            let reason = ActionReason::new(ActionReasonType::ROLE_COMBAT_REWARD);
            item::grant_or_mail(world, player, &items, reason);
        }
        Err(error) => warn!("Theater reward {reward_id} is not granted: {error}"),
    }
}

fn reward_row(
    world: &World,
    season: &RoleCombatScheduleRow,
    round: u32,
    tarot: u32,
) -> Option<RewardId> {
    let rewards = &world.resource::<GameData>().0.role_combat().rewards;
    let row = rewards.get((season.reward_group, round, tarot))?;

    Some(RewardId(row.reward_id))
}

pub(crate) fn on_take_star_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    _req: RoleCombatTakeStarRewardReq,
) -> RoleCombatTakeStarRewardRsp {
    RoleCombatTakeStarRewardRsp {
        retcode: refuse(world, ctx, "medal").0,
        ..RoleCombatTakeStarRewardRsp::default()
    }
}

pub(crate) fn on_take_one_off_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    _req: RoleCombatTakeOneOffRewardReq,
) -> RoleCombatTakeOneOffRewardRsp {
    RoleCombatTakeOneOffRewardRsp {
        retcode: refuse(world, ctx, "one-off").0,
        ..RoleCombatTakeOneOffRewardRsp::default()
    }
}

/// The reward dialog waits on an answer, so the tabs we don't grant yet say nothing is recorded.
fn refuse(world: &World, ctx: &HandlerCtx, tab: &str) -> Retcode {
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
    use crate::ScheduleId;
    use crate::testing::*;

    fn claim(harness: &mut Harness, rounds: &[u32], tarots: &[u32]) -> RoleCombatTakeRewardRsp {
        harness.request(RoleCombatTakeRewardReq {
            id_list: rounds.to_vec(),
            extra_id_list: tarots.to_vec(),
            ..RoleCombatTakeRewardReq::default()
        })
    }

    /// Two rounds and an arcana act reached this season.
    fn recorded() -> Harness {
        let mut harness = Harness::new();
        let record = SeasonRecord {
            schedule: FIRST_RUN,
            best_round: 2,
            tarot_count: 1,
            ..SeasonRecord::default()
        };
        harness.world.entity_mut(harness.player).insert(record);

        harness
    }

    #[test]
    fn each_round_reached_is_paid_once() {
        let mut harness = recorded();

        let first = claim(&mut harness, &[1, 2, 3], &[1]);
        let paid = harness.item_count(REWARD_ITEM);
        let again = claim(&mut harness, &[1, 2, 3], &[1]);

        assert_eq!(first.retcode, Retcode::SUCC.0);
        assert_eq!(first.taken_id_list, [1, 2]);
        assert_eq!(first.taken_extra_id_list, [1]);
        assert_eq!(paid, 3 * REWARD_COUNT);
        assert_eq!(again.retcode, Retcode::ROLE_COMBAT_NOT_RECORD.0);
        assert_eq!(harness.item_count(REWARD_ITEM), paid);
    }

    #[test]
    fn an_arcana_reward_asked_for_too_early_stays_to_be_claimed() {
        let mut harness = recorded();
        let player = harness.player;
        harness
            .world
            .get_mut::<SeasonRecord>(player)
            .unwrap()
            .best_round = 1;
        let early = claim(&mut harness, &[], &[1]);
        harness
            .world
            .get_mut::<SeasonRecord>(player)
            .unwrap()
            .best_round = 2;

        let paid = claim(&mut harness, &[], &[1]);

        assert_eq!(early.retcode, Retcode::ROLE_COMBAT_NOT_RECORD.0);
        assert_eq!(paid.taken_extra_id_list, [1]);
        assert_eq!(harness.item_count(REWARD_ITEM), REWARD_COUNT);
    }

    #[test]
    fn no_round_is_paid_before_a_run_or_from_another_season_s() {
        let mut fresh = Harness::new();
        let mut old = recorded();
        let mut record = old.world.get_mut::<SeasonRecord>(old.player).unwrap();
        record.schedule = ScheduleId { id: SCHEDULE - 1, repeat: 0 };

        for harness in [&mut fresh, &mut old] {
            let refused = claim(harness, &[1], &[]);

            assert_eq!(refused.retcode, Retcode::ROLE_COMBAT_NOT_RECORD.0);
        }
    }

    #[test]
    fn every_claim_is_refused_while_closed_or_off_season() {
        let mut closed = recorded();
        closed.close_theater();
        let mut off_season = recorded();
        off_season.set_now(at(OFF_SEASON));
        let cases = [
            (closed, Retcode::OPEN_STATE_NOT_OPEN),
            (off_season, Retcode::ROLE_COMBAT_SCHEDULE_NOT_MEET),
        ];

        for (mut harness, retcode) in cases {
            let round = claim(&mut harness, &[1], &[]);
            let star: RoleCombatTakeStarRewardRsp =
                harness.request(RoleCombatTakeStarRewardReq::default());

            assert_eq!((round.retcode, star.retcode), (retcode.0, retcode.0));
        }
    }
}
