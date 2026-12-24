use open_shen_types::{DungeonId, GroupId, MonsterId, SceneId};
use serde::Deserialize;

use crate::table::Row;

/// How an act's opponents come and what ends it, for each opponent preview and level type.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RoleCombatLevelFightRow {
    pub preview_id: u32,
    pub level_type: u32,
    /// The opponents kept up at once from the only wave; 0 sends each wave whole.
    #[serde(default)]
    pub at_once: u32,
    /// In seconds, 0 for none.
    #[serde(default)]
    pub time_limit: u32,
    /// The seconds each kill takes off the countdown.
    #[serde(default)]
    pub kill_time: u32,
    pub waves: Vec<Vec<RoleCombatFightMonster>>,
    /// `Inferred` on a row no known act backs.
    #[serde(default)]
    pub source: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RoleCombatFightMonster {
    pub monster_id: MonsterId,
    pub pos: [f32; 3],
    pub yaw: f32,
    #[serde(default)]
    pub affix_ids: Vec<u32>,
    #[serde(default)]
    pub pose_id: Option<u32>,
    #[serde(default)]
    pub title_id: Option<u32>,
    #[serde(default)]
    pub special_name_id: Option<u32>,
}

impl Row for RoleCombatLevelFightRow {
    type Key = (u32, u32);

    fn key(&self) -> (u32, u32) {
        (self.preview_id, self.level_type)
    }
}

/// Where one act of a difficulty is fought and what strengthens its opponents.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RoleCombatRoundRow {
    pub difficulty_id: u32,
    pub round: u32,
    /// The arcana act's index from 1, 0 for the round's own act.
    pub tarot: u32,
    pub scene_id: SceneId,
    pub dungeon_id: DungeonId,
    pub group_id: GroupId,
    pub affix_ids: Vec<u32>,
    #[serde(default)]
    pub source: String,
}

impl Row for RoleCombatRoundRow {
    type Key = (u32, u32, u32);

    /// An arcana act is told apart by its index alone.
    fn key(&self) -> (u32, u32, u32) {
        let round = if self.tarot == 0 { self.round } else { 0 };

        (self.difficulty_id, round, self.tarot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fight_row_reads_its_limits_and_opponents() {
        let json = r#"{"previewId": 35, "levelType": 7, "atOnce": 3, "timeLimit": 200,
            "killTime": 15, "waves": [[{"monsterId": 21020801, "pos": [0.0, 56.7, 9.2],
                "yaw": 180.0, "affixIds": [1031], "poseId": 1}]], "source": "Inferred"}"#;

        let row: RoleCombatLevelFightRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.key(), (35, 7));
        assert_eq!((row.at_once, row.time_limit, row.kill_time), (3, 200, 15));
        let monster = &row.waves[0][0];
        assert_eq!(monster.monster_id, MonsterId(21_020_801));
        assert_eq!((monster.pose_id, monster.title_id), (Some(1), None));
    }

    #[test]
    fn a_fight_row_with_an_unknown_field_is_refused() {
        let typo = r#"{"previewId": 35, "levelType": 7, "atonce": 3, "waves": []}"#;

        assert!(serde_json::from_str::<RoleCombatLevelFightRow>(typo).is_err());
    }

    #[test]
    fn an_arcana_act_is_keyed_apart_from_the_round_that_opens_it() {
        let json = r#"[{"difficultyId": 134, "round": 4, "tarot": 0, "sceneId": 48002,
                "dungeonId": 150, "groupId": 248002001, "affixIds": [1537, 9009]},
            {"difficultyId": 134, "round": 4, "tarot": 1, "sceneId": 48002,
                "dungeonId": 150, "groupId": 248002001, "affixIds": []}]"#;

        let rows: Vec<RoleCombatRoundRow> = serde_json::from_str(json).unwrap();

        let keys: Vec<_> = rows.iter().map(Row::key).collect();
        assert_eq!(keys, [(134, 4, 0), (134, 0, 1)]);
    }
}
