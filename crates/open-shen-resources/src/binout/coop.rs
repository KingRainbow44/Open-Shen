use std::collections::BTreeMap;
use std::io::ErrorKind;

use serde::Deserialize;
use tracing::warn;

use crate::error::PackError;
use crate::json::read_json;
use crate::pack::PackDir;

/// What official `rewriteCoopConfig` keeps of `BinOutput/Coop/Coop<main coop id>.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MainCoopConfig {
    pub default_confidence: u32,
    pub max_confidence: u32,
    /// Save point id -> `isEnd`.
    pub save_points: BTreeMap<u32, bool>,
    pub temp_vars: BTreeMap<u32, CoopTempVar>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CoopTempVar {
    pub is_coop_var: bool,
    pub value: i32,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct CoopFile {
    confidence_value: u32,
    max_confidence_value: u32,
    save_point_map: BTreeMap<String, SavePointEntry>,
    coop_temp_value_map: BTreeMap<String, TempValueEntry>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct SavePointEntry {
    id: u32,
    is_end: bool,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct TempValueEntry {
    id: u32,
    is_coop_var: bool,
    value: i32,
}

impl From<CoopFile> for MainCoopConfig {
    fn from(file: CoopFile) -> Self {
        let save_points = file.save_point_map.into_values();
        let temp_vars = file.coop_temp_value_map.into_values();
        let temp_var = |entry: TempValueEntry| {
            let var = CoopTempVar {
                is_coop_var: entry.is_coop_var,
                value: entry.value,
            };
            (entry.id, var)
        };

        Self {
            default_confidence: file.confidence_value,
            // Official falls back to the default when the max is 0.
            max_confidence: match file.max_confidence_value {
                0 => file.confidence_value,
                max => max,
            },
            save_points: save_points.map(|entry| (entry.id, entry.is_end)).collect(),
            temp_vars: temp_vars.map(temp_var).collect(),
        }
    }
}

/// One config per listed main coop; an absent file leaves that coop without one, as official skips it.
pub(crate) fn read_configs(
    pack: &PackDir,
    ids: impl IntoIterator<Item = u32>,
    errors: &mut Vec<PackError>,
) -> BTreeMap<u32, MainCoopConfig> {
    let mut configs = BTreeMap::new();
    for id in ids {
        let path = format!("BinOutput/Coop/Coop{id}.json");
        match read_json::<CoopFile>(pack, &path) {
            Ok(file) => {
                configs.insert(id, file.into());
            }
            Err(PackError::Io { ref source, .. }) if source.kind() == ErrorKind::NotFound => {
                warn!("{path}: absent, main coop {id} has no config");
            }
            Err(error) => errors.push(error),
        }
    }

    configs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_coop_file_keeps_confidence_save_point_ends_and_temp_values() {
        let json = r#"{"EIKCKAOADAD": true, "confidenceValue": 5, "maxConfidenceValue": 7,
            "savePointMap": {"101": {"OFDGGMNJBDF": false, "id": 101, "isEnd": true},
                "10201": {"OFDGGMNJBDF": false, "id": 10201, "isEnd": false}},
            "coopTempValueMap": {"3": {"id": 3, "isCoopVar": true, "value": -2}},
            "coopInteractionMap": {}, "temperamentMap": {}}"#;

        let file: CoopFile = serde_json::from_str(json).unwrap();
        let config = MainCoopConfig::from(file);

        assert_eq!((config.default_confidence, config.max_confidence), (5, 7));
        assert_eq!(
            config.save_points,
            BTreeMap::from([(101, true), (10201, false)])
        );
        let var = CoopTempVar {
            is_coop_var: true,
            value: -2,
        };
        assert_eq!(config.temp_vars, BTreeMap::from([(3, var)]));
    }

    #[test]
    fn a_zero_max_confidence_falls_back_to_the_default() {
        let json = r#"{"confidenceValue": 5}"#;

        let file: CoopFile = serde_json::from_str(json).unwrap();

        assert_eq!(MainCoopConfig::from(file).max_confidence, 5);
    }
}
