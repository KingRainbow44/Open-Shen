use std::collections::BTreeMap;

use open_shen_types::{PointId, SceneId, Vec3};
use serde::Deserialize;

/// `BinOutput/Scene/Point/scene<N>_point.json`: `{"points": {"<id>": {"$type": ...}}}`.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ScenePoints {
    pub points: BTreeMap<PointId, ScenePoint>,
}

/// Vectors omit zero components, and `Vec3` defaults them.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScenePoint {
    /// A field, not `#[serde(tag)]`: a few 7.2 points carry no `$type` at all.
    #[serde(rename = "$type")]
    pub kind: ScenePointKind,
    pub pos: Vec3,
    pub rot: Vec3,
    pub tran_pos: Vec3,
    pub tran_rot: Vec3,
    pub tran_scene_id: SceneId,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum ScenePointKind {
    SceneTransPoint,
    VirtualTransPoint,
    PersonalSceneJumpPoint,
    DungeonEntry,
    DungeonExit,
    /// Any `$type` the server does not implement, or none.
    #[default]
    #[serde(other)]
    Other,
}

impl ScenePoints {
    pub fn get(&self, point: PointId) -> Option<&ScenePoint> {
        self.points.get(&point)
    }
}

/// The scene of `scene<N>_point.json`; `N` must be canonical, or two files could name one scene.
pub(crate) fn scene_of_file(name: &str) -> Option<SceneId> {
    let digits = name.strip_prefix("scene")?.strip_suffix("_point.json")?;
    let scene: u32 = digits.parse().ok()?;
    (scene.to_string() == digits).then_some(SceneId(scene))
}

#[cfg(test)]
mod tests {
    use super::*;

    const POINTS: &str = r#"{
        "points": {
            "1": {"$type": "PersonalSceneJumpPoint", "gadgetId": 70010002,
                  "pos": {"x": 104.5, "y": 10.5, "z": 126.25}, "rot": {"y": 180.5},
                  "tranPos": {"x": 9617.5, "y": -323.0, "z": 4350.75}, "tranRot": {"y": 154.0},
                  "tranSceneId": 3, "unlocked": true},
            "7": {"$type": "DungeonQuitPoint", "pos": {"x": 1.0}},
            "9": {"alias": "", "pos": {"z": 2.0}}
        },
        "IFNMLHIOCPN": {}
    }"#;

    #[test]
    fn an_unimplemented_dollar_type_deserializes_to_other() {
        let points: ScenePoints = serde_json::from_str(POINTS).unwrap();

        assert_eq!(
            points.get(PointId(1)).unwrap().kind,
            ScenePointKind::PersonalSceneJumpPoint
        );
        assert_eq!(points.get(PointId(7)).unwrap().kind, ScenePointKind::Other);
        assert_eq!(points.get(PointId(9)).unwrap().kind, ScenePointKind::Other);
    }

    #[test]
    fn vectors_with_omitted_components_default_them_to_zero() {
        let points: ScenePoints = serde_json::from_str(POINTS).unwrap();

        let jump = points.get(PointId(1)).unwrap();
        assert_eq!(jump.rot, Vec3::new(0.0, 180.5, 0.0));
        assert_eq!(jump.tran_pos, Vec3::new(9617.5, -323.0, 4350.75));
        assert_eq!(jump.tran_scene_id, SceneId(3));
        let quit = points.get(PointId(7)).unwrap();
        assert_eq!(quit.pos, Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(quit.tran_pos, Vec3::ZERO);
    }

    #[test]
    fn an_empty_list_file_holds_no_points() {
        let points: ScenePoints = serde_json::from_str("[]").unwrap();

        assert!(points.points.is_empty());
    }

    #[test]
    fn the_scene_comes_from_the_file_name() {
        assert_eq!(scene_of_file("scene3_point.json"), Some(SceneId(3)));
        assert_eq!(scene_of_file("scene20136_point.json"), Some(SceneId(20136)));
        assert_eq!(scene_of_file("scene-1_point.json"), None);
        assert_eq!(scene_of_file("scene03_point.json"), None);
        assert_eq!(scene_of_file("scene+3_point.json"), None);
        assert_eq!(scene_of_file("scene_point.json"), None);
        assert_eq!(scene_of_file("10193557120176951771.json"), None);
    }
}
