//! What the pack says about a reunion: its constants, its schedule, its watchers and privileges.

use std::collections::BTreeSet;

use open_shen_resources::{ConstValues, ReunionScheduleRow, ReunionTables};

const REUNION_PARAM: &str = "CONST_VALUE_REUNION_PARAM";

/// Official `getReunionCDTime`, `getReunionPlayerLostTime` and `getReunionLastTime`, in days.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Rules {
    pub cd_days: u32,
    pub lost_days: u32,
    pub last_days: u32,
}

impl Rules {
    /// `45, 14, 14` in 7.2; the order of the two 14s is assumed.
    pub fn from_consts(values: &ConstValues) -> Option<Self> {
        Some(Self {
            cd_days: values.u32_at(REUNION_PARAM, 0)?,
            lost_days: values.u32_at(REUNION_PARAM, 1)?,
            last_days: values.u32_at(REUNION_PARAM, 2)?,
        })
    }
}

/// Official `findCurVersionReunionScheduleConfig`: the only row; several mean none.
pub(crate) fn current_schedule(tables: &ReunionTables) -> Option<&ReunionScheduleRow> {
    let mut rows = tables.schedules.iter();
    let only = rows.next()?;
    if rows.next().is_some() {
        return None;
    }
    Some(only)
}

/// Official `ReunionPrivilegeType`: what a privilege doubles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrivilegeKind {
    /// A domain's Petrified Tree; the sub type is the dungeon's type name.
    Dungeon,
    /// A ley line blossom; the sub type is the chest's refresh type name.
    Blossom,
}

impl PrivilegeKind {
    pub(crate) const fn table_name(self) -> &'static str {
        match self {
            Self::Dungeon => "REUNION_PRIVILEGE_TYPE_DUNGEON",
            Self::Blossom => "REUNION_PRIVILEGE_TYPE_BLOSSOM",
        }
    }
}

/// Official `isLevelInWatcherLevelRange`: `lower <= level < upper` in any range; none is any.
pub(crate) fn level_in_range(range: &str, level: u32) -> bool {
    let mut ranges = range.split(';').filter(|part| !part.trim().is_empty());
    let mut any = false;
    for part in ranges.by_ref() {
        any = true;
        let mut bounds = part.split(',').map(|bound| bound.trim().parse::<u32>());
        let (Some(Ok(lower)), Some(Ok(upper)), None) =
            (bounds.next(), bounds.next(), bounds.next())
        else {
            continue;
        };
        if (lower..upper).contains(&level) {
            return true;
        }
    }
    !any
}

/// Official `findReunionMissionWatcherSet` then `getWatcherSet`: live rows the level allows.
pub(crate) fn watcher_set(tables: &ReunionTables, group: u32, level: u32) -> BTreeSet<u32> {
    tables
        .watchers
        .iter()
        .filter(|row| row.watcher_group_id == group && !row.is_disuse)
        .filter(|row| level_in_range(&row.activate_level_range, level))
        .map(|row| row.id)
        .collect()
}

/// The only V2 schedule's watcher group, as 3.4's single schedule names its mission's group.
pub(crate) fn v2_watcher_set(tables: &ReunionTables) -> BTreeSet<u32> {
    let mut schedules = tables.v2_schedules.iter();
    let (Some(schedule), None) = (schedules.next(), schedules.next()) else {
        return BTreeSet::new();
    };

    let group = schedule.watcher_group_id;
    let rows = tables
        .v2_watchers
        .iter()
        .filter(|row| row.watcher_group_id == group);
    rows.map(|row| row.id).collect()
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{
        Area, ConstValueRow, ResourcePack, ResourcesConfig, ReunionV2ScheduleRow,
        ReunionV2WatcherRow, ReunionWatcherRow, Table,
    };

    use super::*;

    const MAX_LEVEL: u32 = 60;

    fn watcher(id: u32, group: u32, range: &str, disused: bool) -> ReunionWatcherRow {
        ReunionWatcherRow {
            id,
            watcher_group_id: group,
            activate_level_range: range.to_owned(),
            is_disuse: disused,
            ..ReunionWatcherRow::default()
        }
    }

    #[test]
    fn the_rules_read_the_cooldown_absence_and_duration_in_that_order() {
        let row = ConstValueRow {
            name: REUNION_PARAM.to_owned(),
            value: ["45", "14", "15", "", "", ""].map(str::to_owned).to_vec(),
        };
        let values = ConstValues::from_rows("consts", vec![row]).unwrap();

        let rules = Rules::from_consts(&values).unwrap();

        assert_eq!(
            rules,
            Rules {
                cd_days: 45,
                lost_days: 14,
                last_days: 15,
            }
        );
    }

    #[test]
    fn a_level_counts_from_the_lower_bound_up_to_the_upper_one() {
        assert!(level_in_range("10,61", 10));
        assert!(level_in_range("10,61", 60));
        assert!(!level_in_range("10,61", 61));
        assert!(!level_in_range("10,61", 9));
        assert!(level_in_range("", 1));
        assert!(level_in_range("10,20;40,61", 45));
        assert!(!level_in_range("10,20;40,61", 30));
    }

    #[test]
    fn a_group_keeps_its_live_rows_the_level_allows() {
        let tables = ReunionTables {
            watchers: Table::from_rows(
                "watchers",
                vec![
                    watcher(1, 1001, "10,61", false),
                    watcher(2, 1001, "50,61", false),
                    watcher(3, 1001, "", true),
                    watcher(4, 1002, "", false),
                ],
            )
            .unwrap(),
            ..ReunionTables::default()
        };

        assert_eq!(watcher_set(&tables, 1001, 30), BTreeSet::from([1]));
        assert_eq!(watcher_set(&tables, 1001, 55), BTreeSet::from([1, 2]));
    }

    #[test]
    fn only_a_single_schedule_row_is_current() {
        let row = |id| ReunionScheduleRow {
            id,
            ..ReunionScheduleRow::default()
        };
        let one = ReunionTables {
            schedules: Table::from_rows("schedules", vec![row(1005)]).unwrap(),
            ..ReunionTables::default()
        };
        let two = ReunionTables {
            schedules: Table::from_rows("schedules", vec![row(1005), row(1006)]).unwrap(),
            ..ReunionTables::default()
        };

        assert_eq!(current_schedule(&one).map(|row| row.id), Some(1005));
        assert_eq!(current_schedule(&two), None);
        assert_eq!(current_schedule(&ReunionTables::default()), None);
    }

    fn v2_tables(schedule_groups: &[u32]) -> ReunionTables {
        let schedules = schedule_groups
            .iter()
            .zip(1..)
            .map(|(group, id)| ReunionV2ScheduleRow {
                id,
                watcher_group_id: *group,
            });
        let watcher = |id, group| ReunionV2WatcherRow {
            id,
            watcher_group_id: group,
            ..ReunionV2WatcherRow::default()
        };
        let watchers = vec![watcher(1, 10001), watcher(2, 10002), watcher(3, 10002)];

        ReunionTables {
            v2_schedules: Table::from_rows("v2 schedules", schedules.collect()).unwrap(),
            v2_watchers: Table::from_rows("v2 watchers", watchers).unwrap(),
            ..ReunionTables::default()
        }
    }

    #[test]
    fn the_only_v2_schedule_picks_its_groups_rows() {
        assert_eq!(v2_watcher_set(&v2_tables(&[10002])), BTreeSet::from([2, 3]));
        assert_eq!(v2_watcher_set(&v2_tables(&[10001])), BTreeSet::from([1]));
    }

    #[test]
    fn several_or_no_v2_schedules_pick_no_watchers() {
        assert!(v2_watcher_set(&v2_tables(&[10001, 10002])).is_empty());
        assert!(v2_watcher_set(&v2_tables(&[])).is_empty());
    }

    #[test]
    fn the_real_packs_v2_schedule_picks_the_ten_to_fifty_percent_locales() {
        let Some(path) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
            eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
            return;
        };
        let config = ResourcesConfig { path: path.into() };
        let pack = ResourcePack::load(&config, &[Area::Activity]).unwrap();

        let watchers = v2_watcher_set(&pack.activity().reunion);

        assert!(watchers.contains(&53047) && watchers.contains(&53053));
        assert!(!watchers.contains(&53002));
    }

    /// Official 3.4 gives schedule 1005 mission 5; the 7.2 row's swapped ids give mission 3.
    #[test]
    fn the_real_packs_schedule_mission_can_reach_its_last_breakpoint() {
        let Some(path) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
            eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
            return;
        };
        let config = ResourcesConfig { path: path.into() };
        let pack = ResourcePack::load(&config, &[Area::Activity]).unwrap();
        let tables = &pack.activity().reunion;

        let schedule = current_schedule(tables).unwrap();
        let mission = tables.missions.get(schedule.reunion_mission_id).unwrap();
        let last = *mission.target_score_list.last().unwrap();
        let reachable = |level| {
            let watchers = watcher_set(tables, mission.watcher_group_id, level);
            let rows = watchers.iter().filter_map(|id| tables.watchers.get(*id));
            rows.map(|row| row.score).sum::<u32>()
        };
        let best = (1..=MAX_LEVEL).map(reachable).max().unwrap_or(0);

        assert!(best >= last, "mission {}: {best} of {last}", mission.id);
    }
}
