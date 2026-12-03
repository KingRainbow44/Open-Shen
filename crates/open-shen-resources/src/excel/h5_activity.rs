//! Web event rows, their watchers and schedules, checked as official 3.4 loads them.

use open_shen_types::UnixMillis;
use serde::{Deserialize, Deserializer};

use crate::error::PackError;
use crate::excel::quest::LogicType;
use crate::excel::tower::LocalTime;
use crate::excel::watcher::TriggerConfig;
use crate::json::{Presence, read_rows};
use crate::pack::PackDir;
use crate::server::tower_override::utc;
use crate::table::{Row, Table};

const ACTIVITY_EXCEL: &str = "ExcelBinOutput/H5ActivityExcelConfigData.json";
const WATCHER_EXCEL: &str = "ExcelBinOutput/H5ActivityWatcherExcelConfigData.json";
const SCHEDULE_OVERLAY: &str = "Server/H5ActivitySchedule.json";
const RED_POINT_OVERLAY: &str = "Server/RedPointConfig.json";

/// Official `checkH5ActivityExcelConfig` refuses a larger id.
const MAX_ACTIVITY_ID: u32 = 2000;
const SECONDS_PER_DAY: u32 = 86_400;

/// Official `H5ActivityCondConfig` with its `paramStr` parsed as `rewriteH5ActivityCondConfigVec`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum H5ActivityCond {
    PlayerLevel(u32),
    /// A zone-less wall clock time, read in the region's zone.
    RegisterTimeGreatEqual(LocalTime),
    /// The schedule's reset day counted from 1; only a watcher may carry it.
    DayCountGreatEqual(u32),
}

/// A padding entry has an empty `type`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct RawCond {
    #[serde(rename = "type")]
    kind: String,
    param_str: String,
}

impl RawCond {
    fn parse(self) -> Result<H5ActivityCond, String> {
        let number = || {
            self.param_str
                .trim()
                .parse()
                .map_err(|_| format!("{}: param {:?} is not a number", self.kind, self.param_str))
        };

        match self.kind.as_str() {
            "H5_ACTIVITY_COND_PLAYER_LEVEL" => number().map(H5ActivityCond::PlayerLevel),
            "H5_ACTIVITY_COND_DAY_COUNT_GREAT_EQUAL" => {
                number().map(H5ActivityCond::DayCountGreatEqual)
            }
            "H5_ACTIVITY_COND_REGISTER_TIME_GREAT_EQUAL" => LocalTime::parse(&self.param_str)
                .map(H5ActivityCond::RegisterTimeGreatEqual)
                .ok_or_else(|| format!("register time {:?} is not a time", self.param_str)),
            unknown => Err(format!("unknown web event cond type {unknown}")),
        }
    }
}

fn conds<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<H5ActivityCond>, D::Error> {
    let raw = Vec::<RawCond>::deserialize(deserializer)?;
    let typed = raw.into_iter().filter(|cond| !cond.kind.is_empty());

    typed
        .map(|cond| cond.parse().map_err(serde::de::Error::custom))
        .collect()
}

/// `H5ActivityExcelConfigData`, one web event and the conds that open it to a player.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct H5ActivityRow {
    pub h5_activity_id: u32,
    pub cond_comb: LogicType,
    #[serde(deserialize_with = "conds")]
    pub cond_list: Vec<H5ActivityCond>,
    /// Official `h5_activity_watcher_id_list`, the watcher rows naming this activity, by id.
    #[serde(skip)]
    pub watcher_ids: Vec<u32>,
}

impl Row for H5ActivityRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.h5_activity_id
    }
}

/// `H5ActivityWatcherExcelConfigData`; no reward, the web page pays.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct H5ActivityWatcherRow {
    pub id: u32,
    pub h5_activity_id: u32,
    pub cond_comb: LogicType,
    #[serde(deserialize_with = "conds")]
    pub cond_list: Vec<H5ActivityCond>,
    pub is_daily_refresh: bool,
    pub trigger_config: TriggerConfig,
    pub progress: u32,
}

impl Row for H5ActivityWatcherRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `{"scheduleId": 1002001, "activityId": 1002, "beginTime": "2026-12-01T04:00:00Z", ...}`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct H5ActivityScheduleRow {
    pub schedule_id: u32,
    pub activity_id: u32,
    #[serde(deserialize_with = "utc")]
    pub begin_time: UnixMillis,
    #[serde(deserialize_with = "utc")]
    pub end_time: UnixMillis,
    /// Absent closes at `end_time`, as official `rewriteDbH5ActivityConfig`.
    #[serde(default, deserialize_with = "utc")]
    pub content_close_time: UnixMillis,
    #[serde(default)]
    pub prefab_path: String,
    #[serde(default)]
    pub url_cn: String,
    #[serde(default)]
    pub url_os: String,
    #[serde(default)]
    pub is_entrance_open: bool,
}

impl Row for H5ActivityScheduleRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.schedule_id
    }
}

/// `{"id": 7, "redPointType": 2, "contentId": 1002, "triggerTime": "2026-12-01T04:00:00Z", ...}`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RedPointConfigRow {
    pub id: u32,
    #[serde(default)]
    pub red_point_type: u32,
    #[serde(default)]
    pub content_id: u32,
    #[serde(default)]
    pub player_level: u32,
    #[serde(deserialize_with = "utc")]
    pub trigger_time: UnixMillis,
    #[serde(deserialize_with = "utc")]
    pub expire_time: UnixMillis,
    /// Shown again each local day at `daily_refresh_second` while open.
    #[serde(default)]
    pub is_daily_refresh: bool,
    #[serde(default)]
    pub daily_refresh_second: u32,
}

impl Row for RedPointConfigRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Debug, Default)]
pub struct H5ActivityTables {
    pub activities: Table<H5ActivityRow>,
    pub watchers: Table<H5ActivityWatcherRow>,
    /// Empty without `Server/H5ActivitySchedule.json`; ended rows are kept, as official.
    pub schedules: Table<H5ActivityScheduleRow>,
    /// Empty without `Server/RedPointConfig.json`.
    pub red_points: Table<RedPointConfigRow>,
}

impl H5ActivityTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        let activities = read_rows(pack, ACTIVITY_EXCEL, Presence::Optional);
        let watchers = read_rows(pack, WATCHER_EXCEL, Presence::Optional);
        let (activities, watchers) = activities
            .and_then(|activities| Ok((activities, watchers?)))
            .and_then(|(activities, watchers)| check_activities(activities, watchers))
            .unwrap_or_else(|error| {
                errors.push(error);
                (Table::default(), Table::default())
            });
        let schedules = read_rows(pack, SCHEDULE_OVERLAY, Presence::Optional)
            .and_then(|rows| check_schedules(SCHEDULE_OVERLAY, rows, &activities))
            .unwrap_or_else(|error| {
                errors.push(error);
                Table::default()
            });

        let red_points = read_rows(pack, RED_POINT_OVERLAY, Presence::Optional)
            .and_then(|rows| check_red_points(RED_POINT_OVERLAY, rows))
            .unwrap_or_else(|error| {
                errors.push(error);
                Table::default()
            });

        Self {
            activities,
            watchers,
            schedules,
            red_points,
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 4] {
        [
            self.activities.len(),
            self.watchers.len(),
            self.schedules.len(),
            self.red_points.len(),
        ]
    }
}

/// Official `rewriteConfig` and `checkH5ActivityExcelConfig`; each activity gains its watcher ids.
fn check_activities(
    mut activities: Vec<H5ActivityRow>,
    watchers: Vec<H5ActivityWatcherRow>,
) -> Result<(Table<H5ActivityRow>, Table<H5ActivityWatcherRow>), PackError> {
    for (row, activity) in activities.iter().enumerate() {
        let day_count = activity
            .cond_list
            .iter()
            .any(|cond| matches!(cond, H5ActivityCond::DayCountGreatEqual(_)));
        if activity.h5_activity_id > MAX_ACTIVITY_ID {
            let message = format!("web event id {} is past 2000", activity.h5_activity_id);
            return Err(invalid(ACTIVITY_EXCEL, row, message));
        }
        if day_count {
            let message = "a day count cond only fits a watcher".to_owned();
            return Err(invalid(ACTIVITY_EXCEL, row, message));
        }
    }
    let known = |id| activities.iter().any(|row| row.h5_activity_id == id);
    if let Some(row) = watchers.iter().position(|w| !known(w.h5_activity_id)) {
        let message = format!("web event {} has no row", watchers[row].h5_activity_id);
        return Err(invalid(WATCHER_EXCEL, row, message));
    }

    let watchers = Table::from_rows(WATCHER_EXCEL, watchers)?;
    for activity in &mut activities {
        let id = activity.h5_activity_id;
        let owned = watchers
            .iter()
            .filter(|watcher| watcher.h5_activity_id == id);
        activity.watcher_ids = owned.map(|watcher| watcher.id).collect();
    }

    Ok((Table::from_rows(ACTIVITY_EXCEL, activities)?, watchers))
}

/// Official `rewriteDbH5ActivityConfig` and `checkDbH5ActivityConfig`.
fn check_schedules(
    path: &str,
    mut rows: Vec<H5ActivityScheduleRow>,
    activities: &Table<H5ActivityRow>,
) -> Result<Table<H5ActivityScheduleRow>, PackError> {
    for (row, schedule) in rows.iter_mut().enumerate() {
        if schedule.content_close_time == UnixMillis(0) {
            schedule.content_close_time = schedule.end_time;
        }
        let (begin, end, close) = (
            schedule.begin_time,
            schedule.end_time,
            schedule.content_close_time,
        );
        if begin == UnixMillis(0) || end == UnixMillis(0) {
            return Err(invalid(path, row, "a zero begin or end".to_owned()));
        }
        if close < begin || close > end {
            let message = format!("content close {} is outside its window", close.0);
            return Err(invalid(path, row, message));
        }
        if !activities.contains(schedule.activity_id) {
            let message = format!("web event {} has no row", schedule.activity_id);
            return Err(invalid(path, row, message));
        }
    }
    if let Some(row) = first_overlap(&rows) {
        let message = format!("web event {} is open twice at once", rows[row].activity_id);
        return Err(invalid(path, row, message));
    }

    Table::from_rows(path, rows)
}

/// Official sweep over each `[begin, content close)`; a close sorts before a begin at one instant.
fn first_overlap(rows: &[H5ActivityScheduleRow]) -> Option<usize> {
    let mut edges: Vec<(UnixMillis, bool, usize)> = Vec::new();
    for (row, schedule) in rows.iter().enumerate() {
        edges.push((schedule.begin_time, true, row));
        edges.push((schedule.content_close_time, false, row));
    }
    edges.sort();

    let mut open = std::collections::BTreeSet::new();
    for (_, is_begin, row) in edges {
        let activity = rows[row].activity_id;
        if !is_begin {
            open.remove(&activity);
        } else if !open.insert(activity) {
            return Some(row);
        }
    }

    None
}

/// Official `loadDbRedPointConfig`; a repeated id fails it too.
fn check_red_points(
    path: &str,
    rows: Vec<RedPointConfigRow>,
) -> Result<Table<RedPointConfigRow>, PackError> {
    for (row, point) in rows.iter().enumerate() {
        let (trigger, expire) = (point.trigger_time, point.expire_time);
        if trigger == UnixMillis(0) || expire == UnixMillis(0) {
            return Err(invalid(path, row, "a zero trigger or expire".to_owned()));
        }
        if trigger >= expire {
            return Err(invalid(path, row, "an empty window".to_owned()));
        }
        if point.daily_refresh_second != 0 && !point.is_daily_refresh {
            let message = "a daily refresh second on a row that does not refresh".to_owned();
            return Err(invalid(path, row, message));
        }
        let second = point.daily_refresh_second;
        if second >= SECONDS_PER_DAY {
            let message = format!("daily refresh second {second} is past the day");
            return Err(invalid(path, row, message));
        }
    }

    Table::from_rows(path, rows)
}

fn invalid(path: &str, row: usize, message: String) -> PackError {
    PackError::Invalid {
        path: path.to_owned(),
        row,
        message,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOCAL_2020: LocalTime = LocalTime(1_577_836_800_000);

    fn activity(h5_activity_id: u32, cond_list: Vec<H5ActivityCond>) -> H5ActivityRow {
        H5ActivityRow {
            h5_activity_id,
            cond_list,
            ..H5ActivityRow::default()
        }
    }

    fn watcher(id: u32, h5_activity_id: u32) -> H5ActivityWatcherRow {
        H5ActivityWatcherRow {
            id,
            h5_activity_id,
            progress: 1,
            ..H5ActivityWatcherRow::default()
        }
    }

    fn schedule(schedule_id: u32, activity_id: u32, begin: u64, end: u64) -> H5ActivityScheduleRow {
        H5ActivityScheduleRow {
            schedule_id,
            activity_id,
            begin_time: UnixMillis(begin),
            end_time: UnixMillis(end),
            ..H5ActivityScheduleRow::default()
        }
    }

    fn known() -> Table<H5ActivityRow> {
        let rows = vec![activity(1002, Vec::new()), activity(1003, Vec::new())];
        Table::from_rows(ACTIVITY_EXCEL, rows).unwrap()
    }

    #[test]
    fn the_7_2_rows_read_their_conds_without_padding() {
        let activity = r#"{"condComb": "LOGIC_AND", "condList": [
            {"paramStr": "10", "type": "H5_ACTIVITY_COND_PLAYER_LEVEL"}, {"paramStr": ""}],
            "h5ActivityId": 1002, "nameTextMapHash": 1}"#;
        let watcher = r#"{"condComb": "LOGIC_AND", "condList": [
            {"paramStr": "1", "type": "H5_ACTIVITY_COND_DAY_COUNT_GREAT_EQUAL"}, {"paramStr": ""}],
            "h5ActivityId": 1002, "id": 5002005, "isDailyRefresh": true, "progress": 1,
            "triggerConfig": {"paramList": ["", "", "", "", ""],
            "triggerType": "TRIGGER_ANY_RELIQUARY_UPGRADE"}}"#;
        let register = r#"{"condList": [{"paramStr": "2020-01-01 00:00:00",
            "type": "H5_ACTIVITY_COND_REGISTER_TIME_GREAT_EQUAL"}], "h5ActivityId": 1001}"#;

        let activity: H5ActivityRow = serde_json::from_str(activity).unwrap();
        let watcher: H5ActivityWatcherRow = serde_json::from_str(watcher).unwrap();
        let register: H5ActivityRow = serde_json::from_str(register).unwrap();

        assert_eq!(activity.cond_comb, LogicType::And);
        assert_eq!(activity.cond_list, [H5ActivityCond::PlayerLevel(10)]);
        assert_eq!(watcher.cond_list, [H5ActivityCond::DayCountGreatEqual(1)]);
        assert!(watcher.is_daily_refresh);
        assert_eq!(watcher.progress, 1);
        assert_eq!(
            register.cond_list,
            [H5ActivityCond::RegisterTimeGreatEqual(LOCAL_2020)]
        );
    }

    #[test]
    fn a_bad_param_or_an_unknown_cond_type_fails_the_row() {
        let rows = [
            r#"{"h5ActivityId": 1, "condList": [
                {"paramStr": "ten", "type": "H5_ACTIVITY_COND_PLAYER_LEVEL"}]}"#,
            r#"{"h5ActivityId": 1, "condList": [
                {"paramStr": "2020-01-01", "type": "H5_ACTIVITY_COND_REGISTER_TIME_GREAT_EQUAL"}]}"#,
            r#"{"h5ActivityId": 1, "condList": [{"paramStr": "1", "type": "H5_ACTIVITY_COND_X"}]}"#,
        ];

        for row in rows {
            assert!(serde_json::from_str::<H5ActivityRow>(row).is_err(), "{row}");
        }
    }

    #[test]
    fn each_activity_lists_its_watchers_by_id() {
        let activities = vec![activity(1002, Vec::new()), activity(1003, Vec::new())];
        let watchers = vec![
            watcher(5003020, 1003),
            watcher(5002005, 1002),
            watcher(5002001, 1002),
        ];

        let (activities, watchers) = check_activities(activities, watchers).unwrap();

        assert_eq!(
            activities.get(1002).unwrap().watcher_ids,
            [5002001, 5002005]
        );
        assert_eq!(activities.get(1003).unwrap().watcher_ids, [5003020]);
        assert_eq!(watchers.len(), 3);
    }

    #[test]
    fn a_large_id_a_day_count_on_an_activity_or_an_orphan_watcher_fails_the_load() {
        let day_count = vec![H5ActivityCond::DayCountGreatEqual(1)];
        let large = vec![activity(2001, Vec::new())];
        let counted = vec![activity(1002, Vec::new()), activity(1003, day_count)];
        let orphan = vec![watcher(5002005, 1002), watcher(5009001, 1009)];

        let large = check_activities(large, Vec::new()).unwrap_err();
        let counted = check_activities(counted, Vec::new()).unwrap_err();
        let orphan = check_activities(vec![activity(1002, Vec::new())], orphan).unwrap_err();

        assert!(large.to_string().contains("2001"), "{large}");
        assert!(
            matches!(counted, PackError::Invalid { row: 1, .. }),
            "{counted}"
        );
        assert!(
            matches!(orphan, PackError::Invalid { row: 1, .. }),
            "{orphan}"
        );
    }

    #[test]
    fn a_schedule_row_reads_its_window_and_closes_its_content_at_its_end_by_default() {
        let json = r#"[{"scheduleId": 1002001, "activityId": 1002,
            "beginTime": "2026-11-16T04:00:00Z", "endTime": "2026-12-16T04:00:00Z",
            "urlOs": "https://example.invalid/h5", "isEntranceOpen": true}]"#;
        let rows: Vec<H5ActivityScheduleRow> = serde_json::from_str(json).unwrap();

        let table = check_schedules(SCHEDULE_OVERLAY, rows, &known()).unwrap();

        let row = table.get(1002001).unwrap();
        assert_eq!(row.begin_time, UnixMillis(1_794_801_600_000));
        assert_eq!(row.content_close_time, row.end_time);
        assert_eq!(row.url_os, "https://example.invalid/h5");
        assert!(row.is_entrance_open);
    }

    #[test]
    fn a_zero_time_a_close_outside_the_window_or_an_unknown_activity_fails_the_load() {
        let closing = |close| H5ActivityScheduleRow {
            content_close_time: UnixMillis(close),
            ..schedule(1, 1002, 100, 200)
        };
        let bad = [
            schedule(1, 1002, 0, 200),
            closing(99),
            closing(201),
            schedule(1, 1009, 100, 200),
        ];

        for row in bad {
            let error = check_schedules(SCHEDULE_OVERLAY, vec![row.clone()], &known());
            assert!(
                matches!(error, Err(PackError::Invalid { row: 0, .. })),
                "{row:?}"
            );
        }
        for edge in [closing(100), closing(200)] {
            assert!(check_schedules(SCHEDULE_OVERLAY, vec![edge], &known()).is_ok());
        }
    }

    fn red_point(id: u32, trigger: u64, expire: u64) -> RedPointConfigRow {
        RedPointConfigRow {
            id,
            trigger_time: UnixMillis(trigger),
            expire_time: UnixMillis(expire),
            ..RedPointConfigRow::default()
        }
    }

    #[test]
    fn a_red_point_row_reads_its_window_level_and_daily_refresh() {
        let json = r#"[{"id": 7, "redPointType": 2, "contentId": 1002, "playerLevel": 20,
            "triggerTime": "2026-11-16T04:00:00Z", "expireTime": "2026-12-16T04:00:00Z",
            "isDailyRefresh": true, "dailyRefreshSecond": 14400}]"#;
        let rows: Vec<RedPointConfigRow> = serde_json::from_str(json).unwrap();

        let table = check_red_points(RED_POINT_OVERLAY, rows).unwrap();

        let row = table.get(7).unwrap();
        let ids = (row.red_point_type, row.content_id, row.player_level);
        assert_eq!(ids, (2, 1002, 20));
        assert_eq!(row.trigger_time, UnixMillis(1_794_801_600_000));
        assert!(row.is_daily_refresh);
        assert_eq!(row.daily_refresh_second, 14_400);
    }

    #[test]
    fn a_zero_time_an_empty_window_or_a_stray_daily_second_fails_the_red_point_load() {
        let daily = |second| RedPointConfigRow {
            is_daily_refresh: true,
            daily_refresh_second: second,
            ..red_point(1, 100, 200)
        };
        let stray = RedPointConfigRow {
            daily_refresh_second: 60,
            ..red_point(1, 100, 200)
        };
        let bad = [
            red_point(1, 0, 200),
            red_point(1, 100, 0),
            red_point(1, 200, 200),
            stray,
            daily(86_400),
        ];

        for row in bad {
            let error = check_red_points(RED_POINT_OVERLAY, vec![row.clone()]);
            assert!(
                matches!(error, Err(PackError::Invalid { row: 0, .. })),
                "{row:?}"
            );
        }
        let repeated = vec![red_point(1, 100, 200), red_point(1, 300, 400)];
        assert!(check_red_points(RED_POINT_OVERLAY, repeated).is_err());
        assert!(check_red_points(RED_POINT_OVERLAY, vec![daily(86_399)]).is_ok());
    }

    #[test]
    fn two_open_windows_of_one_activity_fail_the_load_and_back_to_back_ones_load() {
        let overlapping = vec![schedule(1, 1002, 100, 200), schedule(2, 1002, 150, 300)];
        let back_to_back = vec![
            schedule(1, 1002, 100, 200),
            schedule(2, 1002, 200, 300),
            schedule(3, 1003, 150, 250),
        ];
        let closed_early = vec![
            H5ActivityScheduleRow {
                content_close_time: UnixMillis(150),
                ..schedule(1, 1002, 100, 200)
            },
            schedule(2, 1002, 150, 300),
        ];

        let overlapping = check_schedules(SCHEDULE_OVERLAY, overlapping, &known()).unwrap_err();
        let back_to_back = check_schedules(SCHEDULE_OVERLAY, back_to_back, &known()).unwrap();
        let closed_early = check_schedules(SCHEDULE_OVERLAY, closed_early, &known());

        assert!(
            matches!(overlapping, PackError::Invalid { .. }),
            "{overlapping}"
        );
        assert_eq!(back_to_back.len(), 3);
        assert!(closed_early.is_ok());
    }
}
