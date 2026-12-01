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
const CELL_EXCEL: &str = "ExcelBinOutput/RogueDungeonCellExcelConfigData.json";
const SEQUENCE_EXCEL: &str = "ExcelBinOutput/RogueSequenceExcelConfigData.json";
const CELL_WEIGHT_EXCEL: &str = "ExcelBinOutput/RogueCellWeightExcelConfigData.json";
const MONSTER_POOL_EXCEL: &str = "ExcelBinOutput/RogueMonsterPoolExcelConfigData.json";
const TOKEN_EXCEL: &str = "ExcelBinOutput/RogueTokenExcelConfigData.json";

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
    /// A `RewardExcelConfigData` id, taken once the stage is passed.
    pub first_pass_reward_id: u32,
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

/// Official `RogueCellType`; the code is the cell type a cell's events and records carry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize)]
pub enum RogueCellType {
    #[serde(rename = "ROGUE_CELL_TYPE_INIT")]
    Init,
    #[serde(rename = "ROGUE_CELL_TYPE_STORE")]
    Store,
    #[serde(rename = "ROGUE_CELL_TYPE_ELITE")]
    Elite,
    #[serde(rename = "ROGUE_CELL_TYPE_NORMAL")]
    Normal,
    #[serde(rename = "ROGUE_CELL_TYPE_SPRING")]
    Spring,
    #[serde(rename = "ROGUE_CELL_TYPE_BOSS")]
    Boss,
    #[serde(rename = "ROGUE_CELL_TYPE_CHEST")]
    Chest,
    #[default]
    #[serde(other)]
    None,
}

impl RogueCellType {
    pub const ALL: [Self; 8] = [
        Self::None,
        Self::Init,
        Self::Store,
        Self::Elite,
        Self::Normal,
        Self::Spring,
        Self::Boss,
        Self::Chest,
    ];

    pub const fn code(self) -> u32 {
        match self {
            Self::None => 0,
            Self::Init => 1,
            Self::Store => 2,
            Self::Elite => 3,
            Self::Normal => 4,
            Self::Spring => 5,
            Self::Boss => 6,
            Self::Chest => 7,
        }
    }

    pub fn from_code(code: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.code() == code)
    }
}

/// Official `RogueMonsterPoolDifficultyType`; a token row keys its coins by it too.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize)]
pub enum RogueMonsterDifficulty {
    #[serde(rename = "ROGUE_MONSTER_DIFFICULTY_ELITE_EASY")]
    EliteEasy,
    #[serde(rename = "ROGUE_MONSTER_DIFFICULTY_ELITE_HARD")]
    EliteHard,
    #[serde(rename = "ROGUE_MONSTER_DIFFICULTY_BOSS")]
    Boss,
    #[default]
    #[serde(other)]
    Normal,
}

impl RogueMonsterDifficulty {
    pub const fn code(self) -> u32 {
        match self {
            Self::Normal => 0,
            Self::EliteEasy => 1,
            Self::EliteHard => 2,
            Self::Boss => 3,
        }
    }
}

/// `RogueDungeonCellExcelConfigData`: one room of a roguelike dungeon, keyed by its config id.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RogueDungeonCellRow {
    pub id: u32,
    pub dungeon_id: u32,
    /// The room within its dungeon, as the sequences and adjacency lists name it.
    pub cell_id: u32,
    pub group_id: u32,
    pub adjacency_cell_list: Vec<u32>,
    /// A `RogueCellWeightExcelConfigData` id.
    pub weight_id: u32,
    /// Fixed before any sequence runs; `None` for a room the sequences fill.
    pub special_type: RogueCellType,
    /// The room the boss reachability walk starts from.
    pub is_init_cell: bool,
}

impl Row for RogueDungeonCellRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// One type of a sequence and how many of its rooms get it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct RogueSequenceCell {
    #[serde(rename = "type")]
    pub cell_type: RogueCellType,
    /// `[low, high]`, both kept; any other length is a padding entry.
    #[serde(rename = "NGCBPNFENJJ")]
    pub range: Vec<u32>,
}

/// `RogueSequenceExcelConfigData`, columns recovered against official 3.4's `RogueSequenceData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RogueSequenceRow {
    pub id: u32,
    pub dungeon_id: u32,
    #[serde(rename = "LDDDHCCLGPH")]
    pub sequence_id: u32,
    /// The dungeon's cell ids the sequence draws from.
    #[serde(rename = "DMKJNMIAGIM")]
    pub cell_list: Vec<u32>,
    #[serde(rename = "DBOHHNAEDMH")]
    pub cells: Vec<RogueSequenceCell>,
}

impl Row for RogueSequenceRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `RogueCellWeightExcelConfigData`: a room's pick weight by the type a sequence gives.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct RogueCellWeightRow {
    pub id: u32,
    // The column order is unrecovered; every 7.2 row repeats one value, so the pick is moot.
    #[serde(rename = "DEHIEOCGOIK")]
    pub spring: u32,
    #[serde(rename = "GMFBEHBOKMF")]
    pub store: u32,
    #[serde(rename = "PMCBNPCLELF")]
    pub elite: u32,
}

impl Row for RogueCellWeightRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

impl RogueCellWeightRow {
    /// Official `findCellWeightByDungeonIdAndCellId`: 0 for a type no sequence hands out.
    pub fn weight(&self, cell_type: RogueCellType) -> u32 {
        match cell_type {
            RogueCellType::Spring => self.spring,
            RogueCellType::Store => self.store,
            RogueCellType::Elite => self.elite,
            _ => 0,
        }
    }
}

/// `RogueMonsterPoolExcelConfigData`, the pool column recovered against official 3.4's.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RogueMonsterPoolRow {
    pub id: u32,
    pub dungeon_id: u32,
    pub difficulty: RogueMonsterDifficulty,
    /// Group monster pool ids, a cell's challenge picking one.
    #[serde(rename = "PGAMPCIOOBD")]
    pub pool_list: Vec<u32>,
}

impl Row for RogueMonsterPoolRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `RogueTokenExcelConfigData`: the coins a won challenge of a stage level pays.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RogueTokenRow {
    pub id: u32,
    pub stage_id: u32,
    pub level: u32,
    pub cell_type: RogueMonsterDifficulty,
    /// One fixed count or `[low, high]`, each; anything else pays none.
    pub coin_a_num: Vec<u32>,
    pub coin_b_num: Vec<u32>,
    pub coin_c_num: Vec<u32>,
}

impl Row for RogueTokenRow {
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
    pub cells: Table<RogueDungeonCellRow>,
    pub sequences: Table<RogueSequenceRow>,
    pub cell_weights: Table<RogueCellWeightRow>,
    pub monster_pools: Table<RogueMonsterPoolRow>,
    pub tokens: Table<RogueTokenRow>,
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
            cells: super::activity::table(pack, CELL_EXCEL, errors),
            sequences: super::activity::table(pack, SEQUENCE_EXCEL, errors),
            cell_weights: super::activity::table(pack, CELL_WEIGHT_EXCEL, errors),
            monster_pools: super::activity::table(pack, MONSTER_POOL_EXCEL, errors),
            tokens: super::activity::table(pack, TOKEN_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 11] {
        [
            self.stages.len(),
            self.runes.len(),
            self.entries.len(),
            self.shikigami.len(),
            self.weights.len(),
            self.diary_stages.len(),
            self.cells.len(),
            self.sequences.len(),
            self.cell_weights.len(),
            self.monster_pools.len(),
            self.tokens.len(),
        ]
    }

    /// Official `findDungeonCellSet`: the dungeon's rooms in config id order.
    pub fn dungeon_cells(&self, dungeon_id: u32) -> impl Iterator<Item = &RogueDungeonCellRow> {
        let rows = self.cells.iter();
        rows.filter(move |row| row.dungeon_id == dungeon_id)
    }

    /// Official `findDungeonCellConfigByDungeonIdAndCellId`.
    pub fn cell(&self, dungeon_id: u32, cell_id: u32) -> Option<&RogueDungeonCellRow> {
        let mut rows = self.dungeon_cells(dungeon_id);
        rows.find(|row| row.cell_id == cell_id)
    }

    /// Official `findCellConfigByGroupId`.
    pub fn cell_of_group(&self, group_id: u32) -> Option<&RogueDungeonCellRow> {
        let mut rows = self.cells.iter();
        rows.find(|row| row.group_id == group_id)
    }

    /// Official `findDungeonSequenceVec`: the dungeon's sequences in sequence id order.
    pub fn dungeon_sequences(&self, dungeon_id: u32) -> Vec<&RogueSequenceRow> {
        let rows = self.sequences.iter();
        let mut sequences: Vec<_> = rows.filter(|row| row.dungeon_id == dungeon_id).collect();
        sequences.sort_by_key(|row| (row.sequence_id, row.id));
        sequences
    }

    /// Official `dungeon_monster_pool_map_`'s list for one difficulty, empty without a row.
    pub fn monster_pools(&self, dungeon_id: u32, difficulty: RogueMonsterDifficulty) -> &[u32] {
        let mut rows = self.monster_pools.iter();
        let row = rows.find(|row| row.dungeon_id == dungeon_id && row.difficulty == difficulty);
        row.map_or(&[], |row| row.pool_list.as_slice())
    }

    /// Official `findTokenConfigByStageIdAndLevel` for one challenge difficulty.
    pub fn token(
        &self,
        stage_id: u32,
        level: u32,
        difficulty: RogueMonsterDifficulty,
    ) -> Option<&RogueTokenRow> {
        let mut rows = self.tokens.iter();
        rows.find(|row| {
            row.stage_id == stage_id && row.level == level && row.cell_type == difficulty
        })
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
        assert_eq!(stage.first_pass_reward_id, 3025101);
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
    fn the_cell_tables_read_their_7_2_rows_and_recovered_columns() {
        let tables = RoguelikeTables {
            cells: rows(
                r#"[{"adjacencyCellList": [13, 2], "cellId": 1, "dungeonId": 3017,
                    "groupId": 247001022, "id": 1, "weightId": 1},
                    {"cellId": 12, "dungeonId": 3017, "groupId": 247001033, "id": 12,
                    "specialType": "ROGUE_CELL_TYPE_BOSS"},
                    {"cellId": 1, "dungeonId": 3020, "groupId": 247004020, "id": 14,
                    "isInitCell": true, "specialType": "ROGUE_CELL_TYPE_INIT"}]"#,
            ),
            sequences: rows(
                r#"[{"DBOHHNAEDMH": [{"NGCBPNFENJJ": [3, 4], "type": "ROGUE_CELL_TYPE_ELITE"},
                    {"NGCBPNFENJJ": []}], "DMKJNMIAGIM": [2, 3, 5], "LDDDHCCLGPH": 3,
                    "OKDMBBGOPOG": {}, "dungeonId": 3017, "id": 3},
                    {"DBOHHNAEDMH": [{"NGCBPNFENJJ": [2, 2], "type": "ROGUE_CELL_TYPE_SPRING"}],
                    "DMKJNMIAGIM": [3, 7, 11], "LDDDHCCLGPH": 1, "dungeonId": 3017, "id": 1}]"#,
            ),
            cell_weights: rows(
                r#"[{"DEHIEOCGOIK": 10, "GMFBEHBOKMF": 11, "PMCBNPCLELF": 12, "id": 1}]"#,
            ),
            monster_pools: rows(
                r#"[{"PGAMPCIOOBD": [23001, 23002], "dungeonId": 3017, "id": 1},
                    {"PGAMPCIOOBD": [23008], "difficulty": "ROGUE_MONSTER_DIFFICULTY_ELITE_EASY",
                    "dungeonId": 3017, "id": 2}]"#,
            ),
            tokens: rows(
                r#"[{"coinANum": [60, 80], "coinBNum": [60], "coinCNum": [40], "id": 1,
                    "level": 1, "stageId": 1},
                    {"cellType": "ROGUE_MONSTER_DIFFICULTY_BOSS", "coinANum": [150],
                    "id": 4, "level": 1, "stageId": 1}]"#,
            ),
            ..RoguelikeTables::default()
        };

        let first = tables.cell(3017, 1).unwrap();
        assert_eq!((first.group_id, first.weight_id), (247001022, 1));
        assert_eq!(first.adjacency_cell_list, [13, 2]);
        assert_eq!(first.special_type, RogueCellType::None);
        assert_eq!(tables.cell_of_group(247001033).unwrap().cell_id, 12);
        let init = tables.cell(3020, 1).unwrap();
        assert_eq!(
            (init.special_type, init.is_init_cell),
            (RogueCellType::Init, true)
        );
        assert!(!first.is_init_cell);
        assert_eq!(RogueCellType::Boss.code(), 6);
        assert_eq!(RogueCellType::from_code(5), Some(RogueCellType::Spring));

        let sequences = tables.dungeon_sequences(3017);
        let ids: Vec<u32> = sequences.iter().map(|row| row.sequence_id).collect();
        assert_eq!(ids, [1, 3]);
        let elite = &sequences[1].cells[0];
        assert_eq!(
            (elite.cell_type, elite.range.clone()),
            (RogueCellType::Elite, vec![3, 4])
        );
        assert_eq!(sequences[1].cell_list, [2, 3, 5]);
        let weight = tables.cell_weights.get(1).unwrap();
        assert_eq!(weight.weight(RogueCellType::Store), 11);
        assert_eq!(weight.weight(RogueCellType::Normal), 0);

        assert_eq!(
            tables.monster_pools(3017, RogueMonsterDifficulty::Normal),
            [23001, 23002]
        );
        assert_eq!(
            tables.monster_pools(3017, RogueMonsterDifficulty::EliteEasy),
            [23008]
        );
        assert!(
            tables
                .monster_pools(3017, RogueMonsterDifficulty::EliteHard)
                .is_empty()
        );
        let normal = tables.token(1, 1, RogueMonsterDifficulty::Normal).unwrap();
        assert_eq!(
            (normal.coin_a_num.clone(), normal.coin_c_num.clone()),
            (vec![60, 80], vec![40])
        );
        assert_eq!(
            tables.token(1, 1, RogueMonsterDifficulty::Boss).unwrap().id,
            4
        );
        assert!(tables.token(1, 2, RogueMonsterDifficulty::Normal).is_none());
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
