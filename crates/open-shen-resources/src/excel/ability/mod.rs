pub(crate) mod combat;
pub(crate) mod feature_tag;
pub(crate) mod prop;

use std::collections::HashMap;

use open_shen_types::AbilityHash;
use serde::Deserialize;

use crate::binout::ability::{AbilityKey, AbilityState, ability_states, key_hash};
use crate::error::PackError;
use crate::table::Row;

/// `AbilityStateResistanceByIDExcelConfigData`, the list an `AttachAbilityStateResistance` names.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct StateResistanceRow {
    pub id: u32,
    #[serde(deserialize_with = "ability_states")]
    pub ability_states: Vec<AbilityState>,
}

impl Row for StateResistanceRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct AbilityOverrideRow {
    pub ability_name: String,
    pub param_name_list: Vec<String>,
    pub param_value_list: Vec<f32>,
}

/// A value added to one special of one ability.
#[derive(Clone, Debug, Default)]
pub struct SpecialOverrides(HashMap<(AbilityHash, AbilityKey), f32>);

impl SpecialOverrides {
    /// Lists of two lengths fail the table.
    ///
    /// An empty name is skipped.
    pub fn from_rows(path: &str, rows: Vec<AbilityOverrideRow>) -> Result<Self, PackError> {
        let mut values = HashMap::new();
        for (index, row) in rows.into_iter().enumerate() {
            if row.param_name_list.len() != row.param_value_list.len() {
                return Err(PackError::Invalid {
                    path: path.to_owned(),
                    row: index,
                    message: format!(
                        "{}: {} param names for {} values",
                        row.ability_name,
                        row.param_name_list.len(),
                        row.param_value_list.len()
                    ),
                });
            }

            let ability = AbilityHash::of(&row.ability_name);
            let params = row.param_name_list.iter().zip(row.param_value_list);
            for (name, value) in params.filter(|(name, _)| !name.is_empty()) {
                values.insert((ability, key_hash(name)), value);
            }
        }

        Ok(Self(values))
    }

    pub fn get(&self, ability: AbilityHash, special: AbilityKey) -> Option<f32> {
        self.0.get(&(ability, special)).copied()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_state_resistance_row_drops_its_none_padding() {
        let row: StateResistanceRow = serde_json::from_str(
            r#"{ "abilityStates": ["ElementFreeze", "Struggle", "None", "None"], "id": 13002 }"#,
        )
        .unwrap();

        assert_eq!(row.id, 13002);
        assert_eq!(
            row.ability_states,
            [AbilityState::ElementFreeze, AbilityState::Struggle]
        );
    }

    fn overrides(json: &str) -> Result<SpecialOverrides, PackError> {
        SpecialOverrides::from_rows("overrides.json", serde_json::from_str(json).unwrap())
    }

    #[test]
    fn ability_overrides_key_each_named_param_by_ability_and_special() {
        let table = overrides(
            r#"[{ "abilityName": "Rogue_Buff", "id": 100002,
                  "paramNameList": ["Level01", "", "Level03"], "paramValueList": [0.1, 0.2, 0.3] },
                { "abilityName": "Relic_Empty", "id": 100613 }]"#,
        )
        .unwrap();

        let buff = AbilityHash::of("Rogue_Buff");
        assert_eq!(table.get(buff, key_hash("Level01")), Some(0.1));
        assert_eq!(table.get(buff, key_hash("Level03")), Some(0.3));
        assert_eq!(table.get(buff, key_hash("")), None);
        assert_eq!(
            table.get(AbilityHash::of("Other"), key_hash("Level01")),
            None
        );
        assert_eq!(table.len(), 2);
    }

    #[test]
    fn name_and_value_lists_of_two_lengths_fail_the_table() {
        let error = overrides(
            r#"[{ "abilityName": "Rogue_Buff", "paramNameList": ["A", "B"],
                  "paramValueList": [0.1] }]"#,
        )
        .unwrap_err();

        assert!(matches!(error, PackError::Invalid { row: 0, .. }));
    }
}
