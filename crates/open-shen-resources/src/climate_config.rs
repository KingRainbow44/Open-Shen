use std::collections::BTreeMap;
use std::io::ErrorKind;

use serde::Deserialize;
use tracing::warn;

use crate::climate_area::json_climate_type_code;
use crate::error::PackError;
use crate::json::read_json;
use crate::pack::PackDir;

const CLIMATE_CONFIG: &str = "Server/ConfigClimate.json";

/// Official `ConfigClimate`'s server half, keyed by `JsonClimateType` code.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(try_from = "ClimateFile")]
pub struct ClimateConfig {
    /// The meter's ceiling, official `common.length`.
    pub length: f32,
    pub threshold_ratio: f32,
    pub damping_ms: u64,
    /// Meter lost per tick once the damping ran out.
    pub fade_speed: f32,
    /// Meter gained per tick in an area of the type; a type absent here holds its meter.
    pub speeds: BTreeMap<u32, f32>,
    /// Team buff ids: the first while the type holds, the second from the threshold on.
    pub debuffs: BTreeMap<u32, Vec<u32>>,
    pub area_buffs: BTreeMap<u32, Vec<u32>>,
}

#[derive(Deserialize)]
struct ClimateFile {
    #[serde(default)]
    common: CommonEntry,
    #[serde(default)]
    templates: BTreeMap<String, TemplateEntry>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct CommonEntry {
    length: f32,
    threshold_ratio: f32,
    debuffs: BTreeMap<String, Vec<u32>>,
    area_buffs: BTreeMap<String, Vec<u32>>,
    miscs: MiscEntry,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct MiscEntry {
    damping_time: f32,
    fade_speed: f32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TemplateEntry {
    #[serde(default = "normal_type")]
    climate_type: String,
    #[serde(default)]
    temperature_options: TemperatureEntry,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct TemperatureEntry {
    speed: f32,
}

impl TryFrom<ClimateFile> for ClimateConfig {
    type Error = String;

    fn try_from(file: ClimateFile) -> Result<Self, Self::Error> {
        let mut speeds = BTreeMap::new();
        for template in file.templates.into_values() {
            let code = type_code(&template.climate_type)?;
            let speed = template.temperature_options.speed;
            if speeds.insert(code, speed).is_some() {
                return Err(format!("climate type {} twice", template.climate_type));
            }
        }

        let common = file.common;
        Ok(Self {
            length: common.length,
            threshold_ratio: common.threshold_ratio,
            damping_ms: (common.miscs.damping_time * 1000.0).round() as u64,
            fade_speed: common.miscs.fade_speed,
            speeds,
            debuffs: by_code(common.debuffs)?,
            area_buffs: by_code(common.area_buffs)?,
        })
    }
}

/// Official `ConfigClimateInfo`'s default type.
fn normal_type() -> String {
    "Normal".to_owned()
}

fn type_code(name: &str) -> Result<u32, String> {
    json_climate_type_code(name).ok_or_else(|| format!("unknown climate type {name}"))
}

fn by_code(buffs: BTreeMap<String, Vec<u32>>) -> Result<BTreeMap<u32, Vec<u32>>, String> {
    buffs
        .into_iter()
        .map(|(name, ids)| Ok((type_code(&name)?, ids)))
        .collect()
}

/// An absent file loads empty, so no meter rises; a present one must parse.
pub(crate) fn read_climate(pack: &PackDir) -> Result<ClimateConfig, PackError> {
    match read_json(pack, CLIMATE_CONFIG) {
        Err(PackError::Io { ref source, .. }) if source.kind() == ErrorKind::NotFound => {
            warn!("{CLIMATE_CONFIG}: optional config is absent, loading it empty");
            Ok(ClimateConfig::default())
        }
        result => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_common_block_and_each_template_speed_read_by_type_code() {
        let json = r#"{
            "common": {"length": 100, "thresholdRatio": 1.0, "uiWarningRatio": 0.7,
                "debuffs": {"Cold": [300001, 300002]}, "areaBuffs": {"TsurumiRegionalMist": [300017]},
                "miscs": {"dampingTime": 1, "fadeSpeed": 5}},
            "templates": {
                "Full_Params_Example_Cold": {"$type": "ConfigClimateInfo", "climateType": "Cold",
                    "temperatureOptions": {"speed": 1.0}, "climateUIInfo": {}},
                "Full_Params_SeaMist": {"climateType": "SeaMist",
                    "temperatureOptions": {"speed": 0.0}},
                "ColdMonster_LaSignora": {"climateType": "ColdMonster",
                    "temperatureOptions": {"speed": 3}}
            }
        }"#;

        let config: ClimateConfig = serde_json::from_str(json).unwrap();

        let expected = ClimateConfig {
            length: 100.0,
            threshold_ratio: 1.0,
            damping_ms: 1000,
            fade_speed: 5.0,
            speeds: [(1, 1.0), (3, 3.0), (5, 0.0)].into(),
            debuffs: [(1, vec![300001, 300002])].into(),
            area_buffs: [(13, vec![300017])].into(),
        };
        assert_eq!(config, expected);
    }

    #[test]
    fn a_fractional_damping_time_rounds_to_the_millisecond() {
        let json = r#"{"common": {"miscs": {"dampingTime": 1.2346}}}"#;

        let config: ClimateConfig = serde_json::from_str(json).unwrap();

        assert_eq!(config.damping_ms, 1235);
    }

    #[test]
    fn a_template_without_a_climate_type_reads_as_normal() {
        let json = r#"{"templates": {"A": {"temperatureOptions": {"speed": 2.0}}}}"#;

        let config: ClimateConfig = serde_json::from_str(json).unwrap();

        assert_eq!(config.speeds, [(0, 2.0)].into());
    }

    #[test]
    fn a_type_two_templates_name_or_an_unknown_type_fails_the_read() {
        let twice =
            r#"{"templates": {"A": {"climateType": "Cold"}, "B": {"climateType": "Cold"}}}"#;
        let unknown_template = r#"{"templates": {"A": {"climateType": "Lukewarm"}}}"#;
        let unknown_buff = r#"{"common": {"debuffs": {"Lukewarm": [1]}}}"#;

        let error = serde_json::from_str::<ClimateConfig>(twice).unwrap_err();
        assert!(
            error.to_string().contains("climate type Cold twice"),
            "{error}"
        );
        for json in [unknown_template, unknown_buff] {
            let error = serde_json::from_str::<ClimateConfig>(json).unwrap_err();
            assert!(error.to_string().contains("Lukewarm"), "{error}");
        }
    }
}
