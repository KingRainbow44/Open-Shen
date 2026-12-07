//! Floor star chests and first pass rewards: the reward group row first, then the floor or level.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{self, ActionReason};
use open_shen_proto::game::{
    ActionReasonType, TowerGetFloorStarRewardReq, TowerGetFloorStarRewardRsp,
};
use open_shen_resources::formula::reward::{self, RewardError};
use open_shen_resources::{
    ResourcePack, TowerFloorRow, TowerLevelRow, TowerScheduleRow, TowerTables,
};
use open_shen_types::{ItemCount, ItemId, ItemLimitType, Retcode, RewardId};
use tracing::warn;

use crate::record::{FloorRecord, TowerRecords};
use crate::{TowerFloorId, handlers, schedule};

/// The stars each floor chest needs, where a chest's index is its position plus one.
pub const STAR_TIERS: [u32; 3] = [3, 6, 9];

/// The mail a reward the bag refuses goes out as.
const OVERFLOW_MAIL: &str = "CONST_VALUE_TOWER_OVERFLOW_FIRST_PASS";

/// Grants a tower reward or sends the overflow mail, returning the items given, none if refused.
pub(crate) fn grant_or_mail(
    world: &mut World,
    player: Entity,
    reward_id: RewardId,
    reason: ActionReason,
) -> Result<Vec<ItemCount>, RewardError> {
    let data = world.resource::<GameData>().0.clone();
    let lines = reward::items(&data, reward_id)?;
    if !item::check_and_record_reward(world, player, reward_id, reason.item_limit) {
        return Ok(Vec::new());
    }

    let mail = data.item().const_values.u32(OVERFLOW_MAIL).unwrap_or(0);
    item::grant_or_send_mail(world, player, &lines, mail, reason);

    Ok(lines)
}

/// Picked for both a first pass and a floor's star chests.
pub(crate) fn item_limit(tables: &TowerTables, floor: TowerFloorId) -> ItemLimitType {
    if schedule::entrance(tables).contains(&floor) {
        ItemLimitType::TOWER_REWARD
    } else {
        ItemLimitType::TOWER_MONTHLY
    }
}

/// The `tier`-star chest (3, 6 or 9) of a floor in a schedule.
pub fn star_reward(
    tables: &TowerTables,
    sched: &TowerScheduleRow,
    floor: &TowerFloorRow,
    tier: u32,
) -> Option<RewardId> {
    let group = tables.rewards.get((sched.reward_group, floor.floor_index));
    let (from_group, from_floor) = match tier {
        3 => (
            group.map(|row| row.reward_id_3_stars),
            floor.reward_id_three_stars,
        ),
        6 => (
            group.map(|row| row.reward_id_6_stars),
            floor.reward_id_six_stars,
        ),
        9 => (
            group.map(|row| row.reward_id_9_stars),
            floor.reward_id_nine_stars,
        ),
        _ => return None,
    };

    first_set(from_group, from_floor)
}

/// The first pass reward of a level in a schedule.
pub fn chamber_reward(
    tables: &TowerTables,
    sched: &TowerScheduleRow,
    floor: &TowerFloorRow,
    level: &TowerLevelRow,
) -> Option<RewardId> {
    let group = tables.rewards.get((sched.reward_group, floor.floor_index));
    let room = level.level_index.checked_sub(1).and_then(|index| {
        let rooms = &group?.reward_id_room;
        rooms.get(index as usize).copied()
    });

    first_set(room, level.first_pass_reward_id)
}

fn first_set(preferred: Option<RewardId>, fallback: RewardId) -> Option<RewardId> {
    [preferred.unwrap_or_default(), fallback]
        .into_iter()
        .find(|reward| reward.0 != 0)
}

/// Every reached chest whose index is above the progress.
pub fn claim_star_rewards(
    world: &mut World,
    player: Entity,
    floor_id: TowerFloorId,
) -> Result<(), Retcode> {
    let Some(records) = world.get::<TowerRecords>(player).cloned() else {
        return Err(Retcode::TOWER_NOT_OPEN);
    };

    let Some(schedule_id) = records.schedule else {
        return Err(Retcode::TOWER_NOT_OPEN);
    };

    let data = world.resource::<GameData>().0.clone();
    let tables = data.tower();
    let floor = tables
        .floors
        .get(floor_id.0)
        .ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let Some(record) = records.floors.get(&floor_id) else {
        return Err(Retcode::TOWER_FLOOR_NOT_OPEN);
    };

    let sched = tables
        .schedules
        .get(schedule_id.0)
        .ok_or(Retcode::NOT_FOUND_CONFIG)?;

    // Step 1: Collect the chests the stars reach.
    let (mut rewards, progress) = reached_chests(tables, sched, floor, record)?;

    // Step 2: Check, record and grant.
    let items = merged_items(&data, &rewards).map_err(|error| {
        warn!("tower floor {} star chest: {error}", floor_id.0);
        Retcode::NOT_FOUND_CONFIG
    })?;

    let limit = item_limit(tables, floor_id);
    let reason = ActionReason::limited(ActionReasonType::TOWER_FLOOR_STAR_REWARD, limit);
    item::check_grant(world, player, &items, reason).map_err(|code| Retcode(code.0))?;

    let mut entity = world.entity_mut(player);
    let mut records = entity.entry::<TowerRecords>().or_default().into_mut();
    if let Some(record) = records.floors.get_mut(&floor_id) {
        record.star_reward_progress = progress;
    }

    handlers::notify_floor_records(world, player, &[floor_id]);
    rewards.retain(|&reward_id| item::check_and_record_reward(world, player, reward_id, limit));
    let items = merged_items(&data, &rewards).unwrap_or_default();
    item::grant(world, player, &items, reason);

    Ok(())
}

/// The rewards of the chests the record's stars reach, and the chest index it now stands at.
fn reached_chests(
    tables: &TowerTables,
    sched: &TowerScheduleRow,
    floor: &TowerFloorRow,
    record: &FloorRecord,
) -> Result<(Vec<RewardId>, u32), Retcode> {
    let stars = record.stars();
    let reached = STAR_TIERS
        .into_iter()
        .zip(1..)
        .filter(|&(tier, index)| index > record.star_reward_progress && tier <= stars);
    let mut rewards = Vec::new();
    let mut progress = record.star_reward_progress;
    for (tier, index) in reached {
        rewards.push(star_reward(tables, sched, floor, tier).ok_or(Retcode::NOT_FOUND_CONFIG)?);
        progress = index;
    }

    if rewards.is_empty() {
        return Err(Retcode::TOWER_NO_FLOOR_STAR_RECORD);
    }

    Ok((rewards, progress))
}

/// The rewards' items, each item summed over them.
fn merged_items(data: &ResourcePack, rewards: &[RewardId]) -> Result<Vec<ItemCount>, RewardError> {
    let mut merged: BTreeMap<ItemId, u32> = BTreeMap::new();
    for &reward_id in rewards {
        for line in reward::items(data, reward_id)? {
            let count = merged.entry(line.item).or_default();
            *count = count.saturating_add(line.count);
        }
    }

    Ok(merged
        .into_iter()
        .map(|(item, count)| ItemCount { item, count })
        .collect())
}

pub(crate) fn on_floor_star_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TowerGetFloorStarRewardReq,
) -> TowerGetFloorStarRewardRsp {
    let retcode = claim_star_rewards(world, ctx.player, TowerFloorId(req.floor_id))
        .err()
        .unwrap_or(Retcode::SUCC);
    TowerGetFloorStarRewardRsp {
        retcode: retcode.0,
        floor_id: req.floor_id,
        ..TowerGetFloorStarRewardRsp::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::TowerFloorRecordChangeNotify;

    use super::*;
    use crate::StarMask;
    use crate::record::FloorRecord;
    use crate::testing::*;

    fn rows(tables: &TowerTables, floor_id: u32) -> (TowerScheduleRow, TowerFloorRow) {
        let sched = tables.schedules.get(SCHEDULE).unwrap().clone();
        (sched, tables.floors.get(floor_id).unwrap().clone())
    }

    fn give_stars(harness: &mut Harness, floor_id: u32, masks: &[u8]) {
        let levels = masks
            .iter()
            .zip(1..)
            .map(|(&mask, index)| (index, StarMask(mask)))
            .collect();
        let record = FloorRecord { levels, star_reward_progress: 0 };
        let mut records = harness
            .world
            .get_mut::<TowerRecords>(harness.player)
            .unwrap();
        records.floors.insert(TowerFloorId(floor_id), record);
    }

    fn progress(harness: &Harness, floor_id: u32) -> u32 {
        let records = harness.world.get::<TowerRecords>(harness.player).unwrap();
        records.floors[&TowerFloorId(floor_id)].star_reward_progress
    }

    #[test]
    fn an_entrance_floor_pays_under_tower_reward_and_a_schedule_floor_under_tower_monthly() {
        let tables = tower_tables();

        let entrance = item_limit(&tables, TowerFloorId(FLOOR_2));
        let monthly = item_limit(&tables, TowerFloorId(FLOOR_3));

        assert_eq!(entrance, ItemLimitType::TOWER_REWARD);
        assert_eq!(monthly, ItemLimitType::TOWER_MONTHLY);
    }

    #[test]
    fn the_reward_group_row_wins_over_the_floor_row() {
        let tables = tower_tables();
        let (sched, floor) = rows(&tables, FLOOR_3);

        let chests = STAR_TIERS.map(|tier| star_reward(&tables, &sched, &floor, tier));

        assert_eq!(
            chests,
            [
                Some(GROUP_STARS_3),
                Some(GROUP_STARS_6),
                Some(GROUP_STARS_9)
            ]
        );
        assert_eq!(star_reward(&tables, &sched, &floor, 4), None);
    }

    #[test]
    fn a_floor_without_a_group_row_uses_its_own_chests() {
        let tables = tower_tables();
        let (mut sched, floor) = rows(&tables, FLOOR_3);
        sched.reward_group = 9;

        let chests = STAR_TIERS.map(|tier| star_reward(&tables, &sched, &floor, tier));

        assert_eq!(chests, [Some(FLOOR_STARS_3), Some(FLOOR_STARS_6), None]);
    }

    #[test]
    fn the_chamber_reward_reads_the_group_room_then_the_level() {
        let tables = tower_tables();
        let (sched, floor) = rows(&tables, FLOOR_3);
        let level = |index| {
            let id = floor.level_group_id * 100 + index;
            tables.levels.get(id).unwrap().clone()
        };

        assert_eq!(
            chamber_reward(&tables, &sched, &floor, &level(1)),
            Some(GROUP_ROOM_1)
        );
        assert_eq!(
            chamber_reward(&tables, &sched, &floor, &level(2)),
            Some(FIRST_PASS)
        );
    }

    #[test]
    fn claiming_star_rewards_drains_every_reached_tier() {
        let mut harness = Harness::new();
        give_stars(&mut harness, FLOOR_3, &[0b111, 0b011, 0b001]);

        let claimed = claim_star_rewards(&mut harness.world, harness.player, TowerFloorId(FLOOR_3));

        assert_eq!(claimed, Ok(()));
        assert_eq!(harness.count(GEM), 11);
        assert_eq!(progress(&harness, FLOOR_3), 2);
        let notify = harness.sent_of::<TowerFloorRecordChangeNotify>();
        let record = &notify[0].tower_floor_record_list[0];
        assert_eq!(
            (record.floor_id, record.floor_star_reward_progress),
            (FLOOR_3, 2)
        );
    }

    #[test]
    fn a_claimed_tier_is_never_granted_twice() {
        let mut harness = Harness::new();
        give_stars(&mut harness, FLOOR_3, &[0b111, 0b111, 0b111]);
        let floor = TowerFloorId(FLOOR_3);

        let first = claim_star_rewards(&mut harness.world, harness.player, floor);
        let second = claim_star_rewards(&mut harness.world, harness.player, floor);

        assert_eq!(first, Ok(()));
        assert_eq!(second, Err(Retcode::TOWER_NO_FLOOR_STAR_RECORD));
        assert_eq!(harness.count(GEM), 111);
        assert_eq!(progress(&harness, FLOOR_3), 3);
    }

    #[test]
    fn a_claim_below_three_stars_or_without_a_record_is_refused() {
        let mut harness = Harness::new();
        give_stars(&mut harness, FLOOR_3, &[0b011]);

        let short = claim_star_rewards(&mut harness.world, harness.player, TowerFloorId(FLOOR_3));
        let unopened =
            claim_star_rewards(&mut harness.world, harness.player, TowerFloorId(FLOOR_4));
        let unknown = claim_star_rewards(&mut harness.world, harness.player, TowerFloorId(404));

        assert_eq!(short, Err(Retcode::TOWER_NO_FLOOR_STAR_RECORD));
        assert_eq!(unopened, Err(Retcode::TOWER_FLOOR_NOT_OPEN));
        assert_eq!(unknown, Err(Retcode::NOT_FOUND_CONFIG));
        assert_eq!(harness.count(GEM), 0);
    }

    #[test]
    fn a_tier_with_no_reward_row_claims_nothing() {
        let mut harness = Harness::new();
        give_stars(&mut harness, FLOOR_4, &[0b111]);

        let claimed = claim_star_rewards(&mut harness.world, harness.player, TowerFloorId(FLOOR_4));

        assert_eq!(claimed, Err(Retcode::NOT_FOUND_CONFIG));
        assert_eq!(progress(&harness, FLOOR_4), 0);
    }
}
