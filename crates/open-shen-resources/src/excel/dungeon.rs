use serde::Deserialize;

use crate::table::Row;

/// The 3.4 settle and hide flags read false on 7.2, whose rows carry no key by those names.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DungeonChallengeRow {
    pub id: u32,
    /// `CHALLENGE_KILL_COUNT` and the other official `ChallengeType` names; empty on 3 rows.
    pub challenge_type: String,
    /// `CHALLENGE_RECORD_TYPE_IN_TIME`, or empty for none.
    pub record_type: String,
    pub is_success_when_not_settled: bool,
    pub is_settle_when_all_related_player_exit_sight_as_child: bool,
    pub is_hide_unrelated_player_as_father: bool,
}

impl Row for DungeonChallengeRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_challenge_row_reads_its_type_and_record_type_names() {
        let rows: Vec<DungeonChallengeRow> = serde_json::from_str(
            r#"[{"challengeType": "CHALLENGE_KILL_COUNT_IN_TIME", "id": 2010014,
                "recordType": "CHALLENGE_RECORD_TYPE_IN_TIME", "isSuccessWhenNotSettled": true,
                "progressTextTemplateTextMapHash": 434127622}]"#,
        )
        .unwrap();
        let row = &rows[0];
        assert_eq!(row.key(), 2010014);
        assert_eq!(row.challenge_type, "CHALLENGE_KILL_COUNT_IN_TIME");
        assert_eq!(row.record_type, "CHALLENGE_RECORD_TYPE_IN_TIME");
        assert!(row.is_success_when_not_settled);
        assert!(!row.is_settle_when_all_related_player_exit_sight_as_child);
    }
}
