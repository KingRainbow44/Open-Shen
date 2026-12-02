//! `NewActivityTimeGroupExcelConfigData`, groups an activity loads only in some game hours.

use std::collections::BTreeSet;

use open_shen_types::GroupId;
use serde::Deserialize;

use crate::error::PackError;
use crate::table::{Row, Table};

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ActivityTimeGroupRow {
    pub id: u32,
    /// `[0, 6]`: the game hours `[begin, end)` the groups stay loaded in.
    pub duration: Vec<u32>,
    pub group_id_list: Vec<GroupId>,
}

impl Row for ActivityTimeGroupRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// Official `checkNewActivityTimeGroupConfig`, less its dynamic load check of each group's Lua.
pub(crate) fn check_time_groups(
    path: &str,
    rows: Vec<ActivityTimeGroupRow>,
) -> Result<Table<ActivityTimeGroupRow>, PackError> {
    let invalid = |row, message| PackError::Invalid {
        path: path.to_owned(),
        row,
        message,
    };

    let mut seen = BTreeSet::new();
    for (row, group) in rows.iter().enumerate() {
        let &[begin, end] = group.duration.as_slice() else {
            let message = format!("duration {:?} is not two hours", group.duration);
            return Err(invalid(row, message));
        };
        if begin > 23 || end == 0 || end > 24 {
            return Err(invalid(
                row,
                format!("invalid duration {:?}", group.duration),
            ));
        }
        if let Some(twice) = group.group_id_list.iter().find(|id| !seen.insert(**id)) {
            return Err(invalid(row, format!("group {twice} is in two time groups")));
        }
    }

    Table::from_rows(path, rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATH: &str = "ExcelBinOutput/NewActivityTimeGroupExcelConfigData.json";

    fn time_groups(json: &str) -> Result<Table<ActivityTimeGroupRow>, PackError> {
        check_time_groups(PATH, serde_json::from_str(json).unwrap())
    }

    #[test]
    fn a_time_group_reads_its_hours_and_groups() {
        let json = r#"[{"duration": [0, 6], "groupIdList": [133001603], "id": 5024001}]"#;

        let groups = time_groups(json).unwrap();

        let row = groups.get(5024001).unwrap();
        assert_eq!(row.duration, [0, 6]);
        assert_eq!(row.group_id_list, [GroupId(133_001_603)]);
    }

    #[test]
    fn a_duration_not_of_two_hours_in_the_day_fails_the_load() {
        let fails = |duration: &str| {
            let json = format!(r#"[{{"duration": {duration}, "groupIdList": [1], "id": 7}}]"#);
            time_groups(&json).unwrap_err().to_string()
        };

        assert_eq!(
            fails("[6]"),
            format!("{PATH}: row 0: duration [6] is not two hours")
        );
        assert_eq!(
            fails("[24, 24]"),
            format!("{PATH}: row 0: invalid duration [24, 24]")
        );
        assert_eq!(
            fails("[0, 0]"),
            format!("{PATH}: row 0: invalid duration [0, 0]")
        );
        assert_eq!(
            fails("[0, 25]"),
            format!("{PATH}: row 0: invalid duration [0, 25]")
        );
        assert!(time_groups(r#"[{"duration": [23, 24], "groupIdList": [1], "id": 7}]"#).is_ok());
    }

    #[test]
    fn a_group_in_two_time_groups_fails_the_load() {
        let json = r#"[{"duration": [0, 6], "groupIdList": [1, 2], "id": 7},
            {"duration": [6, 12], "groupIdList": [2], "id": 8}]"#;

        let error = time_groups(json).unwrap_err().to_string();

        assert_eq!(
            error,
            format!("{PATH}: row 1: group 2 is in two time groups")
        );
    }
}
