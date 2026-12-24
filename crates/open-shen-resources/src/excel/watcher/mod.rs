pub(crate) mod trigger;

use open_shen_types::{MonsterId, RewardId};
use serde::{Deserialize, Deserializer};

use super::quest_type::TypeName;
use crate::excel::watcher::trigger::WatcherTriggerType;
use crate::table::Row;

pub const TRIGGER_PARAM_COUNT: usize = 5;

/// The `triggerConfig` every watcher table row carries.
///
/// Short param lists are padded with "".
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TriggerConfig {
    #[serde(rename = "triggerType")]
    pub trigger: TypeName<WatcherTriggerType>,
    #[serde(rename = "paramList", deserialize_with = "params")]
    pub params: [Box<str>; TRIGGER_PARAM_COUNT],
}

fn params<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<[Box<str>; TRIGGER_PARAM_COUNT], D::Error> {
    let list = Vec::<Box<str>>::deserialize(deserializer)?;
    if list.len() > TRIGGER_PARAM_COUNT {
        return Err(serde::de::Error::invalid_length(
            list.len(),
            &"at most 5 trigger params",
        ));
    }

    let mut params: [Box<str>; TRIGGER_PARAM_COUNT] = Default::default();
    for (slot, param) in params.iter_mut().zip(list) {
        *slot = param;
    }

    Ok(params)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum WatcherPredicateType {
    #[default]
    #[serde(rename = "PREDICATE_NONE")]
    None,
    #[serde(rename = "PREDICATE_QUEST_FINISH")]
    QuestFinish,
    #[serde(rename = "PREDICATE_CURRENT_AVATAR")]
    CurrentAvatar,
    #[serde(rename = "PREDICATE_GCG_LEVEL")]
    GcgLevel,
    #[serde(other)]
    Unknown,
}

/// A padding entry has no `predicateType` and reads as `None`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WatcherPredicate {
    #[serde(rename = "predicateType")]
    pub kind: WatcherPredicateType,
    #[serde(rename = "paramList")]
    pub params: Vec<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GlobalWatcherRow {
    pub id: u32,
    pub predicate_configs: Vec<WatcherPredicate>,
    pub trigger_config: TriggerConfig,
    pub progress: u32,
    pub is_disuse: bool,
}

impl Row for GlobalWatcherRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `WorldWatcherConfigData`, a 7.2 open-world goal.
///
/// 3.4 has no such table.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorldWatcherRow {
    pub id: u32,
    /// Not read: no 7.2 table holds these ids.
    pub cond_id: u32,
    pub trigger_config: TriggerConfig,
    pub progress: u32,
    #[serde(rename = "rewardID")]
    pub reward_id: u32,
    pub title_text_map_hash: u32,
    pub is_disuse: bool,
    /// 7.2-only and unnamed, set on the holiday memory book's row: what it gates is unrecovered.
    #[serde(rename = "AHGCLKBLKAB")]
    pub unnamed_flag: bool,
}

impl Row for WorldWatcherRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `LocalLegendExcelConfigData`: a strong monster of the open world, listed in the
/// Valiant Chronicles.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LocalLegendRow {
    pub id: u32,
    #[serde(rename = "EHDJGFPDALB")]
    pub group: u32,
    /// Several fight together.
    pub monster_id_list: Vec<MonsterId>,
    /// World watchers, each finished one a star.
    pub watcher_id_list: Vec<u32>,
}

impl Row for LocalLegendRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `LocalLegendGroupRewardExcelConfigData`: what a legend group's stars pay.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LocalLegendRewardRow {
    pub id: u32,
    #[serde(rename = "EHDJGFPDALB")]
    pub group: u32,
    #[serde(rename = "DPGHEDCHHDE")]
    pub stars: u32,
    /// Off for a reward a later version opens.
    #[serde(rename = "PMMEDFMFNOE")]
    pub is_open: bool,
    pub reward_id: RewardId,
}

impl Row for LocalLegendRewardRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PushTipsRow {
    pub push_tips_id: u32,
    /// 0 for a tip no global watcher starts.
    pub watcher_id: u32,
    /// 0 for a tip with no reward.
    pub reward_id: u32,
    /// 0 for a tip of no group. 7 7.2 tips share group 1.
    pub group_id: u32,
}

impl Row for PushTipsRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.push_tips_id
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum CatalogType {
    #[default]
    #[serde(rename = "CATALOG_TYPE_NONE")]
    None,
    #[serde(rename = "CATALOG_TYPE_ARANARA")]
    Aranara,
    #[serde(rename = "CATALOG_TYPE_DESHRET_GUIDE")]
    DeshretGuide,
    #[serde(other)]
    Unknown,
}

impl CatalogType {
    /// The 3.4 enum's value.
    ///
    /// `None` for a name 3.4 lacks.
    pub const fn code(self) -> Option<u32> {
        match self {
            Self::None => Some(0),
            Self::Aranara => Some(1),
            Self::DeshretGuide => Some(2),
            Self::Unknown => None,
        }
    }
}

/// `CatalogExcelConfigData`: a catalog's global watchers the client mirrors.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CatalogRow {
    pub id: u32,
    #[serde(rename = "type")]
    pub kind: CatalogType,
    pub sync_watcher_list: Vec<u32>,
}

impl Row for CatalogRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_local_legend_and_its_group_reward_read_their_unnamed_columns() {
        let legend = r#"{"EHDJGFPDALB": 2, "id": 205, "monsterIdList": [25133101, 25133001],
            "watcherIdList": [100102051, 100102052, 100102053]}"#;
        let reward = r#"{"DPGHEDCHHDE": 7, "EHDJGFPDALB": 1, "PMMEDFMFNOE": true, "id": 101,
            "rewardId": 320001}"#;
        let legend: LocalLegendRow = serde_json::from_str(legend).unwrap();
        let reward: LocalLegendRewardRow = serde_json::from_str(reward).unwrap();

        assert_eq!((legend.id, legend.group), (205, 2));
        assert_eq!(
            legend.monster_id_list,
            [MonsterId(25133101), MonsterId(25133001)]
        );
        assert_eq!((reward.group, reward.stars, reward.is_open), (1, 7, true));
        assert_eq!(reward.reward_id, RewardId(320001));
    }

    #[test]
    fn a_catalog_row_reads_its_type_and_sync_watchers() {
        let json = r#"{"id": 2, "syncWatcherList": [9056, 10046], "tabList": [[109, 108]],
            "tutorialIDList": [{"pushTips": 12041, "watcher": 10046}],
            "type": "CATALOG_TYPE_DESHRET_GUIDE"}"#;
        let bare = r#"{"id": 1, "type": "CATALOG_TYPE_ARANARA"}"#;

        let row: CatalogRow = serde_json::from_str(json).unwrap();
        let aranara: CatalogRow = serde_json::from_str(bare).unwrap();

        assert_eq!(row.kind.code(), Some(2));
        assert_eq!(row.sync_watcher_list, [9056, 10046]);
        assert_eq!(aranara.kind, CatalogType::Aranara);
        assert!(aranara.sync_watcher_list.is_empty());
    }

    #[test]
    fn a_global_watcher_row_reads_its_trigger_and_predicates() {
        let json = r#"{"id": 1001, "predicateConfigs": [{"paramList": [35101, 0],
            "predicateType": "PREDICATE_QUEST_FINISH"}, {"paramList": [0]}], "progress": 1,
            "triggerConfig": {"paramList": ["LevelAbility_Combat_Watcher:watcher_test_modifier",
            "", "", "", ""], "triggerType": "TRIGGER_COMBAT_CONFIG_COMMON"}}"#;

        let row: GlobalWatcherRow = serde_json::from_str(json).unwrap();

        assert_eq!(
            row.trigger_config.trigger,
            TypeName::Known(WatcherTriggerType::CombatConfigCommon)
        );
        assert_eq!(
            &*row.trigger_config.params[0],
            "LevelAbility_Combat_Watcher:watcher_test_modifier"
        );
        assert_eq!(
            row.predicate_configs[0].kind,
            WatcherPredicateType::QuestFinish
        );
        assert_eq!(row.predicate_configs[0].params, [35101, 0]);
        assert_eq!(row.predicate_configs[1].kind, WatcherPredicateType::None);
        assert!(!row.is_disuse);
    }

    #[test]
    fn a_short_param_list_is_padded_and_an_unknown_type_kept_by_name() {
        let json = r#"{"paramList": ["104003", "1"], "triggerType": "TRIGGER_FROM_8_0"}"#;

        let config: TriggerConfig = serde_json::from_str(json).unwrap();

        assert_eq!(config.trigger, TypeName::Unknown("TRIGGER_FROM_8_0".into()));
        assert_eq!(
            config.params.each_ref().map(|param| &**param),
            ["104003", "1", "", "", ""]
        );
    }

    #[test]
    fn a_world_watcher_row_reads_its_trigger_target_and_reward() {
        let json = r#"{"condId": 1003, "id": 100001001, "progress": 1, "rewardID": 221001,
            "titleTextMapHash": 2643951166, "triggerConfig": {"paramList": ["7600341", "", "",
            ""], "triggerType": "TRIGGER_FINISH_QUEST_AND"}}"#;
        let disused = r#"{"id": 100302003, "isDisuse": true, "AHGCLKBLKAB": true}"#;

        let row: WorldWatcherRow = serde_json::from_str(json).unwrap();
        let disused: WorldWatcherRow = serde_json::from_str(disused).unwrap();

        assert_eq!(
            row.trigger_config.trigger,
            TypeName::Known(WatcherTriggerType::FinishQuestAnd)
        );
        assert_eq!(&*row.trigger_config.params[0], "7600341");
        assert_eq!(
            (row.id, row.cond_id, row.progress, row.reward_id),
            (100_001_001, 1003, 1, 221_001)
        );
        assert!(!row.is_disuse);
        assert!(disused.is_disuse && disused.unnamed_flag);
    }

    #[test]
    fn a_push_tip_without_a_watcher_reads_zero() {
        let json = r#"{"pushTipsId": 1101, "pushTipsType": "PUSH_TIPS_TUTORIAL", "tutorialId": 3}"#;

        let row: PushTipsRow = serde_json::from_str(json).unwrap();

        assert_eq!(
            (row.push_tips_id, row.watcher_id, row.reward_id),
            (1101, 0, 0)
        );
    }

    #[test]
    fn a_push_tip_reads_its_group() {
        let json = r#"{"groupId": 1, "pushTipsId": 1302, "pushTipsType": "PUSH_TIPS_TUTORIAL"}"#;

        let row: PushTipsRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.push_tips_id, row.group_id), (1302, 1));
    }
}
