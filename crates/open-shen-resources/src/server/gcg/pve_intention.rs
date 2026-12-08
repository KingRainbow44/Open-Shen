use serde::Deserialize;

use crate::table::Row;

pub(crate) const PVE_INTENTION_OVERLAY: &str = "Server/Gcg/PveIntention.json";

/// A PvE monster's server-only intention for one round.
///
/// `character_index` is its starting slot.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GcgPveIntentionRow {
    pub game_id: u32,
    pub round: u32,
    pub character_index: u32,
    pub skill_ids: Vec<u32>,
}

impl Row for GcgPveIntentionRow {
    type Key = (u32, u32, u32);
    fn key(&self) -> (u32, u32, u32) {
        (self.game_id, self.round, self.character_index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::Table;

    fn rows(json: &str) -> Vec<GcgPveIntentionRow> {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn intentions_key_by_game_round_and_slot() {
        let rows = rows(
            r#"[{"gameId": 60111, "round": 1, "characterIndex": 0, "skillIds": [33021]},
                {"gameId": 60111, "round": 1, "characterIndex": 1, "skillIds": [33031, 33032]}]"#,
        );

        let table = Table::from_rows(PVE_INTENTION_OVERLAY, rows).unwrap();

        let row = table.get((60111, 1, 1)).unwrap();
        assert_eq!(row.skill_ids, [33031, 33032]);
    }

    #[test]
    fn two_intentions_for_one_slot_and_round_are_refused() {
        let rows = rows(
            r#"[{"gameId": 60111, "round": 2, "characterIndex": 0, "skillIds": [33021]},
                {"gameId": 60111, "round": 2, "characterIndex": 0, "skillIds": [33022]}]"#,
        );

        assert!(Table::from_rows(PVE_INTENTION_OVERLAY, rows).is_err());
    }

    #[test]
    fn an_intention_with_an_unknown_key_is_refused() {
        let parsed = serde_json::from_str::<GcgPveIntentionRow>(
            r#"{"gameId": 1, "round": 1, "characterIndex": 0, "skillIds": [], "cardId": 3302}"#,
        );

        assert!(parsed.is_err());
    }
}
