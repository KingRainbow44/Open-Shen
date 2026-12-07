//! Stygian Onslaught's server-only overlays: each boss's fight, the popular list, the claim drops.

use open_shen_types::{AvatarId, ConfigId, DungeonId, GroupId, ItemId, MonsterId, SceneId};
use serde::Deserialize;

use crate::table::Row;

/// One boss of a season and difficulty.
///
/// Server-only data.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LeyLineFightRow {
    pub schedule_id: u32,
    pub difficulty_id: u32,
    /// The season's `LeyLineLevelExcelConfigData` row of this difficulty.
    pub level_id: u32,
    /// The boss, a `LeyLineLevelConfigExcelConfigData` id.
    pub level_config_id: u32,
    pub scene_id: SceneId,
    /// Absent when the fight's dungeon was never seen.
    #[serde(default)]
    pub dungeon_id: Option<DungeonId>,
    pub monsters: Vec<LeyLineFightMonster>,
    pub challenges: Vec<LeyLineFightChallenge>,
    pub gallery_ids: Vec<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LeyLineFightMonster {
    /// The team that met it, 1 for the first.
    ///
    /// 0 on a row from before teams were told apart.
    #[serde(default)]
    pub round: u32,
    pub wave: u32,
    pub group_id: GroupId,
    pub config_id: ConfigId,
    pub monster_id: MonsterId,
    pub level: u32,
    pub affix_ids: Vec<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LeyLineFightChallenge {
    /// The team it was set for, as `LeyLineFightMonster::round`.
    #[serde(default)]
    pub round: u32,
    pub challenge_id: u32,
    pub group_id: GroupId,
    pub param_ids: Vec<u32>,
}

impl Row for LeyLineFightRow {
    type Key = (u32, u32, u32);

    fn key(&self) -> (u32, u32, u32) {
        (self.schedule_id, self.difficulty_id, self.level_config_id)
    }
}

/// A season's popular characters.
///
/// Server-only data.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LeyLinePopularAvatarRow {
    pub schedule_id: u32,
    pub avatar_ids: Vec<AvatarId>,
}

impl Row for LeyLinePopularAvatarRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.schedule_id
    }
}

/// What an artifact claim on one domain at one resin cost type grants.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LeyLineReliquaryDropRow {
    /// A `LeyLineReliquaryExcelConfigData` id.
    pub reliquary_id: u32,
    pub dungeon_id: DungeonId,
    /// The 7.2 resin cost type's wire value, as the claim request carries it.
    pub cost_type: u32,
    /// How many claims the items were counted over.
    pub claims: u32,
    pub items: Vec<LeyLineDropItem>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LeyLineDropItem {
    pub item_id: ItemId,
    pub count: u32,
    pub weight: u32,
}

impl Row for LeyLineReliquaryDropRow {
    type Key = (u32, u32);

    fn key(&self) -> (u32, u32) {
        (self.reliquary_id, self.cost_type)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fight_row_reads_its_dungeon_rounds_monsters_challenges_and_galleries() {
        let json = r#"{"scheduleId": 5269013, "difficultyId": 4, "levelId": 101304,
            "levelConfigId": 87, "sceneId": 30002, "dungeonId": 20000,
            "monsters": [{"round": 2, "wave": 1, "groupId": 230002001, "configId": 1001,
                "monsterId": 26090101, "level": 99, "affixIds": [1012]}],
            "challenges": [{"challengeId": 2010, "groupId": 230002001, "paramIds": [180]}],
            "galleryIds": [178001, 179001]}"#;

        let row: LeyLineFightRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.key(), (5_269_013, 4, 87));
        assert_eq!(row.dungeon_id, Some(DungeonId(20_000)));
        assert_eq!(row.monsters[0].monster_id, MonsterId(26_090_101));
        assert_eq!((row.monsters[0].round, row.challenges[0].round), (2, 0));
        assert_eq!(row.challenges[0].param_ids, [180]);
        assert_eq!(row.gallery_ids, [178_001, 179_001]);
    }

    #[test]
    fn a_fight_row_without_a_dungeon_reads_none() {
        let json = r#"{"scheduleId": 5269013, "difficultyId": 4, "levelId": 101304,
            "levelConfigId": 87, "sceneId": 30002, "monsters": [], "challenges": [],
            "galleryIds": []}"#;

        let row: LeyLineFightRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.dungeon_id, None);
    }

    #[test]
    fn a_fight_row_with_an_unknown_field_is_refused() {
        let typo = r#"{"scheduleId": 5269013, "difficultyId": 4, "levelId": 101304,
            "levelConfigId": 87, "sceneId": 30002, "monsters": [], "challenges": [],
            "galleryIds": [], "round": 1}"#;

        assert!(serde_json::from_str::<LeyLineFightRow>(typo).is_err());
    }

    #[test]
    fn a_popular_row_reads_its_season_and_avatars() {
        let json = r#"{"scheduleId": 5269013, "avatarIds": [10000089, 10000096]}"#;

        let row: LeyLinePopularAvatarRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.key(), 5_269_013);
        assert_eq!(row.avatar_ids, [AvatarId(10_000_089), AvatarId(10_000_096)]);
    }

    #[test]
    fn a_drop_row_is_keyed_by_domain_and_cost_type() {
        let json = r#"{"reliquaryId": 3, "dungeonId": 5205, "costType": 2, "claims": 12,
            "items": [{"itemId": 81653, "count": 1, "weight": 9}]}"#;

        let row: LeyLineReliquaryDropRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.key(), (3, 2));
        assert_eq!(row.items[0].item_id, ItemId(81_653));
        assert_eq!((row.items[0].count, row.items[0].weight), (1, 9));
    }

    #[test]
    fn a_drop_row_with_an_unknown_field_is_refused() {
        let typo = r#"{"reliquaryId": 3, "dungeonId": 5205, "costType": 2, "claims": 12,
            "items": [{"itemId": 81653, "count": 1, "weight": 9, "rank": 5}]}"#;

        assert!(serde_json::from_str::<LeyLineReliquaryDropRow>(typo).is_err());
    }
}
