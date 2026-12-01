use open_shen_types::AvatarId;
use serde::Deserialize;

use crate::table::Row;

/// `Server/GameplayRecommendation.json`, official 3.4 `GameplayRecommendationAvatarConfig`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct GameplayRecommendationRow {
    pub avatar_id: AvatarId,
    /// Official `skill_config_map`, keyed by skill depot.
    pub skills: Vec<RecommendedSkills>,
    /// Official `reliquary_config_map`, keyed by equip type.
    pub reliquaries: Vec<RecommendedMainProps>,
    /// Official `element_reliquary_config_map`, keyed by element type, then equip type.
    pub element_reliquaries: Vec<RecommendedMainProps>,
    /// 7.2 only, so not in the 3.4 config: the plain and per element weapon lists, in order.
    pub weapons: Vec<RecommendedWeapon>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct RecommendedSkills {
    pub skill_depot_id: u32,
    pub skill_id_list: Vec<u32>,
}

/// One slot's main stats, `element_type` 0 outside the element map.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct RecommendedMainProps {
    pub element_type: u32,
    pub equip_type: u32,
    pub main_props: Vec<MainPropShare>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct MainPropShare {
    pub main_prop_id: u32,
    pub permillage: u32,
}

/// One weapon, `element_type` 0 outside the travelers' per element lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct RecommendedWeapon {
    pub element_type: u32,
    pub use_weapon_id: u32,
    /// `WeaponTier`: 1 low, 2 mid, 3 high.
    pub weapon_tier: u32,
}

impl Row for GameplayRecommendationRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.avatar_id.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recommendation_row_reads_its_skill_orders_and_main_props() {
        let row: GameplayRecommendationRow = serde_json::from_str(
            r#"{"avatarId": 10000005,
                "skills": [{"skillDepotId": 504, "skillIdList": [10541, 10542, 10545]}],
                "elementReliquaries": [{"elementType": 7, "equipType": 4,
                    "mainProps": [{"mainPropId": 50990, "permillage": 600}]}]}"#,
        )
        .unwrap();

        assert_eq!(row.avatar_id, AvatarId(10000005));
        assert_eq!(row.skills[0].skill_id_list, [10541, 10542, 10545]);
        assert!(row.reliquaries.is_empty());
        let share = MainPropShare {
            main_prop_id: 50990,
            permillage: 600,
        };
        assert_eq!(row.element_reliquaries[0].main_props, [share]);
        let unknown = r#"{"avatarId": 1, "sets": []}"#;
        assert!(serde_json::from_str::<GameplayRecommendationRow>(unknown).is_err());
    }

    #[test]
    fn a_recommendation_row_reads_its_weapons_plain_and_per_element() {
        let row: GameplayRecommendationRow = serde_json::from_str(
            r#"{"avatarId": 10000005,
                "weapons": [{"useWeaponId": 11509, "weaponTier": 3},
                    {"elementType": 7, "useWeaponId": 11401, "weaponTier": 2}]}"#,
        )
        .unwrap();

        let plain = RecommendedWeapon {
            element_type: 0,
            use_weapon_id: 11509,
            weapon_tier: 3,
        };
        let elemental = RecommendedWeapon {
            element_type: 7,
            use_weapon_id: 11401,
            weapon_tier: 2,
        };
        assert_eq!(row.weapons, [plain, elemental]);
    }
}
