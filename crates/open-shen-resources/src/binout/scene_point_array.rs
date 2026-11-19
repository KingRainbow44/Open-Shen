use std::collections::BTreeMap;

use open_shen_types::{SceneId, Vec3};
use serde::Deserialize;

use crate::error::PackError;
use crate::table::{Row, Table};

/// `BinOutput/Scene/PointArray/scene<N>_point_array.json`, official `findScenePointArray`.
#[derive(Debug, Default)]
pub struct ScenePointArrays {
    by_scene: BTreeMap<SceneId, Table<PointArray>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PointArray {
    pub point_array_id: u32,
    pub platform_point_list: Vec<PlatformPoint>,
    pub is_simulate_temp_route_by_time: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlatformPoint {
    pub point_id: u32,
    pub position: Vec3,
    pub rotation: Vec3,
    pub velocity: f32,
    pub time: f32,
    pub rot_axis: Vec3,
    /// Degrees per second.
    pub rot_speed: f32,
    pub arrive_range: f32,
    pub is_reach_event: bool,
}

impl Row for PointArray {
    type Key = u32;
    fn key(&self) -> u32 {
        self.point_array_id
    }
}

impl ScenePointArrays {
    /// One scene's arrays; a duplicate array id fails like any table's duplicate key.
    pub fn insert(
        &mut self,
        path: &str,
        scene: SceneId,
        arrays: Vec<PointArray>,
    ) -> Result<(), PackError> {
        let table = Table::from_rows(path, arrays)?;
        self.by_scene.insert(scene, table);
        Ok(())
    }

    pub fn get(&self, scene: SceneId, point_array_id: u32) -> Option<&PointArray> {
        self.by_scene.get(&scene)?.get(point_array_id)
    }

    pub fn len(&self) -> usize {
        self.by_scene.values().map(Table::len).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl PointArray {
    pub fn point(&self, point_id: u32) -> Option<&PlatformPoint> {
        self.platform_point_list
            .iter()
            .find(|point| point.point_id == point_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ARRAYS: &str = r#"[
        {"configPointMap": null, "isMoveToRoutePointOnInit": false,
         "isSimulateTempRouteByTime": false, "pointArrayId": 322000031,
         "platformPointList": [
            {"arriveRange": 2.0, "isReachEvent": false, "pointId": 3,
             "position": {"x": 1752.5, "y": 256.5, "z": -913.5},
             "rotAxis": {"x": 0.0, "y": 0.0, "z": 0.0}, "rotSpeed": 0.0,
             "rotation": {"x": 0.0, "y": 90.0, "z": 0.0}, "time": 0.0, "velocity": 3.0},
            {"arriveRange": 1.0, "isReachEvent": true, "pointId": 1,
             "position": {"x": 1752.5, "y": 253.5, "z": -896.5},
             "rotAxis": {"x": 0.0, "y": 1.0, "z": 0.0}, "rotSpeed": 45.0,
             "rotation": {"x": 0.0, "y": 0.0, "z": 0.0}, "time": 2.5, "velocity": 0.0}
         ]},
        {"pointArrayId": 7, "platformPointList": []}
    ]"#;

    fn arrays() -> ScenePointArrays {
        let rows: Vec<PointArray> = serde_json::from_str(ARRAYS).unwrap();
        let mut arrays = ScenePointArrays::default();
        arrays
            .insert("scene3_point_array.json", SceneId(3), rows)
            .unwrap();
        arrays
    }

    #[test]
    fn scene_point_arrays_are_found_by_scene_and_id_with_points_in_file_order() {
        let arrays = arrays();

        let array = arrays.get(SceneId(3), 322000031).unwrap();
        let ids: Vec<u32> = array
            .platform_point_list
            .iter()
            .map(|point| point.point_id)
            .collect();
        assert_eq!(ids, [3, 1]);
        assert!(!array.is_simulate_temp_route_by_time);
        assert!(arrays.get(SceneId(3), 7).is_some());
        assert!(arrays.get(SceneId(3), 8).is_none());
        assert!(arrays.get(SceneId(4), 322000031).is_none());
        assert_eq!(arrays.len(), 2);
    }

    #[test]
    fn a_point_reads_every_field_official_routes_use() {
        let arrays = arrays();
        let array = arrays.get(SceneId(3), 322000031).unwrap();

        let point = array.point(1).unwrap();
        assert_eq!(point.position, Vec3::new(1752.5, 253.5, -896.5));
        assert_eq!(point.rot_axis, Vec3::new(0.0, 1.0, 0.0));
        assert_eq!(
            (point.rot_speed, point.time, point.velocity),
            (45.0, 2.5, 0.0)
        );
        assert_eq!(point.arrive_range, 1.0);
        assert!(point.is_reach_event);
        assert_eq!(array.point(3).unwrap().rotation, Vec3::new(0.0, 90.0, 0.0));
        assert!(array.point(2).is_none());
    }

    #[test]
    fn a_point_array_id_twice_in_one_scene_fails_the_insert() {
        let rows: Vec<PointArray> =
            serde_json::from_str(r#"[{"pointArrayId": 7}, {"pointArrayId": 7}]"#).unwrap();
        let mut arrays = ScenePointArrays::default();

        let error = arrays.insert("scene3_point_array.json", SceneId(3), rows);
        assert!(matches!(error, Err(PackError::DuplicateKey { .. })));
    }
}
