use open_shen_types::Vec3;
use serde::Deserialize;

use crate::binout::world_area::{AreaPolygon, WorldAreaShapes};

/// `ZONE_AMBUSH_MONSTER`, the bit official `CreateMonsterFaceAvatar` asks for.
pub const ZONE_AMBUSH_MONSTER: u32 = 8;

/// `ZONE_ANIMAL`, the bit official `SceneEnvAnimalComp::randomAnimal` asks for.
pub const ZONE_ANIMAL: u32 = 1;

/// `ZONE_RAND_TASK`, one of the bits official `SceneEncounterComp` asks for.
pub const ZONE_RAND_TASK: u32 = 2;

/// `ZONE_RAND_QUEST`, the other bit official `SceneEncounterComp` asks for.
pub const ZONE_RAND_QUEST: u32 = 4;

/// `Scripts/Scene/<N>/scene<N>_environment.json`, in file order.
#[derive(Debug, Default, Deserialize)]
#[serde(from = "Vec<ZoneEntry>")]
pub struct EnvironmentZones {
    pub zones: Vec<EnvironmentZone>,
}

#[derive(Debug, Default)]
pub struct EnvironmentZone {
    pub area_id: u32,
    pub polygon: AreaPolygon,
    pub bottom: f32,
    pub top: f32,
    pub is_use_height_range: bool,
    /// Official `zoneBitType`, which the files lack: the OR of their `eventTypeList`.
    pub zone_bits: u32,
    /// `ENVIRONMENT_GRASS` and the like, an `EnvAnimalWeightExcelConfigData` row.
    pub env_type: String,
    /// 0 is no cap.
    pub animal_max_num: u32,
    /// 0 never resets the zone's count.
    pub refresh_time_s: u32,
    /// The zone level a random task here takes its revise level and drop from.
    pub level: u32,
    /// `RAND_TASK_CONTENT_CLEANUP` and the like; empty picks from `task_ids` instead.
    pub task_type: String,
    pub task_ids: Vec<u32>,
    pub choose_possible_point: bool,
    pub possible_points: Vec<Vec3>,
    /// Official `random_quest_entrance_id_list`; empty takes the random quest const's entrance.
    pub random_quest_entrance_ids: Vec<u32>,
}

impl EnvironmentZones {
    /// Official `findConfigEnvironmentZone`: the first zone of `area_id` sharing a bit of `bits`.
    pub fn find(&self, area_id: u32, pos: Vec3, bits: u32) -> Option<&EnvironmentZone> {
        self.position(area_id, pos, bits)
            .map(|index| &self.zones[index])
    }

    /// Moves each `ZONE_ANIMAL` zone to the level-1 polygon holding its vertex mean, if any.
    pub(crate) fn retag_animal_areas(&mut self, shapes: &WorldAreaShapes) {
        let animal_zones = self
            .zones
            .iter_mut()
            .filter(|zone| zone.zone_bits & ZONE_ANIMAL != 0);
        for zone in animal_zones {
            let points = &zone.polygon.road_points;
            if points.is_empty() {
                continue;
            }

            let mean =
                points.iter().fold(Vec3::ZERO, |sum, &point| sum + point) / points.len() as f32;
            let around = shapes.level1.iter().find(|(_, area)| area.contains(mean));
            if let Some((&area_id, _)) = around {
                zone.area_id = area_id;
            }
        }
    }

    /// `find`'s zone as its file index, official's `index`.
    pub fn position(&self, area_id: u32, pos: Vec3, bits: u32) -> Option<usize> {
        self.zones.iter().position(|zone| {
            zone.area_id == area_id
                && zone.zone_bits & bits != 0
                && (!zone.is_use_height_range || (zone.bottom..=zone.top).contains(&pos.y))
                && zone.polygon.contains(pos)
        })
    }
}

/// `{"areaId": 1, "pointVec": [{"x": 2736.2, "y": -1681.4}], "eventTypeList": ["ZONE_ANIMAL"]}`.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct ZoneEntry {
    area_id: u32,
    point_vec: Vec<PlanePoint>,
    bottom: f32,
    top: f32,
    is_use_height_range: bool,
    event_type_list: Vec<String>,
    env_type: String,
    animal_max_num: u32,
    refresh_time: u32,
    level: u32,
    task_type: String,
    task_id_list: Vec<u32>,
    choose_possible_point: bool,
    possible_point_vec: Vec<Vec3>,
    random_quest_entrance_id_list: Vec<u32>,
}

/// A map point; its `y` is the world's z.
#[derive(Default, Deserialize)]
#[serde(default)]
pub(crate) struct PlanePoint {
    pub(crate) x: f32,
    pub(crate) y: f32,
}

impl PlanePoint {
    pub(crate) fn polygon(points: &[Self]) -> AreaPolygon {
        let road_points = points.iter().map(|point| Vec3::new(point.x, 0.0, point.y));
        AreaPolygon {
            road_points: road_points.collect(),
        }
    }
}

impl From<Vec<ZoneEntry>> for EnvironmentZones {
    fn from(entries: Vec<ZoneEntry>) -> Self {
        let zones = entries
            .into_iter()
            .map(|entry| EnvironmentZone {
                area_id: entry.area_id,
                polygon: PlanePoint::polygon(&entry.point_vec),
                bottom: entry.bottom,
                top: entry.top,
                is_use_height_range: entry.is_use_height_range,
                zone_bits: entry
                    .event_type_list
                    .iter()
                    .fold(0, |bits, name| bits | zone_bit(name)),
                env_type: entry.env_type,
                animal_max_num: entry.animal_max_num,
                refresh_time_s: entry.refresh_time,
                level: entry.level,
                task_type: entry.task_type,
                task_ids: entry.task_id_list,
                choose_possible_point: entry.choose_possible_point,
                possible_points: entry.possible_point_vec,
                random_quest_entrance_ids: entry.random_quest_entrance_id_list,
            })
            .collect();
        Self { zones }
    }
}

/// Official 3.4 `EnvZoneEventType`; the 7.2 client holds the same values.
fn zone_bit(name: &str) -> u32 {
    match name {
        "ZONE_ANIMAL" => ZONE_ANIMAL,
        "ZONE_RAND_TASK" => ZONE_RAND_TASK,
        "ZONE_RAND_QUEST" => ZONE_RAND_QUEST,
        "ZONE_AMBUSH_MONSTER" => ZONE_AMBUSH_MONSTER,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"[
        {"areaId": 2, "pointVec": [{"x": 0, "y": 0}, {"x": 10, "y": 0}, {"x": 10, "y": 10},
            {"x": 0, "y": 10}], "bottom": -1000.0, "top": 1000.0,
            "eventTypeList": ["ZONE_ANIMAL"], "envType": "ENVIRONMENT_CRAB",
            "animalMaxNum": 3, "refreshTime": 600},
        {"areaId": 2, "pointVec": [{"x": 0, "y": 0}, {"x": 10, "y": 0}, {"x": 10, "y": 10},
            {"x": 0, "y": 10}], "bottom": 5.0, "top": 20.0, "isUseHeightRange": true,
            "eventTypeList": ["ZONE_RAND_TASK", "ZONE_AMBUSH_MONSTER"], "level": 13,
            "taskType": "RAND_TASK_CONTENT_CLEANUP", "taskIdList": [4, 5],
            "choosePossiblePoint": true, "possiblePointVec": [{"x": 1.5, "y": 2.0, "z": 3.0}],
            "randomQuestEntranceIdList": [101, 102]},
        {"areaId": 3, "pointVec": [{"x": 0, "y": 0}, {"x": 10, "y": 0}, {"x": 10, "y": 10}],
            "eventTypeList": ["ZONE_AMBUSH_MONSTER", "ZONE_SOMETHING_NEW"]}
    ]"#;

    fn zones() -> EnvironmentZones {
        serde_json::from_str(FILE).unwrap()
    }

    #[test]
    fn zone_bits_are_the_or_of_the_event_types_and_unknown_names_add_none() {
        let bits: Vec<u32> = zones().zones.iter().map(|zone| zone.zone_bits).collect();

        assert_eq!(bits, [1, 2 | 8, 8]);
    }

    #[test]
    fn an_animal_zone_reads_its_env_type_cap_and_refresh_time() {
        let zones = zones();
        let zone = &zones.zones[0];

        assert_eq!(zone.env_type, "ENVIRONMENT_CRAB");
        assert_eq!((zone.animal_max_num, zone.refresh_time_s), (3, 600));
        assert_eq!(zones.zones[1].env_type, "");
    }

    #[test]
    fn a_rand_task_zone_reads_its_level_task_choice_and_possible_points() {
        let zones = zones();
        let zone = &zones.zones[1];

        assert_eq!(zone.level, 13);
        assert_eq!(zone.task_type, "RAND_TASK_CONTENT_CLEANUP");
        assert_eq!(zone.task_ids, [4, 5]);
        assert!(zone.choose_possible_point);
        assert_eq!(zone.possible_points, [Vec3::new(1.5, 2.0, 3.0)]);
        assert!(zones.zones[0].possible_points.is_empty());
    }

    #[test]
    fn a_zone_reads_its_random_quest_entrances() {
        let zones = zones();

        assert_eq!(zones.zones[1].random_quest_entrance_ids, [101, 102]);
        assert!(zones.zones[0].random_quest_entrance_ids.is_empty());
    }

    #[test]
    fn position_is_the_file_index_of_the_zone_find_answers() {
        let zones = zones();
        let inside = Vec3::new(5.0, 10.0, 5.0);

        assert_eq!(zones.position(2, inside, ZONE_AMBUSH_MONSTER), Some(1));
        assert_eq!(zones.position(2, inside, ZONE_ANIMAL), Some(0));
        assert_eq!(zones.position(4, inside, ZONE_ANIMAL), None);
    }

    fn square(low: f32, high: f32) -> AreaPolygon {
        let corners = [(low, low), (high, low), (high, high), (low, high)];
        let road_points = corners.iter().map(|&(x, z)| Vec3::new(x, 0.0, z)).collect();
        AreaPolygon { road_points }
    }

    #[test]
    fn animal_zones_take_the_level_one_area_around_their_vertex_mean() {
        let mut zones = zones();
        let shapes = WorldAreaShapes {
            level1: [(9, square(-100.0, 100.0))].into(),
        };

        zones.retag_animal_areas(&shapes);

        let areas: Vec<u32> = zones.zones.iter().map(|zone| zone.area_id).collect();
        assert_eq!(areas, [9, 2, 3]);
    }

    #[test]
    fn an_animal_zone_outside_every_level_one_polygon_keeps_its_file_area() {
        let mut zones = zones();
        let shapes = WorldAreaShapes {
            level1: [(9, square(6.0, 100.0))].into(),
        };

        zones.retag_animal_areas(&shapes);

        assert_eq!(zones.zones[0].area_id, 2);
    }

    #[test]
    fn the_map_points_y_is_the_world_z() {
        let zones = zones();
        let zone = &zones.zones[0];

        assert_eq!(zone.area_id, 2);
        assert_eq!(zone.polygon.road_points[2], Vec3::new(10.0, 0.0, 10.0));
    }

    #[test]
    fn find_needs_the_area_a_shared_bit_the_height_range_and_the_polygon() {
        let zones = zones();
        let inside = Vec3::new(5.0, 10.0, 5.0);

        let found = zones.find(2, inside, ZONE_AMBUSH_MONSTER).unwrap();
        assert!(found.is_use_height_range);
        assert!(
            zones
                .find(2, inside, 1)
                .is_some_and(|zone| zone.zone_bits == 1)
        );
        assert!(zones.find(4, inside, ZONE_AMBUSH_MONSTER).is_none());
        assert!(zones.find(2, inside, 4).is_none());
        let below = Vec3::new(5.0, 0.0, 5.0);
        assert!(zones.find(2, below, ZONE_AMBUSH_MONSTER).is_none());
        let outside = Vec3::new(15.0, 10.0, 5.0);
        assert!(zones.find(2, outside, ZONE_AMBUSH_MONSTER).is_none());
        // Area 3's triangle has no height range, so any height inside it is found.
        let high = Vec3::new(8.0, 5000.0, 2.0);
        assert!(zones.find(3, high, ZONE_AMBUSH_MONSTER).is_some());
        let off_the_triangle = Vec3::new(2.0, 0.0, 8.0);
        assert!(
            zones
                .find(3, off_the_triangle, ZONE_AMBUSH_MONSTER)
                .is_none()
        );
    }
}
