use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{self, ActionReason};
use open_shen_proto::game::{
    ActionReasonType, RoleCombatTakeOneOffRewardReq, RoleCombatTakeOneOffRewardRsp,
    RoleCombatTakeRewardReq, RoleCombatTakeRewardRsp, RoleCombatTakeStarRewardReq,
    RoleCombatTakeStarRewardRsp,
};
use open_shen_resources::formula::reward;
use open_shen_resources::{RoleCombatScheduleRow, RoleCombatTables};
use open_shen_types::{Retcode, RewardId};
use tracing::warn;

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
    let mut rounds = record.claimable_rounds(&req.id_list);
    rounds.retain(|round| reward_row(world, &season.row, *round, 0).is_some());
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
    let rewards: Vec<RewardId> = rows
        .chain(tarots.iter().map(|tarot| (round, *tarot)))
        .filter_map(|(round, tarot)| reward_row(world, &season.row, round, tarot))
        .collect();
    grant(
        world,
        ctx.player,
        &rewards,
        ActionReasonType::ROLE_COMBAT_REWARD,
    );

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

fn grant(world: &mut World, player: Entity, rewards: &[RewardId], reason: ActionReasonType) {
    let data = world.resource::<GameData>().0.clone();
    for reward_id in rewards {
        match reward::items(&data, *reward_id) {
            Ok(items) => {
                let reason = ActionReason::new(reason);
                item::grant_or_mail(world, player, &items, reason);
            }
            Err(error) => warn!("Theater reward {reward_id} is not granted: {error}"),
        }
    }
}

fn reward_row(
    world: &World,
    season: &RoleCombatScheduleRow,
    round: u32,
    tarot: u32,
) -> Option<RewardId> {
    let row = tables(world)
        .rewards
        .get((season.reward_group, round, tarot))?;

    Some(RewardId(row.reward_id))
}

/// The rewards of the season's best run for its starred acts.
pub(crate) fn on_take_star_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: RoleCombatTakeStarRewardReq,
) -> RoleCombatTakeStarRewardRsp {
    let refused = |retcode: Retcode| RoleCombatTakeStarRewardRsp {
        retcode: retcode.0,
        ..RoleCombatTakeStarRewardRsp::default()
    };

    let season = match page_season(world, ctx.player) {
        Ok(season) => season,
        Err(retcode) => return refused(retcode),
    };
    let mut record = record_of(world, ctx.player, season.schedule);
    let asked = claimable(&req.id_list, record.medal_count, &record.taken_medals);
    let medals = &tables(world).medal_rewards;
    let group = season.row.reward_group;
    let (counts, rewards) = payable(asked, |count| {
        medals.get((group, count)).map(|row| row.reward_id)
    });
    if counts.is_empty() {
        return refused(Retcode::ROLE_COMBAT_NOT_RECORD);
    }

    let reason = ActionReasonType::ROLE_COMBAT_MEDAL_REWARD;
    grant(world, ctx.player, &rewards, reason);
    record.taken_medals.extend(&counts);
    world.entity_mut(ctx.player).insert(record);
    notify_detail(world, ctx.player);

    RoleCombatTakeStarRewardRsp {
        retcode: Retcode::SUCC.0,
        taken_id_list: counts,
        ..RoleCombatTakeStarRewardRsp::default()
    }
}

/// The rewards of the first time a round or a number of arcana acts was reached, in any season.
pub(crate) fn on_take_one_off_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: RoleCombatTakeOneOffRewardReq,
) -> RoleCombatTakeOneOffRewardRsp {
    let refused = |retcode: Retcode| RoleCombatTakeOneOffRewardRsp {
        retcode: retcode.0,
        ..RoleCombatTakeOneOffRewardRsp::default()
    };

    let season = match page_season(world, ctx.player) {
        Ok(season) => season,
        Err(retcode) => return refused(retcode),
    };
    let mut record = record_of(world, ctx.player, season.schedule);
    let rounds = claimable(&req.id_list, record.history_round, &record.taken_one_offs);
    let taken = &record.taken_one_off_tarots;
    let tarots = claimable(&req.extra_id_list, record.history_tarots, taken);

    let tables = tables(world);
    let (rounds, mut rewards) = payable(rounds, |round| {
        tables.one_off_rewards.get(round).map(|row| row.reward_id)
    });
    let (tarots, tarot_rewards) = payable(tarots, |count| {
        let row = tables.one_off_tarot_rewards.get(count);

        row.map(|row| row.reward_id)
    });
    rewards.extend(tarot_rewards);
    if rewards.is_empty() {
        return refused(Retcode::ROLE_COMBAT_NOT_RECORD);
    }

    let reason = ActionReasonType::ROLE_COMBAT_ONEOFF_REWARD;
    grant(world, ctx.player, &rewards, reason);
    record.taken_one_offs.extend(&rounds);
    record.taken_one_off_tarots.extend(&tarots);
    world.entity_mut(ctx.player).insert(record);
    notify_detail(world, ctx.player);

    RoleCombatTakeOneOffRewardRsp {
        retcode: Retcode::SUCC.0,
        taken_id_list: rounds,
        taken_extra_id_list: tarots,
        ..RoleCombatTakeOneOffRewardRsp::default()
    }
}

fn tables(world: &World) -> &RoleCombatTables {
    world.resource::<GameData>().0.role_combat()
}

/// The ids with a reward row, and their rewards.
fn payable(ids: Vec<u32>, reward: impl Fn(u32) -> Option<u32>) -> (Vec<u32>, Vec<RewardId>) {
    ids.into_iter()
        .filter_map(|id| Some((id, RewardId(reward(id)?))))
        .unzip()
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
    fn a_medal_reward_is_paid_once_for_as_many_starred_acts() {
        let mut harness = recorded();
        let mut record = harness
            .world
            .get_mut::<SeasonRecord>(harness.player)
            .unwrap();
        record.medal_count = 5;
        let mut take = || -> RoleCombatTakeStarRewardRsp {
            harness.request(RoleCombatTakeStarRewardReq {
                id_list: vec![3, 4, 6],
                ..RoleCombatTakeStarRewardReq::default()
            })
        };

        let (first, again) = (take(), take());

        assert_eq!((first.retcode, first.taken_id_list), (0, vec![3]));
        assert_eq!(again.retcode, Retcode::ROLE_COMBAT_NOT_RECORD.0);
        assert_eq!(harness.item_count(REWARD_ITEM), REWARD_COUNT);
    }

    #[test]
    fn a_one_off_reward_is_paid_once_for_the_best_of_any_season() {
        let mut harness = recorded();
        let mut record = harness
            .world
            .get_mut::<SeasonRecord>(harness.player)
            .unwrap();
        record.schedule = ScheduleId { id: SCHEDULE - 1, repeat: 0 };
        (record.history_round, record.history_tarots) = (1, 1);
        let mut take = || -> RoleCombatTakeOneOffRewardRsp {
            harness.request(RoleCombatTakeOneOffRewardReq {
                id_list: vec![1, 2],
                extra_id_list: vec![1, 2],
                ..RoleCombatTakeOneOffRewardReq::default()
            })
        };

        let (first, again) = (take(), take());

        let taken = (first.taken_id_list, first.taken_extra_id_list);
        assert_eq!((first.retcode, taken), (0, (vec![1], vec![1])));
        assert_eq!(again.retcode, Retcode::ROLE_COMBAT_NOT_RECORD.0);
        assert_eq!(harness.item_count(REWARD_ITEM), 2 * REWARD_COUNT);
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
