//! The ranked match level tables: each level's gallery, under the play key its watchers name.

use serde::Deserialize;

use crate::error::PackError;
use crate::pack::PackDir;
use crate::table::{Row, Table};

const SHOOTING_EXCEL: &str = "ExcelBinOutput/ActivityRankedMatchShootingLevelExcelConfigData.json";
const PUZZLE_EXCEL: &str = "ExcelBinOutput/ActivityRankedMatchPuzzleLevelExcelConfigData.json";
const SNOW_BALL_EXCEL: &str = "ExcelBinOutput/ActivityRankedMatchSnowBallLevelExcelConfigData.json";
const TRAIN_EXCEL: &str = "ExcelBinOutput/ActivityRankedMatchTrainLevelExcelConfigData.json";

/// The columns the four `ActivityRankedMatch*LevelExcelConfigData` tables share.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct RankedMatchLevelRow {
    #[serde(rename = "levelID")]
    pub level_id: u32,
    #[serde(rename = "galleryId")]
    pub gallery_id: u32,
}

impl Row for RankedMatchLevelRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.level_id
    }
}

#[derive(Debug, Default)]
pub struct RankedMatchTables {
    pub shooting: Table<RankedMatchLevelRow>,
    pub puzzle: Table<RankedMatchLevelRow>,
    pub snow_ball: Table<RankedMatchLevelRow>,
    pub train: Table<RankedMatchLevelRow>,
}

impl RankedMatchTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            shooting: super::activity::table(pack, SHOOTING_EXCEL, errors),
            puzzle: super::activity::table(pack, PUZZLE_EXCEL, errors),
            snow_ball: super::activity::table(pack, SNOW_BALL_EXCEL, errors),
            train: super::activity::table(pack, TRAIN_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 4] {
        [
            self.shooting.len(),
            self.puzzle.len(),
            self.snow_ball.len(),
            self.train.len(),
        ]
    }

    /// The play key and level of the level naming `gallery_id`, as the watcher rows spell them.
    pub fn level_of_gallery(&self, gallery_id: u32) -> Option<(&'static str, u32)> {
        let plays = [
            ("RankedMatchShooting", &self.shooting),
            ("RankedMatchPuzzle", &self.puzzle),
            ("RankedMatchSnowBall", &self.snow_ball),
            ("RankedMatchTrain", &self.train),
        ];

        plays.into_iter().find_map(|(play, levels)| {
            let level = levels.iter().find(|row| row.gallery_id == gallery_id)?;
            Some((play, level.level_id))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn levels(path: &str, rows: &[(u32, u32)]) -> Table<RankedMatchLevelRow> {
        let rows = rows
            .iter()
            .map(|&(level_id, gallery_id)| RankedMatchLevelRow {
                level_id,
                gallery_id,
            })
            .collect();
        Table::from_rows(path, rows).unwrap()
    }

    #[test]
    fn a_level_row_reads_its_7_2_shape() {
        let row = r#"{"activityID": 2050, "dungeonId": 10932, "galleryId": 90402, "levelID": 2,
            "medalScoreList": [2000, 4000, 6000], "openDay": 1, "watcherList": [12050404]}"#;

        let row: RankedMatchLevelRow = serde_json::from_str(row).unwrap();

        assert_eq!((row.level_id, row.gallery_id), (2, 90402));
    }

    #[test]
    fn each_table_s_gallery_finds_its_play_key_and_level() {
        let tables = RankedMatchTables {
            shooting: levels(SHOOTING_EXCEL, &[(1, 90401), (2, 90402)]),
            puzzle: levels(PUZZLE_EXCEL, &[(6, 90606)]),
            snow_ball: levels(SNOW_BALL_EXCEL, &[(4, 90904)]),
            train: levels(TRAIN_EXCEL, &[(3, 90703)]),
        };

        assert_eq!(
            tables.level_of_gallery(90402),
            Some(("RankedMatchShooting", 2))
        );
        assert_eq!(
            tables.level_of_gallery(90606),
            Some(("RankedMatchPuzzle", 6))
        );
        assert_eq!(
            tables.level_of_gallery(90904),
            Some(("RankedMatchSnowBall", 4))
        );
        assert_eq!(
            tables.level_of_gallery(90703),
            Some(("RankedMatchTrain", 3))
        );
        assert_eq!(tables.level_of_gallery(90801), None);
    }
}
