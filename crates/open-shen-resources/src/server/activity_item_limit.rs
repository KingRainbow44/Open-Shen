use std::collections::{HashMap, HashSet};

use open_shen_types::ItemLimitType;
use serde::Deserialize;

use crate::error::PackError;
use crate::excel::activity::NewActivityType;
use crate::excel::quest_type::TypeName;

/// Official `NewActivityItemLimitExcelConfig`'s limit types; empty without it.
#[derive(Debug, Default, PartialEq)]
pub struct ActivityItemLimits {
    pub rewards: HashMap<TypeName<NewActivityType>, ItemLimitType>,
    pub drops: HashMap<TypeName<NewActivityType>, ItemLimitType>,
    pub avatars: HashMap<TypeName<NewActivityType>, ItemLimitType>,
}

impl ActivityItemLimits {
    /// Official `getRewardItemLimitType`: `NONE` for a type without a row.
    pub fn reward(&self, activity_type: &TypeName<NewActivityType>) -> ItemLimitType {
        let limit = self.rewards.get(activity_type).copied();
        limit.unwrap_or(ItemLimitType::NONE)
    }

    /// Official `getDropItemLimitType`: `NONE` for a type without a row.
    pub fn drop_limit(&self, activity_type: &TypeName<NewActivityType>) -> ItemLimitType {
        let limit = self.drops.get(activity_type).copied();
        limit.unwrap_or(ItemLimitType::NONE)
    }

    /// Official `getAvatarSelectionLimitType`: `NONE` for a type without a row.
    pub fn avatar(&self, activity_type: &TypeName<NewActivityType>) -> ItemLimitType {
        let limit = self.avatars.get(activity_type).copied();
        limit.unwrap_or(ItemLimitType::NONE)
    }

    /// Official `checkAndFindActivityTypeByItemLimitType`: whose reward, drop or avatar type it is.
    pub fn activity_type(&self, limit: ItemLimitType) -> Option<&TypeName<NewActivityType>> {
        if limit == ItemLimitType::NONE {
            return None;
        }
        let mut columns = self.rewards.iter().chain(&self.drops).chain(&self.avatars);
        columns.find_map(|(activity_type, &named)| (named == limit).then_some(activity_type))
    }
}

/// `{"activityType": "NEW_ACTIVITY_CRUCIBLE", "rewardItemLimitType": 60, "dropItemLimitType": 59}`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ActivityItemLimitJson {
    activity_type: TypeName<NewActivityType>,
    #[serde(default)]
    reward_item_limit_type: ItemLimitType,
    #[serde(default)]
    drop_item_limit_type: ItemLimitType,
    #[serde(default)]
    avatar_limit_type: ItemLimitType,
}

/// One row per activity type, each limit type named once; either listed twice fails the load.
pub(crate) fn activity_item_limits(
    path: &str,
    rows: Vec<ActivityItemLimitJson>,
) -> Result<ActivityItemLimits, PackError> {
    let mut limits = ActivityItemLimits::default();
    let mut named = HashSet::new();
    for (row, limit) in rows.into_iter().enumerate() {
        let columns = [
            limit.reward_item_limit_type,
            limit.drop_item_limit_type,
            limit.avatar_limit_type,
        ];
        let mut set_here = columns
            .into_iter()
            .filter(|&column| column != ItemLimitType::NONE);
        if let Some(twice) = set_here.find(|&column| !named.insert(column)) {
            let path = path.to_owned();
            let key = twice.0.to_string();
            return Err(PackError::DuplicateKey { path, row, key });
        }
        let key = match &limit.activity_type {
            TypeName::Known(kind) => kind.excel_name().to_owned(),
            TypeName::Unknown(name) => name.to_string(),
        };
        let drop = limit.drop_item_limit_type;
        limits.drops.insert(limit.activity_type.clone(), drop);
        let avatar = limit.avatar_limit_type;
        limits.avatars.insert(limit.activity_type.clone(), avatar);
        if limits
            .rewards
            .insert(limit.activity_type, limit.reward_item_limit_type)
            .is_some()
        {
            let path = path.to_owned();
            return Err(PackError::DuplicateKey { path, row, key });
        }
    }

    Ok(limits)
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
    fn each_activity_type_takes_its_drop_limit_type_and_an_unlisted_one_none() {
        let limits = load(
            r#"[{"activityType": "NEW_ACTIVITY_CRUCIBLE", "rewardItemLimitType": 60,
                 "dropItemLimitType": 59},
                {"activityType": "NEW_ACTIVITY_SEA_LAMP", "rewardItemLimitType": 12}]"#,
        )
        .unwrap();

        let crucible = limits.drop_limit(&known(NewActivityType::Crucible));
        let sea_lamp = limits.drop_limit(&known(NewActivityType::SeaLamp));
        let unlisted = limits.drop_limit(&known(NewActivityType::Salesman));
        assert_eq!(crucible, ItemLimitType(59));
        assert_eq!(
            (sea_lamp, unlisted),
            (ItemLimitType::NONE, ItemLimitType::NONE)
        );
    }

    #[test]
    fn each_activity_type_takes_its_avatar_limit_type_and_an_unlisted_one_none() {
        let limits = load(
            r#"[{"activityType": "NEW_ACTIVITY_SEA_LAMP_2_4", "rewardItemLimitType": 2402,
                 "avatarLimitType": 2403},
                {"activityType": "NEW_ACTIVITY_CRUCIBLE", "rewardItemLimitType": 60}]"#,
        )
        .unwrap();

        let sea_lamp = limits.avatar(&known(NewActivityType::SeaLamp24));
        let crucible = limits.avatar(&known(NewActivityType::Crucible));
        let unlisted = limits.avatar(&known(NewActivityType::Salesman));
        assert_eq!(sea_lamp, ItemLimitType(2403));
        assert_eq!(
            (crucible, unlisted),
            (ItemLimitType::NONE, ItemLimitType::NONE)
        );
    }

    #[test]
    fn each_reward_drop_and_avatar_limit_type_names_its_activity_type() {
        let limits = load(
            r#"[{"activityType": "NEW_ACTIVITY_SEA_LAMP_2_4", "rewardItemLimitType": 2402,
                 "dropItemLimitType": 2404, "avatarLimitType": 2403},
                {"activityType": "NEW_ACTIVITY_WINTER_CAMP", "dropItemLimitType": 2302}]"#,
        )
        .unwrap();

        let sea_lamp = known(NewActivityType::SeaLamp24);
        for limit in [2402, 2403, 2404] {
            assert_eq!(limits.activity_type(ItemLimitType(limit)), Some(&sea_lamp));
        }
        let winter_camp = limits.activity_type(ItemLimitType(2302));
        assert_eq!(winter_camp, Some(&known(NewActivityType::WinterCamp)));
        for unlisted in [ItemLimitType::NONE, ItemLimitType(22)] {
            assert_eq!(limits.activity_type(unlisted), None);
        }
    }

    #[test]
    fn a_limit_type_two_activity_types_name_fails_naming_file_and_row() {
        let error = load(
            r#"[{"activityType": "NEW_ACTIVITY_CRUCIBLE", "rewardItemLimitType": 60},
                {"activityType": "NEW_ACTIVITY_SEA_LAMP", "avatarLimitType": 60}]"#,
        )
        .unwrap_err();

        assert_eq!(
            error.to_string(),
            "Server/NewActivityItemLimit.json: row 1: duplicate key 60"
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
