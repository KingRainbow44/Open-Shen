//! What a Mystery Cache does to a run.

use open_shen_ecs::prelude::*;
use open_shen_resources::{RoleCombatChanceEffectRow, RoleCombatTables};

use crate::event::RARE;
use crate::run::Run;

/// The caches of the seasons since the fourth. Earlier ones are superseded by these.
const REWORKED_CHANCES: u32 = 100;
const CHANCE_SERIES: u32 = 1000;

const LASTING: &str = "ROLE_COMBAT_ROUND_TIMING_TYPE_LASTING";

/// The effects we apply. A cache with any other is never drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChanceEffect {
    AddCoin(u32),
    LoseAllCoin,
    AddRefreshes(u32),
    /// Alternates join the Principal Cast.
    AddAvatars(u32),
    RestoreVigor {
        members: u32,
        vigor: u32,
    },
    /// Members out of vigor go back to the Alternate Cast.
    Recall(u32),
    /// No alternate joins after this act.
    ForbidAvatar,
    /// Coin each won act pays on top, for one act or for the rest of the run.
    ActCoin {
        coin: i32,
        is_lasting: bool,
    },
    MoreEvents(u32),
    MoreAvatarOffers(u32),
    AvatarRefreshes(u32),
}

impl ChanceEffect {
    fn of(row: &RoleCombatChanceEffectRow) -> Option<Self> {
        let number = |index: usize| -> Option<u32> { row.params.get(index)?.parse().ok() };
        let coin = |sign: i32| -> Option<Self> {
            let coin = sign * i32::try_from(number(0)?).ok()?;

            Some(Self::ActCoin { coin, is_lasting: row.timing == LASTING })
        };

        match row.effect_type.as_str() {
            "AFTER_SELECT_CARD_ADD_COIN" => number(0).map(Self::AddCoin),
            "AFTER_SELECT_CARD_MAY_LOSE_COIN" => Some(Self::LoseAllCoin),
            "AFTER_SELECT_CARD_ADD_REFRESH_COUNT" => number(0).map(Self::AddRefreshes),
            "AFTER_SELECT_CARD_ADD_AVATAR" => number(1).map(Self::AddAvatars),
            "AFTER_SELECT_CARD_ADD_AVATAR_AVAILABLE_COUNT" => {
                let (members, vigor) = (number(1)?, number(2)?);

                Some(Self::RestoreVigor { members, vigor })
            }
            "AFTER_SELECT_CARD_RECALL_UNAVAILABLE_AVATAR" => number(0).map(Self::Recall),
            "SELECT_AVATAR_FORBIDDEN" => Some(Self::ForbidAvatar),
            "LEVEL_END_ADD_COIN" => coin(1),
            "LEVEL_END_SUB_REWARD_COIN" => coin(-1),
            "REFRESH_ADD_QUEUE_SIZE" => number(0).map(Self::MoreEvents),
            "SELECT_AVATAR_ADD_AVATAR_CANDIDATE_NUM" => number(0).map(Self::MoreAvatarOffers),
            "SELECT_AVATAR_ADD_REFRESH_CANDIDIATE_COUNT" => number(0).map(Self::AvatarRefreshes),
            _ => None,
        }
    }
}

/// The caches a plain or a rare draw may offer: the reworked ones whose every effect we apply.
pub(crate) fn offered_chances(tables: &RoleCombatTables, quality: u32) -> Vec<u32> {
    tables
        .chances
        .iter()
        .filter(|chance| chance.id % CHANCE_SERIES >= REWORKED_CHANCES)
        .filter(|chance| is_rare(chance.tag) == (quality == RARE))
        .filter(|chance| effects(tables, chance.id).is_some())
        .map(|chance| chance.id)
        .collect()
}

fn is_rare(tag: u32) -> bool {
    matches!(tag, 200..=299 | 2000..=2999)
}

/// `None` when one of them is an effect we don't apply.
fn effects(tables: &RoleCombatTables, chance: u32) -> Option<Vec<ChanceEffect>> {
    let chance = tables.chances.get(chance)?;

    chance
        .effect_ids
        .iter()
        .map(|id| ChanceEffect::of(tables.chance_effects.get(*id)?))
        .collect()
}

/// Applies a cache to the run, returning the coin it adds or takes.
pub(crate) fn open_chance(
    run: &mut Run,
    tables: &RoleCombatTables,
    chance: u32,
    rng: &mut WorldRng,
) -> i64 {
    let mut effects = effects(tables, chance).unwrap_or_default();
    let takes_one = tables.chances.get(chance).is_some_and(|row| row.takes_one);
    if takes_one {
        let weighted: Vec<_> = effects.iter().map(|effect| (*effect, 1)).collect();
        effects = rng.pick_weighted(&weighted).copied().into_iter().collect();
    }

    run.chances.push(chance);

    effects
        .into_iter()
        .map(|effect| apply(run, effect, rng))
        .sum()
}

fn apply(run: &mut Run, effect: ChanceEffect, rng: &mut WorldRng) -> i64 {
    match effect {
        ChanceEffect::AddCoin(coin) => return i64::from(coin),
        ChanceEffect::LoseAllCoin => return -i64::from(run.coin),
        ChanceEffect::AddRefreshes(count) => run.event_refreshes += count,
        ChanceEffect::AddAvatars(count) => run.join_random(count, rng),
        ChanceEffect::RestoreVigor { members, vigor } => run.restore_vigor(members, vigor, rng),
        ChanceEffect::Recall(count) => run.recall_spent(count),
        ChanceEffect::ForbidAvatar => run.effects.no_avatar = true,
        ChanceEffect::ActCoin { coin, is_lasting: true } => run.effects.run_coin += coin,
        ChanceEffect::ActCoin { coin, is_lasting: false } => run.effects.act_coin += coin,
        ChanceEffect::MoreEvents(count) => run.effects.events += count,
        ChanceEffect::MoreAvatarOffers(count) => run.effects.avatar_offers += count,
        ChanceEffect::AvatarRefreshes(count) => run.effects.avatar_refreshes += count,
    }

    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::PLAIN;
    use crate::testing::*;

    fn effect(effect_type: &str, params: &[&str], timing: &str) -> Option<ChanceEffect> {
        let row = RoleCombatChanceEffectRow {
            effect_type: effect_type.to_owned(),
            params: params.iter().map(|param| (*param).to_owned()).collect(),
            timing: timing.to_owned(),
            ..RoleCombatChanceEffectRow::default()
        };

        ChanceEffect::of(&row)
    }

    #[test]
    fn an_effect_row_reads_its_type_and_params() {
        let restore = "AFTER_SELECT_CARD_ADD_AVATAR_AVAILABLE_COUNT";

        assert_eq!(
            effect("AFTER_SELECT_CARD_ADD_COIN", &["60"], ""),
            Some(ChanceEffect::AddCoin(60))
        );
        assert_eq!(
            effect(restore, &["1,2", "2", "1"], ""),
            Some(ChanceEffect::RestoreVigor { members: 2, vigor: 1 })
        );
        assert_eq!(
            effect("LEVEL_END_SUB_REWARD_COIN", &["30"], "CUR"),
            Some(ChanceEffect::ActCoin { coin: -30, is_lasting: false })
        );
        assert_eq!(
            effect("LEVEL_END_ADD_COIN", &["15"], LASTING),
            Some(ChanceEffect::ActCoin { coin: 15, is_lasting: true })
        );
        assert_eq!(effect("REFRESH_ADD_COIN", &["80"], LASTING), None);
    }

    #[test]
    fn only_a_reworked_cache_with_known_effects_is_offered() {
        let tables = role_combat_tables();

        assert_eq!(offered_chances(&tables, PLAIN), [REFRESH_CHANCE]);
        assert_eq!(offered_chances(&tables, RARE), [COIN_CHANCE]);
    }

    #[test]
    fn a_cache_that_takes_one_effect_adds_the_coin_of_one() {
        let tables = role_combat_tables();
        let mut run = run_at_start();

        let coin = open_chance(&mut run, &tables, COIN_CHANCE, &mut WorldRng::from_seed(3));

        assert!([20, 60, 90].contains(&coin), "{coin}");
        assert_eq!(run.chances, [COIN_CHANCE]);
    }

    #[test]
    fn a_refresh_cache_adds_its_rerolls() {
        let tables = role_combat_tables();
        let mut run = run_at_start();
        let before = run.event_refreshes;

        let coin = open_chance(
            &mut run,
            &tables,
            REFRESH_CHANCE,
            &mut WorldRng::from_seed(3),
        );

        assert_eq!((coin, run.event_refreshes), (0, before + 2));
    }
}
