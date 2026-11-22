use std::collections::{BTreeMap, BTreeSet};

use open_shen_types::GroupId;
use serde::Deserialize;

/// `BinOutput/Scene/SceneNpcBorn/scene<N>_npcborn.json`: the client places these NPCs itself.
#[derive(Debug, Default, Deserialize)]
#[serde(from = "NpcBornFile")]
pub struct NpcBornGroups {
    /// The suites each group's born entries list.
    pub suites: BTreeMap<GroupId, BTreeSet<u32>>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct NpcBornFile {
    born_pos_list: Vec<NpcBornEntry>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct NpcBornEntry {
    #[serde(rename = "_groupId")]
    group_id: u32,
    #[serde(rename = "suiteIdList")]
    suite_id_list: Vec<u32>,
}

impl From<NpcBornFile> for NpcBornGroups {
    fn from(file: NpcBornFile) -> Self {
        let mut suites: BTreeMap<GroupId, BTreeSet<u32>> = BTreeMap::new();
        for entry in file.born_pos_list {
            if entry.group_id != 0 {
                let group = suites.entry(GroupId(entry.group_id)).or_default();
                group.extend(entry.suite_id_list);
            }
        }
        Self { suites }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"{
        "sceneId": 3,
        "bornPosList": [
            {"_id": 958, "_configId": 2093, "_pos": {"x": -484.4, "y": 210.0, "z": 364.5},
             "_rot": {"y": 125.2}, "_groupId": 301001007, "suiteIdList": [1],
             "_platformInfo": {}},
            {"_id": 959, "_configId": 2004, "_groupId": 301001007, "suiteIdList": [1]},
            {"_id": 960, "_configId": 1, "_groupId": 133401198, "suiteIdList": [4, 3]},
            {"_id": 961, "_configId": 2, "_pos": {"x": 1.0}}
        ]
    }"#;

    #[test]
    fn a_scene_npc_born_file_keeps_each_groups_suites() {
        let born: NpcBornGroups = serde_json::from_str(FILE).unwrap();

        let ping = BTreeSet::from([1]);
        let later = BTreeSet::from([3, 4]);
        let expected = BTreeMap::from([(GroupId(133401198), later), (GroupId(301001007), ping)]);
        assert_eq!(born.suites, expected);
    }

    #[test]
    fn a_file_with_only_its_scene_id_has_no_groups() {
        let born: NpcBornGroups = serde_json::from_str(r#"{"sceneId": 1008}"#).unwrap();

        assert!(born.suites.is_empty());
    }
}
