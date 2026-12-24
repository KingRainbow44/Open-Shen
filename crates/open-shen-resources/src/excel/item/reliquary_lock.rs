use open_shen_types::EquipType;
use serde::Deserialize;

use crate::table::Row;

/// `lockType`, by what an option does to the artifacts it is on for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum ReliquaryLockType {
    /// Locks a slot's artifact with one of its main stats.
    #[serde(rename = "GENERAL_LOCK")]
    MainProp,
    /// Locks any artifact with all its sub stats.
    #[serde(rename = "ANY_EQUIP_TYPE_ADD_PROP_GENERAL_LOCK")]
    AllAppendProps,
    /// Asks one sub stat less of an artifact that starts with three.
    #[serde(rename = "APPEND_FIGHT_PROP_PRECISE_LOCK")]
    FewAppendProps,
    /// Turns the recommended plans off.
    #[serde(rename = "DEFAULT_SCHEME_DISABLE_SWITCH")]
    NoRecommendedPlans,
    #[default]
    #[serde(other)]
    Unknown,
}

/// `ReliquaryLockGeneralOptionExcelConfigData`: the general options of the lock assistance.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReliquaryLockOptionRow {
    pub id: u32,
    pub lock_type: ReliquaryLockType,
    pub equip_type: EquipType,
    /// `FightProp` codes.
    #[serde(rename = "HKKLIBACLDG")]
    pub prop_types: Vec<u32>,
}

impl Row for ReliquaryLockOptionRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lock_option_reads_its_7_3_shape() {
        let goblet = r#"{"HKKLIBACLDG": [30, 40], "equipType": "EQUIP_RING", "id": 1,
            "lockType": "GENERAL_LOCK"}"#;
        let few = r#"{"id": 4, "lockType": "APPEND_FIGHT_PROP_PRECISE_LOCK"}"#;

        let goblet: ReliquaryLockOptionRow = serde_json::from_str(goblet).unwrap();
        let few: ReliquaryLockOptionRow = serde_json::from_str(few).unwrap();

        assert_eq!((goblet.id, goblet.equip_type), (1, EquipType::Ring));
        assert_eq!(goblet.lock_type, ReliquaryLockType::MainProp);
        assert_eq!(goblet.prop_types, [30, 40]);
        assert_eq!(few.lock_type, ReliquaryLockType::FewAppendProps);
        assert!(few.prop_types.is_empty());
    }
}
