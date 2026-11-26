use serde::Deserialize;

use crate::excel::quest::LogicType;
use crate::table::Row;

/// `RandomQuestEntranceExcelConfigData`: one weighted template of an entrance, whose id repeats.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RandomEntranceRow {
    pub id: u32,
    pub template_id: u32,
    pub weight: u32,
    pub filter_logic_type: LogicType,
    /// Padded to three in 7.2 with `None` entries, which official makes no filter of.
    pub filter_list: Vec<RandomQuestFilter>,
}

impl Row for RandomEntranceRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

/// Official `RandomQuestFilterConfig`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RandomQuestFilter {
    pub filter_type: RandomQuestFilterType,
    /// The elem pool sample type it checks, `{QuestNpcID}`.
    pub filter_factor: String,
    /// `[min, max]` plane distance on a position ring, else empty.
    pub filter_param_list: Vec<u32>,
}

/// Official `RandomQuestFilterType`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum RandomQuestFilterType {
    #[serde(rename = "RQ_FILTER_PLAYER_POS_RING")]
    PlayerPosRing,
    #[serde(rename = "RQ_FILTER_NPC")]
    Npc,
    #[serde(rename = "RQ_FILTER_PLAYER_LEVEL")]
    PlayerLevel,
    /// `RQ_FILTER_NONE`, absent or unknown: official `RandomQuestFilter::create` returns null.
    #[default]
    #[serde(other)]
    None,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entrance_reads_its_filters_under_their_named_keys() {
        let json = r#"{"filterList": [
            {"filterFactor": "{QuestRescuePos}", "filterParamList": [40, 100],
             "filterType": "RQ_FILTER_PLAYER_POS_RING"},
            {"filterFactor": "{QuestNpcID}", "filterParamList": [], "filterType": "RQ_FILTER_NPC"},
            {"filterFactor": "{PlayerLevel}", "filterParamList": [],
             "filterType": "RQ_FILTER_PLAYER_LEVEL"}],
            "filterLogicType": "LOGIC_AND", "id": 102, "templateId": 30001, "weight": 100}"#;

        let row: RandomEntranceRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.key(), row.template_id, row.weight), (102, 30001, 100));
        assert_eq!(row.filter_logic_type, LogicType::And);
        let kinds: Vec<_> = row
            .filter_list
            .iter()
            .map(|filter| filter.filter_type)
            .collect();
        assert_eq!(
            kinds,
            [
                RandomQuestFilterType::PlayerPosRing,
                RandomQuestFilterType::Npc,
                RandomQuestFilterType::PlayerLevel
            ]
        );
        assert_eq!(row.filter_list[0].filter_factor, "{QuestRescuePos}");
        assert_eq!(row.filter_list[0].filter_param_list, [40, 100]);
    }

    #[test]
    fn padding_and_unknown_filter_types_read_as_none() {
        let json = r#"{"filterList": [{"filterFactor": "", "filterParamList": []},
            {"filterType": "RQ_FILTER_NONE"}, {"filterType": "RQ_FILTER_SOMETHING_NEWER"}],
            "id": 101, "templateId": 30000, "weight": 100}"#;

        let row: RandomEntranceRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.filter_logic_type, LogicType::None);
        assert!(
            row.filter_list
                .iter()
                .all(|filter| filter.filter_type == RandomQuestFilterType::None)
        );
    }
}
