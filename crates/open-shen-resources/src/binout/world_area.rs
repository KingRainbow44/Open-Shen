use std::collections::BTreeMap;

use open_shen_types::Vec3;
use serde::Deserialize;

/// `BinOutput/Scene/WorldArea/scene<N>_worldArea.json`, level 1 polygons by `areaID1`.
#[derive(Debug, Default, Deserialize)]
#[serde(try_from = "WorldAreaFile")]
pub struct WorldAreaShapes {
    pub level1: BTreeMap<u32, AreaPolygon>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AreaPolygon {
    pub road_points: Vec<Vec3>,
}

impl AreaPolygon {
    /// Official `isInSimplePolygon` on x and z, not the 0.001-slack strip test of area checks.
    pub fn contains(&self, pos: Vec3) -> bool {
        let points = &self.road_points;
        let Some(mut previous) = points.len().checked_sub(1) else {
            return false;
        };
        let mut inside = false;
        for (index, a) in points.iter().enumerate() {
            let b = points[previous];
            let edge = (b.x - a.x) * (pos.z - a.z);
            let offset = (b.z - a.z) * (pos.x - a.x);
            let crosses = if b.z <= pos.z {
                a.z > pos.z && offset > edge
            } else {
                pos.z >= a.z && edge > offset
            };
            inside ^= crosses;
            previous = index;
        }
        inside
    }
}

/// `{"level1Areas": [{"level1Area": {"id1", "polygonData"}, "level2Areas"}]}`, or `[]`.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct WorldAreaFile {
    level1_areas: Vec<Level1Entry>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Level1Entry {
    level1_area: Level1Area,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Level1Area {
    id1: u32,
    polygon_data: AreaPolygon,
}

impl TryFrom<WorldAreaFile> for WorldAreaShapes {
    type Error = String;

    fn try_from(file: WorldAreaFile) -> Result<Self, Self::Error> {
        let mut level1 = BTreeMap::new();
        for entry in file.level1_areas {
            let area = entry.level1_area;
            if level1.insert(area.id1, area.polygon_data).is_some() {
                return Err(format!("level 1 area {} twice", area.id1));
            }
        }
        Ok(Self { level1 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHAPES: &str = r#"{
        "level1Areas": [
            {
                "level1Area": {
                    "id1": 4,
                    "polygonData": {
                        "maxArea": {"x": 10.0, "y": 1000.0, "z": 10.0},
                        "minArea": {"y": -1000.0},
                        "roadPoints": [{"x": 0.0, "z": 0.0}, {"x": 10.0, "y": 5.0},
                                       {"x": 10.0, "z": 10.0}, {"z": 10.0}]
                    }
                },
                "level2Areas": [{"id1": 4, "id2": 2, "polygonData": {"roadPoints": []}}]
            },
            {"level1Area": {"id1": 6, "polygonData": {"roadPoints": [{"x": 1.0}]}}}
        ]
    }"#;

    fn polygon(points: &[(f32, f32)]) -> AreaPolygon {
        let road_points = points.iter().map(|&(x, z)| Vec3::new(x, 0.0, z)).collect();
        AreaPolygon { road_points }
    }

    #[test]
    fn world_area_shapes_read_each_level_one_polygon_by_id() {
        let shapes: WorldAreaShapes = serde_json::from_str(SHAPES).unwrap();

        assert_eq!(shapes.level1.keys().copied().collect::<Vec<_>>(), [4, 6]);
        let points = &shapes.level1[&4].road_points;
        assert_eq!(points.len(), 4);
        assert_eq!(points[1], Vec3::new(10.0, 5.0, 0.0));
        assert_eq!(points[3], Vec3::new(0.0, 0.0, 10.0));
    }

    #[test]
    fn an_empty_list_file_holds_no_shapes() {
        let shapes: WorldAreaShapes = serde_json::from_str("[]").unwrap();

        assert!(shapes.level1.is_empty());
    }

    #[test]
    fn a_level_one_id_twice_in_one_file_fails_its_read() {
        let twice = r#"{"level1Areas": [{"level1Area": {"id1": 4}}, {"level1Area": {"id1": 4}}]}"#;

        let error = serde_json::from_str::<WorldAreaShapes>(twice).unwrap_err();

        assert!(error.to_string().contains("level 1 area 4"), "{error}");
    }

    #[test]
    fn a_polygon_contains_a_point_inside_it_and_not_one_outside() {
        let square = polygon(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]);

        assert!(square.contains(Vec3::new(5.0, 900.0, 5.0)));
        assert!(square.contains(Vec3::new(0.5, -900.0, 9.5)));
        assert!(!square.contains(Vec3::new(15.0, 0.0, 5.0)));
        assert!(!square.contains(Vec3::new(5.0, 0.0, -0.5)));
        assert!(!polygon(&[]).contains(Vec3::ZERO));
    }

    #[test]
    fn a_concave_polygon_leaves_out_the_points_in_its_notch() {
        let notched = polygon(&[
            (0.0, 0.0),
            (10.0, 0.0),
            (10.0, 10.0),
            (5.0, 2.0),
            (0.0, 10.0),
        ]);

        assert!(notched.contains(Vec3::new(5.0, 0.0, 1.0)));
        assert!(notched.contains(Vec3::new(9.0, 0.0, 8.0)));
        assert!(!notched.contains(Vec3::new(5.0, 0.0, 6.0)));
    }
}
