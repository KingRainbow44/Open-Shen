use open_shen_types::MainQuestId;
use serde::{Deserialize, Deserializer};

use crate::error::PackError;
use crate::excel::quest::MainQuestRow;
use crate::server::reliquary_weight::slots;

/// `{"parentQuestId": 35, "videoKey": "1099511627781"}`; a string, as JSON numbers lose a u64.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct QuestVideoKeyRow {
    parent_quest_id: MainQuestId,
    #[serde(deserialize_with = "decimal_u64")]
    video_key: u64,
    /// `"0123456789abcdef0123456789abcdef"`, sent as is; most rows omit it.
    #[serde(default)]
    aes_key: Box<str>,
}

/// A main the excel lacks, or one keyed twice, fails naming the row.
pub(crate) fn attach_video_keys(
    path: &str,
    mains: &mut [MainQuestRow],
    rows: Vec<QuestVideoKeyRow>,
) -> Result<(), PackError> {
    let ids = rows.iter().map(|row| row.parent_quest_id.0);
    let slots = slots(path, mains.iter().map(|main| main.id.0), ids)?;
    for (slot, row) in slots.into_iter().zip(rows) {
        mains[slot].video_key = row.video_key;
        mains[slot].aes_key = row.aes_key;
    }
    Ok(())
}

fn decimal_u64<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u64, D::Error> {
    let text = String::deserialize(deserializer)?;
    text.parse().map_err(serde::de::Error::custom)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATH: &str = "Server/QuestVideoKey.json";

    fn mains() -> Vec<MainQuestRow> {
        [35, 351]
            .map(|id| MainQuestRow {
                id: MainQuestId(id),
                ..MainQuestRow::default()
            })
            .into()
    }

    fn keyed(json: &str) -> Result<Vec<u64>, PackError> {
        let mut mains = mains();
        attach_video_keys(PATH, &mut mains, serde_json::from_str(json).unwrap())?;
        Ok(mains.iter().map(|main| main.video_key).collect())
    }

    #[test]
    fn a_key_lands_on_its_main_and_the_rest_stay_zero() {
        let keys = keyed(r#"[{"parentQuestId": 35, "videoKey": "1099511627781"}]"#).unwrap();
        assert_eq!(keys, [1_099_511_627_781, 0]);
    }

    #[test]
    fn a_key_past_the_json_safe_integers_survives() {
        let keys = keyed(r#"[{"parentQuestId": 351, "videoKey": "18446744073709551615"}]"#);
        assert_eq!(keys.unwrap(), [0, u64::MAX]);
    }

    #[test]
    fn an_aes_key_lands_beside_its_video_key_and_a_row_without_one_leaves_it_empty() {
        let json = r#"[
            {"parentQuestId": 35, "videoKey": "1234567890123456", "aesKey": "0123456789abcdef"},
            {"parentQuestId": 351, "videoKey": "1"}
        ]"#;
        let mut mains = mains();
        attach_video_keys(PATH, &mut mains, serde_json::from_str(json).unwrap()).unwrap();

        let aes_keys: Vec<&str> = mains.iter().map(|main| &*main.aes_key).collect();
        assert_eq!(aes_keys, ["0123456789abcdef", ""]);
        assert_eq!(mains[0].video_key, 1_234_567_890_123_456);
    }

    #[test]
    fn a_main_keyed_twice_names_file_and_row() {
        let error = keyed(
            r#"[{"parentQuestId": 35, "videoKey": "1"}, {"parentQuestId": 35, "videoKey": "2"}]"#,
        )
        .unwrap_err();
        assert_eq!(
            error.to_string(),
            "Server/QuestVideoKey.json: row 1: duplicate key 35"
        );
    }

    #[test]
    fn a_key_for_a_main_the_excel_lacks_fails_the_load() {
        let error = keyed(r#"[{"parentQuestId": 36, "videoKey": "1"}]"#).unwrap_err();
        assert_eq!(
            error.to_string(),
            "Server/QuestVideoKey.json: row 0: id 36 has no excel row"
        );
    }

    #[test]
    fn a_numeric_or_misspelt_key_is_refused() {
        let number = r#"[{"parentQuestId": 35, "videoKey": 1099511627781}]"#;
        let typo = r#"[{"parentQuestId": 35, "videokey": "1"}]"#;
        assert!(serde_json::from_str::<Vec<QuestVideoKeyRow>>(number).is_err());
        assert!(serde_json::from_str::<Vec<QuestVideoKeyRow>>(typo).is_err());
    }
}
