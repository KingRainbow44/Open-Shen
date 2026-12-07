//! The fungus fighter tables: fungus, camps, cultivation, training and plot dungeons.

use open_shen_types::{ConfigId, DungeonId, GroupId, MonsterId};
use serde::Deserialize;

use crate::error::PackError;
use crate::pack::PackDir;
use crate::table::{Row, Table};

const FUNGUS_EXCEL: &str = "ExcelBinOutput/FungusExcelConfigData.json";
const CAMP_EXCEL: &str = "ExcelBinOutput/FungusCampExcelConfigData.json";
const CULTIVATE_EXCEL: &str = "ExcelBinOutput/FungusCultivateExcelConfigData.json";
const BASE_EXCEL: &str = "ExcelBinOutput/FungusBaseExcelConfigData.json";
const TRAINING_EXCEL: &str = "ExcelBinOutput/FungusTrainingDungeonExcelConfigData.json";
const PLOT_EXCEL: &str = "ExcelBinOutput/FungusPlotDungeonExcelConfigData.json";

/// `FungusExcelConfigData`.
///
/// `config_id` is the fungus's monster config in the plot dungeon.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FungusRow {
    pub id: u32,
    pub camp_id: u32,
    pub capture_monster_id: MonsterId,
    pub config_id: u32,
    /// The names `FungusRenameReq` may pick.
    pub name_id_list: Vec<u32>,
}

impl Row for FungusRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `FungusCampExcelConfigData`.
///
/// `group_link_id` is the camp's group link bundle.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FungusCampRow {
    pub camp_id: u32,
    pub unlock_day: u32,
    pub group_link_id: u32,
    /// The camp's `ACTIVITY_TRIGGER_UPDATE` key once all its fungus are held.
    ///
    /// 0 for none.
    pub task_id: u32,
}

impl Row for FungusCampRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.camp_id
    }
}

/// `FungusCultivateExcelConfigData`, one row per fungus.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FungusCultivateRow {
    pub cultivate_id: u32,
    pub fungus_id: u32,
    pub min_step: u32,
    /// The `ACTIVITY_TRIGGER_UPDATE` key counted on first cultivation.
    ///
    /// 0 for none.
    pub task_id: u32,
}

impl Row for FungusCultivateRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.cultivate_id
    }
}

/// `FungusBaseExcelConfigData`, one row per activity.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FungusBaseRow {
    pub activity_id: u32,
    pub fungus_fighter_team_num: u32,
    /// The team's server global value holding the skill uses left, `SGV_Fungus_Burst_Count`.
    pub skill_name: String,
    pub initial_skill_count: u32,
}

impl Row for FungusBaseRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.activity_id
    }
}

/// `FungusTrainingDungeonExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FungusTrainingDungeonRow {
    pub dungeon_id: DungeonId,
    pub unlock_day: u32,
    pub valid_fungus_id_list: Vec<u32>,
    /// The final score's terms.
    pub base_score: f32,
    pub base_time_score: f32,
    pub time_param: f32,
    pub defend_param: f32,
    pub die_param: f32,
    pub training_type: FungusTrainingType,
    pub round_count: u32,
    pub gallery_id: u32,
    /// The group whose `points` place the fungus and the round transfer.
    pub fungus_group_id: GroupId,
    /// The i-th fighting fungus spawns on the i-th point.
    pub point_config_id_list: Vec<u32>,
    /// 0 when the row has none.
    ///
    /// The 7.2 rows lack it, 3.4's attack rows name 2006.
    pub transfer_point_config_id: u32,
    pub backup_fungus_num: u32,
    /// The defended gadget's config in the gallery's control group.
    pub defend_config_id: ConfigId,
}

/// `FungusTrainingDungeonType`.
///
/// A newer name reads as `Unknown`.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
pub enum FungusTrainingType {
    #[serde(rename = "FUNGUS_TRAINING_DUNGEON_ATTACK")]
    Attack,
    #[serde(rename = "FUNGUS_TRAINING_DUNGEON_DEFEND")]
    Defend,
    #[default]
    #[serde(other)]
    Unknown,
}

impl Row for FungusTrainingDungeonRow {
    type Key = DungeonId;

    fn key(&self) -> DungeonId {
        self.dungeon_id
    }
}

/// `FungusPlotDungeonExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FungusPlotDungeonRow {
    pub dungeon_id: DungeonId,
    pub plot_stage_id: u32,
    pub unlock_day: u32,
    pub valid_fungus_id_list: Vec<u32>,
    pub locked_fungus_id_list: Vec<u32>,
}

impl Row for FungusPlotDungeonRow {
    type Key = DungeonId;

    fn key(&self) -> DungeonId {
        self.dungeon_id
    }
}

#[derive(Debug, Default)]
pub struct FungusTables {
    pub fungus: Table<FungusRow>,
    pub camps: Table<FungusCampRow>,
    pub cultivates: Table<FungusCultivateRow>,
    pub bases: Table<FungusBaseRow>,
    pub training_dungeons: Table<FungusTrainingDungeonRow>,
    pub plot_dungeons: Table<FungusPlotDungeonRow>,
}

impl FungusTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            fungus: super::activity::table(pack, FUNGUS_EXCEL, errors),
            camps: super::activity::table(pack, CAMP_EXCEL, errors),
            cultivates: super::activity::table(pack, CULTIVATE_EXCEL, errors),
            bases: super::activity::table(pack, BASE_EXCEL, errors),
            training_dungeons: super::activity::table(pack, TRAINING_EXCEL, errors),
            plot_dungeons: super::activity::table(pack, PLOT_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 6] {
        [
            self.fungus.len(),
            self.camps.len(),
            self.cultivates.len(),
            self.bases.len(),
            self.training_dungeons.len(),
            self.plot_dungeons.len(),
        ]
    }

    /// The row of a capture monster.
    pub fn by_capture_monster(&self, monster_id: MonsterId) -> Option<&FungusRow> {
        self.fungus
            .iter()
            .find(|row| row.capture_monster_id == monster_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows<R: Row + for<'de> Deserialize<'de>>(json: &str) -> Table<R> {
        Table::from_rows("test", serde_json::from_str(json).unwrap()).unwrap()
    }

    #[test]
    fn a_fungus_is_found_by_its_capture_monster() {
        let tables = FungusTables {
            fungus: rows(
                r#"[{"campId": 1, "captureMonsterId": 26090191, "configId": 10001023, "id": 1,
                    "nameIdList": [11, 12, 13]},
                   {"campId": 5, "captureMonsterId": 26090491, "configId": 10001026, "id": 4}]"#,
            ),
            ..FungusTables::default()
        };

        let fungus = tables.by_capture_monster(MonsterId(26_090_491)).unwrap();

        assert_eq!(
            (fungus.id, fungus.camp_id, fungus.config_id),
            (4, 5, 10_001_026)
        );

        let first = tables.by_capture_monster(MonsterId(26_090_191)).unwrap();
        assert_eq!(first.name_id_list, [11, 12, 13]);

        assert!(tables.by_capture_monster(MonsterId(1)).is_none());
    }

    #[test]
    fn the_7_2_dungeon_and_camp_rows_read_their_named_fields() {
        let training: Table<FungusTrainingDungeonRow> = rows(
            r#"[{"baseScore": 700, "baseTimeScore": 3300, "dieParam": 100, "dungeonId": 8101,
                "timeParam": 5, "trainingStageId": 1, "unlockDay": 1,
                "validFungusIdList": [1, 5, 9, 10], "roundCount": 3, "galleryId": 28021,
                "fungusGroupId": 247101002, "pointConfigIdList": [2001, 2002, 2003, 2004],
                "trainingType": "FUNGUS_TRAINING_DUNGEON_ATTACK"},
                {"backupFungusNum": 1, "baseScore": 500, "defendConfigId": 1012, "defendParam": 30,
                "dieParam": 100, "dungeonId": 8106, "roundCount": 1,
                "trainingType": "FUNGUS_TRAINING_DUNGEON_DEFEND", "transferPointConfigId": 2006},
                {"dungeonId": 8199, "trainingType": "FUNGUS_TRAINING_DUNGEON_NEXT"}]"#,
        );
        let plot: Table<FungusPlotDungeonRow> = rows(
            r#"[{"dungeonId": 8116, "plotStageId": 6, "unlockDay": 5,
                "validFungusIdList": [1, 3, 4], "lockedFungusIdList": [1, 3, 4]}]"#,
        );
        let camps: Table<FungusCampRow> = rows(
            r#"[{"campId": 3, "groupLinkId": 20170103, "preCampId": 2, "unlockDay": 2},
                {"campId": 1, "groupLinkId": 20170101, "taskId": 4008106, "unlockDay": 1}]"#,
        );
        let bases: Table<FungusBaseRow> = rows(
            r#"[{"activityId": 2017, "fungusFighterTeamNum": 4, "initialSkillCount": 3,
                "skillName": "SGV_Fungus_Burst_Count"}]"#,
        );
        let cultivates: Table<FungusCultivateRow> = rows(
            r#"[{"cultivateId": 1, "fungusId": 1, "minStep": 1, "taskId": 4008120},
                {"cultivateId": 5, "fungusId": 2, "minStep": 1, "unlockDay": 2}]"#,
        );

        let training_rows = &training;
        let training = training_rows.get(DungeonId(8101)).unwrap();
        assert_eq!(training.unlock_day, 1);
        assert_eq!(training.valid_fungus_id_list, [1, 5, 9, 10]);

        let terms = |row: &FungusTrainingDungeonRow| {
            let floats = [row.base_score, row.base_time_score, row.time_param];
            (floats, row.defend_param, row.die_param)
        };

        assert_eq!(terms(training), ([700.0, 3300.0, 5.0], 0.0, 100.0));

        let defend = training_rows.get(DungeonId(8106)).unwrap();
        assert_eq!(terms(defend), ([500.0, 0.0, 0.0], 30.0, 100.0));

        let runtime = |row: &FungusTrainingDungeonRow| {
            let ids = (
                row.gallery_id,
                row.fungus_group_id,
                row.transfer_point_config_id,
            );
            (
                row.training_type,
                row.round_count,
                row.backup_fungus_num,
                ids,
            )
        };

        let attack = (
            FungusTrainingType::Attack,
            3,
            0,
            (28_021, GroupId(247_101_002), 0),
        );
        assert_eq!(runtime(training), attack);
        assert_eq!(training.point_config_id_list, [2001, 2002, 2003, 2004]);

        let defended = (FungusTrainingType::Defend, 1, 1, (0, GroupId(0), 2006));
        assert_eq!(runtime(defend), defended);
        assert_eq!(defend.defend_config_id, ConfigId(1012));

        let next = training_rows.get(DungeonId(8199)).unwrap();
        assert_eq!(next.training_type, FungusTrainingType::Unknown);

        let plot = plot.get(DungeonId(8116)).unwrap();
        assert_eq!((plot.plot_stage_id, plot.unlock_day), (6, 5));
        assert_eq!(plot.locked_fungus_id_list, [1, 3, 4]);

        let camp = camps.get(3).unwrap();
        assert_eq!((camp.unlock_day, camp.group_link_id), (2, 20_170_103));
        assert_eq!(camp.task_id, 0);
        assert_eq!(camps.get(1).unwrap().task_id, 4_008_106);

        let base = bases.get(2017).unwrap();
        let skill = (base.skill_name.as_str(), base.initial_skill_count);
        assert_eq!(base.fungus_fighter_team_num, 4);
        assert_eq!(skill, ("SGV_Fungus_Burst_Count", 3));

        let cultivate = cultivates.get(1).unwrap();
        let read = (cultivate.fungus_id, cultivate.min_step, cultivate.task_id);
        assert_eq!(read, (1, 1, 4_008_120));
        assert_eq!(cultivates.get(5).unwrap().task_id, 0);
    }
}
