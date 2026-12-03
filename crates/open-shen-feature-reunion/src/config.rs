//! What the pack says about a reunion: its constants, its schedule, its watchers and privileges.

use std::collections::BTreeSet;

use open_shen_resources::{
    ConstValues, ReunionScheduleRow, ReunionTables, ReunionV2GiftWatcherRow, ReunionV2ScheduleRow,
};

const REUNION_PARAM: &str = "CONST_VALUE_REUNION_PARAM";
const GIFT_PARAM: &str = "CONST_VALUE_REUNION_WP_PARAM";
const AREA_CODE: u32 = 1;

/// `REUNION_V2_WATCHER_TYPE_*` by its code, the gift tasks' `REUNION_FINISH_WATCHER` param.
const V2_WATCHER_TYPES: [(&str, u32); 4] = [
    ("REUNION_V2_WATCHER_TYPE_AREA", AREA_CODE),
    ("REUNION_V2_WATCHER_TYPE_QUEST", 2),
    ("REUNION_V2_WATCHER_TYPE_AVATAR", 3),
    ("REUNION_V2_WATCHER_TYPE_BEYOND", 4),
];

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

/// The Reunion Gifts' unlock at an activation: level, days away, days since the last gifts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct GiftRules {
    pub level: u32,
    pub lost_days: u32,
    pub cd_days: u32,
}

impl GiftRules {
    /// `30, 45, 60` in 7.2, the order the Fandom wiki's eligibility lists.
    pub fn from_consts(values: &ConstValues) -> Option<Self> {
        Some(Self {
            level: values.u32_at(GIFT_PARAM, 0)?,
            lost_days: values.u32_at(GIFT_PARAM, 1)?,
            cd_days: values.u32_at(GIFT_PARAM, 2)?,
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

fn v2_schedule(tables: &ReunionTables) -> Option<&ReunionV2ScheduleRow> {
    let mut schedules = tables.v2_schedules.iter();
    let (Some(schedule), None) = (schedules.next(), schedules.next()) else {
        return None;
    };

    Some(schedule)
}

/// The only V2 schedule's watcher group, as 3.4's single schedule names its mission's group.
pub(crate) fn v2_watcher_set(tables: &ReunionTables) -> BTreeSet<u32> {
    let Some(schedule) = v2_schedule(tables) else {
        return BTreeSet::new();
    };

    let group = schedule.watcher_group_id;
    let rows = tables
        .v2_watchers
        .iter()
        .filter(|row| row.watcher_group_id == group);
    rows.map(|row| row.id).collect()
}

/// The only V2 schedule's gift task group.
pub(crate) fn gift_watcher_set(tables: &ReunionTables) -> BTreeSet<u32> {
    let Some(schedule) = v2_schedule(tables) else {
        return BTreeSet::new();
    };

    let group = schedule.gift_watcher_group_id;
    let rows = tables
        .v2_gift_watchers
        .iter()
        .filter(|row| row.watcher_group_id == group);
    rows.map(|row| row.id).collect()
}

/// The only V2 schedule's breakpoint group.
pub(crate) fn gift_reward_group(tables: &ReunionTables) -> Option<u32> {
    v2_schedule(tables).map(|schedule| schedule.gift_reward_group_id)
}

/// A gift task's watcher holds its whole run: `progress` per completion, `max_count` of them.
pub(crate) fn gift_target(row: &ReunionV2GiftWatcherRow) -> u32 {
    row.progress.saturating_mul(row.max_count)
}

/// The completions a task's watcher at `cur` holds; none for a row without a step.
pub(crate) fn gift_completions(row: &ReunionV2GiftWatcherRow, cur: u32) -> u32 {
    cur.checked_div(row.progress)
        .unwrap_or(0)
        .min(row.max_count)
}

pub(crate) fn v2_watcher_type_code(name: &str) -> Option<u32> {
    let known = V2_WATCHER_TYPES.iter().find(|(known, _)| *known == name);
    known.map(|(_, code)| *code)
}

/// A V2 watcher's `REUNION_FINISH_WATCHER` param; an area one only in the schedule's locales.
pub(crate) fn gift_finish_code(tables: &ReunionTables, id: u32) -> Option<u32> {
    let row = tables.v2_watchers.get(id)?;
    let code = v2_watcher_type_code(&row.watcher_type)?;
    if code != AREA_CODE {
        return Some(code);
    }

    let schedule = v2_schedule(tables)?;
    let mut areas = schedule
        .area_ids
        .iter()
        .filter_map(|area| tables.v2_areas.get(*area));
    areas
        .any(|area| area.watcher_list.contains(&id))
        .then_some(code)
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{
        Area, ConstValueRow, ResourcePack, ResourcesConfig, ReunionV2GiftRewardRow,
        ReunionV2PageRow, ReunionV2WatcherRow, ReunionWatcherRow, Table, TriggerConfig,
        WatcherTriggerType,
    };

    use super::*;

    const MAX_LEVEL: u32 = 60;
    const FINISH_WATCHER: WatcherTriggerType = WatcherTriggerType::ReunionFinishWatcher;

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
                gift_watcher_group_id: *group,
                ..ReunionV2ScheduleRow::default()
            });
        let watcher = |id, group| ReunionV2WatcherRow {
            id,
            watcher_group_id: group,
            ..ReunionV2WatcherRow::default()
        };
        let watchers = vec![watcher(1, 10001), watcher(2, 10002), watcher(3, 10002)];
        let gift = |id, group| ReunionV2GiftWatcherRow {
            id,
            watcher_group_id: group,
            ..ReunionV2GiftWatcherRow::default()
        };
        let gifts = vec![gift(11, 10001), gift(12, 10002), gift(13, 10002)];

        ReunionTables {
            v2_schedules: Table::from_rows("v2 schedules", schedules.collect()).unwrap(),
            v2_watchers: Table::from_rows("v2 watchers", watchers).unwrap(),
            v2_gift_watchers: Table::from_rows("v2 gift watchers", gifts).unwrap(),
            ..ReunionTables::default()
        }
    }

    #[test]
    fn the_gift_rules_read_the_level_absence_and_cooldown_in_that_order() {
        let row = ConstValueRow {
            name: GIFT_PARAM.to_owned(),
            value: ["30", "45", "60", "", "", ""].map(str::to_owned).to_vec(),
        };
        let values = ConstValues::from_rows("consts", vec![row]).unwrap();

        let rules = GiftRules::from_consts(&values).unwrap();

        assert_eq!(
            rules,
            GiftRules {
                level: 30,
                lost_days: 45,
                cd_days: 60,
            }
        );
    }

    #[test]
    fn the_only_v2_schedule_picks_its_gift_tasks() {
        assert_eq!(
            gift_watcher_set(&v2_tables(&[10002])),
            BTreeSet::from([12, 13])
        );
        assert!(gift_watcher_set(&v2_tables(&[10001, 10002])).is_empty());
    }

    #[test]
    fn a_gift_task_runs_to_its_progress_times_its_count() {
        let resin = ReunionV2GiftWatcherRow {
            trigger_config: TriggerConfig::default(),
            progress: 100,
            max_count: 14,
            ..ReunionV2GiftWatcherRow::default()
        };

        assert_eq!(gift_target(&resin), 1400);
    }

    #[test]
    fn the_v2_watcher_types_read_as_the_finish_watcher_params() {
        assert_eq!(
            v2_watcher_type_code("REUNION_V2_WATCHER_TYPE_AREA"),
            Some(1)
        );
        assert_eq!(
            v2_watcher_type_code("REUNION_V2_WATCHER_TYPE_BEYOND"),
            Some(4)
        );
        assert_eq!(v2_watcher_type_code("REUNION_V2_WATCHER_TYPE_NONE"), None);
    }

    #[test]
    fn the_real_packs_gift_tasks_can_reach_their_last_breakpoint() {
        let Some(path) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
            eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
            return;
        };
        let config = ResourcesConfig { path: path.into() };
        let pack = ResourcePack::load(&config, &[Area::Activity]).unwrap();
        let tables = &pack.activity().reunion;

        let group = v2_schedule(tables).unwrap().gift_reward_group_id;
        let rewards = tables.v2_gift_rewards.iter();
        let in_group = |row: &&ReunionV2GiftRewardRow| row.reward_group_id == group;
        let last = rewards.filter(in_group).map(|row| row.score).max().unwrap();
        let tasks = gift_watcher_set(tables);
        let rows = tasks
            .iter()
            .filter_map(|id| tables.v2_gift_watchers.get(*id));
        let best: u32 = rows.map(|row| row.score * row.max_count).sum();
        let held = v2_watcher_set(tables);
        let counted = |code: u32| {
            let codes = held.iter().filter_map(|id| gift_finish_code(tables, *id));
            codes.filter(|&counted| counted == code).count()
        };
        let finish_tasks = tasks
            .iter()
            .filter_map(|id| tables.v2_gift_watchers.get(*id))
            .filter(|row| row.trigger_config.trigger.known() == Some(FINISH_WATCHER));

        assert!(best >= last, "{best} of {last}");
        for row in finish_tasks {
            let code = row.trigger_config.params[0].parse().unwrap();
            let allowed = usize::try_from(row.max_count).unwrap();
            assert!(allowed <= counted(code), "{}", row.id);
            assert!(code != AREA_CODE || allowed == counted(code), "{}", row.id);
        }
    }

    #[test]
    fn the_real_packs_v2_page_rows_name_v2_watchers() {
        let Some(path) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
            eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
            return;
        };
        let config = ResourcesConfig { path: path.into() };
        let pack = ResourcePack::load(&config, &[Area::Activity]).unwrap();
        let tables = &pack.activity().reunion;

        let pages = [&tables.v2_areas, &tables.v2_quests, &tables.v2_beyond];
        let listed = pages.iter().flat_map(|page| page.iter());
        let ids: Vec<u32> = listed.flat_map(|row| row.watcher_list.clone()).collect();

        assert!(!ids.is_empty() && !tables.v2_roles.is_empty());
        for id in ids {
            assert!(tables.v2_watchers.get(id).is_some(), "{id}");
        }
    }

    #[test]
    fn the_only_v2_schedule_picks_its_groups_rows() {
        assert_eq!(v2_watcher_set(&v2_tables(&[10002])), BTreeSet::from([2, 3]));
        assert_eq!(v2_watcher_set(&v2_tables(&[10001])), BTreeSet::from([1]));
    }

    #[test]
    fn an_area_finish_counts_for_the_gifts_only_in_the_schedules_locales() {
        let schedule = ReunionV2ScheduleRow {
            id: 1,
            watcher_group_id: 10002,
            area_ids: vec![16],
            ..ReunionV2ScheduleRow::default()
        };
        let watcher = |id, kind: &str| ReunionV2WatcherRow {
            id,
            watcher_group_id: 10002,
            watcher_type: kind.to_owned(),
            ..ReunionV2WatcherRow::default()
        };
        let watchers = vec![
            watcher(4, "REUNION_V2_WATCHER_TYPE_AREA"),
            watcher(5, "REUNION_V2_WATCHER_TYPE_AREA"),
            watcher(6, "REUNION_V2_WATCHER_TYPE_QUEST"),
            watcher(7, "REUNION_V2_WATCHER_TYPE_NONE"),
        ];
        let area = |id, watcher_list| ReunionV2PageRow { id, watcher_list };
        let tables = ReunionTables {
            v2_schedules: Table::from_rows("v2 schedules", vec![schedule]).unwrap(),
            v2_watchers: Table::from_rows("v2 watchers", watchers).unwrap(),
            v2_areas: Table::from_rows("v2 areas", vec![area(15, vec![4]), area(16, vec![5])])
                .unwrap(),
            ..ReunionTables::default()
        };

        assert_eq!(gift_finish_code(&tables, 4), None);
        assert_eq!(gift_finish_code(&tables, 5), Some(1));
        assert_eq!(gift_finish_code(&tables, 6), Some(2));
        assert_eq!(gift_finish_code(&tables, 7), None);
        assert_eq!(gift_finish_code(&tables, 8), None);
    }

    #[test]
    fn a_gift_tasks_completions_stop_at_its_max_count_and_a_stepless_row_has_none() {
        let task = |progress| ReunionV2GiftWatcherRow {
            progress,
            max_count: 14,
            ..ReunionV2GiftWatcherRow::default()
        };

        assert_eq!(gift_completions(&task(100), 99), 0);
        assert_eq!(gift_completions(&task(100), 250), 2);
        assert_eq!(gift_completions(&task(100), 1600), 14);
        assert_eq!(gift_completions(&task(0), 1600), 0);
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
