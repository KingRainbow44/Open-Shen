//! Deck rules and the `GCGDS*` requests.

pub mod gm;
pub mod items;

use std::collections::BTreeMap;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::is_open;
use open_shen_proto::game::{
    GCGDSChangeCardBackReq, GCGDSChangeCardBackRsp, GCGDSChangeCardFaceReq, GCGDSChangeCardFaceRsp,
    GCGDSChangeCurDeckReq, GCGDSChangeCurDeckRsp, GCGDSChangeDeckNameReq, GCGDSChangeDeckNameRsp,
    GCGDSChangeFieldReq, GCGDSChangeFieldRsp, GCGDSDeckCodeReq, GCGDSDeckCodeRsp, GCGDSDeckSaveReq,
    GCGDSDeckSaveRsp, GCGDSDeckUpdateNotify, GCGDSDeleteDeckReq, GCGDSDeleteDeckRsp,
    GCGDSImportDeckCodeReq, GCGDSImportDeckCodeRsp,
};
use open_shen_resources::{ConstValues, GcgDeckStorageRow, GcgGameRow, GcgTables, Table};
use open_shen_types::{Retcode, UnixMillis};

use crate::DECK_SYSTEM_OPEN_STATE;
use crate::duel::StartError;
use crate::model::{
    Deck, DeckSlot, GameId, GcgCardId, GcgDeck, GcgDeckRenamed, GcgDeckSaved, GcgDeckSystem,
};
use crate::watchers;

const NAME_LIMIT: &str = "CONST_VALUE_GCG_DECK_NAME_SIZE_LIMIT";
const SAVE_CD: &str = "CONST_VALUE_GCG_DECK_SAVE_CD";
const RENAME_CD: &str = "CONST_VALUE_GCG_DECK_CHANGE_NAME_CD";
const INIT_DECK: &str = "CONST_VALUE_GCG_DECK_SYSTEM_INIT_DECK";
const FIRST_SLOT: DeckSlot = DeckSlot(1);
const UNLOCK_AT_LEVEL: &str = "DUEL_LEVEL";

/// The `CONST_VALUE_GCG_*` deck limits.
///
/// A missing constant leaves its limit at zero.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DeckLimits {
    pub cards: usize,
    pub characters: usize,
    pub copies: usize,
    pub name_len: usize,
    pub save_cd: Duration,
    pub rename_cd: Duration,
}

impl DeckLimits {
    pub fn load(tables: &GcgTables, values: &ConstValues) -> Self {
        let read = |name| values.u32(name).unwrap_or(0);
        let size = |count: u32| usize::try_from(count).unwrap_or(usize::MAX);

        Self {
            cards: size(tables.limits.deck_size),
            characters: size(tables.limits.character_count),
            copies: size(tables.limits.copy_limit),
            name_len: size(read(NAME_LIMIT)),
            save_cd: Duration::from_millis(read(SAVE_CD).into()),
            rename_cd: Duration::from_millis(read(RENAME_CD).into()),
        }
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum DeckError {
    #[error("slot {0:?} is locked")]
    SlotLocked(DeckSlot),
    #[error("name longer than {0} characters")]
    NameTooLong(usize),
    #[error("saved again before the cooldown")]
    Cooldown,
    #[error("card {0:?} is not owned")]
    NotOwned(GcgCardId),
    #[error("card {0:?} used {1} times, owned {2}")]
    NotEnoughCopies(GcgCardId, usize, u32),
    #[error("card {0:?} is not a {1}")]
    WrongKind(GcgCardId, &'static str),
}

impl DeckError {
    pub fn retcode(&self) -> Retcode {
        match self {
            Self::SlotLocked(_) => Retcode::GCG_DS_DECK_LOCKED,
            Self::NameTooLong(_) => Retcode::GCG_DS_DECK_NAME_INVALID,
            Self::Cooldown => Retcode::GCG_DS_DECK_SAVE_CD,
            Self::NotOwned(_) | Self::WrongKind(..) => Retcode::GCG_DS_CARD_ID_INVALID,
            Self::NotEnoughCopies(..) => Retcode::GCG_DS_CARD_NUM_EXCEED_LIMIT,
        }
    }
}

/// Validity as the client shows it: sizes, the copy limit and kinds, never ownership.
pub fn is_valid(deck: &Deck, tables: &GcgTables, limits: &DeckLimits) -> bool {
    let characters_ok = deck.characters.len() == limits.characters
        && deck.characters.iter().all(|id| is_character(tables, *id));
    let cards_ok = deck.cards.len() == limits.cards
        && deck.cards.iter().all(|id| is_action_card(tables, *id))
        && uses(&deck.cards)
            .values()
            .all(|&used| used <= limits.copies);

    characters_ok && cards_ok
}

/// Checks a save: the name, the session cooldown, then the deck (incomplete decks save).
pub fn check_save(
    sys: &GcgDeckSystem,
    slot: DeckSlot,
    deck: &Deck,
    tables: &GcgTables,
    limits: &DeckLimits,
    last_save: Option<UnixMillis>,
    now: UnixMillis,
) -> Result<(), DeckError> {
    if deck.name.chars().count() > limits.name_len {
        return Err(DeckError::NameTooLong(limits.name_len));
    }

    if last_save.is_some_and(|last| now < last.saturating_add(limits.save_cd)) {
        return Err(DeckError::Cooldown);
    }

    if !sys.unlocked_slots.contains(&slot) {
        return Err(DeckError::SlotLocked(slot));
    }

    if let Some(id) = deck
        .characters
        .iter()
        .find(|id| !is_character(tables, **id))
    {
        return Err(DeckError::WrongKind(*id, "character"));
    }

    if let Some(id) = deck.cards.iter().find(|id| !is_action_card(tables, **id)) {
        return Err(DeckError::WrongKind(*id, "card"));
    }

    let all = deck.characters.iter().chain(&deck.cards).copied();
    for (id, used) in uses(&all.collect::<Vec<_>>()) {
        let owned = sys.owned(id);
        if owned == 0 {
            return Err(DeckError::NotOwned(id));
        }

        if u32::try_from(used).map_or(true, |used| used > owned) {
            return Err(DeckError::NotEnoughCopies(id, used, owned));
        }
    }

    Ok(())
}

pub(crate) fn uses(cards: &[GcgCardId]) -> BTreeMap<GcgCardId, usize> {
    let mut uses = BTreeMap::new();
    for card in cards {
        *uses.entry(*card).or_default() += 1;
    }

    uses
}

pub(crate) fn is_character(tables: &GcgTables, id: GcgCardId) -> bool {
    tables.characters.get(id.0).is_some()
}

pub(crate) fn is_action_card(tables: &GcgTables, id: GcgCardId) -> bool {
    tables.cards.get(id.0).is_some()
}

/// `CONST_VALUE_GCG_DECK_SYSTEM_INIT_DECK`: characters, then cards, each a `; ` list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InitDeck(pub GcgDeck);

impl InitDeck {
    pub fn from_const_values(values: &ConstValues) -> Option<Self> {
        let slots = values.get(INIT_DECK)?;
        let list = |slot: Option<&String>| -> Option<Vec<GcgCardId>> {
            slot?
                .split(';')
                .map(|id| id.trim().parse().ok().map(GcgCardId))
                .collect()
        };

        Some(Self(GcgDeck {
            characters: list(slots.first())?,
            cards: list(slots.get(1))?,
            ..GcgDeck::default()
        }))
    }
}

/// Gives the initial cards, slot 1 holding them, once.
pub fn open_deck_system(sys: &mut GcgDeckSystem, init: &InitDeck, now: UnixMillis) -> bool {
    // Not the unlocked slots: login unlocks those before the open state opens.
    if !sys.decks.is_empty() {
        return false;
    }

    for card in init.0.characters.iter().chain(&init.0.cards) {
        sys.cards.entry(*card).or_default().count += 1;
    }

    let deck = Deck {
        characters: init.0.characters.clone(),
        cards: init.0.cards.clone(),
        created_at: now,
        ..Deck::default()
    };

    sys.decks.insert(FIRST_SLOT, deck);
    sys.unlocked_slots.insert(FIRST_SLOT);
    sys.current = Some(FIRST_SLOT);

    true
}

/// Unlocks slots without a cond, and `DUEL_LEVEL` slots at `level`.
pub fn try_unlock_slots(
    sys: &mut GcgDeckSystem,
    storages: &Table<GcgDeckStorageRow>,
    level: u32,
) -> Vec<DeckSlot> {
    let mut unlocked = Vec::new();
    for row in storages.iter() {
        let slot = DeckSlot(row.id);
        let due = match row.unlock_cond.as_str() {
            "" => true,
            UNLOCK_AT_LEVEL => row.unlock_param <= level,
            _ => false,
        };

        if due && sys.unlocked_slots.insert(slot) {
            unlocked.push(slot);
        }
    }

    unlocked
}

/// The duel-time deck: the game row's fixed `cardGroupId` deck, else the valid current deck.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DuelDeck {
    pub deck: GcgDeck,
    pub fixed: bool,
}

pub fn duel_deck(
    sys: &GcgDeckSystem,
    game: &GcgGameRow,
    tables: &GcgTables,
    limits: &DeckLimits,
) -> Result<DuelDeck, StartError> {
    if game.card_group_id != 0 {
        let row = tables.decks.get(game.card_group_id);
        let row = row.ok_or(StartError::UnknownLevel(GameId(game.id)))?;
        let ids = |list: &[u32]| list.iter().copied().map(GcgCardId).collect();
        let (characters, cards) = (ids(&row.character_list), ids(&row.card_list));
        let current = sys.current.and_then(|slot| sys.decks.get(&slot));
        let deck = match current {
            Some(current) if is_valid(current, tables, limits) => {
                dressed(sys, current, characters, cards)
            }
            _ => GcgDeck { characters, cards, ..GcgDeck::default() },
        };

        return Ok(DuelDeck { deck, fixed: true });
    }

    let current = sys.current.and_then(|slot| sys.decks.get(&slot));
    match current {
        Some(deck) if is_valid(deck, tables, limits) => Ok(DuelDeck {
            deck: dressed(sys, deck, deck.characters.clone(), deck.cards.clone()),
            fixed: false,
        }),
        _ => Err(StartError::NoValidDeck),
    }
}

/// The current deck's back and field, its cards' chosen faces.
fn dressed(
    sys: &GcgDeckSystem,
    current: &Deck,
    characters: Vec<GcgCardId>,
    cards: Vec<GcgCardId>,
) -> GcgDeck {
    let mut card_faces = BTreeMap::new();
    for card in current.characters.iter().chain(&current.cards) {
        let face = sys.cards.get(card).map_or(0, |owned| owned.face);
        if face != 0 {
            card_faces.insert(*card, face);
        }
    }

    GcgDeck {
        characters,
        cards,
        card_back: current.card_back,
        field: current.field,
        card_faces,
    }
}

fn limits(
    world: &World,
) -> (
    std::sync::Arc<open_shen_resources::ResourcePack>,
    DeckLimits,
) {
    let data = world.resource::<GameData>().0.clone();
    let limits = DeckLimits::load(data.gcg(), &data.item().const_values);

    (data, limits)
}

/// Refused before the deck system opens or the initial deck never comes, deck 0 answers locked.
pub(crate) fn on_deck_save(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GCGDSDeckSaveReq,
) -> GCGDSDeckSaveRsp {
    if !is_open(world, ctx.player, DECK_SYSTEM_OPEN_STATE) {
        return GCGDSDeckSaveRsp {
            retcode: Retcode::OPEN_STATE_NOT_OPEN.0,
            deck_id: req.deck_id,
            ..GCGDSDeckSaveRsp::default()
        };
    }

    let (data, limits) = limits(world);
    let now = world.resource::<WallClock>().now();
    let slot = DeckSlot(req.deck_id);
    let sys = world
        .get::<GcgDeckSystem>(ctx.player)
        .cloned()
        .unwrap_or_default();
    let deck_id = req.deck_id;
    let deck = saved_deck(sys.decks.get(&slot), req, now);

    let last_save = world.get::<GcgDeckSaved>(ctx.player).map(|saved| saved.0);
    let checked = check_save(&sys, slot, &deck, data.gcg(), &limits, last_save, now);
    let refused_early = matches!(
        checked,
        Err(DeckError::NameTooLong(_) | DeckError::Cooldown)
    );
    // Any attempt past the name and cooldown is stamped, even one the deck check refuses.
    if !refused_early {
        world.entity_mut(ctx.player).insert(GcgDeckSaved(now));
    }

    if let Err(error) = checked {
        return GCGDSDeckSaveRsp {
            retcode: error.retcode().0,
            deck_id,
            ..GCGDSDeckSaveRsp::default()
        };
    }

    let valid = is_valid(&deck, data.gcg(), &limits);

    store_deck(world, ctx, sys, slot, deck, valid)
}

/// The deck `req` describes, keeping the back, field and creation time it replaces.
fn saved_deck(old: Option<&Deck>, req: GCGDSDeckSaveReq, now: UnixMillis) -> Deck {
    Deck {
        name: req.name,
        characters: req.character_card_list.into_iter().map(GcgCardId).collect(),
        cards: req.card_list.into_iter().map(GcgCardId).collect(),
        card_back: old.map_or(0, |old| old.card_back),
        field: old.map_or(0, |old| old.field),
        created_at: old.map_or(now, |old| old.created_at),
        saved_at: now,
    }
}

/// Keeps the saved deck, reports it and answers the save.
fn store_deck(
    world: &mut World,
    ctx: &HandlerCtx,
    mut sys: GcgDeckSystem,
    slot: DeckSlot,
    deck: Deck,
    valid: bool,
) -> GCGDSDeckSaveRsp {
    let create_time = secs(deck.created_at);

    sys.decks.insert(slot, deck);
    world.entity_mut(ctx.player).insert(sys);
    watchers::report_deck_saved(world, ctx.player);
    let update = GCGDSDeckUpdateNotify {
        deck_id: slot.0,
        is_valid: valid,
        ..GCGDSDeckUpdateNotify::default()
    };

    send(world, Recipient::Player(ctx.uid), update);

    GCGDSDeckSaveRsp {
        retcode: Retcode::SUCC.0,
        deck_id: slot.0,
        create_time,
        is_valid: valid,
        ..GCGDSDeckSaveRsp::default()
    }
}

/// 3.4 has no deck code.
///
/// The 7.2 client shows the code this answer carries.
pub fn on_deck_code(_: &mut World, _: &HandlerCtx, req: GCGDSDeckCodeReq) -> GCGDSDeckCodeRsp {
    GCGDSDeckCodeRsp {
        retcode: Retcode::SUCC.0,
        deck_code: req.deck_code,
        ..GCGDSDeckCodeRsp::default()
    }
}

/// Lets the client open a new deck from a sharing code.
///
/// The client parses the code itself, but waits for the same string back before it goes on.
pub fn on_import_deck_code(
    _: &mut World,
    _: &HandlerCtx,
    req: GCGDSImportDeckCodeReq,
) -> GCGDSImportDeckCodeRsp {
    GCGDSImportDeckCodeRsp {
        retcode: Retcode::SUCC.0,
        deck_code: req.deck_code,
        ..GCGDSImportDeckCodeRsp::default()
    }
}

pub fn on_change_deck_name(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GCGDSChangeDeckNameReq,
) -> GCGDSChangeDeckNameRsp {
    let (_, limits) = limits(world);
    let now = world.resource::<WallClock>().now();
    let retcode = rename(world, ctx.player, &req, &limits, now);

    GCGDSChangeDeckNameRsp {
        name: req.name,
        deck_id: req.deck_id,
        retcode: retcode.err().unwrap_or(Retcode::SUCC).0,
        is_only_check: req.is_only_check,
        ..GCGDSChangeDeckNameRsp::default()
    }
}

/// `is_only_check` validates the name only, so the client's check never starts the cooldown.
fn rename(
    world: &mut World,
    player: Entity,
    req: &GCGDSChangeDeckNameReq,
    limits: &DeckLimits,
    now: UnixMillis,
) -> Result<(), Retcode> {
    if req.is_only_check {
        return check_rename(&req.name, limits, None, now);
    }

    let last = world.get::<GcgDeckRenamed>(player).map(|renamed| renamed.0);
    check_rename(&req.name, limits, last, now)?;
    world.entity_mut(player).insert(GcgDeckRenamed(now));
    let mut sys = world
        .get_mut::<GcgDeckSystem>(player)
        .ok_or(Retcode::FAIL)?;
    let deck = sys.decks.get_mut(&DeckSlot(req.deck_id));
    let deck = deck.ok_or(Retcode::GCG_DS_DECK_LOCKED)?;
    deck.name.clone_from(&req.name);

    Ok(())
}

/// The name, then the cooldown since the last rename.
pub fn check_rename(
    name: &str,
    limits: &DeckLimits,
    last: Option<UnixMillis>,
    now: UnixMillis,
) -> Result<(), Retcode> {
    if name.chars().count() > limits.name_len {
        return Err(Retcode::GCG_DS_DECK_NAME_INVALID);
    }

    if last.is_some_and(|last| now < last.saturating_add(limits.rename_cd)) {
        return Err(Retcode::GCG_DS_DECK_CHANGE_NAME_CD);
    }

    Ok(())
}

/// The last deck cannot be deleted.
///
/// The current deck moves to the lowest one left.
pub fn delete_deck(sys: &mut GcgDeckSystem, slot: DeckSlot) -> Result<(), Retcode> {
    if !sys.decks.contains_key(&slot) {
        return Err(Retcode::GCG_DS_DECK_LOCKED);
    }

    if sys.decks.len() == 1 {
        return Err(Retcode::GCG_DS_AT_LEAST_ONE_DECK);
    }

    sys.decks.remove(&slot);
    if sys.current == Some(slot) {
        sys.current = sys.decks.keys().next().copied();
    }

    Ok(())
}

pub fn change_current(sys: &mut GcgDeckSystem, slot: DeckSlot) -> Result<(), Retcode> {
    if !sys.decks.contains_key(&slot) {
        return Err(Retcode::GCG_DS_DECK_LOCKED);
    }
    sys.current = Some(slot);

    Ok(())
}

/// Back 0 is the default and always allowed.
pub fn change_card_back(sys: &mut GcgDeckSystem, slot: DeckSlot, back: u32) -> Result<(), Retcode> {
    if back != 0 && !sys.card_backs.contains(&back) {
        return Err(Retcode::GCG_DS_CARD_BACK_LOCKED);
    }

    let deck = sys
        .decks
        .get_mut(&slot)
        .ok_or(Retcode::GCG_DS_DECK_LOCKED)?;
    deck.card_back = back;

    Ok(())
}

/// Field 0 is the default and always allowed.
pub fn change_field(sys: &mut GcgDeckSystem, slot: DeckSlot, field: u32) -> Result<(), Retcode> {
    if field != 0 && !sys.fields.contains(&field) {
        return Err(Retcode::GCG_DS_FIELD_LOCK);
    }

    let deck = sys
        .decks
        .get_mut(&slot)
        .ok_or(Retcode::GCG_DS_DECK_LOCKED)?;
    deck.field = field;

    Ok(())
}

/// `face` is a face type.
///
/// 0 is the plain face and always allowed.
pub fn change_card_face(
    sys: &mut GcgDeckSystem,
    card: GcgCardId,
    face: u32,
) -> Result<(), Retcode> {
    let owned = sys
        .cards
        .get_mut(&card)
        .ok_or(Retcode::GCG_DS_CARD_ID_INVALID)?;
    if face != 0 && !owned.faces.contains(&face) {
        return Err(Retcode::GCG_DS_CARD_FACE_IS_LOCK);
    }

    owned.face = face;

    Ok(())
}

pub fn on_delete_deck(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GCGDSDeleteDeckReq,
) -> GCGDSDeleteDeckRsp {
    let done = edit(world, ctx.player, |sys| {
        delete_deck(sys, DeckSlot(req.deck_id))
    });
    GCGDSDeleteDeckRsp {
        retcode: done.err().unwrap_or(Retcode::SUCC).0,
        deck_id: req.deck_id,
        ..GCGDSDeleteDeckRsp::default()
    }
}

pub fn on_change_current(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GCGDSChangeCurDeckReq,
) -> GCGDSChangeCurDeckRsp {
    let done = edit(world, ctx.player, |sys| {
        change_current(sys, DeckSlot(req.deck_id))
    });
    GCGDSChangeCurDeckRsp {
        retcode: done.err().unwrap_or(Retcode::SUCC).0,
        deck_id: req.deck_id,
        ..GCGDSChangeCurDeckRsp::default()
    }
}

pub fn on_change_card_back(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GCGDSChangeCardBackReq,
) -> GCGDSChangeCardBackRsp {
    let slot = DeckSlot(req.deck_id);
    let done = edit(world, ctx.player, |sys| {
        change_card_back(sys, slot, req.card_back_id)
    });

    GCGDSChangeCardBackRsp {
        retcode: done.err().unwrap_or(Retcode::SUCC).0,
        card_back_id: req.card_back_id,
        deck_id: req.deck_id,
        ..GCGDSChangeCardBackRsp::default()
    }
}

pub fn on_change_field(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GCGDSChangeFieldReq,
) -> GCGDSChangeFieldRsp {
    let slot = DeckSlot(req.deck_id);
    let done = edit(world, ctx.player, |sys| {
        change_field(sys, slot, req.field_id)
    });

    GCGDSChangeFieldRsp {
        retcode: done.err().unwrap_or(Retcode::SUCC).0,
        deck_id: req.deck_id,
        field_id: req.field_id,
        ..GCGDSChangeFieldRsp::default()
    }
}

pub fn on_change_card_face(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GCGDSChangeCardFaceReq,
) -> GCGDSChangeCardFaceRsp {
    let card = GcgCardId(req.card_id);
    let done = edit(world, ctx.player, |sys| {
        change_card_face(sys, card, req.face_type)
    });

    GCGDSChangeCardFaceRsp {
        card_id: req.card_id,
        face_type: req.face_type,
        retcode: done.err().unwrap_or(Retcode::SUCC).0,
        ..GCGDSChangeCardFaceRsp::default()
    }
}

fn edit(
    world: &mut World,
    player: Entity,
    change: impl FnOnce(&mut GcgDeckSystem) -> Result<(), Retcode>,
) -> Result<(), Retcode> {
    let mut sys = world
        .get_mut::<GcgDeckSystem>(player)
        .ok_or(Retcode::FAIL)?;
    change(&mut sys)
}

pub(crate) fn secs(at: UnixMillis) -> u32 {
    u32::try_from(at.as_secs()).unwrap_or(u32::MAX)
}

#[cfg(test)]
pub(crate) mod tests {
    use open_shen_resources::{
        ConstValueRow, GcgCardRow, GcgCharRow, GcgDeckRow, GcgLimits, Table,
    };

    use super::*;
    use crate::model::OwnedCard;
    use crate::testing::Harness;

    pub(crate) fn tables() -> GcgTables {
        let characters = (1..=4).map(|id| GcgCharRow { id, ..GcgCharRow::default() });
        let cards = (101..=120).map(|id| GcgCardRow { id, ..GcgCardRow::default() });
        let fixed = GcgDeckRow {
            id: 9,
            character_list: vec![1],
            card_list: vec![],
            reserve: Vec::new(),
        };

        GcgTables {
            characters: Table::from_rows("chars", characters.collect()).unwrap(),
            cards: Table::from_rows("cards", cards.collect()).unwrap(),
            decks: Table::from_rows("decks", vec![fixed]).unwrap(),
            limits: GcgLimits {
                deck_size: 4,
                character_count: 2,
                copy_limit: 2,
                round_limit: 15,
            },
            ..GcgTables::default()
        }
    }

    pub(crate) fn limits() -> DeckLimits {
        DeckLimits {
            cards: 4,
            characters: 2,
            copies: 2,
            name_len: 4,
            save_cd: Duration::from_millis(300),
            rename_cd: Duration::from_millis(300),
        }
    }

    fn ids(list: &[u32]) -> Vec<GcgCardId> {
        list.iter().copied().map(GcgCardId).collect()
    }

    fn deck(characters: &[u32], cards: &[u32]) -> Deck {
        Deck {
            characters: ids(characters),
            cards: ids(cards),
            ..Deck::default()
        }
    }

    /// Owns two of everything, slot 1 unlocked.
    pub(crate) fn owner() -> GcgDeckSystem {
        let mut sys = GcgDeckSystem::default();
        for id in (1..=4).chain(101..=120) {
            let owned = OwnedCard { count: 2, ..OwnedCard::default() };
            sys.cards.insert(GcgCardId(id), owned);
        }

        sys.unlocked_slots.insert(DeckSlot(1));

        sys
    }

    #[test]
    fn a_deck_with_one_card_too_many_is_saved_but_not_valid() {
        let long = deck(&[1, 2], &[101, 102, 103, 104, 105]);

        assert_eq!(
            check_save(
                &owner(),
                DeckSlot(1),
                &long,
                &tables(),
                &limits(),
                None,
                UnixMillis(0)
            ),
            Ok(())
        );
        assert!(!is_valid(&long, &tables(), &limits()));
        assert!(is_valid(
            &deck(&[1, 2], &[101, 102, 103, 104]),
            &tables(),
            &limits()
        ));
    }

    #[test]
    fn a_third_copy_of_a_card_makes_the_deck_invalid() {
        let thrice = deck(&[1, 2], &[101, 101, 101, 102]);

        assert!(!is_valid(&thrice, &tables(), &limits()));
    }

    #[test]
    fn a_save_inside_the_cooldown_fails_whichever_slot_it_names() {
        let mut sys = owner();
        sys.unlocked_slots.insert(DeckSlot(2));
        sys.decks.insert(DeckSlot(1), deck(&[1], &[]));
        let last = Some(UnixMillis(1_000));
        let save = |slot, now| {
            check_save(
                &sys,
                DeckSlot(slot),
                &deck(&[1, 2], &[]),
                &tables(),
                &limits(),
                last,
                UnixMillis(now),
            )
        };

        assert_eq!(save(1, 1_299), Err(DeckError::Cooldown));
        assert_eq!(save(2, 1_299), Err(DeckError::Cooldown));
        assert_eq!(save(2, 1_300), Ok(()));
    }

    #[test]
    fn deck_limits_read_the_save_and_rename_cooldowns_as_milliseconds() {
        let row = |name: &str| ConstValueRow { name: name.into(), value: vec!["300".into()] };
        let rows = vec![row(SAVE_CD), row(RENAME_CD)];
        let values = ConstValues::from_rows("const", rows).unwrap();

        let limits = DeckLimits::load(&tables(), &values);

        assert_eq!(limits.save_cd, Duration::from_millis(300));
        assert_eq!(limits.rename_cd, Duration::from_millis(300));
    }

    #[test]
    fn a_deck_using_more_copies_than_owned_fails_with_not_enough_copies() {
        let mut sys = owner();
        sys.cards.get_mut(&GcgCardId(101)).unwrap().count = 1;
        sys.cards.remove(&GcgCardId(102));
        let now = UnixMillis(0);

        let two = check_save(
            &sys,
            DeckSlot(1),
            &deck(&[1], &[101, 101]),
            &tables(),
            &limits(),
            None,
            now,
        );
        let none = check_save(
            &sys,
            DeckSlot(1),
            &deck(&[1], &[102]),
            &tables(),
            &limits(),
            None,
            now,
        );

        assert_eq!(two, Err(DeckError::NotEnoughCopies(GcgCardId(101), 2, 1)));
        assert_eq!(none, Err(DeckError::NotOwned(GcgCardId(102))));
    }

    #[test]
    fn saving_refuses_a_locked_slot_a_long_name_and_a_card_of_the_wrong_kind() {
        let now = UnixMillis(0);
        let named = Deck { name: "abcde".into(), ..deck(&[1], &[]) };

        let locked = check_save(
            &owner(),
            DeckSlot(2),
            &deck(&[1], &[]),
            &tables(),
            &limits(),
            None,
            now,
        );
        let long = check_save(
            &owner(),
            DeckSlot(1),
            &named,
            &tables(),
            &limits(),
            None,
            now,
        );
        let kind = check_save(
            &owner(),
            DeckSlot(1),
            &deck(&[101], &[]),
            &tables(),
            &limits(),
            None,
            now,
        );

        assert_eq!(locked, Err(DeckError::SlotLocked(DeckSlot(2))));
        assert_eq!(long, Err(DeckError::NameTooLong(4)));
        assert_eq!(kind, Err(DeckError::WrongKind(GcgCardId(101), "character")));
    }

    #[test]
    fn duel_deck_uses_the_games_fixed_deck_when_it_names_one() {
        let fixed_game = GcgGameRow { id: 5, card_group_id: 9, ..GcgGameRow::default() };
        let open_game = GcgGameRow { id: 6, ..GcgGameRow::default() };
        let mut sys = owner();

        let fixed = duel_deck(&sys, &fixed_game, &tables(), &limits()).unwrap();
        let without = duel_deck(&sys, &open_game, &tables(), &limits());
        sys.decks
            .insert(DeckSlot(1), deck(&[1, 2], &[101, 102, 103, 104]));
        sys.current = Some(DeckSlot(1));
        let current = duel_deck(&sys, &open_game, &tables(), &limits()).unwrap();

        assert!(fixed.fixed);
        assert_eq!(fixed.deck.characters, ids(&[1]));
        assert_eq!(without, Err(StartError::NoValidDeck));
        assert!(!current.fixed);
        assert_eq!(current.deck.cards, ids(&[101, 102, 103, 104]));
    }

    #[test]
    fn opening_the_deck_system_grants_the_initial_deck_once() {
        let values = ConstValues::from_rows(
            "const",
            vec![ConstValueRow {
                name: INIT_DECK.into(),
                value: vec!["1; 2".into(), "101; 101; 102".into()],
            }],
        )
        .unwrap();
        let init = InitDeck::from_const_values(&values).unwrap();
        let mut sys = GcgDeckSystem::default();

        assert!(open_deck_system(&mut sys, &init, UnixMillis(5)));
        assert!(!open_deck_system(&mut sys, &init, UnixMillis(6)));

        assert_eq!(sys.owned(GcgCardId(101)), 2);
        assert_eq!(sys.owned(GcgCardId(2)), 1);
        assert_eq!(sys.current, Some(DeckSlot(1)));
        assert_eq!(sys.decks[&DeckSlot(1)].cards, ids(&[101, 101, 102]));
        assert_eq!(sys.decks[&DeckSlot(1)].created_at, UnixMillis(5));
    }

    #[test]
    fn deleting_the_last_deck_is_refused_and_the_current_deck_moves() {
        let mut sys = owner();
        sys.decks.insert(DeckSlot(1), deck(&[1], &[]));
        sys.decks.insert(DeckSlot(2), deck(&[2], &[]));
        sys.current = Some(DeckSlot(1));

        assert_eq!(delete_deck(&mut sys, DeckSlot(1)), Ok(()));
        assert_eq!(sys.current, Some(DeckSlot(2)));
        assert_eq!(
            delete_deck(&mut sys, DeckSlot(2)),
            Err(Retcode::GCG_DS_AT_LEAST_ONE_DECK)
        );
    }

    #[test]
    fn a_locked_back_field_or_face_is_refused_and_zero_always_allowed() {
        let mut sys = owner();
        sys.decks.insert(DeckSlot(1), deck(&[1], &[]));
        sys.card_backs.insert(7);

        assert_eq!(
            change_card_back(&mut sys, DeckSlot(1), 8),
            Err(Retcode::GCG_DS_CARD_BACK_LOCKED)
        );
        assert_eq!(change_card_back(&mut sys, DeckSlot(1), 7), Ok(()));
        assert_eq!(
            change_field(&mut sys, DeckSlot(1), 3),
            Err(Retcode::GCG_DS_FIELD_LOCK)
        );
        assert_eq!(change_field(&mut sys, DeckSlot(1), 0), Ok(()));
        let face = change_card_face(&mut sys, GcgCardId(1), 1);
        assert_eq!(face, Err(Retcode::GCG_DS_CARD_FACE_IS_LOCK));
        sys.cards.get_mut(&GcgCardId(1)).unwrap().faces.insert(1);
        assert_eq!(change_card_face(&mut sys, GcgCardId(1), 1), Ok(()));
        assert_eq!(sys.decks[&DeckSlot(1)].card_back, 7);
    }

    #[test]
    fn renaming_inside_the_cooldown_fails_with_change_name_cd() {
        let last = Some(UnixMillis(1_000));

        let early = check_rename("ab", &limits(), last, UnixMillis(1_299));
        let late = check_rename("ab", &limits(), last, UnixMillis(1_300));
        let long = check_rename("abcde", &limits(), None, UnixMillis(0));

        assert_eq!(early, Err(Retcode::GCG_DS_DECK_CHANGE_NAME_CD));
        assert_eq!(late, Ok(()));
        assert_eq!(long, Err(Retcode::GCG_DS_DECK_NAME_INVALID));
    }

    #[test]
    fn slots_without_a_cond_unlock_at_once_and_duel_level_slots_at_their_level() {
        let slot = |id, unlock_cond: &str, unlock_param| GcgDeckStorageRow {
            id,
            unlock_cond: unlock_cond.into(),
            unlock_param,
        };
        let rows = vec![
            slot(1, "", 0),
            slot(2, "DUEL_LEVEL", 3),
            slot(3, "DUEL_LEVEL", 5),
            slot(4, "SOMETHING_ELSE", 0),
        ];
        let storages = Table::from_rows("storages", rows).unwrap();
        let mut sys = GcgDeckSystem::default();

        let first = try_unlock_slots(&mut sys, &storages, 0);
        let leveled = try_unlock_slots(&mut sys, &storages, 4);
        let again = try_unlock_slots(&mut sys, &storages, 4);

        assert_eq!(first, [DeckSlot(1)]);
        assert_eq!(leveled, [DeckSlot(2)]);
        assert!(again.is_empty());
        let unlocked: Vec<u32> = sys.unlocked_slots.iter().map(|slot| slot.0).collect();
        assert_eq!(unlocked, [1, 2]);
    }

    #[test]
    fn a_duel_deck_carries_the_current_decks_back_field_and_chosen_faces() {
        let mut sys = owner();
        let current = Deck {
            card_back: 7,
            field: 8,
            ..deck(&[1, 2], &[101, 102, 103, 104])
        };

        sys.decks.insert(DeckSlot(1), current);
        sys.current = Some(DeckSlot(1));
        sys.cards.get_mut(&GcgCardId(2)).unwrap().face = 1;
        sys.cards.get_mut(&GcgCardId(105)).unwrap().face = 1;
        let open_game = GcgGameRow { id: 6, ..GcgGameRow::default() };
        let fixed_game = GcgGameRow { id: 5, card_group_id: 9, ..GcgGameRow::default() };

        let built = duel_deck(&sys, &open_game, &tables(), &limits())
            .unwrap()
            .deck;
        let fixed = duel_deck(&sys, &fixed_game, &tables(), &limits())
            .unwrap()
            .deck;

        assert_eq!((built.card_back, built.field), (7, 8));
        assert_eq!(built.card_faces, BTreeMap::from([(GcgCardId(2), 1)]));
        assert_eq!((fixed.card_back, fixed.field), (7, 8));
        assert_eq!(fixed.characters, ids(&[1]));
    }

    #[test]
    fn a_deck_code_is_answered_with_success_and_the_same_code() {
        let mut harness = Harness::new();
        let ctx = harness.ctx(1);
        let req = GCGDSDeckCodeReq {
            deck_code: "AYARwtYP".into(),
            ..GCGDSDeckCodeReq::default()
        };

        let rsp = on_deck_code(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(rsp.deck_code, "AYARwtYP");
    }

    #[test]
    fn an_imported_deck_code_is_answered_with_success_and_the_same_code() {
        let mut harness = Harness::new();
        let ctx = harness.ctx(1);
        let req = GCGDSImportDeckCodeReq {
            deck_code: "AYARwtYP".into(),
            ..GCGDSImportDeckCodeReq::default()
        };

        let rsp = on_import_deck_code(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(rsp.deck_code, "AYARwtYP");
    }
}
