use std::collections::BTreeMap;

use open_shen_types::{DungeonId, GadgetId, PointId, SceneId, Vec3};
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
    pub area_id: u32,
    /// Official `explore_ratio`: unlocking adds it times `CONST_VALUE_EXPLORE` explore points.
    pub explore_ratio: u32,
    pub gadget_id: GadgetId,
    /// Unlocked from the start; official `Scene::isPointUnlocked` reads it after the saved sets.
    pub unlocked: bool,
    pub forbid_simple_unlock: bool,
    #[serde(rename = "type")]
    pub trans_type: TransPointType,
    /// On a `DungeonEntry`: the dungeons its panel lists, in panel order.
    pub dungeon_ids: Vec<DungeonId>,
    /// On a daily domain's `DungeonEntry`: `DailyDungeonConfigData` ids, listed after `dungeonIds`.
    pub dungeon_random_list: Vec<u32>,
    /// On a weekly trial's `DungeonEntry`: `DungeonRosterConfigData` ids, listed after the rest.
    pub dungeon_roster_list: Vec<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum ScenePointKind {
    SceneTransPoint,
    VirtualTransPoint,
    PersonalSceneJumpPoint,
    DungeonEntry,
    DungeonExit,
    DungeonWayPoint,
    DungeonSlipRevivePoint,
    SceneBuildingPoint,
    SceneVehicleSummonPoint,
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

/// Official `TransPointType`; only `Normal` points unlock from `UnlockTransPointReq`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum TransPointType {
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
            "5": {"$type": "DungeonEntry", "type": "PORTAL", "dungeonIds": [5010, 5008]},
            "6": {"$type": "DungeonEntry", "dungeonRandomList": [17, 18, 19, 20]},
            "7": {"$type": "DungeonQuitPoint", "pos": {"x": 1.0}},
            "8": {"$type": "SceneTransPoint", "areaId": 42, "gadgetId": 70110009,
                  "type": "TOWER", "forbidSimpleUnlock": true},
            "9": {"alias": "", "pos": {"z": 2.0}},
            "10": {"$type": "DungeonWayPoint", "tranPos": {"x": 3.0}, "unlocked": true},
            "11": {"$type": "DungeonSlipRevivePoint"},
            "12": {"$type": "DungeonEntry", "dungeonIds": [], "dungeonRosterList": [1]}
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
    fn dungeon_way_and_slip_revive_points_read_their_own_kinds() {
        let points: ScenePoints = serde_json::from_str(POINTS).unwrap();

        let way = points.get(PointId(10)).unwrap();
        assert_eq!(way.kind, ScenePointKind::DungeonWayPoint);
        assert_eq!(way.tran_pos, Vec3::new(3.0, 0.0, 0.0));
        let slip = points.get(PointId(11)).unwrap();
        assert_eq!(slip.kind, ScenePointKind::DungeonSlipRevivePoint);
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
    fn a_statue_point_reads_its_area_gadget_and_tower_type() {
        let points: ScenePoints = serde_json::from_str(POINTS).unwrap();

        let statue = points.get(PointId(8)).unwrap();
        assert_eq!(statue.area_id, 42);
        assert_eq!(statue.gadget_id, GadgetId(70110009));
        assert_eq!(statue.trans_type, TransPointType::Tower);
        assert!(statue.forbid_simple_unlock);
        let jump = points.get(PointId(1)).unwrap();
        assert!(jump.unlocked);
        assert_eq!(jump.trans_type, TransPointType::Normal);
    }

    #[test]
    fn the_trans_type_defaults_to_normal_and_unlocked_to_false() {
        let points: ScenePoints = serde_json::from_str(POINTS).unwrap();
        let point = |id| points.get(PointId(id)).unwrap();

        assert_eq!(
            (point(1).trans_type, point(1).unlocked),
            (TransPointType::Normal, true)
        );
        assert_eq!(
            (point(3).trans_type, point(3).unlocked),
            (TransPointType::Tower, false)
        );
        assert_eq!(point(5).trans_type, TransPointType::Portal);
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
    fn a_dungeon_entry_reads_its_dungeons_in_order() {
        let points: ScenePoints = serde_json::from_str(POINTS).unwrap();

        let entry = points.get(PointId(5)).unwrap();
        assert_eq!(entry.dungeon_ids, [DungeonId(5010), DungeonId(5008)]);
        assert!(points.get(PointId(1)).unwrap().dungeon_ids.is_empty());
    }

    #[test]
    fn a_daily_domain_entry_reads_its_random_list() {
        let points: ScenePoints = serde_json::from_str(POINTS).unwrap();

        let daily = points.get(PointId(6)).unwrap();
        assert_eq!(daily.dungeon_random_list, [17, 18, 19, 20]);
        assert!(daily.dungeon_ids.is_empty());
        let entry = points.get(PointId(5)).unwrap();
        assert!(entry.dungeon_random_list.is_empty());
    }

    #[test]
    fn a_weekly_trial_entry_reads_its_roster_list() {
        let points: ScenePoints = serde_json::from_str(POINTS).unwrap();

        let trial = points.get(PointId(12)).unwrap();
        assert_eq!(trial.dungeon_roster_list, [1]);
        let daily = points.get(PointId(6)).unwrap();
        assert!(daily.dungeon_roster_list.is_empty());
    }

    #[test]
    fn an_empty_list_file_holds_no_points() {
        let points: ScenePoints = serde_json::from_str("[]").unwrap();

        assert!(points.points.is_empty());
    }
}
