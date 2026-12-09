//! The console's `gcg deck`: a test deck written, owned and made current in one call.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::is_open;
use open_shen_proto::game::{GCGDSCurDeckChangeNotify, GCGDSDeckUpdateNotify};
use open_shen_resources::{GcgCardType, GcgTables};
use open_shen_types::{Uid, UnixMillis};

use crate::DECK_SYSTEM_OPEN_STATE;
use crate::deck::items::{self, Gained};
use crate::deck::{self, DeckLimits};
use crate::model::{Deck, DeckSlot, GcgCardId, GcgDeckSystem};
use crate::watchers;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum GmDeckError {
    #[error(
        "The player has not unlocked card game decks (open state 3304). Open that state \
         with the openstate command first."
    )]
    NotOpen,
    #[error("The player has no unlocked deck slot.")]
    NoSlot,
    #[error("A deck takes {0} characters. Name exactly {0}.")]
    CharacterCount(usize),
    #[error("Character {0} is named twice. Name each character once.")]
    RepeatedCharacter(u32),
    #[error("{0} is not a character card.")]
    NotCharacter(u32),
    #[error("{0} is not an action card.")]
    NotActionCard(u32),
    #[error("A deck takes at most {0} action cards. Name fewer cards.")]
    TooManyCards(usize),
    #[error("Card {0} is named more than {1} times. Name it at most {1} times.")]
    TooManyCopies(u32, usize),
    #[error("Talent {0} needs character {1} in the deck. Add character {1}.")]
    TalentWithoutCharacter(u32, u32),
    #[error("The deck needs {0} more cards than the legal fillers hold. Name more action cards.")]
    NotEnoughFillers(usize),
}

/// What `set_deck` wrote, for the console's answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeckSet {
    pub slot: DeckSlot,
    pub cards: Vec<GcgCardId>,
    pub given: usize,
    pub valid: bool,
}

/// `build` and `write` on the highest unlocked slot, then a gift's and a save's notifies.
pub fn set_deck(
    world: &mut World,
    player: Entity,
    uid: Uid,
    characters: &[u32],
    cards: &[u32],
) -> Result<DeckSet, GmDeckError> {
    if !is_open(world, player, DECK_SYSTEM_OPEN_STATE) {
        return Err(GmDeckError::NotOpen);
    }

    let data = world.resource::<GameData>().0.clone();
    let limits = DeckLimits::load(data.gcg(), &data.item().const_values);
    let now = world.resource::<WallClock>().now();
    let mut sys = world
        .get::<GcgDeckSystem>(player)
        .cloned()
        .unwrap_or_default();
    let slot = sys
        .unlocked_slots
        .last()
        .copied()
        .ok_or(GmDeckError::NoSlot)?;

    let characters: Vec<GcgCardId> = characters.iter().copied().map(GcgCardId).collect();
    let named: Vec<GcgCardId> = cards.iter().copied().map(GcgCardId).collect();
    let cards = build(&sys, &characters, &named, data.gcg(), &limits)?;

    let switched = sys.current != Some(slot);
    let given = write(&mut sys, slot, characters, cards.clone(), now);
    let valid = deck::is_valid(&sys.decks[&slot], data.gcg(), &limits);
    world.entity_mut(player).insert(sys);
    notify(world, player, uid, slot, &given, valid, switched);

    Ok(DeckSet { slot, cards, given: given.len(), valid })
}

/// The action cards: `named` as given, then fillers (owned ones first) up to the deck size.
pub fn build(
    sys: &GcgDeckSystem,
    characters: &[GcgCardId],
    named: &[GcgCardId],
    tables: &GcgTables,
    limits: &DeckLimits,
) -> Result<Vec<GcgCardId>, GmDeckError> {
    check_characters(characters, tables, limits)?;
    check_named(characters, named, tables, limits)?;

    let mut cards = named.to_vec();
    let mut missing = limits.cards - named.len();
    for filler in fillers(sys, named, tables) {
        let copies = max_copies(tables, limits, filler).min(missing);
        cards.extend(std::iter::repeat_n(filler, copies));
        missing -= copies;
    }

    if missing > 0 {
        return Err(GmDeckError::NotEnoughFillers(missing));
    }

    Ok(cards)
}

fn check_characters(
    characters: &[GcgCardId],
    tables: &GcgTables,
    limits: &DeckLimits,
) -> Result<(), GmDeckError> {
    if characters.len() != limits.characters {
        return Err(GmDeckError::CharacterCount(limits.characters));
    }

    for (index, id) in characters.iter().enumerate() {
        if !deck::is_character(tables, *id) {
            return Err(GmDeckError::NotCharacter(id.0));
        }
        if characters[..index].contains(id) {
            return Err(GmDeckError::RepeatedCharacter(id.0));
        }
    }

    Ok(())
}

fn check_named(
    characters: &[GcgCardId],
    named: &[GcgCardId],
    tables: &GcgTables,
    limits: &DeckLimits,
) -> Result<(), GmDeckError> {
    if named.len() > limits.cards {
        return Err(GmDeckError::TooManyCards(limits.cards));
    }

    if let Some(id) = named.iter().find(|id| !deck::is_action_card(tables, **id)) {
        return Err(GmDeckError::NotActionCard(id.0));
    }

    for (id, used) in deck::uses(named) {
        let most = max_copies(tables, limits, id);
        if used > most {
            return Err(GmDeckError::TooManyCopies(id.0, most));
        }

        let character = talent_character(tables, id);
        if character != 0 && !characters.contains(&GcgCardId(character)) {
            return Err(GmDeckError::TalentWithoutCharacter(id.0, character));
        }
    }

    Ok(())
}

/// Equipment and supports only: resonance and nation events need two matching characters.
fn fillers(sys: &GcgDeckSystem, named: &[GcgCardId], tables: &GcgTables) -> Vec<GcgCardId> {
    let mut fillers = Vec::new();
    for row in tables.deck_cards.iter() {
        let id = GcgCardId(row.id);
        let kind = tables.cards.get(row.id).map(|card| card.card_type);
        let equipment_or_support = matches!(kind, Some(GcgCardType::Modify | GcgCardType::Assist));
        if equipment_or_support && row.related_character_id == 0 && !named.contains(&id) {
            fillers.push(id);
        }
    }

    fillers.sort_by_key(|id| (sys.owned(*id) == 0, *id));

    fillers
}

fn talent_character(tables: &GcgTables, card: GcgCardId) -> u32 {
    tables
        .deck_cards
        .get(card.0)
        .map_or(0, |row| row.related_character_id)
}

/// The deck's copy limit, lowered to the most a player may own of the card.
fn max_copies(tables: &GcgTables, limits: &DeckLimits, card: GcgCardId) -> usize {
    let owned = items::copy_limit(tables, card).map_or(usize::MAX, |limit| {
        usize::try_from(limit).unwrap_or(usize::MAX)
    });
    limits.copies.min(owned)
}

/// Writes the deck on `slot`, makes it current, gives the copies it lacks and returns the totals.
pub fn write(
    sys: &mut GcgDeckSystem,
    slot: DeckSlot,
    characters: Vec<GcgCardId>,
    cards: Vec<GcgCardId>,
    now: UnixMillis,
) -> Vec<(GcgCardId, u32)> {
    let all: Vec<GcgCardId> = characters.iter().chain(&cards).copied().collect();
    let mut given = Vec::new();
    for (card, used) in deck::uses(&all) {
        let used = u32::try_from(used).unwrap_or(u32::MAX);
        let owned = sys.cards.entry(card).or_default();
        if owned.count < used {
            owned.count = used;
            given.push((card, used));
        }
    }

    let old = sys
        .decks
        .remove(&slot)
        .unwrap_or(Deck { created_at: now, ..Deck::default() });
    let deck = Deck { characters, cards, saved_at: now, ..old };
    sys.decks.insert(slot, deck);
    sys.current = Some(slot);

    given
}

fn notify(
    world: &mut World,
    player: Entity,
    uid: Uid,
    slot: DeckSlot,
    given: &[(GcgCardId, u32)],
    valid: bool,
    switched: bool,
) {
    for &(card, total) in given {
        items::send_gained(world, uid, Gained::Card(card, total));
    }

    if !given.is_empty() {
        watchers::report_cards_added(world, player);
    }

    watchers::report_deck_saved(world, player);
    crate::send_deck_data(world, player, uid);

    let to = || Recipient::Player(uid);
    let update = GCGDSDeckUpdateNotify {
        deck_id: slot.0,
        is_valid: valid,
        ..GCGDSDeckUpdateNotify::default()
    };

    send(world, to(), update);

    if switched {
        let current = GCGDSCurDeckChangeNotify {
            deck_id: slot.0,
            ..GCGDSCurDeckChangeNotify::default()
        };
        send(world, to(), current);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{GcgCardRow, GcgDeckCardRow, Table};

    use super::*;
    use crate::deck::tests::{limits, tables};

    fn ids(list: &[u32]) -> Vec<GcgCardId> {
        list.iter().copied().map(GcgCardId).collect()
    }

    /// Cards 101 to 110: 101 an event, 102 a talent of character 3, 103 no deck card, the rest
    /// equipment or supports.
    fn deck_tables() -> GcgTables {
        let kind = |id| match id {
            101 => GcgCardType::Event,
            106 => GcgCardType::Assist,
            _ => GcgCardType::Modify,
        };
        let cards =
            (101..=110).map(|id| GcgCardRow { id, card_type: kind(id), ..GcgCardRow::default() });
        let deck_cards = (101..=110)
            .filter(|id| *id != 103)
            .map(|id| GcgDeckCardRow {
                id,
                related_character_id: if id == 102 { 3 } else { 0 },
            });

        GcgTables {
            cards: Table::from_rows("cards", cards.collect()).unwrap(),
            deck_cards: Table::from_rows("deck cards", deck_cards.collect()).unwrap(),
            ..tables()
        }
    }

    fn owning(cards: &[(u32, u32)]) -> GcgDeckSystem {
        let mut sys = GcgDeckSystem::default();
        for &(id, count) in cards {
            sys.cards.entry(GcgCardId(id)).or_default().count = count;
        }

        sys
    }

    #[test]
    fn the_named_cards_come_first_then_owned_fillers_then_the_lowest_ids() {
        let sys = owning(&[(107, 1)]);

        let cards = build(&sys, &ids(&[1, 2]), &ids(&[110]), &deck_tables(), &limits());

        assert_eq!(cards, Ok(ids(&[110, 107, 107, 104])));
    }

    #[test]
    fn fillers_skip_events_talents_and_cards_without_a_deck_card_row() {
        let sys = owning(&[(101, 2), (102, 2), (103, 2)]);

        let cards = build(&sys, &ids(&[1, 2]), &[], &deck_tables(), &limits());

        assert_eq!(cards, Ok(ids(&[104, 104, 105, 105])));
    }

    #[test]
    fn a_named_talent_with_its_character_is_kept_and_without_it_refused() {
        let sys = GcgDeckSystem::default();
        let tables = deck_tables();
        let talent = ids(&[102]);

        let with = build(&sys, &ids(&[3, 1]), &talent, &tables, &limits());
        let without = build(&sys, &ids(&[1, 2]), &talent, &tables, &limits());

        assert_eq!(with.map(|cards| cards[0]), Ok(GcgCardId(102)));
        assert_eq!(without, Err(GmDeckError::TalentWithoutCharacter(102, 3)));
    }

    #[test]
    fn a_deck_with_the_wrong_characters_or_too_many_cards_is_refused() {
        let sys = GcgDeckSystem::default();
        let tables = deck_tables();
        let build = |characters: &[u32], cards: &[u32]| {
            build(&sys, &ids(characters), &ids(cards), &tables, &limits())
        };

        assert_eq!(build(&[1], &[]), Err(GmDeckError::CharacterCount(2)));
        assert_eq!(build(&[1, 1], &[]), Err(GmDeckError::RepeatedCharacter(1)));
        assert_eq!(build(&[1, 104], &[]), Err(GmDeckError::NotCharacter(104)));
        assert_eq!(build(&[1, 2], &[2]), Err(GmDeckError::NotActionCard(2)));
        let five = [104, 105, 106, 107, 108];
        assert_eq!(build(&[1, 2], &five), Err(GmDeckError::TooManyCards(4)));
        let thrice = [104, 104, 104];
        assert_eq!(
            build(&[1, 2], &thrice),
            Err(GmDeckError::TooManyCopies(104, 2))
        );
    }

    #[test]
    fn too_few_legal_fillers_refuse_the_deck() {
        let mut tables = deck_tables();
        let only = vec![GcgDeckCardRow { id: 104, related_character_id: 0 }];
        tables.deck_cards = Table::from_rows("deck cards", only).unwrap();

        let cards = build(
            &GcgDeckSystem::default(),
            &ids(&[1, 2]),
            &[],
            &tables,
            &limits(),
        );

        assert_eq!(cards, Err(GmDeckError::NotEnoughFillers(2)));
    }

    #[test]
    fn writing_makes_the_deck_current_and_gives_only_the_missing_copies() {
        let mut sys = owning(&[(1, 1), (104, 1), (105, 2)]);
        sys.decks.insert(DeckSlot(1), Deck::default());
        let old = Deck {
            card_back: 7,
            created_at: UnixMillis(5),
            ..Deck::default()
        };

        sys.decks.insert(DeckSlot(2), old);
        sys.current = Some(DeckSlot(1));

        let given = write(
            &mut sys,
            DeckSlot(2),
            ids(&[1, 2]),
            ids(&[104, 104, 105, 106]),
            UnixMillis(9),
        );

        let gift = |id, total| (GcgCardId(id), total);
        assert_eq!(given, [gift(2, 1), gift(104, 2), gift(106, 1)]);
        assert_eq!(sys.current, Some(DeckSlot(2)));
        let deck = &sys.decks[&DeckSlot(2)];
        assert_eq!(deck.cards, ids(&[104, 104, 105, 106]));
        assert_eq!((deck.card_back, deck.created_at), (7, UnixMillis(5)));
        assert_eq!(deck.saved_at, UnixMillis(9));
        assert_eq!(sys.owned(GcgCardId(105)), 2);
    }
}
