//! The Aster tables: its mid phase's camp refreshes, each camp's groups, the preview and phases.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::error::PackError;
use crate::pack::PackDir;
use crate::table::{Row, Table};

const MID_EXCEL: &str = "ExcelBinOutput/AsterMidExcelConfigData.json";
const MID_GROUPS_EXCEL: &str = "ExcelBinOutput/AsterMidGroupsExcelConfigData.json";
const PREVIEW_EXCEL: &str = "ExcelBinOutput/AsterActivityPerviewExcelConfigData.json";
const STAGE_EXCEL: &str = "ExcelBinOutput/AsterStageExcelConfigData.json";

/// `AsterMidExcelConfigData`: one refresh of the mid phase and the camps it lays out.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AsterMidRow {
    pub id: u32,
    pub camp_vec: Vec<u32>,
}

impl Row for AsterMidRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `AsterMidGroupsExcelConfigData`, keyed by camp.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AsterMidGroupsRow {
    pub id: u32,
    pub group_id: u32,
    pub battle_group_vec: Vec<u32>,
}

impl Row for AsterMidGroupsRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `AsterActivityPerviewExcelConfigData` (the 3.4 spelling), keyed by activity.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AsterPreviewRow {
    pub activity_id: u32,
    pub activity_stay_time: u32,
}

impl Row for AsterPreviewRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.activity_id
    }
}

/// `AsterStageExcelConfigData`: a phase is its `chapterId`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AsterStageRow {
    pub id: u32,
    pub activity_id: u32,
    pub chapter_id: u32,
    pub openday: u32,
}

impl Row for AsterStageRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Debug, Default)]
pub struct AsterTables {
    pub mids: Table<AsterMidRow>,
    pub mid_groups: Table<AsterMidGroupsRow>,
    pub previews: Table<AsterPreviewRow>,
    pub stages: Table<AsterStageRow>,
}

impl AsterTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            mids: super::activity::table(pack, MID_EXCEL, errors),
            mid_groups: super::activity::table(pack, MID_GROUPS_EXCEL, errors),
            previews: super::activity::table(pack, PREVIEW_EXCEL, errors),
            stages: super::activity::table(pack, STAGE_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 4] {
        [
            self.mids.len(),
            self.mid_groups.len(),
            self.previews.len(),
            self.stages.len(),
        ]
    }

    /// Official `aster_mid_group_camp_map_`: a camp's group and its battle groups.
    pub fn camp_of_group(&self, group_id: u32) -> Option<u32> {
        let mut by_group = BTreeMap::new();
        for camp in self.mid_groups.iter() {
            by_group.insert(camp.group_id, camp.id);
            for &battle in &camp.battle_group_vec {
                by_group.insert(battle, camp.id);
            }
        }

        by_group.get(&group_id).copied()
    }

    /// Official `getAsterPhaseOpenDay`: the activity's stage of that chapter, 0 without one.
    pub fn phase_open_day(&self, activity_id: u32, phase: u32) -> u32 {
        let mut stages = self.stages.iter();
        let stage = stages.find(|row| row.activity_id == activity_id && row.chapter_id == phase);
        stage.map_or(0, |row| row.openday)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows<R: Row + for<'de> Deserialize<'de>>(json: &str) -> Table<R> {
        Table::from_rows("test", serde_json::from_str(json).unwrap()).unwrap()
    }

    #[test]
    fn a_camp_is_found_by_its_group_or_any_battle_group() {
        let tables = AsterTables {
            mid_groups: rows(
                r#"[{"battleGroupVec": [302001058], "groupId": 302001020, "id": 1011},
                    {"battleGroupVec": [302001065, 302001066], "groupId": 302001021, "id": 1012}]"#,
            ),
            ..AsterTables::default()
        };

        assert_eq!(tables.camp_of_group(302_001_020), Some(1011));
        assert_eq!(tables.camp_of_group(302_001_058), Some(1011));
        assert_eq!(tables.camp_of_group(302_001_066), Some(1012));
        assert_eq!(tables.camp_of_group(302_001_099), None);
    }

    #[test]
    fn a_phase_opens_on_its_chapters_day() {
        let tables = AsterTables {
            stages: rows(
                r#"[{"activityId": 2001, "chapterId": 1, "id": 1, "openday": 1},
                    {"activityId": 2001, "chapterId": 2, "id": 2, "openday": 3},
                    {"activityId": 2002, "chapterId": 3, "id": 3, "openday": 7}]"#,
            ),
            ..AsterTables::default()
        };

        assert_eq!(tables.phase_open_day(2001, 2), 3);
        assert_eq!(tables.phase_open_day(2001, 3), 0);
        assert_eq!(tables.phase_open_day(2002, 3), 7);
    }
}
