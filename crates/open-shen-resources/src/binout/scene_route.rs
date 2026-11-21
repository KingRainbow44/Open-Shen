use std::collections::BTreeMap;

use open_shen_types::{SceneId, Vec3};
use serde::Deserialize;

use crate::error::PackError;
use crate::table::{Row, Table};

/// `BinOutput/LevelDesign/Routes`, official `JsonConfigMgr::findSceneRouteConfig`.
#[derive(Debug, Default)]
pub struct SceneRoutes {
    by_scene: BTreeMap<SceneId, Table<SceneRoute>>,
}

/// One block's file, `{"sceneId": 3, "routes": [...]}`; some files have no `routes`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RouteFile {
    pub scene_id: SceneId,
    pub routes: Vec<SceneRoute>,
}

/// Official `ConfigRoute`, the fields `PlatformRoute::init` reads.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SceneRoute {
    pub local_id: u32,
    #[serde(rename = "type")]
    pub route_type: SceneRouteType,
    pub is_forward: bool,
    pub points: Vec<RouteWaypoint>,
    pub is_simulate_temp_route_by_time: bool,
    pub rot_type: RotType,
    pub rot_angle_type: RotAngleType,
}

impl Default for SceneRoute {
    fn default() -> Self {
        Self {
            local_id: 0,
            route_type: SceneRouteType::OneWay,
            is_forward: true,
            points: Vec::new(),
            is_simulate_temp_route_by_time: false,
            rot_type: RotType::default(),
            rot_angle_type: RotAngleType::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum SceneRouteType {
    #[default]
    OneWay,
    Reciprocate,
    Loop,
}

/// Official `RotType`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum RotType {
    #[default]
    #[serde(rename = "ROT_NONE")]
    None,
    #[serde(rename = "ROT_ANGLE")]
    Angle,
    #[serde(rename = "ROT_ROUND")]
    Round,
}

/// Official `RotAngleType`, the axis a `ROT_ANGLE` route turns about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum RotAngleType {
    #[default]
    #[serde(rename = "ROT_ANGLE_X")]
    X,
    #[serde(rename = "ROT_ANGLE_Y")]
    Y,
    #[serde(rename = "ROT_ANGLE_Z")]
    Z,
}

/// Official `ConfigWaypoint`; turn speeds are degrees a second, dirs euler degrees.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RouteWaypoint {
    pub pos: Vec3,
    #[serde(rename = "waitTime")]
    pub wait_s: f32,
    pub target_velocity: f32,
    pub has_reach_event: bool,
    pub reach_stop: bool,
    pub rot_round_reach_dir: Vec3,
    pub rot_round_leave_dir: Vec3,
    pub rot_angle_wait_speed: f32,
    pub rot_angle_move_speed: f32,
    pub rot_round_reach_rounds: i32,
    pub rot_round_wait_rounds: i32,
}

impl Row for SceneRoute {
    type Key = u32;
    fn key(&self) -> u32 {
        self.local_id
    }
}

impl SceneRoutes {
    /// A scene's routes spread over its block files; one id twice in a scene fails, as official.
    pub fn from_files(dir: &str, files: Vec<(String, RouteFile)>) -> Result<Self, PackError> {
        let mut rows: BTreeMap<SceneId, Vec<SceneRoute>> = BTreeMap::new();
        for (_, file) in files {
            rows.entry(file.scene_id).or_default().extend(file.routes);
        }

        let mut by_scene = BTreeMap::new();
        for (scene, routes) in rows {
            let table = Table::from_rows(&format!("{dir} (scene {})", scene.0), routes)?;
            by_scene.insert(scene, table);
        }
        Ok(Self { by_scene })
    }

    pub fn get(&self, scene: SceneId, route_id: u32) -> Option<&SceneRoute> {
        self.by_scene.get(&scene)?.get(route_id)
    }

    pub fn len(&self) -> usize {
        self.by_scene.values().map(Table::len).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLOCK: &str = r#"{"sceneId": 3, "routes": [
        {"localId": 310600152, "name": "Platform_310600152", "rotType": "ROT_ROUND",
         "_isUsePreStopMove": true,
         "points": [
            {"pos": {"x": -843.5, "y": 99.5, "z": 1887.5}, "targetVelocity": 4.5},
            {"pos": {"x": -843.0, "z": 1872.5}, "targetVelocity": 4.5, "waitTime": 1.5,
             "reachStop": true, "rotRoundReachDir": {"y": 177.0}},
            {"pos": {"x": -850.5, "y": 111.5, "z": 1865.0}, "targetVelocity": 4.5,
             "hasReachEvent": true, "reachStop": true}
         ]},
        {"localId": 310600153, "type": "Loop", "isForward": false,
         "isSimulateTempRouteByTime": true, "points": []}
    ]}"#;

    fn file(json: &str) -> (String, RouteFile) {
        (
            "scene3_-1_1_routes.json".to_owned(),
            serde_json::from_str(json).unwrap(),
        )
    }

    #[test]
    fn a_route_reads_the_waypoint_fields_official_platform_routes_use() {
        let routes =
            SceneRoutes::from_files("BinOutput/LevelDesign/Routes", vec![file(BLOCK)]).unwrap();

        let seelie = routes.get(SceneId(3), 310600152).unwrap();
        assert_eq!(seelie.route_type, SceneRouteType::OneWay);
        assert!(seelie.is_forward);
        assert!(!seelie.is_simulate_temp_route_by_time);
        let [first, stop, end] = seelie.points.as_slice() else {
            panic!("three points");
        };
        assert_eq!(first.pos, Vec3::new(-843.5, 99.5, 1887.5));
        assert_eq!((first.target_velocity, first.wait_s), (4.5, 0.0));
        assert!(!first.has_reach_event && !first.reach_stop);
        assert_eq!(stop.pos, Vec3::new(-843.0, 0.0, 1872.5));
        assert_eq!(stop.wait_s, 1.5);
        assert!(stop.reach_stop && !stop.has_reach_event);
        assert!(end.has_reach_event && end.reach_stop);

        let looped = routes.get(SceneId(3), 310600153).unwrap();
        assert_eq!(looped.route_type, SceneRouteType::Loop);
        assert!(!looped.is_forward);
        assert!(looped.is_simulate_temp_route_by_time);
    }

    #[test]
    fn a_route_reads_its_rotation_type_axis_and_waypoint_turns() {
        let angled = file(
            r#"{"sceneId": 3, "routes": [
            {"localId": 3003233, "type": "Reciprocate", "rotType": "ROT_ANGLE",
             "rotAngleType": "ROT_ANGLE_Y", "points": [
                {"pos": {"x": 1.0}, "targetVelocity": 2.0, "waitTime": 1.0,
                 "rotAngleWaitSpeed": 45.0, "rotAngleMoveSpeed": 90.0},
                {"pos": {"x": 5.0}, "targetVelocity": 2.0, "rotRoundReachRounds": 1,
                 "rotRoundWaitRounds": -2, "rotRoundLeaveDir": {"x": 10.0, "y": 20.0}}
             ]}]}"#,
        );
        let routes = SceneRoutes::from_files("Routes", vec![file(BLOCK), angled]).unwrap();

        let seelie = routes.get(SceneId(3), 310600152).unwrap();
        assert_eq!(seelie.rot_type, RotType::Round);
        assert_eq!(seelie.rot_angle_type, RotAngleType::X);
        assert_eq!(
            seelie.points[1].rot_round_reach_dir,
            Vec3::new(0.0, 177.0, 0.0)
        );
        assert_eq!(seelie.points[0].rot_round_reach_dir, Vec3::ZERO);
        let plain = routes.get(SceneId(3), 310600153).unwrap();
        assert_eq!(plain.rot_type, RotType::None);

        let target = routes.get(SceneId(3), 3003233).unwrap();
        assert_eq!(target.rot_type, RotType::Angle);
        assert_eq!(target.rot_angle_type, RotAngleType::Y);
        let [first, second] = target.points.as_slice() else {
            panic!("two points");
        };
        assert_eq!(
            (first.rot_angle_wait_speed, first.rot_angle_move_speed),
            (45.0, 90.0)
        );
        assert_eq!(
            (second.rot_round_reach_rounds, second.rot_round_wait_rounds),
            (1, -2)
        );
        assert_eq!(second.rot_round_leave_dir, Vec3::new(10.0, 20.0, 0.0));
    }

    #[test]
    fn routes_are_found_by_the_scene_of_their_file_and_their_id() {
        let other = file(r#"{"sceneId": 3, "routes": [{"localId": 7}]}"#);
        let empty = file(r#"{"sceneId": 1003}"#);
        let elsewhere = file(r#"{"sceneId": 4, "routes": [{"localId": 7}]}"#);
        let routes =
            SceneRoutes::from_files("Routes", vec![file(BLOCK), other, empty, elsewhere]).unwrap();

        assert!(routes.get(SceneId(3), 7).is_some());
        assert!(routes.get(SceneId(4), 7).is_some());
        assert!(routes.get(SceneId(4), 310600152).is_none());
        assert!(routes.get(SceneId(1003), 7).is_none());
        assert!(routes.get(SceneId(3), 8).is_none());
        assert_eq!(routes.len(), 4);
    }

    #[test]
    fn a_route_id_twice_in_one_scene_fails_even_across_block_files() {
        let again = file(r#"{"sceneId": 3, "routes": [{"localId": 310600153}]}"#);

        let error = SceneRoutes::from_files("Routes", vec![file(BLOCK), again]);
        assert!(matches!(error, Err(PackError::DuplicateKey { .. })));
    }

    #[test]
    fn an_unknown_route_type_fails_the_file() {
        let parsed: Result<RouteFile, _> =
            serde_json::from_str(r#"{"sceneId": 3, "routes": [{"localId": 1, "type": "Bounce"}]}"#);
        assert!(parsed.is_err());
    }
}
