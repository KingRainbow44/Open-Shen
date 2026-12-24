//! The levels a run rolls from its difficulty's pools.

use open_shen_ecs::prelude::*;
use open_shen_resources::{RoleCombatFightRuleRow, RoleCombatLevelRow, RoleCombatTables};

/// Opponents spawn one level above their rule's.
const LEVEL_LIFT: u32 = 1;

/// One act of a run: its level, and the round or arcana act it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Act {
    pub(crate) level: u32,
    /// The round it is, or for an arcana act the round it was fought in place of.
    pub(crate) round: u32,
    /// The arcana act's index from 1, 0 for a round's own act.
    pub(crate) tarot: u32,
}

impl Act {
    pub(crate) fn is_tarot(self) -> bool {
        self.tarot != 0
    }
}

/// A round's level: a tag by weight, then any of the tag's levels that has a fight.
pub(crate) fn roll_level(
    tables: &RoleCombatTables,
    pool_id: u32,
    round: u32,
    rng: &mut WorldRng,
) -> Option<u32> {
    let rule = fight_rules(tables, pool_id).find(|rule| rule.round == round)?;

    roll_rule(tables, rule, rng)
}

pub(crate) fn roll_rule(
    tables: &RoleCombatTables,
    rule: &RoleCombatFightRuleRow,
    rng: &mut WorldRng,
) -> Option<u32> {
    let tags: Vec<(&[u32], u32)> = rule
        .entries
        .iter()
        .filter(|entry| !entry.tag_list.is_empty())
        .map(|entry| (entry.tag_list.as_slice(), entry.weight))
        .collect();
    let tags = rng.pick_weighted(&tags)?;

    let levels: Vec<(u32, u32)> = tables
        .levels
        .iter()
        .filter(|level| tags.contains(&level.tag) && has_fight(tables, level))
        .map(|level| (level.id, 1))
        .collect();

    rng.pick_weighted(&levels).copied()
}

/// The arcana acts of a difficulty, in the order their rounds open them.
pub(crate) fn tarot_rules(
    tables: &RoleCombatTables,
    difficulty: u32,
) -> Vec<&RoleCombatFightRuleRow> {
    let pool = tables
        .difficulties
        .get(difficulty)
        .map_or(0, |row| row.tarot_pool_id);
    let mut rules: Vec<_> = fight_rules(tables, pool).collect();
    rules.sort_by_key(|rule| rule.round);

    rules
}

/// The level of an act's opponents.
pub(crate) fn monster_level(tables: &RoleCombatTables, difficulty: u32, act: Act) -> Option<u32> {
    let rule = if act.is_tarot() {
        let index = usize::try_from(act.tarot - 1).ok()?;
        tarot_rules(tables, difficulty).get(index).copied()?
    } else {
        let pool = tables.difficulties.get(difficulty)?.fight_pool_id;
        fight_rules(tables, pool).find(|rule| rule.round == act.round)?
    };

    Some(rule.monster_level + LEVEL_LIFT)
}

/// Pool 0 is no pool.
fn fight_rules(
    tables: &RoleCombatTables,
    pool_id: u32,
) -> impl Iterator<Item = &RoleCombatFightRuleRow> {
    tables
        .fight_rules
        .iter()
        .filter(move |rule| pool_id != 0 && rule.pool_id == pool_id)
}

fn has_fight(tables: &RoleCombatTables, level: &RoleCombatLevelRow) -> bool {
    let key = (level.preview_id, level.level_type);

    tables.fights.get(key).is_some()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::testing::*;

    fn rolled(pool_id: u32, round: u32) -> BTreeSet<Option<u32>> {
        let tables = role_combat_tables();

        (0..64)
            .map(|seed| roll_level(&tables, pool_id, round, &mut WorldRng::from_seed(seed)))
            .collect()
    }

    #[test]
    fn a_round_rolls_every_level_of_its_tag_that_has_a_fight() {
        assert_eq!(
            rolled(FIGHT_POOL, 1),
            BTreeSet::from([Some(FIRST_LEVEL), Some(OTHER_FIRST_LEVEL)])
        );
    }

    #[test]
    fn a_round_past_the_pool_or_pool_0_rolls_nothing() {
        assert_eq!(rolled(FIGHT_POOL, 9), BTreeSet::from([None]));
        assert_eq!(rolled(0, 1), BTreeSet::from([None]));
    }

    #[test]
    fn opponents_stand_a_level_above_the_rule_of_the_act_s_round_or_arcana_index() {
        let tables = role_combat_tables();
        let round = Act { level: FIRST_LEVEL, round: 1, tarot: 0 };
        let arcana = Act { level: TAROT_LEVEL, round: 1, tarot: 1 };
        let missing = Act { tarot: 2, ..arcana };

        let level = |act| monster_level(&tables, DIFFICULTY, act);

        assert_eq!(level(round), Some(ROUND_MONSTER_LEVEL + 1));
        assert_eq!(level(arcana), Some(TAROT_MONSTER_LEVEL + 1));
        assert_eq!(level(missing), None);
    }
}
