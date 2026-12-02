use std::collections::BTreeMap;

use open_shen_types::{ItemId, QuestId, RewardId};
use serde::Deserialize;

use crate::binout::coop::MainCoopConfig;
use crate::table::{Row, Table};

/// `MainCoopExcelConfigData`; its id is its chapter's, as official `checkMainCoopConfig` holds.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MainCoopRow {
    pub id: u32,
    pub main_quest_series: u32,
}

/// `CoopChapterExcelConfigData`: the fields official `PlayerCoopComp` reads.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CoopChapterRow {
    pub id: u32,
    /// `"2021-03-16 00:00:00"`; the chapter opens at it.
    pub begin_time_str: String,
    pub open_material_id: ItemId,
    pub open_material_num: u32,
    #[serde(deserialize_with = "conds")]
    pub unlock_cond: Vec<CoopCond>,
}

/// `{"condType": "COOP_COND_FINISH_QUEST", "args": [39604, 0]}`; padding has no `condType`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CoopCond {
    pub cond_type: CoopCondType,
    pub args: Vec<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum CoopCondType {
    #[default]
    #[serde(rename = "COOP_COND_NONE")]
    None,
    #[serde(rename = "COOP_COND_FINISH_QUEST")]
    FinishQuest,
    #[serde(rename = "COOP_COND_PLAYER_LEVEL")]
    PlayerLevel,
    #[serde(rename = "COOP_COND_COOP_POINT_FINISH")]
    CoopPointFinish,
    #[serde(rename = "COOP_COND_AVATAR_FETTER_LEVEL")]
    AvatarFetterLevel,
    #[serde(rename = "COOP_COND_CHAPTER_END_ALL_FINISH")]
    ChapterEndAllFinish,
    #[serde(rename = "COOP_COND_CHAPTER_END_FINISH_COUNT")]
    ChapterEndFinishCount,
    #[serde(other)]
    Unknown,
}

/// `CoopPointExcelConfigData`; the server-only ends come from `Server/CoopPointEnd.json`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CoopPointRow {
    pub id: u32,
    pub chapter_id: u32,
    #[serde(rename = "type")]
    pub point_type: CoopPointType,
    pub accept_quest: QuestId,
    pub post_point_list: Vec<u32>,
    pub end_quest_list: Vec<QuestId>,
    /// `[main coop id, ending save point]`; the point finishes with that ending.
    pub end_main_coop: Vec<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum CoopPointType {
    #[default]
    #[serde(rename = "POINT_NONE")]
    None,
    #[serde(rename = "POINT_START")]
    Start,
    #[serde(rename = "POINT_MIDDLE")]
    Middle,
    #[serde(rename = "POINT_END")]
    End,
}

/// `CoopRewardExcelConfigData`; `reward_id` is a `RewardExcelConfigData` id.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CoopRewardRow {
    pub id: u32,
    pub chapter_id: u32,
    #[serde(deserialize_with = "conds")]
    pub reward_cond: Vec<CoopCond>,
    pub reward_id: RewardId,
}

/// `CoopCGExcelConfigData`: a hangout picture, unlocked once its conds hold.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CoopCgRow {
    pub id: u32,
    pub chapter_id: u32,
    /// Reaching this point shows the picture (official `point_to_cg_map`).
    pub unlock_point_id: u32,
    pub cg_type: CoopCgType,
    #[serde(deserialize_with = "conds")]
    pub unlock_cond: Vec<CoopCond>,
}

/// Official `CoopCGType`: a picture only for one traveler, or for either.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum CoopCgType {
    #[default]
    #[serde(rename = "CG_NONE")]
    None,
    #[serde(rename = "CG_MALE")]
    Male,
    #[serde(rename = "CG_FEMALE")]
    Female,
    #[serde(other)]
    Unknown,
}

fn conds<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<CoopCond>, D::Error> {
    let mut conds = Vec::<CoopCond>::deserialize(deserializer)?;
    conds.retain(|cond| cond.cond_type != CoopCondType::None);
    Ok(conds)
}

impl Row for MainCoopRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for CoopChapterRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for CoopPointRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for CoopCgRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for CoopRewardRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Debug, Default)]
pub struct CoopTables {
    pub mains: Table<MainCoopRow>,
    pub chapters: Table<CoopChapterRow>,
    pub points: Table<CoopPointRow>,
    pub rewards: Table<CoopRewardRow>,
    /// Optional: a pack without it unlocks no picture.
    pub cgs: Table<CoopCgRow>,
    /// By main coop id, which is its chapter's.
    pub configs: BTreeMap<u32, MainCoopConfig>,
    /// Official `quest_to_coop_point_map`, from `Server/QuestCoopPoint.json`.
    pub quest_points: BTreeMap<QuestId, Vec<u32>>,
}

impl CoopTables {
    /// Official `getChapterEndCount`: the chapter's `POINT_END` rows.
    pub fn end_count(&self, chapter: u32) -> u32 {
        let ends = self
            .points
            .iter()
            .filter(|point| point.chapter_id == chapter && point.point_type == CoopPointType::End);
        ends.count() as u32
    }

    /// Official `chapter_point_map`.
    pub fn chapter_points(&self, chapter: u32) -> impl Iterator<Item = &CoopPointRow> {
        let points = self.points.iter();
        points.filter(move |point| point.chapter_id == chapter)
    }

    /// Official `chapter_start_point_map`.
    pub fn start_point(&self, chapter: u32) -> Option<u32> {
        let mut points = self.chapter_points(chapter);
        let start = points.find(|point| point.point_type == CoopPointType::Start);
        start.map(|point| point.id)
    }

    /// Official `point_to_point_map`.
    pub fn is_edge(&self, from: u32, to: u32) -> bool {
        let from = self.points.get(from);
        from.is_some_and(|point| point.post_point_list.contains(&to))
    }

    /// Official `quest_finish_point_map`.
    pub fn point_of_end_quest(&self, quest: QuestId) -> Option<u32> {
        let mut points = self.points.iter();
        let point = points.find(|point| point.end_quest_list.contains(&quest));
        point.map(|point| point.id)
    }

    /// Official `quest_start_point_map`: the point this quest starts.
    pub fn point_of_accept_quest(&self, quest: QuestId) -> Option<u32> {
        if quest.0 == 0 {
            return None;
        }
        let mut points = self.points.iter();
        let point = points.find(|point| point.accept_quest == quest);
        point.map(|point| point.id)
    }

    /// Official `coop_point_to_quest_map`.
    pub fn quests_of_point(&self, point: u32) -> Vec<QuestId> {
        let quests = self.quest_points.iter();
        let quests = quests.filter(|(_, points)| points.contains(&point));
        quests.map(|(&quest, _)| quest).collect()
    }

    /// Official `main_coop_finish_point_map`.
    pub fn end_point(&self, main: u32, ending: u32) -> Option<u32> {
        let mut points = self.points.iter();
        let point = points.find(|point| point.end_main_coop == [main, ending]);
        point.map(|point| point.id)
    }

    /// Official `chapter_cg_map`, by id.
    pub fn chapter_cgs(&self, chapter: u32) -> impl Iterator<Item = &CoopCgRow> {
        self.cgs.iter().filter(move |cg| cg.chapter_id == chapter)
    }

    /// Official `point_to_cg_map`, by id.
    pub fn point_cgs(&self, point: u32) -> impl Iterator<Item = &CoopCgRow> {
        self.cgs
            .iter()
            .filter(move |cg| point != 0 && cg.unlock_point_id == point)
    }

    /// Official `series_to_main_coop_map`.
    pub fn main_of_series(&self, series: u32) -> Option<&MainCoopRow> {
        if series == 0 {
            return None;
        }
        self.mains
            .iter()
            .find(|main| main.main_quest_series == series)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chapter_row_reads_its_cost_and_drops_cond_padding() {
        let json = r#"{"avatarId": 10000032, "beginTimeStr": "2021-03-16 00:00:00",
            "confidenceValue": 5, "id": 103201, "openMaterialId": 107, "openMaterialNum": 2,
            "unlockCond": [{"args": [39604, 0], "condType": "COOP_COND_FINISH_QUEST"},
                {"args": [26, 0], "condType": "COOP_COND_PLAYER_LEVEL"}, {"args": [0, 0]}]}"#;

        let row: CoopChapterRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.begin_time_str, "2021-03-16 00:00:00");
        assert_eq!(
            (row.open_material_id, row.open_material_num),
            (ItemId(107), 2)
        );
        let kinds: Vec<_> = row.unlock_cond.iter().map(|cond| cond.cond_type).collect();
        assert_eq!(
            kinds,
            [CoopCondType::FinishQuest, CoopCondType::PlayerLevel]
        );
        assert_eq!(row.unlock_cond[1].args, [26, 0]);
    }

    #[test]
    fn a_cg_row_reads_its_chapter_point_type_and_conds() {
        let json = r#"[{"cgType": "CG_FEMALE", "chapterId": 101401, "id": 10140101,
            "showImageHash": 12356279904013224428, "sortId": 1, "unlockPointId": 10140191,
            "unlockCond": [{"args": [10140103, 0], "condType": "COOP_COND_COOP_POINT_FINISH"},
                {"args": [0, 0]}]},
            {"cgType": "CG_MALE", "chapterId": 101401, "id": 10140102}]"#;

        let rows: Vec<CoopCgRow> = serde_json::from_str(json).unwrap();
        let tables = CoopTables {
            cgs: Table::from_rows("cgs", rows).unwrap(),
            ..CoopTables::default()
        };

        let cg = tables.cgs.get(10140101).unwrap();
        assert_eq!(cg.cg_type, CoopCgType::Female);
        assert_eq!(cg.unlock_cond.len(), 1);
        assert_eq!(cg.unlock_cond[0].args, [10140103, 0]);
        let ids = |cgs: Vec<&CoopCgRow>| cgs.iter().map(|cg| cg.id).collect::<Vec<_>>();
        assert_eq!(
            ids(tables.chapter_cgs(101401).collect()),
            [10140101, 10140102]
        );
        assert_eq!(ids(tables.point_cgs(10140191).collect()), [10140101]);
        assert!(tables.point_cgs(0).next().is_none());
    }

    #[test]
    fn a_point_row_reads_its_chapter_and_type() {
        let json = r#"{"acceptQuest": 1900101, "chapterId": 101401, "id": 10140101,
            "pointPosId": 1, "postPointList": [10140102, 10140105], "type": "POINT_START",
            "PNBFHCILMAN": 599039708}"#;

        let row: CoopPointRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.point_type, CoopPointType::Start);
        assert_eq!(row.chapter_id, 101401);
        assert_eq!(row.accept_quest, QuestId(1900101));
        assert_eq!(row.post_point_list, [10140102, 10140105]);
    }

    fn graph() -> CoopTables {
        let point = |id, point_type, post: &[u32]| CoopPointRow {
            id,
            chapter_id: 7,
            point_type,
            post_point_list: post.to_vec(),
            ..CoopPointRow::default()
        };
        let mut middle = point(702, CoopPointType::Middle, &[791]);
        middle.accept_quest = QuestId(70201);
        middle.end_quest_list = vec![QuestId(70201), QuestId(70202)];
        let mut end = point(791, CoopPointType::End, &[]);
        end.end_main_coop = vec![7, 101];
        let points = vec![point(701, CoopPointType::Start, &[702]), middle, end];

        let quest_points = BTreeMap::from([
            (QuestId(70101), vec![701]),
            (QuestId(70201), vec![702]),
            (QuestId(70202), vec![702, 791]),
        ]);

        CoopTables {
            points: Table::from_rows("coop points", points).unwrap(),
            quest_points,
            ..CoopTables::default()
        }
    }

    #[test]
    fn the_graph_lookups_follow_the_point_rows() {
        let tables = graph();

        assert_eq!(tables.start_point(7), Some(701));
        assert_eq!(tables.start_point(8), None);
        assert!(tables.is_edge(701, 702));
        assert!(!tables.is_edge(702, 701));
        assert_eq!(tables.point_of_end_quest(QuestId(70202)), Some(702));
        assert_eq!(tables.point_of_end_quest(QuestId(1)), None);
        assert_eq!(tables.end_point(7, 101), Some(791));
        assert_eq!(tables.end_point(7, 102), None);
    }

    #[test]
    fn a_point_s_start_quest_and_its_quests_come_from_the_rows_and_the_quest_points() {
        let tables = graph();

        assert_eq!(tables.point_of_accept_quest(QuestId(70201)), Some(702));
        assert_eq!(tables.point_of_accept_quest(QuestId(0)), None);
        assert_eq!(tables.point_of_accept_quest(QuestId(70202)), None);
        assert_eq!(
            tables.quests_of_point(702),
            [QuestId(70201), QuestId(70202)]
        );
        assert_eq!(tables.quests_of_point(791), [QuestId(70202)]);
        assert!(tables.quests_of_point(1).is_empty());
    }
}
