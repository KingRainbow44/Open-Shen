use std::collections::BTreeSet;
use std::ops::RangeInclusive;

use open_shen_types::ItemId;
use serde::Deserialize;

use crate::area::FISH_DROP_OVERLAY;
use crate::error::PackError;
use crate::excel::fish::{FishPoolRow, FishRow};
use crate::formula::drop::{is_item, reachable_items};
use crate::load::ResourcePack;
use crate::table::{Row, Table};

/// Official 3.4's fish; their empty `dropIdList` is official, so they take no row.
const OFFICIAL_FISH: [RangeInclusive<u32>; 3] = [1..=18, 20..=29, 1001..=1029];

/// `{"fishId": 1050, "catches": 4, "dropItems": [...]}`, standing in for official `dropIdList`.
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

/// `{"itemId": 300, "catches": 1, "min": 1, "max": 2, ...}`: a share of the row's catches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FishDropItem {
    /// Kept for the format; not read.
    pub list: u32,
    pub item_id: ItemId,
    pub catches: u32,
    pub min: u32,
    pub max: u32,
}

/// A row for a fish with no fish row or a 3.4 fish, given twice, or a line out of its share fails.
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
    if OFFICIAL_FISH
        .iter()
        .any(|range| range.contains(&drop.fish_id))
    {
        return Some(format!(
            "fish {} is a 3.4 fish, which drops nothing",
            drop.fish_id
        ));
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

/// An unknown item, or one a pool stocking the fish drops too (a catch pays both), fails.
pub(crate) fn check_fish_drop_items(pack: &ResourcePack) -> Result<(), PackError> {
    for drop in pack.gadget().fish_drops.iter() {
        let pool_items = pool_items(pack, drop.fish_id);
        for line in &drop.drop_items {
            let item = line.item_id.0;
            let message = if !is_item(pack, item) {
                format!("item {item} does not exist")
            } else if pool_items.contains(&line.item_id) {
                format!("item {item} is also a drop of a pool stocking the fish")
            } else {
                continue;
            };
            return Err(PackError::Entry {
                path: FISH_DROP_OVERLAY.to_owned(),
                key: drop.fish_id.to_string(),
                message,
            });
        }
    }

    Ok(())
}

/// What the drops of every pool whose stocks hold the fish, less those excluding it, can give.
fn pool_items(pack: &ResourcePack, fish_id: u32) -> BTreeSet<ItemId> {
    let gadget = pack.gadget();
    let stocks_fish = |pool: &FishPoolRow| {
        let mut stocks = pool.stock_list.iter();
        let stocked = stocks.any(|&stock| {
            let stock = gadget.fish_stocks.get(stock);
            stock.is_some_and(|stock| stock.fish_weight.contains_key(&fish_id))
        });
        stocked && !pool.exclude_fish.contains(&fish_id)
    };

    let mut items = BTreeSet::new();
    for pool in gadget.fish_pools.iter().filter(|pool| stocks_fish(pool)) {
        for &drop in &pool.drop_id_list {
            items.extend(reachable_items(pack, drop));
        }
    }

    items
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_types::DropId;

    use super::*;
    use crate::area::{DropTables, GadgetTables, ItemTables, WeaponTables};
    use crate::excel::fish::FishStockRow;
    use crate::excel::item::MaterialRow;
    use crate::server::drop::{CountRange, DropEntry, DropRow};

    const PATH: &str = "Server/FishDrop.json";
    const OLD_FISH: u32 = 1;
    const FISH: u32 = 1050;
    const OTHER_FISH: u32 = 1051;
    const POOL_ITEM: u32 = 300;
    const FREE_ITEM: u32 = 301;
    const OTHER_POOL_ITEM: u32 = 303;
    const POOL_DROP: DropId = DropId(9001);
    const OTHER_POOL_DROP: DropId = DropId(9002);

    fn fish() -> Table<FishRow> {
        let row = |id| FishRow {
            id,
            ..FishRow::default()
        };
        Table::from_rows("fish", vec![row(OLD_FISH), row(FISH), row(OTHER_FISH)]).unwrap()
    }

    fn drops(json: &str) -> Result<Table<FishDropRow>, PackError> {
        check_fish_drops(PATH, serde_json::from_str(json).unwrap(), &fish())
    }

    fn line(item_id: u32) -> FishDropItem {
        FishDropItem {
            list: 6,
            item_id: ItemId(item_id),
            catches: 1,
            min: 1,
            max: 2,
        }
    }

    #[test]
    fn a_fish_drop_row_reads_its_lines() {
        let json = r#"[{"fishId": 1050, "catches": 4, "dropItems": [{"list": 6, "itemId": 300,
            "catches": 1, "min": 1, "max": 2}]}, {"fishId": 1051, "catches": 40,
            "dropItems": []}]"#;

        let table = drops(json).unwrap();

        let row = table.get(FISH).unwrap();
        assert_eq!(
            (row.catches, row.drop_items.as_slice()),
            (4, [line(POOL_ITEM)].as_slice())
        );
        assert!(table.get(OTHER_FISH).unwrap().drop_items.is_empty());
    }

    #[test]
    fn fish_drops_may_be_empty_and_refuse_an_unknown_field() {
        let unknown = r#"[{"fishId": 1050, "catches": 1, "dropItems": [], "poolId": 2}]"#;

        let unknown = serde_json::from_str::<Vec<FishDropRow>>(unknown).unwrap_err();

        assert!(drops("[]").unwrap().is_empty());
        assert!(unknown.to_string().contains("unknown field"), "{unknown}");
    }

    #[test]
    fn a_fish_drop_for_an_unknown_fish_or_given_twice_fails_the_load() {
        let unknown = r#"[{"fishId": 1050, "catches": 1, "dropItems": []},
            {"fishId": 99, "catches": 1, "dropItems": []}]"#;
        let twice = r#"[{"fishId": 1050, "catches": 1, "dropItems": []},
            {"fishId": 1050, "catches": 2, "dropItems": []}]"#;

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
    fn a_fish_drop_for_a_3_4_fish_fails_the_load() {
        let old = r#"[{"fishId": 1050, "catches": 1, "dropItems": []},
            {"fishId": 1, "catches": 1, "dropItems": []}]"#;

        let old = drops(old).unwrap_err();

        assert!(matches!(old, PackError::Invalid { row: 1, .. }), "{old}");
        assert_eq!(OFFICIAL_FISH.map(Iterator::count).iter().sum::<usize>(), 57);
    }

    #[test]
    fn a_line_out_of_its_rows_catches_or_with_a_bad_count_fails_the_load() {
        let row = |catches, line_catches, min, max| {
            format!(
                r#"[{{"fishId": 1050, "catches": {catches}, "dropItems": [{{"list": 6,
                "itemId": 300, "catches": {line_catches}, "min": {min}, "max": {max}}}]}}]"#
            )
        };

        let failed = [
            row(0, 0, 1, 1),
            row(4, 0, 1, 1),
            row(4, 5, 1, 1),
            row(4, 1, 0, 1),
            row(4, 1, 2, 1),
        ]
        .map(|json| drops(&json).is_err());

        assert_eq!(failed, [true; 5]);
        assert!(drops(&row(4, 4, 1, 1)).is_ok());
    }

    /// Pool 1 stocks `FISH`, dropping `POOL_ITEM`; pool 2 `OTHER_FISH` but not `FISH`, dropping
    /// `OTHER_POOL_ITEM`.
    fn pack(fish_drops: Vec<FishDropRow>) -> ResourcePack {
        let stock = |id, fish: u32| FishStockRow {
            id,
            fish_weight: BTreeMap::from([(fish, 100)]),
            ..FishStockRow::default()
        };
        let pools = vec![
            FishPoolRow {
                id: 1,
                stock_list: vec![10],
                drop_id_list: vec![DropId(0), POOL_DROP],
                ..FishPoolRow::default()
            },
            FishPoolRow {
                id: 2,
                stock_list: vec![20, 21],
                drop_id_list: vec![OTHER_POOL_DROP],
                exclude_fish: vec![FISH],
                ..FishPoolRow::default()
            },
        ];
        let stocks = vec![stock(10, FISH), stock(20, OTHER_FISH), stock(21, FISH)];
        let material = |id| MaterialRow {
            id: ItemId(id),
            ..MaterialRow::default()
        };
        let pool_drop = |id, item| DropRow {
            id,
            entries: vec![DropEntry {
                id: item,
                count: CountRange::Fixed(1),
                weight: 1,
            }],
            ..DropRow::default()
        };
        let pool_drops = vec![
            pool_drop(POOL_DROP, POOL_ITEM),
            pool_drop(OTHER_POOL_DROP, OTHER_POOL_ITEM),
        ];
        let materials = Vec::from([POOL_ITEM, FREE_ITEM, OTHER_POOL_ITEM].map(material));

        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_gadget(GadgetTables {
            fish_pools: Table::from_rows("pools", pools).unwrap(),
            fish_stocks: Table::from_rows("stocks", stocks).unwrap(),
            fish_drops: Table::from_rows(PATH, fish_drops).unwrap(),
            ..GadgetTables::default()
        });
        pack.set_item(ItemTables {
            materials: Table::from_rows("materials", materials).unwrap(),
            ..ItemTables::default()
        });
        pack.set_weapon(WeaponTables::default());
        pack.set_drops(DropTables {
            drops: Table::from_rows("Server/DropTable.json", pool_drops).unwrap(),
            ..DropTables::default()
        });
        pack
    }

    fn row(fish_id: u32, item: u32) -> FishDropRow {
        FishDropRow {
            fish_id,
            catches: 1,
            drop_items: vec![line(FREE_ITEM), line(item)],
        }
    }

    #[test]
    fn a_fish_drop_line_paying_a_pool_drop_of_its_fish_fails_the_load() {
        let error = check_fish_drop_items(&pack(vec![row(FISH, POOL_ITEM)])).unwrap_err();

        assert!(
            matches!(&error, PackError::Entry { key, .. } if key == "1050"),
            "{error}"
        );
        assert!(error.to_string().contains("300"), "{error}");
    }

    #[test]
    fn a_drop_of_a_pool_not_stocking_the_fish_may_be_a_fish_drop() {
        let excluded = check_fish_drop_items(&pack(vec![row(FISH, OTHER_POOL_ITEM)]));
        let unstocked = check_fish_drop_items(&pack(vec![row(OTHER_FISH, POOL_ITEM)]));
        let stocked = check_fish_drop_items(&pack(vec![row(OTHER_FISH, OTHER_POOL_ITEM)]));

        assert!(excluded.is_ok(), "{excluded:?}");
        assert!(unstocked.is_ok(), "{unstocked:?}");
        assert!(stocked.is_err());
    }

    #[test]
    fn a_fish_drop_line_paying_an_unknown_item_fails_the_load() {
        let error = check_fish_drop_items(&pack(vec![row(FISH, 302)])).unwrap_err();

        assert!(error.to_string().contains("302"), "{error}");
    }
}
