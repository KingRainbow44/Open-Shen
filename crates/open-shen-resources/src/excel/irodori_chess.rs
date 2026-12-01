//! The Irodori chess tables behind its play: maps, levels and the tower gears.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::error::PackError;
use crate::pack::PackDir;
use crate::table::{Row, Table};

const MAP_EXCEL: &str = "ExcelBinOutput/IrodoriChessMapExcelConfigData.json";
const LEVEL_EXCEL: &str = "ExcelBinOutput/IrodoriChessLevelExcelConfigData.json";
const GEAR_EXCEL: &str = "ExcelBinOutput/IrodoriChessGearExcelConfigData.json";
const CARD_EXCEL: &str = "ExcelBinOutput/IrodoriChessCardExcelConfigData.json";

/// `IrodoriChessMapExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IrodoriChessMapRow {
    pub map_id: u32,
    pub dungeon_id: u32,
    pub init_building_points: u32,
    pub entrance_point_list: Vec<u32>,
    pub exit_point_list: Vec<u32>,
    /// The return point, in the scene left, of the dungeon entry.
    pub entry_point_id: u32,
    /// The cards a player may equip for the map.
    pub card_pool: Vec<u32>,
    /// The most `costPoints` the equipped cards may sum to.
    pub total_card_points: u32,
    /// By gear id, the most of that tower the map's foundations hold; a gear missing holds none.
    pub single_gear_limits: BTreeMap<u32, u32>,
    /// The most towers in all; 7.2 strips it, official 3.4's value comes with the next pack.
    pub all_gear_limits: Option<u32>,
}

impl Row for IrodoriChessMapRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.map_id
    }
}

/// `IrodoriChessLevelExcelConfigData`: each level plays a normal and a hard map.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IrodoriChessLevelRow {
    pub level_id: u32,
    pub normal_map_id: u32,
    pub hard_map_id: u32,
    /// The normal map's best score that opens the hard map.
    pub unlock_hard_score: u32,
    /// From 1, counted from the chess's own open day; 7.2 strips it.
    pub open_days: u32,
}

impl IrodoriChessLevelRow {
    /// `openDays`, else official 3.4's value: every level opens on the day of its id.
    pub fn open_day(&self) -> u32 {
        if self.open_days == 0 {
            self.level_id
        } else {
            self.open_days
        }
    }

    /// The level's normal or hard map id.
    pub fn map_id(&self, is_hard_map: bool) -> u32 {
        if is_hard_map {
            self.hard_map_id
        } else {
            self.normal_map_id
        }
    }
}

impl Row for IrodoriChessLevelRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.level_id
    }
}

/// `IrodoriChessGearExcelConfigData`; its gadgets are official's tower gadget set.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IrodoriChessGearRow {
    pub gear_id: u32,
    pub gadget_id: u32,
    pub init_level: u32,
    pub is_enable_rotate: bool,
    /// 7.2 strips both; official 3.4's values come with the next pack.
    pub build_cost: Option<u32>,
    pub demolition_refund: Option<u32>,
}

impl Row for IrodoriChessGearRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.gear_id
    }
}

/// `IrodoriChessCardEffectType`; only the kinds the towers read are named.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum IrodoriChessCardEffectType {
    #[default]
    #[serde(rename = "IRODORI_CHESS_CARD_EFFECT_DEFAULT")]
    None,
    #[serde(rename = "IRODORI_CHESS_CARD_EFFECT_ADD_TARGET_GEAR_NUM")]
    AddTargetGearNum,
    #[serde(rename = "IRODORI_CHESS_CARD_EFFECT_MOD_REFUND_BY_COST")]
    ModRefundByCost,
    #[serde(other)]
    Other,
}

/// `IrodoriChessCardTargetType`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum IrodoriChessCardTarget {
    #[default]
    #[serde(rename = "IRODORI_CHESS_CARD_TARGET_DEFAULT")]
    Default,
    #[serde(rename = "IRODORI_CHESS_CARD_TARGET_ALL")]
    All,
    #[serde(rename = "IRODORI_CHESS_CARD_TARGET_GADGETS")]
    Gadgets,
}

/// One `IrodoriChessCardEffect`; `{}` is no effect.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IrodoriChessCardEffectRow {
    pub effect_type: IrodoriChessCardEffectType,
    pub effect_param1: i32,
    pub target_type: IrodoriChessCardTarget,
    pub target_param_list: Vec<u32>,
}

/// `IrodoriChessCardExcelConfigData`, read for its cost and the effects on the towers.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IrodoriChessCardRow {
    #[serde(rename = "id")]
    pub card_id: u32,
    pub cost_points: u32,
    pub effect: IrodoriChessCardEffectRow,
    pub extra_effect_list: Vec<IrodoriChessCardEffectRow>,
}

impl Row for IrodoriChessCardRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.card_id
    }
}

#[derive(Debug, Default)]
pub struct IrodoriChessTables {
    pub maps: Table<IrodoriChessMapRow>,
    pub levels: Table<IrodoriChessLevelRow>,
    pub gears: Table<IrodoriChessGearRow>,
    pub cards: Table<IrodoriChessCardRow>,
}

impl IrodoriChessTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            maps: super::activity::table(pack, MAP_EXCEL, errors),
            levels: super::activity::table(pack, LEVEL_EXCEL, errors),
            gears: super::activity::table(pack, GEAR_EXCEL, errors),
            cards: super::activity::table(pack, CARD_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 4] {
        [
            self.maps.len(),
            self.levels.len(),
            self.gears.len(),
            self.cards.len(),
        ]
    }

    /// Official `findIrodoriChessMapConfigByLevelIdAndDifficulty`.
    pub fn map_of_level(&self, level_id: u32, is_hard_map: bool) -> Option<&IrodoriChessMapRow> {
        let level = self.levels.get(level_id)?;
        self.maps.get(level.map_id(is_hard_map))
    }

    /// Official `findIrodoriChessMapConfigByDungeonId`.
    pub fn map_of_dungeon(&self, dungeon_id: u32) -> Option<&IrodoriChessMapRow> {
        self.maps.iter().find(|row| row.dungeon_id == dungeon_id)
    }

    /// Official `isIrodoriTowerGadget`.
    pub fn is_tower_gadget(&self, gadget_id: u32) -> bool {
        self.gears.iter().any(|row| row.gadget_id == gadget_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_irodori_chess_rows_read_their_7_2_shapes() {
        let map = r#"{"cardPool": [7, 8], "dungeonId": 7500, "entrancePointList": [1, 2],
            "entryPointId": 561, "exitPointList": [3], "initBuildingPoints": 800, "mapId": 1,
            "presetGearMap": {"30": 11}, "totalCardPoints": 120}"#;
        let level = r#"{"hardMapId": 5, "levelId": 1, "normalMapId": 1, "unlockHardScore": 1500}"#;
        let gear = r#"{"attack": 10000, "gadgetId": 70350413, "gearId": 1, "initLevel": 1}"#;
        let card = r#"{"cardType": "IRODORI_CHESS_CARD_STRENGTHEN", "costPoints": 10, "id": 7}"#;

        let map: IrodoriChessMapRow = serde_json::from_str(map).unwrap();
        let level: IrodoriChessLevelRow = serde_json::from_str(level).unwrap();
        let gear: IrodoriChessGearRow = serde_json::from_str(gear).unwrap();
        let card: IrodoriChessCardRow = serde_json::from_str(card).unwrap();

        assert_eq!(
            (map.map_id, map.dungeon_id, map.init_building_points),
            (1, 7500, 800)
        );
        assert_eq!(
            (map.entrance_point_list, map.exit_point_list),
            (vec![1, 2], vec![3])
        );
        assert_eq!(map.entry_point_id, 561);
        assert_eq!((map.card_pool, map.total_card_points), (vec![7, 8], 120));
        assert_eq!(
            (level.level_id, level.normal_map_id, level.hard_map_id),
            (1, 1, 5)
        );
        assert_eq!((level.unlock_hard_score, level.open_day()), (1500, 1));
        assert_eq!((card.card_id, card.cost_points), (7, 10));
        assert_eq!((gear.gear_id, gear.gadget_id), (1, 70350413));
    }

    #[test]
    fn an_irodori_card_reads_its_effect_and_extra_effects() {
        let card = r#"{"costPoints": 10, "id": 46, "effect": {"effectParam1": 2,
            "effectStrParam": "", "effectType": "IRODORI_CHESS_CARD_EFFECT_ADD_TARGET_GEAR_NUM",
            "targetParamList": [70350413], "targetType": "IRODORI_CHESS_CARD_TARGET_GADGETS"},
            "extraEffectList": [{"effectStrParam": "", "targetParamList": []},
            {"effectType": "IRODORI_CHESS_CARD_EFFECT_LUA_CUSTOM"}]}"#;

        let card: IrodoriChessCardRow = serde_json::from_str(card).unwrap();

        let effect = &card.effect;
        assert_eq!(
            (effect.effect_type, effect.effect_param1),
            (IrodoriChessCardEffectType::AddTargetGearNum, 2)
        );
        assert_eq!(
            (effect.target_type, effect.target_param_list.clone()),
            (IrodoriChessCardTarget::Gadgets, vec![70350413])
        );
        let extra: Vec<_> = card
            .extra_effect_list
            .iter()
            .map(|effect| effect.effect_type)
            .collect();
        assert_eq!(
            extra,
            [
                IrodoriChessCardEffectType::None,
                IrodoriChessCardEffectType::Other
            ]
        );
    }

    #[test]
    fn the_irodori_gear_costs_and_limits_read_and_7_2_leaves_them_unset() {
        let gear = r#"{"buildCost": 100, "demolitionRefund": 40, "gadgetId": 70350416,
            "gearId": 4, "initLevel": 1, "isEnableRotate": true}"#;
        let stripped = r#"{"gadgetId": 70350413, "gearId": 1, "initLevel": 1}"#;
        let map = r#"{"allGearLimits": 14, "mapId": 1, "singleGearLimits": {"11": 5, "2": 4}}"#;
        let stripped_map = r#"{"mapId": 2, "singleGearLimits": {"1": 4}}"#;

        let gear: IrodoriChessGearRow = serde_json::from_str(gear).unwrap();
        let stripped: IrodoriChessGearRow = serde_json::from_str(stripped).unwrap();
        let map: IrodoriChessMapRow = serde_json::from_str(map).unwrap();
        let stripped_map: IrodoriChessMapRow = serde_json::from_str(stripped_map).unwrap();

        assert_eq!(
            (gear.build_cost, gear.demolition_refund),
            (Some(100), Some(40))
        );
        assert_eq!((gear.init_level, gear.is_enable_rotate), (1, true));
        assert_eq!(
            (stripped.build_cost, stripped.demolition_refund),
            (None, None)
        );
        assert_eq!(map.all_gear_limits, Some(14));
        assert_eq!(map.single_gear_limits, BTreeMap::from([(2, 4), (11, 5)]));
        assert_eq!(stripped_map.all_gear_limits, None);
    }

    #[test]
    fn a_dungeon_finds_its_map_and_a_gear_gadget_is_a_tower() {
        let map = |map_id, dungeon_id| IrodoriChessMapRow {
            map_id,
            dungeon_id,
            ..IrodoriChessMapRow::default()
        };
        let gear = IrodoriChessGearRow {
            gear_id: 1,
            gadget_id: 70350413,
            ..IrodoriChessGearRow::default()
        };
        let tables = IrodoriChessTables {
            maps: Table::from_rows(MAP_EXCEL, vec![map(1, 7500), map(5, 7504)]).unwrap(),
            gears: Table::from_rows(GEAR_EXCEL, vec![gear]).unwrap(),
            ..IrodoriChessTables::default()
        };

        assert_eq!(tables.map_of_dungeon(7504).map(|row| row.map_id), Some(5));
        assert!(tables.map_of_dungeon(7400).is_none());
        assert!(tables.is_tower_gadget(70350413));
        assert!(!tables.is_tower_gadget(70350414));
    }

    #[test]
    fn a_level_finds_its_map_by_difficulty_and_opens_on_its_day() {
        let map = |map_id| IrodoriChessMapRow {
            map_id,
            ..IrodoriChessMapRow::default()
        };
        let level = |level_id, open_days| IrodoriChessLevelRow {
            level_id,
            normal_map_id: 1,
            hard_map_id: 5,
            open_days,
            ..IrodoriChessLevelRow::default()
        };
        let tables = IrodoriChessTables {
            maps: Table::from_rows(MAP_EXCEL, vec![map(1), map(5)]).unwrap(),
            levels: Table::from_rows(LEVEL_EXCEL, vec![level(3, 0), level(4, 2)]).unwrap(),
            ..IrodoriChessTables::default()
        };

        let map_id = |level_id, hard| tables.map_of_level(level_id, hard).map(|row| row.map_id);
        assert_eq!((map_id(3, false), map_id(3, true)), (Some(1), Some(5)));
        assert_eq!(map_id(9, false), None);
        let open_day = |level_id| {
            tables
                .levels
                .get(level_id)
                .map(IrodoriChessLevelRow::open_day)
        };
        assert_eq!((open_day(3), open_day(4)), (Some(3), Some(2)));
    }
}
