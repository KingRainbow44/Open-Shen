//! Artifact stat rolls, official `ReliquaryExcelConfigMgr`, with the randomness passed in.

use std::collections::BTreeSet;

use open_shen_resources::{ReliquaryAffixRow, ReliquaryMainPropRow, ReliquaryRow, ResourcePack};
use open_shen_types::FightProp;

/// Official `generateMainPropId`: one row of the depot by `weight`; `None` when none has any.
pub(super) fn roll_main(
    depot: &[&ReliquaryMainPropRow],
    below: &mut dyn FnMut(u32) -> u32,
) -> Option<u32> {
    pick(depot, |row| row.weight, below).map(|row| row.id)
}

/// Official `generateAppendPropId`: a new stat by `weight` below four held, else a held one by
/// `upgradeWeight`; the main prop's type never qualifies, and `None` when nothing does.
pub(super) fn roll_append(
    depot: &[&ReliquaryAffixRow],
    main_prop: FightProp,
    held: &[u32],
    below: &mut dyn FnMut(u32) -> u32,
) -> Option<u32> {
    let mut held_groups = BTreeSet::new();
    for id in held {
        let row = depot.iter().find(|row| row.id == *id)?;
        held_groups.insert(row.group_id);
    }
    let upgrade = held.len() > MAX_NEW_STATS;
    let candidates: Vec<&ReliquaryAffixRow> = depot
        .iter()
        .copied()
        .filter(|row| held_groups.contains(&row.group_id) == upgrade)
        .filter(|row| row.prop_type != main_prop)
        .collect();
    let weight = |row: &ReliquaryAffixRow| {
        if upgrade {
            row.upgrade_weight
        } else {
            row.weight
        }
    };
    pick(&candidates, weight, below).map(|row| row.id)
}

/// Official `generateAppendPropId` rolls a new stat until more than this many are held.
const MAX_NEW_STATS: usize = 3;

/// Official `Reliquary::init`: `count` rolls, each seeing the ones before; `None` if one fails.
pub(super) fn initial_appends(
    depot: &[&ReliquaryAffixRow],
    main_prop: FightProp,
    count: u32,
    below: &mut dyn FnMut(u32) -> u32,
) -> Option<Vec<u32>> {
    let mut appends = Vec::new();
    for _ in 0..count {
        let rolled = roll_append(depot, main_prop, &appends, below)?;
        appends.push(rolled);
    }
    Some(appends)
}

pub(super) fn main_depot(pack: &ResourcePack, depot: u32) -> Vec<&ReliquaryMainPropRow> {
    let props = pack.item().reliquary_main_props.iter();
    props.filter(|row| row.prop_depot_id == depot).collect()
}

/// In group order, then by id, as official `append_depot_group_config_map` walks them.
pub(super) fn affix_depot(pack: &ResourcePack, depot: u32) -> Vec<&ReliquaryAffixRow> {
    let affixes = pack.item().reliquary_affixes.iter();
    let mut rows: Vec<_> = affixes.filter(|row| row.depot_id == depot).collect();
    rows.sort_by_key(|row| row.group_id);
    rows
}

/// False when the pack's weights cannot roll a new one, so it is refused before anything rolls.
pub(super) fn rollable(pack: &ResourcePack, row: &ReliquaryRow) -> bool {
    let weighed_main = main_depot(pack, row.main_prop_depot_id)
        .iter()
        .any(|prop| prop.weight > 0);
    let weighed_appends = row.append_prop_num == 0
        || affix_depot(pack, row.append_prop_depot_id)
            .iter()
            .any(|affix| affix.weight > 0);
    weighed_main && weighed_appends
}

/// Official `Reliquary::init` on first create: the main prop, then `appendPropNum` sub stats.
pub(super) fn roll_new(
    pack: &ResourcePack,
    row: &ReliquaryRow,
    below: &mut dyn FnMut(u32) -> u32,
) -> Option<(u32, Vec<u32>)> {
    let main_prop = roll_main(&main_depot(pack, row.main_prop_depot_id), below)?;
    let main_type = pack.item().reliquary_main_props.get(main_prop)?.prop_type;
    let depot = affix_depot(pack, row.append_prop_depot_id);
    let appends = initial_appends(&depot, main_type, row.append_prop_num, below)?;
    Some((main_prop, appends))
}

/// Official `weightSelectOne`: `below(total)` walked down the rows in order.
fn pick<'a, T>(
    rows: &[&'a T],
    weight: impl Fn(&T) -> u32,
    below: &mut dyn FnMut(u32) -> u32,
) -> Option<&'a T> {
    let total = rows
        .iter()
        .try_fold(0u32, |total, row| total.checked_add(weight(row)))?;
    if total == 0 {
        return None;
    }
    let mut draw = below(total);
    for row in rows {
        let row_weight = weight(row);
        if draw < row_weight {
            return Some(row);
        }
        draw -= row_weight;
    }
    None
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;

    fn main_prop(id: u32, prop_type: FightProp, weight: u32) -> ReliquaryMainPropRow {
        ReliquaryMainPropRow {
            id,
            prop_depot_id: 1000,
            prop_type,
            weight,
        }
    }

    fn affix(
        id: u32,
        group_id: u32,
        prop_type: FightProp,
        weights: (u32, u32),
    ) -> ReliquaryAffixRow {
        ReliquaryAffixRow {
            id,
            depot_id: 501,
            group_id,
            prop_type,
            weight: weights.0,
            upgrade_weight: weights.1,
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

    #[test]
    fn roll_main_walks_the_depot_weights_in_row_order() {
        let rows = [
            main_prop(10001, FightProp::Hp, 0),
            main_prop(10002, FightProp::HpPercent, 1334),
            main_prop(10004, FightProp::AttackPercent, 1333),
            main_prop(10006, FightProp::DefensePercent, 1333),
        ];
        let depot: Vec<_> = rows.iter().collect();
        for (draw, rolled) in [(0, 10002), (1333, 10002), (1334, 10004), (3999, 10006)] {
            let (mut below, bounds) = scripted([draw]);
            assert_eq!(roll_main(&depot, &mut below), Some(rolled), "draw {draw}");
            assert_eq!(*bounds.borrow(), [4000]);
        }
    }

    #[test]
    fn a_depot_with_no_weight_rolls_nothing_and_draws_nothing() {
        let rows = [main_prop(10001, FightProp::Hp, 0)];
        let (mut below, bounds) = scripted([]);
        assert_eq!(
            roll_main(&rows.iter().collect::<Vec<_>>(), &mut below),
            None
        );
        assert_eq!(roll_main(&[], &mut below), None);
        assert!(bounds.borrow().is_empty());
    }

    fn sub_stats() -> Vec<ReliquaryAffixRow> {
        vec![
            affix(501021, 2, FightProp::Hp, (150, 1000)),
            affix(501022, 2, FightProp::Hp, (150, 1000)),
            affix(501031, 3, FightProp::HpPercent, (100, 1000)),
            affix(501051, 5, FightProp::Attack, (150, 1000)),
            affix(501071, 7, FightProp::Critical, (75, 900)),
        ]
    }

    #[test]
    fn a_new_sub_stat_never_repeats_the_main_or_a_held_stat() {
        let rows = sub_stats();
        let depot: Vec<_> = rows.iter().collect();
        let (mut below, bounds) = scripted([0, 150, 224]);
        let held = [501022];
        let main = FightProp::HpPercent;
        assert_eq!(roll_append(&depot, main, &held, &mut below), Some(501051));
        assert_eq!(roll_append(&depot, main, &held, &mut below), Some(501071));
        assert_eq!(roll_append(&depot, main, &held, &mut below), Some(501071));
        assert_eq!(*bounds.borrow(), [225; 3]);
    }

    #[test]
    fn with_four_stats_held_an_upgrade_picks_a_held_stat_by_upgrade_weight() {
        let rows = sub_stats();
        let depot: Vec<_> = rows.iter().collect();
        let (mut below, bounds) = scripted([1999, 2000]);
        let held = [501021, 501031, 501051, 501071];
        let main = FightProp::Attack;
        assert_eq!(roll_append(&depot, main, &held, &mut below), Some(501022));
        assert_eq!(roll_append(&depot, main, &held, &mut below), Some(501031));
        assert_eq!(*bounds.borrow(), [3900; 2]);
    }

    #[test]
    fn an_exhausted_depot_rolls_no_new_stat() {
        let rows = sub_stats();
        let depot: Vec<_> = rows.iter().collect();
        let (mut below, bounds) = scripted([]);
        let held = [501021, 501051, 501071];
        let rolled = roll_append(&depot, FightProp::HpPercent, &held, &mut below);
        assert_eq!(rolled, None);
        assert!(bounds.borrow().is_empty());
    }

    #[test]
    fn initial_appends_roll_each_stat_after_the_ones_before_it() {
        let rows = sub_stats();
        let depot: Vec<_> = rows.iter().collect();
        let (mut below, bounds) = scripted([0, 0]);
        let rolled = initial_appends(&depot, FightProp::HpPercent, 2, &mut below);
        assert_eq!(rolled, Some(vec![501021, 501051]));
        assert_eq!(*bounds.borrow(), [525, 225]);

        let (mut below, _) = scripted([0, 0, 0]);
        let short = initial_appends(&depot, FightProp::HpPercent, 4, &mut below);
        assert_eq!(short, None);
    }
}
