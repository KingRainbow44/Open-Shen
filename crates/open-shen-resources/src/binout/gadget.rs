use std::collections::HashMap;

use serde::Deserialize;

use crate::error::PackError;
use crate::json::read_dir;
use crate::pack::PackDir;

const GADGET_CONFIG_DIR: &str = "BinOutput/Gadget";

/// A config's `combat.property`; official reads its flags as false when the block is absent.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GadgetCombatProperty {
    pub hp: f32,
    pub attack: f32,
    pub defense: f32,
    #[serde(rename = "isLockHP")]
    pub is_lock_hp: bool,
    pub is_invincible: bool,
    pub use_creator_property: bool,
    pub level: u32,
    pub level_option: LevelOption,
}

/// Official `data::LevelOption`: where a client gadget's level comes from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum LevelOption {
    DungeonLevel,
    WorldLevel,
    Creator,
    #[default]
    #[serde(other)]
    None,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct ConfigGadget {
    combat: Combat,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Combat {
    property: Option<GadgetCombatProperty>,
}

/// The configs of `BinOutput/Gadget` that carry a `combat.property` block, by config name.
#[derive(Debug, Default)]
pub struct GadgetConfigs(HashMap<String, GadgetCombatProperty>);

impl GadgetConfigs {
    /// Each file maps config names to configs; a pack without the folder loads none.
    pub(crate) fn load(pack: &PackDir) -> Result<Self, Vec<PackError>> {
        if !pack.exists(GADGET_CONFIG_DIR) {
            return Ok(Self::default());
        }
        let files = read_dir::<HashMap<String, ConfigGadget>>(pack, GADGET_CONFIG_DIR)?;
        Ok(Self::from_files(files.into_iter().map(|(_, file)| file)))
    }

    fn from_files(files: impl IntoIterator<Item = HashMap<String, ConfigGadget>>) -> Self {
        let mut properties = HashMap::new();
        for file in files {
            for (name, config) in file {
                if let Some(property) = config.combat.property {
                    properties.entry(name).or_insert(property);
                }
            }
        }
        Self(properties)
    }

    pub fn property(&self, json_name: &str) -> Option<&GadgetCombatProperty> {
        self.0.get(json_name)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl FromIterator<(String, GadgetCombatProperty)> for GadgetConfigs {
    fn from_iter<I: IntoIterator<Item = (String, GadgetCombatProperty)>>(properties: I) -> Self {
        Self(properties.into_iter().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn configs(files: &[&str]) -> GadgetConfigs {
        GadgetConfigs::from_files(files.iter().map(|file| serde_json::from_str(file).unwrap()))
    }

    #[test]
    fn a_config_property_reads_its_props_and_flags() {
        let configs = configs(&[r#"{
            "SceneObj_Gather_Default_Ore": { "combat": { "beHit": {},
                "property": { "hp": 99999.0, "isGhostToAllied": true, "weight": 50.0 } } },
            "SearchPoint": { "combat": { "property": { "hp": 99999.0, "isLockHP": true } } },
            "Leaves": { "combat": { "property": { "attack": 20.0, "defense": 5,
                "isInvincible": true, "useCreatorProperty": true } } }
        }"#]);

        let ore = configs.property("SceneObj_Gather_Default_Ore").unwrap();
        assert_eq!((ore.hp, ore.attack, ore.defense), (99999.0, 0.0, 0.0));
        assert!(!ore.is_lock_hp && !ore.is_invincible && !ore.use_creator_property);
        assert!(configs.property("SearchPoint").unwrap().is_lock_hp);
        let leaves = configs.property("Leaves").unwrap();
        assert_eq!((leaves.attack, leaves.defense), (20.0, 5.0));
        assert!(leaves.is_invincible && leaves.use_creator_property);
        assert_eq!(configs.len(), 3);
    }

    #[test]
    fn a_config_property_reads_its_level_and_level_option() {
        let configs = configs(&[r#"{
            "Summon": { "combat": { "property": { "level": 90, "levelOption": "Creator" } } },
            "Field": { "combat": { "property": { "levelOption": "DungeonLevel" } } },
            "Odd": { "combat": { "property": { "levelOption": "SomethingNew" } } }
        }"#]);

        let summon = configs.property("Summon").unwrap();
        assert_eq!(
            (summon.level, summon.level_option),
            (90, LevelOption::Creator)
        );
        let field = configs.property("Field").unwrap();
        assert_eq!(
            (field.level, field.level_option),
            (0, LevelOption::DungeonLevel)
        );
        assert_eq!(
            configs.property("Odd").unwrap().level_option,
            LevelOption::None
        );
    }

    #[test]
    fn a_config_without_a_property_block_is_left_out() {
        let configs = configs(&[
            r#"{ "Plain": { "combatTemplate": "", "hasModel": true },
                 "NoProperty": { "combat": { "beHit": {} } } }"#,
            r#"{ "Other": { "combat": { "property": {} } } }"#,
        ]);

        assert!(configs.property("Plain").is_none());
        assert!(configs.property("NoProperty").is_none());
        assert_eq!(
            configs.property("Other"),
            Some(&GadgetCombatProperty::default())
        );
    }

    #[test]
    fn a_name_in_two_files_keeps_the_first() {
        let configs = configs(&[
            r#"{ "Twice": { "combat": { "property": { "hp": 1.0 } } } }"#,
            r#"{ "Twice": { "combat": { "property": { "hp": 2.0 } } } }"#,
        ]);

        assert_eq!(configs.property("Twice").unwrap().hp, 1.0);
    }
}
