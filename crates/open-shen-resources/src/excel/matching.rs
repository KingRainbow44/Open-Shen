use open_shen_types::{GroupId, SceneId};
use serde::{Deserialize, Deserializer};

use crate::table::Row;

/// `MatchExcelConfigData`: a general match team's player counts and confirm time.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MatchRow {
    pub id: u32,
    #[serde(alias = "KPJOLGGKMLH")]
    pub min_player_num: u32,
    /// By value, never below the other 7.2 count; AstaPS-Resource names the two the other way.
    #[serde(alias = "JNFFFEJOJCH")]
    pub max_player_num: u32,
    #[serde(rename = "confirmTime")]
    pub confirm_secs: u32,
    /// `MATCH_SUB_TYPE_HIDE` and the other activity names; empty or `_NONE` for none.
    pub match_sub_type: String,
}

/// `MpPlayMatchExcelConfigData`: the mp play's player range, every 7.2 row a past activity.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MpPlayMatchRow {
    pub id: u32,
    pub min_players: u32,
    pub max_players: u32,
    /// Scrambled in 7.2; `NOEINEGEMMC` is set on row 1 alone, as 3.4's flag (unconfirmed).
    #[serde(alias = "NOEINEGEMMC")]
    pub is_match_necessary: bool,
}

/// `MatchPunishExcelConfigData`: the ban for a player's `times`-th force quit of a match play.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MatchPunishRow {
    pub times: u32,
    #[serde(rename = "punishTime")]
    pub punish_secs: u32,
}

/// `MatchNewRuleExcelConfigData`: a dungeon sub type's rule for placing newer players.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MatchNewRuleRow {
    /// `DUNGEON_SUB_BOSS` and the other `DungeonRow::sub_type` names.
    #[serde(alias = "BCMOHBGGMOD")]
    pub dungeon_sub_type: String,
    #[serde(alias = "IOIILDAEIBE")]
    pub is_enable: bool,
    pub min_level: u32,
    /// Adventure rank; 55 and 50 in 7.2, above `minLevel`, so a boundary of 5 would split nobody.
    #[serde(alias = "AGHPDAGFGBD")]
    pub player_level_boundary: u32,
    #[serde(rename = "timeBoundary", alias = "LLMLEMBBHAE")]
    pub time_boundary_secs: u32,
}

/// `DraftExcelConfigData`: a draft's invite rounds, its `exec` and the players' positions.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DraftRow {
    pub id: u32,
    /// `DRAFT_EXEC_GALLERY` and the other official names; 34 in 7.2.
    pub exec: String,
    /// `DRAFT_EXEC_SUB_ISLAND_PARTY` on the autostart galleries, empty elsewhere.
    pub exec_sub_type: String,
    /// Scrambled in 7.2; read from `MMAEHAEJPDE`, set on eight 1001-2004 galleries (unconfirmed).
    #[serde(rename = "isNeedTwiceConfirm", alias = "MMAEHAEJPDE")]
    pub need_twice_confirm: bool,
    pub param: u32,
    pub scene_id: SceneId,
    pub min_player_count: u32,
    #[serde(rename = "confirmCountDown")]
    pub confirm_secs: u32,
    #[serde(rename = "twiceConfirmCountDown")]
    pub twice_confirm_secs: u32,
    #[serde(deserialize_with = "draft_positions")]
    pub transfer_config: Vec<DraftPosition>,
}

/// A group member the draft moves one player to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DraftPosition {
    pub group_id: GroupId,
    pub config_id: u32,
}

/// `transferConfig`, with the `{}` padding most 7.2 rows carry dropped.
fn draft_positions<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<DraftPosition>, D::Error> {
    let positions = Vec::<DraftPosition>::deserialize(deserializer)?;
    Ok(positions
        .into_iter()
        .filter(|position| position.group_id.0 != 0)
        .collect())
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

impl Row for MatchPunishRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.times
    }
}

impl Row for DraftRow {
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
        assert_eq!((row.min_player_num, row.max_player_num), (2, 4));
        assert_eq!(row.confirm_secs, 10);
        assert_eq!(row.match_sub_type, "MATCH_SUB_TYPE_FOO");
    }

    #[test]
    fn a_general_match_row_reads_the_3_4_names_once_the_name_map_renames_them() {
        let json = r#"{"id": 7, "maxPlayerNum": 4, "minPlayerNum": 2}"#;

        let row: MatchRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.min_player_num, row.max_player_num), (2, 4));
    }

    #[test]
    fn a_new_rule_row_reads_its_scrambled_columns_in_the_3_4_order() {
        let json = r#"{"AGHPDAGFGBD": 55, "BCMOHBGGMOD": "DUNGEON_SUB_BOSS",
            "IOIILDAEIBE": true, "LLMLEMBBHAE": 5, "minLevel": 50}"#;

        let row: MatchNewRuleRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.dungeon_sub_type, "DUNGEON_SUB_BOSS");
        assert!(row.is_enable);
        assert_eq!(row.min_level, 50);
        assert_eq!((row.player_level_boundary, row.time_boundary_secs), (55, 5));
    }

    #[test]
    fn an_mp_play_match_row_reads_its_player_range() {
        let json = r#"{"id": 1, "maxPlayers": 4, "minPlayers": 2, "playType": "MP_PLAY_FOO"}"#;

        let row: MpPlayMatchRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.id, row.min_players, row.max_players), (1, 2, 4));
    }

    #[test]
    fn an_mp_play_match_row_reads_its_scrambled_match_necessary_flag() {
        let necessary = r#"{"LFECPMGMAPB": true, "MPLIFGMLEPE": true, "NOEINEGEMMC": true}"#;
        let optional = r#"{"FEKCEAFLNLG": true, "LFECPMGMAPB": true, "MPLIFGMLEPE": true}"#;

        let necessary: MpPlayMatchRow = serde_json::from_str(necessary).unwrap();
        let optional: MpPlayMatchRow = serde_json::from_str(optional).unwrap();

        assert!(necessary.is_match_necessary);
        assert!(!optional.is_match_necessary);
    }

    #[test]
    fn a_match_punish_row_reads_its_times_and_seconds() {
        let json = r#"{"punishTime": 180, "times": 2}"#;

        let row: MatchPunishRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.times, row.punish_secs), (2, 180));
    }

    #[test]
    fn a_draft_row_drops_its_padded_positions() {
        let json = r#"{"KBNJFDEMDAD": true, "MMAEHAEJPDE": true, "confirmCountDown": 20,
            "exec": "DRAFT_EXEC_GALLERY", "id": 1001, "minPlayerCount": 2, "param": 1001,
            "sceneId": 3,
            "transferConfig": [{"configId": 788171, "groupId": 133003788}, {}],
            "twiceConfirmCountDown": 15}"#;

        let row: DraftRow = serde_json::from_str(json).unwrap();

        assert_eq!(
            (row.id, row.exec.as_str(), row.param),
            (1001, "DRAFT_EXEC_GALLERY", 1001)
        );
        assert_eq!((row.min_player_count, row.scene_id), (2, SceneId(3)));
        assert_eq!((row.confirm_secs, row.twice_confirm_secs), (20, 15));
        let position = DraftPosition {
            group_id: GroupId(133003788),
            config_id: 788171,
        };
        assert_eq!(row.transfer_config, [position]);
        assert!(row.need_twice_confirm);
    }

    #[test]
    fn a_draft_row_reads_its_exec_sub_type_and_no_second_round_by_default() {
        let json = r#"{"exec": "DRAFT_EXEC_AUTOSTART_GALLERY", "id": 5001,
            "execSubType": "DRAFT_EXEC_SUB_ISLAND_PARTY"}"#;

        let row: DraftRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.exec_sub_type, "DRAFT_EXEC_SUB_ISLAND_PARTY");
        assert!(!row.need_twice_confirm);
    }
}
