//! The roguelike dungeon and rogue diary tables, and the activity's content stay.

use serde::Deserialize;

use crate::error::PackError;
use crate::pack::PackDir;
use crate::table::{Row, Table};

const STAGE_EXCEL: &str = "ExcelBinOutput/RogueStageExcelConfigData.json";
const RUNE_EXCEL: &str = "ExcelBinOutput/RoguelikeRuneExcelConfigData.json";
const ENTRY_EXCEL: &str = "ExcelBinOutput/NewActivityEntryConfigData.json";
const SHIKIGAMI_EXCEL: &str = "ExcelBinOutput/RoguelikeShikigamiExcelConfigData.json";
const DIARY_STAGE_EXCEL: &str = "ExcelBinOutput/RogueDiaryStageExcelConfigData.json";
const WEIGHT_OVERLAY: &str = "Server/RoguelikeDungeonWeight.json";

/// `RogueStageExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RogueStageRow {
    pub stage_id: u32,
    pub max_level: u32,
    /// Official `max_coin`: the coin C a stage keeps across its runs.
    pub max_coin: u32,
    /// A `ReviseLevelGrowExcelConfigData` id, read at the activity's start world level.
    pub revise_level_id: u32,
    pub pre_quest_id: u32,
    /// Runes a won level of the stage unlocks.
    pub unlock_rune_list: Vec<u32>,
}

impl Row for RogueStageRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.stage_id
    }
}

/// `RoguelikeRuneExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoguelikeRuneRow {
    pub id: u32,
    pub is_default_unlock: bool,
    /// Official `getRuneDefaultUseCount`: an equipped rune's uses per run.
    pub default_use_count: u32,
}

impl Row for RoguelikeRuneRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `NewActivityEntryConfigData`: an activity's content stay in days.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ActivityEntryRow {
    pub id: u32,
    pub duration: u32,
}

impl Row for ActivityEntryRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// Official `RoguelikeShikigamiUnlockType`; a padding entry has no type.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum ShikigamiUnlockType {
    #[serde(rename = "SHIKIGAMI_UNLOCK_ACTIVITY_DAY")]
    ActivityDay,
    #[serde(rename = "SHIKIGAMI_UNLOCK_ROGUELIKE_STAGE")]
    RoguelikeStage,
    /// `"<group>,<level>"`: another shikigami group at that level or above.
    #[serde(rename = "SHIKIGAMI_UNLOCK_SHIKIGAMI")]
    Shikigami,
    #[default]
    #[serde(other)]
    None,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct ShikigamiUnlockCond {
    #[serde(rename = "type")]
    pub cond_type: ShikigamiUnlockType,
    pub param: String,
}

/// `RoguelikeShikigamiExcelConfigData`: one level of a shikigami group, level 0 its unlock.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoguelikeShikigamiRow {
    pub sequence_id: u32,
    pub group_id: u32,
    pub level: u32,
    pub cost_item_id: u32,
    pub cost_item_count: u32,
    pub unlock_cond: Vec<ShikigamiUnlockCond>,
}

impl Row for RoguelikeShikigamiRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.sequence_id
    }
}

/// `Server/RoguelikeDungeonWeight.json`: official 3.4's server-only `RoguelikeDungeonWeightData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoguelikeDungeonWeightRow {
    pub id: u32,
    pub stage: u32,
    pub level: u32,
    pub dungeon_id: u32,
    pub weight: u32,
}

impl Row for RoguelikeDungeonWeightRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `RogueDiaryStageExcelConfigData`: a diary stage's dungeons by difficulty.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RogueDiaryStageRow {
    pub id: u32,
    pub normal_dungeon_id_list: Vec<u32>,
    pub hard_dungeon_id_list: Vec<u32>,
    pub insane_dungeon_id_list: Vec<u32>,
    /// The most cards a team takes in.
    pub chosen_card_count: u32,
    /// The cards a draw offers.
    pub optional_card_count: u32,
    pub tired_type: RogueDiaryTiredType,
    pub tired_reserve_avatar_count: u32,
    /// Rounds a tired avatar sits out; 0 tires it for the rest of the run.
    pub tired_round_count: u32,
    /// `TrialAvatarExcelConfigData` ids.
    pub trial_avatar_list: Vec<u32>,
    /// Official 3.4's server column: the `Server/RogueDiaryCardPool.json` depot its draws use.
    pub card_depot_id: u32,
}

/// Official `RogueDiaryTiredType`: how a round's end tires the team.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum RogueDiaryTiredType {
    #[serde(rename = "ROGUE_DIARY_TIRED_SELECT")]
    Select,
    #[serde(rename = "ROGUE_DIARY_TIRED_RANDOM")]
    Random,
    #[serde(rename = "ROGUE_DIARY_TIRED_ALL")]
    All,
    #[default]
    #[serde(other)]
    None,
}

impl Row for RogueDiaryStageRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

impl RogueDiaryStageRow {
    /// Official `tryGetRogueDiaryStageFirstDungeon`: difficulty 1 normal, 2 hard, 3 insane.
    pub fn first_dungeon(&self, difficulty: u32) -> Option<u32> {
        self.dungeons(difficulty).first().copied()
    }

    /// A difficulty's dungeons in play order, none for a difficulty outside 1 to 3.
    pub fn dungeons(&self, difficulty: u32) -> &[u32] {
        match difficulty {
            1 => &self.normal_dungeon_id_list,
            2 => &self.hard_dungeon_id_list,
            3 => &self.insane_dungeon_id_list,
            _ => &[],
        }
    }
}

#[derive(Debug, Default)]
pub struct RoguelikeTables {
    pub stages: Table<RogueStageRow>,
    pub runes: Table<RoguelikeRuneRow>,
    pub entries: Table<ActivityEntryRow>,
    pub shikigami: Table<RoguelikeShikigamiRow>,
    /// Empty when the pack has no `Server/RoguelikeDungeonWeight.json`.
    pub weights: Table<RoguelikeDungeonWeightRow>,
    pub diary_stages: Table<RogueDiaryStageRow>,
}

impl RoguelikeTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            stages: super::activity::table(pack, STAGE_EXCEL, errors),
            runes: super::activity::table(pack, RUNE_EXCEL, errors),
            entries: super::activity::table(pack, ENTRY_EXCEL, errors),
            shikigami: super::activity::table(pack, SHIKIGAMI_EXCEL, errors),
            weights: super::activity::table(pack, WEIGHT_OVERLAY, errors),
            diary_stages: super::activity::table(pack, DIARY_STAGE_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 6] {
        [
            self.stages.len(),
            self.runes.len(),
            self.entries.len(),
            self.shikigami.len(),
            self.weights.len(),
            self.diary_stages.len(),
        ]
    }

    /// Official `getDefaultUnlockRuneVec`.
    pub fn default_runes(&self) -> Vec<u32> {
        let defaults = self.runes.iter().filter(|rune| rune.is_default_unlock);
        defaults.map(|rune| rune.id).collect()
    }

    /// Official `getActivityContentStayDayCount`, 0 for an activity without an entry row.
    pub fn content_days(&self, activity_id: u32) -> u32 {
        self.entries
            .get(activity_id)
            .map_or(0, |entry| entry.duration)
    }

    /// Official `randomDungeonIdByStageAndLevel`'s candidates: each weight row id and its weight.
    pub fn level_weights(&self, stage_id: u32, level: u32) -> Vec<(u32, u32)> {
        let rows = self.weights.iter();
        let of_level = rows.filter(|row| row.stage == stage_id && row.level == level);
        of_level.map(|row| (row.id, row.weight)).collect()
    }

    /// Official `getRoguelikeShikigamiGroupMaxLevel`, 0 for a group without rows.
    pub fn shikigami_max_level(&self, group_id: u32) -> u32 {
        let levels = self.shikigami.iter().filter(|row| row.group_id == group_id);
        levels.map(|row| row.level).max().unwrap_or(0)
    }

    pub fn shikigami_level(&self, group_id: u32, level: u32) -> Option<&RoguelikeShikigamiRow> {
        let mut rows = self.shikigami.iter();
        rows.find(|row| row.group_id == group_id && row.level == level)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows<R: Row + for<'de> Deserialize<'de>>(json: &str) -> Table<R> {
        Table::from_rows("test", serde_json::from_str(json).unwrap()).unwrap()
    }

    #[test]
    fn the_default_runes_and_the_content_stay_read_their_7_2_shapes() {
        let tables = RoguelikeTables {
            stages: rows(
                r#"[{"stageId": 1, "maxLevel": 2, "openTime": 1, "reviseLevelId": 2003}]"#,
            ),
            runes: rows(
                r#"[{"abilityName": "Activity_RogueDungeon_Skill_Rune_Fire", "defaultUseCount": 3,
                    "elementType": 1, "id": 101, "isDefaultUnlock": true},
                    {"id": 105, "elementType": 2},
                    {"id": 102, "isDefaultUnlock": true}]"#,
            ),
            entries: rows(
                r#"[{"activityType": "NEW_ACTIVITY_ROGUELIKE_DUNGEON", "duration": 18, "id": 2008,
                    "sortPriority": 50}]"#,
            ),
            ..RoguelikeTables::default()
        };

        assert!(tables.stages.contains(1));
        assert_eq!(tables.default_runes(), [101, 102]);
        assert_eq!(tables.content_days(2008), 18);
        assert_eq!(tables.content_days(2013), 0);
    }

    #[test]
    fn a_stage_and_a_rune_read_their_7_2_run_columns() {
        let stages: Table<RogueStageRow> = rows(
            r#"[{"firstPassRewardId": 3025101, "maxCoin": 1800, "maxLevel": 2, "openTime": 1,
                "preQuestId": 202102, "reviseLevelId": 2003, "stageId": 1,
                "unlockRuneList": [110]}]"#,
        );
        let runes: Table<RoguelikeRuneRow> =
            rows(r#"[{"defaultUseCount": 3, "id": 101, "isDefaultUnlock": true}]"#);

        let stage = stages.get(1).unwrap();
        assert_eq!((stage.max_level, stage.max_coin), (2, 1800));
        assert_eq!((stage.revise_level_id, stage.pre_quest_id), (2003, 202102));
        assert_eq!(stage.unlock_rune_list, [110]);
        assert_eq!(runes.get(101).unwrap().default_use_count, 3);
    }

    #[test]
    fn the_weights_list_a_stage_levels_rows_and_none_for_another_level() {
        let tables = RoguelikeTables {
            weights: rows(
                r#"[{"id": 1, "stage": 1, "level": 1, "dungeonId": 3017, "weight": 100},
                    {"id": 2, "stage": 1, "level": 2, "dungeonId": 3020, "weight": 100},
                    {"id": 11, "stage": 1, "level": 1, "dungeonId": 3021, "weight": 50}]"#,
            ),
            ..RoguelikeTables::default()
        };

        assert_eq!(tables.level_weights(1, 1), [(1, 100), (11, 50)]);
        assert_eq!(tables.level_weights(1, 2), [(2, 100)]);
        assert!(tables.level_weights(1, 3).is_empty());
        assert!(tables.level_weights(2, 1).is_empty());
    }

    #[test]
    fn a_shikigami_group_reads_its_levels_costs_and_unlock_conds() {
        let tables = RoguelikeTables {
            shikigami: rows(
                r#"[{"groupId": 1, "sequenceId": 1, "unlockCond": [{"param": "1",
                    "type": "SHIKIGAMI_UNLOCK_ACTIVITY_DAY"}, {"param": ""}]},
                    {"costItemCount": 400, "costItemId": 133, "groupId": 1, "level": 7,
                    "sequenceId": 8, "unlockCond": [{"param": "4",
                    "type": "SHIKIGAMI_UNLOCK_ACTIVITY_DAY"}, {"param": "1",
                    "type": "SHIKIGAMI_UNLOCK_ROGUELIKE_STAGE"}]},
                    {"costItemCount": 100, "costItemId": 133, "groupId": 1, "level": 1,
                    "sequenceId": 2, "unlockCond": [{"param": "2,3",
                    "type": "SHIKIGAMI_UNLOCK_SHIKIGAMI"}]}]"#,
            ),
            ..RoguelikeTables::default()
        };

        assert_eq!(tables.shikigami_max_level(1), 7);
        assert_eq!(tables.shikigami_max_level(2), 0);
        let level = tables.shikigami_level(1, 7).unwrap();
        assert_eq!((level.cost_item_id, level.cost_item_count), (133, 400));
        let types: Vec<_> = level
            .unlock_cond
            .iter()
            .map(|cond| cond.cond_type)
            .collect();
        let stage = ShikigamiUnlockType::RoguelikeStage;
        assert_eq!(types, [ShikigamiUnlockType::ActivityDay, stage]);
        let cond = &tables.shikigami_level(1, 1).unwrap().unlock_cond[0];
        assert_eq!(cond.cond_type, ShikigamiUnlockType::Shikigami);
        let padding = &tables.shikigami_level(1, 0).unwrap().unlock_cond[1];
        assert_eq!(padding.cond_type, ShikigamiUnlockType::None);
        assert!(tables.shikigami_level(1, 2).is_none());
    }

    #[test]
    fn a_diary_stages_first_dungeon_is_the_head_of_its_difficultys_list() {
        let stages: Table<RogueDiaryStageRow> = rows(
            r#"[{"hardDungeonIdList": [7610, 7611], "id": 4, "insaneDungeonIdList": [7613],
                "normalDungeonIdList": [7607, 7608]},
                {"id": 5, "normalDungeonIdList": [7601]}]"#,
        );
        let stage = stages.get(4).unwrap();

        assert_eq!(stage.first_dungeon(1), Some(7607));
        assert_eq!(stage.first_dungeon(2), Some(7610));
        assert_eq!(stage.first_dungeon(3), Some(7613));
        assert_eq!(stage.first_dungeon(0), None);
        assert_eq!(stage.first_dungeon(4), None);
        assert_eq!(stages.get(5).unwrap().first_dungeon(2), None);
    }

    #[test]
    fn a_diary_stage_reads_its_card_counts_tiredness_trials_and_server_depot() {
        let stages: Table<RogueDiaryStageRow> = rows(
            r#"[{"cardDepotId": 604, "chosenCardCount": 3, "id": 4, "optionalCardCount": 5,
                "tiredReserveAvatarCount": 1, "tiredRoundCount": 2,
                "tiredType": "ROGUE_DIARY_TIRED_SELECT", "trialAvatarList": [6000, 6036]},
                {"id": 3, "tiredType": "ROGUE_DIARY_TIRED_ALL"}]"#,
        );
        let stage = stages.get(4).unwrap();

        assert_eq!((stage.chosen_card_count, stage.optional_card_count), (3, 5));
        assert_eq!(stage.tired_type, RogueDiaryTiredType::Select);
        assert_eq!(
            (stage.tired_reserve_avatar_count, stage.tired_round_count),
            (1, 2)
        );
        assert_eq!(stage.trial_avatar_list, [6000, 6036]);
        assert_eq!(stage.card_depot_id, 604);
        assert_eq!(stages.get(3).unwrap().tired_type, RogueDiaryTiredType::All);
        assert_eq!(stages.get(3).unwrap().card_depot_id, 0);
    }
}
