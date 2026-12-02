use serde::Deserialize;

use crate::error::PackError;
use crate::table::{Row, Table};

/// `{"challengeId": 202, "counts": [{"event": "GADGET_STATE", "param": 70211111, "state": 102}]}`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChallengeCountRow {
    pub challenge_id: u32,
    pub counts: Vec<ChallengeCount>,
}

/// One event that raises the challenge's count by one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChallengeCount {
    pub event: ChallengeCountEvent,
    /// The monster id of `MONSTER_DIE`, else the gadget id.
    pub param: u32,
    /// The gadget's new state; only `GADGET_STATE` has one.
    #[serde(default)]
    pub state: Option<u32>,
    /// A member of a group other than the challenge's own counts, never one of its own.
    #[serde(default)]
    pub other_group: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ChallengeCountEvent {
    MonsterDie,
    GadgetDie,
    GadgetState,
}

impl Row for ChallengeCountRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.challenge_id
    }
}

/// A row without counts, or a `state` missing on `GADGET_STATE` or set elsewhere, fails the load.
pub(crate) fn challenge_counts(
    path: &str,
    rows: Vec<ChallengeCountRow>,
) -> Result<Table<ChallengeCountRow>, PackError> {
    for (row, challenge) in rows.iter().enumerate() {
        let message = if challenge.counts.is_empty() {
            "a challenge needs at least one count"
        } else if challenge.counts.iter().any(misplaced_state) {
            "only GADGET_STATE takes a state, and it needs one"
        } else {
            continue;
        };
        let path = path.to_owned();
        return Err(PackError::Invalid {
            path,
            row,
            message: message.to_owned(),
        });
    }

    Table::from_rows(path, rows)
}

fn misplaced_state(count: &ChallengeCount) -> bool {
    (count.event == ChallengeCountEvent::GadgetState) != count.state.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATH: &str = "Server/ChallengeCount.json";

    fn counts(json: &str) -> Result<Table<ChallengeCountRow>, PackError> {
        challenge_counts(PATH, serde_json::from_str(json).unwrap())
    }

    #[test]
    fn challenge_count_rows_are_keyed_by_challenge_id() {
        let json = r#"[
            {"challengeId": 202, "counts": [
                {"event": "GADGET_STATE", "param": 70211111, "state": 102},
                {"event": "GADGET_DIE", "param": 70220005}]},
            {"challengeId": 5005008, "counts": [
                {"event": "MONSTER_DIE", "param": 28030717, "otherGroup": true}]}
        ]"#;
        let table = counts(json).unwrap();

        let state = ChallengeCount {
            event: ChallengeCountEvent::GadgetState,
            param: 70211111,
            state: Some(102),
            other_group: false,
        };
        let died = ChallengeCount {
            event: ChallengeCountEvent::GadgetDie,
            param: 70220005,
            state: None,
            other_group: false,
        };
        assert_eq!(table.get(202).unwrap().counts, [state, died]);
        let other = table.get(5005008).unwrap().counts[0];
        assert_eq!(other.event, ChallengeCountEvent::MonsterDie);
        assert!(other.other_group);
        assert!(table.get(1).is_none());
    }

    #[test]
    fn a_challenge_count_with_a_field_the_resource_lacks_is_refused() {
        let json = r#"{"challengeId": 1, "counts": [], "groupId": 3}"#;
        let error = serde_json::from_str::<ChallengeCountRow>(json).unwrap_err();
        assert!(error.to_string().contains("groupId"), "{error}");

        let json = r#"{"event": "GADGET_DIE", "param": 1, "configId": 3}"#;
        let error = serde_json::from_str::<ChallengeCount>(json).unwrap_err();
        assert!(error.to_string().contains("configId"), "{error}");
    }

    #[test]
    fn a_row_without_counts_fails_the_load() {
        let json = r#"[{"challengeId": 1, "counts": [{"event": "GADGET_DIE", "param": 5}]},
            {"challengeId": 2, "counts": []}]"#;
        let error = counts(json).unwrap_err();
        assert!(
            matches!(&error, PackError::Invalid { path, row: 1, .. } if path == PATH),
            "{error:?}"
        );
    }

    #[test]
    fn a_state_belongs_to_gadget_state_alone() {
        let missing = r#"[{"challengeId": 1, "counts": [{"event": "GADGET_STATE", "param": 5}]}]"#;
        let stray = r#"[{"challengeId": 1, "counts": [
            {"event": "MONSTER_DIE", "param": 5, "state": 201}]}]"#;
        for json in [missing, stray] {
            let error = counts(json).unwrap_err();
            assert!(
                matches!(&error, PackError::Invalid { row: 0, .. }),
                "{error:?}"
            );
        }
    }

    #[test]
    fn a_challenge_listed_twice_fails_the_load() {
        let json = r#"[{"challengeId": 7, "counts": [{"event": "GADGET_DIE", "param": 5}]},
            {"challengeId": 7, "counts": [{"event": "GADGET_DIE", "param": 6}]}]"#;
        let error = counts(json).unwrap_err();
        assert!(
            matches!(&error, PackError::DuplicateKey { row: 1, .. }),
            "{error:?}"
        );
    }
}
