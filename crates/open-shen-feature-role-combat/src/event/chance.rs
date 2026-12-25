//! What a Mystery Cache does to a run, and which ones a run may be offered.

use open_shen_ecs::prelude::*;
use open_shen_resources::{RoleCombatChanceEffectRow, RoleCombatChanceRow, RoleCombatTables};

use crate::event::popup::{CacheChange, CacheResult};
use crate::event::{CardKind, Event, RARE, RARE_CACHE};
use crate::run::Run;
use crate::run::cast::CastSource;

/// The caches of the seasons since the fourth. Earlier ones are superseded by these.
const REWORKED_CHANCES: u32 = 100;
const CHANCE_SERIES: u32 = 1000;
/// Each has a later twin under the same title, so we only offer that one.
const TWINS: [u32; 6] = [100, 101, 102, 103, 1104, 2101];

const LASTING: &str = "ROLE_COMBAT_ROUND_TIMING_TYPE_LASTING";
/// The act was won with the character the same cache marked.
const WITH_MARKED: &str = "USE_CHANCE_MARK_AVATAR_CUR_ROUND";

/// `RoleCombatAvatarTag` rows.
const EVERY_ALTERNATE: u32 = 1;
const SPECIAL_GUESTS: u32 = 9;

/// The effects we apply. A cache with any other is never drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChanceEffect {
    AddCoin(u32),
    LoseAllCoin,
    AddRefreshes(u32),
    /// Alternates of a tag join the Principal Cast.
    AddAvatars {
        tag: u32,
        count: u32,
    },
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
    /// Marks a random member with vigor left.
    MarkMember,
    /// Coin for winning the act with the marked member.
    MarkedCoin(u32),
    MoreEvents(u32),
    MoreAvatarOffers(u32),
    AvatarRefreshes(u32),
    /// More cards on each companion or cache event.
    MoreCards {
        kind: CardKind,
        count: u32,
    },
    /// How often a cache event may lay its cards out again.
    CacheRedraws(u32),
    EventCost {
        kind: CardKind,
        /// `None` for every variant of the kind.
        quality: Option<u32>,
        change: i32,
    },
    /// Every queue has a Companion: Random with this many cards.
    SureCompanion(u32),
    /// A rare cache of this cost takes the place of an event of the queue.
    RareCache {
        offers: u32,
        cost: u32,
    },
    /// Coin for the first time the run has none.
    CoinReserve(u32),
    BlessingLevel(u32),
    /// The cache isn't kept among the run's own.
    ForgetCache,
}

impl ChanceEffect {
    fn of(row: &RoleCombatChanceEffectRow) -> Option<Self> {
        let number = |index: usize| -> Option<u32> { row.params.get(index)?.parse().ok() };
        // One param may hold a whole case: its quality, cards and cost.
        let part = |index: usize, place: usize| -> Option<u32> {
            row.params.get(index)?.split(',').nth(place)?.parse().ok()
        };
        let coin = |sign: i32| -> Option<Self> {
            let coin = sign * i32::try_from(number(0)?).ok()?;

            Some(Self::ActCoin { coin, is_lasting: row.timing == LASTING })
        };

        match row.effect_type.as_str() {
            "AFTER_SELECT_CARD_ADD_COIN" => number(0).map(Self::AddCoin),
            "AFTER_SELECT_CARD_MAY_LOSE_COIN" => Some(Self::LoseAllCoin),
            "AFTER_SELECT_CARD_ADD_REFRESH_COUNT" => number(0).map(Self::AddRefreshes),
            "AFTER_SELECT_CARD_ADD_AVATAR" => {
                let (tag, count) = (number(0)?, number(1)?);

                Some(Self::AddAvatars { tag, count })
            }
            "AFTER_SELECT_CARD_ADD_AVATAR_AVAILABLE_COUNT" => {
                let (members, vigor) = (number(1)?, number(2)?);

                Some(Self::RestoreVigor { members, vigor })
            }
            "AFTER_SELECT_CARD_RECALL_UNAVAILABLE_AVATAR" => number(0).map(Self::Recall),
            "SELECT_AVATAR_FORBIDDEN" => Some(Self::ForbidAvatar),
            "AFTER_SELECT_CARD_MARK_AVAILABLE_AVATAR" if number(0) == Some(1) => {
                Some(Self::MarkMember)
            }
            "LEVEL_END_ADD_COIN" if row.cond == WITH_MARKED => number(0).map(Self::MarkedCoin),
            "LEVEL_END_ADD_COIN" => coin(1),
            "LEVEL_END_SUB_REWARD_COIN" => coin(-1),
            "REFRESH_ADD_QUEUE_SIZE" => number(0).map(Self::MoreEvents),
            "SELECT_AVATAR_ADD_AVATAR_CANDIDATE_NUM" => number(0).map(Self::MoreAvatarOffers),
            "SELECT_AVATAR_ADD_REFRESH_CANDIDIATE_COUNT" => number(0).map(Self::AvatarRefreshes),
            "OPEN_ADD_CARD_CANDIDIATE_NUM" => {
                let kind = CardKind::from_wire(number(0)?)?;

                Some(Self::MoreCards { kind, count: number(1)? })
            }
            "OPEN_ADD_REFRESH_CANDIDIATE_COUNT" if number(0) == Some(CardKind::Chance as u32) => {
                number(1).map(Self::CacheRedraws)
            }
            "REFRESH_CHANGE_CARD_EVENT_CASE_COST" => Some(Self::EventCost {
                kind: CardKind::from_wire(number(0)?)?,
                quality: number(2),
                change: row.params.get(1)?.parse().ok()?,
            }),
            "REFRESH_ADD_AVATAR_CARD_EVENT_CASE" => part(0, 1).map(Self::SureCompanion),
            "REFRESH_ADD_CHANCE_CARD_EVENT_CASE" => {
                let (offers, cost) = (part(1, 1)?, part(1, 2)?);

                Some(Self::RareCache { offers, cost })
            }
            "REFRESH_ADD_COIN" => number(0).map(Self::CoinReserve),
            "AFTER_SELECT_CARD_ADD_BUILD_ALL_SGV_VALUE" => number(0).map(Self::BlessingLevel),
            "AFTER_SELECT_CARD_RECALL_AFFILIATED_CHANCE_CARD" => Some(Self::ForgetCache),
            _ => None,
        }
    }
}

impl Run {
    /// The caches a plain or a rare draw may offer: the reworked ones whose every effect we apply.
    ///
    /// One that would do nothing now, or lasts and is owned already, waits.
    pub(crate) fn offered_chances(&self, tables: &RoleCombatTables, quality: u32) -> Vec<u32> {
        tables
            .chances
            .iter()
            .filter(|chance| chance.id % CHANCE_SERIES >= REWORKED_CHANCES)
            .filter(|chance| !TWINS.contains(&chance.id))
            .filter(|chance| is_rare(chance.tag) == (quality == RARE))
            .filter(|chance| effects(tables, chance.id).is_some())
            .filter(|chance| !self.is_blocked(tables, chance))
            .filter(|chance| !(self.chances.contains(&chance.id) && lasts(tables, chance)))
            .map(|chance| chance.id)
            .collect()
    }

    /// Does the cache need a character the run doesn't have? The client greys it out then.
    fn is_blocked(&self, tables: &RoleCombatTables, chance: &RoleCombatChanceRow) -> bool {
        let number = |index: usize| -> Option<u32> { chance.cond_params.get(index)?.parse().ok() };
        let (Some(wanted), Some(param)) = (number(0), number(1)) else {
            return false;
        };

        let count = match chance.cond.as_str() {
            "TAG_AVATAR_NUM_LESS_THAN" => self.tagged_alternates(tables, param).len(),
            "USE_COUNT_SELECTED_AVATAR_NUM_LESS_THAN" => {
                let spent = self.principal.iter().filter(|member| member.used >= param);

                spent.count()
            }
            _ => return false,
        };

        u32::try_from(count).is_ok_and(|count| count < wanted)
    }

    /// No cache names an element's tag, so those have nobody.
    fn tagged_alternates(&self, tables: &RoleCombatTables, tag: u32) -> Vec<CastSource> {
        let guests = self.season_guests(tables);
        let alternates = self.alternates.iter().copied();

        alternates
            .filter(|source| match tag {
                EVERY_ALTERNATE => true,
                SPECIAL_GUESTS => guests.contains(&source.avatar().0),
                _ => false,
            })
            .collect()
    }
}

fn is_rare(tag: u32) -> bool {
    matches!(tag, 200..=299 | 2000..=2999)
}

fn lasts(tables: &RoleCombatTables, chance: &RoleCombatChanceRow) -> bool {
    chance
        .effect_ids
        .iter()
        .filter_map(|id| tables.chance_effects.get(*id))
        .any(|effect| effect.timing == LASTING)
}

/// Each with its row's id, `None` when one of them is an effect we don't apply.
fn effects(tables: &RoleCombatTables, chance: u32) -> Option<Vec<(u32, ChanceEffect)>> {
    let chance = tables.chances.get(chance)?;

    chance
        .effect_ids
        .iter()
        .map(|id| Some((*id, ChanceEffect::of(tables.chance_effects.get(*id)?)?)))
        .collect()
}

/// Applies a cache to the run. The coin among its results is left to pay.
pub(crate) fn open_chance(
    run: &mut Run,
    tables: &RoleCombatTables,
    chance: u32,
    rng: &mut WorldRng,
) -> Vec<CacheResult> {
    let mut effects = effects(tables, chance).unwrap_or_default();
    let takes_one = tables.chances.get(chance).is_some_and(|row| row.takes_one);
    if takes_one {
        let weighted: Vec<_> = effects.iter().map(|effect| (*effect, 1)).collect();
        effects = rng.pick_weighted(&weighted).copied().into_iter().collect();
    }

    let is_kept = !effects
        .iter()
        .any(|(_, effect)| *effect == ChanceEffect::ForgetCache);
    if is_kept {
        run.chances.push(chance);
    }

    effects
        .into_iter()
        .filter_map(|(effect, change)| {
            let change = apply(run, tables, change, rng)?;

            Some(CacheResult { chance, effect, change })
        })
        .collect()
}

/// The coin of a reserve the run just used up, as that cache's result.
pub(crate) fn reserve_result(
    run: &Run,
    tables: &RoleCombatTables,
    coin: u32,
) -> Option<CacheResult> {
    let (chance, effect) = run.chances.iter().find_map(|chance| {
        let effects = effects(tables, *chance)?;
        let reserve = effects
            .iter()
            .find(|(_, effect)| matches!(effect, ChanceEffect::CoinReserve(_)))?;

        Some((*chance, reserve.0))
    })?;

    Some(CacheResult {
        chance,
        effect,
        change: CacheChange::Coin(i64::from(coin)),
    })
}

/// What the client tells in a popup, `None` for an effect that only shows later.
fn apply(
    run: &mut Run,
    tables: &RoleCombatTables,
    effect: ChanceEffect,
    rng: &mut WorldRng,
) -> Option<CacheChange> {
    match effect {
        ChanceEffect::AddCoin(coin) => return Some(CacheChange::Coin(i64::from(coin))),
        ChanceEffect::LoseAllCoin => return Some(CacheChange::Coin(-i64::from(run.coin))),
        ChanceEffect::CoinReserve(coin) if run.coin == 0 => {
            return Some(CacheChange::Coin(i64::from(coin)));
        }
        ChanceEffect::CoinReserve(coin) => run.effects.coin_reserve += coin,
        ChanceEffect::AddRefreshes(count) => run.event_refreshes += count,
        ChanceEffect::AddAvatars { tag, count } => {
            let tagged = run.tagged_alternates(tables, tag);

            return Some(CacheChange::Joined(run.join_random(&tagged, count, rng)));
        }
        ChanceEffect::RestoreVigor { members, vigor } => {
            return Some(CacheChange::Restored(
                run.restore_vigor(members, vigor, rng),
            ));
        }
        ChanceEffect::Recall(count) => {
            return Some(CacheChange::Recalled(run.recall_spent(count)));
        }
        ChanceEffect::MarkMember => {
            run.mark_member(rng);

            return Some(CacheChange::Marked(
                run.effects.marked.into_iter().collect(),
            ));
        }
        ChanceEffect::MarkedCoin(coin) => run.effects.marked_coin += coin,
        ChanceEffect::ForbidAvatar => run.effects.no_avatar = true,
        ChanceEffect::ActCoin { coin, is_lasting: true } => run.effects.run_coin += coin,
        ChanceEffect::ActCoin { coin, is_lasting: false } => run.effects.act_coin += coin,
        ChanceEffect::MoreEvents(count) => run.effects.events += count,
        ChanceEffect::MoreAvatarOffers(count) => run.effects.avatar_offers += count,
        ChanceEffect::AvatarRefreshes(count) => run.effects.avatar_refreshes += count,
        ChanceEffect::MoreCards { kind, count } => match kind {
            CardKind::Avatar => run.effects.companion_cards += count,
            CardKind::Chance => run.effects.cache_cards += count,
            CardKind::Fight | CardKind::Blessing => {}
        },
        ChanceEffect::CacheRedraws(count) => run.effects.cache_redraws += count,
        ChanceEffect::EventCost { kind, quality, change } => match (kind, quality) {
            (CardKind::Avatar, None) => run.effects.companion_cost += change,
            (CardKind::Avatar, Some(_)) => run.effects.invitation_cost += change,
            (CardKind::Blessing, _) => run.effects.blessing_cost += change,
            (CardKind::Fight | CardKind::Chance, _) => {}
        },
        ChanceEffect::SureCompanion(cards) => run.effects.sure_companion = cards,
        ChanceEffect::RareCache { offers, cost } => {
            run.replace_event(Event { offers, cost, ..RARE_CACHE }, rng);
        }
        ChanceEffect::BlessingLevel(levels) => run.effects.blessing_levels += levels,
        ChanceEffect::ForgetCache => {}
    }

    None
}

#[cfg(test)]
mod tests {
    use open_shen_resources::Table;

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
        assert_eq!(effect("LEVEL_END_DOUBLE_EXTRA_COIN", &[], ""), None);
    }

    #[test]
    fn coin_for_the_marked_member_is_not_the_coin_of_any_win() {
        let row = RoleCombatChanceEffectRow {
            effect_type: "LEVEL_END_ADD_COIN".to_owned(),
            params: vec!["20".to_owned()],
            cond: WITH_MARKED.to_owned(),
            ..RoleCombatChanceEffectRow::default()
        };

        assert_eq!(ChanceEffect::of(&row), Some(ChanceEffect::MarkedCoin(20)));
    }

    #[test]
    fn an_effect_on_the_events_reads_their_kind_quality_cards_and_cost() {
        let cost = "REFRESH_CHANGE_CARD_EVENT_CASE_COST";
        let cards = "OPEN_ADD_CARD_CANDIDIATE_NUM";

        let read = [
            effect(cost, &["5", "10", ""], LASTING),
            effect(cost, &["2", "-20", "3"], LASTING),
            effect(cards, &["2", "1", ""], LASTING),
            effect("OPEN_ADD_REFRESH_CANDIDIATE_COUNT", &["4", "1"], LASTING),
            effect("REFRESH_ADD_AVATAR_CARD_EVENT_CASE", &["1,3,1,80"], LASTING),
            effect(
                "REFRESH_ADD_CHANCE_CARD_EVENT_CASE",
                &["200,201", "2,2,15"],
                "",
            ),
        ];

        let wanted = [
            ChanceEffect::EventCost {
                kind: CardKind::Blessing,
                quality: None,
                change: 10,
            },
            ChanceEffect::EventCost {
                kind: CardKind::Avatar,
                quality: Some(3),
                change: -20,
            },
            ChanceEffect::MoreCards { kind: CardKind::Avatar, count: 1 },
            ChanceEffect::CacheRedraws(1),
            ChanceEffect::SureCompanion(3),
            ChanceEffect::RareCache { offers: 2, cost: 15 },
        ];
        assert_eq!(read, wanted.map(Some));
    }

    fn applied(run: &mut Run, effect: ChanceEffect) -> Option<CacheChange> {
        let tables = role_combat_tables();

        apply(run, &tables, effect, &mut WorldRng::from_seed(3))
    }

    #[test]
    fn a_reserve_pays_once_as_the_coin_runs_out_or_at_once_without_any() {
        let mut run = run_at_start();
        let kept = applied(&mut run, ChanceEffect::CoinReserve(80));
        let spent = -i64::from(run.coin);

        run.change_coin(spent).unwrap();
        let saved = (run.take_reserve(), run.take_reserve());
        let at_once = applied(&mut run, ChanceEffect::CoinReserve(80));

        assert_eq!((kept, saved), (None, (Some(80), None)));
        assert_eq!(at_once, Some(CacheChange::Coin(80)));
    }

    #[test]
    fn a_mark_pays_once_and_only_in_a_team_with_the_marked_member() {
        let mut run = run_at_start();

        let marked = applied(&mut run, ChanceEffect::MarkMember);
        applied(&mut run, ChanceEffect::MarkedCoin(20));
        let member = run.effects.marked.unwrap();
        let without = run.take_marked_coin();
        run.team = vec![member];
        let with = (run.take_marked_coin(), run.take_marked_coin());

        assert_eq!(marked, Some(CacheChange::Marked(vec![member])));
        assert_eq!((without, with), (0, (20, 0)));
    }

    #[test]
    fn a_blessing_cache_raises_the_blessing_level() {
        let tables = role_combat_tables();
        let mut run = run_at_start();
        let before = run.blessing_level(&tables);

        applied(&mut run, ChanceEffect::BlessingLevel(1));

        assert_eq!(run.blessing_level(&tables), before + 1);
    }

    #[test]
    fn a_cache_for_special_guests_takes_no_other_alternate() {
        let mut run = run_at_start();
        run.alternates = vec![CastSource::Own(FURINA)];
        let effect = ChanceEffect::AddAvatars { tag: SPECIAL_GUESTS, count: 1 };

        applied(&mut run, effect);
        let without = run.alternates.len();
        run.alternates.push(CastSource::Own(ALTERNATE));
        applied(&mut run, effect);

        assert_eq!(
            (without, run.alternates),
            (1, vec![CastSource::Own(FURINA)])
        );
    }

    /// The tables with one plain cache alone, its effect of `timing`.
    fn tables_with(chance: RoleCombatChanceRow, timing: &str) -> RoleCombatTables {
        let effect = RoleCombatChanceEffectRow {
            effect_id: 1,
            effect_type: "SELECT_AVATAR_FORBIDDEN".to_owned(),
            timing: timing.to_owned(),
            ..RoleCombatChanceEffectRow::default()
        };
        let chance = RoleCombatChanceRow { tag: 10, effect_ids: vec![1], ..chance };

        RoleCombatTables {
            chances: Table::from_rows("chances", vec![chance]).unwrap(),
            chance_effects: Table::from_rows("effects", vec![effect]).unwrap(),
            ..role_combat_tables()
        }
    }

    #[test]
    fn a_cache_waits_while_it_would_do_nothing_or_its_twin_or_itself_stands_for_it() {
        let needs_spent = RoleCombatChanceRow {
            id: 2105,
            cond: "USE_COUNT_SELECTED_AVATAR_NUM_LESS_THAN".to_owned(),
            cond_params: vec!["1".to_owned(), "2".to_owned(), String::new()],
            ..RoleCombatChanceRow::default()
        };
        let blocked = tables_with(needs_spent, "");
        let twin = tables_with(
            RoleCombatChanceRow { id: TWINS[0], ..Default::default() },
            "",
        );
        let lasting = tables_with(
            RoleCombatChanceRow { id: 115, ..Default::default() },
            LASTING,
        );
        let mut run = run_at_start();

        let fresh = run.offered_chances(&blocked, PLAIN);
        run.principal[0].used = 2;
        let spent = run.offered_chances(&blocked, PLAIN);
        let first = run.offered_chances(&lasting, PLAIN);
        run.chances.push(115);

        assert_eq!((fresh, spent, first), (vec![], vec![2105], vec![115]));
        assert!(run.offered_chances(&twin, PLAIN).is_empty());
        assert!(run.offered_chances(&lasting, PLAIN).is_empty());
    }

    #[test]
    fn only_a_reworked_cache_with_known_effects_is_offered() {
        let tables = role_combat_tables();

        let run = run_at_start();

        assert_eq!(run.offered_chances(&tables, PLAIN), [REFRESH_CHANCE]);
        assert_eq!(run.offered_chances(&tables, RARE), [COIN_CHANCE]);
    }

    #[test]
    fn a_cache_that_takes_one_effect_adds_the_coin_of_one() {
        let tables = role_combat_tables();
        let mut run = run_at_start();

        let results = open_chance(&mut run, &tables, COIN_CHANCE, &mut WorldRng::from_seed(3));

        let coins: Vec<_> = results.iter().map(|result| result.change.coin()).collect();
        assert!(matches!(coins[..], [20 | 60 | 90]), "{coins:?}");
        assert_eq!(run.chances, [COIN_CHANCE]);
    }

    #[test]
    fn a_refresh_cache_adds_its_rerolls() {
        let tables = role_combat_tables();
        let mut run = run_at_start();
        let before = run.event_refreshes;

        let results = open_chance(
            &mut run,
            &tables,
            REFRESH_CHANCE,
            &mut WorldRng::from_seed(3),
        );

        assert_eq!((results, run.event_refreshes), (vec![], before + 2));
    }
}
