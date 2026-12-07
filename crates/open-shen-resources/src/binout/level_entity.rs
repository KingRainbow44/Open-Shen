use serde::Deserialize;

use crate::binout::entity::EntityAbility;

pub(crate) const LEVEL_ENTITY_DIR: &str = "BinOutput/LevelEntity";

/// One `BinOutput/LevelEntity` config, as a scene row's `levelEntityConfig` names it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LevelEntity {
    /// Every avatar in the scene holds these after its config abilities.
    ///
    /// 7.2 hides the key.
    #[serde(alias = "KNNDIKNGIJP")]
    pub avatar_abilities: Vec<EntityAbility>,
    /// The scene entity holds these after the `ConfigGlobalCombat` level lists.
    #[serde(alias = "IBCDACLGKLN")]
    pub abilities: Vec<EntityAbility>,
    /// Every team entity in the scene holds these after `defaultTeamAbilities`.
    #[serde(alias = "GAKBFMMJCNM")]
    pub team_abilities: Vec<EntityAbility>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(abilities: &[EntityAbility]) -> Vec<&str> {
        abilities
            .iter()
            .map(|ability| ability.ability_name.as_str())
            .collect()
    }

    #[test]
    fn ability_lists_read_by_name() {
        let level: LevelEntity = serde_json::from_str(
            r#"{ "avatarAbilities": [{ "abilityID": "AirGun", "abilityName": "Dvalin_S01_AirGun" }],
                 "abilities": [{ "abilityName": "Dvalin_S00_ResetSkyBox" }],
                 "teamAbilities": [{ "abilityName": "Team_Cold_WhiteBox" }] }"#,
        )
        .unwrap();

        assert_eq!(names(&level.avatar_abilities), ["Dvalin_S01_AirGun"]);
        assert_eq!(names(&level.abilities), ["Dvalin_S00_ResetSkyBox"]);
        assert_eq!(names(&level.team_abilities), ["Team_Cold_WhiteBox"]);
    }

    #[test]
    fn ability_lists_read_under_the_7_2_keys() {
        let level: LevelEntity = serde_json::from_str(
            r#"{ "$type": "KODHCNPMHAG",
                 "IBCDACLGKLN": [{ "EJPDMBBCLBC": "Dvalin_S00_ResetSkyBox",
                                   "FNKFMMKPGBP": "Dvalin_S00_ResetSkyBox" }],
                 "KNNDIKNGIJP": [{ "EGFODFCGKLG": false, "EJPDMBBCLBC": "",
                                   "FNKFMMKPGBP": "Dvalin_S01_AirGun", "GADMKFHCDGB": "" }],
                 "GAKBFMMJCNM": [{ "EGFODFCGKLG": false, "EJPDMBBCLBC": "",
                                   "FNKFMMKPGBP": "ActivityAbility_MistTrialV3_Team_47201",
                                   "GADMKFHCDGB": "" }] }"#,
        )
        .unwrap();

        assert_eq!(names(&level.avatar_abilities), ["Dvalin_S01_AirGun"]);
        assert_eq!(level.avatar_abilities[0].ability_override, "");
        assert_eq!(names(&level.abilities), ["Dvalin_S00_ResetSkyBox"]);
        assert_eq!(
            names(&level.team_abilities),
            ["ActivityAbility_MistTrialV3_Team_47201"]
        );
    }
}
