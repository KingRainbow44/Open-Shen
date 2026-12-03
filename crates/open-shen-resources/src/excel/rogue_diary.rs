//! The rogue diary's dungeon, round, room, card and coin tables, and official's navigation.

use open_shen_types::SceneId;
use serde::Deserialize;

use crate::error::PackError;
use crate::excel::roguelike::RogueDiaryStageRow;
use crate::pack::PackDir;
use crate::table::{Row, Table};

const DUNGEON_EXCEL: &str = "ExcelBinOutput/RogueDiaryDungeonExcelConfigData.json";
const ROUND_ROOM_EXCEL: &str = "ExcelBinOutput/RogueDiaryRoundRoomExcelConfigData.json";
const ROOM_EXCEL: &str = "ExcelBinOutput/RogueDiaryRoomExcelConfigData.json";
const CARD_WEIGHT_EXCEL: &str = "ExcelBinOutput/RogueDiaryCardWeightExcelConfigData.json";
const RESOURCE_EXCEL: &str = "ExcelBinOutput/RogueDiaryResourceExcelConfigData.json";
const BUFF_EXCEL: &str = "ExcelBinOutput/RogueDiaryBuffDataExcelConfigData.json";
const PREVIEW_EXCEL: &str = "ExcelBinOutput/RogueDiaryPreviewExcelConfigData.json";
const CARD_POOL_OVERLAY: &str = "Server/RogueDiaryCardPool.json";

/// `RogueDiaryDungeonExcelConfigData`: the groups a dungeon's rooms walk, and its rounds.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RogueDiaryDungeonRow {
    pub dungeon_id: u32,
    pub group_list: Vec<u32>,
    pub round_list: Vec<RogueDiaryRoundConfig>,
}

impl Row for RogueDiaryDungeonRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.dungeon_id
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RogueDiaryRoundConfig {
    pub room_count: u32,
    pub hp_correction: u32,
    /// `RogueDiaryRoundRoomExcelConfigData` ids, one picked per round.
    pub round_room_config_list: Vec<u32>,
}

/// `RogueDiaryRoundRoomExcelConfigData`; keys named from official 3.4's `RogueDiaryRoundData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct RogueDiaryRoundRoomRow {
    pub id: u32,
    #[serde(rename = "MGAPGMFEDEO")]
    pub hard_room_count: u32,
    #[serde(rename = "CECKCOGFKKI")]
    pub rooms: Vec<RogueDiaryRoomPools>,
}

impl Row for RogueDiaryRoundRoomRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// One room of a round: `RogueDiaryRoomExcelConfigData` ids it may draw.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct RogueDiaryRoomPools {
    #[serde(rename = "FLKNKLONLNO")]
    pub normal_room_config_list: Vec<u32>,
    /// Empty for a room that is never hard-capable.
    #[serde(rename = "FNMJEGAOOBA")]
    pub hard_room_config_list: Vec<u32>,
}

/// `RogueDiaryRoomExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RogueDiaryRoomRow {
    pub id: u32,
    /// Also the id of the room's main world scene monster pool.
    pub normal_tide_id: u32,
    /// 0 for a room whose hard fight keeps its normal tide.
    pub hard_tide_id: u32,
    pub challenge_id: u32,
    pub coin_reward_normal: u32,
    pub coin_reward_hard: u32,
    pub is_boss: bool,
}

impl Row for RogueDiaryRoomRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `RogueDiaryCardWeightExcelConfigData`; keys from official 3.4's `RogueDiaryCardWeightData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct RogueDiaryCardWeightRow {
    pub id: u32,
    #[serde(rename = "ILKHEKIIBOB")]
    pub sr_count: u32,
    pub weight: u32,
    #[serde(rename = "JNFMNDBBKEA")]
    pub retry_weight: u32,
}

impl Row for RogueDiaryCardWeightRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// Official `RogueDiaryResourceType`: what a resource row's coins pay for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum RogueDiaryResourceType {
    #[serde(rename = "ROGUE_DIARY_USE_REROLL")]
    UseReroll,
    #[serde(rename = "ROGUE_DIARY_GET_BUYCARD")]
    GetBuycard,
    #[serde(rename = "ROGUE_DIARY_GET_REVIVE")]
    GetRevive,
    #[default]
    #[serde(other)]
    None,
}

/// `RogueDiaryResourceExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct RogueDiaryResourceRow {
    pub id: u32,
    #[serde(rename = "type")]
    pub resource_type: RogueDiaryResourceType,
    pub value: u32,
}

impl Row for RogueDiaryResourceRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// Official `RogueDiaryBuffType` as a card pool row numbers it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(from = "u32")]
pub enum RogueDiaryBuffType {
    R,
    Sr,
    #[default]
    None,
}

impl From<u32> for RogueDiaryBuffType {
    fn from(code: u32) -> Self {
        match code {
            1 => Self::R,
            2 => Self::Sr,
            _ => Self::None,
        }
    }
}

/// `Server/RogueDiaryCardPool.json`: official 3.4's server-only `RogueDiaryCardDepotExcelConfig`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RogueDiaryCardPoolRow {
    pub id: u32,
    /// A stage row's `cardDepotId`.
    pub depot_id: u32,
    /// The card id, a `RogueDiaryBuffDataExcelConfigData` id.
    pub buff_id: u32,
    pub buff_type: RogueDiaryBuffType,
    pub weight: u32,
}

impl Row for RogueDiaryCardPoolRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// Official `RogueDiaryBuffEffectType`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum RogueDiaryBuffEffectType {
    #[serde(rename = "ROGUE_DIARY_BUFF_EFFECT_ABILITY")]
    Ability,
    #[default]
    #[serde(other)]
    None,
}

/// `RogueDiaryBuffDataExcelConfigData`: a card's effect.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RogueDiaryBuffRow {
    pub id: u32,
    pub effect_type: RogueDiaryBuffEffectType,
    /// Server-only (079 "Rogue diary card abilities"); empty until the pack seeds it.
    pub ability_group: String,
}

impl Row for RogueDiaryBuffRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `RogueDiaryPreviewExcelConfigData`: the scenes an activity's dungeon is entered from.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RogueDiaryPreviewRow {
    pub activity_id: u32,
    pub world_scene_id: SceneId,
    pub room_scene_id: SceneId,
}

impl Row for RogueDiaryPreviewRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.activity_id
    }
}

#[derive(Debug, Default)]
pub struct RogueDiaryTables {
    pub dungeons: Table<RogueDiaryDungeonRow>,
    pub round_rooms: Table<RogueDiaryRoundRoomRow>,
    pub rooms: Table<RogueDiaryRoomRow>,
    pub card_weights: Table<RogueDiaryCardWeightRow>,
    pub resources: Table<RogueDiaryResourceRow>,
    /// Empty when the pack has no `Server/RogueDiaryCardPool.json`.
    pub card_pool: Table<RogueDiaryCardPoolRow>,
    pub buffs: Table<RogueDiaryBuffRow>,
    pub previews: Table<RogueDiaryPreviewRow>,
}

impl RogueDiaryTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            dungeons: super::activity::table(pack, DUNGEON_EXCEL, errors),
            round_rooms: super::activity::table(pack, ROUND_ROOM_EXCEL, errors),
            rooms: super::activity::table(pack, ROOM_EXCEL, errors),
            card_weights: super::activity::table(pack, CARD_WEIGHT_EXCEL, errors),
            resources: super::activity::table(pack, RESOURCE_EXCEL, errors),
            card_pool: super::activity::table(pack, CARD_POOL_OVERLAY, errors),
            buffs: super::activity::table(pack, BUFF_EXCEL, errors),
            previews: super::activity::table(pack, PREVIEW_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 8] {
        [
            self.dungeons.len(),
            self.round_rooms.len(),
            self.rooms.len(),
            self.card_weights.len(),
            self.resources.len(),
            self.card_pool.len(),
            self.buffs.len(),
            self.previews.len(),
        ]
    }

    /// Official `getRogueDungeonNextRoundAndRoom`: rounds and rooms count from 1, (0, 0) is before.
    pub fn next_round_and_room(
        &self,
        dungeon_id: u32,
        round: u32,
        room: u32,
    ) -> Option<(u32, u32)> {
        let dungeon = self.dungeons.get(dungeon_id)?;
        if (round, room) == (0, 0) {
            return Some((1, 1));
        }

        let room_count = round_room_count(dungeon, round)?;
        if room < 1 || room > room_count {
            return None;
        }
        if room < room_count {
            return Some((round, room + 1));
        }
        let is_last_round = round_count(dungeon) == round;

        (!is_last_round).then_some((round + 1, 1))
    }

    /// Official `isRogueDungeonFinalRoom`: the last room of the dungeon's last round.
    pub fn is_dungeon_final_room(&self, dungeon_id: u32, round: u32, room: u32) -> bool {
        let Some(dungeon) = self.dungeons.get(dungeon_id) else {
            return false;
        };

        round_count(dungeon) == round && round_room_count(dungeon, round) == Some(room)
    }

    /// Official `isRogueDungeonRoundFinalRoom`: the last room of a valid round.
    pub fn is_round_final_room(&self, dungeon_id: u32, round: u32, room: u32) -> bool {
        let dungeon = self.dungeons.get(dungeon_id);
        dungeon.and_then(|dungeon| round_room_count(dungeon, round)) == Some(room)
    }

    /// Official `getRogueDungeonHpCorrection`: 0 for a round outside the dungeon's rounds.
    pub fn hp_correction(&self, dungeon_id: u32, round: u32) -> u32 {
        let Some(dungeon) = self.dungeons.get(dungeon_id) else {
            return 0;
        };
        if round == 0 || round > round_count(dungeon) {
            return 0;
        }

        let index = usize::try_from(round - 1).unwrap_or(usize::MAX);
        dungeon
            .round_list
            .get(index)
            .map_or(0, |config| config.hp_correction)
    }

    /// Official `getStageDungeonPreRoundCount`: the rounds of the difficulty's earlier dungeons.
    pub fn pre_round_count(
        &self,
        stage: &RogueDiaryStageRow,
        difficulty: u32,
        dungeon: u32,
    ) -> u32 {
        let dungeons = stage.dungeons(difficulty);
        let Some(at) = dungeons.iter().position(|&id| id == dungeon) else {
            return 0;
        };
        let earlier = dungeons[..at]
            .iter()
            .filter_map(|&id| self.dungeons.get(id));

        earlier.map(round_count).sum()
    }

    /// Official `getRandSrCardWeightMap` and its R twin: a depot's cards of a type, held ones out.
    pub fn depot_cards(
        &self,
        depot_id: u32,
        buff_type: RogueDiaryBuffType,
        held: &[u32],
    ) -> Vec<(u32, u32)> {
        let rows = self.card_pool.iter();
        let offered = rows.filter(|row| row.depot_id == depot_id && row.buff_type == buff_type);
        let mut cards: Vec<(u32, u32)> = offered
            .filter(|row| !held.contains(&row.buff_id))
            .map(|row| (row.buff_id, row.weight))
            .collect();
        cards.sort_unstable();

        cards
    }

    /// Official `card_rand_weight_map`: each SR count with its weight, weightless rows out.
    pub fn sr_count_weights(&self) -> Vec<(u32, u32)> {
        let weighted = self.card_weights.iter().filter(|row| row.weight > 0);
        weighted.map(|row| (row.sr_count, row.weight)).collect()
    }

    /// Official `getRogueDairyResourceCost`, 0 without a row.
    pub fn resource_cost(&self, resource_type: RogueDiaryResourceType) -> u32 {
        let mut rows = self.resources.iter();
        let row = rows.find(|row| row.resource_type == resource_type);
        row.map_or(0, |row| row.value)
    }
}

/// Official `dungeon_round_count_map`: stage 4's dungeons end on an empty round that isn't one.
fn round_count(dungeon: &RogueDiaryDungeonRow) -> u32 {
    let rounds = dungeon.round_list.iter();
    let with_rooms = rounds.take_while(|config| config.room_count > 0).count();
    u32::try_from(with_rooms).unwrap_or(u32::MAX)
}

/// A 1-based round's room count, none for a round the dungeon lacks.
fn round_room_count(dungeon: &RogueDiaryDungeonRow, round: u32) -> Option<u32> {
    if round > round_count(dungeon) {
        return None;
    }
    let index = usize::try_from(round.checked_sub(1)?).ok()?;
    dungeon
        .round_list
        .get(index)
        .map(|config| config.room_count)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows<R: Row + for<'de> Deserialize<'de>>(json: &str) -> Table<R> {
        Table::from_rows("test", serde_json::from_str(json).unwrap()).unwrap()
    }

    fn tables() -> RogueDiaryTables {
        RogueDiaryTables {
            dungeons: rows(
                r#"[{"dungeonId": 7607, "groupList": [246207001, 246207002], "roundList": [
                    {"hpCorrection": 10, "roomCount": 3, "roundRoomConfigList": [1001]},
                    {"hpCorrection": 20, "roomCount": 2, "roundRoomConfigList": [1002, 1003]},
                    {"roundRoomConfigList": []}]},
                    {"dungeonId": 7608, "groupList": [246208001], "roundList": [
                    {"roomCount": 1, "roundRoomConfigList": [1004]}]}]"#,
            ),
            ..RogueDiaryTables::default()
        }
    }

    #[test]
    fn a_round_room_and_a_card_weight_read_their_7_2_keys_as_official_3_4_names_them() {
        let round_rooms: Table<RogueDiaryRoundRoomRow> = rows(
            r#"[{"CECKCOGFKKI": [{"FLKNKLONLNO": [33002, 33003], "FNMJEGAOOBA": [33001]},
                {"FLKNKLONLNO": [33012], "FNMJEGAOOBA": []}], "MGAPGMFEDEO": 1, "id": 1001}]"#,
        );
        let tables = RogueDiaryTables {
            card_weights: rows(
                r#"[{"ILKHEKIIBOB": 1, "JNFMNDBBKEA": 30, "id": 1, "weight": 40},
                    {"ILKHEKIIBOB": 4, "JNFMNDBBKEA": 10, "id": 4}]"#,
            ),
            ..RogueDiaryTables::default()
        };

        let round = round_rooms.get(1001).unwrap();
        assert_eq!(round.hard_room_count, 1);
        assert_eq!(round.rooms[0].normal_room_config_list, [33002, 33003]);
        assert_eq!(round.rooms[0].hard_room_config_list, [33001]);
        assert!(round.rooms[1].hard_room_config_list.is_empty());
        assert_eq!(tables.card_weights.get(4).unwrap().retry_weight, 10);
        assert_eq!(tables.sr_count_weights(), [(1, 40)]);
    }

    #[test]
    fn rounds_and_rooms_step_from_before_the_first_to_the_dungeons_last_room() {
        let tables = tables();

        assert_eq!(tables.next_round_and_room(7607, 0, 0), Some((1, 1)));
        assert_eq!(tables.next_round_and_room(7607, 1, 2), Some((1, 3)));
        assert_eq!(tables.next_round_and_room(7607, 1, 3), Some((2, 1)));
        assert_eq!(tables.next_round_and_room(7607, 2, 2), None);
        assert_eq!(tables.next_round_and_room(7607, 3, 1), None);
        assert_eq!(tables.next_round_and_room(9999, 0, 0), None);
        assert!(tables.is_round_final_room(7607, 1, 3));
        assert!(!tables.is_round_final_room(7607, 1, 2));
        assert!(!tables.is_dungeon_final_room(7607, 1, 3));
        assert!(tables.is_dungeon_final_room(7607, 2, 2));
        assert!(!tables.is_dungeon_final_room(7607, 0, 0));
    }

    #[test]
    fn a_trailing_round_without_rooms_is_not_one_of_the_dungeons_rounds() {
        let tables = tables();
        let stage = RogueDiaryStageRow {
            id: 4,
            normal_dungeon_id_list: vec![7607, 7608],
            ..RogueDiaryStageRow::default()
        };

        assert!(tables.is_dungeon_final_room(7607, 2, 2));
        assert_eq!(tables.next_round_and_room(7607, 2, 2), None);
        assert!(!tables.is_round_final_room(7607, 3, 0));
        assert_eq!(tables.pre_round_count(&stage, 1, 7608), 2);
    }

    #[test]
    fn the_round_correction_sums_the_difficultys_earlier_dungeons() {
        let tables = tables();
        let stage = RogueDiaryStageRow {
            id: 4,
            normal_dungeon_id_list: vec![7607, 7608],
            hard_dungeon_id_list: vec![7608],
            ..RogueDiaryStageRow::default()
        };

        assert_eq!(tables.pre_round_count(&stage, 1, 7607), 0);
        assert_eq!(tables.pre_round_count(&stage, 1, 7608), 2);
        assert_eq!(tables.pre_round_count(&stage, 2, 7608), 0);
        assert_eq!(tables.pre_round_count(&stage, 3, 7608), 0);
    }

    #[test]
    fn the_hp_correction_is_a_round_of_the_dungeons_rounds_or_0() {
        let tables = tables();

        assert_eq!(tables.hp_correction(7607, 1), 10);
        assert_eq!(tables.hp_correction(7607, 2), 20);
        assert_eq!(tables.hp_correction(7607, 0), 0);
        assert_eq!(tables.hp_correction(7607, 3), 0);
        assert_eq!(tables.hp_correction(9999, 1), 0);
    }

    #[test]
    fn rooms_buffs_and_previews_read_their_tides_abilities_and_scenes() {
        let rooms: Table<RogueDiaryRoomRow> = rows(
            r#"[{"challengeId": 111198, "coinRewardHard": 200, "coinRewardNormal": 50,
                "id": 33001, "normalTideId": 33001},
                {"hardTideId": 33102, "id": 33002, "isBoss": true, "normalTideId": 33002}]"#,
        );
        let buffs: Table<RogueDiaryBuffRow> = rows(
            r#"[{"abilityGroup": "ActivityAbility_RogueV2_ExtraAttack",
                "effectType": "ROGUE_DIARY_BUFF_EFFECT_ABILITY", "id": 2,
                "type": "ROGUE_DIARY_BUFF_SR"},
                {"id": 28, "type": "ROGUE_DIARY_BUFF_R"}]"#,
        );
        let previews: Table<RogueDiaryPreviewRow> = rows(
            r#"[{"activityId": 2013, "dungeonEntryId": 18, "roomSceneId": 20130,
                "worldSceneId": 6}]"#,
        );

        let room = rooms.get(33001).unwrap();
        assert_eq!((room.normal_tide_id, room.hard_tide_id), (33001, 0));
        assert_eq!(room.challenge_id, 111198);
        assert_eq!(rooms.get(33002).unwrap().hard_tide_id, 33102);
        let buff = buffs.get(2).unwrap();
        assert_eq!(buff.effect_type, RogueDiaryBuffEffectType::Ability);
        assert_eq!(buff.ability_group, "ActivityAbility_RogueV2_ExtraAttack");
        let bare = buffs.get(28).unwrap();
        assert_eq!(bare.effect_type, RogueDiaryBuffEffectType::None);
        assert!(bare.ability_group.is_empty());
        let preview = previews.get(2013).unwrap();
        assert_eq!(preview.world_scene_id, SceneId(6));
        assert_eq!(preview.room_scene_id, SceneId(20130));
    }

    #[test]
    fn a_depot_lists_its_cards_of_one_type_without_the_held_ones() {
        let tables = RogueDiaryTables {
            card_pool: rows(
                r#"[{"id": 1, "depotId": 601, "buffId": 1, "buffType": 2, "weight": 10},
                    {"id": 2, "depotId": 601, "buffId": 7, "buffType": 1, "weight": 10},
                    {"id": 3, "depotId": 601, "buffId": 2, "buffType": 2, "weight": 20},
                    {"id": 4, "depotId": 602, "buffId": 3, "buffType": 2, "weight": 10}]"#,
            ),
            resources: rows(r#"[{"id": 2, "type": "ROGUE_DIARY_GET_BUYCARD", "value": 200}]"#),
            ..RogueDiaryTables::default()
        };

        let sr = RogueDiaryBuffType::Sr;
        assert_eq!(tables.depot_cards(601, sr, &[]), [(1, 10), (2, 20)]);
        assert_eq!(tables.depot_cards(601, sr, &[1]), [(2, 20)]);
        assert_eq!(
            tables.depot_cards(601, RogueDiaryBuffType::R, &[]),
            [(7, 10)]
        );
        assert!(tables.depot_cards(603, sr, &[]).is_empty());
        assert_eq!(
            tables.resource_cost(RogueDiaryResourceType::GetBuycard),
            200
        );
        assert_eq!(tables.resource_cost(RogueDiaryResourceType::GetRevive), 0);
    }
}
