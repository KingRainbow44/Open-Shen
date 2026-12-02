use std::ops::RangeInclusive;

use serde::Deserialize;

use crate::error::PackError;
use crate::excel::item::ReliquaryMainPropRow;
use crate::table::{Row, Table};

/// `{"mainPropId": 10002, "baseGuaranteeCount": 19, "baseGuaranteeCountRange": [1, 2]}`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MainPropGuaranteeJson {
    main_prop_id: u32,
    base_guarantee_count: u32,
    base_guarantee_count_range: Vec<f32>,
}

/// One main prop's artifact guarantee, official 3.4 `ReliquaryMainPropGuaranteeExcelConfig`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MainPropGuaranteeRow {
    pub main_prop_id: u32,
    /// The `propDepotId` of its main prop row.
    pub main_prop_depot_id: u32,
    /// Misses before it is forced; a new count is drawn from this on each start.
    pub guarantee_counts: RangeInclusive<u32>,
}

impl Row for MainPropGuaranteeRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.main_prop_id
    }
}

/// Official `rewriteReliquaryMainPropGuaranteeExcelConfig`; an unknown main prop fails the load.
pub(crate) fn main_prop_guarantees(
    path: &str,
    main_props: &[ReliquaryMainPropRow],
    rows: Vec<MainPropGuaranteeJson>,
) -> Result<Table<MainPropGuaranteeRow>, PackError> {
    let mut checked = Vec::with_capacity(rows.len());
    for (row, json) in rows.into_iter().enumerate() {
        let invalid = |message: String| PackError::Invalid {
            path: path.to_owned(),
            row,
            message,
        };
        checked.push(check_row(main_props, json).map_err(invalid)?);
    }

    Table::from_rows(path, checked)
}

fn check_row(
    main_props: &[ReliquaryMainPropRow],
    json: MainPropGuaranteeJson,
) -> Result<MainPropGuaranteeRow, String> {
    let main_prop = main_props.iter().find(|prop| prop.id == json.main_prop_id);
    let Some(main_prop) = main_prop else {
        return Err(format!("main prop {} has no excel row", json.main_prop_id));
    };
    let [low, high] = json.base_guarantee_count_range[..] else {
        let ends = json.base_guarantee_count_range.len();
        return Err(format!("the count range has {ends} ends, not 2"));
    };

    let base = json.base_guarantee_count as f32;
    let count = |end: f32| (end * base).ceil() as u32;
    Ok(MainPropGuaranteeRow {
        main_prop_id: json.main_prop_id,
        main_prop_depot_id: main_prop.prop_depot_id,
        guarantee_counts: count(low)..=count(high),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATH: &str = "Server/ReliquaryMainPropGuarantee.json";

    fn main_props() -> Vec<ReliquaryMainPropRow> {
        [(10002, 1000), (15007, 15000)]
            .map(|(id, prop_depot_id)| ReliquaryMainPropRow {
                id,
                prop_depot_id,
                ..ReliquaryMainPropRow::default()
            })
            .into()
    }

    #[test]
    fn each_count_end_is_the_base_times_its_range_end_rounded_up() {
        let rows = serde_json::from_str(
            r#"[{"mainPropId": 10002, "propType": "FIGHT_PROP_HP_PERCENT",
                 "baseGuaranteeCount": 19, "baseGuaranteeCountRange": [1, 2]},
                {"mainPropId": 15007, "baseGuaranteeCount": 5,
                 "baseGuaranteeCountRange": [0.5, 1.5]}]"#,
        )
        .unwrap();
        let table = main_prop_guarantees(PATH, &main_props(), rows).unwrap();

        let hp = table.get(10002).unwrap();
        assert_eq!(
            (hp.main_prop_depot_id, hp.guarantee_counts.clone()),
            (1000, 19..=38)
        );
        let mastery = table.get(15007).unwrap();
        assert_eq!(mastery.guarantee_counts, 3..=8);
    }

    #[test]
    fn an_unknown_main_prop_or_a_range_without_two_ends_fails_naming_the_row() {
        let unknown = serde_json::from_str(
            r#"[{"mainPropId": 19999, "baseGuaranteeCount": 5,
                 "baseGuaranteeCountRange": [1, 2]}]"#,
        )
        .unwrap();
        let error = main_prop_guarantees(PATH, &main_props(), unknown).unwrap_err();
        assert_eq!(
            error.to_string(),
            "Server/ReliquaryMainPropGuarantee.json: row 0: main prop 19999 has no excel row"
        );

        let short = serde_json::from_str(
            r#"[{"mainPropId": 10002, "baseGuaranteeCount": 5, "baseGuaranteeCountRange": [1]}]"#,
        )
        .unwrap();
        let error = main_prop_guarantees(PATH, &main_props(), short).unwrap_err();
        assert_eq!(
            error.to_string(),
            "Server/ReliquaryMainPropGuarantee.json: row 0: the count range has 1 ends, not 2"
        );
    }
}
