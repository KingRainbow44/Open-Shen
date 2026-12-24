//! Reshaping a full level artifact's sub stats with Dust of Enlightenment.

use std::collections::HashMap;

use open_shen_types::{EquipType, ItemId};

use super::ConstValues;

const DUST_PARAMS: &str = "CONST_VALUE_RELIQUARY_DUST_PARAM_1";
const PROGRESS_PARAMS: &str = "CONST_VALUE_RELIQUARY_DUST_PARAM_2";

/// `RELIQUARY_DUST_TYPE_NORMAL`, what a reshape is while its progress crosses no threshold.
const NORMAL: u32 = 1;

/// The dust type of a reshape whose progress reaches `progress`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DustThreshold {
    pub progress: u32,
    pub dust_type: u32,
}

/// What one reshape gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DustReshape {
    /// Enhancements the chosen sub stats get between them at least.
    pub guaranteed: u32,
    pub progress_after: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReliquaryDustRules {
    pub chosen_affix_num: u32,
    pub min_level: u32,
    pub min_rank: u32,
    pub min_initial_affixes: u32,
    pub dust: ItemId,
    pub cost_by_slot: HashMap<EquipType, u32>,
    pub progress_by_slot: HashMap<EquipType, u32>,
    /// Dust type to the enhancements it puts in the chosen sub stats at least.
    pub guaranteed_by_type: HashMap<u32, u32>,
    /// Ascending. Reaching the last one starts the progress over.
    pub thresholds: Vec<DustThreshold>,
}

impl ReliquaryDustRules {
    /// `None` on a pack older than the dust.
    pub fn from_const_values(values: &ConstValues) -> Option<Self> {
        let text = values.get(DUST_PARAMS)?.get(1)?;
        let mut limits = text.split(';').map(|limit| limit.parse().ok());
        let thresholds = pairs(values, PROGRESS_PARAMS, 0)?;
        if thresholds.is_empty() {
            return None;
        }

        Some(Self {
            chosen_affix_num: values.u32(DUST_PARAMS)?,
            min_level: limits.next()??,
            min_rank: limits.next()??,
            min_initial_affixes: limits.next()??,
            dust: ItemId(values.u32_at(DUST_PARAMS, 2)?),
            cost_by_slot: by_slot(pairs(values, DUST_PARAMS, 3)?),
            progress_by_slot: by_slot(pairs(values, DUST_PARAMS, 4)?),
            guaranteed_by_type: pairs(values, DUST_PARAMS, 5)?.into_iter().collect(),
            thresholds: thresholds
                .into_iter()
                .map(|(progress, dust_type)| DustThreshold { progress, dust_type })
                .collect(),
        })
    }

    pub fn reshape(&self, progress: u32, slot: EquipType) -> DustReshape {
        let gained = self.progress_by_slot.get(&slot).copied().unwrap_or(0);
        let reached = progress.saturating_add(gained);
        let next = self
            .thresholds
            .iter()
            .find(|threshold| progress < threshold.progress);
        let dust_type = match next {
            Some(threshold) if reached >= threshold.progress => threshold.dust_type,
            _ => NORMAL,
        };

        let guaranteed = self.guaranteed_by_type.get(&dust_type).copied();
        let last = self.thresholds.last().map_or(1, |last| last.progress);

        DustReshape {
            guaranteed: guaranteed.unwrap_or(0),
            progress_after: reached % last.max(1),
        }
    }
}

/// `"1,1;2,1;3,2"`
fn pairs(values: &ConstValues, name: &str, slot: usize) -> Option<Vec<(u32, u32)>> {
    let text = values.get(name)?.get(slot)?;
    text.split(';')
        .map(|pair| {
            let (key, value) = pair.split_once(',')?;
            Some((key.parse().ok()?, value.parse().ok()?))
        })
        .collect()
}

fn by_slot(pairs: Vec<(u32, u32)>) -> HashMap<EquipType, u32> {
    pairs
        .into_iter()
        .filter_map(|(slot, value)| Some((EquipType::from_code(slot)?, value)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::excel::item::ConstValueRow;

    fn rules() -> ReliquaryDustRules {
        let slots = "1,1;2,1;3,2;4,2;5,2";
        let rows = [
            (
                DUST_PARAMS,
                vec!["2", "21;5;3", "105006", slots, slots, "1,2;2,3;3,4"],
            ),
            (PROGRESS_PARAMS, vec!["6,2;12,2;18,3"]),
        ];
        let rows = rows.into_iter().map(|(name, value)| ConstValueRow {
            name: name.to_owned(),
            value: value.into_iter().map(str::to_owned).collect(),
        });
        let values = ConstValues::from_rows("const", rows.collect()).unwrap();

        ReliquaryDustRules::from_const_values(&values).unwrap()
    }

    #[test]
    fn the_dust_rules_read_the_7_3_constants() {
        let rules = rules();

        assert_eq!(rules.dust, ItemId(105006));
        assert_eq!((rules.min_level, rules.min_rank), (21, 5));
        assert_eq!((rules.chosen_affix_num, rules.min_initial_affixes), (2, 3));
        assert_eq!(rules.cost_by_slot[&EquipType::Bracer], 1);
        assert_eq!(rules.cost_by_slot[&EquipType::Dress], 2);
        let types = rules.thresholds.iter().map(|threshold| threshold.dust_type);
        assert_eq!(types.collect::<Vec<_>>(), [2, 2, 3]);
        assert_eq!(rules.thresholds[2].progress, 18);
    }

    const fn gives(guaranteed: u32, progress_after: u32) -> DustReshape {
        DustReshape { guaranteed, progress_after }
    }

    #[test]
    fn a_reshape_that_reaches_a_threshold_guarantees_more() {
        let rules = rules();

        assert_eq!(rules.reshape(0, EquipType::Bracer), gives(2, 1));
        assert_eq!(rules.reshape(4, EquipType::Ring), gives(3, 6));
        assert_eq!(rules.reshape(6, EquipType::Ring), gives(2, 8));
        assert_eq!(rules.reshape(11, EquipType::Bracer), gives(3, 12));
    }

    #[test]
    fn the_last_threshold_guarantees_most_and_starts_the_progress_over() {
        let rules = rules();

        assert_eq!(rules.reshape(16, EquipType::Ring), gives(4, 0));
        assert_eq!(rules.reshape(17, EquipType::Ring), gives(4, 1));
    }
}
