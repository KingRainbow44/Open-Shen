//! The character an activity lets a player pick.

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{self, ActionReason, Cost};
use open_shen_proto::game::ActionReasonType;
use open_shen_resources::{AvatarSelectionRow, reward};
use open_shen_types::{ItemCount, ItemLimitType, Retcode, RewardId};

use crate::ids::{ActivityCondId, ActivityId};
use crate::record::{Activities, ActivityRecord, CondState};

/// Picks an avatar card for an activity, returning the retcode.
pub(crate) fn select_avatar_card(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    reward_id: u32,
) -> Retcode {
    match pick(world, player, activity, RewardId(reward_id)) {
        Ok(()) => Retcode::SUCC,
        Err(code) => code,
    }
}

fn pick(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    reward_id: RewardId,
) -> Result<(), Retcode> {
    // Step 1: Check the record and the row allow a pick.
    let now = world.resource::<WallClock>().now();
    let record = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity));
    let record = record
        .filter(|record| record.is_opening(now))
        .ok_or(Retcode::ACTIVITY_CLOSE)?
        .clone();
    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().avatar_selections.get(record.schedule_id.0);
    let row = row.ok_or(Retcode::FAIL)?;
    check_pick_allowed(&record, row, reward_id)?;

    let items = reward::items(&data, reward_id).map_err(|_| Retcode::FAIL)?;
    let tables = data.activity();
    let limit = tables
        .activities
        .get(activity.0)
        .map_or(ItemLimitType::NONE, |activity_row| {
            tables.item_limits.avatar(&activity_row.activity_type)
        });

    let reason = ActionReason::limited(ActionReasonType::ACTIVITY_AVATAR_SELECTION_REWARD, limit);
    item::check_grant(world, player, &items, reason).map_err(|code| Retcode(code.0))?;

    // Step 2: Pay, then record the pick.
    if !row.is_free() {
        let cost = cost(row).ok_or(Retcode::FAIL)?;
        let reason = ActionReasonType::ACTIVITY_AVATAR_SELECTION_REWARD;
        let token = item::check_cost(world, player, &Cost(cost), reason)
            .map_err(|_| Retcode::ITEM_COUNT_NOT_ENOUGH)?;
        item::pay(world, token);
    }

    if let Some(mut activities) = world.get_mut::<Activities>(player)
        && let Some(record) = activities.records.get_mut(&activity)
    {
        record.selected_avatar_reward = Some(reward_id.0);
    }

    if item::check_and_record_reward(world, player, reward_id, limit) {
        item::grant(world, player, &items, reason);
    }

    Ok(())
}

/// The pick is open, not taken yet and one of the row's rewards.
fn check_pick_allowed(
    record: &ActivityRecord,
    row: &AvatarSelectionRow,
    reward_id: RewardId,
) -> Result<(), Retcode> {
    let met = record.conds.get(&ActivityCondId(row.cond_id)) == Some(&CondState::Met);
    let watched = row
        .watcher_id_list
        .iter()
        .all(|&id| record.is_watcher_finished(id));
    if !met || !watched {
        return Err(Retcode::ACTIVITY_AVATAR_REWARD_NOT_OPEN);
    }

    if record.selected_avatar_reward.is_some() {
        return Err(Retcode::ACTIVITY_AVATAR_REWARD_HAS_TAKEN);
    }

    if !row.avatar_reward_list.contains(&reward_id) {
        return Err(Retcode::FAIL);
    }

    Ok(())
}

/// A priced pick: both lists of one length, no zero count.
fn cost(row: &AvatarSelectionRow) -> Option<Vec<ItemCount>> {
    let (ids, counts) = (&row.cost_item_id_list, &row.cost_item_num_list);
    if ids.is_empty() || ids.len() != counts.len() || counts.contains(&0) {
        return None;
    }

    let lines = ids.iter().zip(counts);

    Some(
        lines
            .map(|(&item, &count)| ItemCount { item, count })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{ActivitySelectAvatarCardReq, ActivitySelectAvatarCardRsp};
    use open_shen_resources::Table;
    use open_shen_types::ItemId;

    use super::*;
    use crate::testing::*;

    const UNMET_COND: u32 = 1;
    /// An activity's own virtual coin, kept on `ActivityCoins`.
    const ACTIVITY_TOKEN: ItemId = ItemId(190);

    fn free_row(cond_id: u32, watchers: Vec<u32>) -> AvatarSelectionRow {
        AvatarSelectionRow {
            schedule_id: 1,
            cond_id,
            watcher_id_list: watchers,
            avatar_reward_list: vec![WATCHER_REWARD, FIVE_GEMS],
            ..AvatarSelectionRow::default()
        }
    }

    fn priced_row(ids: Vec<ItemId>, nums: Vec<u32>) -> AvatarSelectionRow {
        AvatarSelectionRow {
            cost_item_id_list: ids,
            cost_item_num_list: nums,
            ..free_row(COND_DAY_ONE, Vec::new())
        }
    }

    fn harness(row: AvatarSelectionRow) -> Harness {
        let mut activity = activity_tables();
        activity.avatar_selections = Table::from_rows("selections", vec![row]).unwrap();
        let mut pack = test_pack();
        pack.set_activity(activity);

        Harness::open_in(BANNER, pack)
    }

    fn pick(harness: &mut Harness, reward: RewardId) -> Retcode {
        let player = harness.player;
        let picked = select_avatar_card(&mut harness.world, player, ActivityId(BANNER), reward.0);
        harness.settle();

        picked
    }

    fn give_gems(harness: &mut Harness, count: u32) {
        let items = [ItemCount { item: GEM, count }];
        let reason = ActionReason::new(ActionReasonType::GM);
        item::grant(&mut harness.world, harness.player, &items, reason);
        harness.settle();
    }

    fn finish_watcher(harness: &mut Harness, watcher: u32) {
        let mut activities = harness.world.get_mut::<Activities>(harness.player).unwrap();
        let record = activities.records.get_mut(&ActivityId(BANNER)).unwrap();
        record.finished_watchers.insert(watcher);
    }

    #[test]
    fn a_pick_waits_for_its_cond_and_every_watcher() {
        let mut unmet = harness(free_row(UNMET_COND, Vec::new()));
        let mut watched = harness(free_row(COND_DAY_ONE, vec![WATCHER]));

        assert_eq!(
            pick(&mut unmet, FIVE_GEMS),
            Retcode::ACTIVITY_AVATAR_REWARD_NOT_OPEN
        );
        assert_eq!(
            pick(&mut watched, FIVE_GEMS),
            Retcode::ACTIVITY_AVATAR_REWARD_NOT_OPEN
        );
        finish_watcher(&mut watched, WATCHER);
        assert_eq!(pick(&mut watched, FIVE_GEMS), Retcode::SUCC);
        assert_eq!(watched.count(GEM), 5);
        assert_eq!(
            watched.record(BANNER).selected_avatar_reward,
            Some(FIVE_GEMS.0)
        );
    }

    #[test]
    fn a_second_pick_is_refused_and_keeps_the_first() {
        let mut harness = harness(free_row(COND_DAY_ONE, Vec::new()));
        pick(&mut harness, FIVE_GEMS);

        let again = pick(&mut harness, WATCHER_REWARD);

        assert_eq!(again, Retcode::ACTIVITY_AVATAR_REWARD_HAS_TAKEN);
        assert_eq!(
            harness.record(BANNER).selected_avatar_reward,
            Some(FIVE_GEMS.0)
        );
        assert_eq!(harness.count(GEM), 5);
    }

    #[test]
    fn a_reward_off_the_list_or_a_schedule_without_a_row_fails() {
        let mut listed = harness(free_row(COND_DAY_ONE, Vec::new()));
        let mut rowless = harness(AvatarSelectionRow {
            schedule_id: 2,
            ..free_row(COND_DAY_ONE, Vec::new())
        });

        assert_eq!(pick(&mut listed, RewardId(1)), Retcode::FAIL);
        assert_eq!(pick(&mut rowless, FIVE_GEMS), Retcode::FAIL);
        assert_eq!(listed.record(BANNER).selected_avatar_reward, None);
    }

    #[test]
    fn a_priced_pick_takes_its_cost_then_grants_the_reward() {
        let mut harness = harness(priced_row(vec![GEM], vec![3]));
        give_gems(&mut harness, 4);

        let picked = pick(&mut harness, FIVE_GEMS);

        assert_eq!(picked, Retcode::SUCC);
        assert_eq!(harness.count(GEM), 4 - 3 + 5);
    }

    #[test]
    fn a_pick_short_of_its_cost_is_refused_and_picks_nothing() {
        let mut harness = harness(priced_row(vec![GEM], vec![3]));
        give_gems(&mut harness, 2);

        let picked = pick(&mut harness, FIVE_GEMS);

        assert_eq!(picked, Retcode::ITEM_COUNT_NOT_ENOUGH);
        assert_eq!(harness.count(GEM), 2);
        assert_eq!(harness.record(BANNER).selected_avatar_reward, None);
    }

    #[test]
    fn a_pick_priced_in_an_activity_token_takes_the_tokens() {
        let mut harness = harness(priced_row(vec![ACTIVITY_TOKEN], vec![3]));
        let short = pick(&mut harness, FIVE_GEMS);
        let tokens = [ItemCount { item: ACTIVITY_TOKEN, count: 4 }];
        let reason = ActionReason::new(ActionReasonType::GM);
        item::grant(&mut harness.world, harness.player, &tokens, reason);
        harness.settle();

        let picked = pick(&mut harness, FIVE_GEMS);

        assert_eq!(short, Retcode::ITEM_COUNT_NOT_ENOUGH);
        assert_eq!(picked, Retcode::SUCC);
        assert_eq!(harness.count(ACTIVITY_TOKEN), 1);
        assert_eq!(harness.count(GEM), 5);
    }

    #[test]
    fn a_cost_of_unequal_lists_or_a_zero_count_fails() {
        let mut unequal = harness(priced_row(vec![GEM], Vec::new()));
        let mut zero = harness(priced_row(vec![GEM], vec![0]));
        give_gems(&mut zero, 3);

        assert_eq!(pick(&mut unequal, FIVE_GEMS), Retcode::FAIL);
        assert_eq!(pick(&mut zero, FIVE_GEMS), Retcode::FAIL);
        assert_eq!(zero.count(GEM), 3);
    }

    #[test]
    fn the_request_echoes_an_open_activity_and_answers_a_closed_one_bare() {
        let mut harness = harness(free_row(COND_DAY_ONE, Vec::new()));
        let req = |activity_id| ActivitySelectAvatarCardReq {
            activity_id,
            reward_id: FIVE_GEMS.0,
            ..ActivitySelectAvatarCardReq::default()
        };

        let open: ActivitySelectAvatarCardRsp = harness.request(req(BANNER).into());
        let closed: ActivitySelectAvatarCardRsp = harness.request(req(OTHER).into());

        assert_eq!(
            (open.retcode, open.activity_id, open.reward_id),
            (0, BANNER, FIVE_GEMS.0)
        );
        assert_eq!(
            (closed.retcode, closed.activity_id, closed.reward_id),
            (Retcode::ACTIVITY_CLOSE.0, 0, 0)
        );
    }
}
