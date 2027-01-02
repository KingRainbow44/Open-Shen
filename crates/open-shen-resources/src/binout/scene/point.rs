use std::collections::{BTreeMap, HashMap};

use open_shen_types::{DungeonId, GadgetId, GroupId, PointId, SceneId, Vec3};
use serde::Deserialize;

use crate::excel::home::HomeCommonPos;

/// `BinOutput/Scene/Point/scene<N>_point.json`: `{"points": {"<id>": {"$type": ...}}}`.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ScenePoints {
    pub points: BTreeMap<PointId, ScenePoint>,
}

const MAX_ENTRANCE_SHIFT_M: f32 = 500.0;
const MAX_EXIT_SHIFT_M: f32 = 30.0;
const FISHPOND_POINT_TYPE: &str = "ConfigFishpondScenePoint";

/// A whole scene point file: its points and the local entities beside them.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct ScenePointFile {
    points: BTreeMap<PointId, ScenePoint>,
    /// By local entity id.
    entities: BTreeMap<u32, LocalEntity>,
}

/// A pond of the scene itself, born points absolute.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FishpondPoint {
    pub max_fish_count: u32,
    pub fish_born_pos_list: Vec<HomeCommonPos>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct LocalEntity {
    #[serde(rename = "$type")]
    kind: String,
    max_fish_count: u32,
    fish_born_pos_list: Vec<HomeCommonPos>,
}

impl ScenePointFile {
    /// The points, and the fishpond local entities by local entity id.
    pub(crate) fn split(self) -> (ScenePoints, Vec<(u32, FishpondPoint)>) {
        let entities = self.entities.into_iter();
        let ponds = entities
            .filter(|(_, entity)| entity.kind == FISHPOND_POINT_TYPE)
            .map(|(local_id, entity)| {
                let pond = FishpondPoint {
                    max_fish_count: entity.max_fish_count,
                    fish_born_pos_list: entity.fish_born_pos_list,
                };
                (local_id, pond)
            });

        let points = ScenePoints { points: self.points };

        (points, ponds.collect())
    }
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
    /// Unlocking adds it times `CONST_VALUE_EXPLORE` explore points.
    pub explore_ratio: u32,
    pub gadget_id: GadgetId,
    /// Unlocked from the start, checked after the saved sets.
    pub unlocked: bool,
    pub forbid_simple_unlock: bool,
    /// The client builds no door until a group unfreezes the point.
    pub group_limit: bool,
    #[serde(rename = "type")]
    pub trans_type: TransPointType,
    /// On a `DungeonEntry`: the dungeons its panel lists, in panel order.
    pub dungeon_ids: Vec<DungeonId>,
    /// `RoleCombat` on the Theater's entrance and its marker on the map.
    pub dungeon_entry_type: String,
    /// On a daily domain's `DungeonEntry`: `DailyDungeonConfigData` ids, listed after `dungeonIds`.
    pub dungeon_random_list: Vec<u32>,
    /// On a weekly trial's `DungeonEntry`: `DungeonRosterConfigData` ids, listed after the rest.
    pub dungeon_roster_list: Vec<u32>,
    /// On a `DungeonExit`: the `DungeonEntry` of its own scene that it stands beside.
    pub entry_point_id: PointId,
    /// On a `TOWER`: what it adds to its scene's spring once unlocked.
    pub max_spring_volume: u32,
    pub is_forbid_avatar_revive: bool,
    pub is_forbid_avatar_auto_use_spring: bool,
    /// On a dungeon way or slip revive point: the groups a revive there refreshes.
    pub group_ids: Vec<GroupId>,
    /// On a `SceneVehicleSummonPoint`: the one vehicle its client asks for.
    pub vehicle_gadget_id: GadgetId,
}

impl ScenePoint {
    /// Where an arrival at the point stands and faces.
    pub fn arrival(&self) -> (Vec3, Vec3) {
        // Scene 3's entrance 1536 holds a spot of the room behind it, out here that's the void.
        let max_shift_m = match self.kind {
            ScenePointKind::DungeonEntry => MAX_ENTRANCE_SHIFT_M,
            ScenePointKind::DungeonExit => MAX_EXIT_SHIFT_M,
            _ => f32::INFINITY,
        };
        let too_far = self.pos != Vec3::ZERO && self.pos.distance(self.tran_pos) > max_shift_m;

        if self.tran_pos == Vec3::ZERO || too_far {
            (self.pos, self.rot)
        } else {
            (self.tran_pos, self.tran_rot)
        }
    }

    pub fn summons(&self, vehicle: GadgetId) -> bool {
        self.kind == ScenePointKind::SceneVehicleSummonPoint && self.vehicle_gadget_id == vehicle
    }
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
    /// True for `SceneTransPoint` and the point classes deriving from it.
    pub const fn is_trans_point(self) -> bool {
        matches!(
            self,
            Self::SceneTransPoint | Self::VirtualTransPoint | Self::DungeonEntry
        )
    }
}

/// Only `Normal` points unlock from `UnlockTransPointReq`.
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

    /// Where a run entered at the point comes out: at the exit beside a dungeon's entrance.
    pub fn way_out(&self, id: PointId) -> Option<(Vec3, Vec3)> {
        let point = self.get(id)?;

        Some(self.exit_beside(id).unwrap_or(point).arrival())
    }

    /// The exit beside a dungeon's entrance, if it has one.
    pub fn exit_beside(&self, id: PointId) -> Option<&ScenePoint> {
        self.get(id)
            .filter(|point| point.kind == ScenePointKind::DungeonEntry)?;

        self.points
            .values()
            .find(|exit| exit.kind == ScenePointKind::DungeonExit && exit.entry_point_id == id)
    }
}

/// Each dungeon's entry point, found through the dungeon exits whose entry lists it.
pub fn dungeon_entrances(scenes: &HashMap<SceneId, ScenePoints>) -> BTreeMap<DungeonId, PointId> {
    // Sorted for consistent loading.
    let mut scenes: Vec<_> = scenes.iter().collect();
    scenes.sort_by_key(|(scene, _)| **scene);

    let mut entrances = BTreeMap::new();
    for (_, file) in scenes {
        let exits = file.points.values();
        for exit in exits.filter(|point| point.kind == ScenePointKind::DungeonExit) {
            let Some(entry) = file.get(exit.entry_point_id) else {
                continue;
            };

            if entry.kind != ScenePointKind::DungeonEntry {
                continue;
            }

            for &dungeon in &entry.dungeon_ids {
                entrances.insert(dungeon, exit.entry_point_id);
            }
        }
    }

    entrances
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 1 has the exit 2, 3 holds a spot of its room, 4 one beside it, 5 none, 7 is no entrance.
    const DOORS: &str = r#"{
        "points": {
            "1": {"$type": "DungeonEntry", "pos": {"x": 1895.0, "y": 253.0, "z": 9220.0},
                  "tranPos": {"x": 1261.0, "y": 245.0, "z": 9228.0}},
            "2": {"$type": "DungeonExit", "entryPointId": 1, "rot": {"y": 90.0},
                  "pos": {"x": 1893.0, "y": 253.0, "z": 9217.0}},
            "3": {"$type": "DungeonEntry", "pos": {"x": 3449.0, "y": 455.0, "z": 4636.0},
                  "tranPos": {"z": 22.0}},
            "4": {"$type": "DungeonEntry", "pos": {"x": 1.0}, "tranPos": {"x": 5.0}},
            "5": {"$type": "DungeonEntry", "pos": {"x": 7.0}},
            "7": {"$type": "SceneTransPoint", "pos": {"x": 1.0}, "tranPos": {"x": 9000.0}},
            "8": {"$type": "DungeonExit", "entryPointId": 7, "pos": {"x": 3.0}},
            "9": {"$type": "DungeonExit", "pos": {"x": 1.0}, "tranPos": {"x": 200.0}},
            "10": {"$type": "DungeonExit", "pos": {"x": 1.0}, "tranPos": {"x": 12.0}}
        }
    }"#;
    const POINTS: &str = r#"{
        "points": {
            "1": {"$type": "PersonalSceneJumpPoint", "gadgetId": 70010002,
                  "pos": {"x": 104.5, "y": 10.5, "z": 126.25}, "rot": {"y": 180.5},
                  "tranPos": {"x": 9617.5, "y": -323.0, "z": 4350.75}, "tranRot": {"y": 154.0},
                  "tranSceneId": 3, "unlocked": true},
            "3": {"$type": "SceneTransPoint", "type": "TOWER"},
            "5": {"$type": "DungeonEntry", "type": "PORTAL", "dungeonIds": [5010, 5008]},
            "6": {"$type": "DungeonEntry", "dungeonRandomList": [17, 18, 19, 20],
                  "groupLimit": true},
            "7": {"$type": "DungeonQuitPoint", "pos": {"x": 1.0}},
            "8": {"$type": "SceneTransPoint", "areaId": 42, "gadgetId": 70110009,
                  "type": "TOWER", "forbidSimpleUnlock": true, "maxSpringVolume": 5000,
                  "isForbidAvatarRevive": true, "isForbidAvatarAutoUseSpring": true},
            "9": {"alias": "", "pos": {"z": 2.0}},
            "10": {"$type": "DungeonWayPoint", "tranPos": {"x": 3.0}, "unlocked": true},
            "11": {"$type": "DungeonSlipRevivePoint", "groupIds": [201024003, 201024017]},
            "12": {"$type": "DungeonEntry", "dungeonIds": [], "dungeonRosterList": [1]},
            "13": {"$type": "DungeonExit", "entryPointId": 5},
            "14": {"$type": "DungeonExit", "entryPointId": 1},
            "15": {"$type": "DungeonExit", "entryPointId": 99},
            "16": {"$type": "SceneVehicleSummonPoint", "vehicleGadgetId": 45001001}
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
        assert_eq!(slip.group_ids, [GroupId(201_024_003), GroupId(201_024_017)]);
        assert!(way.group_ids.is_empty());
    }

    #[test]
    fn a_summon_point_calls_its_own_vehicle_and_no_other_point_calls_any() {
        let points: ScenePoints = serde_json::from_str(POINTS).unwrap();
        let summons = |point, vehicle| {
            let point = points.get(PointId(point)).unwrap();
            point.summons(GadgetId(vehicle))
        };

        assert!(summons(16, 45001001));
        assert!(!summons(16, 45002001));
        assert!(!summons(3, 45001001));
        assert!(!summons(3, 0));
    }

    #[test]
    fn a_run_comes_out_at_the_exit_of_its_entrance() {
        let points: ScenePoints = serde_json::from_str(DOORS).unwrap();
        let way_out = |id| points.way_out(PointId(id)).unwrap();

        assert_eq!(
            way_out(1),
            (Vec3::new(1893.0, 253.0, 9217.0), Vec3::new(0.0, 90.0, 0.0))
        );
        assert_eq!(way_out(3).0, Vec3::new(3449.0, 455.0, 4636.0));
        assert_eq!(way_out(4).0, Vec3::new(5.0, 0.0, 0.0));
        assert_eq!(way_out(5).0, Vec3::new(7.0, 0.0, 0.0));
        assert_eq!(points.way_out(PointId(99)), None);
    }

    #[test]
    fn an_arrival_at_a_door_stays_near_it() {
        let points: ScenePoints = serde_json::from_str(DOORS).unwrap();
        let arrival = |id| points.get(PointId(id)).unwrap().arrival().0;

        assert_eq!(arrival(3), Vec3::new(3449.0, 455.0, 4636.0));
        assert_eq!(arrival(4), Vec3::new(5.0, 0.0, 0.0));
        assert_eq!(arrival(7), Vec3::new(9000.0, 0.0, 0.0));
        assert_eq!(arrival(9), Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(arrival(10), Vec3::new(12.0, 0.0, 0.0));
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
        assert_eq!(statue.max_spring_volume, 5000);
        assert!(statue.is_forbid_avatar_revive && statue.is_forbid_avatar_auto_use_spring);

        let bare = points.get(PointId(3)).unwrap();
        assert_eq!(bare.max_spring_volume, 0);
        assert!(!bare.is_forbid_avatar_revive && !bare.is_forbid_avatar_auto_use_spring);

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
    fn a_group_limited_entry_reads_its_limit() {
        let points: ScenePoints = serde_json::from_str(POINTS).unwrap();

        assert!(points.get(PointId(6)).unwrap().group_limit);
        assert!(!points.get(PointId(5)).unwrap().group_limit);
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
    fn each_dungeon_of_an_entry_an_exit_names_enters_at_that_entry() {
        let points: ScenePoints = serde_json::from_str(POINTS).unwrap();
        let scenes = HashMap::from([(SceneId(3), points)]);

        let entrances = dungeon_entrances(&scenes);

        let expected = [(DungeonId(5008), PointId(5)), (DungeonId(5010), PointId(5))];
        assert_eq!(entrances, BTreeMap::from(expected));
    }

    #[test]
    fn a_point_file_splits_off_its_fishpond_local_entities() {
        let json = r#"{"IFNMLHIOCPN": {}, "entities": {
            "1": {"$type": "ConfigLocalInteractEntity", "gadgetId": 77311002},
            "2": {"$type": "ConfigFishpondScenePoint", "maxFishCount": 5, "fishBornPosList": [
                {"position": {"x": 431.9292, "y": 345.8, "z": 475.12}, "rotation": {"y": 315.0}}]}
        }}"#;

        let file: ScenePointFile = serde_json::from_str(json).unwrap();
        let (points, ponds) = file.split();

        assert!(points.points.is_empty());

        assert_eq!(ponds.len(), 1);

        let (local_id, pond) = &ponds[0];
        assert_eq!(*local_id, 2);
        assert_eq!(pond.max_fish_count, 5);
        assert_eq!(pond.fish_born_pos_list[0].position.x, 431.9292);
        assert_eq!(pond.fish_born_pos_list[0].rotation.y, 315.0);
    }

    #[test]
    fn an_empty_list_file_holds_no_points() {
        let points: ScenePoints = serde_json::from_str("[]").unwrap();

        assert!(points.points.is_empty());
    }
}
