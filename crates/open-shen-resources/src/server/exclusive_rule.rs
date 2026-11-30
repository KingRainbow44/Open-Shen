use serde::Deserialize;

use crate::table::Row;

/// Official `ExclusiveRuleType`: what kind of object a rule names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum ExclusiveRuleType {
    #[serde(rename = "EXCLUSIVE_RULE_WEAPON_AFFIX")]
    WeaponAffix,
    #[serde(rename = "EXCLUSIVE_RULE_FLYCLOAK")]
    Flycloak,
}

/// Official `ExclusivePlatformType`; 3.4 knows only the PlayStation one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum ExclusivePlatform {
    #[serde(rename = "EXCLUSIVE_PSN")]
    Psn,
}

impl ExclusivePlatform {
    /// Official `isPsnPlatform`: `PLATFORM_TYPE_PS4` and `PLATFORM_TYPE_PS5`.
    const PSN_PLATFORM_TYPES: [u32; 2] = [4, 8];

    /// Whether a client logged in with `platform_type` may use what this platform holds.
    pub fn admits(self, platform_type: u32) -> bool {
        match self {
            Self::Psn => Self::PSN_PLATFORM_TYPES.contains(&platform_type),
        }
    }
}

/// `{"id": 2001, "exclusivePlatform": "EXCLUSIVE_PSN", "ruleType": "EXCLUSIVE_RULE_FLYCLOAK",
/// "objectId": 140003}`: `Server/ExclusiveRule.json`, official `ExclusiveRuleExcelConfig`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExclusiveRuleRow {
    pub id: u32,
    pub exclusive_platform: ExclusivePlatform,
    pub rule_type: ExclusiveRuleType,
    pub object_id: u32,
}

impl Row for ExclusiveRuleRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_row_reads_its_platform_type_and_object() {
        let rows: Vec<ExclusiveRuleRow> = serde_json::from_str(
            r#"[{"id": 2001, "exclusivePlatform": "EXCLUSIVE_PSN",
                 "ruleType": "EXCLUSIVE_RULE_FLYCLOAK", "objectId": 140003},
                {"id": 1001, "exclusivePlatform": "EXCLUSIVE_PSN",
                 "ruleType": "EXCLUSIVE_RULE_WEAPON_AFFIX", "objectId": 11412}]"#,
        )
        .unwrap();

        assert_eq!(rows[0].rule_type, ExclusiveRuleType::Flycloak);
        assert_eq!(rows[0].object_id, 140003);
        assert_eq!(rows[1].rule_type, ExclusiveRuleType::WeaponAffix);
    }

    #[test]
    fn only_a_ps4_or_ps5_login_is_admitted_to_a_psn_object() {
        let admitted: Vec<u32> = (0..=14)
            .filter(|platform| ExclusivePlatform::Psn.admits(*platform))
            .collect();

        assert_eq!(admitted, [4, 8]);
    }
}
