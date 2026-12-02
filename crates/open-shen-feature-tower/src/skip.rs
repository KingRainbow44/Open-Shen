//! Official `trySkipFloorAndGrantReward`: a period's first visit reads the last period's summary.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::item::ActionReason;
use open_shen_proto::game::ActionReasonType;
use open_shen_resources::{TowerScheduleRow, TowerTables};
use open_shen_types::{ItemLimitType, Retcode, RewardId};
use tracing::warn;

use crate::record::{self, FloorRecord, TowerRecords};
use crate::{StarMask, TowerFloorId, TowerScheduleId, reward, schedule};

/// Every star condition of a level met.
const ALL_STARS: StarMask = StarMask(0b111);

/// What a period's first visit adds to `TowerAllDataRsp`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FirstVisit {
    /// The floor index the period starts on; 0 when nothing was skipped.
    pub skip_to_floor_index: u32,
    /// Item id to count, summed over the skipped levels' first pass rewards.
    pub skip_rewards: BTreeMap<u32, u32>,
    pub commemorative_reward: Option<RewardId>,
}

/// Official `findSkipFloorIndex`: the last floor index this period skips, 0 for none.
pub fn skip_floor_index(tables: &TowerTables, best_floor_index: u32) -> u32 {
    let row = tables.skip_floors.get(best_floor_index);
    row.map_or(0, |row| row.cur_level_index)
}

/// The lineup up to `skip_index`, the entrance floors left out.
pub fn skipped_floors(
    lineup: &[TowerFloorId],
    entrance: &[TowerFloorId],
    skip_index: u32,
) -> Vec<TowerFloorId> {
    lineup
        .iter()
        .take(skip_index as usize)
        .filter(|floor| !entrance.contains(floor))
        .copied()
        .collect()
}

/// The latest finished period past the corridor; official keeps a summary for no other.
pub fn last_summary(records: &TowerRecords, entrance: &[TowerFloorId]) -> Option<TowerScheduleId> {
    let corridor = entrance.len() as u32;
    let finished = records
        .summaries
        .iter()
        .filter(|(id, _)| Some(**id) != records.schedule);
    finished
        .filter(|(_, summary)| summary.best_floor_index > corridor && summary.best_level_index != 0)
        .map(|(id, _)| *id)
        .next_back()
}

/// Once per summary: the floors its best floor skips, then its schedule's commemorative reward.
pub(crate) fn try_skip_floor_and_grant_reward(
    world: &mut World,
    player: Entity,
) -> Result<FirstVisit, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let rules = *world.resource::<DailyRules>();
    let now = world.resource::<WallClock>().now();
    let tables = data.tower();
    let (sched, entrance) = record::lookup(tables, rules, now);

    let mut records = world
        .get::<TowerRecords>(player)
        .cloned()
        .unwrap_or_default();
    let Some(last_id) = last_summary(&records, &entrance) else {
        return Ok(FirstVisit::default());
    };
    let summary = records
        .summaries
        .get_mut(&last_id)
        .expect("last_summary names a kept summary");
    if summary.interacted {
        return Ok(FirstVisit::default());
    }

    summary.interacted = true;

    let skip_index = skip_floor_index(tables, summary.best_floor_index);
    let lineup = schedule::lineup(&entrance, sched.as_ref());
    let skipped = skipped_floors(&lineup, &entrance, skip_index);
    for floor in &skipped {
        fill_stars(tables, *floor, records.floors.entry(*floor).or_default());
    }
    world.entity_mut(player).insert(records);

    let mut visit = FirstVisit::default();
    if let Some(sched) = &sched
        && !skipped.is_empty()
    {
        visit.skip_to_floor_index = skip_index + 1;
        visit.skip_rewards = grant_skipped(world, player, tables, sched.row, &skipped);
    }

    let Some(last_row) = tables.schedules.get(last_id.0) else {
        warn!(
            "tower schedule {} of the last summary has no row",
            last_id.0
        );
        return Err(Retcode::FAIL);
    };
    let commemorative = last_row.commemorative_reward;
    if commemorative.0 != 0 {
        let reason = ActionReason::limited(
            ActionReasonType::TOWER_COMMEMORATIVE_REWARD,
            ItemLimitType::TOWER_MONTHLY,
        );
        if let Err(error) = reward::grant_or_mail(world, player, commemorative, reason) {
            warn!("tower schedule {} commemorative reward: {error}", last_id.0);
        }
        visit.commemorative_reward = Some(commemorative);
    }

    Ok(visit)
}

/// Every level of a skipped floor at three stars; the star chests stay to be claimed.
fn fill_stars(tables: &TowerTables, floor: TowerFloorId, record: &mut FloorRecord) {
    let Some(row) = tables.floors.get(floor.0) else {
        return;
    };
    for index in 1..=schedule::level_count(tables, row.level_group_id) {
        record.levels.insert(index, ALL_STARS);
    }
}

/// Each skipped level's first pass reward, granted or mailed; item id to the count of all.
fn grant_skipped(
    world: &mut World,
    player: Entity,
    tables: &TowerTables,
    sched: &TowerScheduleRow,
    floors: &[TowerFloorId],
) -> BTreeMap<u32, u32> {
    let mut granted = BTreeMap::new();
    for &floor in floors {
        let Some(floor_row) = tables.floors.get(floor.0) else {
            continue;
        };
        let limit = reward::item_limit(tables, floor);
        let reason = ActionReason::limited(ActionReasonType::TOWER_SKIP_FLOOR_REWARD, limit);

        let group = floor_row.level_group_id;
        for index in 1..=schedule::level_count(tables, group) {
            let level = schedule::level_row(tables, group, index);
            let reward_id =
                level.and_then(|level| reward::chamber_reward(tables, sched, floor_row, level));
            let Some(reward_id) = reward_id else {
                continue;
            };
            match reward::grant_or_mail(world, player, reward_id, reason) {
                Ok(lines) => {
                    for line in lines {
                        let count: &mut u32 = granted.entry(line.item.0).or_default();
                        *count = count.saturating_add(line.count);
                    }
                }
                Err(error) => warn!("tower floor {} skip reward: {error}", floor.0),
            }
        }
    }

    granted
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::tower_all_data_rsp::TowerSkipFloorState;
    use open_shen_proto::game::{TowerAllDataReq, TowerAllDataRsp};
    use open_shen_resources::{Table, TowerSkipFloorRow};

    use super::*;
    use crate::record::MonthlySummary;
    use crate::testing::*;

    fn skip_row(prev_level_index: u32, cur_level_index: u32) -> TowerSkipFloorRow {
        TowerSkipFloorRow {
            prev_level_index,
            cur_level_index,
        }
    }

    /// The test tower with a best floor 4 skipping floor 3, `FLOOR_3`.
    fn skipping_tables() -> TowerTables {
        TowerTables {
            skip_floors: Table::from_rows("skip floors", vec![skip_row(4, 3)]).unwrap(),
            ..tower_tables()
        }
    }

    fn summary(best_floor_index: u32, best_level_index: u32) -> MonthlySummary {
        MonthlySummary {
            best_floor_index,
            best_level_index,
            ..MonthlySummary::default()
        }
    }

    fn set_summary(harness: &mut Harness, schedule_id: u32, summary: MonthlySummary) {
        let mut records = harness
            .world
            .get_mut::<TowerRecords>(harness.player)
            .unwrap();
        records
            .summaries
            .insert(TowerScheduleId(schedule_id), summary);
    }

    fn records(harness: &Harness) -> TowerRecords {
        harness
            .world
            .get::<TowerRecords>(harness.player)
            .cloned()
            .unwrap()
    }

    fn visit(harness: &mut Harness) -> TowerAllDataRsp {
        let req = TowerAllDataReq {
            is_interact: true,
            ..TowerAllDataReq::default()
        };
        harness.request(req)
    }

    #[test]
    fn the_row_of_last_periods_best_floor_names_the_last_floor_skipped() {
        let tables = TowerTables {
            skip_floors: Table::from_rows("skip", vec![skip_row(11, 9), skip_row(12, 10)]).unwrap(),
            ..TowerTables::default()
        };

        assert_eq!(skip_floor_index(&tables, 12), 10);
        assert_eq!(skip_floor_index(&tables, 11), 9);
        assert_eq!(skip_floor_index(&tables, 10), 0);
    }

    #[test]
    fn a_skip_leaves_out_the_entrance_floors() {
        let lineup = [FLOOR_1, FLOOR_2, FLOOR_3, FLOOR_4].map(TowerFloorId);
        let entrance = &lineup[..2];

        assert_eq!(
            skipped_floors(&lineup, entrance, 3),
            [TowerFloorId(FLOOR_3)]
        );
        assert!(skipped_floors(&lineup, entrance, 2).is_empty());
        assert_eq!(skipped_floors(&lineup, entrance, 12), &lineup[2..]);
    }

    #[test]
    fn the_last_summary_is_the_latest_finished_period_past_the_corridor() {
        let entrance = [FLOOR_1, FLOOR_2].map(TowerFloorId);
        let records = TowerRecords {
            schedule: Some(TowerScheduleId(4)),
            summaries: [
                (TowerScheduleId(1), summary(4, 3)),
                (TowerScheduleId(2), summary(2, 3)),
                (TowerScheduleId(3), summary(3, 0)),
                (TowerScheduleId(4), summary(4, 3)),
            ]
            .into(),
            ..TowerRecords::default()
        };

        assert_eq!(last_summary(&records, &entrance), Some(TowerScheduleId(1)));
    }

    #[test]
    fn the_first_visit_after_a_best_floor_the_table_names_skips_its_floors() {
        let mut harness = Harness::new();
        harness.set_tower(skipping_tables());
        set_summary(&mut harness, PREVIOUS_SCHEDULE, summary(4, 3));

        let rsp = visit(&mut harness);

        let skipped = &records(&harness).floors[&TowerFloorId(FLOOR_3)];
        let levels: Vec<_> = skipped.levels.values().copied().collect();
        assert_eq!(levels, [ALL_STARS; 3]);
        assert_eq!(skipped.star_reward_progress, 0);
        assert_eq!(rsp.skip_to_floor_index, 4);
        assert_eq!(rsp.skip_floor_state, TowerSkipFloorState::HAS_REWARD);
        let floors: Vec<_> = rsp
            .tower_floor_record_list
            .iter()
            .map(|record| record.floor_id)
            .collect();
        assert!(floors.contains(&FLOOR_4));
    }

    #[test]
    fn a_skip_grants_each_skipped_levels_first_pass_reward() {
        let mut harness = Harness::new();
        harness.set_tower(skipping_tables());
        set_summary(&mut harness, PREVIOUS_SCHEDULE, summary(4, 3));

        let rsp = visit(&mut harness);

        let room_and_two_passes = 50 + 5 + 5;
        let granted: BTreeMap<_, _> = rsp.skip_floor_granted_reward_item_map.into_iter().collect();
        assert_eq!(granted, BTreeMap::from([(GEM.0, room_and_two_passes)]));
        assert_eq!(harness.count(GEM), room_and_two_passes);
    }

    #[test]
    fn a_best_floor_the_table_does_not_name_skips_nothing() {
        let mut harness = Harness::new();
        harness.set_tower(skipping_tables());
        set_summary(&mut harness, PREVIOUS_SCHEDULE, summary(3, 3));

        let rsp = visit(&mut harness);

        assert_eq!(rsp.skip_to_floor_index, 0);
        assert_eq!(rsp.skip_floor_state, TowerSkipFloorState::NONE);
        assert!(
            !records(&harness)
                .floors
                .contains_key(&TowerFloorId(FLOOR_3))
        );
        assert_eq!(harness.count(GEM), 0);
    }

    #[test]
    fn a_summary_is_read_by_one_first_visit_only() {
        let mut harness = Harness::new();
        harness.set_tower(skipping_tables());
        set_summary(&mut harness, PREVIOUS_SCHEDULE, summary(4, 3));
        visit(&mut harness);
        harness
            .world
            .get_mut::<TowerRecords>(harness.player)
            .unwrap()
            .first_interact_done = false;

        let again = visit(&mut harness);

        assert!(again.is_first_interact);
        assert_eq!(again.skip_to_floor_index, 0);
        assert_eq!(harness.count(GEM), 60);
    }

    #[test]
    fn the_first_visit_grants_the_last_periods_commemorative_reward() {
        let mut harness = Harness::new();
        let mut tables = tower_tables();
        let mut previous = tables.schedules.get(PREVIOUS_SCHEDULE).unwrap().clone();
        previous.commemorative_reward = GROUP_STARS_9;
        tables.schedules =
            Table::from_rows("schedules", vec![previous, schedule_row(SCHEDULE)]).unwrap();
        harness.set_tower(tables);
        set_summary(&mut harness, PREVIOUS_SCHEDULE, summary(3, 1));

        let rsp = visit(&mut harness);

        assert_eq!(rsp.commemorative_reward_id, GROUP_STARS_9.0);
        assert_eq!(harness.count(GEM), 100);
    }

    #[test]
    fn a_last_period_without_its_schedule_row_fails_one_first_visit() {
        let mut harness = Harness::new();
        let unknown_schedule = SCHEDULE + 5;
        set_summary(&mut harness, unknown_schedule, summary(4, 3));

        let failed = visit(&mut harness);
        let again = visit(&mut harness);

        assert_eq!(failed.retcode, Retcode::FAIL.0);
        assert!(failed.is_first_interact);
        assert_eq!(again.retcode, 0);
        assert!(again.is_first_interact);
        assert!(records(&harness).first_interact_done);
    }
}
