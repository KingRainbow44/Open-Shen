use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;
use tracing::debug;

use crate::binout::entity::EntityAbility;
use crate::error::PackError;
use crate::json::read_each;
use crate::pack::{Depth, PackDir, join};

const ABILITY_GROUP_DIR: &str = "BinOutput/AbilityGroup";
const TARGET_TYPE: &str = "abilityGroupTargetType";

/// Every `BinOutput/AbilityGroup/**` group by name.
#[derive(Debug, Default)]
pub struct AbilityGroupTable(BTreeMap<String, AbilityGroup>);

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AbilityGroup {
    #[serde(rename = "abilityGroupTargetType")]
    pub target_type: String,
    #[serde(default)]
    pub target_abilities: Vec<EntityAbility>,
}

/// 7.2 mixes other data into some group files: whole lists, and stray keys beside the groups.
fn file_groups(path: &str, file: Value) -> Result<BTreeMap<String, AbilityGroup>, PackError> {
    let Value::Object(entries) = file else {
        return Ok(BTreeMap::new());
    };

    let mut groups = BTreeMap::new();
    for (name, entry) in entries {
        // A group is an object with `abilityGroupTargetType`; every stray 7.2 entry lacks it.
        if entry.get(TARGET_TYPE).is_none() {
            continue;
        }
        let group = serde_json::from_value(entry).map_err(|error| PackError::Entry {
            path: path.to_owned(),
            key: name.clone(),
            message: error.to_string(),
        })?;
        groups.insert(name, group);
    }

    Ok(groups)
}

impl AbilityGroupTable {
    /// A name in two files keeps the first in path order.
    pub fn from_files(files: Vec<BTreeMap<String, AbilityGroup>>) -> Self {
        let mut table = BTreeMap::new();
        for file in files {
            for (name, group) in file {
                table.entry(name).or_insert(group);
            }
        }

        Self(table)
    }

    pub fn get(&self, name: &str) -> Option<&AbilityGroup> {
        self.0.get(name)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn load(pack: &PackDir) -> Result<Self, Vec<PackError>> {
        if !pack.exists(ABILITY_GROUP_DIR) {
            debug!("{ABILITY_GROUP_DIR}: not in the pack, no ability groups");
            return Ok(Self::default());
        }

        let mut names = pack
            .list(ABILITY_GROUP_DIR, ".json", Depth::All)
            .map_err(|error| vec![error])?;
        names.sort();

        let mut files = Vec::new();
        let mut errors = Vec::new();
        let paths: Vec<String> = names
            .iter()
            .map(|name| join(ABILITY_GROUP_DIR, name))
            .collect();
        for (path, read) in paths.iter().zip(read_each(pack, &paths)) {
            match read.and_then(|file| file_groups(path, file)) {
                Ok(groups) => files.push(groups),
                Err(error) => errors.push(error),
            }
        }

        if !errors.is_empty() {
            return Err(errors);
        }

        Ok(Self::from_files(files))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cut-down 7.2 groups, with the stray keys and list files the 7.2 folder holds.
    const GIRL: &str = r#"{
        "Avatar_Player_AbilityGroup_Girl_Common": {
            "abilityGroupSourceType": "ABILITY_GROUP_SOURCE_AVATAR_SKILL_DEPOT",
            "abilityGroupTargetType": "ABILITY_GROUP_TARGET_AVATAR",
            "targetAbilities": [
                {"abilityID": "Avatar_PlayerGirl_ExtraAttack_Common",
                 "abilityName": "Avatar_PlayerGirl_ExtraAttack_Common", "abilityOverride": ""}
            ]
        },
        "Avatar_Player_AbilityGroup_Girl_Wind": {
            "abilityGroupTargetType": "ABILITY_GROUP_TARGET_AVATAR",
            "targetAbilities": [
                {"abilityName": "Avatar_PlayerGirl_ExtraAttack_Wind", "abilityOverride": ""},
                {"abilityName": "Avatar_Player_UziExplode_Mix", "abilityOverride": "Boost"}
            ]
        },
        "Light_Stone_Play_TeamBuff": {"abilityGroupTargetType": "ABILITY_GROUP_TARGET_TEAM"},
        "BFEAKGELHBP": -25,
        "events": [58, -53],
        "AKKBJBFAKOF": {"$type": "Stray"},
        "cdGroupConfigMap": {}
    }"#;

    fn groups(text: &str) -> BTreeMap<String, AbilityGroup> {
        file_groups("Girl.json", serde_json::from_str(text).unwrap()).unwrap()
    }

    fn ability(name: &str, override_name: &str) -> EntityAbility {
        EntityAbility {
            ability_name: name.to_owned(),
            ability_override: override_name.to_owned(),
            light_weight_remove: false,
        }
    }

    #[test]
    fn a_group_reads_its_target_abilities_in_order() {
        let table = AbilityGroupTable::from_files(vec![groups(GIRL)]);

        let wind = table.get("Avatar_Player_AbilityGroup_Girl_Wind").unwrap();
        assert_eq!(wind.target_type, "ABILITY_GROUP_TARGET_AVATAR");
        assert_eq!(
            wind.target_abilities,
            [
                ability("Avatar_PlayerGirl_ExtraAttack_Wind", ""),
                ability("Avatar_Player_UziExplode_Mix", "Boost")
            ]
        );

        let common = table.get("Avatar_Player_AbilityGroup_Girl_Common").unwrap();
        assert_eq!(
            common.target_abilities,
            [ability("Avatar_PlayerGirl_ExtraAttack_Common", "")]
        );
    }

    #[test]
    fn a_group_without_target_abilities_has_none() {
        let table = AbilityGroupTable::from_files(vec![groups(GIRL)]);

        let team = table.get("Light_Stone_Play_TeamBuff").unwrap();
        assert_eq!(team.target_type, "ABILITY_GROUP_TARGET_TEAM");
        assert!(team.target_abilities.is_empty());
    }

    #[test]
    fn stray_entries_and_list_files_are_not_groups() {
        let table = AbilityGroupTable::from_files(vec![groups(GIRL), groups("[{\"a\": 1}]")]);

        assert_eq!(table.len(), 3);
        for stray in ["BFEAKGELHBP", "events", "AKKBJBFAKOF", "cdGroupConfigMap"] {
            assert_eq!(table.get(stray), None, "{stray}");
        }
    }

    #[test]
    fn a_malformed_group_is_an_error_naming_the_file_and_key() {
        let text = r#"{"Avatar_Player_AbilityGroup_Girl_Common": {
            "abilityGroupTargetType": "ABILITY_GROUP_TARGET_AVATAR",
            "targetAbilities": null
        }}"#;

        let error = file_groups("Girl.json", serde_json::from_str(text).unwrap()).unwrap_err();

        let PackError::Entry { path, key, message } = &error else {
            panic!("{error:?}");
        };

        assert_eq!(
            (path.as_str(), key.as_str()),
            ("Girl.json", "Avatar_Player_AbilityGroup_Girl_Common")
        );

        assert!(message.contains("null"), "{message}");
    }

    #[test]
    fn a_name_in_two_files_keeps_the_first() {
        let later = r#"{"Light_Stone_Play_TeamBuff": {
            "abilityGroupTargetType": "ABILITY_GROUP_TARGET_AVATAR"
        }}"#;
        let table = AbilityGroupTable::from_files(vec![groups(GIRL), groups(later)]);

        let team = table.get("Light_Stone_Play_TeamBuff").unwrap();
        assert_eq!(team.target_type, "ABILITY_GROUP_TARGET_TEAM");
    }
}
