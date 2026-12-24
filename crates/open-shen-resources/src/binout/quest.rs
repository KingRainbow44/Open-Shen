use open_shen_types::{ItemCount, MainQuestId, NpcId, QuestId, SceneId};
use serde::{Deserialize, Deserializer};

use crate::excel::item_counts;
use crate::excel::quest::{LogicType, QuestContent, QuestExec, drop_padding};
use crate::server::quest::accept::AcceptData;
use crate::table::Row;

/// `BinOutput/Quest/<main id>.json`.
///
/// Only the sub quests are read, the main comes from the excel.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct QuestFile {
    pub id: MainQuestId,
    pub sub_quests: Vec<SubQuestRow>,
}

/// One step of a main quest.
///
/// `accept` is the `Server/QuestAccept.json` row, which 7.2 lacks.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SubQuestRow {
    #[serde(rename = "subId")]
    pub id: QuestId,
    #[serde(rename = "mainId")]
    pub main: MainQuestId,
    pub order: u32,
    pub show_type: QuestShowType,
    pub desc_text_map_hash: u32,
    pub step_desc_text_map_hash: u32,
    /// 0 for a step in no set.
    pub sub_id_set: u32,
    #[serde(skip)]
    pub accept: Option<AcceptData>,
    /// Absent from every 7.2 binout row. `Server/QuestAccept.json` fills it from older dumps.
    pub finish_cond_comb: LogicType,
    #[serde(deserialize_with = "drop_padding")]
    pub finish_cond: Vec<QuestContent>,
    pub fail_cond_comb: LogicType,
    #[serde(deserialize_with = "drop_padding")]
    pub fail_cond: Vec<QuestContent>,
    #[serde(deserialize_with = "drop_padding")]
    pub finish_exec: Vec<QuestExec>,
    #[serde(deserialize_with = "drop_padding")]
    pub fail_exec: Vec<QuestExec>,
    pub finish_parent: bool,
    pub fail_parent: bool,
    pub is_rewind: bool,
    pub is_mp_block: bool,
    pub ban_type: Option<QuestBanGroup>,
    pub guide: QuestGuide,
    /// No 7.2 binout row has it, the accept overlay does.
    #[serde(skip)]
    pub is_refresh_single_mode_only: bool,
    /// Granted on finish. 7.2 binout rows carry none, so `Server/QuestAccept.json` seeds them.
    #[serde(deserialize_with = "gain_lines")]
    pub gain_items: Vec<ItemCount>,
    /// Server-side columns 7.2 strips. `Server/QuestAccept.json` can seed all four.
    pub exclusive_npc_list: Vec<NpcId>,
    pub shared_npc_list: Vec<NpcId>,
    pub exclusive_place_list: Vec<u32>,
    pub exclusive_npc_priority: u32,
}

/// `{"type": "QUEST_GUIDE_LOCATION", "param": ["[3_5663:3030.511,439.557,3351.022]", "30"]}`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct QuestGuide {
    #[serde(rename = "type")]
    pub kind: String,
    /// A place, and the marker's radius in metres when it has one.
    #[serde(rename = "param")]
    pub params: Vec<String>,
    #[serde(rename = "guideScene")]
    pub scene_id: SceneId,
}

impl SubQuestRow {
    /// A step with no finish content that guides to a place finishes as the player gets there.
    pub fn waits_for_arrival(&self) -> bool {
        self.finish_cond.is_empty() && self.guide.names_a_place()
    }
}

impl QuestGuide {
    /// Whether the guide leads to a place on the map, not to an NPC or a gadget.
    fn names_a_place(&self) -> bool {
        let place = self.params.first().is_some_and(|place| !place.is_empty());
        self.kind == "QUEST_GUIDE_LOCATION" && place
    }
}

/// `showType`.
///
/// 7.2 writes only `QUEST_HIDDEN` and leaves shown steps without the key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum QuestShowType {
    #[default]
    #[serde(rename = "QUEST_SHOW")]
    Show,
    #[serde(rename = "QUEST_HIDDEN")]
    Hidden,
}

/// `banType`.
///
/// The 7.2 client bans joining co-op under every group while the step runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum QuestBanGroup {
    #[serde(rename = "BAN_GROUP_COMMON")]
    Common,
    #[serde(rename = "BAN_GROUP_TRANSPORT_ONLY")]
    TransportOnly,
    #[serde(rename = "BAN_GROUP_TRANSPORT_MAP")]
    TransportMap,
    #[serde(rename = "BAN_GROUP_TRANSPOR_GOTO_SCENE")]
    TransportGotoScene,
}

/// Count-0 lines are padding too, as the pack builder reads them.
///
/// Kept, they'd block the overlay.
fn gain_lines<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<ItemCount>, D::Error> {
    let mut lines = item_counts(deserializer)?;
    lines.retain(|line| line.count > 0);

    Ok(lines)
}

impl Row for SubQuestRow {
    type Key = QuestId;
    fn key(&self) -> QuestId {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::ItemId;

    use super::*;
    use crate::excel::quest_type::{QuestContentType, QuestExecType, TypeName};

    #[test]
    fn a_7_2_quest_file_parses_its_sub_quests() {
        let file: QuestFile = serde_json::from_str(
            r#"{"AKONMKIPINN": "", "id": 351, "luaPath": "Actor/Quest/AQ351", "subQuests": [
                {"BKEKBPAKKJD": "", "finishCond": [
                    {"BGHPAKBEPND": "", "param": [35100, 0], "type": "QUEST_CONTENT_FINISH_PLOT"},
                    {"BGHPAKBEPND": "", "param": [1053, 0], "type": "QUEST_CONTENT_TRIGGER_FIRE"}],
                 "isRewind": true, "mainId": 351, "order": 2, "subId": 35100},
                {"failCond": [{"BGHPAKBEPND": "", "param": [0, 0],
                               "type": "QUEST_CONTENT_TEAM_DEAD"}],
                 "failExec": [{"param": ["35100"], "type": "QUEST_EXEC_ROLLBACK_QUEST"}],
                 "finishCond": [{"BGHPAKBEPND": "", "param": [1100, 0],
                                 "type": "QUEST_CONTENT_TRIGGER_FIRE"}],
                 "finishParent": true, "isMpBlock": true, "mainId": 351, "order": 4,
                 "subId": 35101}]}"#,
        )
        .unwrap();

        assert_eq!(file.id, MainQuestId(351));

        let [first, second] = &file.sub_quests[..] else {
            panic!("two sub quests");
        };

        assert_eq!(
            (first.id, first.main, first.order),
            (QuestId(35100), file.id, 2)
        );
        assert!(first.is_rewind && !first.finish_parent);
        assert_eq!(first.finish_cond_comb, LogicType::None);
        assert_eq!(
            first.finish_cond[1].kind,
            TypeName::Known(QuestContentType::TriggerFire)
        );
        assert_eq!(first.finish_cond[0].params, [35100, 0]);

        assert!(second.finish_parent && second.is_mp_block);
        assert_eq!(
            second.fail_exec[0].kind,
            TypeName::Known(QuestExecType::RollbackQuest)
        );
        assert!(second.accept.is_none());
    }

    #[test]
    fn a_sub_quest_reads_its_description_hashes_and_0_without_them() {
        let described: SubQuestRow = serde_json::from_str(
            r#"{"subId": 103001, "mainId": 1030, "descTextMapHash": 573649119,
                "stepDescTextMapHash": 3933880845}"#,
        )
        .unwrap();
        let bare: SubQuestRow = serde_json::from_str(r#"{"subId": 35301, "mainId": 353}"#).unwrap();

        assert_eq!(
            (
                described.desc_text_map_hash,
                described.step_desc_text_map_hash
            ),
            (573649119, 3933880845)
        );
        assert_eq!(
            (bare.desc_text_map_hash, bare.step_desc_text_map_hash),
            (0, 0)
        );
    }

    #[test]
    fn a_sub_quest_reads_its_ban_group_and_none_without_one() {
        let banned: SubQuestRow = serde_json::from_str(
            r#"{"subId": 35302, "mainId": 353, "banType": "BAN_GROUP_TRANSPORT_MAP"}"#,
        )
        .unwrap();
        let plain: SubQuestRow =
            serde_json::from_str(r#"{"subId": 35301, "mainId": 353}"#).unwrap();

        assert_eq!(banned.ban_type, Some(QuestBanGroup::TransportMap));
        assert_eq!(plain.ban_type, None);
    }

    #[test]
    fn a_sub_quest_reads_its_own_gain_items_without_padding() {
        let sub: SubQuestRow = serde_json::from_str(
            r#"{"subId": 35402, "mainId": 354,
                "gainItems": [{"itemId": 1021, "count": 1}, {}, {"itemId": 1022, "count": 0}]}"#,
        )
        .unwrap();

        let gain = ItemCount { item: ItemId(1021), count: 1 };
        assert_eq!(sub.gain_items, [gain]);
    }
}
