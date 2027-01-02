use std::collections::{BTreeMap, BTreeSet};

use crate::ai::VirtualDice;
use crate::catalog::{CardCatalog, CharacterDef, DeckLimits, RuleConfig};
use crate::damage::DamageElement;
use crate::damage::reaction::{Aura, attach_token};
use crate::dice::rng::DuelRng;
use crate::dice::{Dice, DieFace, Element};
use crate::error::SetupError;
use crate::ids::{CardGuid, CardId, Controller, DuelTime, SkillId, TokenKey};
use crate::phase::{Awaiting, Phase};
use crate::script::effect::Created;
use crate::script::trigger::ScriptCtx;
use crate::script::{CardMark, Place};
use crate::setup::{
    DeckList, DuelMode, DuelSetup, FirstHand, FixedRoll, PhaseTimers, PveRule, ReserveCard,
    SeatKind, SeatSetup, StartingCard,
};
use crate::view::output::{ActionKind, CardSnapshot, Msg, Pack, Reason};
use crate::view::preview::Attach;

const FIXED_CHARACTERS_MAX: usize = 4;

/// `GCGZoneType`.
///
/// `Removed` has no zone and is sent as `GCG_ZONE_TYPE_INVALID`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    Deck,
    Hand,
    Character,
    Modify,
    Summon,
    Assist,
    OnStage,
    Removed,
}

impl Zone {
    pub const fn wire(self) -> u32 {
        match self {
            Self::Deck => 1,
            Self::Hand => 2,
            Self::Character => 3,
            Self::Modify => 4,
            Self::Summon => 5,
            Self::Assist => 7,
            Self::OnStage => 8,
            Self::Removed => 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Life {
    Alive,
    Defeated,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CharacterState {
    pub element: Option<Element>,
    pub hp: u32,
    pub max_hp: u32,
    pub energy: u32,
    pub max_energy: u32,
    pub aura: Aura,
    pub life: Life,
    /// Its statuses and equipment, `GCG_ZONE_TYPE_MODIFY`, in attach order.
    pub attachments: Vec<CardGuid>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardState {
    pub guid: CardGuid,
    pub id: CardId,
    pub owner: Controller,
    pub zone: Zone,
    /// Usages, shield points and counters.
    pub tokens: BTreeMap<TokenKey, i32>,
    pub character: Option<CharacterState>,
    pub attached_to: Option<CardGuid>,
    /// Times each script with a `per_round` limit acted this round.
    pub round_uses: BTreeMap<SkillId, u8>,
    /// Dice an `AbsorbUnusedDice` took into this card, for a `ReclaimDice`.
    pub absorbed: Vec<DieFace>,
    /// The skill its creator had it prepare, besides any `prepare` of its own scripts.
    pub prepares: Option<SkillId>,
    /// A hand card with Invalidation (card 208): played, it does nothing.
    pub invalidated: bool,
    /// Cost Increase, Cost Reduction, Empowerment and Untunable held, a count of each.
    pub marks: BTreeMap<CardMark, u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoundVars {
    pub plays: u32,
    /// Plays by card id.
    pub played: BTreeMap<CardId, u32>,
    pub switches: u32,
    pub tunes: u32,
    /// Cards discarded from the hand by effects or tunes.
    pub discards: u32,
    /// Own characters defeated.
    pub defeats: u32,
    /// Character skills used that the trees' limit counts.
    pub skills: u32,
    /// Uses of each skill by each character, effects and talents included.
    pub skill_uses: BTreeMap<(CardGuid, SkillId), u32>,
    /// Characters switched in this round that have finished no skill since.
    pub switched_in: BTreeSet<CardGuid>,
    /// Keeps the turn once the current action ends.
    pub act_again: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Field {
    /// The top card is last.
    pub deck: Vec<CardGuid>,
    pub hand: Vec<CardGuid>,
    pub characters: Vec<CardGuid>,
    pub active: Option<usize>,
    /// While a removed active character's replacement is picked.
    pub vacated: Option<usize>,
    /// `GCG_ZONE_TYPE_ONSTAGE`.
    pub combat_statuses: Vec<CardGuid>,
    pub summons: Vec<CardGuid>,
    /// `GCG_ZONE_TYPE_ASSIST`.
    pub supports: Vec<CardGuid>,
    pub dice: Dice,
    pub passed: bool,
    pub round_vars: RoundVars,
    pub used_legend: bool,
    /// Times each card id was played this match.
    pub played: BTreeMap<CardId, u32>,
    /// Supports that left play this match.
    pub supports_discarded: u32,
    /// A PvE side's skills each character intends to use this round.
    pub intentions: BTreeMap<CardGuid, Vec<SkillId>>,
    /// Characters already dealt this round's intention: those living at the roll, or since.
    pub round_planned: BTreeSet<CardGuid>,
    /// What this round's plan left, for the characters that join later.
    pub(crate) virtual_dice: VirtualDice,
    /// Discover offers this side may still redraw.
    ///
    /// Only Automatic Artistry grants any.
    pub discover_refreshes: u32,
}

/// `GCGEndReason` without `DEFAULT` and `GM`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndReason {
    Defeated,
    Surrender,
    Disconnected,
    RoundLimit,
    NoPlayer,
    GiveUp,
    InitTimeout,
    Effect,
    ExpireTimeout,
}

impl EndReason {
    pub const fn wire(self) -> u32 {
        match self {
            Self::Defeated => 1,
            Self::Surrender => 2,
            Self::Disconnected => 3,
            Self::RoundLimit => 4,
            Self::NoPlayer => 6,
            Self::GiveUp => 7,
            Self::InitTimeout => 8,
            Self::Effect => 9,
            Self::ExpireTimeout => 10,
        }
    }
}

/// Counters a settle needs to judge challenges.
///
/// Names follow `GCGStatisticSpecifyItemType`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DuelStats {
    /// Own characters defeated.
    pub defeated_characters: u32,
    pub alive_hp_sum: u32,
    pub damage_taken: u32,
    pub healing_received: u32,
    pub shield_absorbed: u32,
    pub reactions: u32,
    pub max_single_hit: u32,
    pub cards_played: u32,
    pub summons_created: u32,
    pub bursts_used: u32,
    /// Own characters defeated, in order, reserve cards included.
    pub defeated_cards: Vec<CardId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub winner: Option<Controller>,
    pub reason: EndReason,
    pub rounds: u32,
    /// Indexed by `Controller::index`.
    pub stats: [DuelStats; 2],
}

/// The seat details only the view and snapshots read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Seat {
    pub(crate) card_faces: BTreeMap<CardId, u32>,
    pub(crate) card_back: u32,
    pub(crate) field_show: u32,
    pub(crate) pve_rule: Option<PveRule>,
    pub(crate) reserve: Vec<ReserveCard>,
    /// The side's scripted dice, by round.
    pub(crate) fixed_rolls: Vec<FixedRoll>,
    /// Reserve cards that have entered so far.
    pub(crate) reserve_taken: usize,
}

/// A wait's start and its end, set only while a duration is configured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Deadline {
    pub(crate) begin: DuelTime,
    pub(crate) end: DuelTime,
}

/// One side's operation timer.
///
/// The log holds no times, so a restore refills the pools.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Clock {
    pub(crate) base_ms: u64,
    pub(crate) bonus_ms: u64,
}

/// One duel.
///
/// A function of its catalog, setup, seed and the operations applied to it.
#[derive(Clone, Debug)]
pub struct Duel {
    pub(crate) rule: RuleConfig,
    pub(crate) seats: [Seat; 2],
    pub(crate) first_hand: FirstHand,
    pub(crate) timers: Option<PhaseTimers>,
    pub(crate) round: u32,
    pub(crate) phase: Phase,
    /// Acts first this round.
    pub(crate) first: Controller,
    pub(crate) current: Controller,
    pub(crate) first_passer: Option<Controller>,
    pub(crate) fields: [Field; 2],
    pub(crate) cards: BTreeMap<CardGuid, CardState>,
    pub(crate) next_guid: u32,
    pub(crate) rng: DuelRng,
    pub(crate) result_seq: u32,
    pub(crate) awaiting: Awaiting,
    /// The preset or chosen opening slots, revealed together once both are in.
    pub(crate) opening: [Option<usize>; 2],
    /// Sides still to replace a fallen active character, first fallen first.
    pub(crate) die_queue: Vec<Controller>,
    pub(crate) fresh_defeats: Vec<CardGuid>,
    /// The first fallen side of a defeat whose reserves join once every pick is made.
    pub(crate) reserve_after_pick: Option<Controller>,
    /// Rerolls effects granted, taken in a `Reroll` phase once the operation resolves.
    pub(crate) pending_rerolls: [u8; 2],
    /// Redraws effects granted, taken in a `Redraw` phase once the operation resolves.
    pub(crate) pending_redraws: [bool; 2],
    pub(crate) deadlines: [Option<Deadline>; 2],
    pub(crate) clocks: [Clock; 2],
    pub(crate) stats: [DuelStats; 2],
    pub(crate) outcome: Option<Outcome>,
    pub(crate) now: DuelTime,
    pub(crate) log: Vec<Pack>,
    /// Each side's deck cards as the duel began, indexed by `Controller::index`.
    pub(crate) starting_decks: [Vec<CardId>; 2],
    /// Elements of the hits the last skill a character used dealt, reactions' included.
    pub(crate) skill_hits: Vec<DamageElement>,
    /// Damage the last skill a character used dealt before shields, reactions' hits included.
    pub(crate) skill_damage: u32,
    /// The side of the last character to use a skill.
    ///
    /// Only its hits count in `skill_damage`.
    pub(crate) skill_side: Option<Controller>,
    /// A `UseSkill` was sent and its `UseSkillEnd` was not.
    pub(crate) skill_open: bool,
    /// The reaction skills the last skill a character used set off.
    pub(crate) skill_reactions: Vec<SkillId>,
    /// Uses of each skill by each character this duel, effects and talents included.
    pub(crate) match_skill_uses: BTreeMap<(CardGuid, SkillId), u32>,
    /// The attacking side's dice before paying, while its attack resolves.
    pub(crate) attack_dice: Option<usize>,
    /// Statuses for a defeated active character, held until its side picks the next one.
    pub(crate) chosen_statuses: Vec<(ScriptCtx, Created)>,
    /// Picks waiting for their owner, the first offered on the next turn opening.
    pub(crate) discovers: Vec<PendingDiscover>,
    /// This turn opening's `BeforeAction` fired.
    ///
    /// A defeat or Discover it caused won't refire it.
    pub(crate) before_action_heard: bool,
    /// Every `react` while a skill preview runs on this copy.
    ///
    /// `None` on a live duel.
    pub(crate) attaches: Option<Vec<Attach>>,
    /// A preview copy, in which waiting characters are skipped when a card dies.
    pub(crate) preview: bool,
    /// The game's `isIgnoreDicePhase`.
    pub(crate) skip_reroll: bool,
    /// The game's `isIgnoreRedraw`.
    pub(crate) skip_redraw: bool,
    /// The game mode's combat and character statuses, both sides'.
    pub(crate) mode_cards: Vec<CardGuid>,
    /// The game mode's character statuses, placed again on a revived character.
    pub(crate) mode_character_statuses: Vec<CardId>,
    /// Automatic Artistry: no hands or dice, and the battle's turns play themselves.
    pub(crate) automatic: bool,
    /// An automatic turn is owed, which `apply` plays once the operation is done.
    pub(crate) auto_due: bool,
    /// Automatic turns this battle has played.
    pub(crate) auto_actions: u32,
    /// Each side's slot from which its next actor is looked for.
    pub(crate) auto_next: [usize; 2],
    /// Each side's Elemental Mastery as the client was last told it.
    pub(crate) sent_mastery: [u32; 2],
}

/// A `Discover` effect's offer: the picked card is created at `place` as `ctx` would.
#[derive(Clone, Debug)]
pub(crate) struct PendingDiscover {
    pub(crate) ctx: ScriptCtx,
    pub(crate) offered: Vec<CardGuid>,
    pub(crate) place: Place,
    /// The ids a refresh draws its new offer from.
    pub(crate) pool: Vec<CardId>,
}

impl Duel {
    pub fn new(catalog: &CardCatalog, setup: DuelSetup, seed: u64) -> Result<Self, SetupError> {
        let rule = checked_rule(catalog, &setup)?;
        let mut duel = Self::empty(rule, &setup, seed);
        for field in &mut duel.fields {
            field.discover_refreshes = setup.mode.discover_refreshes;
        }

        duel.seat_and_deal(catalog, &setup);
        duel.add_mode_cards(&setup.mode);
        duel.add_starting_cards(catalog, &setup.seats);

        Ok(duel)
    }

    /// The duel before any seat is placed.
    fn empty(rule: RuleConfig, setup: &DuelSetup, seed: u64) -> Self {
        Self {
            timers: setup.timers.or(rule.timers),
            rule,
            seats: setup.seats.clone().map(|seat| Seat {
                card_faces: seat.card_faces,
                card_back: seat.card_back,
                field_show: seat.field_show,
                pve_rule: seat.pve_rule,
                reserve: seat.reserve,
                fixed_rolls: seat.fixed_rolls,
                reserve_taken: 0,
            }),
            first_hand: setup.first,
            round: 1,
            phase: Phase::Start,
            first: Controller::A,
            current: Controller::A,
            first_passer: None,
            fields: Default::default(),
            cards: BTreeMap::new(),
            next_guid: 1,
            rng: DuelRng::new(seed),
            result_seq: 0,
            awaiting: Awaiting::Nothing,
            opening: setup.seats.each_ref().map(|seat| seat.opening),
            die_queue: Vec::new(),
            fresh_defeats: Vec::new(),
            reserve_after_pick: None,
            pending_rerolls: [0; 2],
            pending_redraws: [false; 2],
            deadlines: [None, None],
            clocks: Default::default(),
            stats: Default::default(),
            outcome: None,
            now: DuelTime::default(),
            log: Vec::new(),
            starting_decks: setup.seats.clone().map(|seat| seat.deck.cards),
            skill_hits: Vec::new(),
            skill_damage: 0,
            skill_side: None,
            skill_open: false,
            skill_reactions: Vec::new(),
            match_skill_uses: BTreeMap::new(),
            attack_dice: None,
            chosen_statuses: Vec::new(),
            discovers: Vec::new(),
            before_action_heard: false,
            attaches: None,
            preview: false,
            skip_reroll: setup.mode.skip_reroll,
            skip_redraw: setup.mode.skip_redraw,
            mode_cards: Vec::new(),
            mode_character_statuses: setup.mode.character_statuses.clone(),
            automatic: setup.mode.automatic,
            auto_due: false,
            auto_actions: 0,
            auto_next: [0; 2],
            sent_mastery: [0; 2],
        }
    }

    /// Places each seat's characters, then deals its shuffled deck.
    fn seat_and_deal(&mut self, catalog: &CardCatalog, setup: &DuelSetup) {
        for controller in Controller::ALL {
            self.place_characters(catalog, controller, &setup.seats[controller.index()]);
        }

        for controller in Controller::ALL {
            let mut deck = setup.seats[controller.index()].deck.cards.clone();
            // Draws take the last card.
            if setup.mode.keep_deck_order {
                deck.reverse();
            } else {
                self.rng.shuffle(&mut deck);
            }

            for id in deck {
                let guid = self.add_card(id, controller, Zone::Deck);
                self.fields[controller.index()].deck.push(guid);
            }
        }
    }

    /// Adds the combat statuses and character statuses the game mode brings.
    fn add_mode_cards(&mut self, mode: &DuelMode) {
        for controller in Controller::ALL {
            for id in &mode.combat_statuses {
                let guid = self.add_card(*id, controller, Zone::OnStage);
                self.fields[controller.index()].combat_statuses.push(guid);
                self.mode_cards.push(guid);
            }
        }

        for controller in Controller::ALL {
            let characters = self.fields[controller.index()].characters.clone();
            for character in characters {
                for id in &mode.character_statuses {
                    let guid = self.add_card(*id, controller, Zone::Modify);
                    self.attach_mode_card(guid, character);
                }
            }
        }
    }

    fn attach_mode_card(&mut self, card: CardGuid, character: CardGuid) {
        self.attach_at_start(card, character);
        self.mode_cards.push(card);
    }

    fn attach_at_start(&mut self, card: CardGuid, character: CardGuid) {
        self.cards.get_mut(&card).expect("just added").attached_to = Some(character);
        self.character_mut(character)
            .expect("placed before the cards on it")
            .attachments
            .push(card);
    }

    fn add_starting_cards(&mut self, catalog: &CardCatalog, seats: &[SeatSetup; 2]) {
        for controller in Controller::ALL {
            for card in &seats[controller.index()].starting_cards {
                self.add_starting_card(catalog, controller, *card);
            }
        }
    }

    fn add_starting_card(
        &mut self,
        catalog: &CardCatalog,
        controller: Controller,
        card: StartingCard,
    ) {
        let guid = match card.slot {
            Some(slot) => {
                let character = self.fields[controller.index()].characters[slot];
                let guid = self.add_card(card.id, controller, Zone::Modify);
                self.attach_at_start(guid, character);

                guid
            }
            None => {
                let guid = self.add_card(card.id, controller, Zone::Assist);
                self.fields[controller.index()].supports.push(guid);

                guid
            }
        };

        let row_tokens = catalog.card(card.id).map(|def| &def.starting_tokens);
        let mut tokens = self.starting_tokens(catalog, guid);
        for (token, count) in &mut tokens {
            // The row's count wins, a script's includes the one gained by playing the card.
            *count = row_tokens
                .and_then(|row_tokens| row_tokens.get(token).copied())
                .unwrap_or(*count);
        }

        let state = self.cards.get_mut(&guid).expect("just added");
        state.tokens.extend(tokens);
    }

    pub fn awaiting(&self) -> &Awaiting {
        &self.awaiting
    }

    pub fn outcome(&self) -> Option<&Outcome> {
        self.outcome.as_ref()
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn round(&self) -> u32 {
        self.round
    }

    pub fn current(&self) -> Controller {
        self.current
    }

    pub fn field(&self, controller: Controller) -> &Field {
        &self.fields[controller.index()]
    }

    pub fn card(&self, guid: CardGuid) -> Option<&CardState> {
        self.cards.get(&guid)
    }

    fn place_characters(
        &mut self,
        catalog: &CardCatalog,
        controller: Controller,
        seat: &SeatSetup,
    ) {
        for (slot, id) in seat.deck.characters.iter().enumerate() {
            let def = catalog
                .character(*id)
                .expect("characters checked by check_seat");
            let hp = match seat.hp_override.get(slot) {
                Some(&hp) if hp > 0 => hp,
                _ => def.hp,
            };

            let guid = self.add_character(def, controller, hp);
            self.fields[controller.index()].characters.push(guid);
        }
    }

    /// A living character card at full `hp`, in no slot yet.
    pub(crate) fn add_character(
        &mut self,
        def: &CharacterDef,
        owner: Controller,
        hp: u32,
    ) -> CardGuid {
        let guid = self.add_card(def.id, owner, Zone::Character);
        let card = self.cards.get_mut(&guid).expect("just added");
        card.tokens.clone_from(&def.starting_tokens);
        card.character = Some(CharacterState {
            element: def.element,
            hp,
            max_hp: hp,
            energy: 0,
            max_energy: def.max_energy,
            aura: Aura::default(),
            life: Life::Alive,
            attachments: Vec::new(),
        });

        guid
    }

    pub(crate) fn add_card(&mut self, id: CardId, owner: Controller, zone: Zone) -> CardGuid {
        let guid = CardGuid::new(self.next_guid).expect("guids start at 1");
        self.next_guid += 1;
        let card = CardState {
            guid,
            id,
            owner,
            zone,
            tokens: BTreeMap::new(),
            character: None,
            attached_to: None,
            round_uses: BTreeMap::new(),
            absorbed: Vec::new(),
            prepares: None,
            invalidated: false,
            marks: BTreeMap::new(),
        };

        self.cards.insert(guid, card);

        guid
    }

    pub(crate) fn character(&self, guid: CardGuid) -> Option<&CharacterState> {
        self.cards.get(&guid)?.character.as_ref()
    }

    pub(crate) fn character_mut(&mut self, guid: CardGuid) -> Option<&mut CharacterState> {
        self.cards.get_mut(&guid)?.character.as_mut()
    }

    pub(crate) fn life(&self, guid: CardGuid) -> Option<Life> {
        self.character(guid).map(|character| character.life)
    }

    pub(crate) fn owner(&self, guid: CardGuid) -> Controller {
        self.cards[&guid].owner
    }

    pub(crate) fn active(&self, controller: Controller) -> Option<CardGuid> {
        let field = &self.fields[controller.index()];

        field.active.map(|index| field.characters[index])
    }

    /// Living characters' elements, active first, then left to right.
    pub(crate) fn dice_priority(&self, controller: Controller) -> Vec<Element> {
        let field = &self.fields[controller.index()];
        let mut order: Vec<CardGuid> = self.active(controller).into_iter().collect();
        order.extend(
            field
                .characters
                .iter()
                .filter(|guid| Some(**guid) != self.active(controller)),
        );

        let mut elements = Vec::new();
        for guid in order {
            if self.life(guid) != Some(Life::Alive) {
                continue;
            }

            let Some(element) = self.character_element(guid) else {
                continue;
            };

            if !elements.contains(&element) {
                elements.push(element);
            }
        }

        elements
    }

    pub(crate) fn character_element(&self, guid: CardGuid) -> Option<Element> {
        self.character(guid)?.element
    }

    pub(crate) fn open_pack(&mut self, action: ActionKind, controller: Option<Controller>) {
        self.log.push(Pack { action, controller, msgs: Vec::new() });
    }

    /// Appends to the open pack, opening a `SendMessage` pack when none is.
    pub(crate) fn emit(&mut self, msg: Msg) {
        if self.log.is_empty() {
            self.open_pack(ActionKind::SendMessage, None);
        }
        self.log.last_mut().expect("a pack is open").msgs.push(msg);
    }

    pub(crate) fn emit_token(
        &mut self,
        card: CardGuid,
        token: TokenKey,
        before: u32,
        after: u32,
        reason: Reason,
    ) {
        let number = |value: u32| i32::try_from(value).unwrap_or(i32::MAX);

        self.emit(Msg::TokenChange {
            card,
            token,
            before: number(before),
            after: number(after),
            reason,
        });
    }

    pub(crate) fn take_log(&mut self) -> Vec<Pack> {
        std::mem::take(&mut self.log)
    }

    /// A phase's draw from the deck top in its own `Draw` pack.
    pub(crate) fn draw(&mut self, controller: Controller, count: usize) {
        let top = self.deck_top(controller, count);
        if top.is_empty() {
            return;
        }

        self.open_pack(ActionKind::Draw, Some(controller));
        self.draw_cards(controller, top, Reason::Default);
    }

    pub(crate) fn deck_top(&self, controller: Controller, count: usize) -> Vec<CardGuid> {
        let deck = &self.fields[controller.index()].deck;

        deck.iter().rev().take(count).copied().collect()
    }

    /// Moves these deck cards to the hand in order, in the open pack.
    ///
    /// Past the limit they leave.
    pub(crate) fn draw_cards(
        &mut self,
        controller: Controller,
        drawn: Vec<CardGuid>,
        reason: Reason,
    ) {
        if drawn.is_empty() {
            return;
        }

        let limit = usize::try_from(self.rule.hand_limit).expect("a hand limit fits usize");
        let field = &mut self.fields[controller.index()];
        let room = limit.saturating_sub(field.hand.len()).min(drawn.len());
        let (kept, failed) = drawn.split_at(room);
        field.deck.retain(|guid| !drawn.contains(guid));
        field.hand.extend(kept);
        for guid in kept {
            self.cards.get_mut(guid).expect("deck cards exist").zone = Zone::Hand;
        }

        for guid in failed {
            self.cards.get_mut(guid).expect("deck cards exist").zone = Zone::Removed;
        }

        // Each card shows as a hand card first, burned ones too.
        for guid in &drawn {
            let card = CardSnapshot { zone: Zone::Hand, ..self.snapshot(*guid) };
            self.emit(Msg::NewCard { card });
        }

        self.emit(Msg::MoveCard {
            controller,
            from: Zone::Deck,
            to: Zone::Hand,
            cards: drawn.clone(),
            failed: failed.to_vec(),
            reason,
        });
    }

    /// The card as its owner sees it.
    pub(crate) fn snapshot(&self, guid: CardGuid) -> CardSnapshot {
        let card = &self.cards[&guid];
        let mut tokens: Vec<(TokenKey, i32)> = card
            .tokens
            .iter()
            .map(|(key, value)| (*key, *value))
            .collect();
        if let Some(character) = &card.character {
            let number = |value: u32| i32::try_from(value).unwrap_or(i32::MAX);
            tokens.extend([
                (TokenKey::HP, number(character.hp)),
                (TokenKey::MAX_HP, number(character.max_hp)),
                (TokenKey::ENERGY, number(character.energy)),
                (TokenKey::MAX_ENERGY, number(character.max_energy)),
            ]);
            tokens.extend(
                character
                    .aura
                    .elements()
                    .iter()
                    .map(|element| (attach_token(*element), 1)),
            );
            tokens.sort_unstable();
        }

        CardSnapshot {
            guid,
            id: card.id,
            controller: card.owner,
            zone: card.zone,
            face: self.seats[card.owner.index()]
                .card_faces
                .get(&card.id)
                .copied()
                .unwrap_or(0),
            tokens,
            show: true,
            revealed: false,
        }
    }

    /// Ends a duel from outside its rules (a give-up, a timeout).
    ///
    /// A finished duel stays as it is.
    pub fn end(&mut self, winner: Option<Controller>, reason: EndReason) -> Vec<Pack> {
        if self.outcome.is_some() {
            return Vec::new();
        }

        self.finish(winner, reason);

        self.take_log()
    }

    /// Ends the duel.
    ///
    /// `GameOver` is the last message of the last pack.
    pub(crate) fn finish(&mut self, winner: Option<Controller>, reason: EndReason) {
        let mut stats = self.stats.clone();
        for controller in Controller::ALL {
            let alive = self.fields[controller.index()]
                .characters
                .iter()
                .filter_map(|guid| self.character(*guid));
            stats[controller.index()].alive_hp_sum = alive
                .filter(|character| character.life == Life::Alive)
                .map(|character| character.hp)
                .sum();
        }

        self.outcome = Some(Outcome { winner, reason, rounds: self.round, stats });
        self.awaiting = Awaiting::Nothing;
        for controller in Controller::ALL {
            self.take_deadline(controller);
        }

        self.open_pack(ActionKind::GameOver, None);
        self.change_phase_in_pack(Phase::Fin, Vec::new());
        self.emit(Msg::GameOver { winner, reason });
    }
}

/// The setup's rule with its round limit applied, refusing a setup that cannot run.
fn checked_rule(catalog: &CardCatalog, setup: &DuelSetup) -> Result<RuleConfig, SetupError> {
    let mut rule = catalog
        .rule(setup.rule)
        .ok_or(SetupError::UnknownRule(setup.rule))?
        .clone();
    if let Some(last) = setup.last_round {
        rule.round_limit = rule.round_limit.min(last.saturating_add(1));
    }

    let unrunnable = catalog.unrunnable_reactions(&rule);
    if !unrunnable.is_empty() {
        return Err(SetupError::UnrunnableReactions(rule.id, unrunnable));
    }

    for controller in Controller::ALL {
        check_seat(catalog, controller, &setup.seats[controller.index()])?;
    }

    check_mode(catalog, &setup.mode)?;

    Ok(rule)
}

fn check_mode(catalog: &CardCatalog, mode: &DuelMode) -> Result<(), SetupError> {
    let mut unplayable: Vec<CardId> = mode
        .combat_statuses
        .iter()
        .chain(&mode.character_statuses)
        .copied()
        .filter(|id| !catalog.is_playable(*id))
        .collect();
    unplayable.sort_unstable();
    unplayable.dedup();
    if !unplayable.is_empty() {
        return Err(SetupError::UnplayableMode(unplayable));
    }

    Ok(())
}

/// Deck rules for one seat: sizes and copies for built decks, known and playable cards for all.
fn check_seat(
    catalog: &CardCatalog,
    controller: Controller,
    seat: &SeatSetup,
) -> Result<(), SetupError> {
    let limits = catalog.limits();
    check_seat_size(limits, controller, seat)?;
    check_known_cards(catalog, controller, seat)?;
    if let Some(slot) = seat.opening
        && slot >= seat.deck.characters.len()
    {
        return Err(SetupError::OpeningSlot(controller, slot));
    }

    check_starting_cards(catalog, controller, seat)?;

    if seat.kind == SeatKind::Built {
        check_copies(limits, controller, &seat.deck)?;
    }

    let unplayable = catalog.unplayable(&seat.deck);
    if !unplayable.is_empty() {
        return Err(SetupError::Unplayable(controller, unplayable));
    }

    Ok(())
}

fn check_starting_cards(
    catalog: &CardCatalog,
    controller: Controller,
    seat: &SeatSetup,
) -> Result<(), SetupError> {
    let characters = seat.deck.characters.len();
    let mut slots = seat.starting_cards.iter().filter_map(|card| card.slot);
    if let Some(slot) = slots.find(|slot| *slot >= characters) {
        return Err(SetupError::StartingCardSlot(controller, slot));
    }

    let unplayable: Vec<CardId> = seat
        .starting_cards
        .iter()
        .map(|card| card.id)
        .filter(|id| !catalog.is_playable(*id))
        .collect();
    if !unplayable.is_empty() {
        return Err(SetupError::Unplayable(controller, unplayable));
    }

    Ok(())
}

fn check_seat_size(
    limits: DeckLimits,
    controller: Controller,
    seat: &SeatSetup,
) -> Result<(), SetupError> {
    let deck = &seat.deck;
    match seat.kind {
        SeatKind::Built => {
            if deck.characters.len() != limits.character_count {
                return Err(SetupError::CharacterCount(
                    controller,
                    deck.characters.len(),
                    limits.character_count,
                ));
            }

            if deck.cards.len() != limits.deck_size {
                return Err(SetupError::DeckSize(
                    controller,
                    deck.cards.len(),
                    limits.deck_size,
                ));
            }
        }
        SeatKind::Fixed
            if deck.characters.is_empty() || deck.characters.len() > FIXED_CHARACTERS_MAX =>
        {
            return Err(SetupError::CharacterCount(
                controller,
                deck.characters.len(),
                FIXED_CHARACTERS_MAX,
            ));
        }
        SeatKind::Fixed => {}
    }

    Ok(())
}

fn check_known_cards(
    catalog: &CardCatalog,
    controller: Controller,
    seat: &SeatSetup,
) -> Result<(), SetupError> {
    let deck = &seat.deck;
    let reserve = seat.reserve.iter().map(|card| &card.id);
    let unknown_character = deck
        .characters
        .iter()
        .chain(reserve)
        .find(|id| catalog.character(**id).is_none());
    let unknown_card = deck.cards.iter().find(|id| catalog.card(**id).is_none());
    if let Some(id) = unknown_character.or(unknown_card) {
        return Err(SetupError::UnknownCard(controller, *id));
    }

    Ok(())
}

fn check_copies(
    limits: DeckLimits,
    controller: Controller,
    deck: &DeckList,
) -> Result<(), SetupError> {
    let mut copies: BTreeMap<CardId, usize> = BTreeMap::new();
    for id in &deck.cards {
        *copies.entry(*id).or_default() += 1;
    }

    if let Some((id, count)) = copies
        .into_iter()
        .find(|(_, count)| *count > limits.copy_limit)
    {
        return Err(SetupError::TooManyCopies(
            controller,
            id,
            count,
            limits.copy_limit,
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::SkillTag;
    use crate::ids::RuleId;
    use crate::ids::SkillId;
    use crate::ops::Operation;
    use crate::setup::DeckList;
    use crate::testing::{T0, TestCatalog, setup, started};

    #[test]
    fn ending_a_duel_from_outside_closes_it_once_with_game_over_last() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = Duel::new(&catalog, setup(), 1).unwrap();
        duel.start(&catalog, T0);

        let packs = duel.end(Some(Controller::B), EndReason::GiveUp);

        let last = packs.last().and_then(|pack| pack.msgs.last());
        let over = Msg::GameOver {
            winner: Some(Controller::B),
            reason: EndReason::GiveUp,
        };

        assert_eq!(last, Some(&over));
        assert_eq!(
            duel.outcome().map(|outcome| outcome.reason),
            Some(EndReason::GiveUp)
        );
        assert_eq!(duel.awaiting(), &Awaiting::Nothing);
        assert!(duel.end(None, EndReason::Disconnected).is_empty());
    }

    #[test]
    fn a_character_shows_its_rows_fighting_spirit_from_the_duel_start() {
        let catalog = CardCatalog::for_tests()
            .row_tokens(
                1101,
                &[
                    ("GCG_TOKEN_MAX_SPECIAL_ENERGY", 6),
                    ("GCG_TOKEN_SPECIAL_ENERGY", 0),
                ],
            )
            .row_tokens(
                1201,
                &[
                    ("GCG_TOKEN_MAX_SKIRK_SPECIAL_ENERGY", 7),
                    ("GCG_TOKEN_SKIRK_SPECIAL_ENERGY", 0),
                ],
            )
            .build();
        let duel = Duel::new(&catalog, setup(), 1).unwrap();
        let characters = &duel.field(Controller::A).characters;

        let mavuika = duel.snapshot(characters[0]).tokens;
        let skirk = duel.snapshot(characters[1]).tokens;

        assert!(mavuika.contains(&(TokenKey::SPECIAL_ENERGY, 0)));
        assert!(mavuika.contains(&(TokenKey::MAX_SPECIAL_ENERGY, 6)));
        assert!(skirk.contains(&(TokenKey::SKIRK_SPECIAL_ENERGY, 0)));
        assert!(skirk.contains(&(TokenKey::MAX_SKIRK_SPECIAL_ENERGY, 7)));
    }

    #[test]
    fn zone_values_match_gcg_zone_type() {
        let zones = [
            Zone::Deck,
            Zone::Hand,
            Zone::Character,
            Zone::Modify,
            Zone::Summon,
            Zone::Assist,
            Zone::OnStage,
            Zone::Removed,
        ];

        let wire: Vec<u32> = zones.into_iter().map(Zone::wire).collect();

        assert_eq!(wire, [1, 2, 3, 4, 5, 7, 8, 0]);
        assert_eq!(EndReason::Defeated.wire(), 1);
        assert_eq!(EndReason::RoundLimit.wire(), 4);
        assert_eq!(EndReason::ExpireTimeout.wire(), 10);
    }

    #[test]
    fn a_deck_with_an_unplayable_card_is_refused_at_setup() {
        let catalog = CardCatalog::for_tests().build();
        let mut setup = setup();
        setup.seats[1].deck.cards[4] = TestCatalog::UNWRITTEN;

        let refused = Duel::new(&catalog, setup, 1).unwrap_err();

        assert_eq!(
            refused,
            SetupError::Unplayable(Controller::B, vec![TestCatalog::UNWRITTEN])
        );
    }

    #[test]
    fn a_rule_enabling_an_unwritten_reaction_is_refused_at_setup() {
        let catalog = CardCatalog::for_tests()
            .skill(102, "Reaction_199", SkillTag::Passive, &[], 0)
            .build();

        let refused = Duel::new(&catalog, setup(), 1).unwrap_err();

        assert_eq!(
            refused,
            SetupError::UnrunnableReactions(TestCatalog::RULE, vec![SkillId(102)])
        );
    }

    #[test]
    fn built_decks_follow_the_limits_and_fixed_decks_skip_them() {
        let catalog = CardCatalog::for_tests().build();
        let refuse = |change: &dyn Fn(&mut DuelSetup)| {
            let mut setup = setup();
            change(&mut setup);

            Duel::new(&catalog, setup, 1).unwrap_err()
        };

        let short = refuse(&|setup| {
            setup.seats[0].deck.cards.pop();
        });

        let third_copy = refuse(&|setup| setup.seats[0].deck.cards[2] = TestCatalog::EVENT);
        let two_characters = refuse(&|setup| {
            setup.seats[1].deck.characters.pop();
        });

        let unknown = refuse(&|setup| setup.seats[0].deck.cards[0] = CardId(5));
        let rule = refuse(&|setup| setup.rule = RuleId(9));

        assert_eq!(short, SetupError::DeckSize(Controller::A, 29, 30));
        assert_eq!(
            third_copy,
            SetupError::TooManyCopies(Controller::A, TestCatalog::EVENT, 3, 2)
        );
        assert_eq!(
            two_characters,
            SetupError::CharacterCount(Controller::B, 2, 3)
        );
        assert_eq!(unknown, SetupError::UnknownCard(Controller::A, CardId(5)));
        assert_eq!(rule, SetupError::UnknownRule(RuleId(9)));
        let mut fixed = setup();
        fixed.seats[1].kind = SeatKind::Fixed;
        fixed.seats[1].deck.characters.pop();
        fixed.seats[1].deck.cards = vec![TestCatalog::EVENT; 3];
        assert!(Duel::new(&catalog, fixed, 1).is_ok());
    }

    #[test]
    fn a_fixed_player_deck_of_two_characters_and_no_cards_starts_without_its_redraw() {
        let catalog = CardCatalog::for_tests().build();
        let mut setup = setup();
        setup.seats[0].kind = SeatKind::Fixed;
        setup.seats[0].deck = DeckList {
            characters: vec![CardId(1101), CardId(1201)],
            cards: Vec::new(),
        };

        let mut duel = Duel::new(&catalog, setup, 1).unwrap();
        duel.start(&catalog, T0);

        assert_eq!(duel.field(Controller::A).characters.len(), 2);
        assert!(duel.field(Controller::A).hand.is_empty());
        let only_b = Awaiting::Redraw { who: BTreeSet::from([Controller::B]) };
        assert_eq!(duel.awaiting(), &only_b);
    }

    #[test]
    fn a_preset_opening_slot_past_the_deck_s_characters_is_refused_at_setup() {
        let catalog = CardCatalog::for_tests().build();
        let mut setup = crate::testing::setup();
        let past_the_end = setup.seats[0].deck.characters.len();
        setup.seats[0].opening = Some(past_the_end);

        let refused = Duel::new(&catalog, setup, 1).unwrap_err();

        assert_eq!(
            refused,
            SetupError::OpeningSlot(Controller::A, past_the_end)
        );
    }

    #[test]
    fn a_game_keeping_its_deck_order_deals_from_the_start_of_the_list() {
        let catalog = CardCatalog::for_tests().build();
        let mut setup = setup();
        setup.mode.keep_deck_order = true;
        let list = setup.seats[0].deck.cards.clone();

        let duel = started(&catalog, setup, 1);

        let ids = |guids: &[CardGuid]| -> Vec<CardId> {
            guids.iter().map(|guid| duel.cards[guid].id).collect()
        };

        let field = duel.field(Controller::A);
        let left: Vec<CardId> = list[5..].iter().rev().copied().collect();
        assert_eq!(ids(&field.hand), list[..5]);
        assert_eq!(ids(&field.deck), left);
    }

    #[test]
    fn guids_go_to_characters_then_each_shuffled_deck() {
        let catalog = CardCatalog::for_tests().build();
        let mut setup = setup();
        setup.seats[1].hp_override = vec![0, 25];

        let duel = Duel::new(&catalog, setup, 4).unwrap();

        let guids = |controller: Controller| -> Vec<u32> {
            duel.field(controller)
                .characters
                .iter()
                .map(|guid| guid.get())
                .collect()
        };

        assert_eq!(guids(Controller::A), [1, 2, 3]);
        assert_eq!(guids(Controller::B), [4, 5, 6]);
        let mut a_deck: Vec<u32> = duel
            .field(Controller::A)
            .deck
            .iter()
            .map(|g| g.get())
            .collect();
        a_deck.sort_unstable();
        assert_eq!(a_deck, (7..37).collect::<Vec<u32>>());
        let b_characters = &duel.field(Controller::B).characters;
        assert_eq!(duel.character(b_characters[0]).unwrap().max_hp, 10);
        assert_eq!(duel.character(b_characters[1]).unwrap().hp, 25);
    }

    fn scripted_run(seed: u64) -> (Vec<Pack>, Duel) {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = Duel::new(&catalog, setup(), seed).unwrap();
        let mut packs = duel.start(&catalog, T0);
        let returned = duel.field(Controller::A).hand[..3].to_vec();
        let op = Operation::Redraw { cards: returned };
        packs.extend(duel.apply(&catalog, Controller::A, op, T0).unwrap());
        let ops = [
            (Controller::B, Operation::Redraw { cards: Vec::new() }),
            (
                Controller::B,
                Operation::SelectOnStage {
                    character: duel.field(Controller::B).characters[2],
                    dice: Vec::new(),
                },
            ),
            (
                Controller::A,
                Operation::SelectOnStage {
                    character: duel.field(Controller::A).characters[1],
                    dice: Vec::new(),
                },
            ),
            (Controller::A, Operation::Reroll { dice: vec![0, 7] }),
            (Controller::B, Operation::Reroll { dice: Vec::new() }),
        ];
        for (who, op) in ops {
            packs.extend(duel.apply(&catalog, who, op, T0).unwrap());
        }

        (packs, duel)
    }

    #[test]
    fn the_same_seed_setup_and_operations_produce_identical_packs() {
        let (packs, duel) = scripted_run(11);
        let (again, _) = scripted_run(11);
        let (other, _) = scripted_run(12);

        assert_eq!(packs, again);
        assert_ne!(packs, other);
        let faces: Vec<u32> = duel
            .field(Controller::A)
            .dice
            .faces()
            .iter()
            .map(|face| face.wire())
            .collect();
        let hand: Vec<u32> = duel
            .field(Controller::B)
            .hand
            .iter()
            .map(|guid| duel.card(*guid).unwrap().id.0)
            .collect();
        assert_eq!(faces, GOLDEN_A_DICE);
        assert_eq!(hand, GOLDEN_B_HAND);
        assert_eq!(packs.len(), GOLDEN_PACKS);
    }

    const GOLDEN_A_DICE: [u32; 8] = [2, 2, 1, 3, 3, 4, 4, 7];
    const GOLDEN_B_HAND: [u32; 5] = [330_014, 330_011, 330_015, 330_013, 330_006];
    const GOLDEN_PACKS: usize = 20;
}
