use serde::Deserialize;

use crate::table::Row;

pub(crate) const PICK_DRAFT_OVERLAY: &str = "Server/GCGPickDraft.json";

/// Official `character_zone_max_size`, the most characters a fixed seat may bring.
const PICK_SEAT_CHARACTERS_MAX: u32 = 4;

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

impl GcgPickDraftRow {
    /// A draft its rounds can finish: in order, each seat ending with 1 to 4 picks of `count`.
    pub fn check(&self) -> Result<(), String> {
        if self.rounds.is_empty() {
            return Err("no rounds".to_owned());
        }
        if !self
            .rounds
            .windows(2)
            .all(|pair| pair[0].round < pair[1].round)
        {
            return Err("rounds out of `round` order".to_owned());
        }
        if self.rounds.iter().any(|round| round.pick_num == 0) {
            return Err("a round picks nothing".to_owned());
        }

        let (first, second) = (
            self.picks_of(GcgPicker::First),
            self.picks_of(GcgPicker::Second),
        );
        let per_seat = 1..=PICK_SEAT_CHARACTERS_MAX;
        if !per_seat.contains(&first) || !per_seat.contains(&second) {
            let max = PICK_SEAT_CHARACTERS_MAX;
            return Err(format!(
                "the seats pick {first} and {second}, not 1 to {max} each"
            ));
        }
        let count = self.candidates.count;
        if first.saturating_add(second) > count {
            return Err(format!(
                "{first} and {second} picks from {count} candidates"
            ));
        }

        Ok(())
    }

    fn picks_of(&self, seat: GcgPicker) -> u32 {
        self.rounds
            .iter()
            .filter(|round| round.picker == seat || round.picker == GcgPicker::Both)
            .fold(0, |picks, round| picks.saturating_add(round.pick_num))
    }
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
    /// Absent when no round in the data showed an expire time.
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

/// A candidate id and how many drafts in the data offered it.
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
        {"businessType": 13, "gameId": 8101, "matchId": 0,
        "rounds": [{"round": 1, "picker": "both", "pickNum": 3}],
        "candidates": {"source": "unknown", "count": 6, "seen": []}, "drafts": 1}]"#;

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

    fn sample() -> GcgPickDraftRow {
        rows(SAMPLE).remove(0)
    }

    #[test]
    fn a_draft_whose_rounds_can_finish_passes_the_check() {
        assert_eq!(sample().check(), Ok(()));
        assert_eq!(rows(SAMPLE)[1].check(), Ok(()));
    }

    #[test]
    fn a_draft_whose_rounds_cannot_finish_fails_the_check() {
        let mut no_rounds = sample();
        no_rounds.rounds.clear();
        let mut unordered = sample();
        unordered.rounds.swap(0, 1);
        let mut repeated = sample();
        repeated.rounds[1].round = 1;
        let mut empty_round = sample();
        empty_round.rounds[0].pick_num = 0;
        let mut too_many = sample();
        too_many.rounds[1].pick_num = 4;
        too_many.candidates.count = 9;
        let mut first_never_picks = sample();
        first_never_picks.rounds[0].picker = GcgPicker::Second;
        first_never_picks.rounds[2].picker = GcgPicker::Second;
        let mut over_count = sample();
        over_count.candidates.count = 4;

        let refused = [
            no_rounds,
            unordered,
            repeated,
            empty_round,
            too_many,
            first_never_picks,
            over_count,
        ];
        for draft in refused {
            assert!(draft.check().is_err(), "{draft:?}");
        }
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
