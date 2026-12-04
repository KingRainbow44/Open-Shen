use open_shen_types::MainQuestId;
use serde::Deserialize;

use crate::table::Row;

/// `AnecdoteExcelConfigData`: an anecdote the 7.2 client draws once it is sent a state.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct AnecdoteRow {
    #[serde(alias = "EPKOBMEGGPJ")]
    pub id: u32,
    #[serde(alias = "KGJDBEKMDEE")]
    pub area_id: u32,
    /// `QuestPlaceConfigData` places, not quests: a started step holding one blocks the anecdote.
    #[serde(alias = "FPGHOMOHHKF")]
    pub places: Vec<u32>,
}

impl Row for AnecdoteRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

/// `AnecdoteAreaExcelConfigData`: an area the anecdote reply can list unlocked.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AnecdoteAreaRow {
    pub area_id: u32,
}

impl Row for AnecdoteAreaRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.area_id
    }
}

/// `AnecdoteConstExcelConfigData`: a named constant, its value a string.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct AnecdoteConstRow {
    #[serde(rename = "type")]
    pub name: String,
    pub param: String,
}

const GUIDE_PARENT_QUEST: &str = "ANECDOTE_GUIDE_PARENT_QUEST_ID";

/// The parent quest whose finish opens anecdotes; `None` when the row is absent or not a number.
pub(crate) fn guide_parent_quest(rows: &[AnecdoteConstRow]) -> Option<MainQuestId> {
    let row = rows.iter().find(|row| row.name == GUIDE_PARENT_QUEST)?;
    row.param.parse().ok().map(MainQuestId)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_anecdote_reads_its_scrambled_id_area_and_places() {
        let row = r#"{"ALMEKBFJDIM": [510680101], "ECDIFCLEPAI": 3, "EPKOBMEGGPJ": 106801,
            "FPGHOMOHHKF": [30040784, 307, 300404, 300406], "GFNPFMJFEGA": [1521, 9878],
            "KGJDBEKMDEE": 1, "PGAPDBFFKAA": 1521}"#;

        let row: AnecdoteRow = serde_json::from_str(row).unwrap();

        assert_eq!((row.key(), row.area_id), (106801, 1));
        assert_eq!(row.places, [30040784, 307, 300404, 300406]);
    }

    #[test]
    fn the_guide_parent_quest_reads_its_constant_and_skips_a_missing_or_bad_one() {
        let rows = r#"[{"param": "48", "type": "ANECDOTE_WISH_CD"},
            {"param": "72738", "type": "ANECDOTE_GUIDE_PARENT_QUEST_ID"}]"#;
        let rows: Vec<AnecdoteConstRow> = serde_json::from_str(rows).unwrap();
        let bad = [AnecdoteConstRow {
            name: GUIDE_PARENT_QUEST.into(),
            param: "x".into(),
        }];

        assert_eq!(guide_parent_quest(&rows), Some(MainQuestId(72738)));
        assert_eq!(guide_parent_quest(&rows[..1]), None);
        assert_eq!(guide_parent_quest(&bad), None);
    }

    #[test]
    fn an_anecdote_area_reads_its_area_id() {
        let row = r#"{"areaId": 2, "areaNameTextMapHash": 3422404573}"#;

        let row: AnecdoteAreaRow = serde_json::from_str(row).unwrap();

        assert_eq!(row.key(), 2);
    }
}
