//! The levels a run rolls from its difficulty's pools.

use open_shen_ecs::prelude::*;
use open_shen_resources::{
    RoleCombatDifficultyRow, RoleCombatFightRuleRow, RoleCombatLevelRow, RoleCombatTables,
};

use crate::event::sample;

/// Opponents spawn one level above their rule's.
const LEVEL_LIFT: u32 = 1;
/// How often a round offers its elite act.
const ELITE_PERCENT: u32 = 20;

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

/// The levels a round offers to fight, up to the difficulty's count.
///
/// Its elite act takes the last place now and then.
pub(crate) fn roll_fights(
    tables: &RoleCombatTables,
    difficulty: &RoleCombatDifficultyRow,
    round: u32,
    rng: &mut WorldRng,
) -> Vec<u32> {
    let Some(rule) = fight_rules(tables, difficulty.fight_pool_id).find(|rule| rule.round == round)
    else {
        return Vec::new();
    };

    let mut pools = level_pools(tables, rule);
    let ordinary = pools.next().unwrap_or_default();
    let elites = pools.next().unwrap_or_default();

    let count = difficulty.fight_count.max(1);
    let mut fights = sample(&ordinary, count, rng);
    if rng.chance(ELITE_PERCENT, 100) && !elites.is_empty() {
        let others = usize::try_from(count - 1).unwrap_or(usize::MAX);
        fights.truncate(others);
        fights.extend(sample(&elites, 1, rng));
    }

    fights
}

/// Any level of an arcana act's rule.
pub(crate) fn roll_rule(
    tables: &RoleCombatTables,
    rule: &RoleCombatFightRuleRow,
    rng: &mut WorldRng,
) -> Option<u32> {
    let levels: Vec<u32> = level_pools(tables, rule).flatten().collect();

    sample(&levels, 1, rng).pop()
}

/// The levels of each entry of a rule that have a fight, its ordinary ones first.
fn level_pools(
    tables: &RoleCombatTables,
    rule: &RoleCombatFightRuleRow,
) -> impl Iterator<Item = Vec<u32>> {
    rule.entries
        .iter()
        .filter(|entry| !entry.tag_list.is_empty())
        .map(|entry| {
            let levels = tables.levels.iter();

            levels
                .filter(|level| entry.tag_list.contains(&level.tag) && has_fight(tables, level))
                .map(|level| level.id)
                .collect()
        })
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

    /// What `DIFFICULTY` offers for `round` over many rolls, `fight_pool_id` in place of its own.
    fn rolled(fight_pool_id: u32, round: u32) -> BTreeSet<Vec<u32>> {
        let tables = role_combat_tables();
        let row = tables.difficulties.get(DIFFICULTY).unwrap();
        let row = RoleCombatDifficultyRow { fight_pool_id, ..row.clone() };

        (0..256)
            .map(|seed| {
                let mut fights = roll_fights(&tables, &row, round, &mut WorldRng::from_seed(seed));
                fights.sort_unstable();

                fights
            })
            .collect()
    }

    #[test]
    fn a_round_offers_its_ordinary_levels_and_now_and_then_the_elite_one_for_one_of_them() {
        assert_eq!(
            rolled(FIGHT_POOL, 1),
            BTreeSet::from([
                vec![FIRST_LEVEL, OTHER_FIRST_LEVEL],
                vec![FIRST_LEVEL, ELITE_LEVEL],
                vec![OTHER_FIRST_LEVEL, ELITE_LEVEL],
            ])
        );
    }

    #[test]
    fn a_round_without_an_elite_level_keeps_its_only_act() {
        let tables = role_combat_tables();
        let row = tables.difficulties.get(DIFFICULTY).unwrap();
        let row = RoleCombatDifficultyRow { fight_count: 1, ..row.clone() };

        for seed in 0..256 {
            let fights = roll_fights(&tables, &row, 2, &mut WorldRng::from_seed(seed));
            assert_eq!(fights, [SECOND_LEVEL], "seed {seed}");
        }
    }

    #[test]
    fn a_boss_round_offers_its_one_level() {
        assert_eq!(rolled(FIGHT_POOL, 2), BTreeSet::from([vec![SECOND_LEVEL]]));
    }

    #[test]
    fn a_round_past_the_pool_or_pool_0_offers_nothing() {
        assert_eq!(rolled(FIGHT_POOL, 9), BTreeSet::from([Vec::new()]));
        assert_eq!(rolled(0, 1), BTreeSet::from([Vec::new()]));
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
