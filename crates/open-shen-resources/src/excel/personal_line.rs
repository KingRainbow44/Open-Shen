use open_shen_types::{ChapterId, QuestId};
use serde::Deserialize;

use crate::table::Row;

/// `PersonalLineExcelConfigData`: the fields the personal line component reads.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PersonalLineRow {
    pub id: u32,
    pub chapter_id: ChapterId,
    pub pre_quest_id: Vec<QuestId>,
    pub start_quest_id: QuestId,
    /// `"2026-06-09 18:00:00"`, region time.
    ///
    /// Blank on lines open from the start.
    pub start_time: String,
}

impl Row for PersonalLineRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_personal_line_row_reads_its_chapter_and_quests() {
        let json = r#"{"avatarId": 10000029, "chapterId": 2009, "id": 1,
            "preQuestId": [45406, 46618], "sortOrder": 1, "startQuestId": 1020001,
            "startTime": "2026-06-09 18:00:00",
            "AGJJINOIMBI": 863884494331522666, "DLOIAFFDLDK": 15403434597812853216}"#;

        let row: PersonalLineRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.chapter_id, ChapterId(2009));
        assert_eq!(row.pre_quest_id, [QuestId(45406), QuestId(46618)]);
        assert_eq!(row.start_quest_id, QuestId(1020001));
        assert_eq!(row.start_time, "2026-06-09 18:00:00");
    }
}
