use serde::Deserialize;

use crate::table::Row;

/// `MatchExcelConfigData`: a general match team's player counts and confirm time.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MatchRow {
    pub id: u32,
    /// 3.4's `minPlayerNum`; never read, it pins which scrambled count is the max.
    #[serde(rename = "KPJOLGGKMLH")]
    pub min_players: u32,
    /// 3.4's `maxPlayerNum`; 7.2's other scrambled count is never above it.
    #[serde(rename = "JNFFFEJOJCH")]
    pub max_players: u32,
    #[serde(rename = "confirmTime")]
    pub confirm_secs: u32,
}

/// `MpPlayMatchExcelConfigData`: the mp play's player cap, every 7.2 row a past activity.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MpPlayMatchRow {
    pub id: u32,
    pub max_players: u32,
}

impl Row for MatchRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for MpPlayMatchRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_general_match_row_reads_its_scrambled_player_counts() {
        let json = r#"{"JNFFFEJOJCH": 4, "KPJOLGGKMLH": 2, "confirmTime": 10, "id": 103801,
            "matchSubType": "MATCH_SUB_TYPE_FOO"}"#;

        let row: MatchRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.id, 103801);
        assert_eq!((row.min_players, row.max_players), (2, 4));
        assert_eq!(row.confirm_secs, 10);
    }

    #[test]
    fn an_mp_play_match_row_reads_its_cap() {
        let json = r#"{"id": 1, "maxPlayers": 4, "minPlayers": 2, "playType": "MP_PLAY_FOO"}"#;

        let row: MpPlayMatchRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.id, row.max_players), (1, 4));
    }
}
