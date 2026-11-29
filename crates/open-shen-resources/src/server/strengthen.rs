use open_shen_types::DungeonId;
use serde::Deserialize;

use crate::table::Row;

/// Official `StrengthenPointType`; its code keys `strengthen_point_data_map`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
pub enum StrengthenPointType {
    #[default]
    #[serde(rename = "STRENGTHEN_POINT_NONE")]
    None,
    #[serde(rename = "STRENGTHEN_POINT_AVATAR")]
    Avatar,
    #[serde(rename = "STRENGTHEN_POINT_WEAPON")]
    Weapon,
    #[serde(rename = "STRENGTHEN_POINT_RELIQUARY")]
    Reliquary,
    #[serde(rename = "STRENGTHEN_POINT_TALENT")]
    Talent,
}

impl StrengthenPointType {
    pub const fn code(self) -> u32 {
        match self {
            Self::None => 0,
            Self::Avatar => 1,
            Self::Weapon => 2,
            Self::Reliquary => 3,
            Self::Talent => 4,
        }
    }
}

/// `{"dungeonId": 103, "baseScores": [{"strengthenPointType": "STRENGTHEN_POINT_AVATAR", ...}]}`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StrengthenBasePointRow {
    pub dungeon_id: DungeonId,
    pub base_scores: Vec<StrengthenBaseScore>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StrengthenBaseScore {
    pub strengthen_point_type: StrengthenPointType,
    pub base_score: u32,
}

impl Row for StrengthenBasePointRow {
    type Key = DungeonId;

    fn key(&self) -> DungeonId {
        self.dungeon_id
    }
}

/// The rank is the avatar's quality code, the weapon's or artifact's rank, 0 for a talent.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StrengthenPointRow {
    pub strengthen_point_type: StrengthenPointType,
    #[serde(default)]
    pub rank_level: u32,
    pub level: u32,
    pub point: u32,
}

impl Row for StrengthenPointRow {
    type Key = (StrengthenPointType, u32, u32);

    fn key(&self) -> Self::Key {
        (self.strengthen_point_type, self.rank_level, self.level)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DungeonTables;
    use crate::table::Table;

    #[test]
    fn a_base_point_row_reads_its_scores_by_type() {
        let json = r#"{"dungeonId": 103, "baseScores": [
            {"strengthenPointType": "STRENGTHEN_POINT_AVATAR", "baseScore": 55548},
            {"strengthenPointType": "STRENGTHEN_POINT_TALENT", "baseScore": 40596}]}"#;

        let row: StrengthenBasePointRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.dungeon_id, DungeonId(103));
        let scores: Vec<(u32, u32)> = row
            .base_scores
            .iter()
            .map(|score| (score.strengthen_point_type.code(), score.base_score))
            .collect();
        assert_eq!(scores, [(1, 55548), (4, 40596)]);
    }

    #[test]
    fn a_point_row_keys_on_its_type_rank_and_level() {
        let json = r#"{"strengthenPointType": "STRENGTHEN_POINT_WEAPON", "rankLevel": 4,
            "level": 90, "point": 7000}"#;

        let row: StrengthenPointRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.key(), (StrengthenPointType::Weapon, 4, 90));
        assert_eq!(row.point, 7000);
    }

    #[test]
    fn every_type_codes_as_official() {
        let types = [
            StrengthenPointType::None,
            StrengthenPointType::Avatar,
            StrengthenPointType::Weapon,
            StrengthenPointType::Reliquary,
            StrengthenPointType::Talent,
        ];

        assert_eq!(types.map(StrengthenPointType::code), [0, 1, 2, 3, 4]);
    }

    #[test]
    fn a_point_without_a_row_is_zero() {
        let row = |level: u32, point: u32| StrengthenPointRow {
            strengthen_point_type: StrengthenPointType::Talent,
            rank_level: 0,
            level,
            point,
        };
        let tables = DungeonTables {
            strengthen_points: Table::from_rows("points", vec![row(1, 1000), row(2, 1605)])
                .unwrap(),
            ..DungeonTables::default()
        };

        assert_eq!(
            tables.strengthen_point(StrengthenPointType::Talent, 0, 2),
            1605
        );
        assert_eq!(
            tables.strengthen_point(StrengthenPointType::Talent, 0, 3),
            0
        );
        assert_eq!(
            tables.strengthen_point(StrengthenPointType::Weapon, 0, 1),
            0
        );
    }
}
