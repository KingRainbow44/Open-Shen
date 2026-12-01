//! The effigy, effigy challenge V2 and channeller slab tables behind their activity dungeons.

use open_shen_types::{DungeonId, GadgetId, GroupId, RewardId};
use serde::Deserialize;

use crate::error::PackError;
use crate::excel::avatar::QualityType;
use crate::pack::PackDir;
use crate::table::{Row, Table};

const EFFIGY_CHALLENGE_EXCEL: &str = "ExcelBinOutput/EffigyChallengeExcelConfigData.json";
const EFFIGY_DIFFICULTY_EXCEL: &str = "ExcelBinOutput/EffigyDifficultyExcelConfigData.json";
const EFFIGY_CONDITION_EXCEL: &str = "ExcelBinOutput/EffigyLimitingConditionExcelConfigData.json";
const EFFIGY_V2_EXCEL: &str = "ExcelBinOutput/EffigyChallengeV2ExcelConfigData.json";
const EFFIGY_V2_DIFFICULTY_EXCEL: &str =
    "ExcelBinOutput/EffigyChallengeV2DifficultyExcelConfigData.json";
const EFFIGY_V2_SKILL_EXCEL: &str = "ExcelBinOutput/EffigyChallengeV2SkillExcelConfigData.json";
const EFFIGY_V2_OVERALL_EXCEL: &str = "ExcelBinOutput/EffigyChallengeV2OverallExcelConfigData.json";
const SLAB_LOOP_EXCEL: &str = "ExcelBinOutput/ChannellerSlabLoopDungeonExcelConfigData.json";
const SLAB_LOOP_DIFFICULTY_EXCEL: &str =
    "ExcelBinOutput/ChannellerSlabLoopDungeonDifficultyExcelConfigData.json";
const SLAB_LOOP_CONDITION_EXCEL: &str =
    "ExcelBinOutput/ChannellerSlabLoopDungeonConditionExcelConfigData.json";
const SLAB_CAMP_EXCEL: &str = "ExcelBinOutput/ChannellerSlabLevelExcelConfigData.json";
const SLAB_ONEOFF_EXCEL: &str = "ExcelBinOutput/ChannellerSlabDungeonExcelConfigData.json";
const SLAB_CHAPTER_EXCEL: &str = "ExcelBinOutput/ChannellerSlabChapterExcelConfigData.json";
const SLAB_PREVIEW_EXCEL: &str = "ExcelBinOutput/ChannellerSlabPreviewExcelConfigData.json";
const SLAB_LOOP_PREVIEW_EXCEL: &str =
    "ExcelBinOutput/ChannellerSlabLoopDungeonPreviewExcelConfigData.json";
const SLAB_BUFF_EXCEL: &str = "ExcelBinOutput/ChannellerSlabBuffExcelConfigData.json";
const SLAB_BUFF_ENERGY_EXCEL: &str = "ExcelBinOutput/ChannellerSlabBuffEnergyExcelConfigData.json";
const SLAB_BUFF_COST_EXCEL: &str = "ExcelBinOutput/ChannellerSlabBuffCostExcelConfigData.json";
const SLAB_LOOP_REWARD_EXCEL: &str =
    "ExcelBinOutput/ChannellerSlabLoopDungeonRewardExcelConfigData.json";

/// 3.4 `EffigyDifficulty` and `ChannellerSlabDifficulty`, which share their codes.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub enum ChallengeDifficulty {
    #[default]
    #[serde(
        rename = "EFFIGY_DIFFICULTY_NONE",
        alias = "CHANNELLER_SLAB_DIFFICULTY_NONE"
    )]
    None,
    #[serde(
        rename = "EFFIGY_DIFFICULTY_PRIMER",
        alias = "CHANNELLER_SLAB_DIFFICULTY_PRIMER"
    )]
    Primer,
    #[serde(
        rename = "EFFIGY_DIFFICULTY_NORMAL",
        alias = "CHANNELLER_SLAB_DIFFICULTY_NORMAL"
    )]
    Normal,
    #[serde(
        rename = "EFFIGY_DIFFICULTY_HARD",
        alias = "CHANNELLER_SLAB_DIFFICULTY_HARD"
    )]
    Hard,
    #[serde(
        rename = "EFFIGY_DIFFICULTY_EXPERT",
        alias = "CHANNELLER_SLAB_DIFFICULTY_EXPERT"
    )]
    Expert,
}

impl ChallengeDifficulty {
    pub const fn code(self) -> u32 {
        match self {
            Self::None => 0,
            Self::Primer => 1,
            Self::Normal => 2,
            Self::Hard => 3,
            Self::Expert => 4,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
pub enum EffigyConditionType {
    #[serde(rename = "EFFIGY_CONDITION_TIME_LIMIT")]
    TimeLimit,
    #[serde(rename = "EFFIGY_CONDITION_LEVEL_CONFIG")]
    LevelConfig,
    #[serde(rename = "EFFIGY_CONDITION_MONSTER_CONFIG")]
    MonsterConfig,
    #[default]
    #[serde(other)]
    Other,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
pub enum SlabConditionType {
    #[serde(rename = "CHANNELLER_SLAB_CONDITION_LIMIT")]
    Limit,
    #[serde(rename = "CHANNELLER_SLAB_CONDITION_CONFIG")]
    Config,
    #[serde(rename = "CHANNELLER_SLAB_LINEUP_REPLACE")]
    LineupReplace,
    #[default]
    #[serde(other)]
    Other,
}

/// `EffigyChallengeExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EffigyChallengeRow {
    pub id: u32,
    pub day_index: u32,
    pub dungeon_id: DungeonId,
    #[serde(rename = "limitingConditionVec")]
    pub conditions: Vec<u32>,
    pub first_pass_reward_id: RewardId,
}

impl Row for EffigyChallengeRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `EffigyDifficultyExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EffigyDifficultyRow {
    pub id: u32,
    pub challenge_id: u32,
    #[serde(rename = "monsterDifficulty")]
    pub difficulty: ChallengeDifficulty,
    pub monster_level: u32,
    pub base_score: u32,
    pub score_ratio: f32,
    /// The challenge index whose finish settles the run.
    pub finish_challenge_index: u32,
}

impl Row for EffigyDifficultyRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `EffigyLimitingConditionExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EffigyConditionRow {
    pub id: u32,
    pub condition_type: EffigyConditionType,
    pub condition_param1: u32,
    /// Pool ids, on a `MonsterConfig` row.
    pub condition_param2: Vec<u32>,
    pub exclusive_id: u32,
    pub score: i32,
}

impl Row for EffigyConditionRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `EffigyChallengeV2ExcelConfigData`, one row per level.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EffigyV2LevelRow {
    pub id: u32,
    pub day_index: u32,
    pub normal_dungeon_id: DungeonId,
    pub challenge_dungeon_id: DungeonId,
    pub challenge_skill_id_list: Vec<u32>,
    /// Paired index by index with `normal_skill_id_list`.
    pub normal_gallery_id_list: Vec<u32>,
    pub normal_skill_id_list: Vec<u32>,
}

impl Row for EffigyV2LevelRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `EffigyChallengeV2DifficultyExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EffigyV2DifficultyRow {
    pub id: u32,
    pub revise_level: u32,
    /// 3.4's `skillUseTimeLimit`, the only key 7.2 scrambles in this row.
    #[serde(rename = "MIGOGNBFAFD")]
    pub skill_use_time_limit: u32,
}

impl Row for EffigyV2DifficultyRow {
    type Key = u32;
    /// The 7.2 table's first row omits `id`: it is difficulty 0, the normal mode.
    const ZERO_KEY_VALID: bool = true;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `EffigyChallengeV2SkillExcelConfigData`; the ability name is a team ability group.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EffigyV2SkillRow {
    pub id: u32,
    pub ability_name: String,
}

impl Row for EffigyV2SkillRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `EffigyChallengeV2OverallExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct EffigyV2OverallRow {
    pub id: u32,
    /// 3.4's `tSkillGlobalValue`, the only string 7.2's scrambled keys leave.
    #[serde(rename = "BMFGCNKNDGK")]
    pub t_skill_global_value: String,
}

impl Row for EffigyV2OverallRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ChannellerSlabLoopDungeonExcelConfigData`; the id is the client's dungeon index.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SlabLoopDungeonRow {
    pub id: u32,
    pub open_day: u32,
    #[serde(rename = "limitingConditionVec")]
    pub conditions: Vec<u32>,
    pub first_pass_reward_id: RewardId,
}

impl Row for SlabLoopDungeonRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ChannellerSlabLoopDungeonDifficultyExcelConfigData`; `stage_id` is the dungeon index.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SlabLoopDifficultyRow {
    pub id: u32,
    pub stage_id: u32,
    pub difficulty: ChallengeDifficulty,
    pub dungeon_id: DungeonId,
    pub base_score: u32,
    pub score_ratio: f32,
    /// Server-only, 0 until the pack seeds it: the challenge index whose finish settles the run.
    pub finish_challenge_id: u32,
}

impl Row for SlabLoopDifficultyRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ChannellerSlabLoopDungeonConditionExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SlabConditionRow {
    pub id: u32,
    pub condition_type: SlabConditionType,
    pub condition_param1: u32,
    pub exclusive_id: u32,
    pub score: i32,
}

impl Row for SlabConditionRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ChannellerSlabLevelExcelConfigData`, one row per camp group.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct SlabCampRow {
    pub id: u32,
    #[serde(rename = "groupID")]
    pub group_id: GroupId,
    #[serde(rename = "rewardID")]
    pub reward_id: RewardId,
    #[serde(rename = "stageID")]
    pub stage_id: u32,
    /// Official's round of the stage.
    #[serde(rename = "waveID")]
    pub wave_id: u32,
}

impl Row for SlabCampRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ChannellerSlabDungeonExcelConfigData`, by dungeon id.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct SlabOneoffDungeonRow {
    #[serde(rename = "dungeonID")]
    pub dungeon_id: DungeonId,
    #[serde(rename = "rewardID")]
    pub reward_id: RewardId,
}

impl Row for SlabOneoffDungeonRow {
    type Key = DungeonId;

    fn key(&self) -> DungeonId {
        self.dungeon_id
    }
}

/// `ChannellerSlabChapterExcelConfigData`, by chapter id, which matches the camps' `stageID`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SlabChapterRow {
    pub chapter_id: u32,
    pub open_day: u32,
}

impl Row for SlabChapterRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.chapter_id
    }
}

/// `ChannellerSlabPreviewExcelConfigData`, by activity id.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct SlabPreviewRow {
    #[serde(rename = "activityId")]
    pub activity_id: u32,
    /// The camp reward gadget whose take moves a round to its next camp.
    #[serde(rename = "levelRewardGadgetID")]
    pub level_reward_gadget_id: GadgetId,
    /// Days of play; official ends it at the begin of the day after.
    #[serde(rename = "activityStayTime")]
    pub activity_stay_time: u32,
}

impl Row for SlabPreviewRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.activity_id
    }
}

/// `ChannellerSlabLoopDungeonPreviewExcelConfigData`, by activity id.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SlabLoopPreviewRow {
    pub activity_id: u32,
    pub open_day: u32,
}

impl Row for SlabLoopPreviewRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.activity_id
    }
}

/// `ChannellerSlabBuffExcelConfigData` by id; a buff material naming no row stays unused.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct SlabBuffRow {
    pub id: u32,
    #[serde(rename = "buffQualityType")]
    pub quality: QualityType,
    /// Official's server `abilityGroupName`; the 7.2 rows carry the same names.
    #[serde(rename = "abilityName")]
    pub ability_name: String,
}

impl Row for SlabBuffRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ChannellerSlabBuffEnergyExcelConfigData`, one row per avatar level band.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SlabBuffEnergyRow {
    pub id: u32,
    pub avatar_level: u32,
    pub single_energy: u32,
    pub mp_energy: u32,
}

impl Row for SlabBuffEnergyRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ChannellerSlabBuffCostExcelConfigData`: the energy a buff of the quality costs to wear.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SlabBuffCostRow {
    pub id: u32,
    #[serde(rename = "buffQualityType")]
    pub quality: QualityType,
    pub buff_cost: u32,
}

impl Row for SlabBuffCostRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ChannellerSlabLoopDungeonRewardExcelConfigData`, by the reward index the client sends.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct SlabLoopRewardRow {
    pub id: u32,
    #[serde(rename = "rewardID")]
    pub reward_id: RewardId,
    /// The summed loop dungeon bests the reward needs.
    #[serde(rename = "scoreGrade")]
    pub score_grade: u32,
}

impl Row for SlabLoopRewardRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Debug, Default)]
pub struct EffigyTables {
    pub challenges: Table<EffigyChallengeRow>,
    pub difficulties: Table<EffigyDifficultyRow>,
    pub conditions: Table<EffigyConditionRow>,
    pub v2_levels: Table<EffigyV2LevelRow>,
    pub v2_difficulties: Table<EffigyV2DifficultyRow>,
    pub v2_skills: Table<EffigyV2SkillRow>,
    pub v2_overall: Table<EffigyV2OverallRow>,
}

impl EffigyTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            challenges: super::activity::table(pack, EFFIGY_CHALLENGE_EXCEL, errors),
            difficulties: super::activity::table(pack, EFFIGY_DIFFICULTY_EXCEL, errors),
            conditions: super::activity::table(pack, EFFIGY_CONDITION_EXCEL, errors),
            v2_levels: super::activity::table(pack, EFFIGY_V2_EXCEL, errors),
            v2_difficulties: super::activity::table(pack, EFFIGY_V2_DIFFICULTY_EXCEL, errors),
            v2_skills: super::activity::table(pack, EFFIGY_V2_SKILL_EXCEL, errors),
            v2_overall: super::activity::table(pack, EFFIGY_V2_OVERALL_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 7] {
        [
            self.challenges.len(),
            self.difficulties.len(),
            self.conditions.len(),
            self.v2_levels.len(),
            self.v2_difficulties.len(),
            self.v2_skills.len(),
            self.v2_overall.len(),
        ]
    }

    /// Official `findEffigyDifficultyConfig`, keyed by challenge and difficulty code.
    pub fn difficulty(&self, challenge_id: u32, difficulty: u32) -> Option<&EffigyDifficultyRow> {
        let mut rows = self.difficulties.iter();
        rows.find(|row| row.challenge_id == challenge_id && row.difficulty.code() == difficulty)
    }

    /// Official `getChallengeHighestDifficulty`; its overall row's field is scrambled in 7.2.
    pub fn v2_highest_difficulty(&self) -> u32 {
        self.v2_difficulties
            .iter()
            .map(|row| row.id)
            .max()
            .unwrap_or(0)
    }

    pub fn v2_level_of_challenge_dungeon(
        &self,
        dungeon_id: DungeonId,
    ) -> Option<&EffigyV2LevelRow> {
        let mut levels = self.v2_levels.iter();
        levels.find(|level| level.challenge_dungeon_id == dungeon_id)
    }

    /// Official `getLevelIdAccordingToDungeonId`: the level of a normal or challenge dungeon.
    pub fn v2_level_of_dungeon(&self, dungeon_id: DungeonId) -> Option<&EffigyV2LevelRow> {
        let mut levels = self.v2_levels.iter();
        levels.find(|level| {
            level.normal_dungeon_id == dungeon_id || level.challenge_dungeon_id == dungeon_id
        })
    }

    /// Official `getNormalSkillNo`: the skill a level pairs with one of its normal galleries.
    pub fn v2_normal_skill(&self, gallery_id: u32) -> Option<u32> {
        self.v2_levels.iter().find_map(|level| {
            let mut pairs = level
                .normal_gallery_id_list
                .iter()
                .zip(&level.normal_skill_id_list);
            pairs
                .find(|(gallery, _)| **gallery == gallery_id)
                .map(|(_, skill)| *skill)
        })
    }

    /// Official `getTSkillGlobalValueKeyString`, from overall row 1.
    pub fn v2_t_skill_key(&self) -> Option<&str> {
        let key = self.v2_overall.get(1)?.t_skill_global_value.as_str();
        (!key.is_empty()).then_some(key)
    }
}

#[derive(Debug, Default)]
pub struct SlabTables {
    pub loop_dungeons: Table<SlabLoopDungeonRow>,
    pub loop_difficulties: Table<SlabLoopDifficultyRow>,
    pub loop_conditions: Table<SlabConditionRow>,
    pub camps: Table<SlabCampRow>,
    pub oneoff_dungeons: Table<SlabOneoffDungeonRow>,
    pub chapters: Table<SlabChapterRow>,
    pub previews: Table<SlabPreviewRow>,
    pub loop_previews: Table<SlabLoopPreviewRow>,
    pub buffs: Table<SlabBuffRow>,
    pub buff_energies: Table<SlabBuffEnergyRow>,
    pub buff_costs: Table<SlabBuffCostRow>,
    pub loop_rewards: Table<SlabLoopRewardRow>,
}

impl SlabTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            loop_dungeons: super::activity::table(pack, SLAB_LOOP_EXCEL, errors),
            loop_difficulties: super::activity::table(pack, SLAB_LOOP_DIFFICULTY_EXCEL, errors),
            loop_conditions: super::activity::table(pack, SLAB_LOOP_CONDITION_EXCEL, errors),
            camps: super::activity::table(pack, SLAB_CAMP_EXCEL, errors),
            oneoff_dungeons: super::activity::table(pack, SLAB_ONEOFF_EXCEL, errors),
            chapters: super::activity::table(pack, SLAB_CHAPTER_EXCEL, errors),
            previews: super::activity::table(pack, SLAB_PREVIEW_EXCEL, errors),
            loop_previews: super::activity::table(pack, SLAB_LOOP_PREVIEW_EXCEL, errors),
            buffs: super::activity::table(pack, SLAB_BUFF_EXCEL, errors),
            buff_energies: super::activity::table(pack, SLAB_BUFF_ENERGY_EXCEL, errors),
            buff_costs: super::activity::table(pack, SLAB_BUFF_COST_EXCEL, errors),
            loop_rewards: super::activity::table(pack, SLAB_LOOP_REWARD_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 12] {
        [
            self.loop_dungeons.len(),
            self.loop_difficulties.len(),
            self.loop_conditions.len(),
            self.camps.len(),
            self.oneoff_dungeons.len(),
            self.chapters.len(),
            self.previews.len(),
            self.loop_previews.len(),
            self.buffs.len(),
            self.buff_energies.len(),
            self.buff_costs.len(),
            self.loop_rewards.len(),
        ]
    }

    /// Official `findBuffEnergyConfigByAvatarLevel`: the lowest band the level does not pass.
    pub fn buff_energy(&self, avatar_level: u32) -> Option<&SlabBuffEnergyRow> {
        let bands = self.buff_energies.iter();
        let reaching = bands.filter(|row| avatar_level <= row.avatar_level);

        reaching.min_by_key(|row| row.avatar_level)
    }

    /// Official `getBuffEnergyCost`: the buff's quality's cost, 0 without either row.
    pub fn buff_cost(&self, buff_id: u32) -> u32 {
        let Some(buff) = self.buffs.get(buff_id) else {
            return 0;
        };
        let mut costs = self.buff_costs.iter();

        costs
            .find(|row| row.quality == buff.quality)
            .map_or(0, |row| row.buff_cost)
    }

    /// Official `findLoopDungeonDifficultyConfig`, keyed by dungeon index and difficulty code.
    pub fn loop_difficulty(
        &self,
        dungeon_index: u32,
        difficulty: u32,
    ) -> Option<&SlabLoopDifficultyRow> {
        let mut rows = self.loop_difficulties.iter();
        rows.find(|row| row.stage_id == dungeon_index && row.difficulty.code() == difficulty)
    }

    /// Official `findCampGroupInfoByGroupID`.
    pub fn camp_of_group(&self, group_id: GroupId) -> Option<&SlabCampRow> {
        self.camps.iter().find(|camp| camp.group_id == group_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows<R: Row + for<'de> Deserialize<'de>>(json: &str) -> Table<R> {
        Table::from_rows("test", serde_json::from_str(json).unwrap()).unwrap()
    }

    #[test]
    fn an_effigy_difficulty_is_found_by_challenge_and_difficulty_code() {
        let tables = EffigyTables {
            difficulties: rows(
                r#"[{"challengeId": 1, "id": 1, "monsterDifficulty": "EFFIGY_DIFFICULTY_PRIMER",
                    "monsterLevel": 29},
                   {"challengeId": 1, "id": 2, "monsterDifficulty": "EFFIGY_DIFFICULTY_NORMAL",
                    "monsterLevel": 49},
                   {"challengeId": 2, "id": 5, "monsterDifficulty": "EFFIGY_DIFFICULTY_PRIMER",
                    "monsterLevel": 31}]"#,
            ),
            ..EffigyTables::default()
        };

        let level = |challenge, difficulty| {
            tables
                .difficulty(challenge, difficulty)
                .map(|row| row.monster_level)
        };
        assert_eq!(level(1, 2), Some(49));
        assert_eq!(level(2, 1), Some(31));
        assert_eq!(level(2, 2), None);
    }

    #[test]
    fn an_effigy_challenge_reads_its_day_dungeon_picks_and_first_pass_reward() {
        let json = r#"{"dayIndex": 1, "dungeonId": 4030, "firstPassRewardId": 3004001, "id": 1,
            "limitingConditionVec": [21, 22]}"#;

        let row: EffigyChallengeRow = serde_json::from_str(json).unwrap();

        assert_eq!(
            (row.id, row.day_index, row.dungeon_id),
            (1, 1, DungeonId(4030))
        );
        assert_eq!(row.conditions, [21, 22]);
        assert_eq!(row.first_pass_reward_id, RewardId(3_004_001));
    }

    #[test]
    fn an_effigy_condition_reads_its_type_params_and_pools() {
        let json = r#"{"conditionParam1": 5014, "conditionParam2": [15001, 15002],
            "conditionType": "EFFIGY_CONDITION_MONSTER_CONFIG", "descTextMapHash": 2391348902,
            "exclusiveId": 11, "id": 58, "isInRow": true, "score": 100}"#;

        let row: EffigyConditionRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.condition_type, EffigyConditionType::MonsterConfig);
        assert_eq!((row.condition_param1, row.exclusive_id), (5014, 11));
        assert_eq!(row.condition_param2, [15001, 15002]);
    }

    #[test]
    fn the_v2_highest_difficulty_is_the_largest_difficulty_row_and_levels_find_their_dungeon() {
        let tables = EffigyTables {
            v2_levels: rows(
                r#"[{"challengeDungeonId": 4048, "challengeSkillIdList": [11, 12], "dayIndex": 1,
                    "id": 1, "normalDungeonId": 4052}]"#,
            ),
            v2_difficulties: rows(
                r#"[{"MIGOGNBFAFD": 10}, {"id": 1, "reviseLevel": 39},
                   {"id": 4, "reviseLevel": 94}, {"id": 2, "reviseLevel": 69}]"#,
            ),
            ..EffigyTables::default()
        };

        assert_eq!(tables.v2_highest_difficulty(), 4);
        let level = tables
            .v2_level_of_challenge_dungeon(DungeonId(4048))
            .unwrap();
        assert_eq!((level.id, level.normal_dungeon_id), (1, DungeonId(4052)));
        assert!(
            tables
                .v2_level_of_challenge_dungeon(DungeonId(4052))
                .is_none()
        );
    }

    #[test]
    fn the_v2_rows_read_the_scrambled_t_skill_columns_and_pair_normal_rooms_with_skills() {
        let tables = EffigyTables {
            v2_levels: rows(
                r#"[{"challengeDungeonId": 4048, "challengeSkillIdList": [11, 12], "dayIndex": 1,
                    "id": 1, "normalDungeonId": 4052, "normalGalleryIdList": [29015, 29016],
                    "normalSkillIdList": [11, 12]}]"#,
            ),
            v2_difficulties: rows(
                r#"[{"MIGOGNBFAFD": 10}, {"MIGOGNBFAFD": 3, "id": 4, "reviseLevel": 94}]"#,
            ),
            v2_skills: rows(
                r#"[{"abilityName": "ActivityAbility_BossChallenge_Water_FreezeTriggerCJB",
                    "descParam": [8.0, 0.0, 0.0], "id": 1}]"#,
            ),
            v2_overall: rows(
                r#"[{"BMFGCNKNDGK": "SGV_HypostasisChallenge_T_MaxTriggerCount",
                    "MDIOLHEFLPE": 5107001, "OMJKCLDNLGK": 4, "id": 1}]"#,
            ),
            ..EffigyTables::default()
        };

        let limit = |id| {
            tables
                .v2_difficulties
                .get(id)
                .map(|row| row.skill_use_time_limit)
        };
        assert_eq!((limit(0), limit(4)), (Some(10), Some(3)));
        let ability = tables.v2_skills.get(1).map(|row| row.ability_name.as_str());
        assert_eq!(
            ability,
            Some("ActivityAbility_BossChallenge_Water_FreezeTriggerCJB")
        );
        assert_eq!(
            tables.v2_t_skill_key(),
            Some("SGV_HypostasisChallenge_T_MaxTriggerCount")
        );
        let level = |dungeon| {
            tables
                .v2_level_of_dungeon(DungeonId(dungeon))
                .map(|level| level.id)
        };
        assert_eq!(
            (level(4048), level(4052), level(4049)),
            (Some(1), Some(1), None)
        );
        assert_eq!(tables.v2_normal_skill(29016), Some(12));
        assert_eq!(tables.v2_normal_skill(29031), None);
    }

    #[test]
    fn a_slab_loop_difficulty_is_found_by_stage_and_code_and_a_camp_by_its_group() {
        let tables = SlabTables {
            loop_difficulties: rows(
                r#"[{"difficulty": "CHANNELLER_SLAB_DIFFICULTY_PRIMER", "dungeonId": 7223,
                    "id": 17, "stageId": 5},
                   {"difficulty": "CHANNELLER_SLAB_DIFFICULTY_NORMAL", "dungeonId": 7226,
                    "id": 18, "stageId": 5}]"#,
            ),
            camps: rows(
                r#"[{"groupID": 133103293, "id": 33, "rewardID": 3031008, "stageID": 2,
                    "waveID": 1}]"#,
            ),
            ..SlabTables::default()
        };

        let dungeon = |index, difficulty| {
            tables
                .loop_difficulty(index, difficulty)
                .map(|row| row.dungeon_id)
        };
        assert_eq!(dungeon(5, 2), Some(DungeonId(7226)));
        assert_eq!(dungeon(6, 1), None);
        let camp = tables.camp_of_group(GroupId(133103293)).unwrap();
        assert_eq!(camp.reward_id, RewardId(3031008));
        assert_eq!((camp.stage_id, camp.wave_id), (2, 1));
        assert!(tables.camp_of_group(GroupId(1)).is_none());
    }

    #[test]
    fn the_score_rows_read_their_base_ratio_finish_challenge_and_signed_pick_scores() {
        let effigy: EffigyDifficultyRow = serde_json::from_str(
            r#"{"baseScore": 150, "challengeId": 7, "finishChallengeIndex": 1, "id": 28,
                "monsterDifficulty": "EFFIGY_DIFFICULTY_EXPERT", "monsterLevel": 89,
                "scoreRatio": 5.0}"#,
        )
        .unwrap();
        let effigy_pick: EffigyConditionRow =
            serde_json::from_str(r#"{"conditionParam1": 1330, "id": 7, "score": -100}"#).unwrap();
        let slab: SlabLoopDifficultyRow = serde_json::from_str(
            r#"{"baseScore": 300, "difficulty": "CHANNELLER_SLAB_DIFFICULTY_HARD",
                "dungeonId": 7229, "finishChallengeId": 101, "id": 19, "scoreRatio": 3.0,
                "stageId": 5}"#,
        )
        .unwrap();
        let slab_pick: SlabConditionRow =
            serde_json::from_str(r#"{"conditionParam1": 600, "id": 1, "score": -150}"#).unwrap();

        assert_eq!((effigy.base_score, effigy.score_ratio), (150, 5.0));
        assert_eq!(effigy.finish_challenge_index, 1);
        assert_eq!((slab.base_score, slab.score_ratio), (300, 3.0));
        assert_eq!(slab.finish_challenge_id, 101);
        assert_eq!((effigy_pick.score, slab_pick.score), (-100, -150));
    }

    #[test]
    fn a_slab_loop_dungeon_reads_its_first_pass_reward() {
        let dungeons: Table<SlabLoopDungeonRow> = rows(
            r#"[{"firstPassRewardId": 3015201, "id": 1, "limitingConditionVec": [1, 2],
                "openDay": 1}]"#,
        );

        let dungeon = dungeons.get(1).unwrap();
        assert_eq!(dungeon.first_pass_reward_id, RewardId(3015201));
        assert_eq!(dungeon.conditions, [1, 2]);
    }

    #[test]
    fn a_slab_buff_reads_its_quality_and_ability_and_costs_its_qualitys_energy() {
        let tables = SlabTables {
            buffs: rows(
                r#"[{"abilityName": "ActivityAbility_EnergyDisk_Purple_Berserker_V2",
                    "buffQualityType": "QUALITY_PURPLE", "id": 39, "materialID": 200242},
                   {"abilityName": "ActivityAbility_EnergyDisk_Orange_V2",
                    "buffQualityType": "QUALITY_ORANGE", "id": 60}]"#,
            ),
            buff_costs: rows(
                r#"[{"buffCost": 150, "buffQualityType": "QUALITY_BLUE", "id": 2},
                   {"buffCost": 250, "buffQualityType": "QUALITY_PURPLE", "id": 3},
                   {"buffQualityType": "QUALITY_ORANGE", "id": 4}]"#,
            ),
            ..SlabTables::default()
        };

        let buff = tables.buffs.get(39).unwrap();
        assert_eq!(buff.quality, QualityType::Purple);
        assert_eq!(
            buff.ability_name,
            "ActivityAbility_EnergyDisk_Purple_Berserker_V2"
        );
        assert_eq!(tables.buff_cost(39), 250);
        assert_eq!(tables.buff_cost(60), 0);
        assert_eq!(tables.buff_cost(61), 0);
    }

    #[test]
    fn a_slab_buff_energy_band_is_the_lowest_one_the_level_does_not_pass() {
        let tables = SlabTables {
            buff_energies: rows(
                r#"[{"avatarLevel": 40, "id": 2, "mpEnergy": 60, "singleEnergy": 50},
                   {"avatarLevel": 20, "id": 1, "mpEnergy": 40, "singleEnergy": 30},
                   {"avatarLevel": 90, "id": 7, "mpEnergy": 110, "singleEnergy": 100}]"#,
            ),
            ..SlabTables::default()
        };

        let single = |level| tables.buff_energy(level).map(|row| row.single_energy);
        assert_eq!(single(1), Some(30));
        assert_eq!(single(20), Some(30));
        assert_eq!(single(21), Some(50));
        assert_eq!(single(90), Some(100));
        assert_eq!(single(91), None);
        assert_eq!(tables.buff_energy(40).map(|row| row.mp_energy), Some(60));
    }

    #[test]
    fn a_slab_loop_reward_reads_its_reward_and_score_grade() {
        let rewards: Table<SlabLoopRewardRow> =
            rows(r#"[{"id": 21, "rewardID": 3031015, "scoreGrade": 1000}]"#);

        let reward = rewards.get(21).unwrap();
        assert_eq!(
            (reward.reward_id, reward.score_grade),
            (RewardId(3031015), 1000)
        );
    }

    #[test]
    fn a_slab_chapter_is_keyed_by_its_chapter_id() {
        let chapters: Table<SlabChapterRow> = rows(
            r#"[{"chapterId": 2, "id": 6, "openDay": 3, "preQuest": 72670,
                "titleTextMapHash": 708632500}]"#,
        );

        assert_eq!(chapters.get(2).map(|chapter| chapter.open_day), Some(3));
        assert!(chapters.get(6).is_none());
    }

    #[test]
    fn a_slab_preview_is_keyed_by_its_activity_and_reads_its_reward_gadget() {
        let previews: Table<SlabPreviewRow> = rows(
            r#"[{"activityId": 2004, "activityStayTime": 17, "id": 1,
                "levelRewardGadgetID": 70360163, "slabQuestID": 7165203}]"#,
        );

        let preview = previews.get(2004).unwrap();
        assert_eq!(preview.level_reward_gadget_id, GadgetId(70360163));
        assert!(previews.get(1).is_none());
    }

    #[test]
    fn slab_previews_read_the_stay_time_and_the_loop_dungeon_open_day() {
        let previews: Table<SlabPreviewRow> = rows(
            r#"[{"activityId": 2004, "activityStayTime": 17, "id": 1,
                "levelRewardGadgetID": 70360163}]"#,
        );
        let loop_previews: Table<SlabLoopPreviewRow> = rows(
            r#"[{"activityId": 2004, "id": 1, "openDay": 7, "pointID": 280,
                "titleTextMapHash": 3097554896}]"#,
        );

        let stay_time = previews.get(2004).map(|row| row.activity_stay_time);
        assert_eq!(stay_time, Some(17));
        assert_eq!(loop_previews.get(2004).map(|row| row.open_day), Some(7));
        assert!(loop_previews.get(1).is_none());
    }

    #[test]
    fn slab_rows_read_their_condition_type_and_one_off_reward() {
        let condition: SlabConditionRow = serde_json::from_str(
            r#"{"conditionParam1": 600, "conditionType": "CHANNELLER_SLAB_CONDITION_LIMIT",
                "exclusiveId": 1, "id": 1, "score": 150}"#,
        )
        .unwrap();
        let oneoff: SlabOneoffDungeonRow = serde_json::from_str(
            r#"{"dungeonID": 7201, "pointID": 278, "rewardID": 3015101, "stageID": 1}"#,
        )
        .unwrap();

        assert_eq!(condition.condition_type, SlabConditionType::Limit);
        assert_eq!(
            (condition.condition_param1, condition.exclusive_id),
            (600, 1)
        );
        assert_eq!(
            (oneoff.dungeon_id, oneoff.reward_id),
            (DungeonId(7201), RewardId(3015101))
        );
    }
}
