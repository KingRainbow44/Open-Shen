use serde::Deserialize;

use crate::table::Row;

pub(crate) const PICK_DRAFT_OVERLAY: &str = "Server/GCGPickDraft.json";

/// One card game pick draft's rules, by business type, game id and match id (0 when none).
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GcgPickDraftRow {
    pub business_type: u32,
    pub game_id: u32,
    pub match_id: u32,
    pub rounds: Vec<GcgPickRoundRow>,
    pub candidates: GcgPickCandidates,
    /// Drafts the row was read from.
    pub drafts: u32,
}

impl Row for GcgPickDraftRow {
    type Key = (u32, u32, u32);
    fn key(&self) -> (u32, u32, u32) {
        (self.business_type, self.game_id, self.match_id)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GcgPickRoundRow {
    pub round: u32,
    pub picker: GcgPicker,
    pub pick_num: u32,
    /// Absent when no recorded round showed an expire time.
    #[serde(default)]
    pub duration_s: Option<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GcgPicker {
    #[default]
    First,
    Second,
    /// A round naming no uid: both seats pick.
    Both,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GcgPickCandidates {
    pub source: GcgPickSource,
    /// Candidates one draft offers.
    pub count: u32,
    pub seen: Vec<GcgPickSeen>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GcgPickSource {
    /// `GCGPickGroupExcelConfigData` ids.
    PickGroup,
    #[default]
    Unknown,
}

/// A candidate id and how many recorded drafts offered it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GcgPickSeen {
    pub id: u32,
    pub drafts: u32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::Table;

    const SAMPLE: &str = r#"[{"businessType": 2, "gameId": 7001, "matchId": 41,
        "rounds": [{"round": 1, "picker": "first", "pickNum": 1, "durationS": 30},
            {"round": 2, "picker": "second", "pickNum": 2, "durationS": 30},
            {"round": 3, "picker": "both", "pickNum": 1}],
        "candidates": {"source": "pickGroup", "count": 6,
            "seen": [{"id": 101101, "drafts": 2}, {"id": 111503, "drafts": 1}]},
        "drafts": 3},
        {"businessType": 13, "gameId": 8101, "matchId": 0, "rounds": [],
        "candidates": {"source": "unknown", "count": 0, "seen": []}, "drafts": 1}]"#;

    fn rows(json: &str) -> Vec<GcgPickDraftRow> {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn a_draft_reads_its_rounds_and_candidates_keyed_by_business_game_and_match() {
        let table = Table::from_rows(PICK_DRAFT_OVERLAY, rows(SAMPLE)).unwrap();

        let draft = table.get((2, 7001, 41)).unwrap();
        let round = |round: u32, picker, pick_num, duration_s| GcgPickRoundRow {
            round,
            picker,
            pick_num,
            duration_s,
        };
        assert_eq!(
            draft.rounds,
            [
                round(1, GcgPicker::First, 1, Some(30)),
                round(2, GcgPicker::Second, 2, Some(30)),
                round(3, GcgPicker::Both, 1, None),
            ]
        );
        assert_eq!(draft.candidates.source, GcgPickSource::PickGroup);
        assert_eq!(draft.candidates.count, 6);
        assert_eq!(
            draft.candidates.seen[1],
            GcgPickSeen {
                id: 111503,
                drafts: 1
            }
        );
        assert_eq!(draft.drafts, 3);
        let journey = table.get((13, 8101, 0)).unwrap();
        assert_eq!(journey.candidates.source, GcgPickSource::Unknown);
    }

    #[test]
    fn two_drafts_of_one_key_are_refused() {
        let first = rows(SAMPLE).remove(0);

        assert!(Table::from_rows(PICK_DRAFT_OVERLAY, vec![first.clone(), first]).is_err());
    }

    #[test]
    fn a_draft_with_an_unknown_key_or_picker_is_refused() {
        let unknown_key = SAMPLE.replace("\"drafts\": 3", "\"drafts\": 3, \"region\": 1");
        let unknown_picker = SAMPLE.replace("\"both\"", "\"third\"");

        assert!(serde_json::from_str::<Vec<GcgPickDraftRow>>(&unknown_key).is_err());
        assert!(serde_json::from_str::<Vec<GcgPickDraftRow>>(&unknown_picker).is_err());
    }
}
