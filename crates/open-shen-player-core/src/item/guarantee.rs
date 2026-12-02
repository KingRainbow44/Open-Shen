//! The artifact main stat guarantee, official `generateReliquaryMainPropId` past the plain roll.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_resources::{ItemTables, MainPropGuaranteeRow, ReliquaryRow};

/// Official `reliquary_guarantee_depot_map_`: guarantee depot to main prop to its counts.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct MainPropGuarantees(pub BTreeMap<u32, BTreeMap<u32, GuaranteeCount>>);

/// Official `ReliquaryMainPropGuaranteeData`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GuaranteeCount {
    /// Guaranteed artifacts dropped since this main prop last came up.
    pub miss_count: u32,
    pub guarantee_count: u32,
}

/// Official guarantee depots are 1 and 2; any other id is a config error and guarantees nothing.
const GUARANTEE_DEPOTS: [u32; 2] = [1, 2];

/// Only artifacts above this rank are guaranteed.
const UNGUARANTEED_MAX_RANK: u32 = 4;

/// Official `generateReliquaryMainPropId`: `rolled`, unless `row`'s guarantee depot forces another.
pub(super) fn main_prop(
    items: &ItemTables,
    row: &ReliquaryRow,
    guarantees: &mut MainPropGuarantees,
    rolled: u32,
    below: &mut dyn FnMut(u32) -> u32,
) -> u32 {
    let Some(depot) = guarantee_depot(items, row) else {
        return rolled;
    };

    let rows: Vec<_> = items.main_prop_guarantees.iter().collect();
    let counts = guarantees.0.entry(depot).or_default();
    settle_main_prop(counts, &rows, row.main_prop_depot_id, rolled, below)
}

/// The guarantee depot a new `row` counts in, or `None` when its main stat is the plain roll.
pub(super) fn guarantee_depot(items: &ItemTables, row: &ReliquaryRow) -> Option<u32> {
    let guaranteed = items
        .main_prop_guarantees
        .iter()
        .any(|guarantee| guarantee.main_prop_depot_id == row.main_prop_depot_id);
    if !guaranteed || row.rank_level <= UNGUARANTEED_MAX_RANK || row.set_id == 0 {
        return None;
    }

    let depot = items.reliquary_sets.get(row.set_id)?.guarantee_depot_id;
    GUARANTEE_DEPOTS.contains(&depot).then_some(depot)
}

/// Every guarantee row's miss counted; the most overdue main prop of `main_depot` beats `rolled`.
pub(super) fn settle_main_prop(
    counts: &mut BTreeMap<u32, GuaranteeCount>,
    guarantees: &[&MainPropGuaranteeRow],
    main_depot: u32,
    rolled: u32,
    below: &mut dyn FnMut(u32) -> u32,
) -> u32 {
    let mut next = BTreeMap::new();
    let mut due = Vec::new();
    for guarantee in guarantees {
        let id = guarantee.main_prop_id;
        let held = counts.get(&id).copied();
        let count = match held {
            Some(held) if guarantee.guarantee_counts.contains(&held.guarantee_count) => {
                if guarantee.main_prop_depot_id == main_depot
                    && held.miss_count >= held.guarantee_count
                {
                    due.push((
                        held.miss_count - held.guarantee_count,
                        held.guarantee_count,
                        id,
                    ));
                }
                GuaranteeCount {
                    miss_count: held.miss_count.saturating_add(1),
                    ..held
                }
            }
            _ => GuaranteeCount {
                miss_count: 1,
                guarantee_count: draw_count(guarantee, below),
            },
        };
        next.insert(id, count);
    }

    let forced = due
        .into_iter()
        .max_by_key(|&(overdue, guarantee_count, id)| (overdue, guarantee_count, Reverse(id)));
    let main_prop = forced.map_or(rolled, |(_, _, id)| id);
    let Some(count) = next.get_mut(&main_prop) else {
        return rolled;
    };
    count.miss_count = 0;
    if forced.is_some() {
        let guarantee = guarantees.iter().find(|row| row.main_prop_id == main_prop);
        let guarantee = guarantee.expect("a forced main prop has a guarantee row");
        count.guarantee_count = draw_count(guarantee, below);
    }
    *counts = next;

    main_prop
}

/// Official `RandomUtils::rand(min, max)`, both ends included.
fn draw_count(guarantee: &MainPropGuaranteeRow, below: &mut dyn FnMut(u32) -> u32) -> u32 {
    let (min, max) = guarantee.guarantee_counts.clone().into_inner();
    min + below(max.saturating_sub(min) + 1)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use open_shen_resources::{ReliquarySetRow, Table};
    use open_shen_types::ItemId;

    use super::*;

    const SANDS: u32 = 1000;
    const GOBLET: u32 = 5000;
    const ATTACK_PERCENT: u32 = 10004;
    const RECHARGE: u32 = 10007;
    const MASTERY: u32 = 10008;
    const PHYSICAL_BONUS: u32 = 50960;

    fn guarantee(main_prop_id: u32, main_prop_depot_id: u32) -> MainPropGuaranteeRow {
        MainPropGuaranteeRow {
            main_prop_id,
            main_prop_depot_id,
            guarantee_counts: 10..=20,
        }
    }

    fn guarantees() -> Vec<MainPropGuaranteeRow> {
        vec![
            guarantee(ATTACK_PERCENT, SANDS),
            guarantee(RECHARGE, SANDS),
            guarantee(MASTERY, SANDS),
            guarantee(PHYSICAL_BONUS, GOBLET),
        ]
    }

    fn count(miss_count: u32, guarantee_count: u32) -> GuaranteeCount {
        GuaranteeCount {
            miss_count,
            guarantee_count,
        }
    }

    /// Hands out `draws` in order and records every bound asked for.
    fn scripted<const N: usize>(
        draws: [u32; N],
    ) -> (impl FnMut(u32) -> u32, Rc<RefCell<Vec<u32>>>) {
        let bounds = Rc::new(RefCell::new(Vec::new()));
        let seen = bounds.clone();
        let mut draws = draws.into_iter();
        let below = move |bound| {
            seen.borrow_mut().push(bound);
            draws.next().expect("a scripted draw")
        };
        (below, bounds)
    }

    fn settle(
        counts: &mut BTreeMap<u32, GuaranteeCount>,
        main_depot: u32,
        rolled: u32,
        below: &mut dyn FnMut(u32) -> u32,
    ) -> u32 {
        let rows = guarantees();
        let rows: Vec<_> = rows.iter().collect();
        settle_main_prop(counts, &rows, main_depot, rolled, below)
    }

    #[test]
    fn a_first_guaranteed_drop_starts_every_count_and_keeps_the_roll() {
        let mut counts = BTreeMap::new();
        let (mut below, bounds) = scripted([0, 1, 2, 3]);

        let main_prop = settle(&mut counts, SANDS, RECHARGE, &mut below);

        assert_eq!(main_prop, RECHARGE);
        assert_eq!(*bounds.borrow(), [11; 4]);
        let expected = [
            (ATTACK_PERCENT, count(1, 10)),
            (RECHARGE, count(0, 11)),
            (MASTERY, count(1, 12)),
            (PHYSICAL_BONUS, count(1, 13)),
        ];
        assert_eq!(counts, BTreeMap::from(expected));
    }

    #[test]
    fn a_main_prop_missed_its_guarantee_count_times_replaces_the_roll_and_starts_over() {
        let mut counts = BTreeMap::from([
            (ATTACK_PERCENT, count(12, 12)),
            (RECHARGE, count(3, 15)),
            (MASTERY, count(0, 18)),
            (PHYSICAL_BONUS, count(5, 10)),
        ]);
        let (mut below, bounds) = scripted([6]);

        let main_prop = settle(&mut counts, SANDS, RECHARGE, &mut below);

        assert_eq!(main_prop, ATTACK_PERCENT);
        assert_eq!(*bounds.borrow(), [11]);
        let expected = [
            (ATTACK_PERCENT, count(0, 16)),
            (RECHARGE, count(4, 15)),
            (MASTERY, count(1, 18)),
            (PHYSICAL_BONUS, count(6, 10)),
        ];
        assert_eq!(counts, BTreeMap::from(expected));
    }

    #[test]
    fn the_most_overdue_then_the_larger_count_then_the_lower_id_is_forced() {
        let forced = |attack: GuaranteeCount, recharge: GuaranteeCount, mastery: GuaranteeCount| {
            let mut counts = BTreeMap::from([
                (ATTACK_PERCENT, attack),
                (RECHARGE, recharge),
                (MASTERY, mastery),
            ]);
            let (mut below, _) = scripted([0, 0]);
            settle(&mut counts, SANDS, PHYSICAL_BONUS, &mut below)
        };

        assert_eq!(
            forced(count(11, 10), count(13, 11), count(19, 20)),
            RECHARGE
        );
        assert_eq!(
            forced(count(12, 10), count(13, 11), count(19, 20)),
            RECHARGE
        );
        assert_eq!(
            forced(count(12, 10), count(12, 10), count(19, 20)),
            ATTACK_PERCENT
        );
    }

    #[test]
    fn a_due_main_prop_of_another_slot_only_counts_another_miss() {
        let mut counts = BTreeMap::from([(PHYSICAL_BONUS, count(10, 10))]);
        let (mut below, _) = scripted([0, 0, 0]);

        let main_prop = settle(&mut counts, SANDS, MASTERY, &mut below);

        assert_eq!(main_prop, MASTERY);
        assert_eq!(counts[&PHYSICAL_BONUS], count(11, 10));
    }

    #[test]
    fn a_count_outside_its_rows_range_restarts_at_one_miss() {
        let mut counts = BTreeMap::from([(ATTACK_PERCENT, count(30, 25))]);
        let (mut below, _) = scripted([2, 0, 0, 0]);

        let main_prop = settle(&mut counts, SANDS, MASTERY, &mut below);

        assert_eq!(main_prop, MASTERY);
        assert_eq!(counts[&ATTACK_PERCENT], count(1, 12));
    }

    #[test]
    fn a_roll_no_guarantee_row_names_leaves_the_counts_alone() {
        let before = BTreeMap::from([(ATTACK_PERCENT, count(3, 12))]);
        let mut counts = before.clone();
        let (mut below, _) = scripted([0, 0, 0]);

        let main_prop = settle(&mut counts, SANDS, 19999, &mut below);

        assert_eq!(main_prop, 19999);
        assert_eq!(counts, before);
    }

    fn relic(rank_level: u32, set_id: u32, main_prop_depot_id: u32) -> ReliquaryRow {
        ReliquaryRow {
            id: ItemId(81000),
            rank_level,
            set_id,
            main_prop_depot_id,
            ..ReliquaryRow::default()
        }
    }

    #[test]
    fn only_a_five_star_of_a_guaranteed_set_and_main_depot_is_guaranteed() {
        let set = |set_id, guarantee_depot_id| ReliquarySetRow {
            set_id,
            guarantee_depot_id,
            ..ReliquarySetRow::default()
        };
        let items = ItemTables {
            reliquary_sets: Table::from_rows(
                "sets",
                vec![set(15001, 2), set(15002, 0), set(15003, 3)],
            )
            .unwrap(),
            main_prop_guarantees: Table::from_rows("guarantees", guarantees()).unwrap(),
            ..ItemTables::default()
        };

        assert_eq!(guarantee_depot(&items, &relic(5, 15001, SANDS)), Some(2));
        assert_eq!(guarantee_depot(&items, &relic(4, 15001, SANDS)), None);
        assert_eq!(guarantee_depot(&items, &relic(5, 15001, 3000)), None);
        assert_eq!(guarantee_depot(&items, &relic(5, 15002, SANDS)), None);
        assert_eq!(guarantee_depot(&items, &relic(5, 15003, SANDS)), None);
        assert_eq!(guarantee_depot(&items, &relic(5, 15009, SANDS)), None);
        assert_eq!(guarantee_depot(&items, &relic(5, 0, SANDS)), None);
    }
}
