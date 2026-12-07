use std::collections::HashMap;

use serde::Deserialize;

use crate::error::PackError;

/// `tagIDs` comes padded with zeros, which are no tag.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct FeatureTagGroupRow {
    #[serde(rename = "groupID")]
    pub group_id: u32,
    #[serde(rename = "tagIDs")]
    pub tag_ids: Vec<u32>,
}

/// `FeatureTagGroupExcelConfigData` by `groupID`.
///
/// A group twice fails the table.
#[derive(Clone, Debug, Default)]
pub struct FeatureTagGroups(HashMap<u32, Vec<u32>>);

impl FeatureTagGroups {
    pub fn from_rows(path: &str, rows: Vec<FeatureTagGroupRow>) -> Result<Self, PackError> {
        let mut groups = HashMap::with_capacity(rows.len());
        for (row, group) in rows.into_iter().enumerate() {
            if groups.contains_key(&group.group_id) {
                return Err(PackError::DuplicateKey {
                    path: path.to_owned(),
                    row,
                    key: group.group_id.to_string(),
                });
            }
            let tags = group.tag_ids.into_iter().filter(|tag| *tag != 0).collect();
            groups.insert(group.group_id, tags);
        }

        Ok(Self(groups))
    }

    /// Empty for group 0 or a group the pack lacks.
    pub fn tags(&self, group: u32) -> &[u32] {
        self.0.get(&group).map_or(&[], Vec::as_slice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn groups(json: &str) -> Result<FeatureTagGroups, PackError> {
        FeatureTagGroups::from_rows("groups.json", serde_json::from_str(json).unwrap())
    }

    #[test]
    fn feature_tag_groups_load_without_zero_tags() {
        let groups = groups(
            r#"[{ "groupID": 10000002, "tagIDs": [1003, 0, 1051, 0] },
                { "groupID": 10000003 }]"#,
        )
        .unwrap();

        assert_eq!(groups.tags(10000002), [1003, 1051]);
        assert!(groups.tags(10000003).is_empty());
        assert!(groups.tags(0).is_empty());
        assert!(groups.tags(42).is_empty());
    }

    #[test]
    fn a_repeated_feature_tag_group_fails_the_table() {
        let repeated = groups(r#"[{ "groupID": 1 }, { "groupID": 1 }]"#);

        assert!(matches!(
            repeated,
            Err(PackError::DuplicateKey { row: 1, .. })
        ));
    }
}
