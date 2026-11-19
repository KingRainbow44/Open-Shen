use serde::Deserialize;

pub(crate) const GLOBAL_COMBAT: &str = "BinOutput/Common/ConfigGlobalCombat.json";

/// `ConfigGlobalCombat.defaultAbilities` under plain names; 7.2's obfuscated lists read empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DefaultAbilities {
    pub default_avatar_abilities: Vec<String>,
    /// 7.2 keys it `IJAKKGBINDD` until the pack's rename table names it.
    pub default_team_abilities: Vec<String>,
    #[serde(rename = "defaultMPLevelAbilities")]
    pub default_mp_level_abilities: Vec<String>,
    pub level_element_abilities: Vec<String>,
    pub level_default_abilities: Vec<String>,
    pub level_item_abilities: Vec<String>,
    #[serde(rename = "levelSBuffAbilities")]
    pub level_sbuff_abilities: Vec<String>,
    /// Spelt as in the client data.
    #[serde(rename = "monterEliteAbilityName")]
    pub monster_elite_ability_name: String,
    /// `None` when the pack lacks the key, as 7.2 does until the pack's rename table names it.
    pub non_humanoid_move_abilities: Option<Vec<String>>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct GlobalCombatFile {
    pub default_abilities: DefaultAbilities,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_abilities_read_the_client_spellings() {
        let file: GlobalCombatFile = serde_json::from_str(
            r#"{ "defaultAbilities": {
                "defaultAvatarAbilities": ["Avatar_HDMesh_Controller"],
                "defaultMPLevelAbilities": ["SceneAbility_Thunder"],
                "levelSBuffAbilities": ["SBuff"],
                "levelElementAbilities": ["Element"],
                "monterEliteAbilityName": "MonsterEliteAbility",
                "IJAKKGBINDD": ["TeamAbility_MoonPhase"]
            }, "elemUI": {} }"#,
        )
        .unwrap();
        let defaults = file.default_abilities;
        assert_eq!(
            defaults.default_avatar_abilities,
            ["Avatar_HDMesh_Controller"]
        );
        assert_eq!(
            defaults.default_mp_level_abilities,
            ["SceneAbility_Thunder"]
        );
        assert_eq!(defaults.level_sbuff_abilities, ["SBuff"]);
        assert_eq!(defaults.level_element_abilities, ["Element"]);
        assert_eq!(defaults.monster_elite_ability_name, "MonsterEliteAbility");
        assert!(defaults.default_team_abilities.is_empty());
        assert_eq!(defaults.non_humanoid_move_abilities, None);
    }

    #[test]
    fn a_named_non_humanoid_move_list_reads_even_empty() {
        let file: GlobalCombatFile =
            serde_json::from_str(r#"{ "defaultAbilities": { "nonHumanoidMoveAbilities": [] } }"#)
                .unwrap();
        assert_eq!(
            file.default_abilities.non_humanoid_move_abilities,
            Some(Vec::new())
        );
    }
}
