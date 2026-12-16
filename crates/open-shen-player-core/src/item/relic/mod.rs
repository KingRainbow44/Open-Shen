//! Artifact stat rolls, with the randomness passed in.

pub(super) mod guarantee;
pub(super) mod strongbox;
pub(super) mod upgrade;

use std::collections::BTreeSet;

use open_shen_resources::{ReliquaryAffixRow, ReliquaryMainPropRow, ReliquaryRow, ResourcePack};
use open_shen_types::{FightProp, ItemId};

use super::equipment::{ItemError, Reliquary};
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

/// A new stat is rolled until more than this many are held.
const MAX_NEW_STATS: usize = 3;
const MAX_CUSTOM_ROLLS: usize = 13;
const MAX_CUSTOM_TYPES: usize = 4;

#[derive(Clone, Debug)]
pub struct ArtifactGrant {
    pub item_id: ItemId,
    /// The level shown in the bag, starting at +0.
    pub level: u32,
    pub main_prop_id: u32,
    pub append_prop_ids: Vec<u32>,
}

#[derive(Debug, thiserror::Error)]
pub enum ArtifactGrantError {
    #[error("item {0} is not an artifact")]
    NotArtifact(ItemId),
    #[error("artifact {item} cannot reach +{level}")]
    Level { item: ItemId, level: u32 },
    #[error("main stat {0} cannot roll on this artifact")]
    Main(u32),
    #[error("expected {expected} substat rolls, got {actual}")]
    Count { expected: usize, actual: usize },
    #[error("a max-level artifact needs 1 to {MAX_CUSTOM_ROLLS} substat rolls, got {0}")]
    CustomCount(usize),
    #[error("a max-level artifact can have at most {MAX_CUSTOM_TYPES} different substats")]
    CustomTypes,
    #[error("substat ID {id} cannot roll at position {position}")]
    Roll { id: u32, position: usize },
    #[error("artifact grant refused by the bag ({0:?})")]
    Bag(open_shen_proto::game::Retcode),
    #[error(transparent)]
    Item(#[from] ItemError),
}

impl ArtifactGrant {
    pub(super) fn into_reliquary(
        self,
        pack: &ResourcePack,
    ) -> Result<Reliquary, ArtifactGrantError> {
        let item = pack.item();
        let row = item
            .reliquaries
            .get(self.item_id)
            .ok_or(ArtifactGrantError::NotArtifact(self.item_id))?;
        if self.level >= row.max_level {
            return Err(ArtifactGrantError::Level { item: self.item_id, level: self.level });
        }

        let level = self.level + 1;
        let maxed = level == row.max_level;
        let main = item
            .reliquary_main_props
            .get(self.main_prop_id)
            .filter(|main| {
                maxed || (main.prop_depot_id == row.main_prop_depot_id && main.weight > 0)
            })
            .ok_or(ArtifactGrantError::Main(self.main_prop_id))?;
        if !item
            .reliquary_levels
            .get((row.rank_level, level))
            .is_some_and(|values| {
                values
                    .add_props
                    .iter()
                    .any(|prop| prop.prop_type == main.prop_type)
            })
        {
            return Err(ArtifactGrantError::Level { item: self.item_id, level: self.level });
        }

        let depot = affix_depot(pack, row.append_prop_depot_id);
        // Only a finished piece can skip the roll order the next upgrade relies on.
        if maxed {
            validate_custom_rolls(&depot, &self.append_prop_ids)?;
        } else {
            let upgrades = row
                .add_prop_levels
                .iter()
                .filter(|&&at| at <= level)
                .count();
            let expected = row.append_prop_num as usize + upgrades;
            let actual = self.append_prop_ids.len();
            if actual != expected {
                return Err(ArtifactGrantError::Count { expected, actual });
            }

            validate_rolls(&depot, main.prop_type, &self.append_prop_ids)?;
        }

        Ok(Reliquary {
            item_id: self.item_id,
            level,
            exp: 0,
            main_prop: main.id,
            append_props: self.append_prop_ids,
        })
    }
}

fn validate_custom_rolls(
    depot: &[&ReliquaryAffixRow],
    rolls: &[u32],
) -> Result<(), ArtifactGrantError> {
    if !(1..=MAX_CUSTOM_ROLLS).contains(&rolls.len()) {
        return Err(ArtifactGrantError::CustomCount(rolls.len()));
    }

    let mut types = BTreeSet::new();
    for (index, &id) in rolls.iter().enumerate() {
        let Some(row) = depot.iter().find(|row| row.id == id) else {
            return Err(ArtifactGrantError::Roll { id, position: index + 1 });
        };

        types.insert(row.prop_type.code());
        if types.len() > MAX_CUSTOM_TYPES {
            return Err(ArtifactGrantError::CustomTypes);
        }
    }

    Ok(())
}

fn validate_rolls(
    depot: &[&ReliquaryAffixRow],
    main: FightProp,
    rolls: &[u32],
) -> Result<(), ArtifactGrantError> {
    let mut groups = BTreeSet::new();
    for (index, &id) in rolls.iter().enumerate() {
        let invalid = ArtifactGrantError::Roll { id, position: index + 1 };
        let Some(row) = depot.iter().find(|row| row.id == id) else {
            return Err(invalid);
        };

        let upgrade = index > MAX_NEW_STATS;
        let weight = if upgrade {
            row.upgrade_weight
        } else {
            row.weight
        };
        if row.prop_type == main || groups.contains(&row.group_id) != upgrade || weight == 0 {
            return Err(invalid);
        }

        groups.insert(row.group_id);
    }

    Ok(())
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
    fn a_max_level_artifact_accepts_up_to_thirteen_rolls_of_four_types() {
        let rows = [
            affix(1, 1, FightProp::Attack, (1, 1)),
            affix(2, 2, FightProp::AttackPercent, (1, 1)),
            affix(3, 3, FightProp::Hp, (1, 1)),
            affix(4, 4, FightProp::HpPercent, (1, 1)),
            affix(5, 4, FightProp::HpPercent, (0, 0)),
            affix(6, 5, FightProp::Defense, (1, 1)),
        ];
        let depot = rows.iter().collect::<Vec<_>>();
        let valid = |ids: &[u32]| validate_custom_rolls(&depot, ids).is_ok();

        assert!(valid(&[5]));
        assert!(valid(&[1, 1, 2, 2, 3, 3, 4, 5, 5, 5, 5, 5, 5]));
        assert!(!valid(&[]));
        assert!(!valid(&[1; 14]));
        assert!(!valid(&[1, 2, 3, 4, 6]));
        assert!(!valid(&[1, 99]));
    }

    #[test]
    fn an_upgrade_can_repeat_a_group_only_after_the_fourth_distinct_stat() {
        let rows = [
            affix(1, 1, FightProp::Attack, (1, 1)),
            affix(2, 2, FightProp::AttackPercent, (1, 1)),
            affix(3, 3, FightProp::Hp, (1, 1)),
            affix(4, 4, FightProp::HpPercent, (1, 1)),
            affix(5, 4, FightProp::HpPercent, (1, 1)),
            affix(6, 5, FightProp::Defense, (1, 1)),
        ];
        let depot = rows.iter().collect::<Vec<_>>();
        let valid = |ids: &[u32]| validate_rolls(&depot, FightProp::DefensePercent, ids).is_ok();

        assert!(valid(&[1, 2, 3, 4, 5, 4, 4]));
        assert!(!valid(&[1, 2, 4, 5]));
        assert!(!valid(&[1, 2, 3, 4, 6]));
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
