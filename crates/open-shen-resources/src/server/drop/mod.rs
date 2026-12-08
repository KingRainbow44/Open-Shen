pub(crate) mod chest;
pub(crate) mod chest_fix;
pub(crate) mod fish;
pub(crate) mod material;
pub(crate) mod reward_control;
pub(crate) mod subfield;

use open_shen_types::{DropId, ItemLimitType};
use serde::Deserialize;

use crate::error::PackError;
use crate::table::{Row, Table};

/// Seeded rows of `Server/DropTable.json` and `Server/DropSubTable.json`, one id space.
#[derive(Debug, Default)]
pub struct DropRow {
    pub id: DropId,
    /// 0 picks one entry by weight, 1 keeps each entry on its own out of ten thousand.
    pub random_type: u32,
    /// Player level bounds, 0 unbounded. The seed has none.
    pub min_level: u32,
    pub max_level: u32,
    pub entries: Vec<DropEntry>,
    pub count_limits: DropCountLimits,
    /// The limit type a roll must pass. `NONE` takes any.
    pub source_type: ItemLimitType,
}

/// Caps on how often the row rolls. `None` caps nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DropCountLimits {
    pub everyday: Option<u32>,
    pub history: Option<u32>,
    pub activity: Option<u32>,
}

impl DropCountLimits {
    /// Such a row is neither checked nor counted.
    pub fn is_unlimited(&self) -> bool {
        [self.everyday, self.history, self.activity]
            .iter()
            .all(Option::is_none)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DropEntry {
    /// An item id, or the id of another drop row.
    pub id: u32,
    pub count: CountRange,
    pub weight: u32,
}

/// `countRange`: `"3"`, `"2;5"` (inclusive) or `"1.4"` (2 at 4000 in ten thousand, else 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CountRange {
    Fixed(u32),
    Uniform(u32, u32),
    Fractional { floor: u32, up_weight: u32 },
}

impl CountRange {
    /// `None` also for a range whose roll would overflow: `"0;4294967295"`, `"4294967295.5"`.
    pub fn parse(text: &str) -> Option<Self> {
        if let Some((low, high)) = text.split_once(';') {
            let (low, high): (u32, u32) = (low.parse().ok()?, high.parse().ok()?);
            high.checked_sub(low)?.checked_add(1)?;

            return Some(Self::Uniform(low, high));
        }

        let Some((floor, fraction)) = text.split_once('.') else {
            return text.parse().ok().map(Self::Fixed);
        };

        if fraction.is_empty()
            || fraction.len() > 4
            || !fraction.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }

        let digits: u32 = fraction.parse().ok()?;
        let up_weight = digits * 10u32.pow(4 - fraction.len() as u32);
        let floor: u32 = floor.parse().ok()?;
        floor.checked_add(1)?;

        Some(Self::Fractional { floor, up_weight })
    }
}

/// The seed's row.
///
/// The `_` fields are read so a typo still fails the load.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub(crate) struct DropFileRow {
    id: DropId,
    random_type: u32,
    #[serde(rename = "dropLevel")]
    _drop_level: u32,
    #[serde(rename = "nodeType")]
    _node_type: u32,
    #[serde(rename = "fallToGround")]
    _fall_to_ground: bool,
    source_type: ItemLimitType,
    everyday_limit: u32,
    history_limit: u32,
    activity_limit: u32,
    min_level: u32,
    max_level: u32,
    drop_vec: Vec<DropFileEntry>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
struct DropFileEntry {
    item_id: u32,
    count_range: String,
    weight: u32,
}

impl Row for DropRow {
    type Key = DropId;
    fn key(&self) -> DropId {
        self.id
    }
}

/// Rows of several overlay files in one table.
///
/// A malformed `countRange` names its file and row.
pub(crate) fn drop_table(
    files: Vec<(&str, Vec<DropFileRow>)>,
) -> Result<Table<DropRow>, PackError> {
    let mut rows = Vec::new();
    let mut first_path = "";
    for (path, file_rows) in files {
        if first_path.is_empty() {
            first_path = path;
        }
        for (row, file_row) in file_rows.into_iter().enumerate() {
            rows.push(drop_row(path, row, file_row)?);
        }
    }

    Table::from_rows(first_path, rows)
}

fn drop_row(path: &str, row: usize, file_row: DropFileRow) -> Result<DropRow, PackError> {
    let mut entries = Vec::with_capacity(file_row.drop_vec.len());
    for entry in file_row.drop_vec {
        let Some(count) = CountRange::parse(&entry.count_range) else {
            return Err(PackError::Invalid {
                path: path.to_owned(),
                row,
                message: format!("countRange {:?} is not a count range", entry.count_range),
            });
        };
        entries.push(DropEntry { id: entry.item_id, count, weight: entry.weight });
    }

    Ok(DropRow {
        id: file_row.id,
        random_type: file_row.random_type,
        min_level: file_row.min_level,
        max_level: file_row.max_level,
        entries,
        count_limits: DropCountLimits {
            everyday: limit(file_row.everyday_limit),
            history: limit(file_row.history_limit),
            activity: limit(file_row.activity_limit),
        },
        source_type: file_row.source_type,
    })
}

/// 0 is none: the pack writes an empty column as 0.
///
/// A 0 cap would forbid every roll.
pub(crate) fn limit(count: u32) -> Option<u32> {
    (count > 0).then_some(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATH: &str = "Server/DropTable.json";

    fn table(json: &str) -> Result<Table<DropRow>, PackError> {
        drop_table(vec![(PATH, serde_json::from_str(json).unwrap())])
    }

    #[test]
    fn a_drop_row_reads_its_entries_and_level_bounds() {
        let drops = table(
            r#"[{"id": 1000000, "randomType": 1, "dropLevel": 0, "nodeType": 1,
                 "fallToGround": true, "sourceType": 22, "everydayLimit": 0, "historyLimit": 0,
                 "activityLimit": 0, "minLevel": 10, "maxLevel": 20,
                 "dropVec": [{"itemId": 100301, "countRange": "1", "weight": 10000}]},
                {"id": 500000, "randomType": 0, "dropLevel": 1, "nodeType": 0, "dropVec": []}]"#,
        )
        .unwrap();
        let row = drops.get(DropId(1000000)).unwrap();
        assert_eq!((row.random_type, row.min_level, row.max_level), (1, 10, 20));
        assert_eq!(
            row.entries,
            [DropEntry {
                id: 100301,
                count: CountRange::Fixed(1),
                weight: 10000
            }]
        );
        assert_eq!(row.source_type, ItemLimitType(22));

        let sub = drops.get(DropId(500000)).unwrap();
        assert_eq!((sub.random_type, sub.min_level, sub.max_level), (0, 0, 0));
        assert!(sub.entries.is_empty());
        assert_eq!(sub.source_type, ItemLimitType::NONE);
    }

    #[test]
    fn a_drop_row_reads_its_count_limits_and_0_as_none() {
        let drops = table(
            r#"[{"id": 21801001, "everydayLimit": 5, "historyLimit": 0, "activityLimit": 1},
                {"id": 1000000, "everydayLimit": 0, "historyLimit": 0, "activityLimit": 0},
                {"id": 500000, "dropVec": []}]"#,
        )
        .unwrap();

        let limited = DropCountLimits {
            everyday: Some(5),
            history: None,
            activity: Some(1),
        };

        assert_eq!(drops.get(DropId(21801001)).unwrap().count_limits, limited);
        for unlimited in [DropId(1000000), DropId(500000)] {
            let limits = drops.get(unlimited).unwrap().count_limits;
            assert_eq!(limits, DropCountLimits::default());
            assert!(limits.is_unlimited());
        }

        assert!(!limited.is_unlimited());
    }

    #[test]
    fn count_ranges_parse_fixed_uniform_and_fractional_forms() {
        assert_eq!(CountRange::parse("200"), Some(CountRange::Fixed(200)));
        assert_eq!(
            CountRange::parse("32;49"),
            Some(CountRange::Uniform(32, 49))
        );

        let fractional = |floor, up_weight| Some(CountRange::Fractional { floor, up_weight });
        assert_eq!(CountRange::parse("1.4"), fractional(1, 4000));
        assert_eq!(CountRange::parse("1.02"), fractional(1, 200));
        assert_eq!(CountRange::parse("2.5556"), fractional(2, 5556));

        let malformed_forms = [
            "",
            "a",
            "1.",
            "1.23456",
            "5;2",
            "1;",
            "-1",
            "1.x",
            "0;4294967295",
            "4294967295.5",
        ];
        for malformed in malformed_forms {
            assert_eq!(CountRange::parse(malformed), None, "{malformed:?}");
        }
    }

    #[test]
    fn a_malformed_count_range_fails_the_load_naming_file_and_row() {
        let error = table(
            r#"[{"id": 1, "dropVec": [{"itemId": 202, "countRange": "1", "weight": 1}]},
                {"id": 2, "dropVec": [{"itemId": 202, "countRange": "lots", "weight": 1}]}]"#,
        )
        .unwrap_err();
        assert_eq!(
            error.to_string(),
            "Server/DropTable.json: row 1: countRange \"lots\" is not a count range"
        );
    }

    #[test]
    fn an_unknown_drop_field_is_refused() {
        let typo = r#"[{"id": 1, "randomTyp": 0}]"#;
        assert!(serde_json::from_str::<Vec<DropFileRow>>(typo).is_err());
    }
}
