use std::collections::BTreeMap;

use open_shen_types::Vec3;
use serde::Deserialize;

use crate::binout::world_area::AreaPolygon;
use crate::environment_zone::PlanePoint;

/// Official `JsonClimateType` names, each at its code; the last is the 7.0 client's addition.
const CLIMATE_TYPES: [&str; 15] = [
    "Normal",
    "Cold",
    "Hot",
    "ColdMonster",
    "HotMonster",
    "SeaMist",
    "HeroCourse",
    "SeaMistSurrounding",
    "TatariRegion",
    "TransClimate",
    "SeiraiStorm",
    "TsurumiMist",
    "TsurumiThunder",
    "TsurumiRegionalMist",
    "ColdHideAndSeek",
];

/// Official `JsonClimateType`'s code for one of its names.
pub fn json_climate_type_code(name: &str) -> Option<u32> {
    let code = CLIMATE_TYPES.iter().position(|known| *known == name)?;
    Some(u32::try_from(code).expect("15 names"))
}

/// `Scripts/Scene/<N>/scene<N>_climate_areas.json`: each `area_id`'s `JsonClimateType` code.
#[derive(Debug, Default, Deserialize)]
#[serde(try_from = "Vec<ClimateAreaEntry>")]
pub struct ClimateAreaTypes {
    pub areas: BTreeMap<u32, u32>,
    pub shapes: BTreeMap<u32, ClimateAreaShape>,
}

/// Official `ClimateGridConfig`: the polygon with its `bottom` and `top`, always applied.
#[derive(Debug, Default)]
pub struct ClimateAreaShape {
    pub polygon: AreaPolygon,
    pub bottom: f32,
    pub top: f32,
    /// Official `trans_points`: where a full trans climate meter sends the player.
    pub trans_points: Vec<u32>,
}

impl ClimateAreaShape {
    pub fn contains(&self, pos: Vec3) -> bool {
        (self.bottom..=self.top).contains(&pos.y) && self.polygon.contains(pos)
    }
}

#[derive(Deserialize)]
struct ClimateAreaEntry {
    area_id: u32,
    #[serde(rename = "climateType")]
    climate_type: String,
    #[serde(default)]
    points: Vec<PlanePoint>,
    #[serde(default)]
    bottom: f32,
    #[serde(default)]
    top: f32,
    #[serde(rename = "transPoints", default)]
    trans_points: Vec<u32>,
}

impl TryFrom<Vec<ClimateAreaEntry>> for ClimateAreaTypes {
    type Error = String;

    fn try_from(entries: Vec<ClimateAreaEntry>) -> Result<Self, Self::Error> {
        let mut areas = BTreeMap::new();
        let mut shapes = BTreeMap::new();
        for entry in entries {
            let code = json_climate_type_code(&entry.climate_type)
                .ok_or_else(|| format!("unknown climate type {}", entry.climate_type))?;
            if areas.insert(entry.area_id, code).is_some() {
                return Err(format!("climate area {} twice", entry.area_id));
            }

            let shape = ClimateAreaShape {
                polygon: PlanePoint::polygon(&entry.points),
                bottom: entry.bottom,
                top: entry.top,
                trans_points: entry.trans_points,
            };
            shapes.insert(entry.area_id, shape);
        }
        Ok(Self { areas, shapes })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn climate_areas_read_each_type_name_as_its_official_code() {
        let json = r#"[
            {"area_id": 1, "climateType": "ColdMonster", "points": [], "top": 50.0},
            {"area_id": 7, "climateType": "Normal"},
            {"area_id": 2, "climateType": "TsurumiRegionalMist"},
            {"area_id": 3, "climateType": "ColdHideAndSeek"}
        ]"#;

        let types: ClimateAreaTypes = serde_json::from_str(json).unwrap();

        assert_eq!(types.areas, [(1, 3), (2, 13), (3, 14), (7, 0)].into());
    }

    #[test]
    fn a_climate_area_holds_a_position_inside_its_polygon_and_heights() {
        let json = r#"[{"area_id": 4, "climateType": "Cold", "bottom": 100.0, "top": 800.0,
            "points": [{"x": 0, "y": 0}, {"x": 10, "y": 0}, {"x": 10, "y": 10},
                {"x": 0, "y": 10}]}]"#;

        let types: ClimateAreaTypes = serde_json::from_str(json).unwrap();

        let shape = &types.shapes[&4];
        assert!(shape.contains(Vec3::new(5.0, 300.0, 5.0)));
        assert!(!shape.contains(Vec3::new(5.0, 50.0, 5.0)));
        assert!(!shape.contains(Vec3::new(5.0, 300.0, 15.0)));
    }

    #[test]
    fn a_climate_area_keeps_its_trans_points_in_file_order() {
        let json = r#"[{"area_id": 4, "climateType": "TransClimate", "transPoints": [91, 127, 128]},
            {"area_id": 1, "climateType": "Cold", "transPoints": []}]"#;

        let types: ClimateAreaTypes = serde_json::from_str(json).unwrap();

        assert_eq!(types.shapes[&4].trans_points, [91, 127, 128]);
        assert!(types.shapes[&1].trans_points.is_empty());
    }

    #[test]
    fn an_unknown_type_or_an_area_twice_fails_the_read() {
        let unknown = r#"[{"area_id": 1, "climateType": "Lukewarm"}]"#;
        let twice =
            r#"[{"area_id": 4, "climateType": "Cold"}, {"area_id": 4, "climateType": "Hot"}]"#;

        let error = serde_json::from_str::<ClimateAreaTypes>(unknown).unwrap_err();
        assert!(error.to_string().contains("Lukewarm"), "{error}");
        let error = serde_json::from_str::<ClimateAreaTypes>(twice).unwrap_err();
        assert!(error.to_string().contains("climate area 4"), "{error}");
    }
}
