use serde::Deserialize;

/// `MultistageExcelConfigData`; 7.2 scrambles its keys, read by value shape against 3.4's.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct MultistageRow {
    /// `MULTISTAGE_PLAY_TYPE_HIDE_AND_SEEK` and the other official names.
    #[serde(rename = "stageType", alias = "ICLHINBKGMK")]
    pub play_type: String,
    /// False on every official 3.4 row, so 7.2 writes no key for it.
    #[serde(rename = "isMainGroupCanUnload")]
    pub is_main_group_can_unload: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_7_2_row_reads_its_play_type_under_the_scrambled_key() {
        let json = r#"[{"ICLHINBKGMK": "MULTISTAGE_PLAY_TYPE_HIDE_AND_SEEK"},
            {"stageType": "MULTISTAGE_PLAY_TYPE_CHESS", "isMainGroupCanUnload": true}]"#;

        let rows: Vec<MultistageRow> = serde_json::from_str(json).unwrap();

        assert_eq!(rows[0].play_type, "MULTISTAGE_PLAY_TYPE_HIDE_AND_SEEK");
        assert!(!rows[0].is_main_group_can_unload);
        assert_eq!(rows[1].play_type, "MULTISTAGE_PLAY_TYPE_CHESS");
        assert!(rows[1].is_main_group_can_unload);
    }
}
