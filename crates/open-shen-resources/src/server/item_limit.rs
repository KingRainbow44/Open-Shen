use std::collections::{HashMap, HashSet};

use open_shen_types::{ItemLimitType, ItemType};
use serde::Deserialize;

use crate::error::PackError;

/// Official `ItemIndexKey`: weapons and artifacts by rank, every other item by its id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ItemLimitKey {
    pub item_type: ItemType,
    pub index: u32,
}

/// Official `ItemLimitRefreshType`: when a limit type's counts start again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum ItemLimitRefresh {
    #[default]
    #[serde(rename = "ITEM_LIMIT_REFRESH_NONE")]
    None,
    #[serde(rename = "ITEM_LIMIT_REFRESH_DAILY")]
    Daily,
    #[serde(rename = "ITEM_LIMIT_REFRESH_MONTHLY")]
    Monthly,
    #[serde(rename = "ITEM_LIMIT_REFRESH_PERSISTENT")]
    Persistent,
    #[serde(rename = "ITEM_LIMIT_REFRESH_WEEKLY")]
    Weekly,
}

/// Official `OutputLimitConfig`: one limit type's caps; a key without one is never capped.
#[derive(Debug, Default, PartialEq)]
pub struct OutputLimit {
    pub refresh: ItemLimitRefresh,
    pub caps: HashMap<ItemLimitKey, u32>,
    /// Official `can_forbid_output_item_limit_config_map_`: rows setting `isForbidOutput`.
    pub forbiddable: HashSet<ItemLimitKey>,
}

/// Official `ItemLimitExcelConfigMgr`'s output limits, by limit type; empty without the overlays.
#[derive(Debug, Default, PartialEq)]
pub struct ItemLimits(pub HashMap<ItemLimitType, OutputLimit>);

impl ItemLimits {
    /// Official `findOutputLimitConfig`.
    pub fn get(&self, limit: ItemLimitType) -> Option<&OutputLimit> {
        self.0.get(&limit)
    }
}

/// `{"itemLimitType": 7, "itemType": "ITEM_VIRTUAL", "indexValue": 204, "outputLimit": 100}`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ItemLimitJson {
    item_limit_type: ItemLimitType,
    item_type: ItemType,
    index_value: u32,
    output_limit: u32,
    #[serde(default)]
    is_forbid_output: bool,
    /// Matters only with official's forbid-all switch, which the 7.2 constant leaves off.
    #[serde(default, rename = "isAllowUnspecifiedItemLimit")]
    _is_allow_unspecified_item_limit: bool,
}

/// `{"itemLimitType": 7, "refreshType": "ITEM_LIMIT_REFRESH_PERSISTENT"}`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct OutputControlLimitJson {
    item_limit_type: ItemLimitType,
    refresh_type: ItemLimitRefresh,
}

/// Official `rewriteConfig`: a cap row whose limit type has no refresh row never refreshes.
pub(crate) fn item_limits(
    caps_path: &str,
    caps: Vec<ItemLimitJson>,
    controls_path: &str,
    controls: Vec<OutputControlLimitJson>,
) -> Result<ItemLimits, PackError> {
    let duplicate = |path: &str, row, key: String| PackError::DuplicateKey {
        path: path.to_owned(),
        row,
        key,
    };

    let mut limits: HashMap<ItemLimitType, OutputLimit> = HashMap::new();
    for (row, control) in controls.into_iter().enumerate() {
        let limit = OutputLimit {
            refresh: control.refresh_type,
            ..OutputLimit::default()
        };
        if limits.insert(control.item_limit_type, limit).is_some() {
            let key = control.item_limit_type.to_string();
            return Err(duplicate(controls_path, row, key));
        }
    }

    for (row, cap) in caps.into_iter().enumerate() {
        let key = ItemLimitKey {
            item_type: cap.item_type,
            index: cap.index_value,
        };
        let limit = limits.entry(cap.item_limit_type).or_default();
        if limit.caps.insert(key, cap.output_limit).is_some() {
            let key = format!("{} {key:?}", cap.item_limit_type);
            return Err(duplicate(caps_path, row, key));
        }
        if cap.is_forbid_output {
            limit.forbiddable.insert(key);
        }
    }

    Ok(ItemLimits(limits))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAPS: &str = "Server/ItemLimit.json";
    const CONTROLS: &str = "Server/OutputControlLimit.json";

    fn load(caps: &str, controls: &str) -> Result<ItemLimits, PackError> {
        let caps = serde_json::from_str(caps).unwrap();
        let controls = serde_json::from_str(controls).unwrap();
        item_limits(CAPS, caps, CONTROLS, controls)
    }

    fn key(item_type: ItemType, index: u32) -> ItemLimitKey {
        ItemLimitKey { item_type, index }
    }

    #[test]
    fn each_limit_type_takes_its_refresh_and_its_caps_and_forbidding_keys() {
        let limits = load(
            r#"[{"itemLimitType": 7, "itemType": "ITEM_VIRTUAL", "indexValue": 204,
                 "outputLimit": 100, "isForbidOutput": true},
                {"itemLimitType": 7, "itemType": "ITEM_WEAPON", "indexValue": 4,
                 "outputLimit": 20, "isAllowUnspecifiedItemLimit": true}]"#,
            r#"[{"itemLimitType": 7, "refreshType": "ITEM_LIMIT_REFRESH_PERSISTENT"},
                {"itemLimitType": 22, "refreshType": "ITEM_LIMIT_REFRESH_DAILY"}]"#,
        )
        .unwrap();

        let investigation = limits.get(ItemLimitType(7)).unwrap();
        assert_eq!(investigation.refresh, ItemLimitRefresh::Persistent);
        let realm_currency = key(ItemType::Virtual, 204);
        let four_star = key(ItemType::Weapon, 4);
        let caps = HashMap::from([(realm_currency, 100), (four_star, 20)]);
        assert_eq!(investigation.caps, caps);
        assert_eq!(investigation.forbiddable, HashSet::from([realm_currency]));
        let daily = limits.get(ItemLimitType(22)).unwrap();
        assert_eq!(daily.refresh, ItemLimitRefresh::Daily);
        assert!(daily.caps.is_empty());
        assert_eq!(limits.get(ItemLimitType(14)), None);
    }

    #[test]
    fn a_cap_row_without_a_refresh_row_never_refreshes() {
        let limits = load(
            r#"[{"itemLimitType": 14, "itemType": "ITEM_MATERIAL", "indexValue": 101103,
                 "outputLimit": 1}]"#,
            "[]",
        )
        .unwrap();

        let oneoff = limits.get(ItemLimitType(14)).unwrap();
        assert_eq!(oneoff.refresh, ItemLimitRefresh::None);
        assert_eq!(oneoff.caps[&key(ItemType::Material, 101103)], 1);
    }

    #[test]
    fn a_key_capped_twice_under_one_limit_type_fails_naming_the_row() {
        let error = load(
            r#"[{"itemLimitType": 7, "itemType": "ITEM_VIRTUAL", "indexValue": 204, "outputLimit": 1},
                {"itemLimitType": 7, "itemType": "ITEM_VIRTUAL", "indexValue": 204, "outputLimit": 2}]"#,
            "[]",
        )
        .unwrap_err();

        assert!(
            matches!(error, PackError::DuplicateKey { row: 1, .. }),
            "{error}"
        );
    }

    #[test]
    fn a_limit_type_given_two_refresh_rows_fails() {
        let error = load(
            "[]",
            r#"[{"itemLimitType": 7, "refreshType": "ITEM_LIMIT_REFRESH_DAILY"},
                {"itemLimitType": 7, "refreshType": "ITEM_LIMIT_REFRESH_WEEKLY"}]"#,
        )
        .unwrap_err();

        assert!(
            matches!(error, PackError::DuplicateKey { row: 1, .. }),
            "{error}"
        );
    }
}
