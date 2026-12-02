//! Sign-in and op activity rows and their schedules, checked as official loads them.

use open_shen_types::{ItemCount, UnixMillis};
use serde::Deserialize;
use tracing::warn;

use crate::error::PackError;
use crate::excel::quest::{Typed, drop_padding};
use crate::excel::quest_type::{TypeName, TypeNamed};
use crate::excel::watcher::TriggerConfig;
use crate::excel::{UnknownField, item_counts, warn_unknown};
use crate::json::{Presence, read_rows};
use crate::pack::PackDir;
use crate::server::activity_schedule::ActivityScheduleRow;
use crate::server::bonus_activity_schedule::BonusActivityScheduleRow;
use crate::server::sign_in_schedule::SignInScheduleRow;
use crate::table::{MultiTable, Row, Table};

const SIGN_IN_COND_EXCEL: &str = "ExcelBinOutput/SignInCondExcelConfigData.json";
const SIGN_IN_DAY_EXCEL: &str = "ExcelBinOutput/SignInDayExcelConfigData.json";
const OP_ACTIVITY_EXCEL: &str = "ExcelBinOutput/OpActivityExcelConfigData.json";
const SIGN_IN_SCHEDULE_OVERLAY: &str = "Server/SignInSchedule.json";
const OP_ACTIVITY_SCHEDULE_OVERLAY: &str = "Server/OpActivitySchedule.json";
const BONUS_ACTIVITY_EXCEL: &str = "ExcelBinOutput/BonusActivityExcelConfigData.json";
const BONUS_ACTIVITY_SCHEDULE_OVERLAY: &str = "Server/BonusActivitySchedule.json";

const SIGN_IN_COND_UNKNOWN: &[UnknownField<SignInCondRow>] = &[("condList.type", |row| {
    row.cond_list
        .iter()
        .filter(|cond| cond.kind.known().is_none())
        .count()
})];

const BONUS_ACTIVITY_UNKNOWN: &[UnknownField<BonusActivityRow>] = &[("condList.type", |row| {
    row.cond_list
        .iter()
        .filter(|cond| cond.kind.known().is_none())
        .count()
})];

/// 3.4 `SignInCondType`; 7.2 rows use only the player level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignInCondType {
    PlayerLevel,
}

impl TypeNamed for SignInCondType {
    fn from_excel_name(name: &str) -> Option<Self> {
        (name == "SIGN_IN_COND_PLAYER_LEVEL").then_some(Self::PlayerLevel)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SignInCond {
    #[serde(rename = "type")]
    pub kind: TypeName<SignInCondType>,
    pub param_list: Vec<u32>,
}

impl Typed for SignInCond {
    fn is_padding(&self) -> bool {
        self.kind.is_blank()
    }
}

/// `SignInCondExcelConfigData`, the open conds of one sign-in config.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SignInCondRow {
    pub config_id: u32,
    #[serde(deserialize_with = "drop_padding")]
    pub cond_list: Vec<SignInCond>,
}

impl Row for SignInCondRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.config_id
    }
}

/// `SignInDayExcelConfigData`, one day's rewards; 7.2 spells its keys in PascalCase.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct SignInDayRow {
    pub config_id: u32,
    pub day_count: u32,
    #[serde(deserialize_with = "item_counts")]
    pub reward_item_list: Vec<ItemCount>,
}

impl Row for SignInDayRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.config_id
    }
}

/// `OpActivityExcelConfigData`, a double drop activity and its daily bonus count.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OpActivityRow {
    pub op_activity_id: u32,
    pub bonus_value: u32,
    /// `OpActivityBonusExcelConfigData` ids.
    pub bonus_list: Vec<u32>,
}

impl Row for OpActivityRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.op_activity_id
    }
}

/// `BonusActivityExcelConfigData`, a bonus activity and the sign-in conds that open it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BonusActivityRow {
    pub id: u32,
    #[serde(deserialize_with = "drop_padding")]
    pub cond_list: Vec<SignInCond>,
    /// Official adds the row itself as the watcher, keyed by `id`.
    pub trigger_config: TriggerConfig,
    pub progress: u32,
    #[serde(deserialize_with = "item_counts")]
    pub reward_item_list: Vec<ItemCount>,
}

impl Row for BonusActivityRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Debug, Default)]
pub struct OpActivityTables {
    /// Empty when the pack has no `Server/SignInSchedule.json`.
    pub sign_in_schedules: Table<SignInScheduleRow>,
    /// Empty without `Server/OpActivitySchedule.json`; `activity_id` is an `opActivityId`.
    pub op_activity_schedules: Table<ActivityScheduleRow>,
    pub sign_in_conds: Table<SignInCondRow>,
    /// By `ConfigId`, each config's days in file order.
    pub sign_in_days: MultiTable<SignInDayRow>,
    pub op_activities: Table<OpActivityRow>,
    /// Empty without `Server/BonusActivitySchedule.json`; official 3.4 has no such windows.
    pub bonus_activity_schedules: Table<BonusActivityScheduleRow>,
    pub bonus_activities: Table<BonusActivityRow>,
}

impl OpActivityTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        let now = UnixMillis::now();
        let sign_in_conds = super::activity::table(pack, SIGN_IN_COND_EXCEL, errors);
        warn_unknown(
            SIGN_IN_COND_EXCEL,
            sign_in_conds.iter().as_slice(),
            SIGN_IN_COND_UNKNOWN,
        );
        let op_activities = super::activity::table(pack, OP_ACTIVITY_EXCEL, errors);
        let bonus_activities = super::activity::table(pack, BONUS_ACTIVITY_EXCEL, errors);
        warn_unknown(
            BONUS_ACTIVITY_EXCEL,
            bonus_activities.iter().as_slice(),
            BONUS_ACTIVITY_UNKNOWN,
        );
        let sign_in_days = read_rows(pack, SIGN_IN_DAY_EXCEL, Presence::Optional)
            .map(|rows| MultiTable::from_rows(SIGN_IN_DAY_EXCEL, rows))
            .unwrap_or_else(|error| {
                errors.push(error);
                MultiTable::default()
            });
        let sign_in_schedules = read_rows(pack, SIGN_IN_SCHEDULE_OVERLAY, Presence::Optional)
            .and_then(|rows| {
                check_sign_in_schedules(SIGN_IN_SCHEDULE_OVERLAY, rows, &sign_in_conds, now)
            })
            .unwrap_or_else(|error| {
                errors.push(error);
                Table::default()
            });
        let op_activity_schedules =
            read_rows(pack, OP_ACTIVITY_SCHEDULE_OVERLAY, Presence::Optional)
                .and_then(|rows| {
                    check_op_activity_schedules(
                        OP_ACTIVITY_SCHEDULE_OVERLAY,
                        rows,
                        &op_activities,
                        now,
                    )
                })
                .unwrap_or_else(|error| {
                    errors.push(error);
                    Table::default()
                });
        let bonus_activity_schedules =
            read_rows(pack, BONUS_ACTIVITY_SCHEDULE_OVERLAY, Presence::Optional)
                .and_then(|rows| {
                    check_bonus_activity_schedules(
                        BONUS_ACTIVITY_SCHEDULE_OVERLAY,
                        rows,
                        &bonus_activities,
                        now,
                    )
                })
                .unwrap_or_else(|error| {
                    errors.push(error);
                    Table::default()
                });

        Self {
            sign_in_schedules,
            op_activity_schedules,
            sign_in_conds,
            sign_in_days,
            op_activities,
            bonus_activity_schedules,
            bonus_activities,
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 7] {
        [
            self.sign_in_schedules.len(),
            self.op_activity_schedules.len(),
            self.sign_in_conds.len(),
            self.sign_in_days.len(),
            self.op_activities.len(),
            self.bonus_activity_schedules.len(),
            self.bonus_activities.len(),
        ]
    }
}

/// Official `rewriteDbSignInConfig` and `checkDbSignInConfig`: rows ended by `now` are dropped.
fn check_sign_in_schedules(
    path: &str,
    rows: Vec<SignInScheduleRow>,
    conds: &Table<SignInCondRow>,
    now: UnixMillis,
) -> Result<Table<SignInScheduleRow>, PackError> {
    for (row, schedule) in rows.iter().enumerate() {
        check_window(path, row, schedule.begin_time, schedule.end_time)?;
        if now < schedule.end_time && !conds.contains(schedule.config_id) {
            let message = format!("config {} has no sign-in cond row", schedule.config_id);
            let path = path.to_owned();
            return Err(PackError::Invalid { path, row, message });
        }
    }

    let all = Table::from_rows(path, rows)?;

    Ok(drop_ended(path, &all, |row| row.end_time, now))
}

/// Official `rewriteDbOpActivityConfig` and `checkDbOpActivityConfig`: no overlap, ended dropped.
fn check_op_activity_schedules(
    path: &str,
    rows: Vec<ActivityScheduleRow>,
    activities: &Table<OpActivityRow>,
    now: UnixMillis,
) -> Result<Table<ActivityScheduleRow>, PackError> {
    for (row, schedule) in rows.iter().enumerate() {
        check_window(path, row, schedule.begin_time, schedule.end_time)?;
        if schedule.end_time <= now {
            continue;
        }
        if !activities.contains(schedule.activity_id) {
            let message = format!("op activity {} has no excel row", schedule.activity_id);
            let path = path.to_owned();
            return Err(PackError::Invalid { path, row, message });
        }
        if let Some(earlier) = rows[..row]
            .iter()
            .find(|earlier| now < earlier.end_time && overlap(earlier, schedule))
        {
            let message = format!(
                "overlaps schedule {} of the same activity",
                earlier.schedule_id
            );
            let path = path.to_owned();
            return Err(PackError::Invalid { path, row, message });
        }
    }

    let all = Table::from_rows(path, rows)?;

    Ok(drop_ended(path, &all, |row| row.end_time, now))
}

/// As the op activity schedules less the overlap; ids the stripped 7.2 table lacks only warn.
fn check_bonus_activity_schedules(
    path: &str,
    rows: Vec<BonusActivityScheduleRow>,
    bonus_activities: &Table<BonusActivityRow>,
    now: UnixMillis,
) -> Result<Table<BonusActivityScheduleRow>, PackError> {
    for (row, schedule) in rows.iter().enumerate() {
        if schedule.begin_time != schedule.end_time {
            check_window(path, row, schedule.begin_time, schedule.end_time)?;
        }
    }

    let all = Table::from_rows(path, rows)?;
    let current = drop_ended(path, &all, |row| row.end_time, now);
    let unknown: Vec<u32> = current
        .iter()
        .map(|row| row.bonus_activity_id)
        .filter(|&id| !bonus_activities.contains(id))
        .collect();
    if unknown.is_empty() {
        return Ok(current);
    }

    warn!("{path}: bonus activities {unknown:?} have no excel row; their windows are dropped");
    let known = current
        .iter()
        .filter(|row| !unknown.contains(&row.bonus_activity_id));

    Ok(Table::from_rows(path, known.cloned().collect()).expect("a subset of a loaded table"))
}

fn drop_ended<R: Row + Clone>(
    path: &str,
    all: &Table<R>,
    end: fn(&R) -> UnixMillis,
    now: UnixMillis,
) -> Table<R> {
    let current = all.iter().filter(|row| now < end(row)).cloned().collect();
    Table::from_rows(path, current).expect("a loaded table's rows have unique keys")
}

fn check_window(
    path: &str,
    row: usize,
    begin: UnixMillis,
    end: UnixMillis,
) -> Result<(), PackError> {
    if begin < end {
        return Ok(());
    }
    let message = format!("ends at {}, not after its begin {}", end.0, begin.0);
    Err(PackError::Invalid {
        path: path.to_owned(),
        row,
        message,
    })
}

/// A schedule id given twice is left to `Table::from_rows`, which reports it as a duplicate.
fn overlap(first: &ActivityScheduleRow, second: &ActivityScheduleRow) -> bool {
    first.schedule_id != second.schedule_id
        && first.activity_id == second.activity_id
        && first.begin_time < second.end_time
        && second.begin_time < first.end_time
}

#[cfg(test)]
mod tests {
    use open_shen_types::ItemId;

    use super::*;
    use crate::excel::watcher_type::WatcherTriggerType;

    const SIGN_IN: &str = "Server/SignInSchedule.json";
    const OP: &str = "Server/OpActivitySchedule.json";
    const BONUS: &str = "Server/BonusActivitySchedule.json";
    const BEFORE_ALL: UnixMillis = UnixMillis(0);
    const LOAD_AT: UnixMillis = UnixMillis(250);

    fn sign_in(schedule_id: u32, config_id: u32, begin: u64, end: u64) -> SignInScheduleRow {
        SignInScheduleRow {
            schedule_id,
            config_id,
            begin_time: UnixMillis(begin),
            end_time: UnixMillis(end),
        }
    }

    fn op(schedule_id: u32, activity_id: u32, begin: u64, end: u64) -> ActivityScheduleRow {
        ActivityScheduleRow {
            schedule_id,
            activity_id,
            begin_time: UnixMillis(begin),
            end_time: UnixMillis(end),
        }
    }

    fn conds() -> Table<SignInCondRow> {
        let row = SignInCondRow {
            config_id: 1001,
            ..SignInCondRow::default()
        };
        Table::from_rows("conds", vec![row]).unwrap()
    }

    fn activities() -> Table<OpActivityRow> {
        let row = |op_activity_id| OpActivityRow {
            op_activity_id,
            bonus_value: 3,
            ..OpActivityRow::default()
        };
        Table::from_rows("activities", vec![row(201), row(202)]).unwrap()
    }

    #[test]
    fn sign_in_schedules_load_keyed_by_schedule_id_and_may_be_empty() {
        let rows = vec![sign_in(2, 1001, 100, 200), sign_in(1, 1001, 150, 300)];

        let table = check_sign_in_schedules(SIGN_IN, rows, &conds(), BEFORE_ALL).unwrap();
        let empty = check_sign_in_schedules(SIGN_IN, Vec::new(), &conds(), BEFORE_ALL).unwrap();

        let ids: Vec<u32> = table.iter().map(|row| row.schedule_id).collect();
        assert_eq!(ids, [1, 2]);
        assert!(empty.is_empty());
    }

    #[test]
    fn a_sign_in_schedule_given_twice_or_with_an_empty_window_fails_the_load() {
        let twice = vec![sign_in(1, 1001, 100, 200), sign_in(1, 1001, 300, 400)];
        let empty = vec![sign_in(1, 1001, 100, 200), sign_in(2, 1001, 200, 200)];
        let backwards = vec![sign_in(3, 1001, 300, 200)];

        let twice = check_sign_in_schedules(SIGN_IN, twice, &conds(), BEFORE_ALL).unwrap_err();
        let empty = check_sign_in_schedules(SIGN_IN, empty, &conds(), BEFORE_ALL).unwrap_err();
        let backwards =
            check_sign_in_schedules(SIGN_IN, backwards, &conds(), BEFORE_ALL).unwrap_err();

        assert!(matches!(twice, PackError::DuplicateKey { .. }));
        assert!(
            matches!(empty, PackError::Invalid { row: 1, .. }),
            "{empty}"
        );
        assert!(
            matches!(backwards, PackError::Invalid { row: 0, .. }),
            "{backwards}"
        );
    }

    #[test]
    fn a_sign_in_schedule_naming_a_config_without_conds_fails_the_load() {
        let rows = vec![sign_in(1, 1001, 100, 200), sign_in(2, 9999, 100, 200)];

        let error = check_sign_in_schedules(SIGN_IN, rows, &conds(), BEFORE_ALL).unwrap_err();

        assert!(
            matches!(error, PackError::Invalid { row: 1, .. }),
            "{error}"
        );
        assert!(error.to_string().contains("9999"), "{error}");
    }

    #[test]
    fn op_activity_schedules_load_keyed_by_schedule_id_and_may_be_empty() {
        let rows = vec![
            op(3, 202, 100, 200),
            op(1, 201, 100, 200),
            op(2, 201, 200, 300),
        ];

        let table = check_op_activity_schedules(OP, rows, &activities(), BEFORE_ALL).unwrap();
        let empty = check_op_activity_schedules(OP, Vec::new(), &activities(), BEFORE_ALL).unwrap();

        let ids: Vec<u32> = table.iter().map(|row| row.schedule_id).collect();
        assert_eq!(ids, [1, 2, 3]);
        assert!(empty.is_empty());
    }

    #[test]
    fn an_op_activity_schedule_given_twice_or_with_an_empty_window_fails_the_load() {
        let twice = vec![op(1, 201, 100, 200), op(1, 202, 100, 200)];
        let overlapping = vec![op(1, 201, 100, 200), op(1, 201, 150, 250)];
        let empty = vec![op(1, 201, 300, 300)];

        let twice = check_op_activity_schedules(OP, twice, &activities(), BEFORE_ALL).unwrap_err();
        let overlapping =
            check_op_activity_schedules(OP, overlapping, &activities(), BEFORE_ALL).unwrap_err();
        let empty = check_op_activity_schedules(OP, empty, &activities(), BEFORE_ALL).unwrap_err();

        assert!(matches!(twice, PackError::DuplicateKey { .. }));
        assert!(
            matches!(overlapping, PackError::DuplicateKey { .. }),
            "{overlapping}"
        );
        assert!(
            matches!(empty, PackError::Invalid { row: 0, .. }),
            "{empty}"
        );
    }

    #[test]
    fn an_op_activity_schedule_naming_an_unknown_activity_fails_the_load() {
        let rows = vec![op(1, 201, 100, 200), op(2, 999, 100, 200)];

        let error = check_op_activity_schedules(OP, rows, &activities(), BEFORE_ALL).unwrap_err();

        assert!(
            matches!(error, PackError::Invalid { row: 1, .. }),
            "{error}"
        );
        assert!(error.to_string().contains("999"), "{error}");
    }

    #[test]
    fn two_overlapping_schedules_of_one_op_activity_fail_the_load() {
        let rows = vec![
            op(1, 201, 100, 200),
            op(2, 202, 150, 250),
            op(3, 201, 199, 300),
        ];

        let error = check_op_activity_schedules(OP, rows, &activities(), BEFORE_ALL).unwrap_err();

        assert!(
            matches!(error, PackError::Invalid { row: 2, .. }),
            "{error}"
        );
    }

    #[test]
    fn a_sign_in_schedule_ended_by_the_load_is_dropped_before_its_config_is_checked() {
        let rows = vec![
            sign_in(1, 1001, 100, 200),
            sign_in(2, 9999, 100, LOAD_AT.0),
            sign_in(3, 1001, 200, 400),
        ];

        let table = check_sign_in_schedules(SIGN_IN, rows, &conds(), LOAD_AT).unwrap();

        let ids: Vec<u32> = table.iter().map(|row| row.schedule_id).collect();
        assert_eq!(ids, [3]);
    }

    #[test]
    fn an_ended_sign_in_schedule_still_fails_on_a_bad_window_or_a_repeated_id() {
        let backwards = vec![sign_in(1, 1001, 200, 100), sign_in(2, 1001, 200, 400)];
        let twice = vec![sign_in(1, 1001, 100, 200), sign_in(1, 1001, 120, 220)];

        let backwards = check_sign_in_schedules(SIGN_IN, backwards, &conds(), LOAD_AT).unwrap_err();
        let twice = check_sign_in_schedules(SIGN_IN, twice, &conds(), LOAD_AT).unwrap_err();

        assert!(
            matches!(backwards, PackError::Invalid { row: 0, .. }),
            "{backwards}"
        );
        assert!(matches!(twice, PackError::DuplicateKey { .. }), "{twice}");
    }

    #[test]
    fn an_op_activity_schedule_ended_by_the_load_skips_the_activity_and_overlap_checks() {
        let rows = vec![
            op(1, 999, 100, 200),
            op(2, 201, 100, 200),
            op(3, 201, 150, 300),
            op(4, 202, 300, 300),
        ];
        let current = rows[..3].to_vec();

        let table = check_op_activity_schedules(OP, current, &activities(), LOAD_AT).unwrap();
        let empty = check_op_activity_schedules(OP, rows, &activities(), LOAD_AT).unwrap_err();

        let ids: Vec<u32> = table.iter().map(|row| row.schedule_id).collect();
        assert_eq!(ids, [3]);
        assert!(
            matches!(empty, PackError::Invalid { row: 3, .. }),
            "{empty}"
        );
    }

    fn bonus(bonus_activity_id: u32, begin: u64, end: u64) -> BonusActivityScheduleRow {
        BonusActivityScheduleRow {
            bonus_activity_id,
            begin_time: UnixMillis(begin),
            end_time: UnixMillis(end),
        }
    }

    fn bonus_activities() -> Table<BonusActivityRow> {
        let row = |id| BonusActivityRow {
            id,
            ..BonusActivityRow::default()
        };
        Table::from_rows("bonus", vec![row(50_001), row(50_002)]).unwrap()
    }

    #[test]
    fn bonus_activity_schedules_load_keyed_by_bonus_activity_and_may_be_empty() {
        let rows = vec![bonus(50_002, 100, 200), bonus(50_001, 100, 200)];
        let bonuses = bonus_activities();

        let table = check_bonus_activity_schedules(BONUS, rows, &bonuses, BEFORE_ALL).unwrap();
        let empty = check_bonus_activity_schedules(BONUS, Vec::new(), &bonuses, BEFORE_ALL);

        let ids: Vec<u32> = table.iter().map(|row| row.bonus_activity_id).collect();
        assert_eq!(ids, [50_001, 50_002]);
        assert!(empty.unwrap().is_empty());
    }

    #[test]
    fn a_bonus_activity_schedule_given_twice_or_ending_before_its_begin_fails_the_load() {
        let twice = vec![bonus(50_001, 100, 200), bonus(50_001, 300, 400)];
        let reversed = vec![bonus(50_001, 100, 200), bonus(50_002, 300, 200)];
        let bonuses = bonus_activities();

        let twice = check_bonus_activity_schedules(BONUS, twice, &bonuses, BEFORE_ALL);
        let reversed = check_bonus_activity_schedules(BONUS, reversed, &bonuses, BEFORE_ALL);

        let (twice, reversed) = (twice.unwrap_err(), reversed.unwrap_err());
        assert!(matches!(twice, PackError::DuplicateKey { .. }), "{twice}");
        assert!(
            matches!(reversed, PackError::Invalid { row: 1, .. }),
            "{reversed}"
        );
    }

    #[test]
    fn a_bonus_activity_schedule_ending_at_its_begin_loads_as_an_empty_window() {
        let rows = vec![bonus(50_001, 100, 400), bonus(50_002, 300, 300)];

        let table = check_bonus_activity_schedules(BONUS, rows, &bonus_activities(), LOAD_AT);

        let ids: Vec<u32> = table
            .unwrap()
            .iter()
            .map(|row| row.bonus_activity_id)
            .collect();
        assert_eq!(ids, [50_001, 50_002]);
    }

    #[test]
    fn a_bonus_activity_schedule_naming_an_unknown_bonus_activity_is_dropped() {
        let rows = vec![
            bonus(50_004, 100, LOAD_AT.0),
            bonus(50_001, 100, 400),
            bonus(50_005, 100, 400),
        ];

        let table = check_bonus_activity_schedules(BONUS, rows, &bonus_activities(), LOAD_AT);

        let ids: Vec<u32> = table
            .unwrap()
            .iter()
            .map(|row| row.bonus_activity_id)
            .collect();
        assert_eq!(ids, [50_001]);
    }

    #[test]
    fn a_bonus_activity_row_reads_its_conds_and_rewards_without_padding_and_its_watcher() {
        let json = r#"{"bonusActivityId": 1, "condList": [{"paramList": [10, 0],
            "type": "SIGN_IN_COND_PLAYER_LEVEL"}, {"paramList": [0, 0]}], "id": 50001,
            "progress": 1, "rewardItemList": [{"count": 1, "id": 1023}, {}],
            "triggerConfig": {"paramList": ["3", "3"],
            "triggerType": "TRIGGER_FINISH_TOWER_LEVEL"}, "watcherId": 50001}"#;

        let row: BonusActivityRow = serde_json::from_str(json).unwrap();

        let level = SignInCond {
            kind: TypeName::Known(SignInCondType::PlayerLevel),
            param_list: vec![10, 0],
        };
        let trigger = TriggerConfig {
            trigger: TypeName::Known(WatcherTriggerType::FinishTowerLevel),
            params: ["3", "3", "", "", ""].map(Box::from),
        };
        assert_eq!((row.id, row.cond_list), (50_001, vec![level]));
        assert_eq!((row.trigger_config, row.progress), (trigger, 1));
        let ticket = ItemCount {
            item: ItemId(1023),
            count: 1,
        };
        assert_eq!(row.reward_item_list, [ticket]);
    }

    #[test]
    fn sign_in_rows_read_their_conds_and_day_rewards_without_padding() {
        let cond = r#"{"JCDDGMCHOIN": 7, "condList": [{"paramList": [10, 0],
            "type": "SIGN_IN_COND_PLAYER_LEVEL"}, {"paramList": [0, 0]}], "configId": 1001}"#;
        let day = r#"{"ConfigId": 1001, "DayCount": 2, "PeriodId": 1, "RewardItemList":
            [{"Count": 10, "ItemId": 104012, "Quality": 1}, {}, {}, {}, {}]}"#;

        let cond: SignInCondRow = serde_json::from_str(cond).unwrap();
        let day: SignInDayRow = serde_json::from_str(day).unwrap();

        let level = SignInCond {
            kind: TypeName::Known(SignInCondType::PlayerLevel),
            param_list: vec![10, 0],
        };
        assert_eq!(cond.cond_list, [level]);
        let reward = ItemCount {
            item: open_shen_types::ItemId(104_012),
            count: 10,
        };
        assert_eq!((day.config_id, day.day_count), (1001, 2));
        assert_eq!(day.reward_item_list, [reward]);
    }

    #[test]
    fn an_op_activity_row_reads_its_bonus_value_and_bonuses() {
        let json = r#"{"bonusList": [1011, 1008], "bonusType": "TYPE_DAILY", "bonusValue": 3,
            "icon": 2, "opActivityId": 201, "tabText": "UI_OPACTIVITY_TAB_3"}"#;

        let row: OpActivityRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.op_activity_id, row.bonus_value), (201, 3));
        assert_eq!(row.bonus_list, [1011, 1008]);
    }
}
