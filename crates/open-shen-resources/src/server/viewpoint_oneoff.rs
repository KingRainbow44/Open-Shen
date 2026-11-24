use std::collections::HashSet;

use open_shen_types::{ConfigId, GroupId};
use serde::Deserialize;

use crate::error::PackError;

/// `{"groupId": 133403728, "configId": 728001}`: a viewpoint its script leaves without `isOneoff`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ViewpointOneoffRow {
    pub group_id: GroupId,
    pub config_id: ConfigId,
}

/// `Server/ViewpointOneoff.json`: viewpoints kept one-off against their script (048).
#[derive(Debug, Default)]
pub struct ViewpointOneoffs {
    members: HashSet<(GroupId, ConfigId)>,
}

impl ViewpointOneoffs {
    /// A viewpoint listed twice fails the load.
    pub fn from_rows(path: &str, rows: Vec<ViewpointOneoffRow>) -> Result<Self, PackError> {
        let mut members = HashSet::with_capacity(rows.len());
        for (row, viewpoint) in rows.into_iter().enumerate() {
            let key = (viewpoint.group_id, viewpoint.config_id);
            if !members.insert(key) {
                return Err(PackError::DuplicateKey {
                    path: path.to_owned(),
                    row,
                    key: format!("group {} config {}", key.0.0, key.1.0),
                });
            }
        }

        Ok(Self { members })
    }

    pub fn contains(&self, group: GroupId, config: ConfigId) -> bool {
        self.members.contains(&(group, config))
    }

    pub fn len(&self) -> usize {
        self.members.len()
    }

    pub fn is_empty(&self) -> bool {
        self.members.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATH: &str = "Server/ViewpointOneoff.json";

    fn oneoffs(json: &str) -> Result<ViewpointOneoffs, PackError> {
        ViewpointOneoffs::from_rows(PATH, serde_json::from_str(json).unwrap())
    }

    #[test]
    fn a_listed_viewpoint_is_found_by_group_and_config_id() {
        let oneoffs = oneoffs(
            r#"[{"configId": 728001, "groupId": 133403728},
                {"configId": 83001, "groupId": 133520083}]"#,
        )
        .unwrap();

        assert_eq!(oneoffs.len(), 2);
        assert!(oneoffs.contains(GroupId(133403728), ConfigId(728001)));
        assert!(oneoffs.contains(GroupId(133520083), ConfigId(83001)));
        assert!(!oneoffs.contains(GroupId(133403728), ConfigId(83001)));
        assert!(!oneoffs.contains(GroupId(133520083), ConfigId(728001)));
    }

    #[test]
    fn an_empty_table_loads_empty() {
        assert!(oneoffs("[]").unwrap().is_empty());
    }

    #[test]
    fn a_viewpoint_listed_twice_names_file_and_row() {
        let error = oneoffs(
            r#"[{"configId": 1, "groupId": 7}, {"configId": 2, "groupId": 7},
                {"configId": 1, "groupId": 7}]"#,
        )
        .unwrap_err();

        assert_eq!(
            error.to_string(),
            "Server/ViewpointOneoff.json: row 2: duplicate key group 7 config 1"
        );
    }

    #[test]
    fn an_unknown_viewpoint_oneoff_field_is_refused() {
        let typo = r#"[{"groupId": 7, "configId": 1, "sceneId": 3}]"#;
        assert!(serde_json::from_str::<Vec<ViewpointOneoffRow>>(typo).is_err());
    }
}
