//! The buoyant combat tables: each activity's levels, one gallery per open day.

use serde::Deserialize;

use crate::error::PackError;
use crate::pack::PackDir;
use crate::table::{Row, Table};

const ACTIVITY_EXCEL: &str = "ExcelBinOutput/BuoyantCombatExcelConfigData.json";
const LEVEL_EXCEL: &str = "ExcelBinOutput/BuoyantCombatLevelExcelConfigData.json";

/// `BuoyantCombatExcelConfigData`, one row per activity.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BuoyantCombatRow {
    pub activity_id: u32,
    pub level_id_list: Vec<u32>,
}

impl Row for BuoyantCombatRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.activity_id
    }
}

/// `BuoyantCombatLevelExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BuoyantCombatLevelRow {
    pub id: u32,
    /// From 1, the schedule day the level opens on.
    pub day_index: u32,
    pub gallery_id: u32,
    /// Ascending; a score reaching one more of them is one score level higher.
    pub watcher_score: Vec<u32>,
}

impl BuoyantCombatLevelRow {
    /// Official `getScoreLevel`: how many leading watcher scores `score` reaches.
    pub fn score_level(&self, score: u32) -> u32 {
        let reached = self
            .watcher_score
            .iter()
            .take_while(|&&needed| score >= needed);

        u32::try_from(reached.count()).unwrap_or(u32::MAX)
    }
}

impl Row for BuoyantCombatLevelRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Debug, Default)]
pub struct BuoyantCombatTables {
    pub activities: Table<BuoyantCombatRow>,
    pub levels: Table<BuoyantCombatLevelRow>,
}

impl BuoyantCombatTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            activities: super::activity::table(pack, ACTIVITY_EXCEL, errors),
            levels: super::activity::table(pack, LEVEL_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 2] {
        [self.activities.len(), self.levels.len()]
    }

    /// Official `findLevelInfoMapByActivityId`: by day index, the first level of a day kept.
    pub fn levels_of(&self, activity_id: u32) -> Vec<&BuoyantCombatLevelRow> {
        let listed = self.activities.get(activity_id);
        let listed = listed.into_iter().flat_map(|row| &row.level_id_list);
        let mut levels: Vec<&BuoyantCombatLevelRow> = Vec::new();
        for level in listed.filter_map(|&id| self.levels.get(id)) {
            if levels.iter().all(|kept| kept.day_index != level.day_index) {
                levels.push(level);
            }
        }
        levels.sort_by_key(|level| level.day_index);

        levels
    }

    /// Official `findLevelInfoByActivityIdAndGalleryId`.
    pub fn level_of_gallery(
        &self,
        activity_id: u32,
        gallery_id: u32,
    ) -> Option<&BuoyantCombatLevelRow> {
        let levels = self.levels_of(activity_id).into_iter();
        levels
            .into_iter()
            .find(|level| level.gallery_id == gallery_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows<R: Row + for<'de> Deserialize<'de>>(json: &str) -> Table<R> {
        Table::from_rows("test", serde_json::from_str(json).unwrap()).unwrap()
    }

    #[test]
    fn an_activitys_levels_read_by_day_and_gallery() {
        let tables = BuoyantCombatTables {
            activities: rows(
                r#"[{"activityId": 5030, "id": 1, "levelIdList": [2, 1, 3],
                    "pushTipsId": 6012, "rewardPreviewId": 31601}]"#,
            ),
            levels: rows(
                r#"[{"dayIndex": 3, "galleryId": 8001, "groupId": 144004004, "id": 1,
                    "recommendLevel": [50, 70, 90], "watcherID": [1503004]},
                    {"dayIndex": 1, "galleryId": 8002, "id": 2},
                    {"dayIndex": 3, "galleryId": 8003, "id": 3}]"#,
            ),
        };

        let days: Vec<(u32, u32)> = tables
            .levels_of(5030)
            .iter()
            .map(|level| (level.day_index, level.gallery_id))
            .collect();
        assert_eq!(days, [(1, 8002), (3, 8001)]);
        assert_eq!(
            tables.level_of_gallery(5030, 8001).map(|level| level.id),
            Some(1)
        );
        assert!(tables.level_of_gallery(5030, 8003).is_none());
        assert!(tables.levels_of(5031).is_empty());
    }

    #[test]
    fn a_score_level_counts_the_watcher_scores_reached_in_order() {
        let level = BuoyantCombatLevelRow {
            watcher_score: vec![500, 1000, 2000],
            ..BuoyantCombatLevelRow::default()
        };
        let unordered = BuoyantCombatLevelRow {
            watcher_score: vec![500, 2000, 1000],
            ..BuoyantCombatLevelRow::default()
        };

        assert_eq!(level.score_level(0), 0);
        assert_eq!(level.score_level(499), 0);
        assert_eq!(level.score_level(500), 1);
        assert_eq!(level.score_level(1999), 2);
        assert_eq!(level.score_level(u32::MAX), 3);
        assert_eq!(unordered.score_level(1500), 1);
        assert_eq!(BuoyantCombatLevelRow::default().score_level(900), 0);
    }
}
