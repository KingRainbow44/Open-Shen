//! The Artifact Transmuter: extraction into elixirs and definition of chosen artifacts.

use std::collections::{BTreeMap, HashMap};

use open_shen_types::{EquipType, ItemId};
use serde::Deserialize;

use super::ConstValues;
use crate::table::Row;

const DEFINE_PARAMS: &str = "CONST_VALUE_COMPOUND_SPE_RELIQUARY_PARAMS_1";
const EXTRACT_PARAMS: &str = "CONST_VALUE_COMPOUND_SPE_RELIQUARY_PARAMS_2";
const MATERIAL_PARAMS: &str = "CONST_VALUE_COMPOUND_SPE_RELIQUARY_PARAMS_3";
const GUARANTEE_PARAM: &str = "CONST_VALUE_PURCHASE_RELIQUARY_PARAM";

/// The slot order of the cost list, which the client pairs by position.
const SLOTS: [EquipType; 5] = [
    EquipType::Bracer,
    EquipType::Necklace,
    EquipType::Shoes,
    EquipType::Ring,
    EquipType::Dress,
];

/// `ReliquaryOfferPurchaseExcelConfigData`: the artifacts a set can be defined as.
///
/// Each slot lists the piece created with three minor affixes, then the one with four.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReliquaryOfferPurchaseRow {
    pub id: u32,
    pub set_id: u32,
    pub append_num_weight_list: Vec<u32>,
    pub bracer_id_list: Vec<ItemId>,
    pub necklace_id_list: Vec<ItemId>,
    pub shoes_id_list: Vec<ItemId>,
    pub ring_id_list: Vec<ItemId>,
    pub dress_id_list: Vec<ItemId>,
}

impl ReliquaryOfferPurchaseRow {
    /// Pairs with `append_num_weight_list` by position.
    pub fn pieces(&self, slot: EquipType) -> &[ItemId] {
        match slot {
            EquipType::Bracer => &self.bracer_id_list,
            EquipType::Necklace => &self.necklace_id_list,
            EquipType::Shoes => &self.shoes_id_list,
            EquipType::Ring => &self.ring_id_list,
            EquipType::Dress => &self.dress_id_list,
            _ => &[],
        }
    }
}

impl Row for ReliquaryOfferPurchaseRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

/// The transmuter's constants. Extraction progress counts in halves, as a material can give 0.5.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReliquaryOfferRules {
    /// The gadget both requests name.
    pub widget: ItemId,
    pub elixir: ItemId,
    pub chosen_affix_num: u32,
    pub set_limit: u32,
    pub cost_by_slot: HashMap<EquipType, u32>,
    /// Enhancements a fully levelled defined artifact has put in its chosen affixes.
    pub guaranteed_rolls: u32,
    pub min_rank: u32,
    pub min_level: u32,
    pub max_offered: u32,
    pub half_progress_per_elixir: u32,
    pub elixir_limit: u32,
    /// By artifact level, which starts at 1.
    pub half_progress_by_level: BTreeMap<u32, u32>,
    pub half_progress_by_material: BTreeMap<ItemId, u32>,
}

impl ReliquaryOfferRules {
    /// `None` on a pack older than the transmuter.
    pub fn from_const_values(values: &ConstValues) -> Option<Self> {
        let costs = numbers(values, DEFINE_PARAMS, 4)?;
        let by_level = numbers(values, EXTRACT_PARAMS, 5)?;

        Some(Self {
            widget: ItemId(values.u32(DEFINE_PARAMS)?),
            chosen_affix_num: values.u32_at(DEFINE_PARAMS, 1)?,
            set_limit: values.u32_at(DEFINE_PARAMS, 2)?,
            elixir: ItemId(values.u32_at(DEFINE_PARAMS, 3)?),
            cost_by_slot: SLOTS.into_iter().zip(costs).collect(),
            guaranteed_rolls: values.u32(GUARANTEE_PARAM)?,
            min_rank: values.u32(EXTRACT_PARAMS)?,
            min_level: values.u32_at(EXTRACT_PARAMS, 1)?,
            max_offered: values.u32_at(EXTRACT_PARAMS, 2)?,
            half_progress_per_elixir: values.u32_at(EXTRACT_PARAMS, 3)? * 2,
            elixir_limit: values.u32_at(EXTRACT_PARAMS, 4)?,
            half_progress_by_level: (1..)
                .zip(by_level.iter().map(|points| points * 2))
                .collect(),
            half_progress_by_material: material_progress(values)?,
        })
    }
}

/// `"1;1;2;4;3"`
fn numbers(values: &ConstValues, name: &str, slot: usize) -> Option<Vec<u32>> {
    let text = values.get(name)?.get(slot)?;
    text.split(';').map(|number| number.parse().ok()).collect()
}

/// `"105002,0.5;105003,2"`
fn material_progress(values: &ConstValues) -> Option<BTreeMap<ItemId, u32>> {
    let text = values.get(MATERIAL_PARAMS)?.get(1)?;
    text.split(';')
        .map(|pair| {
            let (material, points) = pair.split_once(',')?;
            let points: f32 = points.parse().ok()?;
            Some((ItemId(material.parse().ok()?), (points * 2.0) as u32))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::excel::item::ConstValueRow;

    fn consts(rows: &[(&str, [&str; 6])]) -> ConstValues {
        let rows = rows.iter().map(|(name, value)| ConstValueRow {
            name: (*name).to_owned(),
            value: value.iter().map(|slot| (*slot).to_owned()).collect(),
        });

        ConstValues::from_rows("const", rows.collect()).unwrap()
    }

    #[test]
    fn the_transmuter_rules_read_the_7_3_constants() {
        let by_level = "0;0;0;0;4;5;6;7;10;11;12;13;18;19;20;21;30;31;32;33;50";
        let values = consts(&[
            (
                DEFINE_PARAMS,
                ["220109", "2", "2", "105005", "1;1;2;4;3", "14"],
            ),
            (EXTRACT_PARAMS, ["5", "5", "25", "100", "1", by_level]),
            (
                MATERIAL_PARAMS,
                ["13", "105002,0.5;105003,2", "", "", "", ""],
            ),
            (GUARANTEE_PARAM, ["2", "", "", "", "", ""]),
        ]);

        let rules = ReliquaryOfferRules::from_const_values(&values).unwrap();

        assert_eq!(
            (rules.widget, rules.elixir),
            (ItemId(220109), ItemId(105005))
        );
        assert_eq!((rules.chosen_affix_num, rules.set_limit), (2, 2));
        assert_eq!(rules.guaranteed_rolls, 2);
        assert_eq!(rules.cost_by_slot[&EquipType::Ring], 4);
        assert_eq!(rules.cost_by_slot[&EquipType::Dress], 3);
        assert_eq!(
            (rules.min_rank, rules.min_level, rules.max_offered),
            (5, 5, 25)
        );
        assert_eq!(
            (rules.half_progress_per_elixir, rules.elixir_limit),
            (200, 1)
        );
        assert_eq!(rules.half_progress_by_level[&5], 8);
        assert_eq!(rules.half_progress_by_level[&21], 100);
        let materials = [(ItemId(105002), 1), (ItemId(105003), 4)];
        assert_eq!(rules.half_progress_by_material, BTreeMap::from(materials));
    }

    #[test]
    fn a_pack_without_the_constants_has_no_transmuter() {
        assert_eq!(ReliquaryOfferRules::from_const_values(&consts(&[])), None);
    }

    #[test]
    fn a_definition_row_lists_its_two_pieces_per_slot() {
        let row: ReliquaryOfferPurchaseRow = serde_json::from_str(
            r#"{"id": 1, "setId": 15001, "bracerIdList": [75543, 75544],
                "ringIdList": [75513, 75514], "appendNumWeightList": [6600, 3400]}"#,
        )
        .unwrap();

        assert_eq!(row.key(), 1);
        assert_eq!(row.pieces(EquipType::Ring), [ItemId(75513), ItemId(75514)]);
        assert!(row.pieces(EquipType::Weapon).is_empty());
        assert_eq!(row.append_num_weight_list, [6600, 3400]);
    }
}
