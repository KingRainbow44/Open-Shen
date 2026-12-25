//! The events between two acts: the queue a run draws, what opening one costs and offers.

pub(crate) mod blessing;
pub(crate) mod chance;
pub(crate) mod handlers;
pub(crate) mod popup;

use open_shen_ecs::prelude::*;
use open_shen_resources::{RoleCombatBuildTagRow, RoleCombatTables};
use open_shen_types::Retcode;

use crate::event::chance::open_chance;
use crate::event::popup::CacheResult;
use crate::fight::level::Act;
use crate::run::cast::CastSource;
use crate::run::{Run, RunState};

/// The 7.x card kinds, with their wire values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CardKind {
    Fight = 1,
    Avatar = 2,
    Chance = 4,
    Blessing = 5,
}

impl CardKind {
    pub(crate) fn from_wire(value: u32) -> Option<Self> {
        [Self::Fight, Self::Avatar, Self::Chance, Self::Blessing]
            .into_iter()
            .find(|kind| *kind as u32 == value)
    }
}

/// A card an opened event offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Card {
    Avatar(CastSource),
    Chance(u32),
    /// A `RoleCombatBuildRow`.
    Blessing(u32),
}

/// The variants of a kind the client titles apart.
pub(crate) const PLAIN: u32 = 1;
/// How many cards a plain companion or cache offers.
pub(crate) const PLAIN_OFFERS: u32 = 2;
const INVITATION: u32 = 3;
pub(crate) const RARE: u32 = 2;

/// Companion: Random.
const COMPANION: Event = Event::of(CardKind::Avatar, PLAIN, PLAIN_OFFERS, 80);
/// Companion: Invite.
const COMPANION_INVITATION: Event = Event::of(CardKind::Avatar, INVITATION, 6, 100);
const CACHE: Event = Event::of(CardKind::Chance, PLAIN, PLAIN_OFFERS, 0);
pub(crate) const RARE_CACHE: Event = Event::of(CardKind::Chance, RARE, 2, 40);

/// How likely an event is each kind, among those that still have something to offer.
const COMPANION_WEIGHT: u32 = 15;
const INVITATION_WEIGHT: u32 = 1;
const BLESSING_WEIGHT: u32 = 6;
const CACHE_WEIGHT: u32 = 4;
const RARE_CACHE_WEIGHT: u32 = 1;

/// One paid companion event in this many gets External Audience Support.
const SUPPORT_ODDS: u32 = 8;

/// One event of the queue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Event {
    pub(crate) kind: CardKind,
    /// The variant of its kind, 1 for the plain one.
    pub(crate) quality: u32,
    /// How many cards it lays out, when there are that many.
    pub(crate) offers: u32,
    pub(crate) cost: u32,
    /// The `RoleCombatBuildTagRow` of a blessing, else 0.
    pub(crate) tag: u32,
    /// The act of a fight.
    pub(crate) act: Act,
    /// Empty until it is opened.
    pub(crate) cards: Vec<Card>,
    /// How often an opened event may still lay its cards out again.
    pub(crate) redraws: u32,
}

impl Event {
    const fn of(kind: CardKind, quality: u32, offers: u32, cost: u32) -> Self {
        Self {
            kind,
            quality,
            offers,
            cost,
            tag: 0,
            act: Act { level: 0, round: 0, tarot: 0 },
            cards: Vec::new(),
            redraws: 0,
        }
    }

    pub(crate) fn fight(act: Act) -> Self {
        Self { act, ..Self::of(CardKind::Fight, PLAIN, 0, 0) }
    }

    fn blessing(step: &RoleCombatBuildTagRow) -> Self {
        let offers = u32::try_from(step.build_ids.len()).unwrap_or(u32::MAX);

        Self {
            tag: step.id,
            ..Self::of(CardKind::Blessing, PLAIN, offers, step.cost)
        }
    }

    #[cfg(test)]
    pub(crate) fn companion() -> Self {
        COMPANION
    }
}

impl Run {
    /// Fills an empty queue: the round's acts, the open arcana acts, then other events.
    ///
    /// A round with fewer acts than it may offer gets more of the others.
    pub(crate) fn draw_events(&mut self, tables: &RoleCombatTables, rng: &mut WorldRng) {
        self.events = self.fights().into_iter().map(Event::fight).collect();
        self.picked = None;

        let size = tables
            .difficulties
            .get(self.difficulty.0)
            .map_or(0, |row| row.fight_count + row.event_count);
        let fights = u32::try_from(self.next_levels.len()).unwrap_or(u32::MAX);
        let others = size.saturating_sub(fights) + self.effects.events;
        for place in 0..others {
            let sure = self.sure_companion().filter(|_| place == 0);
            let Some(event) = sure.or_else(|| self.draw_event(tables, rng)) else {
                break;
            };
            self.events.push(event);
        }
    }

    /// The companion a cache put into every queue, while there is an alternate to join.
    fn sure_companion(&self) -> Option<Event> {
        let offers = self.effects.sure_companion;

        (offers > 0 && !self.alternates.is_empty()).then_some(Event { offers, ..COMPANION })
    }

    /// Puts `event` in the place of a random one of the queue, acts aside.
    pub(crate) fn replace_event(&mut self, event: Event, rng: &mut WorldRng) {
        let places: Vec<(usize, u32)> = (0..self.events.len())
            .filter(|place| self.events[*place].kind != CardKind::Fight)
            .map(|place| (place, 1))
            .collect();
        match rng.pick_weighted(&places) {
            Some(place) => self.events[*place] = event,
            None => self.events.push(event),
        }
    }

    /// What opening `event` costs after the run's caches.
    pub(crate) fn cost(&self, event: &Event) -> u32 {
        let effects = &self.effects;
        let change = match event.kind {
            CardKind::Avatar if event.quality == INVITATION => {
                effects.companion_cost + effects.invitation_cost
            }
            CardKind::Avatar => effects.companion_cost,
            CardKind::Blessing => effects.blessing_cost,
            CardKind::Fight | CardKind::Chance => 0,
        };

        event.cost.saturating_add_signed(change)
    }

    /// How many cards `event` lays out after the run's caches, when there are that many.
    fn offers(&self, event: &Event) -> u32 {
        let more = match event.kind {
            CardKind::Avatar => self.effects.companion_cards,
            CardKind::Chance => self.effects.cache_cards,
            CardKind::Fight | CardKind::Blessing => 0,
        };

        event.offers + more
    }

    /// How often `event` may lay its cards out again.
    pub(crate) fn redraws(&self, event: &Event) -> u32 {
        if event.kind == CardKind::Chance && event.cards.is_empty() {
            self.effects.cache_redraws
        } else {
            event.redraws
        }
    }

    pub(crate) fn reroll_events(
        &mut self,
        tables: &RoleCombatTables,
        rng: &mut WorldRng,
    ) -> Result<(), Retcode> {
        if !self.may_pick_event() || self.opened().is_some() {
            return Err(Retcode::FAIL);
        }

        let Some(left) = self.event_refreshes.checked_sub(1) else {
            return Err(Retcode::ROLE_COMBAT_REFRESH_COUNT_NOT_ENOUGH);
        };

        self.event_refreshes = left;
        self.state = RunState::ReadySelectCard;
        self.draw_events(tables, rng);

        Ok(())
    }

    /// Any event that has something to offer, a blessing's step only once per queue.
    fn draw_event(&self, tables: &RoleCombatTables, rng: &mut WorldRng) -> Option<Event> {
        let mut drawn = Vec::new();
        if !self.alternates.is_empty() {
            drawn.push((COMPANION, COMPANION_WEIGHT));
            drawn.push((COMPANION_INVITATION, INVITATION_WEIGHT));
        }

        let queued = |tag: u32| self.events.iter().any(|event| event.tag == tag);
        let steps = self.next_steps(tables).into_iter();
        let steps: Vec<_> = steps
            .filter(|step| !queued(step.id))
            .map(|step| (Event::blessing(step), 1))
            .collect();
        if let Some(blessing) = rng.pick_weighted(&steps) {
            drawn.push((blessing.clone(), BLESSING_WEIGHT));
        }

        for (cache, weight) in [(CACHE, CACHE_WEIGHT), (RARE_CACHE, RARE_CACHE_WEIGHT)] {
            if !self.offered_chances(tables, cache.quality).is_empty() {
                drawn.push((cache, weight));
            }
        }

        rng.pick_weighted(&drawn).cloned()
    }

    /// The paid event whose cards wait on a pick.
    pub(crate) fn opened(&self) -> Option<usize> {
        self.picked
            .filter(|index| self.events[*index].kind != CardKind::Fight)
    }

    /// Picks an event: a fight becomes the next act, any other is paid and lays out its cards.
    ///
    /// Returns what it costs.
    pub(crate) fn open_event(
        &mut self,
        tables: &RoleCombatTables,
        index: u32,
        rng: &mut WorldRng,
    ) -> Result<u32, Retcode> {
        if !self.may_pick_event() || self.opened().is_some() {
            return Err(Retcode::FAIL);
        }

        let index = usize::try_from(index).map_err(|_| Retcode::FAIL)?;
        let event = self.events.get(index).ok_or(Retcode::FAIL)?;
        let cost = self.cost(event);
        if self.coin < cost {
            return Err(Retcode::ROLE_COMBAT_COIN_NOT_ENOUGH);
        }

        // A fight left as the picked event keeps the client's page blank.
        if event.kind == CardKind::Fight {
            self.act = event.act;
            self.state = RunState::ReadyEnterFight;
            return Ok(cost);
        }

        // Another companion may have taken the last alternate since the queue was drawn.
        let cards = self.lay_out(tables, event, rng);
        if cards.is_empty() {
            return Err(Retcode::FAIL);
        }

        let redraws = self.redraws(event);
        self.events[index].redraws = redraws;
        self.events[index].cards = cards;
        self.picked = Some(index);
        self.state = RunState::ReadySelectCard;

        Ok(cost)
    }

    /// The offered alternate that brings External Audience Support to the companion just opened.
    pub(crate) fn roll_support(&self, rng: &mut WorldRng) -> Option<CastSource> {
        let event = &self.events[self.opened()?];
        let offered: Vec<_> = event
            .cards
            .iter()
            .filter_map(|card| match card {
                Card::Avatar(source) => Some((*source, 1)),
                Card::Chance(_) | Card::Blessing(_) => None,
            })
            .collect();
        if offered.is_empty() || !rng.chance(1, SUPPORT_ODDS) {
            return None;
        }

        rng.pick_weighted(&offered).copied()
    }

    /// How many cards `event` offers, and how many of them there are.
    pub(crate) fn candidates(&self, tables: &RoleCombatTables, event: &Event) -> (u32, u32) {
        let pool = match event.kind {
            CardKind::Fight => return (0, 0),
            _ if !event.cards.is_empty() => event.cards.len(),
            CardKind::Avatar => self.alternates.len(),
            CardKind::Chance => self.offered_chances(tables, event.quality).len(),
            CardKind::Blessing => blessing_builds(tables, event.tag).len(),
        };
        let available = u32::try_from(pool).unwrap_or(u32::MAX);
        let laid_out = u32::try_from(event.cards.len()).unwrap_or(u32::MAX);
        // An event saved before events had their own count is opened with more cards than that.
        let offered = self.offers(event).max(laid_out);

        (offered, available.min(offered))
    }

    /// Gives back what an opened event without a card to take cost, as nothing else closes it.
    pub(crate) fn refund_empty_event(&mut self) {
        let Some(opened) = self.opened() else {
            return;
        };
        let event = &self.events[opened];
        if !event.cards.is_empty() {
            return;
        }

        self.coin = self.coin.saturating_add(self.cost(event));
        self.close_event();
    }

    fn lay_out(&self, tables: &RoleCombatTables, event: &Event, rng: &mut WorldRng) -> Vec<Card> {
        match event.kind {
            CardKind::Fight => Vec::new(),
            CardKind::Avatar => sample(&self.alternates, self.offers(event), rng)
                .into_iter()
                .map(Card::Avatar)
                .collect(),
            CardKind::Chance => {
                let chances = self.offered_chances(tables, event.quality);

                sample(&chances, self.offers(event), rng)
                    .into_iter()
                    .map(Card::Chance)
                    .collect()
            }
            CardKind::Blessing => blessing_builds(tables, event.tag)
                .iter()
                .map(|build| Card::Blessing(*build))
                .collect(),
        }
    }

    /// Lays the opened event's cards out again, at no cost.
    pub(crate) fn redraw_cards(
        &mut self,
        tables: &RoleCombatTables,
        rng: &mut WorldRng,
    ) -> Result<(), Retcode> {
        let opened = self.opened().ok_or(Retcode::FAIL)?;
        let event = &self.events[opened];
        let left = event
            .redraws
            .checked_sub(1)
            .ok_or(Retcode::ROLE_COMBAT_REFRESH_COUNT_NOT_ENOUGH)?;

        let cards = self.lay_out(tables, event, rng);
        self.events[opened].cards = cards;
        self.events[opened].redraws = left;

        Ok(())
    }

    /// Takes a card of the opened event, which leaves the queue.
    ///
    /// Returns the card and what it did, the coin still to pay.
    pub(crate) fn take_card(
        &mut self,
        tables: &RoleCombatTables,
        index: u32,
        rng: &mut WorldRng,
    ) -> Result<(Card, Vec<CacheResult>), Retcode> {
        let opened = self.opened().ok_or(Retcode::FAIL)?;
        let index = usize::try_from(index).map_err(|_| Retcode::FAIL)?;
        let card = *self.events[opened].cards.get(index).ok_or(Retcode::FAIL)?;

        self.close_event();

        let results = match card {
            Card::Avatar(source) => {
                self.join(source);
                Vec::new()
            }
            Card::Chance(chance) => open_chance(self, tables, chance, rng),
            Card::Blessing(build) => {
                self.builds.push(build);
                Vec::new()
            }
        };

        Ok((card, results))
    }

    /// Drops the opened event, its cost with it.
    pub(crate) fn close_event(&mut self) -> bool {
        let Some(opened) = self.opened() else {
            return false;
        };
        self.events.remove(opened);
        self.picked = None;

        true
    }
}

/// The builds a blessing's step offers.
fn blessing_builds(tables: &RoleCombatTables, step: u32) -> &[u32] {
    tables
        .build_tags
        .get(step)
        .map_or(&[], |step| &step.build_ids)
}

/// `count` different items, all of them when there are fewer.
pub(crate) fn sample<T: Copy + PartialEq>(items: &[T], count: u32, rng: &mut WorldRng) -> Vec<T> {
    let mut left: Vec<(T, u32)> = items.iter().map(|item| (*item, 1)).collect();
    let mut picked = Vec::new();
    for _ in 0..count {
        let Some(item) = rng.pick_weighted(&left).copied() else {
            break;
        };
        left.retain(|(other, _)| *other != item);
        picked.push(item);
    }

    picked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::Fight;
    use crate::testing::*;

    fn rng() -> WorldRng {
        WorldRng::from_seed(7)
    }

    /// A run at its first pick, its queue drawn.
    fn drawn() -> Run {
        let mut run = run_at_start();
        run.draw_events(&role_combat_tables(), &mut rng());

        run
    }

    /// A run holding one event of `kind` behind its fight.
    fn holding(kind: CardKind) -> Run {
        let mut run = drawn();
        run.coin = 100;
        run.events.truncate(1);
        run.events.push(Event::of(kind, PLAIN, 2, 40));

        run
    }

    #[test]
    fn the_queue_opens_with_the_round_s_acts_and_other_events_fill_it_up() {
        let tables = role_combat_tables();
        let mut one = run_at_start();
        let mut two = run_at_start();
        two.next_levels = vec![FIRST_LEVEL, OTHER_FIRST_LEVEL];

        one.draw_events(&tables, &mut rng());
        two.draw_events(&tables, &mut rng());

        let size = (FIGHT_COUNT + EVENT_COUNT) as usize;
        assert_eq!((one.events.len(), two.events.len()), (size, size));
        let act = |level| Act { level, round: 1, tarot: 0 };
        assert_eq!(two.events[0].act, act(FIRST_LEVEL));
        assert_eq!(two.events[1].act, act(OTHER_FIRST_LEVEL));
        let is_fight = |event: &Event| event.kind == CardKind::Fight;
        assert!(!one.events[1..].iter().any(is_fight));
        assert!(!two.events[2..].iter().any(is_fight));
    }

    #[test]
    fn a_blessing_s_step_is_queued_once_and_its_card_owns_the_build() {
        let tables = role_combat_tables();
        let mut run = run_at_start();
        run.alternates.clear();
        run.effects.events = 60;

        run.draw_events(&tables, &mut rng());

        let steps = run.events.iter().filter(|event| event.tag != 0);
        let mut tags: Vec<u32> = steps.map(|event| event.tag).collect();
        tags.sort_unstable();
        assert_eq!(tags, [1, 6]);

        let place = run.events.iter().position(|event| event.tag == 1).unwrap();
        let place = u32::try_from(place).unwrap();
        let paid = run.open_event(&tables, place, &mut rng());
        let taken = run.take_card(&tables, 0, &mut rng());

        assert_eq!(paid, Ok(60));
        assert_eq!(taken, Ok((Card::Blessing(STREAM_ORIGIN), Vec::new())));
        assert_eq!(run.builds, [STREAM_ORIGIN]);
    }

    #[test]
    fn a_plain_cache_is_free_and_a_rare_one_lays_out_the_rare_caches() {
        let tables = role_combat_tables();
        let mut run = holding(CardKind::Chance);
        run.events = vec![CACHE, RARE_CACHE];

        let plain = run.open_event(&tables, 0, &mut rng());
        let plain_cards = run.events[0].cards.clone();
        run.close_event();
        let rare = run.open_event(&tables, 0, &mut rng());

        assert_eq!((plain, rare), (Ok(0), Ok(40)));
        assert_eq!(plain_cards, [Card::Chance(REFRESH_CHANCE)]);
        assert_eq!(run.events[0].cards, [Card::Chance(COIN_CHANCE)]);
    }

    #[test]
    fn caches_change_what_an_event_costs_and_never_below_nothing() {
        let mut run = run_at_start();
        run.effects.companion_cost = -10;
        run.effects.invitation_cost = -20;
        run.effects.blessing_cost = -70;
        let blessing = Event::of(CardKind::Blessing, PLAIN, 1, 60);

        let costs =
            [COMPANION, COMPANION_INVITATION, blessing, RARE_CACHE].map(|one| run.cost(&one));

        assert_eq!(costs, [70, 70, 0, 40]);
    }

    #[test]
    fn a_cache_adds_cards_to_the_events_of_its_kind_alone() {
        let mut run = run_at_start();
        run.effects.companion_cards = 1;

        let offers = [COMPANION, CACHE].map(|event| run.offers(&event));

        assert_eq!(offers, [PLAIN_OFFERS + 1, PLAIN_OFFERS]);
    }

    #[test]
    fn a_sure_companion_heads_the_other_events_of_every_queue_with_an_alternate() {
        let tables = role_combat_tables();
        let mut run = run_at_start();
        run.effects.sure_companion = 3;

        for seed in 0..8 {
            run.draw_events(&tables, &mut WorldRng::from_seed(seed));
            assert_eq!(run.events[1], Event { offers: 3, ..COMPANION });
        }
        run.alternates.clear();
        run.draw_events(&tables, &mut rng());

        let is_companion = |event: &Event| event.kind == CardKind::Avatar;
        assert!(!run.events.iter().any(is_companion));
    }

    #[test]
    fn a_rich_reward_takes_an_event_s_place_never_an_act_s() {
        let cheap = Event { cost: 15, ..RARE_CACHE };
        let mut run = holding(CardKind::Avatar);
        let act = run.events[0].clone();

        run.replace_event(cheap.clone(), &mut rng());
        let replaced = run.events.clone();
        run.events.truncate(1);
        run.replace_event(cheap.clone(), &mut rng());

        assert_eq!(replaced, [act, cheap]);
        assert_eq!(run.events, replaced);
    }

    #[test]
    fn a_cache_s_cards_are_laid_out_again_as_often_as_the_run_may() {
        let tables = role_combat_tables();
        let mut run = holding(CardKind::Chance);
        run.effects.cache_redraws = 1;
        let closed = run.redraw_cards(&tables, &mut rng());

        run.open_event(&tables, 1, &mut rng()).unwrap();
        let shown = run.redraws(&run.events[1]);
        let first = run.redraw_cards(&tables, &mut rng());
        let second = run.redraw_cards(&tables, &mut rng());

        assert_eq!((closed, shown, first), (Err(Retcode::FAIL), 1, Ok(())));
        assert_eq!(second, Err(Retcode::ROLE_COMBAT_REFRESH_COUNT_NOT_ENOUGH));
        assert_eq!(run.events[1].cards.len(), 1);
    }

    #[test]
    fn a_companion_is_never_drawn_without_an_alternate() {
        let tables = role_combat_tables();
        let mut run = run_at_start();
        run.alternates.clear();

        for seed in 0..32 {
            run.draw_events(&tables, &mut WorldRng::from_seed(seed));
            assert!(
                run.events
                    .iter()
                    .all(|event| event.kind != CardKind::Avatar)
            );
        }
    }

    #[test]
    fn picking_the_fight_costs_nothing_and_can_be_changed_for_another_event() {
        let tables = role_combat_tables();
        let mut run = holding(CardKind::Avatar);

        let fight = run.open_event(&tables, 0, &mut rng());
        let (state, act) = (run.state, run.act);
        let companion = run.open_event(&tables, 1, &mut rng());

        assert_eq!((fight, companion), (Ok(0), Ok(40)));
        assert_eq!((state, act), (RunState::ReadyEnterFight, run.events[0].act));
        assert_eq!(
            (run.opened(), run.state),
            (Some(1), RunState::ReadySelectCard)
        );
    }

    #[test]
    fn no_event_is_picked_while_a_fight_is_under_way() {
        let tables = role_combat_tables();
        let mut run = holding(CardKind::Avatar);
        run.state = RunState::ReadyEnterFight;
        run.fight = Fight::UnderWay;

        assert_eq!(run.open_event(&tables, 1, &mut rng()), Err(Retcode::FAIL));
        assert_eq!(run.reroll_events(&tables, &mut rng()), Err(Retcode::FAIL));
    }

    #[test]
    fn an_opened_event_waits_on_its_card() {
        let tables = role_combat_tables();
        let mut run = holding(CardKind::Avatar);
        run.open_event(&tables, 1, &mut rng()).unwrap();

        assert_eq!(run.open_event(&tables, 0, &mut rng()), Err(Retcode::FAIL));
        assert_eq!(run.reroll_events(&tables, &mut rng()), Err(Retcode::FAIL));
    }

    #[test]
    fn an_event_the_coin_does_not_cover_stays_closed() {
        let mut run = holding(CardKind::Avatar);
        run.coin = 39;

        let opened = run.open_event(&role_combat_tables(), 1, &mut rng());

        assert_eq!(opened, Err(Retcode::ROLE_COMBAT_COIN_NOT_ENOUGH));
        assert_eq!(run.opened(), None);
    }

    #[test]
    fn a_companion_card_moves_its_alternate_into_the_principal_cast() {
        let tables = role_combat_tables();
        let mut run = holding(CardKind::Avatar);
        run.open_event(&tables, 1, &mut rng()).unwrap();

        let (card, results) = run.take_card(&tables, 0, &mut rng()).unwrap();

        assert_eq!(card, Card::Avatar(CastSource::Own(ALTERNATE)));
        assert!(results.is_empty());
        assert!(run.alternates.is_empty());
        assert!(
            run.principal
                .iter()
                .any(|member| member.source == CastSource::Own(ALTERNATE))
        );
        assert_eq!((run.events.len(), run.opened()), (1, None));
    }

    #[test]
    fn support_comes_now_and_then_from_an_offered_alternate_of_an_opened_companion() {
        let tables = role_combat_tables();
        let mut run = holding(CardKind::Avatar);
        let mut rng = rng();
        let closed = run.roll_support(&mut rng);
        run.open_event(&tables, 1, &mut rng).unwrap();

        let rolls: Vec<_> = (0..200).map(|_| run.roll_support(&mut rng)).collect();

        assert_eq!(closed, None);
        assert!(rolls.contains(&None));
        assert!(rolls.contains(&Some(CastSource::Own(ALTERNATE))));
    }

    #[test]
    fn a_card_past_the_offer_takes_nothing() {
        let tables = role_combat_tables();
        let mut run = holding(CardKind::Avatar);
        run.open_event(&tables, 1, &mut rng()).unwrap();

        assert_eq!(run.take_card(&tables, 5, &mut rng()), Err(Retcode::FAIL));
        assert_eq!(run.opened(), Some(1));
    }

    #[test]
    fn a_companion_with_no_alternate_left_is_refused_and_keeps_the_coin() {
        let tables = role_combat_tables();
        let mut run = holding(CardKind::Avatar);
        run.alternates.clear();

        let opened = run.open_event(&tables, 1, &mut rng());

        assert_eq!(opened, Err(Retcode::FAIL));
        assert_eq!((run.coin, run.opened()), (100, None));
    }

    #[test]
    fn an_opened_event_without_cards_gives_its_cost_back_and_one_with_cards_stays() {
        let tables = role_combat_tables();
        let mut empty = holding(CardKind::Avatar);
        empty.picked = Some(1);
        let mut full = holding(CardKind::Avatar);
        full.open_event(&tables, 1, &mut rng()).unwrap();

        empty.refund_empty_event();
        full.refund_empty_event();

        assert_eq!(
            (empty.coin, empty.events.len(), empty.opened()),
            (140, 1, None)
        );
        assert_eq!((full.coin, full.opened()), (100, Some(1)));
    }

    #[test]
    fn an_event_counts_the_cards_it_offers_and_those_there_are() {
        let tables = role_combat_tables();
        let mut run = holding(CardKind::Avatar);
        let companion = run.events[1].clone();

        assert_eq!(run.candidates(&tables, &companion), (2, 1));
        assert_eq!(run.candidates(&tables, &run.events[0]), (0, 0));
        run.open_event(&tables, 1, &mut rng()).unwrap();
        run.alternates.clear();
        let mut opened = run.events[1].clone();
        assert_eq!(run.candidates(&tables, &opened), (2, 1));
        opened.offers = 0;
        assert_eq!(run.candidates(&tables, &opened), (1, 1));
    }

    #[test]
    fn a_reroll_spends_a_refresh_and_is_refused_without_one() {
        let tables = role_combat_tables();
        let mut run = drawn();
        run.event_refreshes = 1;

        let first = run.reroll_events(&tables, &mut rng());
        let second = run.reroll_events(&tables, &mut rng());

        assert_eq!(first, Ok(()));
        assert_eq!(second, Err(Retcode::ROLE_COMBAT_REFRESH_COUNT_NOT_ENOUGH));
    }
}
