use std::collections::HashMap;

use serde::Deserialize;

/// A missing `overallMin` or `overallMax` is 0, as official `assignToNum` leaves it.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct AbilityPropRow {
    pub prop_name: String,
    pub overall_min: f32,
    pub overall_max: f32,
}

/// By `propName`; a name twice keeps the first, where official refuses the whole table.
#[derive(Clone, Debug, Default)]
pub struct AbilityProps(HashMap<String, AbilityPropRow>);

impl AbilityProps {
    pub fn from_rows(rows: Vec<AbilityPropRow>) -> Self {
        let mut props = HashMap::with_capacity(rows.len());
        for row in rows {
            props.entry(row.prop_name.clone()).or_insert(row);
        }
        Self(props)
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
        AbilityProps::from_rows(serde_json::from_str(json).unwrap())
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
    fn a_repeated_ability_prop_row_keeps_the_first() {
        let props = rows(
            r#"[{ "propName": "Actor_MaxHPRatio", "overallMin": -0.9, "overallMax": 9999.0 },
                { "propName": "Actor_MaxHPRatio", "overallMin": -0.5, "overallMax": 1.0 }]"#,
        );

        assert_eq!(props.len(), 1);
        assert_eq!(props.get("Actor_MaxHPRatio").unwrap().overall_max, 9999.0);
    }
}
