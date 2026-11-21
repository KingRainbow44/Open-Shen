//! Activity scores and their reward rows (official `takeScoreReward`, `takeAllScoreRewards`).

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{self, ActionReason};
use open_shen_proto::game::ActionReasonType;
use open_shen_resources::{ScoreRewardRow, reward};
use open_shen_types::Retcode;
use tracing::warn;

use crate::cond::update_conds;
use crate::ids::ActivityId;
use crate::index::ActivityIndex;
use crate::record::{Activities, ActivityRecord};

/// For kinds; no limit applies until the score limit row's field is mapped. Returns the score.
pub fn add_score(world: &mut World, player: Entity, activity: ActivityId, amount: u32) -> u32 {
    let Some(mut activities) = world.get_mut::<Activities>(player) else {
        return 0;
    };
    let Some(record) = activities
        .records
        .get_mut(&activity)
        .filter(|record| record.is_open())
    else {
        return 0;
    };
    record.score = record.score.saturating_add(amount);
    let score = record.score;

    update_conds(world, player);
    score
}

/// Rows of the activity reached by its score and not taken yet, in id order.
pub(crate) fn claimable<'a>(
    rows: impl Iterator<Item = &'a ScoreRewardRow>,
    record: &'a ActivityRecord,
) -> impl Iterator<Item = &'a ScoreRewardRow> {
    rows.filter(|row| row.score <= record.score && !record.taken_score_rewards.contains(&row.id))
}

/// One row: closed `ACTIVITY_CLOSE`, taken `REWARD_HAS_TAKEN`, short of the score `FAIL`.
pub(crate) fn take_score_reward(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    reward_id: u32,
) -> Result<(), Retcode> {
    let record = open_record(world, player, activity)?;
    if !world
        .resource::<ActivityIndex>()
        .score_rewards(activity)
        .contains(&reward_id)
    {
        return Err(Retcode::FAIL);
    }
    if record.taken_score_rewards.contains(&reward_id) {
        return Err(Retcode::REWARD_HAS_TAKEN);
    }
    let data = world.resource::<GameData>().0.clone();
    let row = data
        .activity()
        .score_rewards
        .get(reward_id)
        .ok_or(Retcode::FAIL)?;
    if row.score > record.score {
        return Err(Retcode::FAIL);
    }

    grant(world, player, activity, &[reward_id]);
    Ok(())
}

/// Every claimable row in id order; returns their ids.
pub fn take_all_score_rewards(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
) -> Result<Vec<u32>, Retcode> {
    let record = open_record(world, player, activity)?;
    let data = world.resource::<GameData>().0.clone();
    let tables = data.activity();
    let ids = world
        .resource::<ActivityIndex>()
        .score_rewards(activity)
        .iter();
    let rows = ids.filter_map(|&id| tables.score_rewards.get(id));
    let claimable: Vec<u32> = claimable(rows, &record).map(|row| row.id).collect();

    grant(world, player, activity, &claimable);
    Ok(claimable)
}

fn open_record(
    world: &World,
    player: Entity,
    activity: ActivityId,
) -> Result<ActivityRecord, Retcode> {
    let now = world.resource::<WallClock>().now();
    let record = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity));
    let record = record.filter(|record| record.is_opening(now));

    record.cloned().ok_or(Retcode::ACTIVITY_CLOSE)
}

/// Pays and marks `ids` taken, in order, then re-reads the conds once.
fn grant(world: &mut World, player: Entity, activity: ActivityId, ids: &[u32]) {
    if ids.is_empty() {
        return;
    }

    let data = world.resource::<GameData>().0.clone();
    let reason = ActionReason::new(ActionReasonType::ACTIVITY_SCORE);
    for &id in ids {
        let Some(row) = data.activity().score_rewards.get(id) else {
            continue;
        };
        let items = reward::items(&data, row.reward_id).unwrap_or_else(|error| {
            warn!("activity score reward {id} claimed without its items: {error}");
            Vec::new()
        });
        item::grant(world, player, &items, reason);
        if let Some(mut activities) = world.get_mut::<Activities>(player)
            && let Some(record) = activities.records.get_mut(&activity)
        {
            record.taken_score_rewards.insert(id);
        }
    }
    update_conds(world, player);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    #[test]
    fn take_all_grants_every_reached_row_in_id_order() {
        let mut harness = Harness::open(BANNER);
        add_score(&mut harness.world, harness.player, ActivityId(BANNER), 250);

        let taken = take_all_score_rewards(&mut harness.world, harness.player, ActivityId(BANNER));

        assert_eq!(taken, Ok(vec![SCORE_100, SCORE_200]));
        assert_eq!(harness.count(GEM), 15);
    }

    #[test]
    fn a_score_reward_above_the_score_is_not_claimable() {
        let mut harness = Harness::open(BANNER);
        add_score(&mut harness.world, harness.player, ActivityId(BANNER), 150);

        let short = take_score_reward(
            &mut harness.world,
            harness.player,
            ActivityId(BANNER),
            SCORE_200,
        );
        let reached = take_score_reward(
            &mut harness.world,
            harness.player,
            ActivityId(BANNER),
            SCORE_100,
        );
        let again = take_score_reward(
            &mut harness.world,
            harness.player,
            ActivityId(BANNER),
            SCORE_100,
        );

        assert_eq!(
            (short, reached, again),
            (Err(Retcode::FAIL), Ok(()), Err(Retcode::REWARD_HAS_TAKEN))
        );
    }

    #[test]
    fn a_score_reward_of_a_closed_activity_is_refused() {
        let mut harness = Harness::new();

        let taken = take_score_reward(
            &mut harness.world,
            harness.player,
            ActivityId(BANNER),
            SCORE_100,
        );

        assert_eq!(taken, Err(Retcode::ACTIVITY_CLOSE));
    }
}
