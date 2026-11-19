use std::collections::BTreeMap;

use open_shen_types::MainQuestId;
use serde::{Deserialize, Deserializer};

use crate::table::{Row, Table};

/// `InferencePageExcelConfigData`: one Sumeru deduction page of a parent quest.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InferencePageRow {
    pub page_id: u32,
    pub parent_quest_id: MainQuestId,
}

/// `InferenceWordExcelConfigData`; `unlockCond` is not read, as official's server never reads it.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InferenceWordRow {
    pub word_id: u32,
    pub page_id: u32,
    pub default_unlock: bool,
    pub is_can_interpret: bool,
    pub is_can_associate: bool,
    #[serde(deserialize_with = "actions")]
    pub interpret_action: Vec<InferenceAction>,
    #[serde(deserialize_with = "actions")]
    pub associate_action: Vec<InferenceAction>,
    /// 7.2's list form of 3.4's `associateWordId`; the client checks a link against it.
    #[serde(rename = "JMNFMDPLDLI")]
    pub associate_words: Vec<u32>,
}

/// `InferenceConclusionExcelConfigData`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InferenceConclusionRow {
    pub conclusion_id: u32,
    pub word_list: Vec<u32>,
}

/// `{"type": "INFERENCE_ACTION_UNLOCK_WORD", "param": "100106"}`, padded with `{}`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct InferenceAction {
    #[serde(rename = "type")]
    pub kind: InferenceActionType,
    pub param: Box<str>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum InferenceActionType {
    #[default]
    #[serde(rename = "INFERENCE_ACTION_NONE")]
    None,
    #[serde(rename = "INFERENCE_ACTION_UNLOCK_WORD")]
    UnlockWord,
    #[serde(other)]
    Unknown,
}

fn actions<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<InferenceAction>, D::Error> {
    let entries = Vec::<InferenceAction>::deserialize(deserializer)?;
    Ok(entries
        .into_iter()
        .filter(|action| action.kind != InferenceActionType::None)
        .collect())
}

impl Row for InferencePageRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.page_id
    }
}

impl Row for InferenceWordRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.word_id
    }
}

impl Row for InferenceConclusionRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.conclusion_id
    }
}

/// The three tables plus official `InferenceExcelConfigMgr`'s lookups, each list ascending.
#[derive(Debug, Default)]
pub struct InferenceTables {
    pub pages: Table<InferencePageRow>,
    pub words: Table<InferenceWordRow>,
    pub conclusions: Table<InferenceConclusionRow>,
    pages_of: BTreeMap<MainQuestId, Vec<u32>>,
    words_of: BTreeMap<u32, Vec<u32>>,
    conclusion_of: BTreeMap<u32, u32>,
}

impl InferenceTables {
    pub fn new(
        pages: Table<InferencePageRow>,
        words: Table<InferenceWordRow>,
        conclusions: Table<InferenceConclusionRow>,
    ) -> Self {
        let mut pages_of: BTreeMap<MainQuestId, Vec<u32>> = BTreeMap::new();
        for page in pages.iter() {
            pages_of
                .entry(page.parent_quest_id)
                .or_default()
                .push(page.page_id);
        }
        let mut words_of: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        for word in words.iter() {
            words_of.entry(word.page_id).or_default().push(word.word_id);
        }
        let conclusion_of = conclusions
            .iter()
            .flat_map(|row| row.word_list.iter().map(|&word| (word, row.conclusion_id)))
            .collect();

        Self {
            pages,
            words,
            conclusions,
            pages_of,
            words_of,
            conclusion_of,
        }
    }

    /// Official `parent_quest_to_page_map`.
    pub fn pages_of(&self, main: MainQuestId) -> &[u32] {
        self.pages_of.get(&main).map_or(&[], Vec::as_slice)
    }

    /// Official `page_to_word_map`.
    pub fn words_of(&self, page: u32) -> &[u32] {
        self.words_of.get(&page).map_or(&[], Vec::as_slice)
    }

    /// Official `word_to_conclusion_map`.
    pub fn conclusion_of(&self, word: u32) -> Option<u32> {
        self.conclusion_of.get(&word).copied()
    }

    /// Official `word_to_parent_quest_map`, through the word's page.
    pub fn parent_of(&self, word: u32) -> Option<MainQuestId> {
        let page = self.words.get(word)?.page_id;
        Some(self.pages.get(page)?.parent_quest_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(word_id: u32, page_id: u32) -> InferenceWordRow {
        InferenceWordRow {
            word_id,
            page_id,
            ..InferenceWordRow::default()
        }
    }

    #[test]
    fn a_word_row_reads_its_actions_and_associate_list_without_padding() {
        let json = r#"{"wordId": 100101, "pageId": 1001, "defaultUnlock": true,
            "isCanInterpret": true, "isCanAssociate": true, "JMNFMDPLDLI": [100104],
            "associateAction": [{"param": "100106", "type": "INFERENCE_ACTION_UNLOCK_WORD"}, {}],
            "interpretAction": [{}, {}], "unlockCond": [{}]}"#;

        let row: InferenceWordRow = serde_json::from_str(json).unwrap();

        assert!(row.default_unlock && row.is_can_interpret && row.is_can_associate);
        assert_eq!(row.associate_words, [100104]);
        assert!(row.interpret_action.is_empty());
        assert_eq!(
            row.associate_action,
            [InferenceAction {
                kind: InferenceActionType::UnlockWord,
                param: "100106".into()
            }]
        );
    }

    #[test]
    fn the_lookups_follow_pages_words_and_conclusions() {
        let pages = vec![
            InferencePageRow {
                page_id: 1002,
                parent_quest_id: MainQuestId(3009),
            },
            InferencePageRow {
                page_id: 1001,
                parent_quest_id: MainQuestId(3009),
            },
        ];
        let words = vec![word(100102, 1001), word(100101, 1001), word(100201, 1002)];
        let conclusions = vec![InferenceConclusionRow {
            conclusion_id: 100101,
            word_list: vec![100102],
        }];

        let tables = InferenceTables::new(
            Table::from_rows("pages", pages).unwrap(),
            Table::from_rows("words", words).unwrap(),
            Table::from_rows("conclusions", conclusions).unwrap(),
        );

        assert_eq!(tables.pages_of(MainQuestId(3009)), [1001, 1002]);
        assert_eq!(tables.words_of(1001), [100101, 100102]);
        assert_eq!(tables.conclusion_of(100102), Some(100101));
        assert_eq!(tables.conclusion_of(100101), None);
        assert_eq!(tables.parent_of(100201), Some(MainQuestId(3009)));
        assert_eq!(tables.parent_of(999), None);
    }
}
