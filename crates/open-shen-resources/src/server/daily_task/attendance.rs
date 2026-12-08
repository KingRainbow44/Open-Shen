use std::io::ErrorKind;

use serde::Deserialize;

use crate::error::PackError;
use crate::json::read_json;
use crate::pack::PackDir;

pub(crate) const DAILY_ATTENDANCE_OVERLAY: &str = "Server/DailyAttendanceConfig.json";

/// The optional `Server/DailyAttendanceConfig.json`.
///
/// Every default is a guess.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct DailyAttendanceConfig {
    /// The 7.2 client splits it evenly into the stages, so it also sets one stage's points.
    pub daily_max_point: u32,
    pub common_chest_point: u32,
    pub exquisite_chest_point: u32,
    pub precious_chest_point: u32,
    pub luxurious_chest_point: u32,
    /// A finished parent quest that is not a commission.
    pub quest_point: u32,
    /// Resin spent per stage of points moved out of the long-term store.
    pub resin_per_stage: u32,
}

/// Four stages of 400.
///
/// A chest is a quarter or half stage, 120 resin fills the day.
impl Default for DailyAttendanceConfig {
    fn default() -> Self {
        Self {
            daily_max_point: 1600,
            common_chest_point: 100,
            exquisite_chest_point: 100,
            precious_chest_point: 200,
            luxurious_chest_point: 200,
            quest_point: 200,
            resin_per_stage: 30,
        }
    }
}

/// An absent file is the defaults.
///
/// A present one must parse.
pub(crate) fn read_attendance(pack: &PackDir) -> Result<DailyAttendanceConfig, PackError> {
    match read_json(pack, DAILY_ATTENDANCE_OVERLAY) {
        Err(PackError::Io { ref source, .. }) if source.kind() == ErrorKind::NotFound => {
            Ok(DailyAttendanceConfig::default())
        }
        result => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_fill_four_stages_with_120_resin_and_a_chest_is_a_quarter_or_half_stage() {
        let config = DailyAttendanceConfig::default();
        let stage = config.daily_max_point / 4;

        assert_eq!(config.daily_max_point, 1600);
        assert_eq!(config.resin_per_stage * 4, 120);
        assert_eq!(config.common_chest_point, stage / 4);
        assert_eq!(config.exquisite_chest_point, stage / 4);
        assert_eq!(config.precious_chest_point, stage / 2);
        assert_eq!(config.luxurious_chest_point, stage / 2);
        assert_eq!(config.quest_point, stage / 2);
    }

    #[test]
    fn a_key_left_out_keeps_its_default() {
        let config: DailyAttendanceConfig =
            serde_json::from_str(r#"{"dailyMaxPoint": 2000, "questPoint": 50}"#).unwrap();

        let expected = DailyAttendanceConfig {
            daily_max_point: 2000,
            quest_point: 50,
            ..DailyAttendanceConfig::default()
        };
        assert_eq!(config, expected);
    }

    #[test]
    fn an_unknown_key_is_refused() {
        let parsed = serde_json::from_str::<DailyAttendanceConfig>(r#"{"chestPoint": 40}"#);

        assert!(parsed.is_err());
    }
}
