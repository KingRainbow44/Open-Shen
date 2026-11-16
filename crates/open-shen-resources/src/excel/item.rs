use std::collections::BTreeMap;

use serde::Deserialize;

use crate::error::PackError;

/// One `ConstValueExcelConfigData` row: a name and six string slots, unused ones `""`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ConstValueRow {
    pub name: String,
    pub value: Vec<String>,
}

/// The client's named constants, looked up by name.
#[derive(Debug, Default)]
pub struct ConstValues {
    by_name: BTreeMap<String, Vec<String>>,
}

/// Slot 0 the minimum sample window in ms, slots 1 to 5 the limits of move types 0 to 4.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpeedLimits {
    pub min_window_ms: u32,
    pub limits: [f32; 5],
}

const MOVE_SPEED_CHECK_PARAM: &str = "CONST_VALUE_MOVE_SPEED_CHECK_PARAM";

impl ConstValues {
    pub fn from_rows(path: &str, rows: Vec<ConstValueRow>) -> Result<Self, PackError> {
        let mut by_name = BTreeMap::new();
        for (row, ConstValueRow { name, value }) in rows.into_iter().enumerate() {
            if by_name.contains_key(&name) {
                return Err(PackError::DuplicateKey {
                    path: path.to_owned(),
                    row,
                    key: name,
                });
            }
            by_name.insert(name, value);
        }
        Ok(Self { by_name })
    }

    pub fn get(&self, name: &str) -> Option<&[String]> {
        self.by_name.get(name).map(Vec::as_slice)
    }

    /// First slot parsed; `None` when missing or not a number.
    pub fn u32(&self, name: &str) -> Option<u32> {
        self.u32_at(name, 0)
    }

    /// Slot `slot` parsed; `None` when missing or not a number.
    pub fn u32_at(&self, name: &str, slot: usize) -> Option<u32> {
        self.get(name)?.get(slot)?.parse().ok()
    }

    /// `CONST_VALUE_MOVE_SPEED_CHECK_PARAM`; `None` unless all six slots parse.
    pub fn speed_limits(&self) -> Option<SpeedLimits> {
        let slots = self.get(MOVE_SPEED_CHECK_PARAM)?;
        let mut limits = [0.0; 5];
        for (limit, slot) in limits.iter_mut().zip(slots.get(1..6)?) {
            *limit = slot.parse().ok()?;
        }
        Some(SpeedLimits {
            min_window_ms: self.u32(MOVE_SPEED_CHECK_PARAM)?,
            limits,
        })
    }

    pub fn len(&self) -> usize {
        self.by_name.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_name.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROWS: &str = r#"[
        {"name": "CONST_VALUE_GAME_TIME_PER_DAY", "value": ["24", "", "", "", "", ""]},
        {"name": "CONST_VALUE_INIT_GAME_TIME", "value": ["7.31", "", "", "", "", ""]},
        {"name": "CONST_VALUE_MOVE_SPEED_CHECK_PARAM",
         "value": ["1000", "40", "40", "40", "40", "40"]},
        {"name": "CONST_VALUE_WEEKLY_BOSS_RESIN_DISCOUNT_PARAM",
         "value": ["3", "0.5", "3:133002259", "", "", ""]}
    ]"#;

    fn values(json: &str) -> ConstValues {
        ConstValues::from_rows(
            "ConstValueExcelConfigData.json",
            serde_json::from_str(json).unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn const_values_look_up_by_name_and_parse_the_first_slot() {
        let values = values(ROWS);

        assert_eq!(values.u32("CONST_VALUE_GAME_TIME_PER_DAY"), Some(24));
        assert_eq!(values.get("CONST_VALUE_INIT_GAME_TIME").unwrap()[0], "7.31");
        assert_eq!(values.u32("CONST_VALUE_INIT_GAME_TIME"), None);
        assert_eq!(values.u32("CONST_VALUE_ABSENT"), None);
    }

    #[test]
    fn const_values_parse_a_later_slot() {
        let values = values(ROWS);
        let weekly = "CONST_VALUE_WEEKLY_BOSS_RESIN_DISCOUNT_PARAM";

        assert_eq!(values.u32_at(weekly, 0), Some(3));
        assert_eq!(values.get(weekly).unwrap()[2], "3:133002259");
        assert_eq!(values.u32_at(weekly, 2), None);
        assert_eq!(values.u32_at(weekly, 3), None);
        assert_eq!(values.u32_at(weekly, 6), None);
        assert_eq!(values.u32_at(MOVE_SPEED_CHECK_PARAM, 5), Some(40));
    }

    #[test]
    fn speed_limits_read_the_window_then_five_limits() {
        let limits = values(ROWS).speed_limits();

        assert_eq!(
            limits,
            Some(SpeedLimits {
                min_window_ms: 1000,
                limits: [40.0; 5],
            })
        );
    }

    #[test]
    fn speed_limits_need_all_six_slots() {
        let short = r#"[{"name": "CONST_VALUE_MOVE_SPEED_CHECK_PARAM",
                         "value": ["1000", "40", "40", "40", "40", ""]}]"#;

        assert_eq!(values(short).speed_limits(), None);
        assert_eq!(values("[]").speed_limits(), None);
    }

    #[test]
    fn a_duplicate_const_name_names_file_and_row() {
        let rows = r#"[{"name": "A", "value": ["1"]}, {"name": "A", "value": ["2"]}]"#;

        let error = ConstValues::from_rows(
            "ConstValueExcelConfigData.json",
            serde_json::from_str(rows).unwrap(),
        )
        .unwrap_err();

        assert_eq!(
            error.to_string(),
            "ConstValueExcelConfigData.json: row 1: duplicate key A"
        );
    }
}
