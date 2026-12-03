use open_shen_types::{ItemCount, ItemId, NpcId, QuestId};
use serde::Deserialize;
use serde::de::IgnoredAny;

use crate::excel::quest::{LogicType, QuestCond, QuestExec, drop_padding};

/// Where an accept row came from; `Curated` and `Inferred` are hand-authored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum OverlaySource {
    Official,
    FanSeed,
    /// Seen working in game, or its values confirmed by the maintainer.
    Curated,
    /// Not yet seen in game; its in-game check stays unticked until run.
    Inferred,
    /// A server-only overlay row the pack ships as extracted data.
    Extracted,
    /// Rebuilt from a recording of the official server; older packs write `Captured`.
    #[serde(alias = "Captured")]
    Recorded,
}

/// The server-only fields of one sub quest, which the client data never carries.
#[derive(Clone, Debug, PartialEq)]
pub struct AcceptData {
    pub cond_comb: LogicType,
    pub conds: Vec<QuestCond>,
    pub begin_exec: Vec<QuestExec>,
    pub source: OverlaySource,
}

/// `{"subId": 35104, "acceptCond": [..], "beginExec": [..], "source": "FanSeed"}`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct QuestAcceptRow {
    pub sub_id: QuestId,
    #[serde(default)]
    pub accept_cond_comb: LogicType,
    #[serde(default, deserialize_with = "drop_padding")]
    pub accept_cond: Vec<QuestCond>,
    #[serde(default, deserialize_with = "drop_padding")]
    pub begin_exec: Vec<QuestExec>,
    /// Server-only finish execs, run after the binout's own; official keeps one list.
    #[serde(default, deserialize_with = "drop_padding")]
    pub finish_exec: Vec<QuestExec>,
    /// Written onto the sub quest only while the binout's own comb is `LOGIC_NONE`.
    #[serde(default)]
    pub finish_cond_comb: LogicType,
    #[serde(default)]
    pub fail_cond_comb: LogicType,
    /// Official `quest_item_id_list`; written only while the binout sub quest carries none.
    #[serde(default)]
    pub gain_items: Vec<GainItem>,
    #[serde(default)]
    pub is_refresh_single_mode_only: bool,
    /// Written only while the binout sub quest lists no NPC and no place.
    #[serde(default)]
    pub exclusive_npc_list: Vec<NpcId>,
    #[serde(default)]
    pub shared_npc_list: Vec<NpcId>,
    #[serde(default)]
    pub exclusive_place_list: Vec<u32>,
    /// Written only while the binout's own is 0.
    #[serde(default)]
    pub exclusive_npc_priority: u32,
    pub source: OverlaySource,
    /// `{"acceptCond": "BinOutput/Quest"}`: the seed file of each field, for curators only.
    #[serde(default, rename = "seededFrom")]
    pub _seeded_from: IgnoredAny,
}

/// `{"itemId": 1021, "count": 1}`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct GainItem {
    pub item_id: ItemId,
    pub count: u32,
}

impl GainItem {
    pub(crate) fn to_count(&self) -> ItemCount {
        ItemCount {
            item: self.item_id,
            count: self.count,
        }
    }
}

impl QuestAcceptRow {
    pub(crate) fn into_data(self) -> (QuestId, AcceptData) {
        let data = AcceptData {
            cond_comb: self.accept_cond_comb,
            conds: self.accept_cond,
            begin_exec: self.begin_exec,
            source: self.source,
        };
        (self.sub_id, data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::excel::quest_type::{QuestCondType, QuestExecType, TypeName};

    #[test]
    fn an_accept_row_parses_and_drops_begin_exec_padding() {
        let rows: Vec<QuestAcceptRow> = serde_json::from_str(
            r#"[{"subId": 7722201, "acceptCond": [{"type": "QUEST_COND_STATE_EQUAL",
                  "param": [0, 3], "param_str": ""}],
                 "beginExec": [{"param": [], "param_str": ""}], "source": "FanSeed"},
                {"subId": 35104, "acceptCondComb": "LOGIC_OR", "finishCondComb": "LOGIC_OR",
                 "failCondComb": "LOGIC_A_AND_ETCOR", "source": "Curated"}]"#,
        )
        .unwrap();

        let [first, second] = &rows[..] else {
            panic!("two rows");
        };
        assert_eq!(first.finish_cond_comb, LogicType::None);
        assert_eq!(
            (second.finish_cond_comb, second.fail_cond_comb),
            (LogicType::Or, LogicType::AAndEtcOr)
        );
        let (id, data) = rows.into_iter().next().unwrap().into_data();
        assert_eq!(id, QuestId(7722201));
        assert_eq!(data.cond_comb, LogicType::None);
        assert_eq!(
            data.conds[0].kind,
            TypeName::Known(QuestCondType::StateEqual)
        );
        assert_eq!(data.conds[0].params, [0, 3, 0, 0, 0]);
        assert!(data.begin_exec.is_empty());
        assert_eq!(data.source, OverlaySource::FanSeed);
    }

    #[test]
    fn an_accept_row_reads_finish_execs_and_drops_their_padding() {
        let rows: Vec<QuestAcceptRow> = serde_json::from_str(
            r#"[{"subId": 2402101, "finishExec": [{"type": "QUEST_EXEC_ACTIVE_ITEM_GIVING",
                  "param": ["2402102"]}, {"param": [], "param_str": ""}], "source": "Inferred"},
                {"subId": 2402102, "source": "Inferred"}]"#,
        )
        .unwrap();

        let [giving, plain] = &rows[..] else {
            panic!("two rows");
        };
        let kinds: Vec<_> = giving.finish_exec.iter().map(|exec| &exec.kind).collect();
        assert_eq!(kinds, [&TypeName::Known(QuestExecType::ActiveItemGiving)]);
        assert_eq!(&*giving.finish_exec[0].params[0], "2402102");
        assert!(plain.finish_exec.is_empty());
    }

    #[test]
    fn gain_items_parse_and_the_seed_provenance_is_accepted() {
        let rows: Vec<QuestAcceptRow> = serde_json::from_str(
            r#"[{"subId": 35402, "acceptCond": [], "gainItems": [{"count": 1, "itemId": 1021}],
                 "source": "FanSeed", "seededFrom": {"acceptCond": "BinOutput/Quest",
                 "gainItems": "BinOutput/Quest"}}]"#,
        )
        .unwrap();

        let gain = rows[0].gain_items.iter().map(|line| line.to_count());
        assert_eq!(
            gain.collect::<Vec<_>>(),
            [ItemCount {
                item: ItemId(1021),
                count: 1
            }]
        );
    }

    #[test]
    fn an_accept_row_reads_the_single_mode_refresh_flag_and_defaults_it_off() {
        let rows: Vec<QuestAcceptRow> = serde_json::from_str(
            r#"[{"subId": 80004, "isRefreshSingleModeOnly": true, "source": "FanSeed"},
                {"subId": 80003, "source": "FanSeed"}]"#,
        )
        .unwrap();

        let flags: Vec<bool> = rows
            .iter()
            .map(|row| row.is_refresh_single_mode_only)
            .collect();
        assert_eq!(flags, [true, false]);
    }

    #[test]
    fn a_gain_item_with_an_unknown_key_is_refused() {
        let parsed = serde_json::from_str::<Vec<QuestAcceptRow>>(
            r#"[{"subId": 35402, "gainItems": [{"id": 1021, "count": 1}], "source": "FanSeed"}]"#,
        );

        assert!(parsed.is_err());
    }

    #[test]
    fn a_misspelt_comb_key_is_refused() {
        let parsed = serde_json::from_str::<Vec<QuestAcceptRow>>(
            r#"[{"subId": 35100, "finishCondcomb": "LOGIC_OR", "source": "Curated"}]"#,
        );

        assert!(parsed.is_err());
    }

    #[test]
    fn every_source_label_the_pack_writes_parses() {
        let rows: Vec<QuestAcceptRow> = serde_json::from_str(
            r#"[{"subId": 1, "source": "Official"}, {"subId": 2, "source": "FanSeed"},
                {"subId": 3, "source": "Curated"}, {"subId": 4, "source": "Inferred"},
                {"subId": 5, "source": "Extracted"}, {"subId": 6, "source": "Recorded"}]"#,
        )
        .unwrap();

        let sources: Vec<_> = rows.iter().map(|row| row.source).collect();
        let expected = [
            OverlaySource::Official,
            OverlaySource::FanSeed,
            OverlaySource::Curated,
            OverlaySource::Inferred,
            OverlaySource::Extracted,
            OverlaySource::Recorded,
        ];
        assert_eq!(sources, expected);
    }

    #[test]
    fn an_older_pack_s_label_spelling_reads_as_recorded() {
        let rows: Vec<QuestAcceptRow> =
            serde_json::from_str(r#"[{"subId": 1, "source": "Captured"}]"#).unwrap();

        assert_eq!(rows[0].source, OverlaySource::Recorded);
    }

    #[test]
    fn an_accept_row_without_a_source_is_refused() {
        let parsed = serde_json::from_str::<Vec<QuestAcceptRow>>(r#"[{"subId": 1}]"#);

        assert!(parsed.is_err());
    }

    #[test]
    fn an_unknown_source_label_is_refused_by_name() {
        let parsed =
            serde_json::from_str::<Vec<QuestAcceptRow>>(r#"[{"subId": 1, "source": "Guessed"}]"#);

        let message = parsed.unwrap_err().to_string();
        assert!(message.contains("unknown variant `Guessed`"), "{message}");
    }
}
