//! Activity scores and their reward rows (official `takeScoreReward`, `takeAllScoreRewards`).

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{self, ActionReason};
use open_shen_proto::game::ActionReasonType;
use open_shen_resources::{ResourcePack, ScoreRewardRow, reward};
use open_shen_types::{ItemLimitType, Retcode};
use tracing::warn;

use crate::cond::update_conds;
use crate::ids::ActivityId;
use crate::index::ActivityIndex;
use crate::info::send_info;
use crate::record::{Activities, ActivityRecord};
use crate::watcher;

/// Official `addScoreWithLimit`: nothing past the limit, 0 before one is set; returns the add.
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
    let added = amount.min(record.score_limit.saturating_sub(record.score));
    if added == 0 {
        return 0;
    }
    record.score += added;

    watcher::on_score_added(world, player, activity, added);
    send_info(world, player, activity);
    update_conds(world, player);
    added
}

/// Official `SET_SCORE_LIMIT`: the limit row's value; an unknown row changes nothing.
pub(crate) fn set_score_limit(world: &mut World, player: Entity, activity: ActivityId, row: u32) {
    let data = world.resource::<GameData>().0.clone();
    let Some(limit) = data.activity().score_limits.get(row) else {
        return warn!("activity {activity:?}: no score limit row {row}");
    };
    let Some(mut activities) = world.get_mut::<Activities>(player) else {
        return;
    };
    let Some(record) = activities.records.get_mut(&activity) else {
        return;
    };
    record.score_limit = limit.limit_value;

    send_info(world, player, activity);
}

/// Our GM `activity score`: `add_score` on an opening record, answering what it added.
pub fn add_score_by_gm(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    amount: u32,
) -> Result<u32, Retcode> {
    open_record(world, player, activity)?;

    Ok(add_score(world, player, activity, amount))
}

/// Official GM `SETSCORELIMIT` (`setScoreLimitByGm`): the raw limit on an opening record.
pub fn set_score_limit_by_gm(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    limit: u32,
) -> Result<(), Retcode> {
    open_record(world, player, activity)?;
    if let Some(mut activities) = world.get_mut::<Activities>(player)
        && let Some(record) = activities.records.get_mut(&activity)
    {
        record.score_limit = limit;
    }

    send_info(world, player, activity);
    Ok(())
}

/// Rows of the activity reached by its score and not taken yet, in id order.
pub(crate) fn claimable<'a>(
    rows: impl Iterator<Item = &'a ScoreRewardRow>,
    record: &'a ActivityRecord,
) -> impl Iterator<Item = &'a ScoreRewardRow> {
    rows.filter(|row| row.score <= record.score && !record.taken_score_rewards.contains(&row.id))
}

/// One row: closed `ACTIVITY_CLOSE`, taken `REWARD_HAS_TAKEN`, short `FAIL`, then bag check.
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

    grant(world, player, activity, &[reward_id])
}

/// Every claimable row, id order, one bag check; answers their ids. No score rows `FAIL`.
pub fn take_all_score_rewards(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
) -> Result<Vec<u32>, Retcode> {
    let record = open_record(world, player, activity)?;
    let ids = world
        .resource::<ActivityIndex>()
        .score_rewards(activity)
        .to_vec();
    if ids.is_empty() {
        return Err(Retcode::FAIL);
    }

    let data = world.resource::<GameData>().0.clone();
    let tables = data.activity();
    let rows = ids.iter().filter_map(|&id| tables.score_rewards.get(id));
    let claimable: Vec<u32> = claimable(rows, &record).map(|row| row.id).collect();

    grant(world, player, activity, &claimable)?;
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

/// One bag check over every row (official `checkGrantRewards`), then pay, mark and notify.
fn grant(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    ids: &[u32],
) -> Result<(), Retcode> {
    if ids.is_empty() {
        return Ok(());
    }

    let data = world.resource::<GameData>().0.clone();
    let mut rewards = Vec::new();
    let mut items = Vec::new();
    for &id in ids {
        let row = data.activity().score_rewards.get(id).ok_or(Retcode::FAIL)?;
        let row_items = reward::items(&data, row.reward_id).map_err(|error| {
            warn!("activity score reward {id} refused, its reward does not resolve: {error}");
            Retcode::FAIL
        })?;
        rewards.push((row.reward_id, row_items.clone()));
        items.extend(row_items);
    }
    let item_limit = reward_item_limit(&data, activity);
    let reason = ActionReason::limited(ActionReasonType::ACTIVITY_SCORE, item_limit);
    item::check_grant(world, player, &items, reason).map_err(|code| Retcode(code.0))?;

    let mut kept = Vec::new();
    for (reward_id, row_items) in rewards {
        if item::check_and_record_reward(world, player, reward_id, item_limit) {
            kept.extend(row_items);
        }
    }
    item::grant(world, player, &kept, reason);
    if let Some(mut activities) = world.get_mut::<Activities>(player)
        && let Some(record) = activities.records.get_mut(&activity)
    {
        record.taken_score_rewards.extend_from_slice(ids);
    }

    send_info(world, player, activity);
    update_conds(world, player);
    Ok(())
}

/// Official `getRewardItemLimitTypeByActivityId`.
pub(crate) fn reward_item_limit(data: &ResourcePack, activity: ActivityId) -> ItemLimitType {
    let tables = data.activity();
    let row = tables.activities.get(activity.0);
    row.map_or(ItemLimitType::NONE, |row| {
        tables.item_limits.reward(&row.activity_type)
    })
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{ActivityInfoNotify, Retcode as ProtoRetcode};
    use open_shen_resources::{
        ActivityItemLimits, ActivityTables, ItemLimitKey, ItemLimits, ItemTables, NewActivityType,
        OutputLimit, TypeName,
    };
    use open_shen_types::{ItemCount, ItemType};

    use super::*;
    use crate::info::activity_info;
    use crate::testing::*;

    fn limited(limit_row: u32) -> Harness {
        let mut harness = Harness::open(BANNER);
        set_score_limit(
            &mut harness.world,
            harness.player,
            ActivityId(BANNER),
            limit_row,
        );
        harness
    }

    fn hold_gems(harness: &mut Harness, count: u32) {
        let items = [ItemCount { item: GEM, count }];
        let reason = ActionReason::new(ActionReasonType::GM);

        item::grant(&mut harness.world, harness.player, &items, reason);
        harness.sent();
    }

    fn taken_rows_sent(harness: &mut Harness) -> Vec<Vec<u32>> {
        let notifies = harness.sent_of::<ActivityInfoNotify>().into_iter();
        let infos = notifies.filter_map(|notify| notify.activity_info);

        infos.map(|info| info.taken_reward_list).collect()
    }

    fn score_and_limit(harness: &Harness) -> (u32, u32) {
        let record = harness.record(BANNER);
        (record.score, record.score_limit)
    }

    #[test]
    fn a_score_stops_at_the_limit_and_answers_what_it_added() {
        let mut harness = limited(SCORE_LIMIT_300);
        let mut add = |amount| {
            add_score(
                &mut harness.world,
                harness.player,
                ActivityId(BANNER),
                amount,
            )
        };

        let added = [add(250), add(100), add(10)];

        assert_eq!(added, [250, 50, 0]);
        assert_eq!(score_and_limit(&harness), (300, 300));
    }

    #[test]
    fn no_score_is_added_before_a_limit_is_set() {
        let mut harness = Harness::open(BANNER);

        let added = add_score(&mut harness.world, harness.player, ActivityId(BANNER), 100);

        assert_eq!(added, 0);
        assert_eq!(score_and_limit(&harness), (0, 0));
    }

    #[test]
    fn a_set_score_limit_reads_its_row_and_shows_on_the_info() {
        let harness = limited(SCORE_LIMIT_300);

        let info = activity_info(&harness.world, harness.player, ActivityId(BANNER)).unwrap();

        assert_eq!(score_and_limit(&harness), (0, 300));
        assert_eq!(info.score_limit, 300);
    }

    #[test]
    fn an_unknown_score_limit_row_changes_nothing() {
        let mut harness = limited(SCORE_LIMIT_300);

        let player = harness.player;
        set_score_limit(&mut harness.world, player, ActivityId(BANNER), 9_999);

        assert_eq!(score_and_limit(&harness), (0, 300));
    }

    #[test]
    fn take_all_grants_every_reached_row_in_id_order() {
        let mut harness = limited(SCORE_LIMIT_300);
        add_score(&mut harness.world, harness.player, ActivityId(BANNER), 250);

        let taken = take_all_score_rewards(&mut harness.world, harness.player, ActivityId(BANNER));

        assert_eq!(taken, Ok(vec![SCORE_100, SCORE_200]));
        assert_eq!(harness.count(GEM), 15);
    }

    /// `GENERAL_BANNER` rewards counted under `BLOSSOM_CHEST_DROP`, which caps `GEM` at 2.
    fn capped_rewards() -> Harness {
        let gem = ItemLimitKey {
            item_type: ItemType::Material,
            index: GEM.0,
        };
        let capped = OutputLimit {
            caps: [(gem, 2)].into(),
            forbiddable: [gem].into(),
            ..OutputLimit::default()
        };
        let mut pack = test_pack();
        pack.set_item(ItemTables {
            item_limits: ItemLimits([(ItemLimitType::BLOSSOM_CHEST_DROP, capped)].into()),
            ..item_tables()
        });
        let banner = TypeName::Known(NewActivityType::GeneralBanner);
        pack.set_activity(ActivityTables {
            item_limits: ActivityItemLimits {
                rewards: [(banner, ItemLimitType::BLOSSOM_CHEST_DROP)].into(),
                ..ActivityItemLimits::default()
            },
            ..activity_tables()
        });

        let mut harness = Harness::open_in(BANNER, pack);
        let player = harness.player;
        set_score_limit(
            &mut harness.world,
            player,
            ActivityId(BANNER),
            SCORE_LIMIT_300,
        );

        harness
    }

    #[test]
    fn a_score_reward_counts_against_its_activity_types_reward_limit() {
        let mut harness = capped_rewards();
        add_score(&mut harness.world, harness.player, ActivityId(BANNER), 250);

        let player = harness.player;
        let one = take_score_reward(&mut harness.world, player, ActivityId(BANNER), SCORE_100);
        let all = take_all_score_rewards(&mut harness.world, player, ActivityId(BANNER));

        let refused = Err(Retcode(ProtoRetcode::ITEM_EXCEED_OUTPUT_LIMIT.0));
        assert_eq!((one, all.map(|_| ())), (refused, refused));
        assert_eq!(harness.count(GEM), 0);
        assert!(harness.record(BANNER).taken_score_rewards.is_empty());
    }

    #[test]
    fn a_full_bag_refuses_every_claim_and_marks_nothing_taken() {
        let mut harness = limited(SCORE_LIMIT_300);
        add_score(&mut harness.world, harness.player, ActivityId(BANNER), 250);
        hold_gems(&mut harness, 9_990);

        let all = take_all_score_rewards(&mut harness.world, harness.player, ActivityId(BANNER));
        let one = take_score_reward(
            &mut harness.world,
            harness.player,
            ActivityId(BANNER),
            SCORE_200,
        );

        assert_eq!(all, Err(Retcode::ITEM_EXCEED_LIMIT));
        assert_eq!(one, Err(Retcode::ITEM_EXCEED_LIMIT));
        assert_eq!(harness.count(GEM), 9_990);
        assert!(harness.record(BANNER).taken_score_rewards.is_empty());
        assert!(taken_rows_sent(&mut harness).is_empty());
    }

    #[test]
    fn each_claim_sends_the_activity_info_with_the_rows_in_claim_order() {
        let mut harness = limited(SCORE_LIMIT_300);
        add_score(&mut harness.world, harness.player, ActivityId(BANNER), 250);
        harness.sent();

        let player = harness.player;
        take_score_reward(&mut harness.world, player, ActivityId(BANNER), SCORE_200).unwrap();
        let after_one = taken_rows_sent(&mut harness);
        take_all_score_rewards(&mut harness.world, player, ActivityId(BANNER)).unwrap();
        let after_all = taken_rows_sent(&mut harness);
        take_all_score_rewards(&mut harness.world, player, ActivityId(BANNER)).unwrap();

        assert_eq!(after_one, [vec![SCORE_200]]);
        assert_eq!(after_all, [vec![SCORE_200, SCORE_100]]);
        assert!(taken_rows_sent(&mut harness).is_empty());
    }

    #[test]
    fn a_score_reward_above_the_score_is_not_claimable() {
        let mut harness = limited(SCORE_LIMIT_300);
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

    #[test]
    fn the_gm_score_adds_through_the_limit_and_answers_what_it_added() {
        let mut harness = limited(SCORE_LIMIT_300);

        let player = harness.player;
        let first = add_score_by_gm(&mut harness.world, player, ActivityId(BANNER), 250);
        let second = add_score_by_gm(&mut harness.world, player, ActivityId(BANNER), 100);

        assert_eq!((first, second), (Ok(250), Ok(50)));
        assert_eq!(score_and_limit(&harness), (300, 300));
    }

    #[test]
    fn the_gm_score_and_limit_refuse_an_activity_with_no_open_record() {
        let mut harness = Harness::new();

        let player = harness.player;
        let score = add_score_by_gm(&mut harness.world, player, ActivityId(BANNER), 100);
        let limit = set_score_limit_by_gm(&mut harness.world, player, ActivityId(BANNER), 500);

        assert_eq!(score, Err(Retcode::ACTIVITY_CLOSE));
        assert_eq!(limit, Err(Retcode::ACTIVITY_CLOSE));
    }

    #[test]
    fn the_gm_score_limit_sets_the_raw_limit_and_sends_the_info() {
        let mut harness = Harness::open(BANNER);
        harness.sent();

        let player = harness.player;
        let set = set_score_limit_by_gm(&mut harness.world, player, ActivityId(BANNER), 1_234);
        let notifies = harness.sent_of::<ActivityInfoNotify>();
        let added = add_score_by_gm(&mut harness.world, player, ActivityId(BANNER), 2_000);

        assert_eq!(set, Ok(()));
        let limits: Vec<u32> = notifies
            .into_iter()
            .filter_map(|notify| notify.activity_info)
            .map(|info| info.score_limit)
            .collect();
        assert_eq!(limits, [1_234]);
        assert_eq!(added, Ok(1_234));
        assert_eq!(score_and_limit(&harness), (1_234, 1_234));
    }
}
