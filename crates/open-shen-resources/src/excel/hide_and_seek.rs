//! The hide and seek tables behind its activity and multistage play.

use open_shen_types::{GroupId, SceneId};
use serde::Deserialize;

use crate::error::PackError;
use crate::pack::PackDir;
use crate::table::{Row, Table};

const MAP_EXCEL: &str = "ExcelBinOutput/HideAndSeekMatchExcelConfigData.json";
const SKILL_EXCEL: &str = "ExcelBinOutput/HideAndSeekSkillExcelConfigData.json";
const BASIC_EXCEL: &str = "ExcelBinOutput/ActivityHideAndSeekBasicConfigData.json";
const V4_SKILL_EXCEL: &str = "ExcelBinOutput/HideAndSeekV4SkillExcelConfigData.json";

/// Official `HIDE_AND_SEEK_SKILL_CATEGORY`, also a player's camp in a play.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
pub enum HideAndSeekCamp {
    #[serde(
        rename = "HIDE_AND_SEEK_SKILL_CATEGORY_HUNTER",
        alias = "HIDE_AND_SEEK_V4_SKILL_CATEGORY_HUNTER"
    )]
    Hunter,
    #[serde(
        rename = "HIDE_AND_SEEK_SKILL_CATEGORY_PREY",
        alias = "HIDE_AND_SEEK_V4_SKILL_CATEGORY_PREY"
    )]
    Prey,
    #[serde(rename = "HIDE_AND_SEEK_SKILL_CATEGORY_GHOST")]
    Ghost,
    #[default]
    #[serde(other)]
    Other,
}

/// Official `HIDE_AND_SEEK_SKILL_SUB_CATEGORY`, the slot a skill fills.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
pub enum HideAndSeekSlot {
    #[serde(
        rename = "HIDE_AND_SEEK_SKILL_SUB_CATEGORY_COMMON",
        alias = "HIDE_AND_SEEK_V4_SKILL_SUB_CATEGORY_COMMON"
    )]
    Common,
    #[serde(
        rename = "HIDE_AND_SEEK_SKILL_SUB_CATEGORY_SKILL1",
        alias = "HIDE_AND_SEEK_V4_SKILL_SUB_CATEGORY_SKILL1"
    )]
    Skill1,
    #[serde(
        rename = "HIDE_AND_SEEK_SKILL_SUB_CATEGORY_SKILL2",
        alias = "HIDE_AND_SEEK_V4_SKILL_SUB_CATEGORY_SKILL2"
    )]
    Skill2,
    #[default]
    #[serde(other)]
    Other,
}

impl HideAndSeekSlot {
    /// Official `getPersonal*SkillVec` order.
    pub const PERSONAL: [Self; 3] = [Self::Common, Self::Skill1, Self::Skill2];
}

/// Official `MatchLimitType`; an empty cond slot reads `None`.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
pub enum MatchLimit {
    #[default]
    #[serde(rename = "MATCH_LIMIT_TYPE_NONE")]
    None,
    #[serde(rename = "MATCH_LIMIT_TYPE_MAP_UNLOCK")]
    MapUnlock,
    #[serde(rename = "MATCH_LIMIT_TYPE_QUEST_FINISH")]
    QuestFinish,
    /// A type official does not know, which its checks count as unmet.
    #[serde(other)]
    Unknown,
}

/// Official `MatchCond`: a map unlock names a scene area, a quest finish a quest.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct MatchCond {
    #[serde(rename = "type")]
    pub limit: MatchLimit,
    pub param: u32,
}

/// `HideAndSeekMatchExcelConfigData`, one map: official `HideAndSeekMapConfig`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HideAndSeekMapRow {
    pub id: u32,
    #[serde(rename = "galleryID")]
    pub gallery_id: u32,
    pub group_id: GroupId,
    pub scene_id: SceneId,
    /// Seconds of the prepare, pick, hide, seek and settle stages.
    pub duration_list: Vec<u32>,
    /// Config ids of the group's `points`: the hunter's born point first, then each hider's.
    pub transport_point_list: Vec<u32>,
    /// Official `MatchLimitExcelConfig`'s conds: the map is a match limit of the same id.
    pub cond: Vec<MatchCond>,
}

impl Row for HideAndSeekMapRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `HideAndSeekSkillExcelConfigData`, and the 7.2 `HideAndSeekV4SkillExcelConfigData` rows.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HideAndSeekSkillRow {
    pub id: u32,
    pub skill_category: HideAndSeekCamp,
    pub skill_sub_category: HideAndSeekSlot,
    pub is_default: bool,
    #[serde(rename = "skillID")]
    pub skill_id: u32,
    /// Server-only: the pack seeds the 3.4 table's from official's rows (079).
    pub gallery_ability_group_index: Option<u32>,
}

impl Row for HideAndSeekSkillRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ActivityHideAndSeekBasicConfigData`, one per hide and seek activity.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HideAndSeekBasicRow {
    pub id: u32,
    #[serde(rename = "activityID")]
    pub activity_id: u32,
    pub skill_list: Vec<u32>,
    /// Official `HideAndSeekDetailConfig::map_set`.
    pub map_list: Vec<u32>,
}

impl Row for HideAndSeekBasicRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Debug, Default)]
pub struct HideAndSeekTables {
    pub maps: Table<HideAndSeekMapRow>,
    pub skills: Table<HideAndSeekSkillRow>,
    pub basics: Table<HideAndSeekBasicRow>,
    pub v4_skills: Table<HideAndSeekSkillRow>,
}

impl HideAndSeekTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            maps: super::activity::table(pack, MAP_EXCEL, errors),
            skills: zero_unseeded(super::activity::table(pack, SKILL_EXCEL, errors)),
            basics: super::activity::table(pack, BASIC_EXCEL, errors),
            v4_skills: super::activity::table(pack, V4_SKILL_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 4] {
        [
            self.maps.len(),
            self.skills.len(),
            self.basics.len(),
            self.v4_skills.len(),
        ]
    }

    pub fn basic_of_activity(&self, activity_id: u32) -> Option<&HideAndSeekBasicRow> {
        self.basics
            .iter()
            .find(|row| row.activity_id == activity_id)
    }

    /// Official `getDefaultSkillConfigId`: the activity's first default skill of that camp and slot.
    pub fn default_skill(
        &self,
        activity_id: u32,
        camp: HideAndSeekCamp,
        slot: HideAndSeekSlot,
    ) -> Option<u32> {
        let basic = self.basic_of_activity(activity_id)?;
        let is_default = |id: &&u32| {
            self.skills.get(**id).is_some_and(|skill| {
                skill.is_default && skill.skill_category == camp && skill.skill_sub_category == slot
            })
        };
        basic.skill_list.iter().find(is_default).copied()
    }

    /// The v4 table's first default of that camp and slot, in id order.
    pub fn v4_default_skill(&self, camp: HideAndSeekCamp, slot: HideAndSeekSlot) -> Option<u32> {
        self.v4_skills
            .iter()
            .find(|skill| {
                skill.is_default && skill.skill_category == camp && skill.skill_sub_category == slot
            })
            .map(|skill| skill.id)
    }
}

/// Official `getSkillGalleryIndex` reads 0 for an unlisted skill; a seeded pack may leave 0 out.
fn zero_unseeded(skills: Table<HideAndSeekSkillRow>) -> Table<HideAndSeekSkillRow> {
    let seeded = skills
        .iter()
        .any(|skill| skill.gallery_ability_group_index.is_some());
    if !seeded {
        return skills;
    }

    let rows = skills
        .iter()
        .map(|skill| HideAndSeekSkillRow {
            gallery_ability_group_index: Some(skill.gallery_ability_group_index.unwrap_or(0)),
            ..skill.clone()
        })
        .collect();
    Table::from_rows(SKILL_EXCEL, rows).expect("the rows keep the keys of a loaded table")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skill(
        id: u32,
        camp: HideAndSeekCamp,
        slot: HideAndSeekSlot,
        is_default: bool,
    ) -> HideAndSeekSkillRow {
        HideAndSeekSkillRow {
            id,
            skill_category: camp,
            skill_sub_category: slot,
            is_default,
            skill_id: 0,
            gallery_ability_group_index: None,
        }
    }

    fn tables() -> HideAndSeekTables {
        use HideAndSeekCamp::{Hunter, Prey};
        use HideAndSeekSlot::{Common, Skill1};

        let skills = vec![
            skill(1, Hunter, Common, true),
            skill(2, Hunter, Common, false),
            skill(3, Hunter, Skill1, true),
            skill(7, Prey, Common, true),
            skill(11, Hunter, Common, true),
        ];
        let basic = |id, activity_id, skill_list: &[u32]| HideAndSeekBasicRow {
            id,
            activity_id,
            skill_list: skill_list.to_vec(),
            map_list: Vec::new(),
        };
        let basics = vec![
            basic(1, 5023, &[1, 2, 3, 7]),
            basic(2, 5111, &[2, 3, 7, 11]),
        ];
        HideAndSeekTables {
            skills: Table::from_rows(SKILL_EXCEL, skills).unwrap(),
            basics: Table::from_rows(BASIC_EXCEL, basics).unwrap(),
            ..HideAndSeekTables::default()
        }
    }

    #[test]
    fn the_rows_read_their_7_2_shapes() {
        let map = r#"{"cond": [{"param": 3, "type": "MATCH_LIMIT_TYPE_MAP_UNLOCK"}, {}],
            "durationList": [10, 70, 40, 240, 20], "galleryID": 7055, "groupId": 133002118,
            "id": 1001039, "sceneId": 3, "transportPointList": [118077, 118078, 118079, 118080]}"#;
        let skill = r#"{"id": 9, "isDefault": true, "order": 100, "skillID": 20500,
            "skillCategory": "HIDE_AND_SEEK_SKILL_CATEGORY_PREY",
            "skillSubCategory": "HIDE_AND_SEEK_SKILL_SUB_CATEGORY_SKILL1"}"#;
        let basic = r#"{"activityID": 5111, "draftID": 3001, "id": 2, "matchID": 1001,
            "mapList": [1001039], "skillList": [2, 3, 4]}"#;

        let map: HideAndSeekMapRow = serde_json::from_str(map).unwrap();
        let skill: HideAndSeekSkillRow = serde_json::from_str(skill).unwrap();
        let basic: HideAndSeekBasicRow = serde_json::from_str(basic).unwrap();

        assert_eq!(
            (map.id, map.gallery_id, map.group_id, map.scene_id),
            (1001039, 7055, GroupId(133002118), SceneId(3))
        );
        assert_eq!(map.duration_list, [10, 70, 40, 240, 20]);
        assert_eq!(map.transport_point_list, [118077, 118078, 118079, 118080]);
        let unlock = MatchCond {
            limit: MatchLimit::MapUnlock,
            param: 3,
        };
        assert_eq!(map.cond, [unlock, MatchCond::default()]);
        assert_eq!(
            (skill.id, skill.skill_category, skill.skill_sub_category),
            (9, HideAndSeekCamp::Prey, HideAndSeekSlot::Skill1)
        );
        assert!(skill.is_default);
        assert_eq!(skill.skill_id, 20500);
        assert_eq!(skill.gallery_ability_group_index, None);
        assert_eq!((basic.id, basic.activity_id), (2, 5111));
        assert_eq!(basic.skill_list, [2, 3, 4]);
        assert_eq!(basic.map_list, [1001039]);
    }

    #[test]
    fn a_map_cond_reads_its_quest_finish_and_an_unknown_type_apart_from_none() {
        let cond = r#"[{"param": 201310, "type": "MATCH_LIMIT_TYPE_QUEST_FINISH"},
            {"param": 4, "type": "MATCH_LIMIT_TYPE_LATER"}, {"type": "MATCH_LIMIT_TYPE_NONE"}]"#;

        let cond: Vec<MatchCond> = serde_json::from_str(cond).unwrap();

        let finish = MatchCond {
            limit: MatchLimit::QuestFinish,
            param: 201310,
        };
        let later = MatchCond {
            limit: MatchLimit::Unknown,
            param: 4,
        };
        assert_eq!(cond, [finish, later, MatchCond::default()]);
    }

    #[test]
    fn a_seeded_skill_row_reads_its_gallery_index() {
        let skill = r#"{"id": 3, "isDefault": true, "skillID": 20411, "galleryAbilityGroupIndex": 0,
            "skillCategory": "HIDE_AND_SEEK_SKILL_CATEGORY_HUNTER",
            "skillSubCategory": "HIDE_AND_SEEK_SKILL_SUB_CATEGORY_SKILL1"}"#;

        let skill: HideAndSeekSkillRow = serde_json::from_str(skill).unwrap();

        assert_eq!((skill.id, skill.skill_id), (3, 20411));
        assert_eq!(skill.gallery_ability_group_index, Some(0));
    }

    #[test]
    fn once_one_skill_carries_a_gallery_index_the_unseeded_ones_read_0() {
        use HideAndSeekCamp::Hunter;
        use HideAndSeekSlot::Common;
        let seeded = HideAndSeekSkillRow {
            gallery_ability_group_index: Some(5),
            ..skill(2, Hunter, Common, false)
        };
        let skills = vec![skill(1, Hunter, Common, true), seeded];
        let skills = zero_unseeded(Table::from_rows(SKILL_EXCEL, skills).unwrap());
        let unseeded = vec![skill(1, Hunter, Common, true)];
        let unseeded = zero_unseeded(Table::from_rows(SKILL_EXCEL, unseeded).unwrap());

        let index = |skills: &Table<HideAndSeekSkillRow>, id| {
            skills.get(id).unwrap().gallery_ability_group_index
        };
        assert_eq!(index(&skills, 1), Some(0));
        assert_eq!(index(&skills, 2), Some(5));
        assert_eq!(index(&unseeded, 1), None);
    }

    #[test]
    fn the_v4_skill_rows_read_their_7_2_shapes() {
        let hunter = r#"{"id": 4, "isDefault": true, "order": 100, "skillID": 20539,
            "skillCategory": "HIDE_AND_SEEK_V4_SKILL_CATEGORY_HUNTER",
            "skillSubCategory": "HIDE_AND_SEEK_V4_SKILL_SUB_CATEGORY_SKILL1"}"#;
        let prey = r#"{"id": 9, "order": 30, "skillID": 20523,
            "skillCategory": "HIDE_AND_SEEK_V4_SKILL_CATEGORY_PREY",
            "skillSubCategory": "HIDE_AND_SEEK_V4_SKILL_SUB_CATEGORY_COMMON"}"#;

        let hunter: HideAndSeekSkillRow = serde_json::from_str(hunter).unwrap();
        let prey: HideAndSeekSkillRow = serde_json::from_str(prey).unwrap();

        assert_eq!(
            (hunter.id, hunter.skill_category, hunter.skill_sub_category),
            (4, HideAndSeekCamp::Hunter, HideAndSeekSlot::Skill1)
        );
        assert!(hunter.is_default);
        assert_eq!(
            (prey.id, prey.skill_category, prey.skill_sub_category),
            (9, HideAndSeekCamp::Prey, HideAndSeekSlot::Common)
        );
        assert!(!prey.is_default);
    }

    #[test]
    fn a_v4_default_skill_is_the_tables_first_default_by_camp_and_slot() {
        use HideAndSeekCamp::{Hunter, Prey};
        use HideAndSeekSlot::{Common, Skill1, Skill2};
        let v4_skills = vec![
            skill(1, Hunter, Common, false),
            skill(2, Hunter, Common, true),
            skill(3, Hunter, Common, true),
            skill(8, Prey, Common, true),
            skill(10, Prey, Skill1, true),
        ];
        let tables = HideAndSeekTables {
            v4_skills: Table::from_rows(V4_SKILL_EXCEL, v4_skills).unwrap(),
            ..tables()
        };

        assert_eq!(tables.v4_default_skill(Hunter, Common), Some(2));
        assert_eq!(tables.v4_default_skill(Prey, Common), Some(8));
        assert_eq!(tables.v4_default_skill(Prey, Skill1), Some(10));
        assert_eq!(tables.v4_default_skill(Hunter, Skill2), None);
    }

    #[test]
    fn a_default_skill_is_the_first_default_of_the_activity_list_by_camp_and_slot() {
        use HideAndSeekCamp::{Ghost, Hunter, Prey};
        use HideAndSeekSlot::{Common, Skill1, Skill2};
        let tables = tables();

        assert_eq!(tables.default_skill(5023, Hunter, Common), Some(1));
        assert_eq!(tables.default_skill(5111, Hunter, Common), Some(11));
        assert_eq!(tables.default_skill(5111, Hunter, Skill1), Some(3));
        assert_eq!(tables.default_skill(5111, Prey, Common), Some(7));
        assert_eq!(tables.default_skill(5111, Prey, Skill2), None);
        assert_eq!(tables.default_skill(5111, Ghost, Common), None);
        assert_eq!(tables.default_skill(5099, Hunter, Common), None);
        assert_eq!(tables.basic_of_activity(5111).map(|row| row.id), Some(2));
    }
}
