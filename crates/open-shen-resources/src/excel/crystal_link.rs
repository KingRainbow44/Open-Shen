//! The crystal link tables behind its levels, difficulties and team buffs.

use serde::Deserialize;

use crate::error::PackError;
use crate::pack::PackDir;
use crate::table::{Row, Table};

const LEVEL_EXCEL: &str = "ExcelBinOutput/ActivityCrystalLinkLevelExcelConfigData.json";
const DIFFICULTY_EXCEL: &str = "ExcelBinOutput/ActivityCrystalLinkDifficultyExcelConfigData.json";
const COND_BUFF_EXCEL: &str = "ExcelBinOutput/ActivityCrystalLinkCondBuffExcelConfigData.json";
const EFFECT_BUFF_EXCEL: &str = "ExcelBinOutput/ActivityCrystalLinkEffectBuffExcelConfigData.json";

/// `ActivityCrystalLinkLevelExcelConfigData`, one level of a schedule.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CrystalLinkLevelRow {
    pub level_id: u32,
    pub schedule_id: u32,
    /// From 1; official opens the level by a day exec, this is the client's day.
    pub open_day: u32,
    pub dungeon_id: u32,
    /// `TrialAvatarExcelConfigData` ids.
    pub trial_avatar_list: Vec<u32>,
    pub cond_buff_id_list: Vec<u32>,
    pub effect_buff_id_list: Vec<u32>,
    pub watcher_id_list: Vec<u32>,
}

impl Row for CrystalLinkLevelRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.level_id
    }
}

/// `ActivityCrystalLinkDifficultyExcelConfigData`, keyed by schedule and difficulty id.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CrystalLinkDifficultyRow {
    pub schedule_id: u32,
    pub difficulty_id: u32,
    pub dungeon_level: u32,
    pub score_ratio: f32,
}

impl Row for CrystalLinkDifficultyRow {
    type Key = (u32, u32);

    fn key(&self) -> (u32, u32) {
        (self.schedule_id, self.difficulty_id)
    }
}

/// A cond or an effect buff row: the ability group it adds to the team.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CrystalLinkBuffRow {
    pub buff_id: u32,
    pub ability_group_name: String,
    /// Equal to the group's name; added as one ability when the pack lacks the group.
    pub ability_name: String,
}

impl Row for CrystalLinkBuffRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.buff_id
    }
}

#[derive(Debug, Default)]
pub struct CrystalLinkTables {
    pub levels: Table<CrystalLinkLevelRow>,
    pub difficulties: Table<CrystalLinkDifficultyRow>,
    pub cond_buffs: Table<CrystalLinkBuffRow>,
    pub effect_buffs: Table<CrystalLinkBuffRow>,
}

impl CrystalLinkTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            levels: super::activity::table(pack, LEVEL_EXCEL, errors),
            difficulties: super::activity::table(pack, DIFFICULTY_EXCEL, errors),
            cond_buffs: super::activity::table(pack, COND_BUFF_EXCEL, errors),
            effect_buffs: super::activity::table(pack, EFFECT_BUFF_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 4] {
        [
            self.levels.len(),
            self.difficulties.len(),
            self.cond_buffs.len(),
            self.effect_buffs.len(),
        ]
    }

    /// Official `findScheduleLevelIdVec`: the schedule's levels in id order.
    pub fn schedule_levels(&self, schedule_id: u32) -> impl Iterator<Item = &CrystalLinkLevelRow> {
        let levels = self.levels.iter();

        levels.filter(move |row| row.schedule_id == schedule_id)
    }

    pub fn difficulty(
        &self,
        schedule_id: u32,
        difficulty_id: u32,
    ) -> Option<&CrystalLinkDifficultyRow> {
        self.difficulties.get((schedule_id, difficulty_id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tables() -> CrystalLinkTables {
        let level = |level_id, schedule_id| CrystalLinkLevelRow {
            level_id,
            schedule_id,
            ..CrystalLinkLevelRow::default()
        };
        let difficulty = |schedule_id, difficulty_id, dungeon_level| CrystalLinkDifficultyRow {
            schedule_id,
            difficulty_id,
            dungeon_level,
            score_ratio: 1.0,
        };
        let levels = vec![level(7, 5123001), level(1, 5067001), level(2, 5067001)];
        let difficulties = vec![difficulty(5067001, 1, 39), difficulty(5189001, 1, 40)];
        CrystalLinkTables {
            levels: Table::from_rows(LEVEL_EXCEL, levels).unwrap(),
            difficulties: Table::from_rows(DIFFICULTY_EXCEL, difficulties).unwrap(),
            ..CrystalLinkTables::default()
        }
    }

    #[test]
    fn the_rows_read_their_7_2_shapes() {
        let level = r#"{"LCGFBFJKNFE": [[], []], "condBuffIdList": [1, 2, 3], "condCD": 3,
            "dungeonId": 3040, "effLastTime": 20, "effectBuffIdList": [4, 5, 6], "levelId": 1,
            "openDay": 2, "scheduleId": 5067001, "scoreLevelList": [1, 2],
            "trialAvatarList": [6012, 6038], "watcherIdList": [15067001, 15067002]}"#;
        let difficulty = r#"{"descTextMapHash": 3246999505, "difficultyId": 3,
            "dungeonLevel": 89, "scheduleId": 5189001, "scoreRatio": 10.0}"#;
        let buff = r#"{"BMNFLIEDODJ": 2961090351, "abilityGroupName": "ActivityAbility_X",
            "abilityName": "ActivityAbility_X", "buffId": 1, "desParam": ["", ""]}"#;

        let level: CrystalLinkLevelRow = serde_json::from_str(level).unwrap();
        let difficulty: CrystalLinkDifficultyRow = serde_json::from_str(difficulty).unwrap();
        let buff: CrystalLinkBuffRow = serde_json::from_str(buff).unwrap();

        let shape = (
            level.level_id,
            level.schedule_id,
            level.open_day,
            level.dungeon_id,
        );
        assert_eq!(shape, (1, 5067001, 2, 3040));
        assert_eq!(level.trial_avatar_list, [6012, 6038]);
        assert_eq!(level.cond_buff_id_list, [1, 2, 3]);
        assert_eq!(level.effect_buff_id_list, [4, 5, 6]);
        assert_eq!(level.watcher_id_list, [15067001, 15067002]);
        assert_eq!(difficulty.key(), (5189001, 3));
        assert_eq!(
            (difficulty.dungeon_level, difficulty.score_ratio),
            (89, 10.0)
        );
        assert_eq!(
            (buff.buff_id, buff.ability_group_name.as_str()),
            (1, "ActivityAbility_X")
        );
        assert_eq!(buff.ability_name, "ActivityAbility_X");
    }

    #[test]
    fn a_schedule_lists_its_own_levels_and_difficulties() {
        let tables = tables();

        let levels: Vec<u32> = tables
            .schedule_levels(5067001)
            .map(|row| row.level_id)
            .collect();
        assert_eq!(levels, [1, 2]);
        assert_eq!(
            tables.difficulty(5067001, 1).map(|row| row.dungeon_level),
            Some(39)
        );
        assert_eq!(
            tables.difficulty(5189001, 1).map(|row| row.dungeon_level),
            Some(40)
        );
        assert!(tables.difficulty(5123001, 1).is_none());
    }
}
