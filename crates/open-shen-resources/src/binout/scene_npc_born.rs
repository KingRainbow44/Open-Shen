use std::collections::{BTreeMap, BTreeSet};

use open_shen_types::{GroupId, NpcId, Vec3};
use serde::Deserialize;

/// `BinOutput/Scene/SceneNpcBorn/scene<N>_npcborn.json`: the client places these NPCs itself.
#[derive(Debug, Default, Deserialize)]
#[serde(from = "NpcBornFile")]
pub struct NpcBornGroups {
    /// The suites each group's born entries list.
    pub suites: BTreeMap<GroupId, BTreeSet<u32>>,
    /// Every entry, script-less groups included: official `config_npc_born_map_`'s rows.
    pub npcs: Vec<NpcBorn>,
}

/// Where a born entry stands its NPC in the file's scene.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NpcBorn {
    pub npc: NpcId,
    pub room: u32,
    pub pos: Vec3,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct NpcBornFile {
    born_pos_list: Vec<NpcBornEntry>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct NpcBornEntry {
    #[serde(rename = "_configId", alias = "configId")]
    config_id: u32,
    #[serde(rename = "_roomId", alias = "roomId")]
    room_id: u32,
    #[serde(rename = "_pos", alias = "pos")]
    pos: Vec3,
    #[serde(rename = "_groupId")]
    group_id: u32,
    #[serde(rename = "suiteIdList")]
    suite_id_list: Vec<u32>,
}

impl From<NpcBornFile> for NpcBornGroups {
    fn from(file: NpcBornFile) -> Self {
        let mut suites: BTreeMap<GroupId, BTreeSet<u32>> = BTreeMap::new();
        let mut npcs = Vec::with_capacity(file.born_pos_list.len());
        for entry in file.born_pos_list {
            npcs.push(NpcBorn {
                npc: NpcId(entry.config_id),
                room: entry.room_id,
                pos: entry.pos,
            });
            if entry.group_id != 0 {
                let group = suites.entry(GroupId(entry.group_id)).or_default();
                group.extend(entry.suite_id_list);
            }
        }
        Self { suites, npcs }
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
    fn every_born_entry_keeps_its_npc_room_and_position() {
        let born: NpcBornGroups = serde_json::from_str(FILE).unwrap();

        let first = NpcBorn {
            npc: NpcId(2093),
            room: 0,
            pos: Vec3::new(-484.4, 210.0, 364.5),
        };
        assert_eq!(born.npcs.len(), 4);
        assert_eq!(born.npcs[0], first);
        assert_eq!(born.npcs[3].npc, NpcId(2));
        let room: NpcBornGroups = serde_json::from_str(
            r#"{"bornPosList": [{"configId": 7, "roomId": 5, "pos": {"x": 1.0}}]}"#,
        )
        .unwrap();
        assert_eq!((room.npcs[0].npc, room.npcs[0].room), (NpcId(7), 5));
    }

    #[test]
    fn a_file_with_only_its_scene_id_has_no_groups() {
        let born: NpcBornGroups = serde_json::from_str(r#"{"sceneId": 1008}"#).unwrap();

        assert!(born.suites.is_empty());
    }
}
