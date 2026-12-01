//! Official `takeAchievementReward` and `takeAchievementGoalReward`: each id granted on its own.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{self, ActionReason};
use open_shen_proto::game::{
    ActionReasonType, ItemParam, TakeAchievementGoalRewardReq, TakeAchievementGoalRewardRsp,
    TakeAchievementRewardReq, TakeAchievementRewardRsp,
};
use open_shen_resources::{AchievementTables, ResourcePack, reward};
use open_shen_types::{ItemCount, ItemLimitType, RewardId};
use tracing::{debug, warn};

use super::state::{AchievementId, Achievements, GoalId, Status};
use super::watch::{report_moved, send_update};

/// A refused bag check stops the loop: its retcode answers, the ids before it stay claimed.
pub(crate) fn on_take_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TakeAchievementRewardReq,
) -> TakeAchievementRewardRsp {
    let player = ctx.player;
    let data = world.resource::<GameData>().0.clone();
    let reason = ActionReason::limited(
        ActionReasonType::ACHIEVEMENT_REWARD,
        ItemLimitType::ACHIEVEMENT_REWARD,
    );
    let mut claimed = Vec::new();
    let mut granted = Vec::new();
    let mut result = Ok(());
    for id in req.id_list.into_iter().map(AchievementId) {
        let finished = world
            .get::<Achievements>(player)
            .and_then(|state| state.entries.get(&id))
            .is_some_and(|entry| entry.status == Status::Finished);
        let Some(row) = data.achievement().achievements.get(id.0) else {
            continue;
        };
        if !finished {
            debug!("achievement {id:?} is not finished, its reward skipped");
            continue;
        }
        let Some(items) = reward_items(&data, row.finish_reward_id) else {
            continue;
        };
        result = item::check_grant(world, player, &items, reason);
        if result.is_err() {
            break;
        }

        let mut state = world
            .get_mut::<Achievements>(player)
            .expect("a finished entry exists");
        if let Some(entry) = state.entries.get_mut(&id) {
            entry.status = Status::RewardTaken;
        }
        if item::check_and_record_reward(world, player, row.finish_reward_id, reason.item_limit) {
            item::grant(world, player, &items, reason);
            granted.extend(items);
        }
        report_moved(world, player, id, Status::RewardTaken);
        claimed.push(id);
    }
    send_update(world, player, &claimed);

    let Err(retcode) = result else {
        return TakeAchievementRewardRsp {
            item_list: merged(&data, &granted),
            id_list: claimed.iter().map(|id| id.0).collect(),
            ..Default::default()
        };
    };
    TakeAchievementRewardRsp {
        retcode: retcode.0,
        ..Default::default()
    }
}

/// A taken goal is echoed with no grant; a complete goal without a reward stays untaken.
pub(crate) fn on_take_goal_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TakeAchievementGoalRewardReq,
) -> TakeAchievementGoalRewardRsp {
    let player = ctx.player;
    let data = world.resource::<GameData>().0.clone();
    let tables = data.achievement();
    let reason = ActionReason::limited(
        ActionReasonType::ACHIEVEMENT_GOAL_REWARD,
        ItemLimitType::ACHIEVEMENT_GOAL_REWARD,
    );
    let mut claimed = Vec::new();
    let mut granted = Vec::new();
    let mut result = Ok(());
    for goal in req.id_list.into_iter().map(GoalId) {
        let Some(row) = tables.goals.get(goal.0) else {
            continue;
        };
        let state = world
            .get::<Achievements>(player)
            .cloned()
            .unwrap_or_default();
        if state.taken_goals.contains(&goal) {
            claimed.push(goal);
            continue;
        }
        if !goal_complete(&state, goal, tables) || row.finish_reward_id == RewardId(0) {
            continue;
        }
        let Some(items) = reward_items(&data, row.finish_reward_id) else {
            continue;
        };
        result = item::check_grant(world, player, &items, reason);
        if result.is_err() {
            break;
        }

        let mut entity = world.entity_mut(player);
        let mut state = entity.entry::<Achievements>().or_default().into_mut();
        state.taken_goals.insert(goal);
        if item::check_and_record_reward(world, player, row.finish_reward_id, reason.item_limit) {
            item::grant(world, player, &items, reason);
            granted.extend(items);
        }
        claimed.push(goal);
    }

    let Err(retcode) = result else {
        return TakeAchievementGoalRewardRsp {
            item_list: merged(&data, &granted),
            id_list: claimed.iter().map(|goal| goal.0).collect(),
            ..Default::default()
        };
    };
    TakeAchievementGoalRewardRsp {
        retcode: retcode.0,
        ..Default::default()
    }
}

/// Official `getGoalProgress` at its total: every non-disused achievement of the goal has an entry.
pub(crate) fn goal_complete(
    state: &Achievements,
    goal: GoalId,
    tables: &AchievementTables,
) -> bool {
    tables
        .achievements
        .iter()
        .filter(|row| !row.is_disuse && row.goal_id == goal.0)
        .all(|row| state.entries.contains_key(&AchievementId(row.id)))
}

/// A reward the pack cannot resolve is logged and skipped, as official.
fn reward_items(data: &ResourcePack, reward_id: RewardId) -> Option<Vec<ItemCount>> {
    reward::items(data, reward_id)
        .inspect_err(|error| warn!("achievement reward {reward_id:?} skipped: {error}"))
        .ok()
}

/// Official `getMergedItemParamVec`: other items as given, then materials summed by ascending id.
fn merged(data: &ResourcePack, items: &[ItemCount]) -> Vec<ItemParam> {
    let param = |item_id, count| ItemParam {
        item_id,
        count,
        ..Default::default()
    };
    let mut params = Vec::new();
    let mut materials: BTreeMap<u32, u32> = BTreeMap::new();
    for line in items {
        if data.item().materials.contains(line.item) {
            let count = materials.entry(line.item.0).or_default();
            *count = count.saturating_add(line.count);
        } else {
            params.push(param(line.item.0, line.count));
        }
    }
    for (item, count) in materials {
        params.push(param(item, count));
    }

    params
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::AchievementUpdateNotify;

    use open_shen_proto::game::Retcode;

    use super::*;
    use crate::codex::index::tests::{ORE, SWORD};
    use crate::testing::{
        BARE_GOAL, CAPPED, CAPPED_A, CAPPED_B, COLLECT, DISUSED, GEM, GOAL, Harness, ONE_ORE,
        STUCK, STUCK_GOAL, achievement_tables,
    };

    fn take(harness: &mut Harness, ids: &[AchievementId]) -> TakeAchievementRewardRsp {
        let req = TakeAchievementRewardReq {
            id_list: ids.iter().map(|id| id.0).collect(),
            ..Default::default()
        };
        let ctx = harness.ctx();
        harness.run(|world, _| on_take_reward(world, &ctx, req))
    }

    fn take_goals(harness: &mut Harness, goals: &[GoalId]) -> TakeAchievementGoalRewardRsp {
        let req = TakeAchievementGoalRewardReq {
            id_list: goals.iter().map(|goal| goal.0).collect(),
            ..Default::default()
        };
        let ctx = harness.ctx();
        harness.run(|world, _| on_take_goal_reward(world, &ctx, req))
    }

    fn finished(ids: &[AchievementId]) -> Achievements {
        let mut state = Achievements::default();
        for &id in ids {
            let entry = crate::achievement::state::Entry {
                status: Status::Finished,
                finished_at_secs: 1,
            };
            state.entries.insert(id, entry);
        }
        state
    }

    #[test]
    fn merged_items_keep_non_materials_in_order_then_sum_materials_by_id() {
        let harness = Harness::new();
        let data = harness.world.resource::<GameData>().0.clone();
        let line = |item, count| ItemCount { item, count };
        let items = [
            line(ORE, 1),
            line(SWORD, 1),
            line(GEM, 5),
            line(ORE, 2),
            line(SWORD, 1),
        ];

        let params = merged(&data, &items);

        let lines: Vec<(u32, u32)> = params
            .iter()
            .map(|param| (param.item_id, param.count))
            .collect();
        assert_eq!(lines, [(SWORD.0, 1), (SWORD.0, 1), (GEM.0, 5), (ORE.0, 3)]);
    }

    #[test]
    fn a_goal_is_complete_when_every_active_achievement_of_it_is_finished() {
        let tables = achievement_tables();

        assert!(!goal_complete(&finished(&[COLLECT]), GOAL, &tables));
        assert!(goal_complete(&finished(&[COLLECT, ONE_ORE]), GOAL, &tables));
        assert!(!goal_complete(
            &finished(&[COLLECT, ONE_ORE]),
            STUCK_GOAL,
            &tables
        ));
    }

    #[test]
    fn disused_achievements_do_not_block_a_goal() {
        let tables = achievement_tables();

        assert!(tables.achievements.get(DISUSED.0).unwrap().is_disuse);
        assert!(goal_complete(&finished(&[COLLECT, ONE_ORE]), GOAL, &tables));
    }

    #[test]
    fn a_claim_grants_each_finished_achievement_and_marks_it_taken() {
        let mut harness = Harness::new();
        harness.set_entry(COLLECT, Status::Finished);
        harness.set_entry(ONE_ORE, Status::Finished);

        let rsp = take(&mut harness, &[ONE_ORE, STUCK, COLLECT]);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(rsp.id_list, [ONE_ORE.0, COLLECT.0]);
        let gems = ItemParam {
            item_id: GEM.0,
            count: 10,
            ..Default::default()
        };
        assert_eq!(rsp.item_list, [gems]);
        assert_eq!(harness.count(GEM), 10);
        let entries = harness.achievements().entries;
        assert_eq!(entries[&COLLECT].status, Status::RewardTaken);
        assert_eq!(entries[&ONE_ORE].status, Status::RewardTaken);
        let updates: Vec<AchievementUpdateNotify> = harness.sent_of();
        assert_eq!(updates.len(), 1);
        let ids: Vec<u32> = updates[0].achievement_list.iter().map(|a| a.id).collect();
        assert_eq!(ids, [ONE_ORE.0, COLLECT.0]);
    }

    #[test]
    fn claiming_again_answers_succ_with_nothing() {
        let mut harness = Harness::new();
        harness.set_entry(COLLECT, Status::Finished);
        take(&mut harness, &[COLLECT]);
        harness.sent();

        let again = take(&mut harness, &[COLLECT]);

        assert_eq!(again.retcode, Retcode::SUCC.0);
        assert!(again.id_list.is_empty());
        assert!(again.item_list.is_empty());
        assert_eq!(harness.count(GEM), 5);
        assert!(harness.sent_of::<AchievementUpdateNotify>().is_empty());
    }

    #[test]
    fn a_refused_bag_check_stops_at_that_id() {
        let mut harness = Harness::new();
        harness.set_entry(CAPPED_A, Status::Finished);
        harness.set_entry(CAPPED_B, Status::Finished);
        harness.set_entry(COLLECT, Status::Finished);

        let rsp = take(&mut harness, &[CAPPED_A, CAPPED_B, COLLECT]);

        assert_ne!(rsp.retcode, Retcode::SUCC.0);
        assert!(rsp.id_list.is_empty());
        assert_eq!(harness.count(CAPPED), 10);
        let entries = harness.achievements().entries;
        assert_eq!(entries[&CAPPED_A].status, Status::RewardTaken);
        assert_eq!(entries[&CAPPED_B].status, Status::Finished);
        assert_eq!(entries[&COLLECT].status, Status::Finished);
        let updates: Vec<AchievementUpdateNotify> = harness.sent_of();
        assert_eq!(updates[0].achievement_list[0].id, CAPPED_A.0);
    }

    #[test]
    fn a_taken_goal_is_echoed_without_a_grant() {
        let mut harness = Harness::new();
        harness.set_entry(COLLECT, Status::RewardTaken);
        harness.set_entry(ONE_ORE, Status::Finished);

        let first = take_goals(&mut harness, &[GOAL, STUCK_GOAL]);
        let again = take_goals(&mut harness, &[GOAL]);

        assert_eq!(first.retcode, Retcode::SUCC.0);
        assert_eq!(first.id_list, [GOAL.0]);
        assert_eq!(first.item_list.len(), 1);
        assert_eq!(first.item_list[0].count, 50);
        assert_eq!(again.retcode, Retcode::SUCC.0);
        assert_eq!(again.id_list, [GOAL.0]);
        assert!(again.item_list.is_empty());
        assert_eq!(harness.count(GEM), 50);
        assert!(harness.achievements().taken_goals.contains(&GOAL));
    }

    #[test]
    fn a_goal_without_a_reward_stays_untaken() {
        let mut harness = Harness::new();
        harness.set_entry(CAPPED_A, Status::Finished);
        harness.set_entry(CAPPED_B, Status::Finished);

        let rsp = take_goals(&mut harness, &[BARE_GOAL, GoalId(99)]);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert!(rsp.id_list.is_empty());
        assert!(harness.achievements().taken_goals.is_empty());
    }
}
