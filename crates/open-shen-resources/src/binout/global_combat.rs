use std::collections::HashMap;

use serde::Deserialize;

pub(crate) const GLOBAL_COMBAT: &str = "BinOutput/Common/ConfigGlobalCombat.json";

/// `ConfigGlobalCombat.defaultAbilities` by name; an obfuscated list without an alias reads empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DefaultAbilities {
    pub default_avatar_abilities: Vec<String>,
    pub default_team_abilities: Vec<String>,
    #[serde(rename = "defaultMPLevelAbilities")]
    pub default_mp_level_abilities: Vec<String>,
    pub level_element_abilities: Vec<String>,
    /// 7.2's key by alias, for packs built before the pack's rename row.
    #[serde(alias = "DGMMHCBBEJK")]
    pub evaluate_global_value_abilities: Vec<String>,
    pub level_default_abilities: Vec<String>,
    pub level_item_abilities: Vec<String>,
    #[serde(rename = "levelSBuffAbilities")]
    pub level_sbuff_abilities: Vec<String>,
    /// Spelt as in the client data.
    #[serde(rename = "monterEliteAbilityName")]
    pub monster_elite_ability_name: String,
    /// `None` when absent.
    pub non_humanoid_move_abilities: Option<Vec<String>>,
}

impl DefaultAbilities {
    /// Official `isGlobalCombatLevelElementAbility`: the level element or global value list.
    pub fn is_level_element_ability(&self, name: &str) -> bool {
        let named = |list: &[String]| list.iter().any(|listed| listed == name);
        named(&self.level_element_abilities) || named(&self.evaluate_global_value_abilities)
    }
}

/// The reaction tables of `ConfigGlobalCombat` the damage recompute reads, by client names.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ElementReactions {
    /// Attack tag to the reaction its damage is, official `getElementReactionTypeByAttackTag`.
    #[serde(rename = "attacktagToElementreactionDictionary")]
    pub by_attack_tag: HashMap<String, String>,
    /// Reaction to the elements it amplifies and their rate.
    #[serde(rename = "elemAmplifyDamage")]
    pub amplify: HashMap<String, HashMap<String, f32>>,
}

/// `ConfigGlobalCombat.eliteShield`: per shield type, a ratio per hit element in `row` order.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EliteShieldTable {
    pub row: Vec<String>,
    #[serde(rename = "shieldDamageRatiosMap")]
    pub ratios: HashMap<String, EliteShieldRatios>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EliteShieldRatios {
    pub damage_ratio: Vec<f32>,
    pub damage_suffer_ratio: Vec<f32>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct GlobalCombatFile {
    pub default_abilities: DefaultAbilities,
    pub elite_shield: EliteShieldTable,
    #[serde(flatten)]
    pub reactions: ElementReactions,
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
    fn the_elite_shield_table_reads_its_rows_and_ratios() {
        let file: GlobalCombatFile = serde_json::from_str(
            r#"{ "eliteShield": { "row": ["None", "Fire"], "shieldDamageRatiosMap": {
                   "Avatar_Rock": { "damageRatio": [0.667, 0.5], "type": "default" },
                   "Suffer": { "damageRatio": [1.0], "damageSufferRatio": [0.5] } } } }"#,
        )
        .unwrap();
        let shield = file.elite_shield;

        assert_eq!(shield.row, ["None", "Fire"]);
        assert_eq!(shield.ratios["Avatar_Rock"].damage_ratio, [0.667, 0.5]);
        assert!(shield.ratios["Avatar_Rock"].damage_suffer_ratio.is_empty());
        assert_eq!(shield.ratios["Suffer"].damage_suffer_ratio, [0.5]);
    }

    #[test]
    fn the_reaction_tables_read_their_client_names() {
        let file: GlobalCombatFile = serde_json::from_str(
            r#"{ "attacktagToElementreactionDictionary": { "BurningDamage": "Burning" },
                 "elemAmplifyDamage": { "Melt": { "Fire": 1.0, "Ice": 0.5 } },
                 "defaultAbilities": {} }"#,
        )
        .unwrap();
        let reactions = file.reactions;

        assert_eq!(reactions.by_attack_tag["BurningDamage"], "Burning");
        assert_eq!(reactions.amplify["Melt"]["Ice"], 0.5);
        assert!(!reactions.amplify["Melt"].contains_key("Rock"));
    }

    #[test]
    fn the_unaliased_7_2_lists_read_only_under_the_names_the_pack_gives_them() {
        let renamed: GlobalCombatFile = serde_json::from_str(
            r#"{ "defaultAbilities": { "nonHumanoidMoveAbilities": ["Unique_AbilityCrash"],
                 "defaultTeamAbilities": ["TeamAbility_MoonPhase"] } }"#,
        )
        .unwrap();
        let obfuscated: GlobalCombatFile = serde_json::from_str(
            r#"{ "defaultAbilities": { "ECKEKIALKKH": ["Unique_AbilityCrash"],
                 "IJAKKGBINDD": ["TeamAbility_MoonPhase"] } }"#,
        )
        .unwrap();

        let renamed = renamed.default_abilities;
        assert_eq!(
            renamed.non_humanoid_move_abilities,
            Some(vec!["Unique_AbilityCrash".to_owned()])
        );
        assert_eq!(renamed.default_team_abilities, ["TeamAbility_MoonPhase"]);
        assert_eq!(obfuscated.default_abilities, DefaultAbilities::default());
    }

    #[test]
    fn the_global_value_list_reads_under_its_name_or_its_7_2_key() {
        let read = |json: &str| {
            let file: GlobalCombatFile = serde_json::from_str(json).unwrap();
            file.default_abilities.evaluate_global_value_abilities
        };

        let named = read(r#"{ "defaultAbilities": { "evaluateGlobalValueAbilities": ["A"] } }"#);
        let obfuscated = read(r#"{ "defaultAbilities": { "DGMMHCBBEJK": ["B"] } }"#);
        assert_eq!(named, ["A"]);
        assert_eq!(obfuscated, ["B"]);
    }

    #[test]
    fn a_global_value_ability_counts_as_a_level_element_ability() {
        let defaults = DefaultAbilities {
            level_element_abilities: vec!["Element".to_owned()],
            evaluate_global_value_abilities: vec!["OverGrow".to_owned()],
            level_default_abilities: vec!["Default".to_owned()],
            ..DefaultAbilities::default()
        };

        assert!(defaults.is_level_element_ability("Element"));
        assert!(defaults.is_level_element_ability("OverGrow"));
        assert!(!defaults.is_level_element_ability("Default"));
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
