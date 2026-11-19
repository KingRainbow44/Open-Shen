use std::collections::{HashMap, HashSet};

use serde::Deserialize;

use crate::error::PackError;
use crate::excel::item::{ReliquaryAffixRow, ReliquaryMainPropRow, ReliquaryPowerupRow};

/// `{"mainPropId": 10002, "weight": 1334}`; seeded, not official.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct MainStatWeightRow {
    main_prop_id: u32,
    weight: u32,
}

/// `{"affixId": 101021, "weight": 150, "upgradeWeight": 1000}`; seeded, not official.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct SubStatWeightRow {
    affix_id: u32,
    weight: u32,
    upgrade_weight: u32,
}

/// `{"multiple": 2, "weight": 9}`; seeded, not official.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PowerupWeightRow {
    multiple: u32,
    weight: u32,
}

/// A weight for an id the excel table lacks, or one id weighted twice, fails naming the row.
pub(crate) fn weigh_main_props(
    path: &str,
    props: &mut [ReliquaryMainPropRow],
    weights: Vec<MainStatWeightRow>,
) -> Result<(), PackError> {
    let ids = weights.iter().map(|weight| weight.main_prop_id);
    let slots = slots(path, props.iter().map(|prop| prop.id), ids)?;
    for (slot, weight) in slots.into_iter().zip(weights) {
        props[slot].weight = weight.weight;
    }
    Ok(())
}

pub(crate) fn weigh_affixes(
    path: &str,
    affixes: &mut [ReliquaryAffixRow],
    weights: Vec<SubStatWeightRow>,
) -> Result<(), PackError> {
    let ids = weights.iter().map(|weight| weight.affix_id);
    let slots = slots(path, affixes.iter().map(|affix| affix.id), ids)?;
    for (slot, weight) in slots.into_iter().zip(weights) {
        affixes[slot].weight = weight.weight;
        affixes[slot].upgrade_weight = weight.upgrade_weight;
    }
    Ok(())
}

pub(crate) fn weigh_powerups(
    path: &str,
    powerups: &mut [ReliquaryPowerupRow],
    weights: Vec<PowerupWeightRow>,
) -> Result<(), PackError> {
    let ids = weights.iter().map(|weight| weight.multiple);
    let slots = slots(path, powerups.iter().map(|row| row.powerup_multiple), ids)?;
    for (slot, weight) in slots.into_iter().zip(weights) {
        powerups[slot].weight = weight.weight;
    }
    Ok(())
}

/// The excel row index of each weighted id, in weight row order.
pub(crate) fn slots(
    path: &str,
    excel_ids: impl Iterator<Item = u32>,
    weighted_ids: impl Iterator<Item = u32>,
) -> Result<Vec<usize>, PackError> {
    let by_id: HashMap<u32, usize> = excel_ids.enumerate().map(|(slot, id)| (id, slot)).collect();
    let mut seen = HashSet::new();
    let mut slots = Vec::new();
    for (row, id) in weighted_ids.enumerate() {
        if !seen.insert(id) {
            return Err(PackError::DuplicateKey {
                path: path.to_owned(),
                row,
                key: id.to_string(),
            });
        }
        let Some(&slot) = by_id.get(&id) else {
            return Err(PackError::Invalid {
                path: path.to_owned(),
                row,
                message: format!("id {id} has no excel row"),
            });
        };
        slots.push(slot);
    }
    Ok(slots)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN_PATH: &str = "Server/ReliquaryMainStatWeight.json";
    const SUB_PATH: &str = "Server/ReliquarySubStatWeight.json";
    const POWERUP_PATH: &str = "Server/ReliquaryPowerupWeight.json";

    fn main_props() -> Vec<ReliquaryMainPropRow> {
        [10001, 10002]
            .map(|id| ReliquaryMainPropRow {
                id,
                prop_depot_id: 1000,
                ..ReliquaryMainPropRow::default()
            })
            .into()
    }

    #[test]
    fn weights_land_on_their_main_prop_and_affix_rows() {
        let mut props = main_props();
        let weights = serde_json::from_str(r#"[{"mainPropId": 10002, "weight": 1334}]"#).unwrap();
        weigh_main_props(MAIN_PATH, &mut props, weights).unwrap();
        let weighed: Vec<_> = props.iter().map(|prop| (prop.id, prop.weight)).collect();
        assert_eq!(weighed, [(10001, 0), (10002, 1334)]);

        let mut affixes = vec![ReliquaryAffixRow {
            id: 101021,
            ..ReliquaryAffixRow::default()
        }];
        let weights =
            serde_json::from_str(r#"[{"affixId": 101021, "weight": 150, "upgradeWeight": 1000}]"#)
                .unwrap();
        weigh_affixes(SUB_PATH, &mut affixes, weights).unwrap();
        assert_eq!((affixes[0].weight, affixes[0].upgrade_weight), (150, 1000));
    }

    #[test]
    fn powerup_weights_land_on_their_multiple() {
        let mut powerups: Vec<_> = [1, 2, 5]
            .map(|powerup_multiple| ReliquaryPowerupRow {
                powerup_multiple,
                weight: 0,
            })
            .into();
        let weights = serde_json::from_str(
            r#"[{"multiple": 5, "weight": 1}, {"multiple": 1, "weight": 90}]"#,
        )
        .unwrap();
        weigh_powerups(POWERUP_PATH, &mut powerups, weights).unwrap();
        let weighed: Vec<_> = powerups
            .iter()
            .map(|row| (row.powerup_multiple, row.weight))
            .collect();
        assert_eq!(weighed, [(1, 90), (2, 0), (5, 1)]);

        let unknown = serde_json::from_str(r#"[{"multiple": 3, "weight": 1}]"#).unwrap();
        let error = weigh_powerups(POWERUP_PATH, &mut powerups, unknown).unwrap_err();
        assert_eq!(
            error.to_string(),
            "Server/ReliquaryPowerupWeight.json: row 0: id 3 has no excel row"
        );
    }

    #[test]
    fn a_weight_for_an_id_the_excel_lacks_fails_naming_file_and_row() {
        let weights = serde_json::from_str(
            r#"[{"mainPropId": 10001, "weight": 5}, {"mainPropId": 19999, "weight": 5}]"#,
        )
        .unwrap();
        let error = weigh_main_props(MAIN_PATH, &mut main_props(), weights).unwrap_err();
        assert_eq!(
            error.to_string(),
            "Server/ReliquaryMainStatWeight.json: row 1: id 19999 has no excel row"
        );
    }

    #[test]
    fn an_id_weighted_twice_fails() {
        let weights = serde_json::from_str(
            r#"[{"affixId": 7, "weight": 1, "upgradeWeight": 1},
                {"affixId": 7, "weight": 2, "upgradeWeight": 2}]"#,
        )
        .unwrap();
        let mut affixes = vec![ReliquaryAffixRow {
            id: 7,
            ..ReliquaryAffixRow::default()
        }];
        let error = weigh_affixes(SUB_PATH, &mut affixes, weights).unwrap_err();
        assert_eq!(
            error.to_string(),
            "Server/ReliquarySubStatWeight.json: row 1: duplicate key 7"
        );
    }
}
