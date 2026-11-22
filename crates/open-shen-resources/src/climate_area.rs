use std::collections::BTreeMap;

use serde::Deserialize;

/// Official `JsonClimateType` names, each at its code.
const CLIMATE_TYPES: [&str; 14] = [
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
];

/// `Scripts/Scene/<N>/scene<N>_climate_areas.json`: each `area_id`'s `JsonClimateType` code.
#[derive(Debug, Default, Deserialize)]
#[serde(try_from = "Vec<ClimateAreaEntry>")]
pub struct ClimateAreaTypes {
    pub areas: BTreeMap<u32, u32>,
}

#[derive(Deserialize)]
struct ClimateAreaEntry {
    area_id: u32,
    #[serde(rename = "climateType")]
    climate_type: String,
}

impl TryFrom<Vec<ClimateAreaEntry>> for ClimateAreaTypes {
    type Error = String;

    fn try_from(entries: Vec<ClimateAreaEntry>) -> Result<Self, Self::Error> {
        let mut areas = BTreeMap::new();
        for entry in entries {
            let code = CLIMATE_TYPES
                .iter()
                .position(|name| *name == entry.climate_type)
                .ok_or_else(|| format!("unknown climate type {}", entry.climate_type))?;
            let code = u32::try_from(code).expect("14 names");
            if areas.insert(entry.area_id, code).is_some() {
                return Err(format!("climate area {} twice", entry.area_id));
            }
        }
        Ok(Self { areas })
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
            {"area_id": 2, "climateType": "TsurumiRegionalMist"}
        ]"#;

        let types: ClimateAreaTypes = serde_json::from_str(json).unwrap();

        assert_eq!(types.areas, [(1, 3), (2, 13), (7, 0)].into());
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
