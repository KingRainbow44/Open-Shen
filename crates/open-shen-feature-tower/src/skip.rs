//! A period's first visit reads the last period's summary.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::item::ActionReason;
use open_shen_proto::game::ActionReasonType;
use open_shen_proto::game::tower_all_data_rsp::TowerSkipFloorState;
use open_shen_resources::{TowerScheduleRow, TowerTables};
use open_shen_types::{ItemLimitType, Retcode, RewardId};
use tracing::warn;

use crate::record::{self, TowerRecords};
use crate::{StarMask, TowerFloorId, TowerScheduleId, reward, schedule};

/// Every star condition of a level met.
const ALL_STARS: StarMask = StarMask(0b111);

/// What a period's first visit adds to `TowerAllDataRsp`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FirstVisit {
    /// The last floor index skipped; 0 when nothing was skipped.
    pub skip_to_floor_index: u32,
    /// Item id to count, summed over the skipped levels' first pass rewards.
    pub skip_rewards: BTreeMap<u32, u32>,
    pub commemorative_reward: Option<RewardId>,
}

/// 7.2's `skip_floor_state` and `skip_to_floor_index`.
///
/// `NONE` only while the tower is closed.
pub fn skip_answer(records: &TowerRecords, visit: &FirstVisit) -> (TowerSkipFloorState, u32) {
    let Some(running) = records.schedule else {
        return (TowerSkipFloorState::NONE, 0);
    };
    let skip_index = records
        .summaries
        .get(&running)
        .map_or(0, |summary| summary.skip_to_floor_index);

    let state = if skip_index == 0 {
        TowerSkipFloorState::CAN_NOT_SKIP
    } else if visit.skip_to_floor_index != 0 {
        TowerSkipFloorState::HAS_REWARD
    } else {
        TowerSkipFloorState::TAKEN_REWARD
    };

    (state, skip_index)
}

/// The last floor index this period skips, 0 for none.
pub fn skip_floor_index(tables: &TowerTables, full_star_floor_index: u32) -> u32 {
    let row = tables.skip_floors.get(full_star_floor_index);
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

/// The latest finished period past the corridor, the only one kept as a summary.
pub fn last_summary(records: &TowerRecords, entrance: &[TowerFloorId]) -> Option<TowerScheduleId> {
    let corridor = entrance.len() as u32;
    let finished = records
        .summaries
        .iter()
        .filter(|(id, _)| Some(**id) != records.schedule);

    finished
        .filter(|(_, summary)| summary.passed_corridor(corridor))
        .map(|(id, _)| *id)
        .next_back()
}

/// Once per summary: the skip its full star floor earns, then its commemorative reward.
pub(crate) fn try_skip_floor_and_grant_reward(
    world: &mut World,
    player: Entity,
) -> Result<FirstVisit, Retcode> {
    // Step 1: Find the last period's summary, once per summary.
    let data = world.resource::<GameData>().0.clone();
    let rules = *world.resource::<DailyRules>();
    let now = world.resource::<WallClock>().now();
    let tables = data.tower();
    let (sched, entrance) = record::lookup(tables, rules, now);
    // A closed tower has nothing to skip into; the next period's first visit reads the summary.
    let Some(sched) = sched else {
        return Ok(FirstVisit::default());
    };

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
    let full_star_floor_index = summary.full_star_floor_index;
    let Some(last_row) = tables.schedules.get(last_id.0) else {
        world.entity_mut(player).insert(records);
        warn!(
            "tower schedule {} of the last summary has no row",
            last_id.0
        );

        return Err(Retcode::FAIL);
    };

    // Step 2: Skip the floors the full star floor earns.
    let mut visit = FirstVisit::default();
    let filled = skip_floors(
        tables,
        &mut records,
        &sched,
        &entrance,
        full_star_floor_index,
        &mut visit,
    );

    // Step 3: Grant the skipped levels' rewards, then the commemorative one.
    world.entity_mut(player).insert(records);
    visit.skip_rewards = grant_skipped(world, player, tables, sched.row, &filled);
    visit.commemorative_reward =
        grant_commemorative(world, player, last_id, last_row.commemorative_reward);

    Ok(visit)
}

/// Fills the skipped levels with full stars and returns the levels it filled.
fn skip_floors(
    tables: &TowerTables,
    records: &mut TowerRecords,
    sched: &schedule::CurrentSchedule<'_>,
    entrance: &[TowerFloorId],
    full_star_floor_index: u32,
    visit: &mut FirstVisit,
) -> Vec<(TowerFloorId, u32)> {
    if sched.row.floor_skip == 0 {
        return Vec::new();
    }

    let skip_index = skip_floor_index(tables, full_star_floor_index);
    let lineup = schedule::lineup(entrance, Some(sched));
    let skipped = skipped_floors(&lineup, entrance, skip_index);
    if skipped.is_empty() {
        return Vec::new();
    }

    visit.skip_to_floor_index = skip_index;
    let filled = fill_stars(tables, records, &skipped);
    count_skipped(records, sched.id(), &lineup, entrance, &skipped);

    let running = records.summaries.entry(sched.id()).or_default();
    running.skip_to_floor_index = skip_index;

    filled
}

fn grant_commemorative(
    world: &mut World,
    player: Entity,
    last_id: TowerScheduleId,
    commemorative: RewardId,
) -> Option<RewardId> {
    if commemorative.0 == 0 {
        return None;
    }

    let reason = ActionReason::limited(
        ActionReasonType::TOWER_COMMEMORATIVE_REWARD,
        ItemLimitType::TOWER_MONTHLY,
    );
    if let Err(error) = reward::grant_or_mail(world, player, commemorative, reason) {
        warn!("tower schedule {} commemorative reward: {error}", last_id.0);
    }

    Some(commemorative)
}

/// The skipped levels the records lack, at three stars.
///
/// Passed levels and star chests stay.
fn fill_stars(
    tables: &TowerTables,
    records: &mut TowerRecords,
    floors: &[TowerFloorId],
) -> Vec<(TowerFloorId, u32)> {
    let mut filled = Vec::new();
    for &floor in floors {
        let record = records.floors.entry(floor).or_default();
        let Some(row) = tables.floors.get(floor.0) else {
            continue;
        };

        for index in 1..=schedule::level_count(tables, row.level_group_id) {
            if let Entry::Vacant(level) = record.levels.entry(index) {
                level.insert(ALL_STARS);
                filled.push((floor, index));
            }
        }
    }

    filled
}

/// A period's floors are summed when it ends, so skipped floors count in its summary.
fn count_skipped(
    records: &mut TowerRecords,
    sched: TowerScheduleId,
    lineup: &[TowerFloorId],
    entrance: &[TowerFloorId],
    skipped: &[TowerFloorId],
) {
    let Some(&last) = skipped.last() else {
        return;
    };

    let floor_index = schedule::floor_index(lineup, last).unwrap_or(0);
    let level_index = records
        .floors
        .get(&last)
        .map_or(0, |record| record.levels.len() as u32);
    let total_stars = records
        .floors
        .iter()
        .filter(|(floor, _)| !entrance.contains(floor))
        .map(|(_, record)| record.stars())
        .sum();

    let summary = records.summaries.entry(sched).or_default();
    let best = (summary.best_floor_index, summary.best_level_index);
    if (floor_index, level_index) > best {
        summary.best_floor_index = floor_index;
        summary.best_level_index = level_index;
    }

    summary.total_stars = total_stars;
}

/// Each filled level's first pass reward, granted or mailed.
///
/// Item id to the count of all.
fn grant_skipped(
    world: &mut World,
    player: Entity,
    tables: &TowerTables,
    sched: &TowerScheduleRow,
    levels: &[(TowerFloorId, u32)],
) -> BTreeMap<u32, u32> {
    let mut granted = BTreeMap::new();
    for &(floor, index) in levels {
        let Some(floor_row) = tables.floors.get(floor.0) else {
            continue;
        };

        let level = schedule::level_row(tables, floor_row.level_group_id, index);
        let reward_id =
            level.and_then(|level| reward::chamber_reward(tables, sched, floor_row, level));
        let Some(reward_id) = reward_id else {
            continue;
        };

        let limit = reward::item_limit(tables, floor);
        let reason = ActionReason::limited(ActionReasonType::TOWER_SKIP_FLOOR_REWARD, limit);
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

    granted
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{TowerAllDataReq, TowerAllDataRsp};
    use open_shen_resources::{Table, TowerSkipFloorRow};

    use super::*;
    use crate::record::{FloorRecord, MonthlySummary};
    use crate::testing::*;

    fn skip_row(prev_level_index: u32, cur_level_index: u32) -> TowerSkipFloorRow {
        TowerSkipFloorRow { prev_level_index, cur_level_index }
    }

    fn skip_rows() -> Table<TowerSkipFloorRow> {
        Table::from_rows("skip floors", vec![skip_row(4, 3)]).unwrap()
    }

    /// The test tower with a full star floor 4 skipping floor 3, `FLOOR_3`, on `SCHEDULE`.
    fn skipping_tables() -> TowerTables {
        let tables = tower_tables();
        let previous = tables.schedules.get(PREVIOUS_SCHEDULE).unwrap().clone();
        let current = TowerScheduleRow { floor_skip: 1, ..schedule_row(SCHEDULE) };

        TowerTables {
            schedules: Table::from_rows("schedules", vec![previous, current]).unwrap(),
            skip_floors: skip_rows(),
            ..tables
        }
    }

    /// A period that reached floor 4 and held every star up to `full_star_floor_index`.
    fn full_stars(full_star_floor_index: u32) -> MonthlySummary {
        MonthlySummary { full_star_floor_index, ..summary(4, 3) }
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
        let req = TowerAllDataReq { is_interact: true, ..TowerAllDataReq::default() };
        harness.request(req)
    }

    #[test]
    fn the_row_of_last_periods_full_star_floor_names_the_last_floor_skipped() {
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
    fn the_first_visit_after_a_full_star_floor_the_table_names_skips_its_floors() {
        let mut harness = Harness::new();
        harness.set_tower(skipping_tables());
        set_summary(&mut harness, PREVIOUS_SCHEDULE, full_stars(4));

        let rsp = visit(&mut harness);

        let skipped = &records(&harness).floors[&TowerFloorId(FLOOR_3)];
        let levels: Vec<_> = skipped.levels.values().copied().collect();
        assert_eq!(levels, [ALL_STARS; 3]);
        assert_eq!(skipped.star_reward_progress, 0);
        assert_eq!(rsp.skip_to_floor_index, 3);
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
        set_summary(&mut harness, PREVIOUS_SCHEDULE, full_stars(4));

        let rsp = visit(&mut harness);

        let room_and_two_passes = 50 + 5 + 5;
        let granted: BTreeMap<_, _> = rsp.skip_floor_granted_reward_item_map.into_iter().collect();
        assert_eq!(granted, BTreeMap::from([(GEM.0, room_and_two_passes)]));
        assert_eq!(harness.count(GEM), room_and_two_passes);
    }

    #[test]
    fn a_full_star_floor_the_table_does_not_name_skips_nothing() {
        let mut harness = Harness::new();
        harness.set_tower(skipping_tables());
        set_summary(&mut harness, PREVIOUS_SCHEDULE, full_stars(3));

        let rsp = visit(&mut harness);

        assert_eq!(rsp.skip_to_floor_index, 0);
        assert_eq!(rsp.skip_floor_state, TowerSkipFloorState::CAN_NOT_SKIP);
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
        set_summary(&mut harness, PREVIOUS_SCHEDULE, full_stars(4));
        visit(&mut harness);
        harness
            .world
            .get_mut::<TowerRecords>(harness.player)
            .unwrap()
            .first_interact_done = false;

        let again = visit(&mut harness);

        assert!(again.is_first_interact);
        assert_eq!(again.skip_floor_state, TowerSkipFloorState::TAKEN_REWARD);
        assert_eq!(harness.count(GEM), 60);
    }

    #[test]
    fn a_later_answer_of_a_skipped_period_sends_taken_reward_and_the_floor() {
        let mut harness = Harness::new();
        harness.set_tower(skipping_tables());
        set_summary(&mut harness, PREVIOUS_SCHEDULE, full_stars(4));
        visit(&mut harness);

        let later = visit(&mut harness);

        assert!(!later.is_first_interact);
        assert_eq!(later.skip_floor_state, TowerSkipFloorState::TAKEN_REWARD);
        assert_eq!(later.skip_to_floor_index, 3);
        assert!(later.skip_floor_granted_reward_item_map.is_empty());
        let running = &records(&harness).summaries[&TowerScheduleId(SCHEDULE)];
        assert_eq!(running.skip_to_floor_index, 3);
    }

    #[test]
    fn a_later_answer_of_a_period_without_a_skip_sends_can_not_skip() {
        let mut harness = Harness::new();
        harness.set_tower(skipping_tables());
        set_summary(&mut harness, PREVIOUS_SCHEDULE, summary(4, 3));
        visit(&mut harness);

        let later = visit(&mut harness);

        assert_eq!(later.skip_floor_state, TowerSkipFloorState::CAN_NOT_SKIP);
        assert_eq!(later.skip_to_floor_index, 0);
    }

    #[test]
    fn the_answer_reads_the_running_periods_skip_not_the_last_ones() {
        let mut harness = Harness::new();
        harness.set_tower(skipping_tables());
        let skipped_last_period = MonthlySummary { skip_to_floor_index: 3, ..summary(4, 3) };
        set_summary(&mut harness, PREVIOUS_SCHEDULE, skipped_last_period);
        visit(&mut harness);

        let later = visit(&mut harness);

        assert_eq!(later.skip_floor_state, TowerSkipFloorState::CAN_NOT_SKIP);
        assert_eq!(later.skip_to_floor_index, 0);
    }

    #[test]
    fn a_look_before_the_periods_first_visit_sends_can_not_skip() {
        let mut harness = Harness::new();
        harness.set_tower(skipping_tables());
        set_summary(&mut harness, PREVIOUS_SCHEDULE, full_stars(4));

        let looked: TowerAllDataRsp = harness.request(TowerAllDataReq::default());

        assert_eq!(looked.skip_floor_state, TowerSkipFloorState::CAN_NOT_SKIP);
        assert_eq!(looked.skip_to_floor_index, 0);
        let previous = &records(&harness).summaries[&TowerScheduleId(PREVIOUS_SCHEDULE)];
        assert!(!previous.interacted);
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

    #[test]
    fn a_best_floor_short_of_full_stars_skips_nothing() {
        let mut harness = Harness::new();
        harness.set_tower(skipping_tables());
        set_summary(&mut harness, PREVIOUS_SCHEDULE, summary(4, 3));

        let rsp = visit(&mut harness);

        assert_eq!(rsp.skip_to_floor_index, 0);
        assert_eq!(harness.count(GEM), 0);
    }

    #[test]
    fn a_schedule_without_the_floor_skip_switch_skips_nothing() {
        let mut harness = Harness::new();
        harness.set_tower(TowerTables { skip_floors: skip_rows(), ..tower_tables() });
        set_summary(&mut harness, PREVIOUS_SCHEDULE, full_stars(4));

        let rsp = visit(&mut harness);

        assert_eq!(rsp.skip_to_floor_index, 0);
        assert_eq!(harness.count(GEM), 0);
    }

    #[test]
    fn a_skip_keeps_levels_already_passed_and_pays_only_the_others() {
        let mut harness = Harness::new();
        harness.set_tower(skipping_tables());
        set_summary(&mut harness, PREVIOUS_SCHEDULE, full_stars(4));
        let one_star = StarMask(0b001);
        let passed = FloorRecord {
            levels: BTreeMap::from([(1, one_star)]),
            star_reward_progress: 0,
        };

        harness
            .world
            .get_mut::<TowerRecords>(harness.player)
            .unwrap()
            .floors
            .insert(TowerFloorId(FLOOR_3), passed);

        let rsp = visit(&mut harness);

        let skipped = &records(&harness).floors[&TowerFloorId(FLOOR_3)];
        let levels: Vec<_> = skipped.levels.values().copied().collect();
        assert_eq!(levels, [one_star, ALL_STARS, ALL_STARS]);
        let two_passes = 5 + 5;
        let granted: BTreeMap<_, _> = rsp.skip_floor_granted_reward_item_map.into_iter().collect();
        assert_eq!(granted, BTreeMap::from([(GEM.0, two_passes)]));
        assert_eq!(harness.count(GEM), two_passes);
    }

    #[test]
    fn a_skip_counts_its_floors_in_the_running_periods_summary() {
        let mut harness = Harness::new();
        harness.set_tower(skipping_tables());
        set_summary(&mut harness, PREVIOUS_SCHEDULE, full_stars(4));

        visit(&mut harness);

        let running = &records(&harness).summaries[&TowerScheduleId(SCHEDULE)];
        let best = (running.best_floor_index, running.best_level_index);
        assert_eq!(best, (3, 3));
        assert_eq!(running.total_stars, 9);
    }

    #[test]
    fn a_reward_the_limit_refuses_is_left_out_of_the_skip_map() {
        let mut harness = Harness::new();
        harness.set_tower_capping(skipping_tables(), FIRST_PASS);
        set_summary(&mut harness, PREVIOUS_SCHEDULE, full_stars(4));

        let rsp = visit(&mut harness);

        let room_and_one_pass = 50 + 5;
        let granted: BTreeMap<_, _> = rsp.skip_floor_granted_reward_item_map.into_iter().collect();
        assert_eq!(granted, BTreeMap::from([(GEM.0, room_and_one_pass)]));
        assert_eq!(harness.count(GEM), room_and_one_pass);
    }

    #[test]
    fn a_visit_while_the_tower_is_closed_leaves_the_summary_for_the_next_period() {
        let mut harness = Harness::new();
        harness.set_tower(skipping_tables());
        set_summary(&mut harness, PREVIOUS_SCHEDULE, full_stars(4));
        harness.set_now(at("2026-12-20 04:00:00"));

        let rsp = visit(&mut harness);

        assert_eq!(rsp.skip_floor_state, TowerSkipFloorState::NONE);
        let previous = &records(&harness).summaries[&TowerScheduleId(PREVIOUS_SCHEDULE)];
        assert!(!previous.interacted);
        assert_eq!(harness.count(GEM), 0);
    }

    #[test]
    fn a_last_period_without_its_schedule_row_grants_nothing() {
        let mut harness = Harness::new();
        harness.set_tower(skipping_tables());
        set_summary(&mut harness, SCHEDULE + 5, full_stars(4));

        let failed = visit(&mut harness);

        assert_eq!(failed.retcode, Retcode::FAIL.0);
        assert_eq!(harness.count(GEM), 0);
        assert!(
            !records(&harness)
                .floors
                .contains_key(&TowerFloorId(FLOOR_3))
        );
    }
}
