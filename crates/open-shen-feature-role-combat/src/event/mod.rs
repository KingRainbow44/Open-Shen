//! The events between two acts: the queue a run draws, what opening one costs and offers.

pub(crate) mod chance;
pub(crate) mod handlers;

use open_shen_ecs::prelude::*;
use open_shen_resources::RoleCombatTables;
use open_shen_types::Retcode;

use crate::event::chance::{offered_chances, open_chance};
use crate::fight::level::Act;
use crate::run::cast::CastSource;
use crate::run::{Run, RunState};

/// What a companion costs before any discount.
const AVATAR_COST: u32 = 80;
const CHANCE_COST: u32 = 40;
/// How many cards an opened event offers, when it has that many.
const CARD_OFFERS: u32 = 3;

/// The 7.x card kinds, with their wire values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CardKind {
    Fight = 1,
    Avatar = 2,
    Chance = 4,
}

impl CardKind {
    pub(crate) fn from_wire(value: u32) -> Option<Self> {
        [Self::Fight, Self::Avatar, Self::Chance]
            .into_iter()
            .find(|kind| *kind as u32 == value)
    }
}

/// A card an opened event offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Card {
    Avatar(CastSource),
    Chance(u32),
}

/// One event of the queue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Event {
    pub(crate) kind: CardKind,
    pub(crate) cost: u32,
    /// The act of a fight.
    pub(crate) act: Act,
    /// Empty until it is opened.
    pub(crate) cards: Vec<Card>,
}

impl Event {
    fn of(kind: CardKind, cost: u32) -> Self {
        Self { kind, cost, act: Act::default(), cards: Vec::new() }
    }

    pub(crate) fn fight(act: Act) -> Self {
        Self { act, ..Self::of(CardKind::Fight, 0) }
    }

    pub(crate) fn companion() -> Self {
        Self::of(CardKind::Avatar, AVATAR_COST)
    }
}

impl Run {
    /// Fills an empty queue: the next act, the open arcana acts, then this act's events.
    pub(crate) fn draw_events(&mut self, tables: &RoleCombatTables, rng: &mut WorldRng) {
        self.events = self.fights().into_iter().map(Event::fight).collect();
        self.picked = None;

        let count = tables
            .difficulties
            .get(self.difficulty.0)
            .map_or(0, |row| row.event_count + self.effects.events);
        for _ in 0..count {
            let Some(event) = self.draw_event(tables, rng) else {
                break;
            };
            self.events.push(event);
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

    /// Any kind that still has something to offer, all as likely.
    fn draw_event(&self, tables: &RoleCombatTables, rng: &mut WorldRng) -> Option<Event> {
        let mut drawn = Vec::new();
        if !self.alternates.is_empty() {
            drawn.push((Event::companion(), 1));
        }

        if !offered_chances(tables).is_empty() {
            drawn.push((Event::of(CardKind::Chance, CHANCE_COST), 1));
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
        let cost = event.cost;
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

        self.events[index].cards = cards;
        self.picked = Some(index);
        self.state = RunState::ReadySelectCard;

        Ok(cost)
    }

    /// How many cards `event` offers, and how many of them there are.
    pub(crate) fn candidates(&self, tables: &RoleCombatTables, event: &Event) -> (u32, u32) {
        let pool = match event.kind {
            CardKind::Fight => return (0, 0),
            _ if !event.cards.is_empty() => event.cards.len(),
            CardKind::Avatar => self.alternates.len(),
            CardKind::Chance => offered_chances(tables).len(),
        };
        let available = u32::try_from(pool).unwrap_or(u32::MAX);

        (CARD_OFFERS, available.min(CARD_OFFERS))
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

        self.coin = self.coin.saturating_add(event.cost);
        self.close_event();
    }

    fn lay_out(&self, tables: &RoleCombatTables, event: &Event, rng: &mut WorldRng) -> Vec<Card> {
        match event.kind {
            CardKind::Fight => Vec::new(),
            CardKind::Avatar => sample(&self.alternates, CARD_OFFERS, rng)
                .into_iter()
                .map(Card::Avatar)
                .collect(),
            CardKind::Chance => sample(&offered_chances(tables), CARD_OFFERS, rng)
                .into_iter()
                .map(Card::Chance)
                .collect(),
        }
    }

    /// Takes a card of the opened event, which leaves the queue.
    ///
    /// Returns the card and the coin it adds or takes.
    pub(crate) fn take_card(
        &mut self,
        tables: &RoleCombatTables,
        index: u32,
        rng: &mut WorldRng,
    ) -> Result<(Card, i64), Retcode> {
        let opened = self.opened().ok_or(Retcode::FAIL)?;
        let index = usize::try_from(index).map_err(|_| Retcode::FAIL)?;
        let card = *self.events[opened].cards.get(index).ok_or(Retcode::FAIL)?;

        self.close_event();

        let coin = match card {
            Card::Avatar(source) => {
                self.join(source);
                0
            }
            Card::Chance(chance) => open_chance(self, tables, chance, rng),
        };

        Ok((card, coin))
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
        run.events.push(Event::of(kind, 40));

        run
    }

    #[test]
    fn the_queue_opens_with_the_next_act_then_the_difficulty_s_events() {
        let run = drawn();

        assert_eq!(run.events.len(), 1 + EVENT_COUNT as usize);
        assert_eq!(
            run.events[0].act,
            Act { level: run.next_level, round: 1, tarot: 0 }
        );
        assert!(
            run.events[1..]
                .iter()
                .all(|event| event.kind != CardKind::Fight)
        );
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

        let (card, coin) = run.take_card(&tables, 0, &mut rng()).unwrap();

        assert_eq!((card, coin), (Card::Avatar(CastSource::Own(ALTERNATE)), 0));
        assert!(run.alternates.is_empty());
        assert!(
            run.principal
                .iter()
                .any(|member| member.source == CastSource::Own(ALTERNATE))
        );
        assert_eq!((run.events.len(), run.opened()), (1, None));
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

        assert_eq!(run.candidates(&tables, &companion), (CARD_OFFERS, 1));
        assert_eq!(run.candidates(&tables, &run.events[0]), (0, 0));
        run.open_event(&tables, 1, &mut rng()).unwrap();
        run.alternates.clear();
        let opened = run.events[1].clone();
        assert_eq!(run.candidates(&tables, &opened), (CARD_OFFERS, 1));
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
