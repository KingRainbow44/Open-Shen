use std::collections::{BTreeMap, HashMap};

use open_shen_types::{SceneId, Vec3};
use serde::Deserialize;

use crate::error::PackError;
use crate::json::read_dir;
use crate::pack::PackDir;

const AUTO_GEN_DIR: &str = "Server/HomeworldSceneAutoGen";

/// Official `ConfigHomeSceneAutoGen`, one file per home scene.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct AutoGenFile {
    scene_id: SceneId,
    #[serde(default)]
    block_list: Vec<BlockAutoGen>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BlockAutoGen {
    block_id: u32,
    #[serde(default)]
    center_pos: Vec3,
    #[serde(default)]
    center_rot: Vec3,
}

/// Official `ConfigHomeBlockAutoGen`: the frame a block's stored furniture poses are in.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HomeBlockCenter {
    pub pos: Vec3,
    pub rot: Vec3,
}

/// Every scene file of the optional `Server/HomeworldSceneAutoGen/`, by scene then block.
pub(crate) fn read_block_centers(
    pack: &PackDir,
) -> Result<HashMap<SceneId, BTreeMap<u32, HomeBlockCenter>>, Vec<PackError>> {
    if !pack.exists(AUTO_GEN_DIR) {
        return Ok(HashMap::new());
    }
    let files = read_dir::<AutoGenFile>(pack, AUTO_GEN_DIR)?;
    Ok(block_centers(files.into_iter().map(|(_, file)| file)))
}

fn block_centers(
    files: impl Iterator<Item = AutoGenFile>,
) -> HashMap<SceneId, BTreeMap<u32, HomeBlockCenter>> {
    let mut centers = HashMap::new();
    for file in files {
        let blocks = file.block_list.into_iter().map(|block| {
            let center = HomeBlockCenter {
                pos: block.center_pos,
                rot: block.center_rot,
            };
            (block.block_id, center)
        });
        centers.insert(file.scene_id, blocks.collect());
    }

    centers
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(json: &str) -> AutoGenFile {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn a_scene_file_reads_its_block_centres() {
        let room = file(
            r#"{"sceneId": 2201, "blockList": [
                {"blockId": 1, "centerPos": {"x": 0, "y": 0, "z": 0},
                 "centerRot": {"x": 0, "y": 0, "z": 0}},
                {"blockId": 2, "centerPos": {"x": -12.5, "y": 0, "z": -5},
                 "centerRot": {"x": 0, "y": 90, "z": 0}}]}"#,
        );
        let exterior = file(r#"{"sceneId": 2001, "blockList": [{"blockId": 1}]}"#);

        let centers = block_centers([room, exterior].into_iter());

        let turned = HomeBlockCenter {
            pos: Vec3::new(-12.5, 0.0, -5.0),
            rot: Vec3::new(0.0, 90.0, 0.0),
        };
        assert_eq!(centers[&SceneId(2201)][&2], turned);
        assert_eq!(centers[&SceneId(2201)].len(), 2);
        assert_eq!(centers[&SceneId(2001)][&1], HomeBlockCenter::default());
    }

    #[test]
    fn a_misspelt_key_is_refused() {
        let top = r#"{"sceneID": 2001, "blockList": []}"#;
        let block = r#"{"sceneId": 2001, "blockList": [{"blockId": 1, "centrePos": {}}]}"#;
        assert!(serde_json::from_str::<AutoGenFile>(top).is_err());
        assert!(serde_json::from_str::<AutoGenFile>(block).is_err());
    }
}
