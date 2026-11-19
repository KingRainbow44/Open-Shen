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
    #[serde(rename = "type")]
    pub point_type: ScenePointType,
    /// Unlocked for everyone from the start, official `SceneJsonConfig::unlocked_point_set`.
    pub unlocked: bool,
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

impl ScenePointKind {
    /// Official `SceneTransPoint` and the point classes deriving from it.
    pub const fn is_trans_point(self) -> bool {
        matches!(
            self,
            Self::SceneTransPoint | Self::VirtualTransPoint | Self::DungeonEntry
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ScenePointType {
    #[default]
    Normal,
    Tower,
    Portal,
    #[serde(other)]
    Other,
}

impl ScenePoints {
    pub fn get(&self, point: PointId) -> Option<&ScenePoint> {
        self.points.get(&point)
    }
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
            "3": {"$type": "SceneTransPoint", "type": "TOWER"},
            "5": {"$type": "DungeonEntry", "type": "PORTAL"},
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
    fn the_point_type_defaults_to_normal_and_unlocked_to_false() {
        let points: ScenePoints = serde_json::from_str(POINTS).unwrap();
        let point = |id| points.get(PointId(id)).unwrap();

        assert_eq!(
            (point(1).point_type, point(1).unlocked),
            (ScenePointType::Normal, true)
        );
        assert_eq!(
            (point(3).point_type, point(3).unlocked),
            (ScenePointType::Tower, false)
        );
        assert_eq!(point(5).point_type, ScenePointType::Portal);
    }

    #[test]
    fn dungeon_entries_and_virtual_points_are_trans_points_and_jump_points_are_not() {
        assert!(ScenePointKind::SceneTransPoint.is_trans_point());
        assert!(ScenePointKind::VirtualTransPoint.is_trans_point());
        assert!(ScenePointKind::DungeonEntry.is_trans_point());
        assert!(!ScenePointKind::PersonalSceneJumpPoint.is_trans_point());
        assert!(!ScenePointKind::DungeonExit.is_trans_point());
        assert!(!ScenePointKind::Other.is_trans_point());
    }

    #[test]
    fn an_empty_list_file_holds_no_points() {
        let points: ScenePoints = serde_json::from_str("[]").unwrap();

        assert!(points.points.is_empty());
    }
}
