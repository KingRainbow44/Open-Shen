//! Artifact stat rolls, with the randomness passed in.

pub(super) mod dust;
pub(super) mod guarantee;
pub(super) mod lock;
pub(super) mod offer;
pub(super) mod plan;
pub(super) mod salvage;
pub(super) mod strongbox;
pub(super) mod upgrade;

use std::collections::BTreeSet;

use open_shen_resources::{ReliquaryAffixRow, ReliquaryMainPropRow, ReliquaryRow, ResourcePack};
use open_shen_types::FightProp;

use guarantee::MainPropGuarantees;

/// One row of the depot by `weight`, `None` when none has any.
pub(super) fn roll_main(
    depot: &[&ReliquaryMainPropRow],
    below: &mut dyn FnMut(u32) -> u32,
) -> Option<u32> {
    pick(depot, |row| row.weight, below).map(|row| row.id)
}

/// A new group by `weight`, `upgradeWeight` past three held.
pub(super) fn roll_append(
    depot: &[&ReliquaryAffixRow],
    main_prop: FightProp,
    held: &[u32],
    below: &mut dyn FnMut(u32) -> u32,
) -> Option<u32> {
    let next = next_append(depot, main_prop, held)?;

    pick(&next.rows, next.weight, below).map(|row| row.id)
}

/// Could `id` be the roll after `held`?
pub(super) fn rolls_append(
    depot: &[&ReliquaryAffixRow],
    main_prop: FightProp,
    held: &[u32],
    id: u32,
) -> bool {
    let Some(next) = next_append(depot, main_prop, held) else {
        return false;
    };
    let row = next.rows.iter().find(|row| row.id == id);

    row.is_some_and(|row| (next.weight)(row) > 0)
}

/// The rows a sub stat roll may draw, each weighed by `weight`.
struct NextAppend<'a> {
    rows: Vec<&'a ReliquaryAffixRow>,
    weight: fn(&ReliquaryAffixRow) -> u32,
}

/// `None` when a held id is not in the depot.
fn next_append<'a>(
    depot: &[&'a ReliquaryAffixRow],
    main_prop: FightProp,
    held: &[u32],
) -> Option<NextAppend<'a>> {
    let mut held_groups = BTreeSet::new();
    for id in held {
        let row = depot.iter().find(|row| row.id == *id)?;
        held_groups.insert(row.group_id);
    }

    let upgrade = held.len() > MAX_NEW_STATS;
    let rows = depot
        .iter()
        .copied()
        .filter(|row| held_groups.contains(&row.group_id) == upgrade)
        .filter(|row| row.prop_type != main_prop)
        .collect();
    let weight: fn(&ReliquaryAffixRow) -> u32 = if upgrade {
        |row| row.upgrade_weight
    } else {
        |row| row.weight
    };

    Some(NextAppend { rows, weight })
}

/// A new stat is rolled until more than this many are held.
const MAX_NEW_STATS: usize = 3;

/// Chosen sub stats and how many enhancements they get between them by the last roll.
#[derive(Clone, Copy)]
pub(super) struct ChosenRolls<'a> {
    pub chosen: &'a [FightProp],
    pub guaranteed: u32,
    /// Rolls the piece still has, the ones about to be made included.
    pub left: u32,
}

/// Adds `count` rolls to `held`.
///
/// The last ones must land on a chosen stat while those are short of their guarantee.
/// A depot with nothing left to roll adds none.
pub(super) fn add_rolls(
    depot: &[&ReliquaryAffixRow],
    main_prop: FightProp,
    held: &mut Vec<u32>,
    count: u32,
    rolls: ChosenRolls,
    below: &mut dyn FnMut(u32) -> u32,
) {
    let chosen: Vec<&ReliquaryAffixRow> = depot
        .iter()
        .copied()
        .filter(|row| rolls.chosen.contains(&row.prop_type))
        .collect();

    for left in (0..rolls.left).rev().take(count as usize) {
        let short = rolls
            .guaranteed
            .saturating_sub(chosen_enhancements(&chosen, held));
        let must_hit = held.len() > MAX_NEW_STATS && !chosen.is_empty() && left < short;
        let rolled = if must_hit {
            pick(&chosen, |row| row.upgrade_weight, below).map(|row| row.id)
        } else {
            roll_append(depot, main_prop, held, below)
        };

        held.extend(rolled);
    }
}

/// The rolls past the first of each chosen stat.
fn chosen_enhancements(chosen: &[&ReliquaryAffixRow], held: &[u32]) -> u32 {
    let mut groups = BTreeSet::new();
    let mut enhancements = 0;
    for row in held
        .iter()
        .filter_map(|id| chosen.iter().find(|row| row.id == *id))
    {
        if !groups.insert(row.group_id) {
            enhancements += 1;
        }
    }

    enhancements
}

/// `count` rolls, each seeing the ones before, `None` if one fails.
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

/// The depot's affixes in group order, then by id.
pub(super) fn affix_depot(pack: &ResourcePack, depot: u32) -> Vec<&ReliquaryAffixRow> {
    let affixes = pack.item().reliquary_affixes.iter();
    let mut rows: Vec<_> = affixes.filter(|row| row.depot_id == depot).collect();
    rows.sort_by_key(|row| row.group_id);

    rows
}

/// False when the pack's weights cannot roll a new one, so it is refused before anything rolls.
pub(super) fn rollable(pack: &ResourcePack, row: &ReliquaryRow) -> bool {
    let main = main_depot(pack, row.main_prop_depot_id);
    let affixes = affix_depot(pack, row.append_prop_depot_id);

    depots_rollable(&main, &affixes, row.append_prop_num)
}

/// True when `roll_new` succeeds whichever weighted main prop and sub stats it draws.
fn depots_rollable(
    main: &[&ReliquaryMainPropRow],
    affixes: &[&ReliquaryAffixRow],
    append_prop_num: u32,
) -> bool {
    let new_rolls = (append_prop_num as usize).min(MAX_NEW_STATS + 1);
    let upgrades = append_prop_num as usize > new_rolls;
    let mut weighed = main.iter().filter(|prop| prop.weight > 0).peekable();
    if weighed.peek().is_none() {
        return false;
    }

    weighed.all(|prop| {
        let new_groups = rollable_groups(affixes, prop.prop_type, |affix| affix.weight);
        let upgradable = rollable_groups(affixes, prop.prop_type, |affix| affix.upgrade_weight);
        // Four groups drawn with no upgrade weight between them leave the fifth roll nothing.
        let stuck = upgrades && new_groups.difference(&upgradable).count() >= new_rolls;

        new_groups.len() >= new_rolls && !stuck
    })
}

fn rollable_groups(
    affixes: &[&ReliquaryAffixRow],
    main_type: FightProp,
    weight: fn(&ReliquaryAffixRow) -> u32,
) -> BTreeSet<u32> {
    let mut groups = BTreeSet::new();
    for affix in affixes {
        if affix.prop_type != main_type && weight(affix) > 0 {
            groups.insert(affix.group_id);
        }
    }

    groups
}

/// Rolls a new artifact on first create: the main prop, then `appendPropNum` sub stats.
pub(super) fn roll_new(
    pack: &ResourcePack,
    row: &ReliquaryRow,
    guarantees: &mut MainPropGuarantees,
    below: &mut dyn FnMut(u32) -> u32,
) -> Option<(u32, Vec<u32>)> {
    let rolled = roll_main(&main_depot(pack, row.main_prop_depot_id), below)?;
    let main_prop = guarantee::main_prop(pack.item(), row, guarantees, rolled, below);
    let main_type = pack.item().reliquary_main_props.get(main_prop)?.prop_type;
    let depot = affix_depot(pack, row.append_prop_depot_id);
    let appends = initial_appends(&depot, main_type, row.append_prop_num, below)?;

    Some((main_prop, appends))
}

/// `below(total)` walked down the rows in order.
pub(super) fn pick<'a, T>(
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
        ReliquaryMainPropRow { id, prop_depot_id: 1000, prop_type, weight }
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
            ..ReliquaryAffixRow::default()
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
    fn the_last_rolls_land_on_the_chosen_stats_while_they_are_short() {
        let rows = sub_stats();
        let depot: Vec<_> = rows.iter().collect();
        let start = vec![501021, 501031, 501051, 501071];
        let rolls = |left| ChosenRolls {
            chosen: &[FightProp::Critical],
            guaranteed: 2,
            left,
        };
        // Always the first row of the depot, a flat HP one, unless a chosen stat is forced.
        let mut first = |_: u32| 0;

        let mut held = start.clone();
        add_rolls(
            &depot,
            FightProp::Attack,
            &mut held,
            4,
            rolls(4),
            &mut first,
        );
        assert_eq!(held[4..], [501021, 501021, 501071, 501071]);

        let mut early = start;
        add_rolls(
            &depot,
            FightProp::Attack,
            &mut early,
            2,
            rolls(5),
            &mut first,
        );
        assert_eq!(early[4..], [501021, 501021]);
    }

    #[test]
    fn a_chosen_stat_enhanced_early_frees_the_last_rolls() {
        let rows = sub_stats();
        let depot: Vec<_> = rows.iter().collect();
        let mut held = vec![501021, 501031, 501051, 501071, 501071, 501071];
        let rolls = ChosenRolls {
            chosen: &[FightProp::Critical],
            guaranteed: 2,
            left: 1,
        };

        add_rolls(&depot, FightProp::Attack, &mut held, 1, rolls, &mut |_| 0);

        assert_eq!(held.last(), Some(&501021));
    }

    #[test]
    fn a_fourth_stat_rolls_new_before_any_guarantee() {
        let rows = sub_stats();
        let depot: Vec<_> = rows.iter().collect();
        let mut held = vec![501021, 501031, 501071];
        let rolls = ChosenRolls {
            chosen: &[FightProp::Critical],
            guaranteed: 1,
            left: 1,
        };

        add_rolls(&depot, FightProp::Attack, &mut held, 1, rolls, &mut |_| 0);

        assert_eq!(
            held.len(),
            3,
            "the depot has no fourth stat besides the main one"
        );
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
    fn depots_roll_only_with_append_prop_num_weighted_groups_besides_each_main_type() {
        let mains = [
            main_prop(10002, FightProp::HpPercent, 1),
            main_prop(10004, FightProp::DefensePercent, 0),
        ];
        let main: Vec<_> = mains.iter().collect();
        let rows = sub_stats();
        let depot: Vec<_> = rows.iter().collect();
        assert!(depots_rollable(&main, &depot, 3));
        assert!(!depots_rollable(&main, &depot, 4));
        assert!(depots_rollable(&main, &[], 0));
        assert!(!depots_rollable(&main[1..], &depot, 0));

        let partial: Vec<_> = rows.iter().filter(|row| row.group_id == 2).collect();
        assert!(!depots_rollable(&main, &partial, 2));
        let same_type = [main_prop(10001, FightProp::Hp, 1)];
        let same_type: Vec<_> = same_type.iter().collect();
        assert!(!depots_rollable(&same_type, &partial, 1));
        assert!(depots_rollable(&main, &partial, 1));
    }

    #[test]
    fn past_four_sub_stats_every_four_groups_drawn_need_an_upgrade_weight() {
        let mains = [main_prop(10004, FightProp::DefensePercent, 1)];
        let main: Vec<_> = mains.iter().collect();
        let mut rows = sub_stats();
        let depot: Vec<_> = rows.iter().collect();
        assert!(depots_rollable(&main, &depot, 5));

        for row in &mut rows {
            row.upgrade_weight = 0;
        }

        let depot: Vec<_> = rows.iter().collect();
        assert!(depots_rollable(&main, &depot, 4));
        assert!(!depots_rollable(&main, &depot, 5));
    }

    #[test]
    fn a_fifth_roll_repeats_a_held_group_and_the_first_four_never_do() {
        let weighed = (1, 1);
        let rows = [
            affix(1, 1, FightProp::Attack, weighed),
            affix(2, 2, FightProp::AttackPercent, weighed),
            affix(3, 3, FightProp::Hp, weighed),
            affix(4, 4, FightProp::HpPercent, weighed),
            affix(5, 4, FightProp::HpPercent, weighed),
            affix(6, 5, FightProp::Defense, weighed),
            affix(7, 1, FightProp::Attack, (1, 0)),
        ];
        let depot: Vec<_> = rows.iter().collect();
        let rolls = |held: &[u32], id| rolls_append(&depot, FightProp::DefensePercent, held, id);

        assert!(rolls(&[1, 2, 3], 4));
        assert!(!rolls(&[1, 2, 4], 5));
        assert!(rolls(&[1, 2, 3, 4], 5));
        assert!(!rolls(&[1, 2, 3, 4], 6));
        assert!(!rolls(&[1, 2, 3, 4], 7));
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
