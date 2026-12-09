use std::collections::{BTreeMap, HashMap};

use open_shen_types::DropId;
use serde::Deserialize;

use crate::error::PackError;

/// Seeded row: `{"dropTag": "..", "minLevel": 1, "dropId": 20000000, "dropCount": 1}`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct ChestDropRow {
    pub drop_tag: String,
    pub min_level: u32,
    pub drop_id: DropId,
    pub drop_count: u32,
    pub source_type: u32,
}

/// A drop tag overlay (`ChestDrop`, `MonsterDropTag`) by tag, then `minLevel`. Empty when absent.
#[derive(Debug, Default)]
pub struct ChestDrops {
    by_tag: HashMap<String, BTreeMap<u32, ChestDropRow>>,
}

impl ChestDrops {
    /// A repeated tag and level, or a tag not from 1, fails.
    pub fn from_rows(path: &str, rows: Vec<ChestDropRow>) -> Result<Self, PackError> {
        let mut lowest: HashMap<&str, u32> = HashMap::new();
        for chest in &rows {
            let level = lowest.entry(&chest.drop_tag).or_insert(chest.min_level);
            *level = (*level).min(chest.min_level);
        }

        let late_start = rows.iter().position(|chest| {
            chest.min_level != 1 && lowest[chest.drop_tag.as_str()] == chest.min_level
        });

        if let Some(row) = late_start {
            let chest = &rows[row];
            return Err(PackError::Invalid {
                path: path.to_owned(),
                row,
                message: format!(
                    "drop tag {:?} starts at level {}, not 1",
                    chest.drop_tag, chest.min_level
                ),
            });
        }

        let mut by_tag: HashMap<String, BTreeMap<u32, ChestDropRow>> = HashMap::new();
        for (row, chest) in rows.into_iter().enumerate() {
            let levels = by_tag.entry(chest.drop_tag.clone()).or_default();
            if levels.contains_key(&chest.min_level) {
                return Err(PackError::DuplicateKey {
                    path: path.to_owned(),
                    row,
                    key: format!("{} at level {}", chest.drop_tag, chest.min_level),
                });
            }
            levels.insert(chest.min_level, chest);
        }

        Ok(Self { by_tag })
    }

    /// The tag's row at the highest `minLevel` not above `level`.
    pub fn find(&self, drop_tag: &str, level: u32) -> Option<&ChestDropRow> {
        let levels = self.by_tag.get(drop_tag)?;
        levels.range(..=level).next_back().map(|(_, chest)| chest)
    }

    /// In no particular order.
    pub fn tags(&self) -> impl Iterator<Item = &str> {
        self.by_tag.keys().map(String::as_str)
    }

    pub fn len(&self) -> usize {
        self.by_tag.values().map(BTreeMap::len).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.by_tag.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATH: &str = "Server/ChestDrop.json";

    fn drops(json: &str) -> Result<ChestDrops, PackError> {
        ChestDrops::from_rows(PATH, serde_json::from_str(json).unwrap())
    }

    #[test]
    fn a_tag_finds_its_row_at_the_highest_min_level_not_above_the_level() {
        let drops = drops(
            r#"[{"dropTag": "chest", "minLevel": 30, "dropId": 1030, "dropCount": 1},
                {"dropTag": "chest", "minLevel": 1, "dropId": 1001, "dropCount": 2,
                 "sourceType": 24},
                {"dropTag": "other", "minLevel": 1, "dropId": 2001, "dropCount": 1}]"#,
        )
        .unwrap();

        assert_eq!(drops.len(), 3);

        let at = |level| drops.find("chest", level).map(|row| row.drop_id);
        assert_eq!(at(1), Some(DropId(1001)));
        assert_eq!(at(29), Some(DropId(1001)));
        assert_eq!(at(30), Some(DropId(1030)));
        assert_eq!(at(90), Some(DropId(1030)));
        assert_eq!(at(0), None);

        let low = drops.find("chest", 5).unwrap();
        assert_eq!((low.drop_count, low.source_type), (2, 24));
        assert_eq!(drops.find("missing", 30), None);
    }

    #[test]
    fn a_tag_and_level_twice_names_file_and_row() {
        let error = drops(
            r#"[{"dropTag": "chest", "minLevel": 1, "dropId": 1001},
                {"dropTag": "chest", "minLevel": 1, "dropId": 1002}]"#,
        )
        .unwrap_err();

        assert_eq!(
            error.to_string(),
            "Server/ChestDrop.json: row 1: duplicate key chest at level 1"
        );
    }

    #[test]
    fn a_tag_whose_lowest_min_level_is_not_one_fails_the_load() {
        let error = drops(
            r#"[{"dropTag": "chest", "minLevel": 1, "dropId": 1001},
                {"dropTag": "late", "minLevel": 5, "dropId": 2005},
                {"dropTag": "late", "minLevel": 10, "dropId": 2010}]"#,
        )
        .unwrap_err();

        assert_eq!(
            error.to_string(),
            "Server/ChestDrop.json: row 1: drop tag \"late\" starts at level 5, not 1"
        );
    }

    #[test]
    fn an_unknown_chest_drop_field_is_refused() {
        let typo = r#"[{"dropTag": "chest", "minLevel": 1, "dropID": 1001}]"#;
        assert!(serde_json::from_str::<Vec<ChestDropRow>>(typo).is_err());
    }
}
