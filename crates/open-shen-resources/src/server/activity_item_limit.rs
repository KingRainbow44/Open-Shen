use std::collections::HashMap;

use open_shen_types::ItemLimitType;
use serde::Deserialize;

use crate::error::PackError;
use crate::excel::activity::NewActivityType;
use crate::excel::quest_type::TypeName;

/// Official `NewActivityItemLimitExcelConfig`'s reward limit types; empty without the overlay.
#[derive(Debug, Default, PartialEq)]
pub struct ActivityItemLimits(pub HashMap<TypeName<NewActivityType>, ItemLimitType>);

impl ActivityItemLimits {
    /// Official `getRewardItemLimitType`: `NONE` for a type without a row.
    pub fn reward(&self, activity_type: &TypeName<NewActivityType>) -> ItemLimitType {
        let limit = self.0.get(activity_type).copied();
        limit.unwrap_or(ItemLimitType::NONE)
    }
}

/// `{"activityType": "NEW_ACTIVITY_CRUCIBLE", "rewardItemLimitType": 60, "dropItemLimitType": 59}`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ActivityItemLimitJson {
    activity_type: TypeName<NewActivityType>,
    #[serde(default)]
    reward_item_limit_type: ItemLimitType,
    /// Official's drop and trial avatar columns; nothing reads them yet.
    #[serde(default, rename = "dropItemLimitType")]
    _drop_item_limit_type: ItemLimitType,
    #[serde(default, rename = "avatarLimitType")]
    _avatar_limit_type: ItemLimitType,
}

/// One row per activity type; a type listed twice fails the load.
pub(crate) fn activity_item_limits(
    path: &str,
    rows: Vec<ActivityItemLimitJson>,
) -> Result<ActivityItemLimits, PackError> {
    let mut limits = HashMap::new();
    for (row, limit) in rows.into_iter().enumerate() {
        let key = match &limit.activity_type {
            TypeName::Known(kind) => kind.excel_name().to_owned(),
            TypeName::Unknown(name) => name.to_string(),
        };
        if limits
            .insert(limit.activity_type, limit.reward_item_limit_type)
            .is_some()
        {
            let path = path.to_owned();
            return Err(PackError::DuplicateKey { path, row, key });
        }
    }

    Ok(ActivityItemLimits(limits))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATH: &str = "Server/NewActivityItemLimit.json";

    fn load(json: &str) -> Result<ActivityItemLimits, PackError> {
        activity_item_limits(PATH, serde_json::from_str(json).unwrap())
    }

    fn known(kind: NewActivityType) -> TypeName<NewActivityType> {
        TypeName::Known(kind)
    }

    #[test]
    fn each_activity_type_takes_its_reward_limit_type_and_an_unlisted_one_none() {
        let limits = load(
            r#"[{"activityType": "NEW_ACTIVITY_CRUCIBLE", "rewardItemLimitType": 60,
                 "dropItemLimitType": 59},
                {"activityType": "NEW_ACTIVITY_SEA_LAMP"}]"#,
        )
        .unwrap();

        let crucible = limits.reward(&known(NewActivityType::Crucible));
        let sea_lamp = limits.reward(&known(NewActivityType::SeaLamp));
        let unlisted = limits.reward(&known(NewActivityType::Salesman));
        assert_eq!(crucible, ItemLimitType(60));
        assert_eq!(
            (sea_lamp, unlisted),
            (ItemLimitType::NONE, ItemLimitType::NONE)
        );
    }

    #[test]
    fn an_activity_type_listed_twice_names_file_and_row() {
        let error = load(
            r#"[{"activityType": "NEW_ACTIVITY_CRUCIBLE", "rewardItemLimitType": 60},
                {"activityType": "NEW_ACTIVITY_CRUCIBLE", "rewardItemLimitType": 61}]"#,
        )
        .unwrap_err();

        assert_eq!(
            error.to_string(),
            "Server/NewActivityItemLimit.json: row 1: duplicate key NEW_ACTIVITY_CRUCIBLE"
        );
    }
}
