use serde::Deserialize;

/// The part of an avatar, monster or gadget config the world crates share.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ConfigEntity {
    pub abilities: Vec<EntityAbility>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EntityAbility {
    pub ability_name: String,
    /// Empty is `"Default"`.
    pub ability_override: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(config: &ConfigEntity) -> Vec<&str> {
        config
            .abilities
            .iter()
            .map(|ability| ability.ability_name.as_str())
            .collect()
    }

    #[test]
    fn an_avatar_config_lists_its_abilities_in_file_order() {
        let config: ConfigEntity = serde_json::from_str(
            r#"{ "abilities": [
                { "abilityID": "Cam", "abilityName": "Avatar_Player_CamCtrl", "abilityOverride": "" },
                { "abilityID": "Bomber", "abilityName": "Avatar_Player_FlyingBomber" }
            ], "combat": { "property": {} }, "BCJBHDPIFHG": 1 }"#,
        )
        .unwrap();
        assert_eq!(
            names(&config),
            ["Avatar_Player_CamCtrl", "Avatar_Player_FlyingBomber"]
        );
        assert_eq!(config.abilities[1].ability_override, "");
    }

    #[test]
    fn a_monster_config_keeps_the_ability_override() {
        let config: ConfigEntity = serde_json::from_str(
            r#"{ "abilities": [
                { "abilityID": "Alert", "abilityName": "Thoarder_Alert", "abilityOverride": "Elite",
                  "lightWeightRemove": true }
            ], "aibeta": {} }"#,
        )
        .unwrap();
        assert_eq!(names(&config), ["Thoarder_Alert"]);
        assert_eq!(config.abilities[0].ability_override, "Elite");
    }

    #[test]
    fn a_gadget_config_without_abilities_has_none() {
        let config: ConfigEntity =
            serde_json::from_str(r#"{ "common": {}, "hasModel": true }"#).unwrap();
        assert!(config.abilities.is_empty());
    }
}
