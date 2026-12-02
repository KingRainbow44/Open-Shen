//! Official 3.4 `DropUtils::processDropNode` over the drop overlay.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use open_shen_types::{DropId, ItemCount, ItemId};
use tracing::warn;

use crate::excel::item::{ItemUseOp, MaterialRow};
use crate::load::ResourcePack;
use crate::server::drop::{CountRange, DropEntry, DropRow};
use crate::table::Table;

const MAX_ROLL_COUNT: u32 = 100;
const MAX_NODE_COUNT: u32 = 99;
/// Pops, and queue length, before a roll stops; also what ends a cycle at runtime.
const NODE_BUDGET: usize = 999;
const RANDOM_BY_WEIGHT: u32 = 0;
const RANDOM_EACH: u32 = 1;
const EACH_WEIGHT_TOTAL: u32 = 10_000;

/// Official `processDropNode`'s -1 cases; the whole roll is lost, as official drops nothing.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum DropError {
    #[error("drop {drop}: count {count} is outside 1 to {MAX_ROLL_COUNT}")]
    RootCount { drop: DropId, count: u32 },
    #[error("drop {drop}: {id} is neither an item nor a drop row")]
    Unknown { drop: DropId, id: u32 },
    #[error("drop {drop}: node {id} count {count} is outside 1 to {MAX_NODE_COUNT}")]
    NodeCount { drop: DropId, id: u32, count: u32 },
    #[error("drop {drop}: node {id} has random type {random_type}")]
    RandomType {
        drop: DropId,
        id: u32,
        random_type: u32,
    },
}

/// Every item id under `drop` whatever the weights and levels; ids with no row are skipped.
pub fn reachable_items(pack: &ResourcePack, drop: DropId) -> BTreeSet<ItemId> {
    let mut items = BTreeSet::new();
    let mut seen = BTreeSet::from([drop.0]);
    let mut pending = vec![drop.0];
    while let Some(id) = pending.pop() {
        if is_item(pack, id) {
            items.insert(ItemId(id));
            continue;
        }
        let Some(row) = pack.drops().drops.get(DropId(id)) else {
            continue;
        };
        for entry in &row.entries {
            if seen.insert(entry.id) {
                pending.push(entry.id);
            }
        }
    }
    items
}

/// Official `checkGrantDropItems`' lines: an item once, else the drop's `max_drop_item_map`.
pub fn max_items(pack: &ResourcePack, drop: DropId) -> Vec<ItemCount> {
    if is_item(pack, drop.0) {
        return vec![ItemCount {
            item: ItemId(drop.0),
            count: 1,
        }];
    }

    let most = max_of(pack, drop.0, &mut BTreeMap::new());
    most.into_iter()
        .map(|(item, count)| ItemCount { item, count })
        .collect()
}

/// Official `rewriteMaxDropItemMap`: a weighted row keeps each item's largest pick, levels ignored.
fn max_of(
    pack: &ResourcePack,
    id: u32,
    memo: &mut BTreeMap<u32, BTreeMap<ItemId, u32>>,
) -> BTreeMap<ItemId, u32> {
    if let Some(most) = memo.get(&id) {
        return most.clone();
    }
    // Seeded empty so a cycle the load let through ends here.
    memo.insert(id, BTreeMap::new());

    let mut most: BTreeMap<ItemId, u32> = BTreeMap::new();
    let drops = &pack.drops().drops;
    let row = drops.get(DropId(id));
    let independent = row.is_some_and(|row| row.random_type == RANDOM_EACH);
    let entries = row
        .filter(|row| [RANDOM_BY_WEIGHT, RANDOM_EACH].contains(&row.random_type))
        .map_or(&[][..], |row| &row.entries);
    for entry in entries.iter().filter(|entry| entry.weight > 0) {
        let node_max = max_count(entry.count);
        if !drops.contains(DropId(entry.id)) {
            let held = most.entry(ItemId(entry.id)).or_default();
            *held = (*held).max(node_max);
            continue;
        }
        for (item, count) in max_of(pack, entry.id, memo) {
            let count = count.saturating_mul(node_max);
            let held = most.entry(item).or_default();
            *held = if independent {
                held.saturating_add(count)
            } else {
                (*held).max(count)
            };
        }
    }
    memo.insert(id, most.clone());

    most
}

/// Ids a walk reaches again while still under them, official `checkIsDropTreeHasLoop`'s refusal.
pub fn cycles(drops: &Table<DropRow>, materials: &Table<MaterialRow>) -> BTreeSet<u32> {
    let children = |id: u32| loop_children(drops, materials, id);
    let mut closing = BTreeSet::new();
    let mut done = BTreeSet::new();
    for root in drops.iter() {
        if done.contains(&root.id.0) {
            continue;
        }

        let mut path = vec![(root.id.0, children(root.id.0), 0)];
        let mut on_path = BTreeSet::from([root.id.0]);
        while let Some((id, next, at)) = path.last_mut() {
            let Some(&child) = next.get(*at) else {
                on_path.remove(id);
                done.insert(*id);
                path.pop();
                continue;
            };
            *at += 1;

            if on_path.contains(&child) {
                closing.insert(child);
            } else if !done.contains(&child) {
                on_path.insert(child);
                path.push((child, children(child), 0));
            }
        }
    }

    closing
}

/// Official's loop check: a material only by its chest drops, then entries that can roll.
fn loop_children(drops: &Table<DropRow>, materials: &Table<MaterialRow>, id: u32) -> Vec<u32> {
    if let Some(material) = materials.get(ItemId(id)) {
        return material
            .item_use
            .iter()
            .filter(|item_use| item_use.use_op == ItemUseOp::OpenRandomChest)
            .filter_map(|item_use| item_use.use_param.first()?.parse().ok())
            .collect();
    }

    let Some(row) = drops.get(DropId(id)) else {
        return Vec::new();
    };
    row.entries
        .iter()
        .filter(|entry| entry.weight > 0 && max_count(entry.count) > 0)
        .map(|entry| entry.id)
        .collect()
}

fn max_count(range: CountRange) -> u32 {
    match range {
        CountRange::Fixed(count) | CountRange::Uniform(_, count) => count,
        // Official counts any decimal as floor plus one, `"0.0"` included.
        CountRange::Fractional { floor, .. } => floor + 1,
    }
}

/// Items in id order; `below(n)` must be uniform in `0..n`. Needs the Item, Weapon and Drop areas.
pub fn roll(
    pack: &ResourcePack,
    drop: DropId,
    count: u32,
    player_level: u32,
    below: &mut dyn FnMut(u32) -> u32,
) -> Result<Vec<ItemCount>, DropError> {
    if !(1..=MAX_ROLL_COUNT).contains(&count) {
        return Err(DropError::RootCount { drop, count });
    }
    let mut dropped: BTreeMap<ItemId, u32> = BTreeMap::new();
    let mut queue = VecDeque::from([(drop.0, count)]);
    let mut pops = 0;
    while let Some((id, count)) = queue.pop_front() {
        pops += 1;
        if pops > NODE_BUDGET || queue.len() > NODE_BUDGET {
            warn!("drop {drop}: stopped past {NODE_BUDGET} nodes, keeping what was rolled");
            break;
        }
        if is_item(pack, id) {
            let held = dropped.entry(ItemId(id)).or_default();
            *held = held.saturating_add(count);
            continue;
        }
        let Some(row) = pack.drops().drops.get(DropId(id)) else {
            return Err(DropError::Unknown { drop, id });
        };
        if !(1..=MAX_NODE_COUNT).contains(&count) {
            return Err(DropError::NodeCount { drop, id, count });
        }
        if !holds_level(row, player_level) {
            continue;
        }
        if count > 1 {
            queue.push_back((id, count - 1));
        }
        let kept: Vec<&DropEntry> = match row.random_type {
            RANDOM_BY_WEIGHT => pick_by_weight(pack, row, player_level, below)
                .into_iter()
                .collect(),
            RANDOM_EACH => row
                .entries
                .iter()
                .filter(|entry| below(EACH_WEIGHT_TOTAL) < entry.weight)
                .collect(),
            random_type => {
                return Err(DropError::RandomType {
                    drop,
                    id,
                    random_type,
                });
            }
        };
        for entry in kept {
            let count = entry_count(entry.count, below);
            if count > 0 {
                queue.push_back((entry.id, count));
            }
        }
    }
    Ok(dropped
        .into_iter()
        .map(|(item, count)| ItemCount { item, count })
        .collect())
}

pub(crate) fn is_item(pack: &ResourcePack, id: u32) -> bool {
    let item = pack.item();
    item.materials.contains(ItemId(id))
        || item.reliquaries.contains(ItemId(id))
        || item.furniture.contains(ItemId(id))
        || pack.weapon().weapons.contains(ItemId(id))
}

fn holds_level(row: &DropRow, player_level: u32) -> bool {
    (row.min_level == 0 || player_level >= row.min_level)
        && (row.max_level == 0 || player_level <= row.max_level)
}

/// Official `checkChildDropNode`: an item, or a drop row with entries that holds the level.
fn is_live_child(pack: &ResourcePack, entry: &DropEntry, player_level: u32) -> bool {
    if is_item(pack, entry.id) {
        return true;
    }
    pack.drops()
        .drops
        .get(DropId(entry.id))
        .is_some_and(|row| !row.entries.is_empty() && holds_level(row, player_level))
}

fn pick_by_weight<'a>(
    pack: &ResourcePack,
    row: &'a DropRow,
    player_level: u32,
    below: &mut dyn FnMut(u32) -> u32,
) -> Option<&'a DropEntry> {
    let live: Vec<&DropEntry> = row
        .entries
        .iter()
        .filter(|entry| is_live_child(pack, entry, player_level))
        .collect();
    let total = live
        .iter()
        .fold(0u32, |total, entry| total.saturating_add(entry.weight));
    if total == 0 {
        return None;
    }
    let mut draw = below(total) + 1;
    for entry in live {
        if draw <= entry.weight {
            return Some(entry);
        }
        draw -= entry.weight;
    }
    None
}

fn entry_count(range: CountRange, below: &mut dyn FnMut(u32) -> u32) -> u32 {
    match range {
        CountRange::Fixed(count) => count,
        CountRange::Uniform(low, high) => low + below(high - low + 1),
        CountRange::Fractional { floor, up_weight } => {
            if below(EACH_WEIGHT_TOTAL) < up_weight {
                floor + 1
            } else {
                floor
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::ItemType;

    use super::*;
    use crate::area::{DropTables, ItemTables, WeaponTables};
    use crate::excel::item::{FurnitureRow, ItemUse, ReliquaryRow};
    use crate::excel::weapon::WeaponRow;

    const MORA: u32 = 202;
    const ORE: u32 = 104011;
    const FINE_ORE: u32 = 104012;
    const BLADE: u32 = 11101;
    const RELIC: u32 = 71514;
    const CHAIR: u32 = 371101;

    fn entry(id: u32, count: CountRange, weight: u32) -> DropEntry {
        DropEntry { id, count, weight }
    }

    fn fixed(id: u32, count: u32, weight: u32) -> DropEntry {
        entry(id, CountRange::Fixed(count), weight)
    }

    fn row(id: u32, random_type: u32, entries: Vec<DropEntry>) -> DropRow {
        DropRow {
            id: DropId(id),
            random_type,
            entries,
            ..DropRow::default()
        }
    }

    fn pack(drops: Vec<DropRow>) -> ResourcePack {
        let material = |id, item_type| MaterialRow {
            id: ItemId(id),
            item_type,
            stack_limit: 9999,
            use_on_gain: false,
            ..MaterialRow::default()
        };
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_item(ItemTables {
            materials: Table::from_rows(
                "MaterialExcelConfigData.json",
                vec![
                    material(MORA, ItemType::Virtual),
                    material(ORE, ItemType::Material),
                    material(FINE_ORE, ItemType::Material),
                ],
            )
            .unwrap(),
            reliquaries: Table::from_rows(
                "ReliquaryExcelConfigData.json",
                vec![ReliquaryRow {
                    id: ItemId(RELIC),
                    ..ReliquaryRow::default()
                }],
            )
            .unwrap(),
            furniture: Table::from_rows(
                "HomeWorldFurnitureExcelConfigData.json",
                vec![FurnitureRow {
                    id: ItemId(CHAIR),
                    ..FurnitureRow::default()
                }],
            )
            .unwrap(),
            ..ItemTables::default()
        });
        pack.set_weapon(WeaponTables {
            weapons: Table::from_rows(
                "WeaponExcelConfigData.json",
                vec![WeaponRow {
                    id: ItemId(BLADE),
                    ..WeaponRow::default()
                }],
            )
            .unwrap(),
            ..WeaponTables::default()
        });
        pack.set_drops(DropTables {
            drops: Table::from_rows("Server/DropTable.json", drops).unwrap(),
            ..DropTables::default()
        });
        pack
    }

    /// Answers each `below(n)` from `draws` in order and records every `n` asked.
    struct Script {
        draws: VecDeque<u32>,
        asked: Vec<u32>,
    }

    impl Script {
        fn new(draws: &[u32]) -> Self {
            Self {
                draws: draws.iter().copied().collect(),
                asked: Vec::new(),
            }
        }

        fn roll(
            &mut self,
            pack: &ResourcePack,
            drop: u32,
            count: u32,
            level: u32,
        ) -> Result<Vec<ItemCount>, DropError> {
            let mut below = |n: u32| {
                self.asked.push(n);
                let draw = self.draws.pop_front().expect("a scripted draw left");
                assert!(draw < n, "draw {draw} is not below {n}");
                draw
            };
            roll(pack, DropId(drop), count, level, &mut below)
        }
    }

    fn items(list: &[(u32, u32)]) -> Result<Vec<ItemCount>, DropError> {
        Ok(list
            .iter()
            .map(|&(item, count)| ItemCount {
                item: ItemId(item),
                count,
            })
            .collect())
    }

    #[test]
    fn a_weighted_drop_picks_exactly_one_entry_by_weight() {
        let pack = pack(vec![row(
            1,
            RANDOM_BY_WEIGHT,
            vec![fixed(MORA, 100, 30), fixed(ORE, 2, 70)],
        )]);

        let mut first = Script::new(&[29]);
        assert_eq!(first.roll(&pack, 1, 1, 1), items(&[(MORA, 100)]));
        assert_eq!(first.asked, [100]);
        let mut second = Script::new(&[30]);
        assert_eq!(second.roll(&pack, 1, 1, 1), items(&[(ORE, 2)]));
    }

    #[test]
    fn a_furniture_entry_is_an_item_in_the_roll() {
        let pack = pack(vec![
            row(
                1,
                RANDOM_BY_WEIGHT,
                vec![fixed(MORA, 1, 1), fixed(CHAIR, 1, 1)],
            ),
            row(2, RANDOM_EACH, vec![fixed(CHAIR, 1, EACH_WEIGHT_TOTAL)]),
        ]);

        let mut weighted = Script::new(&[1]);
        assert_eq!(weighted.roll(&pack, 1, 1, 1), items(&[(CHAIR, 1)]));
        assert_eq!(weighted.asked, [2]);
        assert_eq!(Script::new(&[0]).roll(&pack, 2, 1, 1), items(&[(CHAIR, 1)]));
    }

    #[test]
    fn a_weighted_drop_leaves_out_entries_outside_the_player_level() {
        let high = DropRow {
            min_level: 30,
            ..row(3, RANDOM_EACH, vec![fixed(FINE_ORE, 1, EACH_WEIGHT_TOTAL)])
        };
        let pack = pack(vec![
            row(
                1,
                RANDOM_BY_WEIGHT,
                vec![fixed(3, 1, 50), fixed(ORE, 1, 50)],
            ),
            high,
        ]);

        let mut low = Script::new(&[0]);
        assert_eq!(low.roll(&pack, 1, 1, 20), items(&[(ORE, 1)]));
        assert_eq!(low.asked, [50]);
        let mut at_level = Script::new(&[0, 0]);
        assert_eq!(at_level.roll(&pack, 1, 1, 30), items(&[(FINE_ORE, 1)]));
        assert_eq!(at_level.asked, [100, EACH_WEIGHT_TOTAL]);
    }

    #[test]
    fn a_drop_row_outside_the_player_level_drops_nothing() {
        let capped = DropRow {
            max_level: 10,
            ..row(1, RANDOM_EACH, vec![fixed(ORE, 1, EACH_WEIGHT_TOTAL)])
        };
        let pack = pack(vec![capped]);
        assert_eq!(Script::new(&[]).roll(&pack, 1, 1, 11), items(&[]));
        assert_eq!(Script::new(&[0]).roll(&pack, 1, 1, 10), items(&[(ORE, 1)]));
    }

    #[test]
    fn an_independent_drop_keeps_each_entry_at_its_weight_out_of_ten_thousand() {
        let pack = pack(vec![row(
            1,
            RANDOM_EACH,
            vec![
                fixed(MORA, 50, 2500),
                fixed(ORE, 1, 2500),
                fixed(BLADE, 1, 0),
            ],
        )]);

        let mut script = Script::new(&[2499, 2500, 0]);
        assert_eq!(script.roll(&pack, 1, 1, 1), items(&[(MORA, 50)]));
        assert_eq!(script.asked, [EACH_WEIGHT_TOTAL; 3]);
    }

    #[test]
    fn a_drop_entry_naming_another_drop_queues_it_with_the_rolled_count() {
        let pack = pack(vec![
            row(
                1,
                RANDOM_EACH,
                vec![entry(2, CountRange::Uniform(2, 3), 10_000)],
            ),
            row(
                2,
                RANDOM_BY_WEIGHT,
                vec![fixed(ORE, 1, 1), fixed(RELIC, 1, 1)],
            ),
        ]);

        let mut script = Script::new(&[0, 1, 0, 1, 1]);
        assert_eq!(script.roll(&pack, 1, 1, 1), items(&[(RELIC, 2), (ORE, 1)]));
        assert_eq!(script.asked, [EACH_WEIGHT_TOTAL, 2, 2, 2, 2]);
    }

    #[test]
    fn a_drop_count_above_one_rolls_the_drop_that_many_times() {
        let pack = pack(vec![row(
            1,
            RANDOM_BY_WEIGHT,
            vec![fixed(MORA, 10, 1), fixed(BLADE, 1, 1)],
        )]);

        let mut script = Script::new(&[0, 1, 0]);
        assert_eq!(
            script.roll(&pack, 1, 3, 1),
            items(&[(MORA, 20), (BLADE, 1)])
        );
        assert_eq!(script.asked, [2, 2, 2]);
    }

    #[test]
    fn an_unknown_drop_id_ends_the_roll_with_an_error() {
        let pack = pack(vec![row(
            1,
            RANDOM_EACH,
            vec![fixed(MORA, 1, 10_000), fixed(9, 1, 10_000)],
        )]);
        let missing = DropError::Unknown {
            drop: DropId(404),
            id: 404,
        };
        assert_eq!(Script::new(&[]).roll(&pack, 404, 1, 1), Err(missing));
        let dangling = DropError::Unknown {
            drop: DropId(1),
            id: 9,
        };
        assert_eq!(Script::new(&[0, 0]).roll(&pack, 1, 1, 1), Err(dangling));
    }

    #[test]
    fn a_count_outside_one_to_one_hundred_ends_the_roll_with_an_error() {
        let pack = pack(vec![row(1, RANDOM_EACH, vec![fixed(MORA, 1, 10_000)])]);
        for count in [0, 101] {
            let error = DropError::RootCount {
                drop: DropId(1),
                count,
            };
            assert_eq!(Script::new(&[]).roll(&pack, 1, count, 1), Err(error));
        }
    }

    #[test]
    fn a_node_count_outside_one_to_ninety_nine_ends_the_roll_with_an_error() {
        let pack = pack(vec![
            row(1, RANDOM_EACH, vec![fixed(2, 100, 10_000)]),
            row(2, RANDOM_EACH, vec![fixed(ORE, 1, 10_000)]),
        ]);
        let error = DropError::NodeCount {
            drop: DropId(1),
            id: 2,
            count: 100,
        };
        assert_eq!(Script::new(&[0]).roll(&pack, 1, 1, 1), Err(error));
    }

    #[test]
    fn an_unknown_random_type_ends_the_roll_with_an_error() {
        let pack = pack(vec![
            row(
                1,
                RANDOM_EACH,
                vec![fixed(MORA, 5, 10_000), fixed(2, 1, 10_000)],
            ),
            row(2, 7, vec![fixed(ORE, 1, 10_000)]),
        ]);
        let error = DropError::RandomType {
            drop: DropId(1),
            id: 2,
            random_type: 7,
        };
        assert_eq!(Script::new(&[0, 0]).roll(&pack, 1, 1, 1), Err(error));
    }

    #[test]
    fn a_fractional_count_range_rounds_up_with_its_fraction_out_of_ten_thousand() {
        let range = CountRange::Fractional {
            floor: 1,
            up_weight: 4000,
        };
        let pack = pack(vec![row(1, RANDOM_EACH, vec![entry(ORE, range, 10_000)])]);

        let mut up = Script::new(&[0, 3999]);
        assert_eq!(up.roll(&pack, 1, 1, 1), items(&[(ORE, 2)]));
        assert_eq!(up.asked, [EACH_WEIGHT_TOTAL, EACH_WEIGHT_TOTAL]);
        assert_eq!(
            Script::new(&[0, 4000]).roll(&pack, 1, 1, 1),
            items(&[(ORE, 1)])
        );
    }

    #[test]
    fn a_semicolon_count_range_is_uniform_and_inclusive() {
        let pack = pack(vec![row(
            1,
            RANDOM_EACH,
            vec![entry(MORA, CountRange::Uniform(32, 49), 10_000)],
        )]);

        let mut lowest = Script::new(&[0, 0]);
        assert_eq!(lowest.roll(&pack, 1, 1, 1), items(&[(MORA, 32)]));
        assert_eq!(lowest.asked, [EACH_WEIGHT_TOTAL, 18]);
        assert_eq!(
            Script::new(&[0, 17]).roll(&pack, 1, 1, 1),
            items(&[(MORA, 49)])
        );
    }

    #[test]
    fn a_zero_count_queues_nothing() {
        let pack = pack(vec![row(1, RANDOM_EACH, vec![fixed(MORA, 0, 10_000)])]);
        assert_eq!(Script::new(&[0]).roll(&pack, 1, 1, 1), items(&[]));
    }

    #[test]
    fn a_drop_cycle_stops_at_the_node_budget() {
        let pack = pack(vec![row(
            1,
            RANDOM_EACH,
            vec![fixed(MORA, 1, 10_000), fixed(1, 1, 10_000)],
        )]);
        let mut below = |_| 0;
        let rolled = roll(&pack, DropId(1), 1, 1, &mut below).unwrap();
        assert_eq!(rolled.len(), 1);
        assert_eq!(rolled[0].item, ItemId(MORA));
        assert!((400..=NODE_BUDGET as u32).contains(&rolled[0].count));
    }

    #[test]
    fn reachable_items_walks_every_entry_whatever_the_weight_level_or_cycle() {
        let capped = DropRow {
            max_level: 1,
            ..row(
                3,
                RANDOM_BY_WEIGHT,
                vec![fixed(RELIC, 1, 0), fixed(1, 1, 1)],
            )
        };
        let pack = pack(vec![
            row(1, RANDOM_EACH, vec![fixed(MORA, 1, 0), fixed(2, 1, 10_000)]),
            row(
                2,
                RANDOM_BY_WEIGHT,
                vec![fixed(ORE, 1, 1), fixed(3, 1, 1), fixed(CHAIR, 1, 1)],
            ),
            capped,
        ]);
        let reachable = reachable_items(&pack, DropId(1));
        assert_eq!(
            reachable.into_iter().collect::<Vec<_>>(),
            [ItemId(MORA), ItemId(RELIC), ItemId(ORE), ItemId(CHAIR)]
        );
        assert!(reachable_items(&pack, DropId(404)).is_empty());
    }

    #[test]
    fn max_items_takes_the_largest_pick_of_a_weighted_row_and_sums_an_independent_one() {
        let pack = pack(vec![
            row(
                1,
                RANDOM_EACH,
                vec![fixed(2, 2, 1), fixed(3, 1, 1), fixed(MORA, 5, 0)],
            ),
            row(
                2,
                RANDOM_BY_WEIGHT,
                vec![
                    fixed(ORE, 3, 1),
                    entry(ORE, CountRange::Uniform(1, 4), 1),
                    entry(
                        MORA,
                        CountRange::Fractional {
                            floor: 1,
                            up_weight: 1,
                        },
                        1,
                    ),
                ],
            ),
            row(
                3,
                RANDOM_BY_WEIGHT,
                vec![fixed(ORE, 1, 1), fixed(MORA, 10, 1)],
            ),
        ]);

        let most = max_items(&pack, DropId(1));

        assert_eq!(most, items(&[(MORA, 14), (ORE, 9)]).unwrap());
    }

    #[test]
    fn max_items_of_an_item_is_one_of_it_and_of_an_unknown_id_nothing() {
        let pack = pack(vec![row(1, 7, vec![fixed(ORE, 1, 1)])]);

        assert_eq!(max_items(&pack, DropId(ORE)), items(&[(ORE, 1)]).unwrap());
        assert!(max_items(&pack, DropId(404)).is_empty());
        assert!(max_items(&pack, DropId(1)).is_empty());
    }

    fn cycles_of(drops: Vec<DropRow>) -> Vec<u32> {
        cycles_with(drops, Vec::new())
    }

    fn cycles_with(drops: Vec<DropRow>, materials: Vec<MaterialRow>) -> Vec<u32> {
        let drops = Table::from_rows("Server/DropTable.json", drops).unwrap();
        let materials = Table::from_rows("MaterialExcelConfigData.json", materials).unwrap();
        cycles(&drops, &materials).into_iter().collect()
    }

    fn chest(id: u32, drop: &str) -> MaterialRow {
        MaterialRow {
            id: ItemId(id),
            item_use: vec![ItemUse {
                use_op: ItemUseOp::OpenRandomChest,
                use_param: vec![drop.to_owned(), String::new()],
            }],
            ..MaterialRow::default()
        }
    }

    #[test]
    fn a_drop_tree_that_shares_a_row_has_no_cycle() {
        let drops = vec![
            row(1, RANDOM_EACH, vec![fixed(2, 1, 1), fixed(3, 1, 1)]),
            row(2, RANDOM_EACH, vec![fixed(4, 1, 1)]),
            row(3, RANDOM_EACH, vec![fixed(4, 1, 1), fixed(MORA, 1, 1)]),
            row(4, RANDOM_EACH, vec![fixed(MORA, 1, 1), fixed(404, 1, 1)]),
        ];

        assert!(cycles_of(drops).is_empty());
    }

    #[test]
    fn a_drop_row_naming_itself_is_a_cycle() {
        let drops = vec![row(1, RANDOM_EACH, vec![fixed(MORA, 1, 1), fixed(1, 1, 1)])];

        assert_eq!(cycles_of(drops), [1]);
    }

    #[test]
    fn a_loop_through_several_rows_is_named_by_the_row_that_closes_it() {
        let drops = vec![
            row(1, RANDOM_EACH, vec![fixed(2, 1, 1)]),
            row(2, RANDOM_BY_WEIGHT, vec![fixed(3, 1, 1)]),
            row(3, RANDOM_EACH, vec![fixed(1, 1, 1)]),
            row(4, RANDOM_EACH, vec![fixed(2, 1, 1)]),
            row(5, RANDOM_EACH, vec![fixed(6, 1, 1)]),
            row(6, RANDOM_EACH, vec![fixed(5, 1, 1)]),
        ];

        assert_eq!(cycles_of(drops), [1, 5]);
    }

    #[test]
    fn only_entries_that_can_roll_close_a_cycle() {
        let decimal = |id, up_weight| {
            entry(
                id,
                CountRange::Fractional {
                    floor: 0,
                    up_weight,
                },
                1,
            )
        };
        let drops = vec![
            row(1, RANDOM_EACH, vec![fixed(MORA, 1, 1), fixed(1, 1, 0)]),
            row(2, RANDOM_EACH, vec![fixed(2, 0, 1)]),
            row(3, RANDOM_EACH, vec![entry(3, CountRange::Uniform(0, 0), 1)]),
            row(4, RANDOM_EACH, vec![decimal(4, 0)]),
            row(5, RANDOM_EACH, vec![decimal(5, 1)]),
        ];

        assert_eq!(cycles_of(drops), [4, 5]);
    }

    #[test]
    fn a_loop_through_a_chest_material_is_a_cycle() {
        let drops = vec![
            row(1, RANDOM_EACH, vec![fixed(2, 1, 1)]),
            row(3, RANDOM_EACH, vec![fixed(MORA, 1, 1)]),
        ];
        let materials = vec![chest(2, "1"), chest(MORA, "")];

        assert_eq!(cycles_with(drops, materials), [1]);
    }

    #[test]
    fn a_material_is_walked_as_a_material_even_with_a_drop_row_of_its_id() {
        let drops = vec![
            row(1, RANDOM_EACH, vec![fixed(2, 1, 1)]),
            row(2, RANDOM_EACH, vec![fixed(1, 1, 1)]),
        ];
        let materials = vec![MaterialRow {
            id: ItemId(2),
            ..MaterialRow::default()
        }];

        assert!(cycles_with(drops, materials).is_empty());
    }
}
