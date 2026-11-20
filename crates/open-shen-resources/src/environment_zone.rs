use open_shen_types::Vec3;
use serde::Deserialize;

use crate::binout::world_area::AreaPolygon;

/// `ZONE_AMBUSH_MONSTER`, the bit official `CreateMonsterFaceAvatar` asks for.
pub const ZONE_AMBUSH_MONSTER: u32 = 8;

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
}

impl EnvironmentZones {
    /// Official `findConfigEnvironmentZone`: the first zone of `area_id` sharing a bit of `bits`.
    pub fn find(&self, area_id: u32, pos: Vec3, bits: u32) -> Option<&EnvironmentZone> {
        self.zones.iter().find(|zone| {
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
}

/// A map point; its `y` is the world's z.
#[derive(Default, Deserialize)]
#[serde(default)]
struct PlanePoint {
    x: f32,
    y: f32,
}

impl From<Vec<ZoneEntry>> for EnvironmentZones {
    fn from(entries: Vec<ZoneEntry>) -> Self {
        let zones = entries
            .into_iter()
            .map(|entry| EnvironmentZone {
                area_id: entry.area_id,
                polygon: AreaPolygon {
                    road_points: entry
                        .point_vec
                        .iter()
                        .map(|point| Vec3::new(point.x, 0.0, point.y))
                        .collect(),
                },
                bottom: entry.bottom,
                top: entry.top,
                is_use_height_range: entry.is_use_height_range,
                zone_bits: entry
                    .event_type_list
                    .iter()
                    .fold(0, |bits, name| bits | zone_bit(name)),
            })
            .collect();
        Self { zones }
    }
}

/// Official 3.4 `EnvZoneEventType`; the 7.2 client holds the same values.
fn zone_bit(name: &str) -> u32 {
    match name {
        "ZONE_ANIMAL" => 1,
        "ZONE_RAND_TASK" => 2,
        "ZONE_RAND_QUEST" => 4,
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
            "eventTypeList": ["ZONE_ANIMAL"]},
        {"areaId": 2, "pointVec": [{"x": 0, "y": 0}, {"x": 10, "y": 0}, {"x": 10, "y": 10},
            {"x": 0, "y": 10}], "bottom": 5.0, "top": 20.0, "isUseHeightRange": true,
            "eventTypeList": ["ZONE_RAND_TASK", "ZONE_AMBUSH_MONSTER"]},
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
