use open_shen_types::{MainQuestId, QuestId};
use serde::{Deserialize, Deserializer};

use crate::binout::quest::QuestShowType;
use crate::excel::quest::{LogicType, QuestExec, Typed, drop_padding};
use crate::excel::quest_type::{QuestCondType, QuestContentType, TypeName};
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

/// `RandomQuestExcelConfigData`: a template's step, its params still holding `{Name}` text.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RandomQuestRow {
    #[serde(rename = "subId")]
    pub id: QuestId,
    #[serde(rename = "mainId")]
    pub main: MainQuestId,
    pub order: u32,
    pub show_type: QuestShowType,
    pub accept_cond_comb: LogicType,
    #[serde(deserialize_with = "drop_padding")]
    pub accept_cond: Vec<RandomQuestCond>,
    pub finish_cond_comb: LogicType,
    #[serde(deserialize_with = "drop_padding")]
    pub finish_cond: Vec<RandomQuestContent>,
    pub fail_cond_comb: LogicType,
    #[serde(deserialize_with = "drop_padding")]
    pub fail_cond: Vec<RandomQuestContent>,
    #[serde(deserialize_with = "drop_padding")]
    pub begin_exec: Vec<QuestExec>,
    #[serde(deserialize_with = "drop_padding")]
    pub finish_exec: Vec<QuestExec>,
    #[serde(deserialize_with = "drop_padding")]
    pub fail_exec: Vec<QuestExec>,
    pub finish_parent: bool,
    pub fail_parent: bool,
    pub is_rewind: bool,
    /// Official: of the steps waiting on a freed exclusive NPC, the lower takes it first.
    pub exclusive_npc_priority: u32,
    /// Comma-separated NPC ids or `{Name}` text, filled like the params; absent from 7.2 rows.
    #[serde(deserialize_with = "npc_list_text")]
    pub exclusive_npc_list: Box<str>,
    #[serde(deserialize_with = "npc_list_text")]
    pub shared_npc_list: Box<str>,
}

impl Row for RandomQuestRow {
    type Key = QuestId;
    fn key(&self) -> QuestId {
        self.id
    }
}

/// Official text, one id or an id list, all read the same; null reads empty.
fn npc_list_text<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Box<str>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum NpcList {
        Text(Box<str>),
        Id(u32),
        Ids(Vec<u32>),
    }

    let text = match Option::<NpcList>::deserialize(deserializer)? {
        None => "".into(),
        Some(NpcList::Text(text)) => text,
        Some(NpcList::Id(id)) => id.to_string().into(),
        Some(NpcList::Ids(ids)) => ids
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(",")
            .into(),
    };

    Ok(text)
}

/// Official `RandomQuestCond`: `{"type": "QUEST_COND_STATE_EQUAL", "param": ["3000001", "3", ""]}`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct RandomQuestCond {
    #[serde(rename = "type")]
    pub kind: TypeName<QuestCondType>,
    #[serde(rename = "param")]
    pub params: Vec<Box<str>>,
}

/// Official `RandomQuestContent`; `count` is text too, so a placeholder can fill it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RandomQuestContent {
    #[serde(rename = "type")]
    pub kind: TypeName<QuestContentType>,
    #[serde(rename = "param")]
    pub params: Vec<Box<str>>,
    pub param_str: Box<str>,
    pub count: Box<str>,
}

impl Typed for RandomQuestCond {
    fn is_padding(&self) -> bool {
        self.kind.is_blank()
    }
}

impl Typed for RandomQuestContent {
    fn is_padding(&self) -> bool {
        self.kind.is_blank()
    }
}

/// `RandomQuestTemplateExcelConfigData`: one elem pool per placeholder group, rolled in order.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RandomTemplateRow {
    pub main_id: MainQuestId,
    /// 7.2 pads the list with a nameless, poolless elem, dropped here.
    #[serde(deserialize_with = "pooled_elems")]
    pub elem_list: Vec<RandomQuestElem>,
}

impl Row for RandomTemplateRow {
    type Key = MainQuestId;
    fn key(&self) -> MainQuestId {
        self.main_id
    }
}

/// Official `RandomQuestElem`: the placeholders one sample row of `pool_id` fills.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RandomQuestElem {
    pub name: Vec<Box<str>>,
    pub pool_id: u32,
}

fn pooled_elems<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<RandomQuestElem>, D::Error> {
    let mut elems = Vec::<RandomQuestElem>::deserialize(deserializer)?;
    elems.retain(|elem| elem.pool_id != 0);

    Ok(elems)
}

/// `RandomQuestElemPoolExcelConfigData`: one weighted sample row of a pool.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RandomElemRow {
    pub id: u32,
    pub pool_id: u32,
    pub weight: u32,
    /// 7.2 pads it to six with `{}` entries, dropped here.
    #[serde(deserialize_with = "typed_samples")]
    pub sample_list: Vec<QuestElemSample>,
}

impl Row for RandomElemRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

/// Official `QuestElemSample`: `{"type": "{QuestRescuePos}", "content": "RQ30001Pos1"}`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct QuestElemSample {
    #[serde(rename = "type")]
    pub kind: Box<str>,
    pub content: Box<str>,
}

fn typed_samples<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<QuestElemSample>, D::Error> {
    let mut samples = Vec::<QuestElemSample>::deserialize(deserializer)?;
    samples.retain(|sample| !sample.kind.is_empty());

    Ok(samples)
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

    #[test]
    fn a_random_step_keeps_its_placeholder_params_as_text() {
        let json = r#"{"acceptCond": [{"param": ["3000001", "3", ""],
            "type": "QUEST_COND_STATE_EQUAL"}, {"param": ["", "", ""]}],
            "beginExec": [{"param": ["{PatternID}", "{QuestRescuePos}", ""],
            "type": "QUEST_EXEC_CREATE_PATTERN_GROUP"}, {"param": ["", "", ""]}],
            "finishCond": [{"count": "1", "param": [""], "paramStr": "30033_fail",
            "type": "QUEST_CONTENT_LUA_NOTIFY"}, {"param": [""]}],
            "failParent": true, "finishParent": true, "mainId": 30000, "order": 2,
            "subId": 3000002}"#;

        let row: RandomQuestRow = serde_json::from_str(json).unwrap();

        assert_eq!(
            (row.key(), row.main, row.order),
            (QuestId(3000002), MainQuestId(30000), 2)
        );
        assert_eq!(row.accept_cond.len(), 1);
        assert_eq!(&*row.accept_cond[0].params[0], "3000001");
        assert_eq!(row.begin_exec.len(), 1);
        assert_eq!(&*row.begin_exec[0].params[0], "{PatternID}");
        assert_eq!(row.finish_cond.len(), 1);
        let content = &row.finish_cond[0];
        assert_eq!((&*content.param_str, &*content.count), ("30033_fail", "1"));
        assert!(row.finish_parent && row.fail_parent && !row.is_rewind);
    }

    #[test]
    fn a_random_step_reads_its_exclusive_npc_priority_and_none_reads_0() {
        let priority = |json| {
            let row: RandomQuestRow = serde_json::from_str(json).unwrap();
            row.exclusive_npc_priority
        };

        assert_eq!(
            priority(r#"{"exclusiveNpcPriority": 1100, "mainId": 30026, "subId": 3002601}"#),
            1100
        );
        assert_eq!(priority(r#"{"mainId": 30000, "subId": 3000001}"#), 0);
    }

    #[test]
    fn a_random_steps_npc_lists_read_as_text_an_id_or_ids_and_absent_or_null_reads_empty() {
        let lists = |json| {
            let row: RandomQuestRow = serde_json::from_str(json).unwrap();
            (row.exclusive_npc_list, row.shared_npc_list)
        };

        assert_eq!(
            lists(r#"{"exclusiveNpcList": "{QuestNpcID}", "sharedNpcList": "1001,1002"}"#),
            ("{QuestNpcID}".into(), "1001,1002".into())
        );
        assert_eq!(
            lists(r#"{"exclusiveNpcList": [1001, 1002], "sharedNpcList": []}"#),
            ("1001,1002".into(), "".into())
        );
        assert_eq!(
            lists(r#"{"exclusiveNpcList": 12087, "sharedNpcList": null}"#),
            ("12087".into(), "".into())
        );
        assert_eq!(lists(r#"{"subId": 3000001}"#), ("".into(), "".into()));
    }

    #[test]
    fn a_template_and_a_sample_row_drop_their_padding() {
        let template = r#"{"elemList": [{"name": ["{QuestNpcID}"], "poolId": 3000101},
            {"name": ["{PlayerLevel}", "{MonsterLevel}"], "poolId": 3000107}, {"name": []}],
            "mainId": 30001}"#;
        let sample = r#"{"id": 300010701, "poolId": 3000107, "sampleList": [
            {"content": "1,5", "type": "{PlayerLevel}"}, {"content": "1", "type": "{MonsterLevel}"},
            {}, {}], "weight": 100}"#;

        let template: RandomTemplateRow = serde_json::from_str(template).unwrap();
        let sample: RandomElemRow = serde_json::from_str(sample).unwrap();

        let pools: Vec<u32> = template.elem_list.iter().map(|elem| elem.pool_id).collect();
        assert_eq!(pools, [3000101, 3000107]);
        assert_eq!(template.elem_list[1].name.len(), 2);
        assert_eq!(
            (sample.key(), sample.pool_id, sample.weight),
            (300010701, 3000107, 100)
        );
        let kinds: Vec<&str> = sample.sample_list.iter().map(|s| &*s.kind).collect();
        assert_eq!(kinds, ["{PlayerLevel}", "{MonsterLevel}"]);
        assert_eq!(&*sample.sample_list[0].content, "1,5");
    }
}
