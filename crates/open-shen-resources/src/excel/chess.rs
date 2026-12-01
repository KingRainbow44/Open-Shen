//! The chess activity tables behind its map unlocks, levels, content close day and cards.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::error::PackError;
use crate::pack::PackDir;
use crate::table::{Row, Table};

const MAP_EXCEL: &str = "ExcelBinOutput/ActivityChessMapExcelConfigData.json";
const LEVEL_EXCEL: &str = "ExcelBinOutput/ActivityChessLevelExcelConfigData.json";
const SCHEDULE_EXCEL: &str = "ExcelBinOutput/ActivityChessScheduleExcelConfigData.json";
const PREVIEW_EXCEL: &str = "ExcelBinOutput/ActivityChessPreviewExcelConfigData.json";
const CARD_EXCEL: &str = "ExcelBinOutput/ActivityChessCardExcelConfigData.json";
const GEAR_EXCEL: &str = "ExcelBinOutput/ActivityChessGearExcelConfigData.json";

/// `ActivityChessMapExcelConfigData`; the id columns keep their upper case `ID`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChessMapRow {
    #[serde(rename = "chessMapID")]
    pub chess_map_id: u32,
    #[serde(rename = "dungeonID")]
    pub dungeon_id: u32,
    /// From 1, the schedule day the map opens on.
    pub unlock_day: u32,
    pub is_teach_map: bool,
    #[serde(rename = "prevMapID")]
    pub prev_map_id: u32,
    /// The return point, in the scene left, that `EnterChessDungeonReq` hands the dungeon entry.
    pub entry_point_id: u32,
    /// Official `queryMaxTowerNumByDungeonId`: the most towers the map's foundations hold.
    pub build_gear_limit: u32,
}

impl Row for ChessMapRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.chess_map_id
    }
}

/// `ActivityChessGearExcelConfigData`: a tower a chess foundation builds.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChessGearRow {
    #[serde(rename = "gearID")]
    pub gear_id: u32,
    pub gadget_id: u32,
    pub build_cost: u32,
    pub demolition_refund: u32,
    /// The dungeons that refuse the tower, official `isTowerBannedInDungeon`.
    pub ban_dungeon_list: Vec<u32>,
    pub is_enable_rotate: bool,
    /// 0 for no limit.
    pub build_limit: u32,
    pub init_level: u32,
}

impl Row for ChessGearRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.gear_id
    }
}

/// `ActivityChessLevelExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChessLevelRow {
    pub level: u32,
    pub exp_to_next: u32,
    /// The building points each player of a chess play starts with.
    pub initial_build: u32,
    /// The monsters a chess play lets escape, official `max_escapable_monsters_`.
    #[serde(rename = "homeHP")]
    pub home_hp: u32,
    /// The cards each offer of a player at this level holds.
    pub card_count: u32,
    /// The building points a refresh costs once the free refreshes are spent.
    pub card_cost: u32,
    /// The weights of the normal, good and perfect qualities; official refuses any other length.
    pub fortune_list: Vec<u32>,
    pub free_card_count: u32,
}

impl Row for ChessLevelRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.level
    }
}

/// `ActivityChessScheduleExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChessScheduleRow {
    pub day: u32,
    pub exp_up_limit: u32,
}

impl Row for ChessScheduleRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.day
    }
}

/// `ActivityChessPreviewExcelConfigData`, keyed by activity.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChessPreviewRow {
    #[serde(rename = "activityID")]
    pub activity_id: u32,
    /// Seconds a player who leaves a running chess play waits before matching one again.
    pub punish_time: u32,
}

impl Row for ChessPreviewRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.activity_id
    }
}

/// `ChessCardType`, numbered as the client's enum; a row without one is a curse.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
pub enum ChessCardType {
    #[default]
    #[serde(rename = "CHESS_CARD_CURSE")]
    Curse,
    #[serde(rename = "CHESS_CARD_MECHANISM")]
    Mechanism,
    #[serde(rename = "CHESS_CARD_CHALLENGE")]
    Challenge,
    #[serde(rename = "CHESS_CARD_STRENGTHEN")]
    Strengthen,
}

impl ChessCardType {
    /// The number a card effect's param names the type by.
    pub fn from_code(code: i32) -> Option<Self> {
        match code {
            0 => Some(Self::Curse),
            1 => Some(Self::Mechanism),
            2 => Some(Self::Challenge),
            3 => Some(Self::Strengthen),
            _ => None,
        }
    }
}

/// `ChessCardQualityType`, numbered as the client's enum, which spells two of them wrong.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
pub enum ChessCardQuality {
    #[default]
    #[serde(rename = "CARD_QUALITY_NORAML")]
    Normal,
    #[serde(rename = "CARD_QUALITY_GOOD")]
    Good,
    #[serde(rename = "CARD_QUALITY_PERCECT")]
    Perfect,
}

impl ChessCardQuality {
    pub const ALL: [Self; 3] = [Self::Normal, Self::Good, Self::Perfect];

    pub fn from_code(code: i32) -> Option<Self> {
        match code {
            0 => Some(Self::Normal),
            1 => Some(Self::Good),
            2 => Some(Self::Perfect),
            _ => None,
        }
    }
}

/// `ChessCardTag`, numbered as the client's enum; a play's Lua bans cards by these numbers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum ChessCardTag {
    #[default]
    #[serde(rename = "CARD_TAG_NONE")]
    None = 0,
    #[serde(rename = "CARD_TAG_WATER")]
    Water = 1,
    #[serde(rename = "CARD_TAG_FIRE")]
    Fire = 2,
    #[serde(rename = "CARD_TAG_ICE")]
    Ice = 3,
    #[serde(rename = "CARD_TAG_WIND")]
    Wind = 4,
    #[serde(rename = "CARD_TAG_ELECTRIC")]
    Electric = 5,
    #[serde(rename = "CARD_TAG_PHYSICS")]
    Physics = 6,
    #[serde(rename = "CARD_TAG_HELP")]
    Help = 7,
    #[serde(rename = "CARD_TAG_OTHER")]
    Other = 8,
}

impl ChessCardTag {
    pub const fn code(self) -> u32 {
        self as u32
    }
}

/// `ChessCardEffectType`; the kinds official never built for chess read as `Unbuilt`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum ChessCardEffectType {
    #[default]
    #[serde(rename = "CHESS_CARD_EFFECT_DEFAULT")]
    None,
    #[serde(rename = "CHESS_CARD_EFFECT_SET_SGV")]
    SetSgv,
    #[serde(rename = "CHESS_CARD_EFFECT_SET_HOME_HP")]
    SetHomeHp,
    #[serde(rename = "CHESS_CARD_EFFECT_MOD_KILL_POINTS")]
    ModKillPoints,
    #[serde(rename = "CHESS_CARD_EFFECT_KILL_GEARS")]
    KillGears,
    #[serde(rename = "CHESS_CARD_EFFECT_GRANT_POINTS")]
    GrantPoints,
    #[serde(rename = "CHESS_CARD_EFFECT_RANDOM_REMOVE")]
    RandomRemove,
    #[serde(rename = "CHESS_CARD_EFFECT_POINTS_ON_ROUND_END")]
    PointsOnRoundEnd,
    #[serde(rename = "CHESS_CARD_EFFECT_SGV_PICK_CARD_LTE")]
    SgvPickCardLte,
    #[serde(rename = "CHESS_CARD_EFFECT_MOD_CARD_COST")]
    ModCardCost,
    #[serde(rename = "CHESS_CARD_EFFECT_CARDS_TYPE_COUNT_NO_COST")]
    CardsTypeCountNoCost,
    #[serde(rename = "CHESS_CARD_EFFECT_MOD_CANDIDATE_CARDS")]
    ModCandidateCards,
    #[serde(rename = "CHESS_CARD_EFFECT_MOD_QUALITY_PROB")]
    ModQualityProb,
    #[serde(rename = "CHESS_CARD_EFFECT_FREE_CARD_REFRESH")]
    FreeCardRefresh,
    #[serde(rename = "CHESS_CARD_EFFECT_MOD_REFRESH_COST")]
    ModRefreshCost,
    #[serde(rename = "CHESS_CARD_EFFECT_CARDS_COUNT_STACK_SGV")]
    CardsCountStackSgv,
    #[serde(rename = "CHESS_CARD_EFFECT_POINTS_STACK_SGV")]
    PointsStackSgv,
    #[serde(rename = "CHESS_CARD_EFFECT_CARD_TYPE_STACK_SGV")]
    CardTypeStackSgv,
    #[serde(rename = "CHESS_CARD_EFFECT_CARD_TYPE_FORCE_CURSE")]
    CardTypeForceCurse,
    #[serde(other)]
    Unbuilt,
}

/// `ChessCardTargetType`: `Gadgets` names its gadget ids, anything else every tower.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum ChessCardTarget {
    #[default]
    #[serde(rename = "CHESS_CARD_TARGET_DEFAULT")]
    Default,
    #[serde(rename = "CHESS_CARD_TARGET_ALL")]
    All,
    #[serde(rename = "CHESS_CARD_TARGET_GADGETS")]
    Gadgets,
}

/// One `ChessCardEffect`: `{}` is no effect, and its rounds count from the pick's round.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChessCardEffectRow {
    pub effect_type: ChessCardEffectType,
    pub effect_param1: i32,
    pub effect_param2: i32,
    pub effect_param3: i32,
    pub effect_str_param: String,
    pub target_type: ChessCardTarget,
    pub target_param_list: Vec<u32>,
    pub begin_round: u32,
    /// 0 lasts the whole play.
    pub active_rounds: u32,
}

/// `ActivityChessCardExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChessCardRow {
    pub id: u32,
    pub card_type: ChessCardType,
    pub card_quality_type: ChessCardQuality,
    pub cost_points: u32,
    /// The weight a curse card is drawn with when a pick attaches one.
    pub curse_weight: u32,
    pub need_chess_level: u32,
    /// The copies of the card each pool of its levels holds.
    pub card_count: u32,
    pub is_can_attach_curse: bool,
    /// A picked card leaves the pools for the rest of the play; any other goes back.
    pub is_remove_on_pick: bool,
    pub is_show_on_pick: bool,
    pub tag: ChessCardTag,
    pub effect: ChessCardEffectRow,
    pub extra_effect_list: Vec<ChessCardEffectRow>,
}

impl Row for ChessCardRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Debug, Default)]
pub struct ChessTables {
    pub maps: Table<ChessMapRow>,
    pub levels: Table<ChessLevelRow>,
    pub schedules: Table<ChessScheduleRow>,
    pub previews: Table<ChessPreviewRow>,
    pub cards: Table<ChessCardRow>,
    pub gears: Table<ChessGearRow>,
}

impl ChessTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            maps: super::activity::table(pack, MAP_EXCEL, errors),
            levels: super::activity::table(pack, LEVEL_EXCEL, errors),
            schedules: super::activity::table(pack, SCHEDULE_EXCEL, errors),
            previews: super::activity::table(pack, PREVIEW_EXCEL, errors),
            cards: super::activity::table(pack, CARD_EXCEL, errors),
            gears: super::activity::table(pack, GEAR_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 6] {
        [
            self.maps.len(),
            self.levels.len(),
            self.schedules.len(),
            self.previews.len(),
            self.cards.len(),
            self.gears.len(),
        ]
    }

    /// Official `getMapConfigByDungeonId`.
    pub fn map_of_dungeon(&self, dungeon_id: u32) -> Option<&ChessMapRow> {
        self.maps.iter().find(|row| row.dungeon_id == dungeon_id)
    }

    /// Official `getMaxChessLevel`, 0 without rows.
    pub fn max_level(&self) -> u32 {
        self.levels.iter().map(|row| row.level).max().unwrap_or(0)
    }

    /// Official `getMaxDayIndex`, 0 without rows.
    pub fn max_day(&self) -> u32 {
        self.schedules.iter().map(|row| row.day).max().unwrap_or(0)
    }

    /// Official `getNormalCardPoolMapByChessLevel`: each non-curse card's copies by quality.
    pub fn card_pools(&self, level: u32) -> BTreeMap<ChessCardQuality, Vec<u32>> {
        let mut pools: BTreeMap<ChessCardQuality, Vec<u32>> = BTreeMap::new();
        let drawn = self.cards.iter().filter(|card| {
            card.card_type != ChessCardType::Curse && card.need_chess_level <= level
        });

        for card in drawn {
            let pool = pools.entry(card.card_quality_type).or_default();
            let copies = usize::try_from(card.card_count).unwrap_or(usize::MAX);
            pool.extend(std::iter::repeat_n(card.id, copies));
        }

        pools
    }

    /// Official `getCurseCardWeightMapByChessLevel`: each curse card's weight.
    pub fn curse_weights(&self, level: u32) -> BTreeMap<u32, u32> {
        self.cards
            .iter()
            .filter(|card| card.card_type == ChessCardType::Curse && card.need_chess_level <= level)
            .map(|card| (card.id, card.curse_weight))
            .collect()
    }

    /// Official `getQualityWeightMapByChessLevel`; `None` without three fortunes.
    pub fn quality_weights(&self, level: u32) -> Option<BTreeMap<ChessCardQuality, u32>> {
        let fortunes = &self.levels.get(level)?.fortune_list;
        if fortunes.len() != ChessCardQuality::ALL.len() {
            return None;
        }

        Some(
            ChessCardQuality::ALL
                .into_iter()
                .zip(fortunes.iter().copied())
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tables() -> ChessTables {
        let map = |chess_map_id, dungeon_id| ChessMapRow {
            chess_map_id,
            dungeon_id,
            ..ChessMapRow::default()
        };
        let maps = vec![map(9999, 7400), map(1, 7401), map(2, 7402)];
        let levels = [3, 10, 1].map(|level| ChessLevelRow {
            level,
            ..ChessLevelRow::default()
        });
        let schedules = [14, 1, 7].map(|day| ChessScheduleRow {
            day,
            ..ChessScheduleRow::default()
        });
        ChessTables {
            maps: Table::from_rows(MAP_EXCEL, maps).unwrap(),
            levels: Table::from_rows(LEVEL_EXCEL, levels.to_vec()).unwrap(),
            schedules: Table::from_rows(SCHEDULE_EXCEL, schedules.to_vec()).unwrap(),
            previews: Table::default(),
            cards: Table::from_rows(CARD_EXCEL, cards()).unwrap(),
            gears: Table::default(),
        }
    }

    /// Card 1 from level 1 in twos, 2 a good one from level 3, 7 and 8 curses from 1 and 3.
    fn cards() -> Vec<ChessCardRow> {
        let card = |id, card_type, quality, need_chess_level, card_count| ChessCardRow {
            id,
            card_type,
            card_quality_type: quality,
            need_chess_level,
            card_count,
            curse_weight: id * 10,
            ..ChessCardRow::default()
        };
        vec![
            card(8, ChessCardType::Curse, ChessCardQuality::Normal, 3, 1),
            card(1, ChessCardType::Strengthen, ChessCardQuality::Normal, 1, 2),
            card(2, ChessCardType::Mechanism, ChessCardQuality::Good, 3, 1),
            card(7, ChessCardType::Curse, ChessCardQuality::Normal, 1, 1),
        ]
    }

    #[test]
    fn the_chess_rows_read_their_7_2_shapes() {
        let teach = r#"{"buildGearLimit": 14, "chessMapID": 9999, "dungeonID": 7400,
            "entrancePointIDList": [5], "entryPointId": 376, "exitPointIDList": [6],
            "isTeachMap": true, "show": true, "unlockDay": 1}"#;
        let later = r#"{"chessMapID": 2, "dungeonID": 7402, "prevMapID": 1, "unlockDay": 3}"#;
        let level = r#"{"KCBONHGLMJD": true, "cardCost": 50, "expToNext": 500, "homeHP": 20,
            "initialBuild": 3500, "level": 2}"#;
        let schedule = r#"{"day": 2, "expUpLimit": 2000, "openMapList": [1, 2, 3, 4, 5, 6]}"#;
        let preview = r#"{"activityID": 5037, "coinID": 129, "punishTime": 600,
            "seriesID": 10301, "teachDungeonID": 7400, "teachMapID": 9999}"#;

        let teach: ChessMapRow = serde_json::from_str(teach).unwrap();
        let later: ChessMapRow = serde_json::from_str(later).unwrap();
        let level: ChessLevelRow = serde_json::from_str(level).unwrap();
        let schedule: ChessScheduleRow = serde_json::from_str(schedule).unwrap();
        let preview: ChessPreviewRow = serde_json::from_str(preview).unwrap();

        let read = |map: &ChessMapRow| {
            (
                map.chess_map_id,
                map.dungeon_id,
                map.unlock_day,
                map.is_teach_map,
                map.prev_map_id,
                map.entry_point_id,
            )
        };
        assert_eq!(read(&teach), (9999, 7400, 1, true, 0, 376));
        assert_eq!(read(&later), (2, 7402, 3, false, 1, 0));
        let level = (
            level.level,
            level.exp_to_next,
            level.initial_build,
            level.home_hp,
        );
        assert_eq!(level, (2, 500, 3500, 20));
        assert_eq!((schedule.day, schedule.exp_up_limit), (2, 2000));
        assert_eq!((preview.activity_id, preview.punish_time), (5037, 600));
    }

    #[test]
    fn a_chess_gear_and_the_map_limit_read_their_7_2_shapes() {
        let gear = r#"{"attack": 10000, "banDungeonList": [7400], "buildCost": 250,
            "demolitionRefund": 200, "gadgetId": 70350305, "gearID": 11, "initLevel": 1,
            "isEnableRotate": true, "needChessLevel": 1}"#;
        let plain = r#"{"buildCost": 500, "gadgetId": 70350284, "gearID": 4}"#;
        let map = r#"{"buildGearLimit": 14, "chessMapID": 9999, "dungeonID": 7400}"#;

        let gear: ChessGearRow = serde_json::from_str(gear).unwrap();
        let plain: ChessGearRow = serde_json::from_str(plain).unwrap();
        let map: ChessMapRow = serde_json::from_str(map).unwrap();

        let costs = (
            gear.gear_id,
            gear.gadget_id,
            gear.build_cost,
            gear.demolition_refund,
        );
        assert_eq!(costs, (11, 70350305, 250, 200));
        assert_eq!(gear.ban_dungeon_list, [7400]);
        assert_eq!((gear.is_enable_rotate, gear.init_level), (true, 1));
        assert!(plain.ban_dungeon_list.is_empty() && !plain.is_enable_rotate);
        assert_eq!((plain.build_limit, map.build_gear_limit), (0, 14));
    }

    #[test]
    fn a_chess_card_reads_its_7_2_shape() {
        let strengthen = r#"{"cardCount": 3, "cardNumericalModificationMode": "CARD_NUMERICAL_BASE",
            "cardType": "CHESS_CARD_STRENGTHEN", "costPoints": 300, "curseWeight": 100,
            "effect": {"effectParam1": 1, "effectStrParam": "SGV_AttackDamageLevel",
            "effectType": "CHESS_CARD_EFFECT_SET_SGV", "targetParamList": [70350281],
            "targetType": "CHESS_CARD_TARGET_GADGETS"}, "extraEffectList": [{}], "id": 1,
            "isCanAttachCurse": true, "isShowOnPick": true, "needChessLevel": 1,
            "tag": "CARD_TAG_WATER"}"#;
        let mechanism = r#"{"cardCount": 1, "cardQualityType": "CARD_QUALITY_PERCECT",
            "cardType": "CHESS_CARD_MECHANISM", "effect": {"activeRounds": 1, "beginRound": 1,
            "effectParam1": -1000000, "effectType": "CHESS_CARD_EFFECT_MOD_KILL_POINTS"},
            "extraEffectList": [{"effectParam1": 3, "effectParam2": 1,
            "effectType": "CHESS_CARD_EFFECT_RANDOM_REMOVE"}], "id": 79,
            "isRemoveOnPick": true, "needChessLevel": 8, "tag": "CARD_TAG_OTHER"}"#;
        let curse = r#"{"cardCount": 1, "curseWeight": 100,
            "effect": {"effectParam1": 1, "effectType": "CHESS_CARD_EFFECT_KILL_GEARS"},
            "extraEffectList": [{}], "id": 95, "needChessLevel": 1}"#;

        let strengthen: ChessCardRow = serde_json::from_str(strengthen).unwrap();
        let mechanism: ChessCardRow = serde_json::from_str(mechanism).unwrap();
        let curse: ChessCardRow = serde_json::from_str(curse).unwrap();

        assert_eq!(strengthen.card_type, ChessCardType::Strengthen);
        assert_eq!(strengthen.card_quality_type, ChessCardQuality::Normal);
        assert_eq!((strengthen.cost_points, strengthen.card_count), (300, 3));
        assert_eq!(strengthen.tag.code(), 1);
        assert!(strengthen.is_can_attach_curse && !strengthen.is_remove_on_pick);
        assert_eq!(strengthen.effect.effect_type, ChessCardEffectType::SetSgv);
        assert_eq!(strengthen.effect.target_type, ChessCardTarget::Gadgets);
        assert_eq!(strengthen.effect.target_param_list, vec![70350281]);
        assert_eq!(
            strengthen.extra_effect_list[0].effect_type,
            ChessCardEffectType::None
        );
        assert_eq!(mechanism.card_quality_type, ChessCardQuality::Perfect);
        let main = &mechanism.effect;
        assert_eq!(
            (main.begin_round, main.active_rounds, main.effect_param1),
            (1, 1, -1000000)
        );
        let extra = &mechanism.extra_effect_list[0];
        assert_eq!(extra.effect_type, ChessCardEffectType::RandomRemove);
        assert_eq!((extra.effect_param1, extra.effect_param2), (3, 1));
        assert_eq!(
            (curse.card_type, curse.tag),
            (ChessCardType::Curse, ChessCardTag::None)
        );
        assert_eq!(curse.effect.effect_type, ChessCardEffectType::KillGears);
    }

    #[test]
    fn a_level_pools_its_cards_by_quality_and_weighs_its_curses_and_fortunes() {
        let mut tables = tables();
        let fortunes = r#"{"cardCost": 50, "cardCount": 3, "fortuneList": [88, 10, 2],
            "freeCardCount": 3, "level": 3}"#;
        let row: ChessLevelRow = serde_json::from_str(fortunes).unwrap();
        assert_eq!(
            (row.card_count, row.card_cost, row.free_card_count),
            (3, 50, 3)
        );
        tables.levels = Table::from_rows(LEVEL_EXCEL, vec![row]).unwrap();

        let low = tables.card_pools(1);
        let high = tables.card_pools(3);

        assert_eq!(
            low,
            BTreeMap::from([(ChessCardQuality::Normal, vec![1, 1])])
        );
        let good = high.get(&ChessCardQuality::Good);
        assert_eq!(good, Some(&vec![2]));
        assert_eq!(tables.curse_weights(1), BTreeMap::from([(7, 70)]));
        assert_eq!(tables.curse_weights(3), BTreeMap::from([(7, 70), (8, 80)]));
        let weights = BTreeMap::from([
            (ChessCardQuality::Normal, 88),
            (ChessCardQuality::Good, 10),
            (ChessCardQuality::Perfect, 2),
        ]);
        assert_eq!(tables.quality_weights(3), Some(weights));
        assert_eq!(tables.quality_weights(10), None);
    }

    #[test]
    fn a_chess_dungeon_finds_its_map_and_the_maxima_read() {
        let tables = tables();

        let map = |dungeon| tables.map_of_dungeon(dungeon).map(|row| row.chess_map_id);
        assert_eq!(map(7400), Some(9999));
        assert_eq!(map(7402), Some(2));
        assert_eq!(map(7403), None);
        assert_eq!((tables.max_level(), tables.max_day()), (10, 14));
        let empty = ChessTables::default();
        assert_eq!((empty.max_level(), empty.max_day()), (0, 0));
    }
}
