//! The bartender tables: materials, formulas and their affixes, and the orders they meet.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use serde::Deserialize;
use tracing::warn;

use crate::error::PackError;
use crate::pack::PackDir;
use crate::table::{Row, Table};

const BASIC_EXCEL: &str = "ExcelBinOutput/BartenderBasicExcelConfigData.json";
const AFFIX_EXCEL: &str = "ExcelBinOutput/BartenderAffixExcelConfigData.json";
const FORMULA_EXCEL: &str = "ExcelBinOutput/BartenderFormulaExcelConfigData.json";
const ORDER_EXCEL: &str = "ExcelBinOutput/BartenderOrderExcelConfigData.json";
const TASK_EXCEL: &str = "ExcelBinOutput/BartenderTaskExcelConfigData.json";
const TASK_ORDER_EXCEL: &str = "ExcelBinOutput/BartenderTaskOrderExcelConfigData.json";
const LEVEL_EXCEL: &str = "ExcelBinOutput/BartenderLevelExcelConfigData.json";
const MATERIAL_EXCEL: &str = "ExcelBinOutput/BartenderMaterialUnlockConfigData.json";

/// The only affix ordering official 3.4 accepts; any other leaves the affix out.
const GREATER_OR_EQUAL: &str = "GreaterOrEqual";

/// `BartenderCupType` in declaration order, the request's `cup_type`.
const CUP_TYPES: [&str; 4] = [
    "BARTENDER_CUP_NONE",
    "BARTENDER_CUP_SMALL",
    "BARTENDER_CUP_MEDIUM",
    "BARTENDER_CUP_BIG",
];

/// `BartenderBasicExcelConfigData`; 7.2 scrambles the two counts, matched to 3.4's by value.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BartenderBasicRow {
    pub activity_id: u32,
    #[serde(alias = "GAOOJODLEJO")]
    pub min_material_count: u32,
    #[serde(alias = "KKDKNNLIHIE")]
    pub max_material_count: u32,
    /// The bar's room, an official 3.4 server column; 0 without it.
    pub scene_id: u32,
}

impl Row for BartenderBasicRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.activity_id
    }
}

/// `BartenderAffixExcelConfigData`: the affix a drink earns with enough of one material.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BartenderAffixRow {
    pub id: u32,
    pub material_id: u32,
    pub material_count: u32,
    pub order_type: String,
}

impl Row for BartenderAffixRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// One `BartenderMaterial`; the excel pads the lists with empty ones.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(default)]
pub struct BartenderMaterial {
    pub id: u32,
    pub count: u32,
}

/// `BartenderFormulaExcelConfigData`; the 7.2 client's rows lack the two official 3.4 unlocks.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BartenderFormulaRow {
    pub id: u32,
    pub base_material: Vec<BartenderMaterial>,
    pub extra_material: Vec<BartenderMaterial>,
    pub available_affix_list: Vec<u32>,
    pub is_default_unlock: bool,
    /// The sub quest whose start unlocks the formula.
    pub unlock_quest: u32,
}

impl Row for BartenderFormulaRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `BartenderOrderExcelConfigData`; `affix_id` is padded with 0.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BartenderOrderRow {
    pub id: u32,
    pub formula_id: u32,
    pub affix_id: Vec<u32>,
    /// A `BartenderCupType` name; absent is `BARTENDER_CUP_NONE`, any cup.
    pub cup_type: String,
    /// What the order adds to a level's score.
    pub score: u32,
}

impl BartenderOrderRow {
    /// Official `isOrderCupTypeMeet`: no cup takes any; an unknown name takes none.
    pub fn takes_cup(&self, cup_type: u32) -> bool {
        if self.cup_type.is_empty() || self.cup_type == CUP_TYPES[0] {
            return true;
        }
        let at = CUP_TYPES.iter().position(|name| *name == self.cup_type);

        at.and_then(|at| u32::try_from(at).ok()) == Some(cup_type)
    }
}

impl Row for BartenderOrderRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `BartenderLevelExcelConfigData`: a challenge level's orders and its length in seconds.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BartenderLevelRow {
    pub id: u32,
    pub order_list: Vec<u32>,
    pub level_duration: u32,
}

impl Row for BartenderLevelRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `BartenderTaskExcelConfigData`: a story task and the parent quest that finishes it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BartenderTaskRow {
    pub id: u32,
    pub parent_quest_id: u32,
}

impl Row for BartenderTaskRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `BartenderTaskOrderExcelConfigData`: the orders a story quest's guest may ask for.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BartenderTaskOrderRow {
    pub quest_id: u32,
    pub order_id: Vec<u32>,
}

impl Row for BartenderTaskOrderRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.quest_id
    }
}

/// `BartenderMaterialUnlockConfigData`; its ids are the client's `BARTENDER_ITEM` display items.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BartenderMaterialRow {
    pub id: u32,
}

impl Row for BartenderMaterialRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// A drink's materials, item id to count.
pub type BartenderMix = BTreeMap<u32, u32>;

/// Official `ActivityBartenderExcelConfigMgr`'s rewritten maps, built on first use.
#[derive(Debug, Default)]
struct MixIndex {
    /// Formula id then its affixes, ascending.
    formula_of: BTreeMap<BartenderMix, Vec<u32>>,
    /// Formula id then the order's affixes, ascending, to the orders it meets.
    orders_of: BTreeMap<Vec<u32>, BTreeSet<u32>>,
    default_fail: Option<u32>,
}

#[derive(Debug, Default)]
pub struct BartenderTables {
    pub basics: Table<BartenderBasicRow>,
    pub affixes: Table<BartenderAffixRow>,
    pub formulas: Table<BartenderFormulaRow>,
    pub orders: Table<BartenderOrderRow>,
    pub tasks: Table<BartenderTaskRow>,
    pub task_orders: Table<BartenderTaskOrderRow>,
    pub materials: Table<BartenderMaterialRow>,
    pub levels: Table<BartenderLevelRow>,
    index: OnceLock<MixIndex>,
}

impl BartenderTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            basics: super::activity::table(pack, BASIC_EXCEL, errors),
            affixes: super::activity::table(pack, AFFIX_EXCEL, errors),
            formulas: super::activity::table(pack, FORMULA_EXCEL, errors),
            orders: super::activity::table(pack, ORDER_EXCEL, errors),
            tasks: super::activity::table(pack, TASK_EXCEL, errors),
            task_orders: super::activity::table(pack, TASK_ORDER_EXCEL, errors),
            materials: super::activity::table(pack, MATERIAL_EXCEL, errors),
            levels: super::activity::table(pack, LEVEL_EXCEL, errors),
            index: OnceLock::new(),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 8] {
        [
            self.basics.len(),
            self.affixes.len(),
            self.formulas.len(),
            self.orders.len(),
            self.tasks.len(),
            self.task_orders.len(),
            self.materials.len(),
            self.levels.len(),
        ]
    }

    /// Official `min_material_count` and `max_material_count`, the last basic row's.
    pub fn material_counts(&self) -> (u32, u32) {
        let basic = self.basics.iter().last();

        basic.map_or((0, 0), |row| {
            (row.min_material_count, row.max_material_count)
        })
    }

    /// Official `isBartenderMaterial`.
    pub fn is_material(&self, item_id: u32) -> bool {
        self.materials.contains(item_id)
    }

    /// Official `bartender_material_to_formula_affix_map`, else the default fail formula alone.
    pub fn formula_of(&self, mix: &BartenderMix) -> Vec<u32> {
        let index = self.index();
        if let Some(formula) = index.formula_of.get(mix) {
            return formula.clone();
        }

        index.default_fail.into_iter().collect()
    }

    /// Official `chooseMeetOrderFromOrderVec`: the first listed order the drink and cup meet.
    pub fn meet_order(&self, order_ids: &[u32], formula_affixes: &[u32], cup_type: u32) -> u32 {
        let Some(met) = self.index().orders_of.get(formula_affixes) else {
            return 0;
        };
        let takes_cup = |id: u32| {
            self.orders
                .get(id)
                .is_some_and(|row| row.takes_cup(cup_type))
        };
        let mut listed = order_ids.iter().copied();

        listed
            .find(|&id| met.contains(&id) && takes_cup(id))
            .unwrap_or(0)
    }

    /// Official `default_unlock_formula_set`, ascending.
    pub fn default_unlocks(&self) -> Vec<u32> {
        let rows = self.formulas.iter().filter(|row| row.is_default_unlock);

        rows.map(|row| row.id).collect()
    }

    /// Official `quest_to_unlock_formual_map`: the formulas a quest unlocks, ascending.
    pub fn quest_unlocks(&self, quest_id: u32) -> Vec<u32> {
        if quest_id == 0 {
            return Vec::new();
        }
        let rows = self
            .formulas
            .iter()
            .filter(|row| row.unlock_quest == quest_id);

        rows.map(|row| row.id).collect()
    }

    /// Official `default_fail_formula_id`: the formula row with no materials.
    pub fn default_fail_formula(&self) -> Option<u32> {
        self.index().default_fail
    }

    fn index(&self) -> &MixIndex {
        self.index.get_or_init(|| self.build_index())
    }

    /// Official `rewriteBartenderFormulaExcelConfig` and `rewriteBartenderOrderExcelConfig`.
    fn build_index(&self) -> MixIndex {
        let (min_count, max_count) = self.material_counts();
        let mut index = MixIndex::default();
        for formula in self.formulas.iter() {
            let mix = formula_mix(formula);
            let total: u32 = mix.values().sum();
            if total == 0 {
                index.default_fail.get_or_insert(formula.id);
                continue;
            }
            if total < min_count || total > max_count {
                warn!(
                    "bartender formula {}: {total} materials, outside the limits",
                    formula.id
                );
                continue;
            }

            let affixes: BTreeSet<u32> = formula.available_affix_list.iter().copied().collect();
            let affixes: Vec<u32> = affixes.into_iter().collect();
            let mut found = vec![formula.id];
            index
                .formula_of
                .entry(mix.clone())
                .or_insert_with(|| found.clone());
            let left = max_count - total;
            self.add_affixed_mixes(&mut index, left, &affixes, &mut found, mix);
        }

        for order in self.orders.iter() {
            let affixes: BTreeSet<u32> = order
                .affix_id
                .iter()
                .copied()
                .filter(|&id| id != 0)
                .collect();
            let mut key = vec![order.formula_id];
            key.extend(affixes);
            index.orders_of.entry(key).or_default().insert(order.id);
        }

        index
    }

    /// Official `rewriteFormulaOrderMapByDFS`: each affix taken or skipped, in ascending id.
    fn add_affixed_mixes(
        &self,
        index: &mut MixIndex,
        left: u32,
        affixes: &[u32],
        found: &mut Vec<u32>,
        mix: BartenderMix,
    ) {
        let Some((&affix_id, rest)) = affixes.split_first() else {
            return;
        };
        if left == 0 {
            return;
        }
        let affix = self.affixes.get(affix_id);
        let Some(affix) = affix.filter(|affix| affix.order_type == GREATER_OR_EQUAL) else {
            return warn!("bartender affix {affix_id}: no row taken, its formula's mixes stop");
        };

        for count in affix.material_count..=left {
            let mut affixed = mix.clone();
            *affixed.entry(affix.material_id).or_default() += count;
            found.push(affix_id);
            index
                .formula_of
                .entry(affixed.clone())
                .or_insert_with(|| found.clone());
            self.add_affixed_mixes(index, left - count, rest, found, affixed);
            found.pop();
        }
        self.add_affixed_mixes(index, left, rest, found, mix);
    }
}

fn formula_mix(formula: &BartenderFormulaRow) -> BartenderMix {
    let materials = formula.base_material.iter().chain(&formula.extra_material);
    let mut mix = BartenderMix::new();
    for material in materials.filter(|material| material.id != 0) {
        mix.entry(material.id).or_insert(material.count);
    }

    mix
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows<R: Row + for<'de> Deserialize<'de>>(json: &str) -> Table<R> {
        Table::from_rows("test", serde_json::from_str(json).unwrap()).unwrap()
    }

    fn tables() -> BartenderTables {
        BartenderTables {
            basics: rows(
                r#"[{"GAOOJODLEJO": 3, "KKDKNNLIHIE": 5, "LMBNLBGCEDA": 4,
                    "activityId": 5062, "sceneId": 1068}]"#,
            ),
            affixes: rows(
                r#"[{"id": 101, "materialCount": 1, "materialId": 410004,
                    "orderType": "GreaterOrEqual"},
                    {"id": 102, "materialCount": 1, "materialId": 410005,
                    "orderType": "GreaterOrEqual"},
                    {"id": 107, "materialCount": 1, "materialId": 410001,
                    "orderType": "GreaterOrEqual"}]"#,
            ),
            formulas: rows(
                r#"[{"availableAffixList": [107], "baseMaterial": [{"count": 3, "id": 410001}, {}],
                    "extraMaterial": [{}, {}], "id": 1001},
                    {"availableAffixList": [101, 102],
                    "baseMaterial": [{"count": 1, "id": 410001}, {}],
                    "extraMaterial": [{"count": 1, "id": 410004}, {"count": 1, "id": 410005}],
                    "id": 1004},
                    {"baseMaterial": [{"count": 3, "id": 410005}, {}], "id": 1006,
                    "unlockQuest": 7050301},
                    {"baseMaterial": [{"count": 2, "id": 410001}, {"count": 1, "id": 410005}],
                    "id": 1008, "unlockQuest": 7050801},
                    {"baseMaterial": [{"count": 2, "id": 410004}, {"count": 1, "id": 410005}],
                    "id": 1016, "isDefaultUnlock": true},
                    {"baseMaterial": [{}, {}], "extraMaterial": [{}, {}], "id": 1022,
                    "isDefaultUnlock": true}]"#,
            ),
            orders: rows(
                r#"[{"affixId": [0, 0], "formulaId": 1001, "id": 10001},
                    {"affixId": [107, 0], "cupType": "BARTENDER_CUP_MEDIUM", "formulaId": 1001,
                    "id": 10101},
                    {"affixId": [102, 101], "formulaId": 1004, "id": 10102}]"#,
            ),
            materials: rows(r#"[{"id": 410001}, {"id": 410004}, {"id": 410005}]"#),
            ..BartenderTables::default()
        }
    }

    fn mix(pairs: &[(u32, u32)]) -> BartenderMix {
        pairs.iter().copied().collect()
    }

    #[test]
    fn a_level_reads_its_orders_and_duration_and_an_order_its_score() {
        let levels: Table<BartenderLevelRow> = rows(
            r#"[{"id": 1, "levelDuration": 180, "orderCD": 20, "orderList": [20101, 20102],
                "unlockDay": 4, "watcherIdList": [15062011]}]"#,
        );
        let orders: Table<BartenderOrderRow> = rows(
            r#"[{"affixId": [107, 0], "formulaId": 1001, "id": 20101, "score": 100,
                "time": 80}]"#,
        );

        let level = levels.get(1).unwrap();
        assert_eq!(
            (level.level_duration, &level.order_list[..]),
            (180, &[20101, 20102][..])
        );
        assert_eq!(orders.get(20101).unwrap().score, 100);
    }

    #[test]
    fn the_scrambled_basic_counts_and_the_materials_read() {
        let tables = tables();

        assert_eq!(tables.material_counts(), (3, 5));
        assert_eq!(tables.basics.get(5062).map(|row| row.scene_id), Some(1068));
        assert!(tables.is_material(410_004));
        assert!(!tables.is_material(410_002));
    }

    #[test]
    fn a_formula_s_own_mix_names_it_without_affixes() {
        let tables = tables();

        assert_eq!(tables.formula_of(&mix(&[(410_001, 3)])), vec![1001]);
        let heavy = mix(&[(410_001, 1), (410_004, 1), (410_005, 1)]);
        assert_eq!(tables.formula_of(&heavy), vec![1004]);
    }

    #[test]
    fn extra_affix_materials_up_to_the_limit_add_their_affixes_in_id_order() {
        let tables = tables();

        let one = mix(&[(410_001, 4)]);
        let two = mix(&[(410_001, 5)]);
        let both = mix(&[(410_001, 1), (410_004, 2), (410_005, 2)]);
        let first = mix(&[(410_001, 1), (410_004, 3), (410_005, 1)]);
        assert_eq!(tables.formula_of(&one), vec![1001, 107]);
        assert_eq!(tables.formula_of(&two), vec![1001, 107]);
        assert_eq!(tables.formula_of(&both), vec![1004, 101, 102]);
        assert_eq!(tables.formula_of(&first), vec![1004, 101]);
    }

    #[test]
    fn an_unknown_mix_is_the_default_fail_formula() {
        let tables = tables();

        assert_eq!(tables.default_fail_formula(), Some(1022));
        assert_eq!(tables.formula_of(&mix(&[(410_004, 3)])), vec![1022]);
        assert_eq!(tables.formula_of(&mix(&[(410_001, 6)])), vec![1022]);
    }

    #[test]
    fn the_default_and_quest_unlocks_read_and_rows_without_them_unlock_nothing() {
        let tables = tables();

        assert_eq!(tables.default_unlocks(), [1016, 1022]);
        assert_eq!(tables.quest_unlocks(7_050_301), [1006]);
        assert_eq!(tables.quest_unlocks(7_050_801), [1008]);
        assert!(tables.quest_unlocks(7_050_901).is_empty());
        assert!(tables.quest_unlocks(0).is_empty());
    }

    #[test]
    fn an_order_is_met_by_its_formula_affixes_and_cup() {
        let tables = tables();
        let listed = [10_001, 10_101, 10_102];

        assert_eq!(tables.meet_order(&listed, &[1001], 0), 10_001);
        assert_eq!(tables.meet_order(&listed, &[1001, 107], 2), 10_101);
        assert_eq!(tables.meet_order(&listed, &[1001, 107], 3), 0);
        assert_eq!(tables.meet_order(&listed, &[1004, 101, 102], 1), 10_102);
        assert_eq!(tables.meet_order(&listed, &[1004, 101], 0), 0);
        assert_eq!(tables.meet_order(&[10_001], &[1004, 101, 102], 0), 0);
    }
}
