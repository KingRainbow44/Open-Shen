use std::collections::HashMap;

use serde::Deserialize;

use crate::error::PackError;

/// A missing `overallMin` or `overallMax` is 0, as official `assignToNum` leaves it.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct AbilityPropRow {
    pub prop_name: String,
    pub overall_min: f32,
    pub overall_max: f32,
}

/// By `propName`; a name twice fails the table, as official.
#[derive(Clone, Debug, Default)]
pub struct AbilityProps(HashMap<String, AbilityPropRow>);

impl AbilityProps {
    pub fn from_rows(path: &str, rows: Vec<AbilityPropRow>) -> Result<Self, PackError> {
        let mut props = HashMap::with_capacity(rows.len());
        for (row, prop) in rows.into_iter().enumerate() {
            if props.contains_key(&prop.prop_name) {
                return Err(PackError::DuplicateKey {
                    path: path.to_owned(),
                    row,
                    key: prop.prop_name,
                });
            }
            props.insert(prop.prop_name.clone(), prop);
        }
        Ok(Self(props))
    }

    pub fn get(&self, name: &str) -> Option<&AbilityPropRow> {
        self.0.get(name)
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

    fn rows(json: &str) -> AbilityProps {
        AbilityProps::from_rows("props.json", serde_json::from_str(json).unwrap()).unwrap()
    }

    #[test]
    fn ability_prop_rows_load_by_name() {
        let props = rows(
            r#"[{ "propName": "Actor_CriticalDelta", "overallMin": -3.0, "overallMax": 3.0 },
                { "propName": "Entity_MassRatio", "overallMax": 10000.0 }]"#,
        );

        let crit = props.get("Actor_CriticalDelta").unwrap();
        assert_eq!((crit.overall_min, crit.overall_max), (-3.0, 3.0));
        assert_eq!(props.get("Entity_MassRatio").unwrap().overall_min, 0.0);
        assert!(props.get("Actor_AttackRatio").is_none());
    }

    #[test]
    fn a_repeated_ability_prop_name_fails_the_table() {
        let rows = serde_json::from_str(
            r#"[{ "propName": "Actor_MaxHPRatio", "overallMin": -0.9, "overallMax": 9999.0 },
                { "propName": "Actor_MaxHPRatio", "overallMin": -0.5, "overallMax": 1.0 }]"#,
        )
        .unwrap();

        let error = AbilityProps::from_rows("props.json", rows).unwrap_err();

        let PackError::DuplicateKey { row, key, .. } = error else {
            panic!("{error:?}");
        };
        assert_eq!((row, key.as_str()), (1, "Actor_MaxHPRatio"));
    }
}
