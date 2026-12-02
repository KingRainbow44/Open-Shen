use open_shen_types::ItemId;
use serde::Deserialize;

use crate::error::PackError;
use crate::excel::fish::FishRow;
use crate::table::{Row, Table};

/// `{"fishId": 15, "catches": 3, "dropItems": [...]}`, standing in for official `dropIdList`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FishDropRow {
    pub fish_id: u32,
    /// The catches each line's `catches` is a share of.
    pub catches: u32,
    pub drop_items: Vec<FishDropItem>,
}

impl Row for FishDropRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.fish_id
    }
}

/// `{"itemId": 101581, "catches": 1, "min": 1, "max": 2, ...}`: a share of the row's catches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FishDropItem {
    /// The `FishBattleEndRsp` item list number; not read, drops go in `drop_item_list`.
    pub list: u32,
    pub item_id: ItemId,
    pub catches: u32,
    pub min: u32,
    pub max: u32,
}

/// A row for a fish with no fish row, given twice, or with a line out of its share fails.
pub(crate) fn check_fish_drops(
    path: &str,
    rows: Vec<FishDropRow>,
    fish: &Table<FishRow>,
) -> Result<Table<FishDropRow>, PackError> {
    for (row, drop) in rows.iter().enumerate() {
        if let Some(message) = invalid(drop, fish) {
            let path = path.to_owned();
            return Err(PackError::Invalid { path, row, message });
        }
    }

    Table::from_rows(path, rows)
}

fn invalid(drop: &FishDropRow, fish: &Table<FishRow>) -> Option<String> {
    if !fish.contains(drop.fish_id) {
        return Some(format!("fish {} has no fish row", drop.fish_id));
    }
    if drop.catches == 0 {
        return Some("no catches".to_owned());
    }

    drop.drop_items.iter().find_map(|line| {
        let item = line.item_id.0;
        if line.catches == 0 || line.catches > drop.catches {
            return Some(format!(
                "item {item} on {} of {} catches",
                line.catches, drop.catches
            ));
        }
        let reversed = line.min == 0 || line.min > line.max;
        reversed.then(|| format!("item {item} counts {} to {}", line.min, line.max))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATH: &str = "Server/FishDrop.json";

    fn fish() -> Table<FishRow> {
        let row = |id| FishRow {
            id,
            ..FishRow::default()
        };
        Table::from_rows("fish", vec![row(1), row(15)]).unwrap()
    }

    fn drops(json: &str) -> Result<Table<FishDropRow>, PackError> {
        check_fish_drops(PATH, serde_json::from_str(json).unwrap(), &fish())
    }

    #[test]
    fn a_fish_drop_row_reads_its_lines() {
        let json = r#"[{"fishId": 15, "catches": 3, "dropItems": [{"list": 6, "itemId": 101581,
            "catches": 1, "min": 1, "max": 2}]}, {"fishId": 1, "catches": 40, "dropItems": []}]"#;

        let table = drops(json).unwrap();

        let line = FishDropItem {
            list: 6,
            item_id: ItemId(101_581),
            catches: 1,
            min: 1,
            max: 2,
        };
        let row = table.get(15).unwrap();
        assert_eq!(
            (row.catches, row.drop_items.as_slice()),
            (3, [line].as_slice())
        );
        assert!(table.get(1).unwrap().drop_items.is_empty());
    }

    #[test]
    fn fish_drops_may_be_empty_and_refuse_an_unknown_field() {
        let unknown = r#"[{"fishId": 1, "catches": 1, "dropItems": [], "poolId": 2}]"#;

        let unknown = serde_json::from_str::<Vec<FishDropRow>>(unknown).unwrap_err();

        assert!(drops("[]").unwrap().is_empty());
        assert!(unknown.to_string().contains("unknown field"), "{unknown}");
    }

    #[test]
    fn a_fish_drop_for_an_unknown_fish_or_given_twice_fails_the_load() {
        let unknown = r#"[{"fishId": 1, "catches": 1, "dropItems": []},
            {"fishId": 99, "catches": 1, "dropItems": []}]"#;
        let twice = r#"[{"fishId": 1, "catches": 1, "dropItems": []},
            {"fishId": 1, "catches": 2, "dropItems": []}]"#;

        let unknown = drops(unknown).unwrap_err();
        let twice = drops(twice).unwrap_err();

        assert!(
            matches!(unknown, PackError::Invalid { row: 1, .. }),
            "{unknown}"
        );
        assert!(unknown.to_string().contains("99"), "{unknown}");
        assert!(matches!(twice, PackError::DuplicateKey { .. }), "{twice}");
    }

    #[test]
    fn a_line_out_of_its_rows_catches_or_with_a_bad_count_fails_the_load() {
        let row = |catches, line_catches, min, max| {
            format!(
                r#"[{{"fishId": 15, "catches": {catches}, "dropItems": [{{"list": 6,
                "itemId": 101581, "catches": {line_catches}, "min": {min}, "max": {max}}}]}}]"#
            )
        };

        let failed = [
            row(0, 0, 1, 1),
            row(3, 0, 1, 1),
            row(3, 4, 1, 1),
            row(3, 1, 0, 1),
            row(3, 1, 2, 1),
        ]
        .map(|json| drops(&json).is_err());

        assert_eq!(failed, [true; 5]);
        assert!(drops(&row(3, 3, 1, 1)).is_ok());
    }
}
