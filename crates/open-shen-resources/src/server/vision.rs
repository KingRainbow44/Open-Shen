use std::collections::BTreeMap;

use serde::Deserialize;

use crate::error::PackError;

/// `{"level": "VISION_LEVEL_NORMAL", "gridWidth": 20, "range": 80}`.
///
/// Seeded.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VisionRow {
    pub level: String,
    #[serde(rename = "gridWidth")]
    pub grid_width_m: u32,
    #[serde(rename = "range")]
    pub range_m: u32,
}

/// `Server/VisionLevel.json` by level name.
///
/// Empty when the pack has no such overlay.
#[derive(Debug, Default)]
pub struct VisionRows {
    by_level: BTreeMap<String, VisionRow>,
}

impl VisionRows {
    pub fn from_rows(path: &str, rows: Vec<VisionRow>) -> Result<Self, PackError> {
        let mut by_level = BTreeMap::new();
        for (row, vision) in rows.into_iter().enumerate() {
            if by_level.contains_key(&vision.level) {
                return Err(PackError::DuplicateKey {
                    path: path.to_owned(),
                    row,
                    key: vision.level,
                });
            }
            by_level.insert(vision.level.clone(), vision);
        }

        Ok(Self { by_level })
    }

    pub fn get(&self, level: &str) -> Option<&VisionRow> {
        self.by_level.get(level)
    }

    pub fn iter(&self) -> impl Iterator<Item = &VisionRow> {
        self.by_level.values()
    }

    pub fn len(&self) -> usize {
        self.by_level.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_level.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATH: &str = "Server/VisionLevel.json";

    fn rows(json: &str) -> Result<VisionRows, PackError> {
        VisionRows::from_rows(PATH, serde_json::from_str(json).unwrap())
    }

    #[test]
    fn vision_rows_look_up_by_level_name() {
        let rows = rows(
            r#"[{"level": "VISION_LEVEL_NORMAL", "gridWidth": 25, "range": 75},
                {"level": "VISION_LEVEL_REMOTE", "gridWidth": 200, "range": 900}]"#,
        )
        .unwrap();

        assert_eq!(rows.len(), 2);

        let remote = rows.get("VISION_LEVEL_REMOTE").unwrap();
        assert_eq!((remote.grid_width_m, remote.range_m), (200, 900));
        assert_eq!(rows.get("VISION_LEVEL_SUPER"), None);
    }

    #[test]
    fn vision_rows_iterate_every_level_including_unknown_names() {
        let rows = rows(
            r#"[{"level": "VISION_LEVEL_REMOTE", "gridWidth": 200, "range": 900},
                {"level": "VISION_LEVEL_NORMLA", "gridWidth": 25, "range": 75}]"#,
        )
        .unwrap();

        let levels: Vec<&str> = rows.iter().map(|row| row.level.as_str()).collect();
        assert_eq!(levels, ["VISION_LEVEL_NORMLA", "VISION_LEVEL_REMOTE"]);
    }

    #[test]
    fn a_duplicate_vision_level_names_file_and_row() {
        let error = rows(
            r#"[{"level": "VISION_LEVEL_NORMAL", "gridWidth": 25, "range": 75},
                {"level": "VISION_LEVEL_NORMAL", "gridWidth": 30, "range": 60}]"#,
        )
        .unwrap_err();

        assert_eq!(
            error.to_string(),
            "Server/VisionLevel.json: row 1: duplicate key VISION_LEVEL_NORMAL"
        );
    }

    #[test]
    fn a_vision_row_with_an_unknown_or_missing_field_is_refused() {
        let typo = r#"{"level": "VISION_LEVEL_NORMAL", "gridWidht": 25, "range": 75}"#;
        let missing = r#"{"level": "VISION_LEVEL_NORMAL", "range": 75}"#;

        assert!(serde_json::from_str::<VisionRow>(typo).is_err());
        assert!(serde_json::from_str::<VisionRow>(missing).is_err());
    }
}
