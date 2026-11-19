use std::collections::HashMap;

use serde::Deserialize;

use crate::error::PackError;

/// One level difference, attacker minus defender; the player flags say which sides it covers.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct LevelSuppressRow {
    pub level: i32,
    pub is_attacker_player: bool,
    pub is_defenser_player: bool,
    pub level_suppress_damage_co: f32,
}

/// `LevelSuppressExcelConfigData` by `level`; a level twice fails the table.
#[derive(Clone, Debug, Default)]
pub struct LevelSuppress(HashMap<i32, LevelSuppressRow>);

impl LevelSuppress {
    pub fn from_rows(path: &str, rows: Vec<LevelSuppressRow>) -> Result<Self, PackError> {
        let mut by_level = HashMap::with_capacity(rows.len());
        for (row, suppress) in rows.into_iter().enumerate() {
            if by_level.contains_key(&suppress.level) {
                return Err(PackError::DuplicateKey {
                    path: path.to_owned(),
                    row,
                    key: suppress.level.to_string(),
                });
            }
            by_level.insert(suppress.level, suppress);
        }
        Ok(Self(by_level))
    }

    pub fn get(&self, level_diff: i32) -> Option<&LevelSuppressRow> {
        self.0.get(&level_diff)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// 7.2's unnamed list beside `damageSequence` is not read.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct AttackAttenuationRow {
    pub group: String,
    pub damage_sequence: Vec<f32>,
}

/// `AttackAttenuationExcelConfigData` by `group`; a group twice fails the table.
#[derive(Clone, Debug, Default)]
pub struct AttackAttenuations(HashMap<String, Vec<f32>>);

impl AttackAttenuations {
    pub fn from_rows(path: &str, rows: Vec<AttackAttenuationRow>) -> Result<Self, PackError> {
        let mut groups = HashMap::with_capacity(rows.len());
        for (row, attenuation) in rows.into_iter().enumerate() {
            if groups.contains_key(&attenuation.group) {
                return Err(PackError::DuplicateKey {
                    path: path.to_owned(),
                    row,
                    key: attenuation.group,
                });
            }
            groups.insert(attenuation.group, attenuation.damage_sequence);
        }
        Ok(Self(groups))
    }

    /// Official `getDamageAttenuation`: the sequence at `attack_count`, its last past the end.
    pub fn damage(&self, group: &str, attack_count: u32) -> f32 {
        let Some(sequence) = self.0.get(group).filter(|sequence| !sequence.is_empty()) else {
            return 1.0;
        };
        let index = (attack_count as usize).min(sequence.len() - 1);

        sequence[index]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_suppress_rows_load_by_level_difference() {
        let rows = serde_json::from_str(
            r#"[{ "isAttackerPlayer": true, "isDefenserPlayer": true, "levelSuppressDamageCo": 1.0 },
                { "level": -10, "isAttackerPlayer": true, "levelSuppressDamageCo": 0.5 }]"#,
        )
        .unwrap();
        let table = LevelSuppress::from_rows("suppress.json", rows).unwrap();

        assert_eq!(table.get(0).unwrap().level_suppress_damage_co, 1.0);
        let low = table.get(-10).unwrap();
        assert!(low.is_attacker_player && !low.is_defenser_player);
        assert!(table.get(3).is_none());
    }

    #[test]
    fn attenuation_reads_the_sequence_at_the_attack_count_and_holds_its_last() {
        let rows = serde_json::from_str(
            r#"[{ "group": "Ayaka", "damageSequence": [1.0, 0.5, 0.0], "resetCycle": 0.5 },
                { "group": "Empty", "damageSequence": [] }]"#,
        )
        .unwrap();
        let table = AttackAttenuations::from_rows("attenuation.json", rows).unwrap();

        assert_eq!(table.damage("Ayaka", 1), 0.5);
        assert_eq!(table.damage("Ayaka", 9), 0.0);
        assert_eq!(table.damage("Empty", 0), 1.0);
        assert_eq!(table.damage("", 0), 1.0);
    }
}
