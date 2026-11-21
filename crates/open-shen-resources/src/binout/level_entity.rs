use serde::Deserialize;

use crate::binout::entity::EntityAbility;

pub(crate) const LEVEL_ENTITY_DIR: &str = "BinOutput/LevelEntity";

/// One `BinOutput/LevelEntity` config, as a scene row's `levelEntityConfig` names it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LevelEntity {
    /// Every avatar in the scene holds these after its config abilities; 7.2 hides the key.
    #[serde(alias = "KNNDIKNGIJP")]
    pub avatar_abilities: Vec<EntityAbility>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn avatar_names(level: &LevelEntity) -> Vec<&str> {
        level
            .avatar_abilities
            .iter()
            .map(|ability| ability.ability_name.as_str())
            .collect()
    }

    #[test]
    fn avatar_abilities_read_by_name() {
        let level: LevelEntity = serde_json::from_str(
            r#"{ "avatarAbilities": [{ "abilityID": "AirGun", "abilityName": "Dvalin_S01_AirGun" }],
                 "abilities": [{ "abilityName": "Dvalin_S00_ResetSkyBox" }] }"#,
        )
        .unwrap();

        assert_eq!(avatar_names(&level), ["Dvalin_S01_AirGun"]);
    }

    #[test]
    fn avatar_abilities_read_under_the_7_2_keys() {
        let level: LevelEntity = serde_json::from_str(
            r#"{ "$type": "KODHCNPMHAG",
                 "IBCDACLGKLN": [{ "EJPDMBBCLBC": "Dvalin_S00_ResetSkyBox",
                                   "FNKFMMKPGBP": "Dvalin_S00_ResetSkyBox" }],
                 "KNNDIKNGIJP": [{ "EGFODFCGKLG": false, "EJPDMBBCLBC": "",
                                   "FNKFMMKPGBP": "Dvalin_S01_AirGun", "GADMKFHCDGB": "" }] }"#,
        )
        .unwrap();

        assert_eq!(avatar_names(&level), ["Dvalin_S01_AirGun"]);
        assert_eq!(level.avatar_abilities[0].ability_override, "");
    }
}
