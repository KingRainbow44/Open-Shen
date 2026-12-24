//! Which schedule is current, when it changes and which floors may be entered.

use open_shen_player_core::basic::daily::DailyRules;
use open_shen_resources::{TowerLevelRow, TowerScheduleRow, TowerTables};
use open_shen_types::{LocalWindow, Retcode, SeasonRow, UnixMillis, current_season, next_season};

use crate::record::TowerRecords;
use crate::{TowerFloorId, TowerScheduleId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CurrentSchedule<'a> {
    pub row: &'a TowerScheduleRow,
    /// How often the row ran before, 0 on its own dates.
    pub repeat: u32,
    /// The first detail's open time, or the override's start.
    pub start: UnixMillis,
    pub close: UnixMillis,
    /// Every floor of the schedule in floor index order, with the open time of its detail.
    pub floors: Vec<(TowerFloorId, UnixMillis)>,
    /// How many of `floors` are open at the time `current` was asked about.
    pub open_floors: usize,
}

impl CurrentSchedule<'_> {
    pub fn id(&self) -> TowerScheduleId {
        TowerScheduleId(self.row.schedule_id)
    }

    /// 0 while no schedule floor is open.
    pub fn last_open_index(&self, entrance: &[TowerFloorId]) -> u32 {
        if self.open_floors == 0 {
            return 0;
        }
        (entrance.len() + self.open_floors) as u32
    }
}

/// The schedule open at `now`: an override window first, else the excel's season.
pub fn current(
    tables: &TowerTables,
    rules: DailyRules,
    now: UnixMillis,
) -> Option<CurrentSchedule<'_>> {
    let pinned = tables
        .overrides
        .iter()
        .filter(|pin| pin.start <= now && now < pin.end)
        .filter_map(|pin| Some((pin, tables.schedules.get(pin.schedule_id)?)))
        .filter(|(_, row)| !row.schedules.is_empty())
        .max_by_key(|(_, row)| row.schedule_id);
    if let Some((pin, row)) = pinned {
        let shift = pin.start.0 as i64 - opens(row, rules)[0].0 as i64;
        return Some(schedule_at(row, rules, pin.start, pin.end, shift, now));
    }

    let season = current_season(season_rows(tables), rules.timezone, now)?;
    let row = tables.schedules.get(season.id)?;
    let shift = season.begin.0 as i64 - opens(row, rules)[0].0 as i64;
    let sched = schedule_at(row, rules, season.begin, season.end, shift, now);

    Some(CurrentSchedule { repeat: season.repeat, ..sched })
}

/// Each detail's open instant, in excel order.
fn opens(row: &TowerScheduleRow, rules: DailyRules) -> Vec<UnixMillis> {
    row.schedules
        .iter()
        .map(|detail| detail.open_time.in_zone(rules.timezone))
        .collect()
}

/// The first detail's open to the close, a row with no detail left out.
fn season_rows(tables: &TowerTables) -> impl Iterator<Item = SeasonRow> + '_ {
    tables.schedules.iter().filter_map(|row| {
        let begin = row.schedules.first()?.open_time.0;
        let window = LocalWindow { begin, end: row.close_time.0 };

        Some(SeasonRow { id: row.schedule_id, window: Some(window) })
    })
}

/// `shift` moves every detail's open time with an override's start.
fn schedule_at(
    row: &TowerScheduleRow,
    rules: DailyRules,
    start: UnixMillis,
    close: UnixMillis,
    shift: i64,
    now: UnixMillis,
) -> CurrentSchedule<'_> {
    let mut floors = Vec::new();
    for (detail, open) in row.schedules.iter().zip(opens(row, rules)) {
        let open = UnixMillis((open.0 as i64 + shift).max(0) as u64);
        floors.extend(
            detail
                .floor_list
                .iter()
                .map(|&floor| (TowerFloorId(floor), open)),
        );
    }
    let open_floors = floors.iter().filter(|(_, open)| *open <= now).count();

    CurrentSchedule { row, repeat: 0, start, close, floors, open_floors }
}

/// The next instant `current` can answer differently: the close, or the next window to start.
pub fn next_change(tables: &TowerTables, rules: DailyRules, now: UnixMillis) -> Option<UnixMillis> {
    let close = current(tables, rules, now).map(|sched| sched.close);
    let season = next_season(season_rows(tables), rules.timezone, now).map(|season| season.begin);
    let pins = tables.overrides.iter().map(|pin| pin.start);
    let next_start = pins.filter(|start| *start > now).chain(season).min();

    close.into_iter().chain(next_start).min()
}

/// The permanent corridor floors.
///
/// Every 7.2 schedule names the same eight.
pub fn entrance(tables: &TowerTables) -> Vec<TowerFloorId> {
    let Some(first) = tables.schedules.iter().next() else {
        return Vec::new();
    };
    first
        .entrance_floor_id
        .iter()
        .map(|&floor| TowerFloorId(floor))
        .collect()
}

/// Floor ids by floor index, index 1 first: the entrance, then the schedule's floors.
pub fn lineup(entrance: &[TowerFloorId], sched: Option<&CurrentSchedule>) -> Vec<TowerFloorId> {
    let mut lineup = entrance.to_vec();
    if let Some(sched) = sched {
        lineup.extend(sched.floors.iter().map(|(floor, _)| *floor));
    }

    lineup
}

pub fn floor_index(lineup: &[TowerFloorId], floor: TowerFloorId) -> Option<u32> {
    let position = lineup.iter().position(|listed| *listed == floor)?;
    Some(position as u32 + 1)
}

pub fn level_count(tables: &TowerTables, level_group_id: u32) -> u32 {
    let levels = tables.levels.iter();
    levels
        .filter(|row| row.level_group_id == level_group_id)
        .count() as u32
}

/// The level row at `level_index` of a floor's level group.
pub fn level_row(
    tables: &TowerTables,
    level_group_id: u32,
    level_index: u32,
) -> Option<&TowerLevelRow> {
    let mut levels = tables.levels.iter();
    levels.find(|row| row.level_group_id == level_group_id && row.level_index == level_index)
}

/// Retcodes and order matter, floors go by 1-based index.
pub fn check_floor_enterable(
    records: &TowerRecords,
    sched: Option<&CurrentSchedule>,
    entrance: &[TowerFloorId],
    tables: &TowerTables,
    floor_index: u32,
    tower_open: bool,
) -> Result<(), Retcode> {
    let lineup = lineup(entrance, sched);
    let at = |index: u32| lineup.get(index.checked_sub(1)? as usize).copied();
    if at(floor_index).is_some_and(|floor| records.floors.contains_key(&floor)) {
        return Ok(());
    }

    if !tower_open {
        return Err(Retcode::OPEN_STATE_NOT_OPEN);
    }

    let Some(sched) = sched else {
        return Err(Retcode::TOWER_NOT_OPEN);
    };

    let last = sched.last_open_index(entrance);
    if last == 0 || floor_index > last {
        return Err(Retcode::TOWER_FLOOR_NOT_OPEN);
    }

    let floor = at(floor_index).filter(|floor| tables.floors.contains(floor.0));
    if floor.is_none() {
        return Err(Retcode::NOT_FOUND_CONFIG);
    }

    if floor_index == 1 {
        return Ok(());
    }

    let prev = at(floor_index - 1).ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let prev_row = tables.floors.get(prev.0).ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let levels = level_count(tables, prev_row.level_group_id);
    if levels == 0 {
        return Err(Retcode::NOT_FOUND_CONFIG);
    }

    let Some(record) = records.floors.get(&prev) else {
        return Err(Retcode::TOWER_PREV_FLOOR_NOT_FINISH);
    };

    if !(1..=levels).all(|index| record.levels.contains_key(&index)) {
        return Err(Retcode::TOWER_PREV_FLOOR_NOT_FINISH);
    }

    if record.stars() < prev_row.unlock_star_count {
        return Err(Retcode::TOWER_STAR_NOT_ENOUGH);
    }

    Ok(())
}

/// A floor past the corridor has a record.
pub fn is_finished_entrance_floor(records: &TowerRecords, entrance: &[TowerFloorId]) -> bool {
    records.floors.keys().any(|floor| !entrance.contains(floor))
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{LocalTime, Table, TowerScheduleDetail, TowerScheduleOverride};

    use super::*;
    use crate::StarMask;
    use crate::record::FloorRecord;
    use crate::testing::*;

    fn utc() -> DailyRules {
        DailyRules::default()
    }

    fn floor_ids(sched: &CurrentSchedule) -> Vec<u32> {
        sched.floors.iter().map(|(floor, _)| floor.0).collect()
    }

    fn passed(levels: &[(u32, u8)]) -> FloorRecord {
        FloorRecord {
            levels: levels
                .iter()
                .map(|&(index, mask)| (index, StarMask(mask)))
                .collect(),
            star_reward_progress: 0,
        }
    }

    fn records(floors: &[(u32, FloorRecord)]) -> TowerRecords {
        TowerRecords {
            schedule: Some(TowerScheduleId(SCHEDULE)),
            floors: floors
                .iter()
                .map(|(floor, record)| (TowerFloorId(*floor), record.clone()))
                .collect(),
            ..TowerRecords::default()
        }
    }

    fn enterable(records: &TowerRecords, floor_index: u32) -> Result<(), Retcode> {
        let tables = tower_tables();
        let sched = current(&tables, utc(), NOW);
        let entrance = entrance(&tables);

        check_floor_enterable(
            records,
            sched.as_ref(),
            &entrance,
            &tables,
            floor_index,
            true,
        )
    }

    #[test]
    fn the_schedule_open_at_now_is_current() {
        let tables = tower_tables();

        let sched = current(&tables, utc(), NOW).unwrap();

        assert_eq!(sched.id(), TowerScheduleId(SCHEDULE));
        assert_eq!(sched.start, at("2026-11-16 04:00:00"));
        assert_eq!(sched.close, at("2026-12-16 03:59:59"));
        assert_eq!(floor_ids(&sched), [FLOOR_3, FLOOR_4]);
        assert_eq!(sched.open_floors, 2);
    }

    #[test]
    fn an_overlap_picks_the_higher_schedule_id() {
        let mut tables = tower_tables();
        let mut rows: Vec<_> = tables.schedules.iter().cloned().collect();
        rows.push(TowerScheduleRow { schedule_id: 7, ..schedule_row(SCHEDULE) });
        tables.schedules = Table::from_rows("schedules", rows).unwrap();

        let sched = current(&tables, utc(), NOW).unwrap();

        assert_eq!(sched.id(), TowerScheduleId(7));
    }

    #[test]
    fn past_the_last_close_the_newest_schedule_starts_over_on_the_same_day() {
        let tables = tower_tables();
        let gap = at("2026-12-16 03:59:59");
        let again = at("2026-12-16 04:00:00");

        assert!(current(&tables, utc(), gap).is_none());
        assert_eq!(next_change(&tables, utc(), gap), Some(again));

        let sched = current(&tables, utc(), at("2027-01-01 00:00:00")).unwrap();
        assert_eq!((sched.id(), sched.repeat), (TowerScheduleId(SCHEDULE), 1));
        assert_eq!(
            (sched.start, sched.close),
            (again, at("2027-01-16 03:59:59"))
        );
        assert_eq!(sched.floors[0].1, again);
        assert_eq!(sched.open_floors, 2);
    }

    #[test]
    fn next_change_is_the_current_close_time() {
        let tables = tower_tables();

        assert_eq!(
            next_change(&tables, utc(), NOW),
            Some(at("2026-12-16 03:59:59"))
        );
    }

    #[test]
    fn next_change_between_schedules_is_the_next_open_time() {
        let tables = tower_tables();
        let gap = at("2026-11-16 03:59:59");

        assert!(current(&tables, utc(), gap).is_none());
        assert_eq!(
            next_change(&tables, utc(), gap),
            Some(at("2026-11-16 04:00:00"))
        );
    }

    #[test]
    fn the_daily_rules_time_zone_shifts_every_window() {
        let tables = tower_tables();
        let east = DailyRules {
            reset_hour: 4,
            timezone: "Asia/Shanghai".parse().unwrap(),
        };

        let eight_hours = 8 * 3_600_000;

        let sched = current(&tables, east, NOW).unwrap();

        assert_eq!(sched.start.0, at("2026-11-16 04:00:00").0 - eight_hours);
        assert_eq!(sched.close.0, at("2026-12-16 03:59:59").0 - eight_hours);
        let before_west_open = UnixMillis(at("2026-11-16 04:00:00").0 - 1);
        let west = current(&tables, east, before_west_open).unwrap();
        assert_eq!(west.id(), TowerScheduleId(SCHEDULE));
    }

    #[test]
    fn floors_of_a_later_detail_open_at_its_own_time() {
        let tables = tower_tables();

        let early = current(&tables, utc(), at("2026-10-20 00:00:00")).unwrap();
        let late = current(&tables, utc(), at("2026-10-24 00:00:00")).unwrap();

        assert_eq!(early.id(), TowerScheduleId(PREVIOUS_SCHEDULE));
        assert_eq!(floor_ids(&early), [FLOOR_3, FLOOR_4]);
        assert_eq!(early.floors[1].1, at("2026-10-23 04:00:00"));
        assert_eq!((early.open_floors, late.open_floors), (1, 2));
    }

    #[test]
    fn the_override_overlay_replaces_the_excel_window() {
        let mut tables = tower_tables();
        let pinned = TowerScheduleOverride {
            id: 1,
            schedule_id: PREVIOUS_SCHEDULE,
            start: at("2026-11-17 00:00:00"),
            end: at("2026-11-20 00:00:00"),
        };

        tables.overrides = Table::from_rows("overrides", vec![pinned]).unwrap();

        let sched = current(&tables, utc(), NOW).unwrap();

        assert_eq!(sched.id(), TowerScheduleId(PREVIOUS_SCHEDULE));
        assert_eq!(sched.start, at("2026-11-17 00:00:00"));
        assert_eq!(sched.close, at("2026-11-20 00:00:00"));
        assert_eq!(sched.floors[1].1, at("2026-11-24 00:00:00"));
        assert_eq!(sched.open_floors, 1);
        assert_eq!(
            next_change(&tables, utc(), NOW),
            Some(at("2026-11-20 00:00:00"))
        );
        let after = current(&tables, utc(), at("2026-11-21 00:00:00")).unwrap();
        assert_eq!(after.id(), TowerScheduleId(SCHEDULE));
    }

    #[test]
    fn a_schedule_without_details_is_never_current() {
        let mut tables = tower_tables();
        let empty = TowerScheduleRow {
            schedule_id: 9,
            schedules: Vec::<TowerScheduleDetail>::new(),
            close_time: LocalTime::parse("2030-01-01 00:00:00").unwrap(),
            ..TowerScheduleRow::default()
        };

        let mut rows: Vec<_> = tables.schedules.iter().cloned().collect();
        rows.push(empty);
        tables.schedules = Table::from_rows("schedules", rows).unwrap();

        assert_eq!(
            current(&tables, utc(), NOW).unwrap().id(),
            TowerScheduleId(SCHEDULE)
        );
    }

    #[test]
    fn the_lineup_puts_the_entrance_first() {
        let tables = tower_tables();
        let sched = current(&tables, utc(), NOW);
        let entrance = entrance(&tables);

        let lineup = lineup(&entrance, sched.as_ref());

        let ids: Vec<u32> = lineup.iter().map(|floor| floor.0).collect();
        assert_eq!(ids, [FLOOR_1, FLOOR_2, FLOOR_3, FLOOR_4]);
        assert_eq!(floor_index(&lineup, TowerFloorId(FLOOR_3)), Some(3));
        assert_eq!(floor_index(&lineup, TowerFloorId(404)), None);
        assert_eq!(level_count(&tables, GROUP_1), 3);
    }

    #[test]
    fn a_floor_with_a_record_is_always_enterable() {
        let tables = tower_tables();
        let entrance = entrance(&tables);
        let opened = records(&[(FLOOR_2, FloorRecord::default())]);

        let closed = check_floor_enterable(&opened, None, &entrance, &tables, 2, false);

        assert_eq!(closed, Ok(()));
        let none = check_floor_enterable(&opened, None, &entrance, &tables, 1, false);
        assert_eq!(none, Err(Retcode::OPEN_STATE_NOT_OPEN));
        let open = check_floor_enterable(&opened, None, &entrance, &tables, 1, true);
        assert_eq!(open, Err(Retcode::TOWER_NOT_OPEN));
    }

    #[test]
    fn the_first_floor_is_enterable_without_records() {
        assert_eq!(enterable(&TowerRecords::default(), 1), Ok(()));
    }

    #[test]
    fn a_floor_past_the_last_open_detail_is_not_open() {
        let tables = tower_tables();
        let sched = current(&tables, utc(), at("2026-10-20 00:00:00"));
        let entrance = entrance(&tables);
        let full = passed(&[(1, 0b111), (2, 0b111), (3, 0b111)]);
        let done = records(&[
            (FLOOR_1, full.clone()),
            (FLOOR_2, full.clone()),
            (FLOOR_3, full),
        ]);

        let check =
            |index| check_floor_enterable(&done, sched.as_ref(), &entrance, &tables, index, true);

        assert_eq!(check(4), Err(Retcode::TOWER_FLOOR_NOT_OPEN));
        assert_eq!(check(5), Err(Retcode::TOWER_FLOOR_NOT_OPEN));
        assert_eq!(enterable(&done, 4), Ok(()));
        assert_eq!(enterable(&done, 5), Err(Retcode::TOWER_FLOOR_NOT_OPEN));
        assert_eq!(enterable(&done, 0), Err(Retcode::NOT_FOUND_CONFIG));
    }

    #[test]
    fn a_floor_needs_every_level_of_the_previous_floor_passed() {
        let two_levels = records(&[(FLOOR_1, passed(&[(1, 0b111), (2, 0b001)]))]);
        let three_levels = records(&[(FLOOR_1, passed(&[(1, 0b111), (2, 0b111), (3, 0b001)]))]);

        assert_eq!(
            enterable(&TowerRecords::default(), 2),
            Err(Retcode::TOWER_PREV_FLOOR_NOT_FINISH)
        );
        assert_eq!(
            enterable(&two_levels, 2),
            Err(Retcode::TOWER_PREV_FLOOR_NOT_FINISH)
        );
        assert_eq!(enterable(&three_levels, 2), Ok(()));
    }

    #[test]
    fn a_floor_needs_the_previous_floors_unlock_star_count() {
        let five = records(&[(FLOOR_1, passed(&[(1, 0b011), (2, 0b011), (3, 0b001)]))]);

        assert_eq!(enterable(&five, 2), Err(Retcode::TOWER_STAR_NOT_ENOUGH));
    }

    #[test]
    fn six_stars_from_two_levels_of_the_last_entrance_floor_do_not_open_the_first_schedule_floor() {
        let full = passed(&[(1, 0b111), (2, 0b111), (3, 0b111)]);
        let two = passed(&[(1, 0b111), (2, 0b111)]);
        let short = records(&[(FLOOR_1, full.clone()), (FLOOR_2, two)]);
        let all = records(&[(FLOOR_1, full.clone()), (FLOOR_2, full)]);

        assert_eq!(
            enterable(&short, 3),
            Err(Retcode::TOWER_PREV_FLOOR_NOT_FINISH)
        );
        assert_eq!(enterable(&all, 3), Ok(()));
    }

    #[test]
    fn the_entrance_is_finished_once_a_schedule_floor_has_a_record() {
        let tables = tower_tables();
        let entrance = entrance(&tables);
        let corridor = records(&[
            (FLOOR_1, FloorRecord::default()),
            (FLOOR_2, FloorRecord::default()),
        ]);
        let spire = records(&[
            (FLOOR_2, FloorRecord::default()),
            (FLOOR_3, FloorRecord::default()),
        ]);

        assert!(!is_finished_entrance_floor(&corridor, &entrance));
        assert!(is_finished_entrance_floor(&spire, &entrance));
        assert!(!is_finished_entrance_floor(
            &TowerRecords::default(),
            &entrance
        ));
    }
}
