use std::collections::HashMap;

use open_shen_types::GroupId;
use serde::Deserialize;

use crate::error::PackError;
use crate::table::{Row, Table};

/// Official `ConfigDeathZone`: `{"id": 330101, "isDefaultOpen": true, "groupList": [133301142]}`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeathZoneConfig {
    pub id: u32,
    pub is_default_open: bool,
    /// 1 to 3, a `DeathRegionLevelExcelConfigData` row; read by the erosion plays, not built.
    #[serde(default)]
    pub level: u32,
    #[serde(default)]
    pub group_list: Vec<GroupId>,
    /// The polygons 069's seam walks to tell a player the zone it stands in.
    #[serde(default)]
    pub polygon_list: Vec<u32>,
}

impl Row for DeathZoneConfig {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// Official `rewriteDeathZoneConfig` refuses a group two zones list, so a script finds one zone.
pub(crate) fn check_death_zones(
    path: &str,
    rows: Vec<DeathZoneConfig>,
) -> Result<Table<DeathZoneConfig>, PackError> {
    let mut zone_of_group = HashMap::new();
    for (row, zone) in rows.iter().enumerate() {
        for group in &zone.group_list {
            let Some(first) = zone_of_group.insert(group.0, zone.id) else {
                continue;
            };
            let message = format!("group {} is in zones {first} and {}", group.0, zone.id);
            let path = path.to_owned();
            return Err(PackError::Invalid { path, row, message });
        }
    }

    Table::from_rows(path, rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATH: &str = "Server/ConfigDeathZone.json";

    fn zones(json: &str) -> Result<Table<DeathZoneConfig>, PackError> {
        check_death_zones(PATH, serde_json::from_str(json).unwrap())
    }

    #[test]
    fn a_zone_with_only_its_id_and_default_reads_empty_lists() {
        let zones = zones(r#"[{"id": 330101, "isDefaultOpen": true}]"#).unwrap();

        let expected = DeathZoneConfig {
            id: 330101,
            is_default_open: true,
            ..DeathZoneConfig::default()
        };
        assert_eq!(zones.get(330101), Some(&expected));
    }

    #[test]
    fn a_full_zone_reads_its_level_groups_and_polygons() {
        let json = r#"[{"id": 330111, "isDefaultOpen": false, "level": 2,
            "groupList": [133301038, 133301142], "polygonList": [330111]}]"#;

        let zones = zones(json).unwrap();

        let zone = zones.get(330111).unwrap();
        assert_eq!(zone.level, 2);
        assert_eq!(zone.group_list, [GroupId(133301038), GroupId(133301142)]);
        assert_eq!(zone.polygon_list, [330111]);
    }

    #[test]
    fn a_group_two_zones_list_fails_the_load_naming_the_second() {
        let json = r#"[{"id": 330101, "isDefaultOpen": true, "groupList": [133301142]},
            {"id": 330102, "isDefaultOpen": true, "groupList": [133301143, 133301142]}]"#;

        let error = zones(json).unwrap_err();

        assert_eq!(
            error.to_string(),
            "Server/ConfigDeathZone.json: row 1: group 133301142 is in zones 330101 and 330102"
        );
    }

    #[test]
    fn a_zone_listed_twice_fails_the_load() {
        let json = r#"[{"id": 330101, "isDefaultOpen": true},
            {"id": 330101, "isDefaultOpen": false}]"#;

        let error = zones(json).unwrap_err();

        assert_eq!(
            error.to_string(),
            "Server/ConfigDeathZone.json: row 1: duplicate key 330101"
        );
    }

    #[test]
    fn a_zone_without_its_default_or_with_a_misspelt_field_is_refused() {
        let no_default = r#"[{"id": 330101}]"#;
        let typo = r#"[{"id": 330101, "isDefaultOpen": true, "groupLists": []}]"#;

        assert!(serde_json::from_str::<Vec<DeathZoneConfig>>(no_default).is_err());
        assert!(serde_json::from_str::<Vec<DeathZoneConfig>>(typo).is_err());
    }
}
