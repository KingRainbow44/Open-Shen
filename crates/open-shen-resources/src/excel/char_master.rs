use open_shen_types::{AvatarId, DungeonId, ItemId};
use serde::Deserialize;

use crate::table::Row;

/// One character's Envisaged Echoes stage.
///
/// The aliases are the 7.3 client data's own scrambled keys.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CharMasterLevelRow {
    pub level_id: u32,
    pub avatar_id: AvatarId,
    pub dungeon_id: DungeonId,
    /// 1 or 2.
    #[serde(alias = "BMPIHPEAFDE")]
    pub phase_count: u32,
    /// The first clear's echo, the only item of its `RewardExcelConfigData` row.
    #[serde(alias = "EKNCIEIMJDD")]
    pub echo_item: ItemId,
    /// The companions lent beside the character, none on a solo stage.
    pub trial_avatar_id_list: Vec<u32>,
}

impl Row for CharMasterLevelRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.level_id
    }
}

/// Keys of Echoes a season's Theater run opens.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CharMasterKeyRow {
    #[serde(alias = "DPLNDPLCDAM")]
    pub id: u32,
    /// `"PASS_ROLE_COMBAT_ROUND"` on every row, its one param the act.
    #[serde(alias = "HLJPIKBGIMK")]
    pub cond_type: String,
    #[serde(alias = "OIBDIOPAJON")]
    pub params: Vec<u32>,
    #[serde(alias = "JHMLFAFPKMN")]
    pub key_count: u32,
}

const PASS_ROLE_COMBAT_ROUND: &str = "PASS_ROLE_COMBAT_ROUND";

impl CharMasterKeyRow {
    /// The act an ended run has to have cleared, `None` for a cond the pack never held.
    pub fn theater_act(&self) -> Option<u32> {
        if self.cond_type != PASS_ROLE_COMBAT_ROUND {
            return None;
        }

        self.params.first().copied()
    }
}

impl Row for CharMasterKeyRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// The one row of `CharMasterOverallExcelConfigData`, its names read from the 7.3 client's use.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CharMasterOverallRow {
    pub id: u32,
    #[serde(alias = "IGLBNDCCCLI")]
    pub max_keys: u32,
    #[serde(alias = "ADCNBOHCJNA")]
    pub unlock_cost: u32,
    #[serde(alias = "EEFBCENONJI")]
    pub min_friendship: u32,
    #[serde(alias = "FAMBDJGFCLC")]
    pub min_avatar_level: u32,
}

impl Row for CharMasterOverallRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_reads_its_scrambled_phases_echo_and_companions() {
        let row = r#"{"BMPIHPEAFDE": 2, "EKNCIEIMJDD": 215002, "avatarId": 10000035,
            "dungeonId": 10002, "levelId": 2, "monsterPreviewId": 2, "trialAvatarIdList": [6005]}"#;

        let row: CharMasterLevelRow = serde_json::from_str(row).unwrap();

        let expected = CharMasterLevelRow {
            level_id: 2,
            avatar_id: AvatarId(10_000_035),
            dungeon_id: DungeonId(10002),
            phase_count: 2,
            echo_item: ItemId(215_002),
            trial_avatar_id_list: vec![6005],
        };
        assert_eq!(row, expected);
    }

    #[test]
    fn a_key_names_the_act_its_run_has_to_clear() {
        let row = r#"{"DPLNDPLCDAM": 2, "HLJPIKBGIMK": "PASS_ROLE_COMBAT_ROUND",
            "JHMLFAFPKMN": 1, "OIBDIOPAJON": [10]}"#;
        let row: CharMasterKeyRow = serde_json::from_str(row).unwrap();
        let other = CharMasterKeyRow { cond_type: "OTHER".to_owned(), ..row.clone() };

        assert_eq!((row.id, row.key_count), (2, 1));
        assert_eq!(row.theater_act(), Some(10));
        assert_eq!(other.theater_act(), None);
    }

    #[test]
    fn the_overall_row_reads_its_scrambled_limits() {
        let row = r#"{"ADCNBOHCJNA": 2, "EEFBCENONJI": 8, "FAMBDJGFCLC": 90, "IGLBNDCCCLI": 4,
            "IMAABPGFOBC": 13383, "JGAHBLLMLOE": 70291287, "LHCNFHAODJF": 6, "id": 1}"#;

        let row: CharMasterOverallRow = serde_json::from_str(row).unwrap();

        assert_eq!((row.max_keys, row.unlock_cost), (4, 2));
        assert_eq!((row.min_friendship, row.min_avatar_level), (8, 90));
    }
}
