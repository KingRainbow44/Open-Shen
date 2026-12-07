use open_shen_types::QuestId;
use serde::Deserialize;

use crate::table::Row;

/// `QuestPlaceConfigData`: a place and the steps that use it.
///
/// Many 7.2 rows list none.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct QuestPlaceRow {
    #[serde(rename = "BBGEGEAMFIA")]
    pub id: u32,
    #[serde(rename = "IAPOABCAGGI")]
    pub quests: Vec<QuestId>,
}

impl Row for QuestPlaceRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_reads_its_scrambled_id_and_steps_and_a_bare_one_lists_none() {
        let listed = r#"{"BBGEGEAMFIA": 37210984, "IAPOABCAGGI": [7713401, 7724809]}"#;
        let bare = r#"{"BBGEGEAMFIA": 37210985}"#;

        let listed: QuestPlaceRow = serde_json::from_str(listed).unwrap();
        let bare: QuestPlaceRow = serde_json::from_str(bare).unwrap();

        assert_eq!(listed.id, 37210984);
        assert_eq!(listed.quests, [QuestId(7713401), QuestId(7724809)]);
        assert_eq!((bare.id, bare.quests.len()), (37210985, 0));
    }
}
