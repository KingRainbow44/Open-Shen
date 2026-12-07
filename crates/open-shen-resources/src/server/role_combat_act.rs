use open_shen_types::{ConfigId, DungeonId, GroupId, MonsterId, SceneId};
use serde::Deserialize;

use crate::table::Row;

/// One Imaginarium Theater act of a season and difficulty.
///
/// Several levels may share an index.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RoleCombatActRow {
    pub schedule_id: u32,
    pub difficulty_id: u32,
    /// 1-based, the act's place in the run.
    pub act_index: u32,
    pub level_id: u32,
    pub scene_id: SceneId,
    /// Absent when the act's dungeon was never seen.
    ///
    /// Such an act cannot be entered.
    #[serde(default)]
    pub dungeon_id: Option<DungeonId>,
    #[serde(default)]
    pub waves: Vec<RoleCombatActWave>,
    #[serde(default)]
    pub entries: Vec<RoleCombatActEntry>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RoleCombatActWave {
    pub wave: u32,
    pub monsters: Vec<RoleCombatActMonster>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RoleCombatActMonster {
    pub group_id: GroupId,
    pub config_id: ConfigId,
    pub monster_id: MonsterId,
    pub level: u32,
    pub affix_ids: Vec<u32>,
}

/// A won act's settle entry and the coin it paid.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoleCombatActEntry {
    pub key: u32,
    pub coin: u32,
}

impl Row for RoleCombatActRow {
    type Key = (u32, u32, u32);

    fn key(&self) -> (u32, u32, u32) {
        (self.schedule_id, self.difficulty_id, self.act_index)
    }
}

/// The levels one act of a season and difficulty rolls from, weighted.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RoleCombatActRollRow {
    pub schedule_id: u32,
    pub difficulty_id: u32,
    pub act_index: u32,
    pub levels: Vec<RoleCombatRollLevel>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RoleCombatRollLevel {
    pub level_id: u32,
    pub weight: u32,
}

impl Row for RoleCombatActRollRow {
    type Key = (u32, u32, u32);

    fn key(&self) -> (u32, u32, u32) {
        (self.schedule_id, self.difficulty_id, self.act_index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_act_row_reads_its_dungeon_waves_and_entries() {
        let json = r#"{"scheduleId": 31, "difficultyId": 127, "actIndex": 1, "levelId": 901,
            "sceneId": 48001, "dungeonId": 149,
            "waves": [{"wave": 1, "monsters": [{"groupId": 248001001, "configId": 1001,
                "monsterId": 21010101, "level": 90, "affixIds": [3001]}]}],
            "entries": [{"key": 1, "coin": 120}]}"#;

        let row: RoleCombatActRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.key(), (31, 127, 1));
        assert_eq!(row.dungeon_id, Some(DungeonId(149)));
        assert_eq!(row.waves[0].monsters[0].monster_id, MonsterId(21_010_101));
        assert_eq!(row.waves[0].monsters[0].affix_ids, [3001]);
        assert_eq!(row.entries, [RoleCombatActEntry { key: 1, coin: 120 }]);
    }

    #[test]
    fn an_act_row_without_a_dungeon_waves_or_entries_reads_them_empty() {
        let bare = r#"{"scheduleId": 31, "difficultyId": 127, "actIndex": 2, "levelId": 902,
            "sceneId": 48002}"#;

        let row: RoleCombatActRow = serde_json::from_str(bare).unwrap();

        assert_eq!(row.dungeon_id, None);
        assert!(row.waves.is_empty() && row.entries.is_empty());
    }

    #[test]
    fn an_act_row_with_an_unknown_field_is_refused() {
        let typo = r#"{"scheduleId": 31, "difficultyId": 127, "actIndex": 2, "levelId": 902,
            "sceneId": 48002, "dungeonID": 150, "waves": [], "entries": []}"#;

        assert!(serde_json::from_str::<RoleCombatActRow>(typo).is_err());
    }

    #[test]
    fn a_roll_row_reads_its_weighted_levels() {
        let json = r#"{"scheduleId": 31, "difficultyId": 127, "actIndex": 2,
            "levels": [{"levelId": 902, "weight": 3}, {"levelId": 905, "weight": 1}]}"#;

        let row: RoleCombatActRollRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.key(), (31, 127, 2));

        let levels: Vec<_> = row.levels.iter().map(|l| (l.level_id, l.weight)).collect();
        assert_eq!(levels, [(902, 3), (905, 1)]);
    }

    #[test]
    fn a_roll_row_with_an_unknown_field_is_refused() {
        let typo = r#"{"scheduleId": 31, "difficultyId": 127, "actIndex": 2,
            "levels": [{"levelID": 902, "weight": 3}]}"#;

        assert!(serde_json::from_str::<RoleCombatActRollRow>(typo).is_err());
    }
}
