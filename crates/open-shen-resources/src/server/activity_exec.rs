use serde::Deserialize;

use crate::error::PackError;
use crate::excel::activity::NewActivityRow;
use crate::excel::quest_type::{TypeName, TypeNamed};
use crate::table::{MultiTable, Row, Table};

/// 3.4 `NewActivityActionType` names a reader here runs; any other loads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewActivityActionType {
    UnlockFleurFairDungeon,
    FleurFairOpenDungeonSection,
}

impl TypeNamed for NewActivityActionType {
    fn from_excel_name(name: &str) -> Option<Self> {
        match name {
            "NEW_ACTIVITY_ACTION_UNLOCK_FLEUR_FAIR_DUNGEON" => Some(Self::UnlockFleurFairDungeon),
            "NEW_ACTIVITY_ACTION_FLEUR_FAIR_OPEN_DUNGEON_SECTION" => {
                Some(Self::FleurFairOpenDungeonSection)
            }
            _ => None,
        }
    }
}

/// Official `NewActivityExec` with the activity day it ran on.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ActivityDayExec {
    pub activity_id: u32,
    /// From 1, the activity's first day.
    pub open_day: u32,
    #[serde(rename = "type")]
    pub exec_type: TypeName<NewActivityActionType>,
    #[serde(default)]
    pub param: Vec<String>,
}

impl Row for ActivityDayExec {
    type Key = u32;

    fn key(&self) -> u32 {
        self.activity_id
    }
}

/// An activity the excel lacks, a day 0 or a row given twice fails naming the row.
pub(crate) fn check_day_execs(
    path: &str,
    activities: &Table<NewActivityRow>,
    rows: Vec<ActivityDayExec>,
) -> Result<MultiTable<ActivityDayExec>, PackError> {
    for (row, exec) in rows.iter().enumerate() {
        let message = if !activities.contains(exec.activity_id) {
            format!("activity {} has no excel row", exec.activity_id)
        } else if exec.open_day == 0 {
            "openDay counts from 1".to_owned()
        } else if rows[..row].contains(exec) {
            "repeats an earlier row".to_owned()
        } else {
            continue;
        };
        let path = path.to_owned();
        return Err(PackError::Invalid { path, row, message });
    }

    Ok(MultiTable::from_rows(path, rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATH: &str = "Server/NewActivityExec.json";

    fn execs(json: &str) -> Result<MultiTable<ActivityDayExec>, PackError> {
        let activity = NewActivityRow {
            activity_id: 2003,
            ..NewActivityRow::default()
        };
        let activities = Table::from_rows("activities", vec![activity]).unwrap();
        check_day_execs(PATH, &activities, serde_json::from_str(json).unwrap())
    }

    #[test]
    fn section_and_unlock_rows_read_by_activity_in_file_order() {
        let json = r#"[
            {"activityId": 2003, "openDay": 1,
                "type": "NEW_ACTIVITY_ACTION_UNLOCK_FLEUR_FAIR_DUNGEON", "param": []},
            {"activityId": 2003, "openDay": 4,
                "type": "NEW_ACTIVITY_ACTION_FLEUR_FAIR_OPEN_DUNGEON_SECTION", "param": ["2"]}]"#;

        let execs = execs(json).unwrap();

        let open = ActivityDayExec {
            activity_id: 2003,
            open_day: 4,
            exec_type: TypeName::Known(NewActivityActionType::FleurFairOpenDungeonSection),
            param: vec!["2".to_owned()],
        };
        let rows = execs.get(2003);
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows[0].exec_type,
            TypeName::Known(NewActivityActionType::UnlockFleurFairDungeon)
        );
        assert_eq!(rows[1], open);
    }

    #[test]
    fn an_action_no_reader_runs_keeps_its_name() {
        let json = r#"[{"activityId": 2003, "openDay": 2,
            "type": "NEW_ACTIVITY_ACTION_FLEUR_FAIR_OPEN_MINIGAME", "param": ["1"]}]"#;

        let execs = execs(json).unwrap();

        let name = TypeName::Unknown("NEW_ACTIVITY_ACTION_FLEUR_FAIR_OPEN_MINIGAME".into());
        assert_eq!(execs.get(2003)[0].exec_type, name);
    }

    #[test]
    fn an_unknown_activity_a_day_0_or_a_repeated_row_fails_the_load() {
        let row = |activity: u32, day: u32| {
            format!(
                r#"{{"activityId": {activity}, "openDay": {day},
                "type": "NEW_ACTIVITY_ACTION_UNLOCK_FLEUR_FAIR_DUNGEON"}}"#
            )
        };
        let unknown = format!("[{}]", row(2004, 1));
        let day_0 = format!("[{}]", row(2003, 0));
        let repeated = format!("[{}, {}]", row(2003, 1), row(2003, 1));

        let errors = [unknown, day_0, repeated].map(|json| execs(&json).unwrap_err().to_string());

        assert_eq!(
            errors,
            [
                format!("{PATH}: row 0: activity 2004 has no excel row"),
                format!("{PATH}: row 0: openDay counts from 1"),
                format!("{PATH}: row 1: repeats an earlier row"),
            ]
        );
    }

    #[test]
    fn a_misspelt_field_is_refused() {
        let json = r#"[{"activityId": 2003, "openDays": 1,
            "type": "NEW_ACTIVITY_ACTION_UNLOCK_FLEUR_FAIR_DUNGEON"}]"#;

        assert!(serde_json::from_str::<Vec<ActivityDayExec>>(json).is_err());
    }
}
