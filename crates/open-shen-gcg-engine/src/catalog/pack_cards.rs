//! Under `OPEN_SHEN_TEST_PACK`: the authored scripts of the pack's cards, one test per card.

use std::path::PathBuf;
use std::sync::OnceLock;

use open_shen_resources::{GcgTables, PackDir, ResourcesConfig};

use crate::catalog::{CardCatalog, SkillTag};
use crate::dice::{Dice, DieFace, Element};
use crate::ids::{CardGuid, CardId, Controller, RuleId, SkillId, TokenKey};
use crate::ops::Operation;
use crate::phase::Awaiting;
use crate::script::{CardMark, Condition, DeckSpot, Effect, Place, Side, Target};
use crate::setup::{DeckList, DuelMode, DuelSetup, FirstHand, SeatKind, SeatSetup};
use crate::state::{Duel, Life, Zone};
use crate::testing::{T0, create, give_omni, pass_round, run, set_hp, to_main};
use crate::view::output::{Msg, Pack, Reason};

pub(super) const A: Controller = Controller::A;
pub(super) const B: Controller = Controller::B;
/// Catalyst Barbara, claymore Diluc and bow Ganyu.
const PARTY: [u32; 3] = [1201, 1301, 1101];
/// Sword Kaeya, polearm Xiangling and catalyst Sucrose.
const FOES: [u32; 3] = [1103, 1302, 1501];
/// Paimon, a support with no effect but its own, fills both decks.
const FILLER: u32 = 322001;
const DECK_SIZE: usize = 30;
const DICE: usize = 16;
/// Enough that no test defeats a foe.
const FOE_HP: u32 = 30;
pub(super) const COUNTER: TokenKey = TokenKey::COUNTER;
const BOND_OF_LIFE: u32 = 122;
const ADVENTURE_COMPLETED: u32 = 171;
/// The status Lithic Spear creates.
///
/// Its `LIFE` points are the Shield the client shows.
const LITHIC_GUARD: u32 = 301_101;

pub(super) fn catalog() -> Option<&'static CardCatalog> {
    static CATALOG: OnceLock<Option<CardCatalog>> = OnceLock::new();

    CATALOG
        .get_or_init(|| {
            let path = std::env::var_os("OPEN_SHEN_TEST_PACK")?;
            let pack = PackDir::open(&ResourcesConfig { path: PathBuf::from(path) }).unwrap();
            let tables = GcgTables::load(&pack).unwrap();

            Some(CardCatalog::load(&tables).unwrap())
        })
        .as_ref()
}

pub(super) fn seat(characters: [u32; 3]) -> SeatSetup {
    SeatSetup {
        kind: SeatKind::Fixed,
        deck: DeckList {
            characters: characters.map(CardId).to_vec(),
            cards: vec![CardId(FILLER); DECK_SIZE],
        },
        card_faces: Default::default(),
        card_back: 0,
        field_show: 0,
        hp_override: Vec::new(),
        pve_rule: None,
        reserve: Vec::new(),
        opening: None,
        fixed_rolls: Vec::new(),
        starting_cards: Vec::new(),
    }
}

/// A's first turn of round 1 with `ours` against `theirs`, the first of each active, both rich.
fn table(catalog: &CardCatalog, ours: [u32; 3], theirs: [u32; 3]) -> Duel {
    let setup = DuelSetup {
        rule: RuleId(1),
        first: FirstHand::Fixed(A),
        seats: [seat(ours), seat(theirs)],
        timers: None,
        mode: DuelMode::default(),
        last_round: None,
    };

    let mut duel = Duel::new(catalog, setup, 1).unwrap();
    duel.start(catalog, T0);
    to_main(catalog, &mut duel, [0, 0]);
    for slot in 0..3 {
        let foe = character(&duel, B, slot);
        set_hp(&mut duel, foe, FOE_HP);
    }

    give_omni(&mut duel, A, DICE);
    give_omni(&mut duel, B, DICE);

    duel
}

/// Puts a fresh card `id` in `who`'s hand.
pub(super) fn hand(duel: &mut Duel, who: Controller, id: u32) -> CardGuid {
    let guid = duel.add_card(CardId(id), who, Zone::Hand);
    duel.fields[who.index()].hand.push(guid);

    guid
}

/// The fewest Omni dice the operation built by `op` takes.
///
/// Panics when none is enough.
fn pay(
    duel: &mut Duel,
    catalog: &CardCatalog,
    who: Controller,
    op: impl Fn(Vec<u32>) -> Operation,
) -> Vec<Pack> {
    for count in 0..=8 {
        let dice = (0..count).collect::<Vec<u32>>();
        if duel
            .clone()
            .apply(catalog, who, op(dice.clone()), T0)
            .is_ok()
        {
            return duel.apply(catalog, who, op(dice), T0).unwrap();
        }
    }

    panic!("{who:?} cannot pay for the operation");
}

pub(super) fn play(
    duel: &mut Duel,
    catalog: &CardCatalog,
    who: Controller,
    card: CardGuid,
    targets: &[CardGuid],
) -> Vec<Pack> {
    pay(duel, catalog, who, |dice| Operation::PlayCard {
        card,
        dice,
        targets: targets.to_vec(),
        replace: None,
    })
}

/// Plays card `id` from `who`'s hand, onto `targets`.
fn play_new(
    duel: &mut Duel,
    catalog: &CardCatalog,
    who: Controller,
    id: u32,
    targets: &[CardGuid],
) -> CardGuid {
    let card = hand(duel, who, id);
    play(duel, catalog, who, card, targets);

    card
}

/// `who`'s active character uses its skill tagged `tag`.
fn attack(duel: &mut Duel, catalog: &CardCatalog, who: Controller, tag: SkillTag) -> Vec<Pack> {
    let active = duel.active(who).unwrap();
    let id = duel.cards[&active].id;
    let skill = skill_of(catalog, id, tag);
    if tag == SkillTag::Burst {
        let state = duel.character_mut(active).unwrap();
        state.energy = state.max_energy;
    }

    pay(duel, catalog, who, |dice| Operation::Attack { skill, dice })
}

fn skill_of(catalog: &CardCatalog, character: CardId, tag: SkillTag) -> SkillId {
    let def = catalog.character(character).unwrap();

    *def.skills
        .iter()
        .find(|skill| catalog.skill(**skill).unwrap().tag == Some(tag))
        .unwrap()
}

pub(super) fn character(duel: &Duel, who: Controller, slot: usize) -> CardGuid {
    duel.fields[who.index()].characters[slot]
}

pub(super) fn hp(duel: &Duel, who: Controller, slot: usize) -> u32 {
    duel.character(character(duel, who, slot)).unwrap().hp
}

pub(super) fn token(duel: &Duel, card: CardGuid, key: TokenKey) -> i32 {
    duel.cards[&card].tokens.get(&key).copied().unwrap_or(0)
}

/// Cards of id `id` in play on `who`'s side, attached or not.
fn in_play(duel: &Duel, who: Controller, id: u32) -> Vec<CardGuid> {
    duel.cards
        .values()
        .filter(|card| card.owner == who && card.id == CardId(id))
        .filter(|card| !matches!(card.zone, Zone::Hand | Zone::Deck | Zone::Removed))
        .map(|card| card.guid)
        .collect()
}

fn hand_size(duel: &Duel, who: Controller) -> usize {
    duel.fields[who.index()].hand.len()
}

fn dice(duel: &Duel, who: Controller) -> usize {
    duel.fields[who.index()].dice.faces().len()
}

/// `who`'s active character runs `json`, one `Effect`, as if from its own skill.
fn effect(duel: &mut Duel, catalog: &CardCatalog, who: Controller, json: &str) {
    let effect: Effect = serde_json::from_str(json).unwrap();
    let this = duel.active(who).unwrap();

    run(duel, catalog, this, effect);
}

/// `damage(element, amount, target)` as effect JSON.
///
/// `element` is `Physical` or a basic one.
fn damage(element: &str, amount: u32, target: &str) -> String {
    let element = match element {
        "Physical" | "Piercing" => format!(r#""{element}""#),
        _ => format!(r#"{{"Of": "{element}"}}"#),
    };

    format!(
        r#"{{"type": "Damage", "element": {element}, "amount": {amount}, "target": "{target}"}}"#
    )
}

/// HP `who`'s active character loses to `json` run by the other side's active one.
fn loss(duel: &mut Duel, catalog: &CardCatalog, from: Controller, json: &str) -> u32 {
    let target = duel.active(from.other()).unwrap();
    let before = duel.character(target).unwrap().hp;
    effect(duel, catalog, from, json);

    before - duel.character(target).unwrap().hp
}

/// Dice `who` spends on its active character's `tag` skill.
fn skill_cost(duel: &mut Duel, catalog: &CardCatalog, who: Controller, tag: SkillTag) -> usize {
    let before = dice(duel, who);
    attack(duel, catalog, who, tag);

    before - dice(duel, who)
}

fn equip(duel: &mut Duel, catalog: &CardCatalog, id: u32, slot: usize) -> CardGuid {
    let holder = character(duel, A, slot);

    play_new(duel, catalog, A, id, &[holder])
}

fn aura(duel: &mut Duel, who: Controller, element: Element) {
    let active = duel.active(who).unwrap();
    let aura = &mut duel.character_mut(active).unwrap().aura;
    aura.clear();
    aura.keep(element);
}

/// A status on `who`'s active character drops its Nightsoul points by one.
fn spend_nightsoul(duel: &mut Duel, catalog: &CardCatalog, who: Controller) {
    let holder = create(
        duel,
        catalog,
        who,
        BOND_OF_LIFE,
        Place::Status { on: Target::Active },
    );
    duel.cards
        .get_mut(&holder)
        .unwrap()
        .tokens
        .insert(TokenKey::NYX_VALUE, 2);
    let actions = duel.set_token(catalog, holder, TokenKey::NYX_VALUE, 1, Reason::Default);

    duel.resolve(catalog, actions);
}

/// B passes after A's combat action, so A acts on alone.
fn b_passes(duel: &mut Duel, catalog: &CardCatalog) {
    duel.apply(catalog, B, Operation::Pass, T0).unwrap();
}

/// Both pass, the next round opens rich again.
fn next_round(duel: &mut Duel, catalog: &CardCatalog) {
    pass_round(catalog, duel);
    give_omni(duel, A, DICE);
    give_omni(duel, B, DICE);
}

fn energy(duel: &Duel, who: Controller) -> u32 {
    let characters = &duel.fields[who.index()].characters;

    characters
        .iter()
        .map(|guid| duel.character(*guid).unwrap().energy)
        .sum()
}

fn switch_to(duel: &mut Duel, catalog: &CardCatalog, slot: usize) {
    let target = character(duel, A, slot);

    pay(duel, catalog, A, |dice| Operation::SelectOnStage {
        character: target,
        dice,
    });
}

macro_rules! pack {
    () => {
        match catalog() {
            Some(catalog) => catalog,
            None => {
                eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
                return;
            }
        }
    };
}

pub(super) use pack;

#[test]
fn shadow_of_the_sand_king_draws_when_played_and_once_a_round_on_an_opposing_reaction() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    let before = hand_size(&duel, A);

    equip(&mut duel, catalog, 312017, 0);
    assert_eq!(hand_size(&duel, A), before + 1);
    for _ in 0..2 {
        aura(&mut duel, B, Element::Pyro);
        effect(&mut duel, catalog, A, &damage("Hydro", 1, "OpponentActive"));
    }

    assert_eq!(hand_size(&duel, A), before + 2);
}

#[test]
fn marechaussee_hunter_gives_a_die_on_the_first_and_fourth_hit_and_a_card_on_the_second() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    equip(&mut duel, catalog, 312024, 0);
    let (dice_before, hand_before) = (dice(&duel, A), hand_size(&duel, A));
    let mut seen = Vec::new();

    for _ in 0..4 {
        effect(&mut duel, catalog, A, &damage("Physical", 1, "Active"));
        seen.push((
            dice(&duel, A) - dice_before,
            hand_size(&duel, A) - hand_before,
        ));
    }

    assert_eq!(seen, [(1, 0), (1, 1), (1, 1), (2, 1)]);
}

#[test]
fn golden_troupe_gains_two_recompense_up_to_four_on_standby_and_spends_them_on_a_skill() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    let troupe = equip(&mut duel, catalog, 312026, 1);
    let mut seen = Vec::new();

    for _ in 0..3 {
        next_round(&mut duel, catalog);
        seen.push(token(&duel, troupe, COUNTER));
    }

    switch_to(&mut duel, catalog, 1);
    b_passes(&mut duel, catalog);

    assert_eq!(seen, [2, 4, 4]);
    assert_eq!(skill_cost(&mut duel, catalog, A, SkillTag::Elemental), 0);
}

#[test]
fn amethyst_crown_counts_dendro_hits_to_two_then_arms_a_reaction_for_two_more() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    let crown = equip(&mut duel, catalog, 312027, 0);
    for _ in 0..3 {
        effect(
            &mut duel,
            catalog,
            A,
            &damage("Dendro", 1, "OpponentActive"),
        );
    }

    assert_eq!(token(&duel, crown, COUNTER), 2);

    next_round(&mut duel, catalog);
    aura(&mut duel, B, Element::Pyro);
    let hydro = damage("Hydro", 1, "OpponentActive");

    assert_eq!(in_play(&duel, A, 301209).len(), 1);
    assert_eq!(loss(&mut duel, catalog, A, &hydro), 5);
    assert_eq!(in_play(&duel, A, 301209), []);
}

#[test]
fn gladiators_triumphus_cuts_one_normal_attack_a_round_with_two_cards_or_fewer_in_hand() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    equip(&mut duel, catalog, 312029, 0);
    duel.fields[A.index()].hand.clear();

    assert_eq!(skill_cost(&mut duel, catalog, A, SkillTag::Normal), 2);
    b_passes(&mut duel, catalog);
    assert_eq!(skill_cost(&mut duel, catalog, A, SkillTag::Normal), 3);
}

#[test]
fn crown_of_the_saints_adds_one_to_the_next_hit_after_nightsoul_is_spent() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    equip(&mut duel, catalog, 312033, 0);
    let physical = damage("Physical", 1, "OpponentActive");

    spend_nightsoul(&mut duel, catalog, A);

    assert_eq!(loss(&mut duel, catalog, A, &physical), 2);
    assert_eq!(loss(&mut duel, catalog, A, &physical), 1);
}

#[test]
fn scroll_of_the_hero_of_cinder_city_charges_two_once_a_round_after_nightsoul_is_spent() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    equip(&mut duel, catalog, 312034, 0);

    spend_nightsoul(&mut duel, catalog, A);
    assert_eq!(energy(&duel, A), 2);
    spend_nightsoul(&mut duel, catalog, A);
    assert_eq!(energy(&duel, A), 2);
}

#[test]
fn crownless_crown_makes_the_burning_target_take_one_more_from_its_next_hit() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    equip(&mut duel, catalog, 312035, 0);
    aura(&mut duel, B, Element::Dendro);

    effect(&mut duel, catalog, A, &damage("Pyro", 1, "OpponentActive"));
    assert_eq!(in_play(&duel, B, 301206).len(), 1);

    assert_eq!(
        loss(
            &mut duel,
            catalog,
            A,
            &damage("Physical", 1, "OpponentActive")
        ),
        2
    );
    assert_eq!(in_play(&duel, B, 301206), []);
}

#[test]
fn whimsical_dance_gives_both_active_characters_bond_of_life_after_a_skill() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    equip(&mut duel, catalog, 312036, 0);

    attack(&mut duel, catalog, A, SkillTag::Normal);

    assert_eq!(in_play(&duel, A, BOND_OF_LIFE).len(), 1);
    assert_eq!(in_play(&duel, B, BOND_OF_LIFE).len(), 1);
}

#[test]
fn royal_masque_gives_the_next_character_one_more_damage_after_a_burst() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    equip(&mut duel, catalog, 312037, 0);

    attack(&mut duel, catalog, A, SkillTag::Burst);
    let masque = in_play(&duel, A, 301208);

    assert_eq!(masque.len(), 1);
    assert_eq!(
        duel.cards[&masque[0]].attached_to,
        Some(character(&duel, A, 1))
    );
}

#[test]
fn unfinished_reverie_adds_one_to_burning() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    equip(&mut duel, catalog, 312038, 0);
    aura(&mut duel, B, Element::Dendro);

    assert_eq!(
        loss(&mut duel, catalog, A, &damage("Pyro", 1, "OpponentActive")),
        3
    );
}

#[test]
fn fragment_of_harmonic_whimsy_bonds_every_character_and_cuts_the_next_skill_after_a_skill() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    equip(&mut duel, catalog, 312039, 0);

    attack(&mut duel, catalog, A, SkillTag::Normal);
    assert_eq!(in_play(&duel, A, BOND_OF_LIFE).len(), 3);
    b_passes(&mut duel, catalog);

    assert_eq!(skill_cost(&mut duel, catalog, A, SkillTag::Normal), 2);
}

/// Runs `id` from `place` past the play check, which refuses it until its whole pool is scripted.
fn unplayable(duel: &mut Duel, catalog: &CardCatalog, id: u32, place: Place) -> CardGuid {
    create(duel, catalog, A, id, place)
}

/// An Adventure with no spot in play offers the spots.
fn adventured(duel: &Duel) -> bool {
    !duel.discovers.is_empty() || matches!(duel.awaiting(), Awaiting::Discover { .. })
}

#[test]
fn fell_dragons_monocle_adventures_after_an_elemental_skill() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    unplayable(
        &mut duel,
        catalog,
        312040,
        Place::Status { on: Target::Active },
    );

    attack(&mut duel, catalog, A, SkillTag::Elemental);

    assert!(adventured(&duel));
}

#[test]
fn noblesse_oblige_charges_when_played_and_after_a_burst_adds_one_to_three_hits() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    equip(&mut duel, catalog, 312041, 0);
    assert_eq!(energy(&duel, A), 1);

    attack(&mut duel, catalog, A, SkillTag::Burst);
    let oblige = in_play(&duel, A, 301210);

    assert_eq!(oblige.len(), 1);
    assert_eq!(token(&duel, oblige[0], TokenKey::LIFE), 3);
}

#[test]
fn nymphs_dream_adventures_after_a_skill_and_adds_one_once_an_adventure_is_completed() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    unplayable(
        &mut duel,
        catalog,
        312043,
        Place::Status { on: Target::Active },
    );
    let physical = damage("Physical", 1, "OpponentActive");
    assert_eq!(loss(&mut duel, catalog, A, &physical), 1);

    create(
        &mut duel,
        catalog,
        A,
        ADVENTURE_COMPLETED,
        Place::CombatStatus { side: Side::Own },
    );
    assert_eq!(loss(&mut duel, catalog, A, &physical), 2);
    duel.cards
        .retain(|_, card| card.id != CardId(ADVENTURE_COMPLETED));
    duel.fields[A.index()].combat_statuses.clear();
    attack(&mut duel, catalog, A, SkillTag::Normal);

    assert!(adventured(&duel));
}

#[test]
fn dyed_tassel_adds_one_to_a_charged_attack_and_a_plunge_makes_an_efficient_switch() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    equip(&mut duel, catalog, 312044, 0);
    give_omni(&mut duel, A, DICE);
    let foe = character(&duel, B, 0);
    let before = duel.character(foe).unwrap().hp;

    attack(&mut duel, catalog, A, SkillTag::Normal);
    assert_eq!(before - duel.character(foe).unwrap().hp, 2);
    b_passes(&mut duel, catalog);
    switch_to(&mut duel, catalog, 1);
    switch_to(&mut duel, catalog, 0);
    attack(&mut duel, catalog, A, SkillTag::Normal);

    assert_eq!(in_play(&duel, A, 169).len(), 1);
}

#[test]
fn gladiators_finale_adds_one_physical_and_cuts_and_adds_to_a_lone_normal_attack() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    equip(&mut duel, catalog, 312045, 0);
    assert_eq!(
        loss(
            &mut duel,
            catalog,
            A,
            &damage("Physical", 1, "OpponentActive")
        ),
        2
    );
    assert_eq!(
        loss(&mut duel, catalog, A, &damage("Hydro", 1, "OpponentActive")),
        1
    );

    for slot in [1, 2] {
        let standby = character(&duel, A, slot);
        set_hp(&mut duel, standby, 0);
    }

    let foe = character(&duel, B, 0);
    let before = duel.character(foe).unwrap().hp;

    assert_eq!(skill_cost(&mut duel, catalog, A, SkillTag::Normal), 2);
    assert_eq!(before - duel.character(foe).unwrap().hp, 2);
}

#[test]
fn recollection_of_days_past_heals_one_at_round_start_for_two_yearning() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    let recollection = equip(&mut duel, catalog, 312046, 0);
    let holder = character(&duel, A, 0);
    set_hp(&mut duel, holder, 5);
    for _ in 0..2 {
        effect(
            &mut duel,
            catalog,
            A,
            r#"{"type": "Heal", "amount": 1, "target": "Active"}"#,
        );
    }

    assert_eq!(token(&duel, recollection, COUNTER), 2);

    next_round(&mut duel, catalog);

    assert_eq!(hp(&duel, A, 0), 8);
}

#[test]
fn song_of_days_past_heals_three_and_adds_one_damage_at_four_yearning() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    let song = equip(&mut duel, catalog, 312047, 0);
    let holder = character(&duel, A, 0);
    set_hp(&mut duel, holder, 2);
    for _ in 0..5 {
        effect(
            &mut duel,
            catalog,
            A,
            r#"{"type": "Heal", "amount": 1, "target": "Active"}"#,
        );
    }

    assert_eq!(token(&duel, song, COUNTER), 4);
    assert_eq!(
        loss(
            &mut duel,
            catalog,
            A,
            &damage("Physical", 1, "OpponentActive")
        ),
        2
    );

    next_round(&mut duel, catalog);

    assert_eq!(hp(&duel, A, 0), 10);
}

#[test]
fn a_thousand_floating_dreams_adds_one_and_one_more_to_a_reaction() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    equip(&mut duel, catalog, 311104, 0);
    assert_eq!(
        loss(
            &mut duel,
            catalog,
            A,
            &damage("Physical", 1, "OpponentActive")
        ),
        2
    );
    aura(&mut duel, B, Element::Pyro);

    assert_eq!(
        loss(&mut duel, catalog, A, &damage("Hydro", 1, "OpponentActive")),
        5
    );
}

#[test]
fn lost_prayer_gains_a_bonus_point_each_end_phase_up_to_two() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    let prayer = equip(&mut duel, catalog, 311106, 0);
    let mut seen = Vec::new();

    for _ in 0..3 {
        next_round(&mut duel, catalog);
        seen.push(token(&duel, prayer, COUNTER));
    }

    assert_eq!(seen, [1, 2, 2]);
    assert_eq!(
        loss(
            &mut duel,
            catalog,
            A,
            &damage("Physical", 1, "OpponentActive")
        ),
        3
    );
}

#[test]
fn tulaytullahs_remembrance_cuts_a_charged_attack_by_one_unaligned() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    equip(&mut duel, catalog, 311107, 0);
    give_omni(&mut duel, A, DICE);

    assert_eq!(skill_cost(&mut duel, catalog, A, SkillTag::Normal), 2);
}

#[test]
fn tome_of_the_eternal_flow_adds_two_to_the_next_hit_after_the_second_hit_taken() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    equip(&mut duel, catalog, 311108, 0);
    let physical = damage("Physical", 1, "OpponentActive");
    for _ in 0..2 {
        effect(&mut duel, catalog, A, &damage("Physical", 1, "Active"));
    }

    assert_eq!(loss(&mut duel, catalog, A, &physical), 4);
    assert_eq!(loss(&mut duel, catalog, A, &physical), 2);
}

#[test]
fn cashflow_supervision_cuts_and_adds_to_the_next_normal_attack_after_a_hit() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    equip(&mut duel, catalog, 311109, 0);
    effect(&mut duel, catalog, A, &damage("Physical", 1, "Active"));
    let foe = character(&duel, B, 0);
    let before = duel.character(foe).unwrap().hp;

    assert_eq!(skill_cost(&mut duel, catalog, A, SkillTag::Normal), 2);
    assert_eq!(before - duel.character(foe).unwrap().hp, 2);
    assert_eq!(in_play(&duel, A, 301111), []);
}

#[test]
fn everlasting_moonglow_raises_max_hp_and_adds_two_once_a_round_at_eleven_hp() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    equip(&mut duel, catalog, 311111, 0);
    let physical = damage("Physical", 1, "OpponentActive");

    assert_eq!(duel.character(character(&duel, A, 0)).unwrap().max_hp, 13);
    assert_eq!(loss(&mut duel, catalog, A, &physical), 3);
    assert_eq!(loss(&mut duel, catalog, A, &physical), 1);
}

#[test]
fn starcallers_watch_cuts_the_rounds_first_new_card_and_adds_one_to_the_next_hit() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    duel.starting_decks[A.index()].push(CardId(311112));
    equip(&mut duel, catalog, 311112, 0);
    let before = dice(&duel, A);

    play_new(&mut duel, catalog, A, 332004, &[]);
    assert_eq!(before - dice(&duel, A), 0);
    play_new(&mut duel, catalog, A, 332004, &[]);
    assert_eq!(before - dice(&duel, A), 1);

    assert_eq!(
        loss(
            &mut duel,
            catalog,
            A,
            &damage("Physical", 1, "OpponentActive")
        ),
        2
    );
}

#[test]
fn elegy_for_the_end_adds_one_and_after_a_burst_one_more_for_two_rounds() {
    let catalog = pack!();
    let mut duel = table(catalog, [1101, 1201, 1301], FOES);
    equip(&mut duel, catalog, 311205, 0);

    attack(&mut duel, catalog, A, SkillTag::Burst);
    assert_eq!(in_play(&duel, A, 301102).len(), 1);

    assert_eq!(
        loss(
            &mut duel,
            catalog,
            A,
            &damage("Physical", 1, "OpponentActive")
        ),
        3
    );
}

#[test]
fn aqua_simulacra_raises_max_hp_and_adds_two_every_hit_at_eleven_hp() {
    let catalog = pack!();
    let mut duel = table(catalog, [1101, 1201, 1301], FOES);
    equip(&mut duel, catalog, 311208, 0);
    let physical = damage("Physical", 1, "OpponentActive");

    assert_eq!(duel.character(character(&duel, A, 0)).unwrap().max_hp, 13);
    assert_eq!(loss(&mut duel, catalog, A, &physical), 3);
    assert_eq!(loss(&mut duel, catalog, A, &physical), 3);
}

#[test]
fn snare_hook_charges_its_holder_every_second_reaction() {
    let catalog = pack!();
    let mut duel = table(catalog, [1101, 1201, 1301], FOES);
    let hook = equip(&mut duel, catalog, 311209, 0);

    for _ in 0..2 {
        aura(&mut duel, B, Element::Pyro);
        effect(&mut duel, catalog, A, &damage("Cryo", 1, "OpponentActive"));
    }

    assert_eq!(energy(&duel, A), 1);
    assert_eq!(token(&duel, hook, COUNTER), 0);
}

#[test]
fn flame_forged_insight_adds_two_to_a_burst() {
    let catalog = pack!();
    let mut duel = table(catalog, [1301, 1201, 1101], FOES);
    equip(&mut duel, catalog, 311310, 0);
    let foe = character(&duel, B, 0);

    attack(&mut duel, catalog, A, SkillTag::Burst);

    assert_eq!(duel.character(foe).unwrap().hp, FOE_HP - 10);
}

/// A hit on the holder discards the costliest hand card for one less, once a round.
///
/// The holder's next hit spends the points for one more and draws as many.
fn check_a_stoic_weapon(holder: u32, weapon: u32) {
    let catalog = pack!();
    let mut duel = table(catalog, [holder, 1201, 1301], FOES);
    equip(&mut duel, catalog, weapon, 0);
    let hand_before = hand_size(&duel, A);
    let own_hit = damage("Physical", 2, "OpponentActive");

    assert_eq!(loss(&mut duel, catalog, B, &own_hit), 1);
    assert_eq!(hand_size(&duel, A), hand_before - 1);
    assert_eq!(loss(&mut duel, catalog, B, &own_hit), 2);
    assert_eq!(
        loss(
            &mut duel,
            catalog,
            A,
            &damage("Physical", 1, "OpponentActive")
        ),
        2
    );
    assert_eq!(hand_size(&duel, A), hand_before);
}

#[test]
fn portable_power_saw_trades_a_hand_card_for_a_point_and_spends_it_on_a_hit() {
    check_a_stoic_weapon(1301, 311309);
}

#[test]
fn prospectors_drill_trades_a_hand_card_for_a_point_and_spends_it_on_a_hit() {
    check_a_stoic_weapon(1302, 311409);
}

#[test]
fn the_dockhands_assistant_trades_a_hand_card_for_a_point_and_spends_it_on_a_hit() {
    check_a_stoic_weapon(1103, 311509);
}

#[test]
fn lithic_spear_puts_a_shield_status_on_its_holder_per_liyue_member() {
    let catalog = pack!();
    let mut duel = table(catalog, [1302, 1202, 1602], FOES);
    equip(&mut duel, catalog, 311402, 0);
    let holder = character(&duel, A, 0);

    let guard = in_play(&duel, A, LITHIC_GUARD);
    assert_eq!(guard.len(), 1);
    assert_eq!(duel.cards[&guard[0]].attached_to, Some(holder));
    assert_eq!(token(&duel, guard[0], TokenKey::LIFE), 2);
    let hit = damage("Physical", 2, "OpponentActive");
    assert_eq!(loss(&mut duel, catalog, B, &hit), 0);
    assert!(in_play(&duel, A, LITHIC_GUARD).is_empty());
}

#[test]
fn engulfing_lightning_adds_one_and_charges_an_empty_holder_once_a_round() {
    let catalog = pack!();
    let mut duel = table(catalog, [1302, 1201, 1301], FOES);
    equip(&mut duel, catalog, 311405, 0);
    assert_eq!(
        loss(
            &mut duel,
            catalog,
            A,
            &damage("Physical", 1, "OpponentActive")
        ),
        2
    );

    next_round(&mut duel, catalog);

    assert_eq!(energy(&duel, A), 1);
}

#[test]
fn primordial_jade_winged_spear_grows_one_a_skill_up_to_two_more() {
    let catalog = pack!();
    let mut duel = table(catalog, [1302, 1201, 1301], FOES);
    let spear = equip(&mut duel, catalog, 311407, 0);
    attack(&mut duel, catalog, A, SkillTag::Normal);
    b_passes(&mut duel, catalog);
    for _ in 0..2 {
        attack(&mut duel, catalog, A, SkillTag::Normal);
    }

    assert_eq!(token(&duel, spear, COUNTER), 2);
    assert_eq!(
        loss(
            &mut duel,
            catalog,
            A,
            &damage("Physical", 1, "OpponentActive")
        ),
        4
    );
}

#[test]
fn light_of_foliar_incision_gives_a_die_after_two_normal_attacks_a_round() {
    let catalog = pack!();
    let mut duel = table(catalog, [1103, 1201, 1301], FOES);
    equip(&mut duel, catalog, 311506, 0);

    assert_eq!(skill_cost(&mut duel, catalog, A, SkillTag::Normal), 2);
    b_passes(&mut duel, catalog);
    assert_eq!(skill_cost(&mut duel, catalog, A, SkillTag::Normal), 2);
    assert_eq!(skill_cost(&mut duel, catalog, A, SkillTag::Normal), 3);
}

#[test]
fn splendor_of_tranquil_waters_spends_twelve_lakelight_on_a_cheaper_harder_healing_attack() {
    let catalog = pack!();
    let mut duel = table(catalog, [1103, 1201, 1301], FOES);
    let splendor = equip(&mut duel, catalog, 311508, 0);
    effect(&mut duel, catalog, A, &damage("Physical", 1, "Active"));
    assert_eq!(token(&duel, splendor, COUNTER), 1);
    duel.cards
        .get_mut(&splendor)
        .unwrap()
        .tokens
        .insert(COUNTER, 12);
    let foe = character(&duel, B, 0);
    let before = duel.character(foe).unwrap().hp;

    assert_eq!(skill_cost(&mut duel, catalog, A, SkillTag::Normal), 1);
    assert_eq!(before - duel.character(foe).unwrap().hp, 3);
    assert_eq!(hp(&duel, A, 0), 10);
    assert_eq!(token(&duel, splendor, COUNTER), 1);
}

/// `who` picks the first card a Discover offers.
fn pick(duel: &mut Duel, catalog: &CardCatalog, who: Controller) {
    let Awaiting::Discover { offered, .. } = duel.awaiting().clone() else {
        panic!("no Discover waits: {:?}", duel.awaiting());
    };

    duel.apply(catalog, who, Operation::Discover { card: offered[0] }, T0)
        .unwrap();
}

/// Marks of `mark` on `who`'s hand cards, or on its deck's top card.
fn marks(duel: &Duel, who: Controller, mark: CardMark) -> (u32, u32) {
    let count = |card: &CardGuid| duel.cards[card].marks.get(&mark).copied().unwrap_or(0);
    let field = &duel.fields[who.index()];
    let top = field.deck.last().map_or(0, count);

    (field.hand.iter().map(count).sum(), top)
}

fn in_deck(duel: &Duel, who: Controller, id: u32) -> usize {
    let deck = &duel.fields[who.index()].deck;

    deck.iter()
        .filter(|card| duel.cards[card].id == CardId(id))
        .count()
}

fn support(duel: &mut Duel, catalog: &CardCatalog, id: u32) -> CardGuid {
    create(duel, catalog, A, id, Place::Support { side: Side::Own })
}

fn refused(duel: &Duel, catalog: &CardCatalog, id: u32) -> bool {
    let mut copy = duel.clone();
    let card = hand(&mut copy, A, id);
    let op = |dice| Operation::PlayCard { card, dice, targets: Vec::new(), replace: None };

    (0..=8).all(|count| {
        copy.clone()
            .apply(catalog, A, op((0..count).collect()), T0)
            .is_err()
    })
}

#[test]
fn moonsign_ascendant_gleam_reduces_a_random_hand_card_and_the_deck_top() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);

    play_new(&mut duel, catalog, A, 331721, &[]);

    assert_eq!(marks(&duel, A, CardMark::CostReduction), (1, 1));
}

#[test]
fn wind_and_freedom_switches_to_the_next_character_after_a_skill() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    play_new(&mut duel, catalog, A, 331801, &[]);

    attack(&mut duel, catalog, A, SkillTag::Normal);

    assert_eq!(duel.active(A), Some(character(&duel, A, 1)));
}

#[test]
fn fire_and_war_saves_a_falling_character_for_one_die_then_two() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    let target = character(&duel, A, 0);
    play_new(&mut duel, catalog, A, 331806, &[target]);
    let before = dice(&duel, A);

    effect(
        &mut duel,
        catalog,
        B,
        &damage("Piercing", 30, "OpponentActive"),
    );

    assert_eq!(hp(&duel, A, 0), 1);
    assert_eq!(before - dice(&duel, A), 1);
    assert_eq!(token(&duel, in_play(&duel, A, 303240)[0], COUNTER), 2);
}

#[test]
fn friendship_eternal_fills_both_short_hands_to_four() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    duel.fields[A.index()].hand.clear();
    duel.fields[B.index()].hand.truncate(2);

    play_new(&mut duel, catalog, A, 332020, &[]);

    assert_eq!((hand_size(&duel, A), hand_size(&duel, B)), (4, 4));
}

#[test]
fn pankration_draws_two_for_the_side_still_playing_when_the_other_ends_first() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    play_new(&mut duel, catalog, A, 332023, &[]);
    let before = hand_size(&duel, B);

    duel.apply(catalog, A, Operation::Pass, T0).unwrap();

    assert_eq!(hand_size(&duel, B), before + 2);
}

#[test]
fn the_boar_princess_gives_an_omni_die_for_a_replaced_weapon() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    play_new(&mut duel, catalog, A, 332025, &[]);

    equip(&mut duel, catalog, 311104, 0);
    equip(&mut duel, catalog, 311104, 0);

    assert_eq!(dice(&duel, A), DICE - 6 + 1);
}

#[test]
fn falls_and_fortune_taxes_every_switch_this_round_by_one_die() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    play_new(&mut duel, catalog, A, 332026, &[]);
    let before = dice(&duel, A);

    switch_to(&mut duel, catalog, 1);

    assert_eq!(before - dice(&duel, A), 2);
}

#[test]
fn sunyata_flower_makes_two_random_supports_and_cuts_the_next() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    let before = hand_size(&duel, A);

    unplayable(
        &mut duel,
        catalog,
        332029,
        Place::CombatStatus { side: Side::Own },
    );

    assert_eq!(hand_size(&duel, A), before + 2);
    assert_eq!(in_play(&duel, A, 303229).len(), 1);
}

#[test]
fn little_tepetlisaur_shuffles_two_phlogiston_into_each_deck_and_both_draw_two() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    let before = (hand_size(&duel, A), hand_size(&duel, B));

    play_new(&mut duel, catalog, A, 332043, &[]);

    assert_eq!(
        (hand_size(&duel, A), hand_size(&duel, B)),
        (before.0 + 2, before.1 + 2)
    );
    let phlogiston = |who| in_deck(&duel, who, 332042) + hand_cards(&duel, who, 332042);
    assert_eq!((phlogiston(A), phlogiston(B)), (2, 2));
}

fn hand_cards(duel: &Duel, who: Controller, id: u32) -> usize {
    let hand = &duel.fields[who.index()].hand;

    hand.iter()
        .filter(|card| duel.cards[card].id == CardId(id))
        .count()
}

#[test]
fn flying_squad_attack_discards_the_two_costliest_and_draws_to_four() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);

    play_new(&mut duel, catalog, A, 332046, &[]);

    assert_eq!(hand_size(&duel, A), 4);
}

#[test]
fn flying_squad_attack_draws_one_when_discarded_from_the_hand() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    duel.fields[A.index()].hand.clear();
    hand(&mut duel, A, 332046);

    effect(
        &mut duel,
        catalog,
        A,
        r#"{"type": "DiscardHand", "highest": 1}"#,
    );

    assert_eq!(hand_size(&duel, A), 1);
    assert_ne!(
        duel.cards[&duel.fields[A.index()].hand[0]].id,
        CardId(332046)
    );
}

#[test]
fn harvest_time_offers_a_food_and_shuffles_a_copy_into_the_deck_each_end_phase() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    let before = hand_size(&duel, A);
    play_new(&mut duel, catalog, A, 332049, &[]);

    pick(&mut duel, catalog, A);
    assert_eq!(hand_size(&duel, A), before + 1);
    next_round(&mut duel, catalog);

    assert_eq!(in_deck(&duel, A, 332049) + hand_cards(&duel, A, 332049), 1);
}

#[test]
fn awesome_bro_gives_an_omni_die_for_the_next_technique_played() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    play_new(&mut duel, catalog, A, 332050, &[]);
    let before = dice(&duel, A);

    equip(&mut duel, catalog, 313002, 0);

    assert_eq!(before - dice(&duel, A), 0);
}

#[test]
fn fell_dragons_awakening_summons_a_dragon_that_grows_with_discarded_summons() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    play_new(&mut duel, catalog, A, 332051, &[]);
    create(
        &mut duel,
        catalog,
        A,
        301028,
        Place::Summon { side: Side::Own },
    );

    effect(
        &mut duel,
        catalog,
        A,
        r#"{"type": "DestroyCard", "target": "Summons", "card": 301028}"#,
    );
    let dragon = in_play(&duel, A, 303245)[0];
    assert_eq!(token(&duel, dragon, COUNTER), 1);
    let before = hp(&duel, B, 0);
    next_round(&mut duel, catalog);

    assert_eq!(before - hp(&duel, B, 0), 2);
    assert_eq!(in_play(&duel, A, 303245), []);
}

#[test]
fn narration_footnotes_summons_a_toy_guard_on_each_side() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);

    play_new(&mut duel, catalog, A, 332052, &[]);

    let guards = [in_play(&duel, A, 301028), in_play(&duel, B, 301028)];
    assert_eq!(guards.map(|guard| token(&duel, guard[0], COUNTER)), [1, 1]);
}

#[test]
fn broken_sea_discards_a_support_and_grows_each_simulanka_summon() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    let paimon = support(&mut duel, catalog, FILLER);
    let guard = create(
        &mut duel,
        catalog,
        A,
        301028,
        Place::Summon { side: Side::Own },
    );
    duel.cards
        .get_mut(&guard)
        .unwrap()
        .tokens
        .insert(COUNTER, 1);

    play_new(&mut duel, catalog, A, 332053, &[paimon]);

    assert_eq!(duel.fields[A.index()].supports, []);
    assert_eq!(
        (
            token(&duel, guard, TokenKey::LIFE),
            token(&duel, guard, COUNTER)
        ),
        (3, 2)
    );
}

#[test]
fn an_ancient_sacrifice_of_sacred_brocade_adventures() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);

    unplayable(
        &mut duel,
        catalog,
        332056,
        Place::CombatStatus { side: Side::Own },
    );

    assert!(adventured(&duel));
}

#[test]
fn the_narzissenkreuz_adventure_heals_draws_and_adventures_for_shared_traits() {
    let catalog = pack!();
    let mut duel = table(catalog, [1201, 1203, 1301], FOES);
    let barbara = character(&duel, A, 0);
    set_hp(&mut duel, barbara, 5);
    let before = hand_size(&duel, A);

    unplayable(
        &mut duel,
        catalog,
        332057,
        Place::CombatStatus { side: Side::Own },
    );

    assert_eq!((hp(&duel, A, 0), hand_size(&duel, A)), (6, before + 1));
    assert!(adventured(&duel));
}

#[test]
fn geniuss_upgrade_technique_makes_an_item_and_empowers_the_two_costliest() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    let before = hand_size(&duel, A);

    play_new(&mut duel, catalog, A, 332060, &[]);

    assert_eq!(hand_size(&duel, A), before + 1);
    assert_eq!(marks(&duel, A, CardMark::Empowerment).0, 2);
}

#[test]
fn the_power_of_research_gives_a_die_after_a_card_costing_three() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    play_new(&mut duel, catalog, A, 332064, &[]);
    let before = dice(&duel, A);

    play_new(&mut duel, catalog, A, FILLER, &[]);

    assert_eq!(before - dice(&duel, A), 2);
}

#[test]
fn feasting_in_a_shared_toast_draws_two_and_gives_two_dice_to_both_next_round() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    play_new(&mut duel, catalog, A, 332066, &[]);
    let before = (hand_size(&duel, A), hand_size(&duel, B));

    pass_round(catalog, &mut duel);

    assert_eq!(
        (hand_size(&duel, A), hand_size(&duel, B)),
        (before.0 + 4, before.1 + 4)
    );
    assert_eq!(in_play(&duel, A, 303250), []);
}

#[test]
fn ancient_courtyard_needs_equipment_then_cuts_the_next_weapon_by_two() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    assert!(refused(&duel, catalog, 330001));
    equip(&mut duel, catalog, 312029, 0);
    play_new(&mut duel, catalog, A, 330001, &[]);
    let before = dice(&duel, A);

    equip(&mut duel, catalog, 311104, 0);

    assert_eq!(before - dice(&duel, A), 1);
}

#[test]
fn covenant_of_rock_needs_no_dice_and_gives_two_different_basic_dice() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    assert!(refused(&duel, catalog, 330002));
    duel.fields[A.index()].dice = Dice::new(Vec::new());

    play_new(&mut duel, catalog, A, 330002, &[]);

    let faces = duel.fields[A.index()].dice.faces().to_vec();
    assert_eq!(faces.len(), 2);
    assert_ne!(faces[0], faces[1]);
}

#[test]
fn joyous_celebration_applies_the_active_element_to_each_affected_character() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    let diluc = character(&duel, A, 1);
    duel.character_mut(diluc).unwrap().aura.keep(Element::Cryo);

    play_new(&mut duel, catalog, A, 330003, &[]);

    assert_eq!(
        duel.cards[&in_play(&duel, A, 106)[0]].attached_to,
        Some(diluc)
    );
}

#[test]
fn day_of_resistance_takes_one_off_four_hits_this_round() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    let target = character(&duel, A, 0);
    play_new(&mut duel, catalog, A, 330007, &[target]);

    assert_eq!(
        loss(
            &mut duel,
            catalog,
            B,
            &damage("Physical", 2, "OpponentActive")
        ),
        1
    );
    assert_eq!(
        token(&duel, in_play(&duel, A, 300004)[0], TokenKey::LIFE),
        3
    );
}

#[test]
fn vicious_ancient_battle_takes_a_point_of_energy_from_the_opposing_active_character() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    let foe = character(&duel, B, 0);
    duel.character_mut(foe).unwrap().energy = 1;

    play_new(&mut duel, catalog, A, 330008, &[]);

    assert_eq!(energy(&duel, B), 0);
}

#[test]
fn the_other_side_of_the_frostmoon_reduces_a_hand_card_now_and_each_round() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);

    play_new(&mut duel, catalog, A, 330013, &[]);
    assert_eq!(marks(&duel, A, CardMark::CostReduction).0, 1);
    next_round(&mut duel, catalog);

    assert_eq!(marks(&duel, A, CardMark::CostReduction).0, 2);
}

#[test]
fn streaming_song_converts_three_dice_and_boosts_and_heals_on_reactions() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    duel.fields[A.index()].dice = Dice::new(vec![DieFace::Of(Element::Geo); 6]);
    let barbara = character(&duel, A, 0);
    set_hp(&mut duel, barbara, 5);

    play_new(&mut duel, catalog, A, 330015, &[]);
    let omni = duel.fields[A.index()]
        .dice
        .faces()
        .iter()
        .filter(|face| **face == DieFace::Omni)
        .count();
    assert_eq!(omni, 3);
    aura(&mut duel, B, Element::Pyro);

    assert_eq!(
        loss(&mut duel, catalog, A, &damage("Hydro", 1, "OpponentActive")),
        4
    );
    assert_eq!(hp(&duel, A, 0), 6);
}

#[test]
fn flickering_four_leaf_sigil_switches_to_its_character_at_the_end_phase() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    let diluc = character(&duel, A, 1);
    play_new(&mut duel, catalog, A, 332027, &[diluc]);

    next_round(&mut duel, catalog);

    assert_eq!(duel.active(A), Some(diluc));
}

#[test]
fn a_blessing_from_m_turns_a_summons_usages_into_two_dice_and_heals_from_three() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    let guard = create(
        &mut duel,
        catalog,
        A,
        301028,
        Place::Summon { side: Side::Own },
    );
    duel.cards
        .get_mut(&guard)
        .unwrap()
        .tokens
        .insert(TokenKey::LIFE, 3);
    let barbara = character(&duel, A, 0);
    set_hp(&mut duel, barbara, 5);
    duel.fields[A.index()].dice = Dice::new(Vec::new());

    play_new(&mut duel, catalog, A, 332054, &[guard]);

    let faces = duel.fields[A.index()].dice.faces().to_vec();
    assert_eq!(faces.len(), 2);
    assert_ne!(faces[0], faces[1]);
    assert_eq!(hp(&duel, A, 0), 7);
    assert_eq!(in_play(&duel, A, 301028), []);
}

#[test]
fn revelrous_beats_draws_two_and_gives_an_omni_die_per_weapon_or_artifact_in_hand() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    duel.fields[A.index()].hand.clear();
    hand(&mut duel, A, 311104);
    hand(&mut duel, A, 312029);
    let before = dice(&duel, A);

    play_new(&mut duel, catalog, A, 332055, &[]);

    assert_eq!(hand_size(&duel, A), 4);
    assert_eq!(dice(&duel, A), before);
}

#[test]
fn plan_to_save_the_world_sets_both_active_characters_to_five_hp_at_the_next_rounds_end() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    play_new(&mut duel, catalog, A, 332058, &[]);

    next_round(&mut duel, catalog);
    assert_eq!((hp(&duel, A, 0), hp(&duel, B, 0)), (12, FOE_HP));
    next_round(&mut duel, catalog);

    assert_eq!((hp(&duel, A, 0), hp(&duel, B, 0)), (5, 5));
}

#[test]
fn morning_mist_puts_the_two_cheapest_hand_cards_under_the_deck_and_draws_two() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    duel.fields[A.index()].hand.clear();
    for id in [FILLER, 332055, 332058] {
        hand(&mut duel, A, id);
    }

    unplayable(
        &mut duel,
        catalog,
        332059,
        Place::CombatStatus { side: Side::Own },
    );

    assert_eq!(hand_cards(&duel, A, FILLER), 3);
    assert_eq!(in_deck(&duel, A, 332055) + in_deck(&duel, A, 332058), 2);
}

#[test]
fn morning_mist_adventures_when_discarded_from_the_hand() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    duel.fields[A.index()].hand.clear();
    hand(&mut duel, A, 332059);

    effect(
        &mut duel,
        catalog,
        A,
        r#"{"type": "DiscardHand", "highest": 1}"#,
    );

    assert!(adventured(&duel));
}

#[test]
fn fruits_of_training_cuts_the_selected_characters_next_elemental_skill_when_another_prepares() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    let diluc = character(&duel, A, 1);
    play_new(&mut duel, catalog, A, 332048, &[diluc]);

    let prepare = r#"{"type": "CreateCard", "card": 112071, "place": {"type": "Status", "on": "Active"},
        "prepare": 12074}"#;
    effect(&mut duel, catalog, A, prepare);

    let cut = in_play(&duel, A, 303242);
    assert_eq!(cut.len(), 1);
    assert_eq!(duel.cards[&cut[0]].attached_to, Some(diluc));
    assert_eq!(
        token(&duel, in_play(&duel, A, 303241)[0], TokenKey::LIFE),
        1
    );
}

#[test]
fn fruits_of_training_in_effect_cuts_the_next_elemental_skill_by_one() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    create(
        &mut duel,
        catalog,
        A,
        303242,
        Place::Status { on: Target::Active },
    );

    assert_eq!(skill_cost(&mut duel, catalog, A, SkillTag::Elemental), 2);
    assert_eq!(in_play(&duel, A, 303242), []);
}

#[test]
fn fight_for_death_draws_one_and_gives_two_max_hp_per_fallen_character() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    let ganyu = character(&duel, A, 2);
    set_hp(&mut duel, ganyu, 0);
    let before = hand_size(&duel, A);

    play_new(&mut duel, catalog, A, 330011, &[]);

    assert_eq!(hand_size(&duel, A), before + 1);
    let max_hp = |slot| duel.character(character(&duel, A, slot)).unwrap().max_hp;
    assert_eq!((max_hp(0), max_hp(1), hp(&duel, A, 0)), (14, 12, 14));
}

/// `who` picks the offered card of id `id`.
fn pick_card(duel: &mut Duel, catalog: &CardCatalog, who: Controller, id: u32) {
    let Awaiting::Discover { offered, .. } = duel.awaiting().clone() else {
        panic!("no Discover waits: {:?}", duel.awaiting());
    };
    let card = *offered
        .iter()
        .find(|card| duel.cards[card].id == CardId(id))
        .unwrap();

    duel.apply(catalog, who, Operation::Discover { card }, T0)
        .unwrap();
}

#[test]
fn lost_legacies_in_the_sand_can_put_the_opponents_costliest_card_under_their_deck() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    duel.fields[B.index()].hand.clear();
    hand(&mut duel, B, FILLER);
    let cheap = hand(&mut duel, B, 332055);
    play_new(&mut duel, catalog, A, 330012, &[]);

    pick_card(&mut duel, catalog, A, 300008);

    assert_eq!(duel.fields[B.index()].hand, [cheap]);
    assert_eq!(
        duel.cards[duel.fields[B.index()].deck.first().unwrap()].id,
        CardId(FILLER)
    );
}

#[test]
fn lost_legacies_in_the_sand_can_cycle_the_whole_hand_for_one_more_card() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    duel.fields[A.index()].hand.clear();
    hand(&mut duel, A, 332055);
    hand(&mut duel, A, 332058);
    let card = hand(&mut duel, A, 330012);
    play(&mut duel, catalog, A, card, &[]);

    pick_card(&mut duel, catalog, A, 300009);

    assert_eq!((hand_size(&duel, A), hand_cards(&duel, A, FILLER)), (3, 3));
    assert_eq!(in_deck(&duel, A, 332055) + in_deck(&duel, A, 332058), 2);
}

#[test]
fn passing_of_judgment_invalidates_the_opponents_events_and_cycles_their_hand_on_a_discard() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    play_new(&mut duel, catalog, A, 330006, &[]);
    duel.apply(catalog, A, Operation::Pass, T0).unwrap();
    duel.fields[B.index()].hand.clear();
    let beats = hand(&mut duel, B, 332055);
    let plan = hand(&mut duel, B, 332058);

    play(&mut duel, catalog, B, beats, &[]);
    assert!(duel.cards[&plan].invalidated);
    effect(
        &mut duel,
        catalog,
        B,
        r#"{"type": "DiscardHand", "highest": 1}"#,
    );

    assert_eq!(hand_size(&duel, B), 0);
}

#[test]
fn cleaning_time_gives_a_die_per_kind_of_hand_mark_up_to_two() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    duel.fields[A.index()].hand.clear();
    let marks = [
        CardMark::CostReduction,
        CardMark::CostIncrease,
        CardMark::Empowerment,
    ];
    for mark in marks {
        let card = hand(&mut duel, A, FILLER);
        duel.cards.get_mut(&card).unwrap().marks.insert(mark, 1);
    }

    duel.fields[A.index()].dice = Dice::new(Vec::new());

    play_new(&mut duel, catalog, A, 332062, &[]);

    assert_eq!(dice(&duel, A), 2);
}

#[test]
fn witchs_homework_draws_a_talent_and_reduces_it_with_three_talents_in_the_deck() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    for talent in [212011, 213011, 211011] {
        duel.starting_decks[A.index()].push(CardId(talent));
    }

    let talent = duel.add_card(CardId(213011), A, Zone::Deck);
    duel.fields[A.index()].deck.insert(0, talent);
    duel.fields[A.index()].hand.clear();

    play_new(&mut duel, catalog, A, 332065, &[]);

    assert_eq!(duel.fields[A.index()].hand, [talent]);
    assert_eq!(marks(&duel, A, CardMark::CostReduction).0, 1);
}

#[test]
fn water_and_justice_shares_the_hp_out_then_heals_each_character_one() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    for (slot, hp) in [(0, 2), (1, 10), (2, 6)] {
        let target = character(&duel, A, slot);
        set_hp(&mut duel, target, hp);
    }

    play_new(&mut duel, catalog, A, 331805, &[]);

    assert_eq!([0, 1, 2].map(|slot| hp(&duel, A, slot)), [7, 7, 7]);
}

#[test]
fn in_the_name_of_the_extreme_swaps_hands_then_the_smaller_draws_to_even() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    duel.fields[A.index()].hand.clear();
    hand(&mut duel, A, FILLER);
    duel.fields[B.index()].hand.clear();
    for _ in 0..3 {
        hand(&mut duel, B, 332055);
    }

    play_new(&mut duel, catalog, A, 332044, &[]);

    assert_eq!((hand_cards(&duel, A, 332055), hand_size(&duel, B)), (3, 3));
}

#[test]
fn clink_clank_legion_makes_three_random_cards_of_original_cost_three() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    let before = hand_size(&duel, A);

    unplayable(
        &mut duel,
        catalog,
        332061,
        Place::CombatStatus { side: Side::Own },
    );

    assert_eq!(hand_size(&duel, A), before + 3);
}

/// Polearm Xiangling, catalyst Barbara and bow Ganyu.
const POLEARM_PARTY: [u32; 3] = [1302, 1201, 1101];
/// Three Monster characters.
const MONSTERS: [u32; 3] = [2201, 2302, 2401];
const CRYSTALLIZE: u32 = 111;
/// Changing Shifts, an event of no cost and no target.
const FREE_EVENT: u32 = 332002;

/// `who`'s active character uses the Technique `skill` of the card it holds.
fn use_technique(duel: &mut Duel, catalog: &CardCatalog, who: Controller, skill: u32) {
    pay(duel, catalog, who, |dice| Operation::Attack {
        skill: SkillId(skill),
        dice,
    });
}

/// Replaces `who`'s deck with fresh cards of `ids`, the last on top.
fn stack_deck(duel: &mut Duel, who: Controller, ids: &[u32]) {
    duel.fields[who.index()].deck.clear();
    for id in ids {
        let card = duel.add_card(CardId(*id), who, Zone::Deck);
        duel.fields[who.index()].deck.push(card);
    }
}

fn row_dice(catalog: &CardCatalog, id: CardId) -> usize {
    let cost = catalog.card(id).unwrap().cost.as_ref().unwrap();

    cost.dice_count()
}

#[test]
fn vortex_vanquisher_adds_one_while_shielded_and_a_shield_point_after_an_elemental_skill() {
    let catalog = pack!();
    let mut duel = table(catalog, POLEARM_PARTY, FOES);
    equip(&mut duel, catalog, 311404, 0);
    let physical = damage("Physical", 1, "OpponentActive");
    let bare = loss(&mut duel, catalog, A, &physical);

    let shield = create(
        &mut duel,
        catalog,
        A,
        CRYSTALLIZE,
        Place::CombatStatus { side: Side::Own },
    );
    let shielded = loss(&mut duel, catalog, A, &physical);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    let once = token(&duel, shield, TokenKey::LIFE);
    b_passes(&mut duel, catalog);
    attack(&mut duel, catalog, A, SkillTag::Elemental);

    assert_eq!((bare, shielded), (2, 3));
    assert_eq!(once, 2);
    assert_eq!(token(&duel, shield, TokenKey::LIFE), 2);
}

#[test]
fn nature_and_wisdom_draws_one_then_lets_the_hand_be_switched() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    let before = hand_size(&duel, A);

    play_new(&mut duel, catalog, A, 331804, &[]);
    let waiting = duel.awaiting().clone();
    let cards = duel.fields[A.index()].hand[..2].to_vec();
    duel.apply(catalog, A, Operation::Redraw { cards }, T0)
        .unwrap();

    assert_eq!(waiting, Awaiting::Redraw { who: [A].into() });
    assert_eq!(duel.awaiting(), &Awaiting::Action { who: A });
    assert_eq!(hand_size(&duel, A), before + 1);
}

#[test]
fn moon_and_homeland_returns_the_next_card_played_at_the_next_round_start() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    play_new(&mut duel, catalog, A, 331807, &[]);

    play_new(&mut duel, catalog, A, FREE_EVENT, &[]);
    let recorded = in_play(&duel, A, 303184).len();
    play_new(&mut duel, catalog, A, FREE_EVENT, &[]);
    next_round(&mut duel, catalog);

    assert_eq!(recorded, 1);
    assert_eq!(hand_cards(&duel, A, FREE_EVENT), 1);
    assert_eq!(in_play(&duel, A, 303183), []);
    assert_eq!(in_play(&duel, A, 303184), []);
}

#[test]
fn return_of_the_three_moons_discards_three_heals_next_round_and_returns_them_after() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    duel.fields[A.index()].hand.clear();
    for id in [332004, 332001, 321004, 332055, FREE_EVENT] {
        hand(&mut duel, A, id);
    }

    let hurt = character(&duel, A, 0);
    set_hp(&mut duel, hurt, 5);

    play_new(&mut duel, catalog, A, 330014, &[]);
    let kept: Vec<CardId> = duel.fields[A.index()]
        .hand
        .iter()
        .map(|card| duel.cards[card].id)
        .collect();
    next_round(&mut duel, catalog);
    let healed = hp(&duel, A, 0);
    let early = hand_cards(&duel, A, 321004);
    next_round(&mut duel, catalog);

    assert_eq!(kept, [CardId(332004), CardId(FREE_EVENT)]);
    assert_eq!((healed, early), (8, 0));
    for id in [332001, 321004, 332055] {
        assert_eq!(hand_cards(&duel, A, id), 1, "card {id}");
    }

    assert_eq!(marks(&duel, A, CardMark::CostReduction).0, 9);
    assert_eq!(in_play(&duel, A, 300012), []);
}

#[test]
fn art_of_sleepy_meditation_offers_three_techniques_and_cuts_the_next_card_from_outside() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);

    play_new(&mut duel, catalog, A, 332045, &[]);
    let Awaiting::Discover { offered, .. } = duel.awaiting().clone() else {
        panic!("no Discover waits: {:?}", duel.awaiting());
    };

    let ids: Vec<u32> = offered.iter().map(|card| duel.cards[card].id.0).collect();
    pick(&mut duel, catalog, A);
    let technique = *duel.fields[A.index()].hand.last().unwrap();
    let id = duel.cards[&technique].id;
    let before = dice(&duel, A);
    let holder = character(&duel, A, 0);
    play(&mut duel, catalog, A, technique, &[holder]);

    assert_eq!(ids.len(), 3);
    assert!(
        ids.iter().all(|id| (313001..=313010).contains(id)),
        "{ids:?}"
    );
    assert_eq!(
        before - dice(&duel, A),
        row_dice(catalog, id).saturating_sub(2)
    );
    assert_eq!(in_play(&duel, A, 303239), []);
}

#[test]
fn xenochromatic_hunters_ray_deals_two_physical_and_spends_a_usage() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    let ray = equip(&mut duel, catalog, 313001, 0);
    let foe = character(&duel, B, 0);

    use_technique(&mut duel, catalog, A, 3130011);

    assert_eq!(FOE_HP - duel.character(foe).unwrap().hp, 2);
    assert_eq!(token(&duel, ray, TokenKey::LIFE), 1);
}

#[test]
fn tepetlisaurus_draws_two_and_shields_its_holder_once_the_hand_holds_an_outside_card() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    equip(&mut duel, catalog, 313004, 0);
    let before = hand_size(&duel, A);

    use_technique(&mut duel, catalog, A, 3130041);
    let drawn = hand_size(&duel, A) - before;
    let unshielded = in_play(&duel, A, 301301).len();
    b_passes(&mut duel, catalog);
    hand(&mut duel, A, FREE_EVENT);
    use_technique(&mut duel, catalog, A, 3130041);

    assert_eq!((drawn, unshielded), (2, 0));
    let paydirt = in_play(&duel, A, 301301);
    assert_eq!(paydirt.len(), 1);
    assert_eq!(token(&duel, paydirt[0], TokenKey::LIFE), 2);
    assert_eq!(in_play(&duel, A, 313004), []);
}

#[test]
fn waverider_shields_its_holder_deals_two_and_gains_a_usage_when_switched_out() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    let waverider = equip(&mut duel, catalog, 313007, 0);
    let shield = in_play(&duel, A, 301304);
    let foe = character(&duel, B, 0);

    use_technique(&mut duel, catalog, A, 3130071);
    let used = token(&duel, waverider, TokenKey::LIFE);
    b_passes(&mut duel, catalog);
    switch_to(&mut duel, catalog, 1);

    assert_eq!(shield.len(), 1);
    assert_eq!(token(&duel, shield[0], TokenKey::LIFE), 2);
    assert_eq!(FOE_HP - duel.character(foe).unwrap().hp, 2);
    assert_eq!((used, token(&duel, waverider, TokenKey::LIFE)), (1, 2));
}

#[test]
fn tatankasaurus_spends_its_holders_next_two_turns_on_normal_attacks() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    equip(&mut duel, catalog, 313008, 0);
    let holder = character(&duel, A, 0);
    let normal = skill_of(catalog, CardId(PARTY[0]), SkillTag::Normal);

    use_technique(&mut duel, catalog, A, 3130081);
    let prepared = in_play(&duel, A, 301303).len();
    b_passes(&mut duel, catalog);

    assert_eq!(prepared, 1);
    assert_eq!(duel.skill_uses(holder, normal), 2);
    assert_eq!(in_play(&duel, A, 301303), []);
    assert_eq!(in_play(&duel, A, 301305), []);
    assert_eq!(duel.awaiting(), &Awaiting::Action { who: A });
}

#[test]
fn rawr_rawr_creates_yikes_draws_a_technique_and_cuts_the_next_technique_by_two() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    let mut deck = vec![FILLER; 5];
    deck.insert(1, 313002);
    stack_deck(&mut duel, A, &deck);
    equip(&mut duel, catalog, 313009, 0);
    let yikes = in_play(&duel, A, 301306).len();

    use_technique(&mut duel, catalog, A, 3130092);
    let drawn = hand_cards(&duel, A, 313002);
    b_passes(&mut duel, catalog);
    let before = dice(&duel, A);
    let technique = *duel.fields[A.index()]
        .hand
        .iter()
        .find(|card| duel.cards[card].id == CardId(313002))
        .unwrap();
    let holder = character(&duel, A, 1);
    play(&mut duel, catalog, A, technique, &[holder]);

    assert_eq!((yikes, drawn), (1, 1));
    assert_eq!(before - dice(&duel, A), 0);
    assert_eq!(in_play(&duel, A, 301308), []);
}

#[test]
fn yikes_shields_and_deals_three_as_the_sixth_technique_of_the_match_is_played() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    create(
        &mut duel,
        catalog,
        A,
        301306,
        Place::CombatStatus { side: Side::Own },
    );
    duel.fields[A.index()].played.insert(CardId(313002), 4);
    let foe = character(&duel, B, 0);

    equip(&mut duel, catalog, 313002, 0);
    let fifth = FOE_HP - duel.character(foe).unwrap().hp;
    equip(&mut duel, catalog, 313002, 1);

    assert_eq!(fifth, 0);
    assert_eq!(FOE_HP - duel.character(foe).unwrap().hp, 3);
    let cheers = in_play(&duel, A, 301307);
    assert_eq!(cheers.len(), 1);
    assert_eq!(token(&duel, cheers[0], TokenKey::LIFE), 3);
}

#[test]
fn blubberbeast_switches_to_the_next_character_and_draws_a_highest_or_lowest_cost_card() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    equip(&mut duel, catalog, 313010, 0);
    stack_deck(&mut duel, A, &[332004, FREE_EVENT, 332001]);

    use_technique(&mut duel, catalog, A, 3130101);

    assert_eq!(duel.active(A), Some(character(&duel, A, 1)));
    assert_eq!(in_deck(&duel, A, 332004), 1);
    assert_eq!(duel.fields[A.index()].deck.len(), 2);
}

#[test]
fn lil_fungis_fiesta_grows_cheaper_on_monster_skills_and_grows_a_monster_when_discarded() {
    let catalog = pack!();
    let mut duel = table(catalog, MONSTERS, FOES);
    let fiesta = hand(&mut duel, A, 332063);
    let max_hp = |duel: &Duel| -> u32 {
        (0..3)
            .map(|slot| duel.character(character(duel, A, slot)).unwrap().max_hp)
            .sum()
    };

    let before = max_hp(&duel);

    attack(&mut duel, catalog, A, SkillTag::Normal);
    let reduced = duel.cards[&fiesta]
        .marks
        .get(&CardMark::CostReduction)
        .copied();
    effect(
        &mut duel,
        catalog,
        A,
        r#"{"type": "DiscardCard", "card": 332063}"#,
    );

    assert_eq!(reduced, Some(1));
    assert_eq!(max_hp(&duel), before + 1);
}

#[test]
fn lil_fungis_fiesta_played_on_a_monster_adds_one_to_its_damage() {
    let catalog = pack!();
    let mut duel = table(catalog, MONSTERS, FOES);
    let monster = character(&duel, A, 0);
    play_new(&mut duel, catalog, A, 332063, &[monster]);

    let hit = loss(
        &mut duel,
        catalog,
        A,
        &damage("Physical", 1, "OpponentActive"),
    );

    assert_eq!(hit, 2);
    assert_eq!(in_play(&duel, A, 303249).len(), 1);
}

#[test]
fn fresh_wind_of_freedom_keeps_the_turn_once_after_a_defeat_on_its_action() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    play_new(&mut duel, catalog, A, 330004, &[]);
    let [first, second] = [0, 1].map(|slot| character(&duel, B, slot));
    set_hp(&mut duel, first, 1);
    set_hp(&mut duel, second, 1);

    attack(&mut duel, catalog, A, SkillTag::Normal);
    let next = character(&duel, B, 1);
    let pick = Operation::SelectOnStage { character: next, dice: Vec::new() };
    duel.apply(catalog, B, pick, T0).unwrap();
    let again = duel.awaiting().clone();
    attack(&mut duel, catalog, A, SkillTag::Normal);
    let pick = Operation::SelectOnStage {
        character: character(&duel, B, 2),
        dice: Vec::new(),
    };

    duel.apply(catalog, B, pick, T0).unwrap();

    assert_eq!(again, Awaiting::Action { who: A });
    assert_eq!(duel.awaiting(), &Awaiting::Action { who: B });
}

#[test]
fn pilgrimage_tallies_each_sides_damage_and_buffs_the_side_ahead_at_the_next_round() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    play_new(&mut duel, catalog, A, 330010, &[]);
    let [ours, theirs] = [A, B].map(|side| in_play(&duel, side, 300006)[0]);
    let start = token(&duel, ours, COUNTER);

    effect(
        &mut duel,
        catalog,
        A,
        &damage("Physical", 2, "OpponentActive"),
    );
    effect(
        &mut duel,
        catalog,
        B,
        &damage("Physical", 1, "OpponentActive"),
    );
    let tallies = (token(&duel, ours, COUNTER), token(&duel, theirs, COUNTER));
    next_round(&mut duel, catalog);
    let cleared = (token(&duel, ours, COUNTER), token(&duel, theirs, COUNTER));
    let hit = loss(
        &mut duel,
        catalog,
        A,
        &damage("Physical", 1, "OpponentActive"),
    );

    assert_eq!(start, 1);
    assert_eq!(tallies, (3, 1));
    assert_eq!(cleared, (0, 1));
    assert_eq!(hit, 2);
    assert_eq!(in_play(&duel, B, 300007), []);
}

/// Fills the energy of `who`'s character in `slot`, for a talent that costs some.
fn charge_full(duel: &mut Duel, who: Controller, slot: usize) {
    let holder = character(duel, who, slot);
    let state = duel.character_mut(holder).unwrap();
    state.energy = state.max_energy;
}

/// `json`, one `Effect`, run by A's character in `slot`, giving the HP B's active one loses.
fn loss_by(duel: &mut Duel, catalog: &CardCatalog, slot: usize, json: &str) -> u32 {
    let target = duel.active(B).unwrap();
    let before = duel.character(target).unwrap().hp;
    let this = character(duel, A, slot);
    run(duel, catalog, this, serde_json::from_str(json).unwrap());

    before - duel.character(target).unwrap().hp
}

/// The HP B's active character loses to A's active one using its `tag` skill.
fn skill_loss(duel: &mut Duel, catalog: &CardCatalog, tag: SkillTag) -> u32 {
    let target = duel.active(B).unwrap();
    let before = duel.character(target).unwrap().hp;
    attack(duel, catalog, A, tag);

    before - duel.character(target).unwrap().hp
}

/// `skill_loss` of a Normal Attack begun on an even dice count, so a Charged Attack.
fn charged_loss(duel: &mut Duel, catalog: &CardCatalog) -> u32 {
    give_omni(duel, A, DICE);
    skill_loss(duel, catalog, SkillTag::Normal)
}

#[test]
fn genesis_of_starsigns_attacks_on_equip_cuts_normal_attacks_and_readies_a_vaporize_bonus() {
    let catalog = pack!();
    let mut duel = table(catalog, [1203, 1301, 1101], FOES);
    equip(&mut duel, catalog, 212032, 0);
    let attacked = FOE_HP - hp(&duel, B, 0);
    let readied = in_play(&duel, A, 212033).len();

    b_passes(&mut duel, catalog);
    let cost = skill_cost(&mut duel, catalog, A, SkillTag::Normal);
    aura(&mut duel, B, Element::Pyro);
    let vaporized = loss(&mut duel, catalog, A, &damage("Hydro", 1, "OpponentActive"));

    assert_eq!((attacked, readied), (1, 1));
    assert_eq!(cost, 2);
    assert_eq!(vaporized, 5);
    assert_eq!(in_play(&duel, A, 212033), []);
}

#[test]
fn the_overflow_bursts_on_equip_and_its_prayer_adds_one_hydro_after_a_normal_attack_a_round() {
    let catalog = pack!();
    let mut duel = table(catalog, [1207, 1301, 1101], FOES);
    create(
        &mut duel,
        catalog,
        A,
        112072,
        Place::CombatStatus { side: Side::Own },
    );
    charge_full(&mut duel, A, 0);
    equip(&mut duel, catalog, 212071, 0);
    let prayers = (in_play(&duel, A, 112072), in_play(&duel, A, 112073).len());

    b_passes(&mut duel, catalog);
    let first = skill_loss(&mut duel, catalog, SkillTag::Normal);
    let second = skill_loss(&mut duel, catalog, SkillTag::Normal);

    assert_eq!(prayers, (Vec::new(), 1));
    assert_eq!((first, second), (4, 3));
}

#[test]
fn heir_to_the_ancient_seas_authority_adds_one_to_two_hits_after_a_hydro_reaction() {
    let catalog = pack!();
    let mut duel = table(catalog, [1210, 1301, 1101], FOES);
    equip(&mut duel, catalog, 212101, 0);
    let attacked = FOE_HP - hp(&duel, B, 0);

    aura(&mut duel, B, Element::Pyro);
    effect(&mut duel, catalog, A, &damage("Hydro", 1, "OpponentActive"));
    let glories = in_play(&duel, A, 112103).len();
    let hits: Vec<u32> = (0..3)
        .map(|_| {
            loss(
                &mut duel,
                catalog,
                A,
                &damage("Physical", 1, "OpponentActive"),
            )
        })
        .collect();

    assert_eq!((attacked, glories), (1, 1));
    assert_eq!(hits, [2, 2, 1]);
}

#[test]
fn sparkborne_magic_gives_explosive_spark_and_two_pyro_after_two_charged_attacks_a_round() {
    let catalog = pack!();
    let mut duel = table(catalog, [1306, 1201, 1101], FOES);
    equip(&mut duel, catalog, 213062, 0);
    let spark = in_play(&duel, A, 113061).len();

    let first = charged_loss(&mut duel, catalog);
    b_passes(&mut duel, catalog);
    let second = charged_loss(&mut duel, catalog);
    let third = charged_loss(&mut duel, catalog);

    assert_eq!(spark, 1);
    assert_eq!([first, second, third], [4, 3, 1]);
}

#[test]
fn phantasmal_nocturne_summons_oz_and_adds_one_to_three_electro_reactions_a_round() {
    let catalog = pack!();
    let mut duel = table(catalog, [1401, 1301, 1201], FOES);
    equip(&mut duel, catalog, 214012, 0);
    let oz = in_play(&duel, A, 114011).len();

    let mut hits = Vec::new();
    for _ in 0..4 {
        aura(&mut duel, B, Element::Cryo);
        hits.push(loss(
            &mut duel,
            catalog,
            A,
            &damage("Electro", 1, "OpponentActive"),
        ));
    }

    assert_eq!(oz, 1);
    assert_eq!(hits, [3, 3, 3, 2]);
}

#[test]
fn surge_of_lightning_lends_the_wolf_within_for_a_round_and_adds_one_to_its_hits() {
    let catalog = pack!();
    let mut duel = table(catalog, [1402, 1301, 1201], FOES);
    equip(&mut duel, catalog, 214022, 0);
    let wolf = in_play(&duel, A, 114021);

    b_passes(&mut duel, catalog);
    let hit = skill_loss(&mut duel, catalog, SkillTag::Normal);

    assert_eq!(wolf.len(), 1);
    assert_eq!(token(&duel, wolf[0], TokenKey::ROUND_COUNT), 1);
    assert_eq!(hit, 5);
}

#[test]
fn sevenfold_transmutation_summons_a_large_wind_spirit_and_adds_one_for_talented_characters() {
    let catalog = pack!();
    let mut duel = table(catalog, [1501, 1301, 1201], FOES);
    equip(&mut duel, catalog, 215012, 0);
    let spirit = in_play(&duel, A, 115011).len();

    let talented = loss_by(
        &mut duel,
        catalog,
        0,
        &damage("Physical", 1, "OpponentActive"),
    );
    let plain = loss_by(
        &mut duel,
        catalog,
        1,
        &damage("Physical", 1, "OpponentActive"),
    );

    assert_eq!(spirit, 1);
    assert_eq!((talented, plain), (2, 1));
}

#[test]
fn book_of_blinding_light_summons_solar_isotoma_with_two_silver_isotoma_and_a_die() {
    let catalog = pack!();
    let mut duel = table(catalog, [1604, 1301, 1201], FOES);
    let before = dice(&duel, A);
    equip(&mut duel, catalog, 216042, 0);
    let silver = in_play(&duel, A, 116042);
    let gained = dice(&duel, A) + 2 - before;
    let isotoma = in_play(&duel, A, 116041).len();

    switch_to(&mut duel, catalog, 1);
    let standby = [hp(&duel, B, 1), hp(&duel, B, 2)];
    attack(&mut duel, catalog, A, SkillTag::Normal);

    assert_eq!((isotoma, silver.len(), gained), (1, 1, 1));
    assert_eq!(token(&duel, silver[0], TokenKey::LIFE), 1);
    assert_eq!(
        [standby[0] - hp(&duel, B, 1), standby[1] - hp(&duel, B, 2)],
        [1, 1]
    );
}

/// `count` Physical hits of 1 from B's active character on A's active one.
fn hit_a(duel: &mut Duel, catalog: &CardCatalog, count: usize) {
    for _ in 0..count {
        effect(duel, catalog, B, &damage("Physical", 1, "OpponentActive"));
    }
}

#[test]
fn chilling_penalty_cuts_a_cryo_die_adds_one_and_pierces_or_heals_by_wriothesleys_hp() {
    let catalog = pack!();
    let mut duel = table(catalog, [1111, 1301, 1201], FOES);
    let wriothesley = character(&duel, A, 0);
    let icefang = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let penalty = in_play(&duel, A, 111111);

    b_passes(&mut duel, catalog);
    let healthy = skill_cost(&mut duel, catalog, A, SkillTag::Normal);
    let pierced = duel.character(wriothesley).unwrap().hp;
    set_hp(&mut duel, wriothesley, 5);
    let hurt = skill_cost(&mut duel, catalog, A, SkillTag::Normal);

    assert_eq!((icefang, penalty.len()), (2, 1));
    assert_eq!((healthy, pierced), (2, 10));
    assert_eq!((hurt, duel.character(wriothesley).unwrap().hp), (3, 7));
    assert_eq!(FOE_HP - hp(&duel, B, 0), 6);
    assert_eq!(in_play(&duel, A, 111111), []);
}

#[test]
fn darkgold_wolfbite_leaves_lingering_icicles_and_costs_less_after_wriothesley_is_hit() {
    let catalog = pack!();
    let mut duel = table(catalog, [1111, 1301, 1201], FOES);
    hit_a(&mut duel, catalog, 4);

    let cost = skill_cost(&mut duel, catalog, A, SkillTag::Burst);
    let burst = FOE_HP - hp(&duel, B, 0);
    let icicles = in_play(&duel, A, 111112).len();
    b_passes(&mut duel, catalog);

    assert_eq!((cost, burst, icicles), (1, 2, 1));
    assert_eq!(FOE_HP - hp(&duel, B, 0), 4);
    assert_eq!(in_play(&duel, A, 111112), []);
}

#[test]
fn terror_for_the_evildoers_attacks_on_equip_and_spends_three_penalty_points_on_one_more_damage() {
    let catalog = pack!();
    let mut duel = table(catalog, [1111, 1301, 1201], FOES);
    let talent = equip(&mut duel, catalog, 211111, 0);
    let attacked = FOE_HP - hp(&duel, B, 0);

    b_passes(&mut duel, catalog);
    hit_a(&mut duel, catalog, 3);
    let points = token(&duel, talent, COUNTER);
    let boosted = skill_loss(&mut duel, catalog, SkillTag::Elemental);

    assert_eq!((attacked, points), (1, 3));
    assert_eq!(boosted, 3);
    assert_eq!(token(&duel, talent, COUNTER), 0);
}

#[test]
fn ring_of_bursting_grenades_leaves_shells_that_hit_the_character_switched_in() {
    let catalog = pack!();
    let mut duel = table(catalog, [1313, 1401, 1301], FOES);
    let burst = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let shells = in_play(&duel, B, 113132);

    effect(
        &mut duel,
        catalog,
        A,
        r#"{"type": "ChangeOnstage", "to": "OpponentNext"}"#,
    );

    assert_eq!((burst, shells.len()), (2, 1));
    assert_eq!(FOE_HP - hp(&duel, B, 1), 1);
    assert_eq!(token(&duel, shells[0], TokenKey::LIFE), 1);
}

#[test]
fn chevreuse_makes_an_overcharged_ball_once_a_round_and_her_skill_discards_it_to_heal() {
    let catalog = pack!();
    let mut duel = table(catalog, [1313, 1401, 1301], FOES);
    let chevreuse = character(&duel, A, 0);
    for _ in 0..2 {
        aura(&mut duel, B, Element::Electro);
        effect(&mut duel, catalog, A, &damage("Pyro", 1, "OpponentActive"));
    }

    let balls = hand_cards(&duel, A, 113131);

    set_hp(&mut duel, chevreuse, 8);
    let skill = skill_loss(&mut duel, catalog, SkillTag::Elemental);

    assert_eq!(balls, 1);
    assert_eq!(skill, 3);
    assert_eq!(hand_cards(&duel, A, 113131), 0);
    assert_eq!(duel.character(chevreuse).unwrap().hp, 9);
}

#[test]
fn overcharged_ball_deals_one_pyro_when_played() {
    let catalog = pack!();
    let mut duel = table(catalog, [1313, 1401, 1301], FOES);

    play_new(&mut duel, catalog, A, 113131, &[]);

    assert_eq!(FOE_HP - hp(&duel, B, 0), 1);
}

#[test]
fn vanguards_coordinated_tactics_needs_pyro_and_electro_and_adds_one_to_two_hits_after_overload() {
    let catalog = pack!();
    let mixed = table(catalog, [1313, 1201, 1301], FOES);
    let mut duel = table(catalog, [1313, 1401, 1301], FOES);
    equip(&mut duel, catalog, 213131, 0);

    aura(&mut duel, B, Element::Electro);
    let overloaded = loss(&mut duel, catalog, A, &damage("Pyro", 1, "OpponentActive"));
    let hits: Vec<u32> = (0..3)
        .map(|_| {
            loss(
                &mut duel,
                catalog,
                A,
                &damage("Electro", 1, "OpponentActive"),
            )
        })
        .collect();

    assert!(refused_on(&mixed, catalog, 213131, 0));
    assert_eq!(overloaded, 3);
    assert_eq!(hits, [2, 2, 1]);
}

/// Whether A's hand refuses card `id` played on A's character in `slot`, whatever the dice.
fn refused_on(duel: &Duel, catalog: &CardCatalog, id: u32, slot: usize) -> bool {
    let mut copy = duel.clone();
    let card = hand(&mut copy, A, id);
    let holder = character(&copy, A, slot);
    let op = |dice| Operation::PlayCard { card, dice, targets: vec![holder], replace: None };

    (0..=8).all(|count| {
        copy.clone()
            .apply(catalog, A, op((0..count).collect()), T0)
            .is_err()
    })
}

#[test]
fn ceremonial_crystalshot_discards_crystal_shrapnel_for_damage_and_draws_and_infuses_geo() {
    let catalog = pack!();
    let mut duel = table(catalog, [1608, 1301, 1201], FOES);
    hand(&mut duel, A, 116081);
    hand(&mut duel, A, 116081);
    let before = hand_size(&duel, A);

    let crystalshot = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let infusion = in_play(&duel, A, 116084).len();
    b_passes(&mut duel, catalog);
    aura(&mut duel, B, Element::Cryo);
    let crystallized = skill_loss(&mut duel, catalog, SkillTag::Normal);

    assert_eq!((crystalshot, infusion), (5, 1));
    assert_eq!(hand_cards(&duel, A, 116081), 0);
    assert_eq!(hand_size(&duel, A), before - 2 + 2);
    assert_eq!(crystallized, 3);
}

#[test]
fn crystal_shrapnel_deals_one_physical_and_draws() {
    let catalog = pack!();
    let mut duel = table(catalog, [1608, 1301, 1201], FOES);
    let before = hand_size(&duel, A);

    play_new(&mut duel, catalog, A, 116081, &[]);

    assert_eq!(FOE_HP - hp(&duel, B, 0), 1);
    assert_eq!(hand_size(&duel, A), before + 1);
}

#[test]
fn navias_burst_summons_rosula_dorata_salute_which_draws_crystal_shrapnel_in_the_end_phase() {
    let catalog = pack!();
    let mut duel = table(catalog, [1608, 1301, 1201], FOES);
    stack_deck(&mut duel, A, &[116081, FILLER, FILLER, FILLER, FILLER]);

    let burst = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let standby = [FOE_HP - hp(&duel, B, 1), FOE_HP - hp(&duel, B, 2)];
    let salute = in_play(&duel, A, 116082);
    let made = hand_cards(&duel, A, 116081);
    next_round(&mut duel, catalog);

    assert_eq!((burst, standby, salute.len(), made), (1, [1, 1], 1, 1));
    assert_eq!(FOE_HP - hp(&duel, B, 0), 2);
    assert_eq!(hand_cards(&duel, A, 116081), 2);
    assert_eq!(token(&duel, salute[0], TokenKey::LIFE), 1);
}

#[test]
fn navia_shuffles_three_crystal_shrapnel_into_the_deck_after_an_opposing_crystallize() {
    let catalog = pack!();
    let mut duel = table(catalog, [1608, 1301, 1201], FOES);
    aura(&mut duel, B, Element::Cryo);

    effect(&mut duel, catalog, A, &damage("Geo", 1, "OpponentActive"));

    assert_eq!(in_deck(&duel, A, 116081), 3);
}

#[test]
fn undisclosed_distribution_channels_shoots_on_equip_and_draws_two_shrapnel_once_a_round() {
    let catalog = pack!();
    let mut duel = table(catalog, [1608, 1301, 1201], FOES);
    stack_deck(&mut duel, A, &[116081, 116081, 116081, FILLER, FILLER]);

    equip(&mut duel, catalog, 216081, 0);
    let attacked = FOE_HP - hp(&duel, B, 0);
    let drawn = hand_cards(&duel, A, 116081);
    b_passes(&mut duel, catalog);
    attack(&mut duel, catalog, A, SkillTag::Normal);

    assert_eq!((attacked, drawn), (3, 2));
    assert_eq!(hand_cards(&duel, A, 116081), 2);
}

#[test]
fn hunters_vigil_spends_clorindes_bond_of_life_on_electro_and_healing_capped_at_four() {
    let catalog = pack!();
    let mut duel = table(catalog, [1412, 1401, 1301], FOES);
    let clorinde = character(&duel, A, 0);
    let burst = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let bond = in_play(&duel, A, BOND_OF_LIFE);
    let stacks = token(&duel, bond[0], TokenKey::LIFE);
    effect(
        &mut duel,
        catalog,
        A,
        r#"{"type": "CreateCard", "card": 122, "place": {"type": "Status", "on": "Character"},
            "usage": 2, "max_stack": 99}"#,
    );
    let stacked = token(&duel, bond[0], TokenKey::LIFE);

    b_passes(&mut duel, catalog);
    set_hp(&mut duel, clorinde, 3);
    let vigil = skill_loss(&mut duel, catalog, SkillTag::Elemental);

    assert_eq!((burst, stacks, stacked), (3, 4, 6));
    assert_eq!(vigil, 4);
    assert_eq!(duel.character(clorinde).unwrap().hp, 7);
    assert_eq!(in_play(&duel, A, BOND_OF_LIFE), []);
    assert_eq!(in_play(&duel, A, 114121).len(), 1);
}

#[test]
fn night_vigil_makes_normal_attacks_cheaper_and_electro_with_bond_and_turns_heals_into_bond() {
    let catalog = pack!();
    let mut duel = table(catalog, [1412, 1401, 1301], FOES);
    let clorinde = character(&duel, A, 0);
    let vigil = skill_loss(&mut duel, catalog, SkillTag::Elemental);

    b_passes(&mut duel, catalog);
    let cost = skill_cost(&mut duel, catalog, A, SkillTag::Normal);
    let electro = duel
        .character(duel.active(B).unwrap())
        .unwrap()
        .aura
        .elements()
        .contains(&Element::Electro);
    let bond = in_play(&duel, A, BOND_OF_LIFE);
    let gained = token(&duel, bond[0], TokenKey::LIFE);
    set_hp(&mut duel, clorinde, 5);
    effect(
        &mut duel,
        catalog,
        A,
        r#"{"type": "Heal", "amount": 2, "target": "Active"}"#,
    );

    assert_eq!((vigil, cost, electro, gained), (0, 2, true, 2));
    assert_eq!(duel.character(clorinde).unwrap().hp, 5);
    assert_eq!(token(&duel, bond[0], TokenKey::LIFE), 4);
}

#[test]
fn dark_shattering_flame_adds_up_to_three_to_clorindes_next_hit_after_electro_reactions() {
    let catalog = pack!();
    let mut duel = table(catalog, [1412, 1401, 1301], FOES);
    equip(&mut duel, catalog, 214121, 0);
    let vigil = in_play(&duel, A, 114121).len();

    b_passes(&mut duel, catalog);
    for _ in 0..4 {
        aura(&mut duel, B, Element::Cryo);
        loss_by(
            &mut duel,
            catalog,
            1,
            &damage("Electro", 1, "OpponentActive"),
        );
    }

    let hits = [
        skill_loss(&mut duel, catalog, SkillTag::Normal),
        skill_loss(&mut duel, catalog, SkillTag::Normal),
    ];

    assert_eq!(vigil, 1);
    assert_eq!(hits, [4, 1]);
}

#[test]
fn cicins_cold_glare_summons_on_equip_and_deals_two_cryo_once_cryo_cicins_pass_their_limit() {
    let catalog = pack!();
    let mut duel = table(catalog, [2101, 1301, 1201], FOES);
    equip(&mut duel, catalog, 221011, 0);
    let cicins = in_play(&duel, A, 121011);

    b_passes(&mut duel, catalog);
    let hits = [
        skill_loss(&mut duel, catalog, SkillTag::Normal),
        skill_loss(&mut duel, catalog, SkillTag::Normal),
        skill_loss(&mut duel, catalog, SkillTag::Normal),
    ];

    assert_eq!(cicins.len(), 1);
    assert_eq!(hits, [1, 1, 3]);
    assert_eq!(token(&duel, cicins[0], TokenKey::LIFE), 5);
}

/// Dominus Lapidis: Striking Stone, the second of Zhongli's Elemental Skills.
const STRIKING_STONE: u32 = 16033;

#[test]
fn dominus_lapidis_summons_stone_stele_and_striking_stone_adds_a_two_point_jade_shield() {
    let catalog = pack!();
    let mut duel = table(catalog, [1603, 1301, 1201], FOES);
    let zhongli = character(&duel, A, 0);
    let lapidis = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let stele = in_play(&duel, A, 116031);

    b_passes(&mut duel, catalog);
    use_technique(&mut duel, catalog, A, STRIKING_STONE);
    let striking = FOE_HP - hp(&duel, B, 0) - lapidis;
    let shield = in_play(&duel, A, 116032);
    let points = token(&duel, shield[0], TokenKey::LIFE);
    effect(
        &mut duel,
        catalog,
        B,
        &damage("Physical", 3, "OpponentActive"),
    );
    duel.apply(catalog, A, Operation::Pass, T0).unwrap();

    assert_eq!((lapidis, stele.len(), striking, points), (1, 1, 3, 2));
    assert_eq!(duel.character(zhongli).unwrap().hp, 11);
    assert_eq!(FOE_HP - hp(&duel, B, 0), 5);
    assert_eq!(in_play(&duel, A, 116031), stele);
}

#[test]
fn planet_befall_petrifies_its_target_until_the_round_ends() {
    let catalog = pack!();
    let mut duel = table(catalog, [1603, 1301, 1201], FOES);
    let burst = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let petrified = in_play(&duel, B, 116033).len();
    let normal = skill_of(catalog, CardId(1103), SkillTag::Normal);
    let refused = (0..=8).all(|count| {
        let op = Operation::Attack { skill: normal, dice: (0..count).collect() };
        duel.clone().apply(catalog, B, op, T0).is_err()
    });

    next_round(&mut duel, catalog);

    assert_eq!((burst, petrified, refused), (4, 1, true));
    assert_eq!(in_play(&duel, B, 116033), []);
}

#[test]
fn dominance_of_earth_strikes_on_equip_and_adds_one_three_times_a_round_above_six_hp() {
    let catalog = pack!();
    let mut duel = table(catalog, [1603, 1301, 1201], FOES);
    equip(&mut duel, catalog, 216031, 0);
    let striking = FOE_HP - hp(&duel, B, 0);

    b_passes(&mut duel, catalog);
    let hits = [
        skill_loss(&mut duel, catalog, SkillTag::Normal),
        skill_loss(&mut duel, catalog, SkillTag::Normal),
        skill_loss(&mut duel, catalog, SkillTag::Normal),
    ];

    assert_eq!(striking, 4);
    assert_eq!(hits, [3, 3, 2]);
}

const FURINA: [u32; 3] = [1211, 1301, 1201];
const SEATS: u32 = 112113;

/// Sets the HP of A's characters in slot order.
fn set_own_hp(duel: &mut Duel, hps: [u32; 3]) {
    for (slot, hp) in hps.into_iter().enumerate() {
        let guid = character(duel, A, slot);
        set_hp(duel, guid, hp);
    }
}

fn own_hp(duel: &Duel) -> [u32; 3] {
    [hp(duel, A, 0), hp(duel, A, 1), hp(duel, A, 2)]
}

/// A plays Seats Sacred and Secular, new to its hand, on Furina in slot 0.
fn switch_state(duel: &mut Duel, catalog: &CardCatalog) -> Vec<Pack> {
    let furina = character(duel, A, 0);
    let seats = hand(duel, A, SEATS);

    play(duel, catalog, A, seats, &[furina])
}

#[test]
fn furina_starts_with_seats_and_her_normal_attack_makes_one_once_a_round() {
    let catalog = pack!();
    let mut duel = table(catalog, FURINA, FOES);
    let opening = hand_cards(&duel, A, SEATS);

    let held = skill_loss(&mut duel, catalog, SkillTag::Normal);
    let kept = hand_cards(&duel, A, SEATS);
    b_passes(&mut duel, catalog);
    let seats = duel.fields[A.index()].hand.iter().copied();
    let seats: Vec<CardGuid> = seats
        .filter(|card| duel.cards[card].id == CardId(SEATS))
        .collect();
    let furina = character(&duel, A, 0);
    play(&mut duel, catalog, A, seats[0], &[furina]);
    let played = hand_cards(&duel, A, SEATS);
    skill_loss(&mut duel, catalog, SkillTag::Normal);
    let made = hand_cards(&duel, A, SEATS);
    skill_loss(&mut duel, catalog, SkillTag::Normal);

    assert_eq!((opening, held, kept), (1, 2, 1));
    assert_eq!((played, made), (0, 1));
    assert_eq!(hand_cards(&duel, A, SEATS), 1);
}

#[test]
fn seats_sacred_and_secular_switches_furina_and_her_summon_keeping_what_they_hold() {
    let catalog = pack!();
    let mut duel = table(catalog, FURINA, FOES);
    let furina = character(&duel, A, 0);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    let salon = in_play(&duel, A, 112111);
    b_passes(&mut duel, catalog);
    set_hp(&mut duel, furina, 7);

    let packs = switch_state(&mut duel, catalog);
    let changed = packs
        .iter()
        .flat_map(|pack| &pack.msgs)
        .filter(|msg| matches!(msg, Msg::CardHenshin { .. }))
        .count();
    let state = duel.character(furina).unwrap();

    assert_eq!(salon.len(), 1);
    assert_eq!(duel.cards[&furina].id, CardId(1212));
    assert_eq!((state.hp, state.energy), (7, 1));
    assert_eq!(in_play(&duel, A, 112112), salon);
    assert_eq!(token(&duel, salon[0], TokenKey::LIFE), 2);
    assert_eq!(changed, 2);
    switch_state(&mut duel, catalog);
    assert_eq!(duel.cards[&furina].id, CardId(1211));
    assert_eq!(in_play(&duel, A, 112111), salon);
}

#[test]
fn salon_members_deals_hydro_then_pierces_the_least_hurt_for_another_hit_above_five_hp() {
    let catalog = pack!();
    let mut duel = table(catalog, FURINA, FOES);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    set_own_hp(&mut duel, [9, 5, 11]);

    next_round(&mut duel, catalog);
    let salon = in_play(&duel, A, 112111);

    assert_eq!(FOE_HP - hp(&duel, B, 0), 2);
    assert_eq!(own_hp(&duel), [9, 5, 10]);
    assert_eq!(token(&duel, salon[0], TokenKey::LIFE), 1);
}

#[test]
fn singer_of_many_waters_heals_everyone_and_the_most_hurt_again_below_six_hp() {
    let catalog = pack!();
    let mut duel = table(catalog, FURINA, FOES);
    switch_state(&mut duel, catalog);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    set_own_hp(&mut duel, [10, 3, 9]);

    next_round(&mut duel, catalog);
    let singer = in_play(&duel, A, 112112);

    assert_eq!(own_hp(&duel), [11, 5, 10]);
    assert_eq!(token(&duel, singer[0], TokenKey::LIFE), 1);
}

#[test]
fn let_the_people_rejoice_adds_revelry_each_time_the_active_character_is_hit_or_healed() {
    let catalog = pack!();
    let mut duel = table(catalog, FURINA, FOES);
    let burst = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let universal = in_play(&duel, A, 112114).len();

    hit_a(&mut duel, catalog, 1);
    effect(
        &mut duel,
        catalog,
        A,
        r#"{"type": "Heal", "amount": 1, "target": "Active"}"#,
    );
    effect(
        &mut duel,
        catalog,
        A,
        r#"{"type": "Heal", "amount": 1, "target": "Standby"}"#,
    );
    let revelry = in_play(&duel, A, 112115);
    let stacks = token(&duel, revelry[0], TokenKey::LIFE);
    b_passes(&mut duel, catalog);
    let boosted = skill_loss(&mut duel, catalog, SkillTag::Normal);

    assert_eq!((burst, universal), (2, 1));
    assert_eq!((revelry.len(), stacks), (1, 2));
    assert_eq!(boosted, 3);
    assert_eq!(token(&duel, revelry[0], TokenKey::LIFE), 1);
}

#[test]
fn hear_me_uses_salon_solitaire_and_center_of_attention_turns_the_next_normal_attack() {
    let catalog = pack!();
    let mut duel = table(catalog, FURINA, FOES);
    let refused = refused_on(&duel, catalog, 212111, 1);
    equip(&mut duel, catalog, 212111, 0);
    let summoned = in_play(&duel, A, 112111).len();
    let centered = in_play(&duel, A, 112116).len();

    b_passes(&mut duel, catalog);
    set_own_hp(&mut duel, [12, 5, 5]);
    let ousia = skill_loss(&mut duel, catalog, SkillTag::Normal);
    let healed = [hp(&duel, A, 1), hp(&duel, A, 2)];
    let foe = character(&duel, B, 0);
    let foe_aura = duel.character(foe).unwrap().aura.elements().to_vec();
    let spent = in_play(&duel, A, 112116).len();

    switch_state(&mut duel, catalog);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    set_own_hp(&mut duel, [9, 6, 5]);
    let pneuma = skill_loss(&mut duel, catalog, SkillTag::Normal);

    assert!(refused);
    assert_eq!((summoned, centered), (1, 1));
    assert_eq!((ousia, healed, foe_aura), (2, [6, 6], vec![Element::Hydro]));
    assert_eq!(spent, 0);
    assert_eq!(pneuma, 4);
    assert_eq!(own_hp(&duel), [8, 6, 5]);
}

/// Xilonen with Hydro Barbara and Pyro Diluc, so two Geo stacks become Source Samples.
const XILONEN: [u32; 3] = [1611, 1201, 1301];
const XILONEN_BLESSING: u32 = 116111;
const BLADING_GEAR: u32 = 116112;
const GEO_SAMPLE: u32 = 116113;
const HIGH_SPEED_LEAP: u32 = 1161121;

fn usable(duel: &Duel, catalog: &CardCatalog, skill: u32) -> bool {
    duel.cost_revise(catalog, A)
        .usable_skills
        .contains(&SkillId(skill))
}

/// The Nightsoul points of A's first card of id `blessing`, 0 when it has none.
fn nightsoul(duel: &Duel, blessing: u32) -> i32 {
    in_play(duel, A, blessing)
        .first()
        .map_or(0, |card| token(duel, *card, TokenKey::NYX_VALUE))
}

/// A passes after B did, so the round ends.
///
/// The next one opens rich again.
fn a_ends_round(duel: &mut Duel, catalog: &CardCatalog) {
    duel.apply(catalog, A, Operation::Pass, T0).unwrap();
    for who in [A, B] {
        if duel.awaiting().waits_for(who) {
            let reroll = Operation::Reroll { dice: Vec::new() };
            duel.apply(catalog, who, reroll, T0).unwrap();
        }
    }

    give_omni(duel, A, DICE);
    give_omni(duel, B, DICE);
}

#[test]
fn source_sample_starts_three_geo_stacks_and_converts_one_per_teammate_element() {
    let catalog = pack!();
    let duel = table(catalog, XILONEN, FOES);
    let geo = in_play(&duel, A, GEO_SAMPLE);
    let converted = [116114, 116115, 116116, 116117].map(|id| in_play(&duel, A, id).len());

    assert_eq!(geo.len(), 1);
    assert_eq!(token(&duel, geo[0], TokenKey::LIFE), 1);
    assert_eq!(converted, [1, 1, 0, 0]);
}

#[test]
fn yohuals_scratch_enters_nightsouls_blessing_once_and_the_gear_turns_physical_to_geo() {
    let catalog = pack!();
    let mut duel = table(catalog, XILONEN, FOES);

    let scratch = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let entered = nightsoul(&duel, XILONEN_BLESSING);
    let gear = in_play(&duel, A, BLADING_GEAR).len();
    let again = usable(&duel, catalog, 16112);
    let leap = usable(&duel, catalog, HIGH_SPEED_LEAP);
    b_passes(&mut duel, catalog);
    aura(&mut duel, B, Element::Cryo);
    let normal = skill_loss(&mut duel, catalog, SkillTag::Normal);

    assert_eq!((scratch, entered, gear), (0, 1, 1));
    assert!(!again && leap);
    assert!(!usable(&duel, catalog, 1161131));
    assert_eq!(normal, 3);
    assert_eq!(nightsoul(&duel, XILONEN_BLESSING), 2);
}

#[test]
fn high_speed_leap_draws_three_and_its_last_point_ends_the_gear_and_the_blessing() {
    let catalog = pack!();
    let mut duel = table(catalog, XILONEN, FOES);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    b_passes(&mut duel, catalog);
    let before = hand_size(&duel, A);

    use_technique(&mut duel, catalog, A, HIGH_SPEED_LEAP);

    assert_eq!(hand_size(&duel, A), before + 3);
    assert!(in_play(&duel, A, BLADING_GEAR).is_empty());
    assert!(in_play(&duel, A, XILONEN_BLESSING).is_empty());
}

#[test]
fn ocelotlicue_point_draws_per_geo_stack_and_heals_per_other_source_sample() {
    let catalog = pack!();
    let mut duel = table(catalog, XILONEN, FOES);
    set_own_hp(&mut duel, [12, 4, 9]);
    let before = hand_size(&duel, A);

    let burst = skill_loss(&mut duel, catalog, SkillTag::Burst);

    assert_eq!(burst, 2);
    assert_eq!(hand_size(&duel, A), before + 2);
    assert_eq!(own_hp(&duel), [12, 7, 9]);
}

#[test]
fn source_samples_put_take_extra_dmg_on_the_opponent_at_two_points_then_spend_them() {
    let catalog = pack!();
    let mut duel = table(catalog, XILONEN, FOES);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    b_passes(&mut duel, catalog);
    attack(&mut duel, catalog, A, SkillTag::Normal);

    a_ends_round(&mut duel, catalog);
    let extra = [216113, 216114, 216115, 216116, 216117].map(|id| in_play(&duel, B, id).len());
    let geo = loss(&mut duel, catalog, A, &damage("Geo", 1, "OpponentActive"));
    let pyro = loss(&mut duel, catalog, A, &damage("Pyro", 1, "OpponentActive"));

    assert_eq!(extra, [1, 1, 1, 0, 0]);
    assert!(in_play(&duel, A, BLADING_GEAR).is_empty());
    assert!(in_play(&duel, A, XILONEN_BLESSING).is_empty());
    assert_eq!((geo, pyro), (2, 2));
}

#[test]
fn tour_of_tepeilhuitl_uses_yohuals_scratch_and_regains_a_point_switching_to_the_blessed() {
    let catalog = pack!();
    let mut duel = table(catalog, XILONEN, FOES);
    let fresh = refused_on(&duel, catalog, 216111, 0);

    equip(&mut duel, catalog, 216111, 0);
    let entered = nightsoul(&duel, XILONEN_BLESSING);
    let refused = refused_on(&duel, catalog, 216111, 0);
    b_passes(&mut duel, catalog);
    switch_to(&mut duel, catalog, 1);
    let away = nightsoul(&duel, XILONEN_BLESSING);
    switch_to(&mut duel, catalog, 0);

    assert_eq!((entered, away), (1, 1));
    assert!(!fresh && refused);
    assert_eq!(nightsoul(&duel, XILONEN_BLESSING), 2);
}

const CITLALI: [u32; 3] = [1114, 1301, 1201];
const CITLALI_BLESSING: u32 = 111141;
const OPAL_SHIELD: u32 = 111142;
const ITZPAPA: u32 = 111143;

#[test]
fn dawnfrost_darkstar_enters_the_blessing_once_with_an_opal_shield_and_itzpapa() {
    let catalog = pack!();
    let mut duel = table(catalog, CITLALI, FOES);

    let darkstar = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let opal = in_play(&duel, A, OPAL_SHIELD);

    assert_eq!(darkstar, 1);
    assert_eq!(nightsoul(&duel, CITLALI_BLESSING), 1);
    assert_eq!(opal.len(), 1);
    assert_eq!(token(&duel, opal[0], TokenKey::LIFE), 1);
    assert_eq!(in_play(&duel, A, ITZPAPA).len(), 1);
    assert!(!usable(&duel, catalog, 11142));
}

#[test]
fn itzpapa_trades_a_point_for_an_opal_shield_when_hit_and_hits_cryo_on_reaching_two() {
    let catalog = pack!();
    let mut duel = table(catalog, CITLALI, FOES);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    let hit = damage("Physical", 2, "OpponentActive");

    effect(&mut duel, catalog, B, &hit);
    let spent = nightsoul(&duel, CITLALI_BLESSING);
    let opal = in_play(&duel, A, OPAL_SHIELD);
    b_passes(&mut duel, catalog);
    let burst = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let standby = [FOE_HP - hp(&duel, B, 1), FOE_HP - hp(&duel, B, 2)];

    assert_eq!((spent, opal.len()), (0, 1));
    assert_eq!(token(&duel, opal[0], TokenKey::LIFE), 1);
    assert_eq!((burst, standby), (3, [1, 1]));
    assert_eq!(nightsoul(&duel, CITLALI_BLESSING), 2);
}

#[test]
fn songs_of_profound_mystery_gains_a_point_on_a_reaction_once_a_round() {
    let catalog = pack!();
    let mut duel = table(catalog, CITLALI, FOES);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    let hit = damage("Physical", 2, "OpponentActive");

    aura(&mut duel, B, Element::Pyro);
    effect(&mut duel, catalog, A, &damage("Hydro", 1, "OpponentActive"));
    let gained = nightsoul(&duel, CITLALI_BLESSING);
    effect(&mut duel, catalog, B, &hit);
    aura(&mut duel, B, Element::Pyro);
    effect(&mut duel, catalog, A, &damage("Hydro", 1, "OpponentActive"));

    assert_eq!(gained, 2);
    assert_eq!(nightsoul(&duel, CITLALI_BLESSING), 1);
}

#[test]
fn mamaloacos_frigid_rain_adds_to_two_hydro_or_pyro_hits_and_a_point_after_a_melt() {
    let catalog = pack!();
    let mut duel = table(catalog, CITLALI, FOES);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    b_passes(&mut duel, catalog);
    equip(&mut duel, catalog, 211141, 0);
    let foe = character(&duel, B, 0);
    set_hp(&mut duel, foe, FOE_HP);

    aura(&mut duel, B, Element::Pyro);
    effect(&mut duel, catalog, A, &damage("Cryo", 1, "OpponentActive"));
    let points = nightsoul(&duel, CITLALI_BLESSING);
    duel.character_mut(foe).unwrap().aura.clear();
    let hits = [(); 3].map(|()| loss(&mut duel, catalog, A, &damage("Hydro", 1, "OpponentActive")));

    assert_eq!(points, 2);
    assert_eq!(hits, [2, 2, 1]);
}

const KACHINA: [u32; 3] = [1610, 1301, 1201];
const KACHINA_BLESSING: u32 = 116104;
const TURBO_TWIRLY: u32 = 116102;
const LET_IT_RIP: u32 = 116103;
const TWIRLY_BAM_BAM: u32 = 1161021;

#[test]
fn go_go_turbo_twirly_attaches_the_twirly_and_two_points_once() {
    let catalog = pack!();
    let mut duel = table(catalog, KACHINA, FOES);

    attack(&mut duel, catalog, A, SkillTag::Elemental);

    assert_eq!(nightsoul(&duel, KACHINA_BLESSING), 2);
    assert_eq!(in_play(&duel, A, TURBO_TWIRLY).len(), 1);
    assert!(!usable(&duel, catalog, 16102));
    assert!(usable(&duel, catalog, TWIRLY_BAM_BAM));
}

#[test]
fn twirly_twirly_bam_bam_hits_and_pierces_the_next_one_harder_on_the_drill_field() {
    let catalog = pack!();
    let mut duel = table(catalog, KACHINA, FOES);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    b_passes(&mut duel, catalog);

    use_technique(&mut duel, catalog, A, TWIRLY_BAM_BAM);
    let first = [FOE_HP - hp(&duel, B, 0), FOE_HP - hp(&duel, B, 1)];
    let point = nightsoul(&duel, KACHINA_BLESSING);
    let burst = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let field = in_play(&duel, A, 116101);
    use_technique(&mut duel, catalog, A, TWIRLY_BAM_BAM);

    assert_eq!((first, point, burst), ([2, 1], 1, 3));
    assert_eq!(FOE_HP - hp(&duel, B, 0), 2 + 3 + 3);
    assert_eq!(FOE_HP - hp(&duel, B, 1), 1 + 2);
    assert_eq!(token(&duel, field[0], TokenKey::LIFE), 2);
    assert!(in_play(&duel, A, TURBO_TWIRLY).is_empty());
    assert!(in_play(&duel, A, KACHINA_BLESSING).is_empty());
}

#[test]
fn turbo_twirly_summons_let_it_rip_switched_out_which_hits_and_pierces_at_the_end_phase() {
    let catalog = pack!();
    let mut duel = table(catalog, KACHINA, FOES);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    b_passes(&mut duel, catalog);

    switch_to(&mut duel, catalog, 1);
    let rip = in_play(&duel, A, LET_IT_RIP).len();
    let point = nightsoul(&duel, KACHINA_BLESSING);
    a_ends_round(&mut duel, catalog);

    assert_eq!((rip, point), (1, 1));
    assert_eq!([FOE_HP - hp(&duel, B, 0), FOE_HP - hp(&duel, B, 1)], [1, 1]);
    assert!(in_play(&duel, A, LET_IT_RIP).is_empty());
}

#[test]
fn heart_of_unity_draws_once_a_round_when_the_twirly_or_let_it_rip_triggers() {
    let catalog = pack!();
    let mut duel = table(catalog, KACHINA, FOES);
    equip(&mut duel, catalog, 216101, 0);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    b_passes(&mut duel, catalog);

    let before = hand_size(&duel, A);
    switch_to(&mut duel, catalog, 1);
    let switched = hand_size(&duel, A) - before;
    switch_to(&mut duel, catalog, 0);
    let before = hand_size(&duel, A);
    use_technique(&mut duel, catalog, A, TWIRLY_BAM_BAM);

    assert_eq!(switched, 1);
    assert_eq!(hand_size(&duel, A), before);
}

const MAVUIKA: [u32; 3] = [1315, 1201, 1301];
const MAVUIKA_BLESSING: u32 = 113151;
const CRUCIBLE: u32 = 113152;
const RING: u32 = 113153;
const SOARING_ASCENT: u32 = 113154;
const BLAZING_TRAIL: u32 = 113155;
const FULL_THROTTLE: u32 = 113156;
const FLAMESTRIDERS: [u32; 3] = [SOARING_ASCENT, BLAZING_TRAIL, FULL_THROTTLE];
const GUOBA: u32 = 113021;
/// Rule 1's Roll Phase dice.
const ROLLED_DICE: usize = 8;

fn fighting_spirit(duel: &Duel) -> i32 {
    token(duel, character(duel, A, 0), TokenKey::SPECIAL_ENERGY)
}

fn set_fighting_spirit(duel: &mut Duel, value: i32) {
    let mavuika = character(duel, A, 0);
    let tokens = &mut duel.cards.get_mut(&mavuika).unwrap().tokens;
    tokens.insert(TokenKey::SPECIAL_ENERGY, value);
}

fn set_nightsoul(duel: &mut Duel, value: i32) {
    let blessing = in_play(duel, A, MAVUIKA_BLESSING)[0];
    let tokens = &mut duel.cards.get_mut(&blessing).unwrap().tokens;
    tokens.insert(TokenKey::NYX_VALUE, value);
}

/// The ids a waiting Discover offers, sorted.
fn offered(duel: &Duel) -> Vec<u32> {
    let Awaiting::Discover { offered, .. } = duel.awaiting() else {
        panic!("no Discover waits: {:?}", duel.awaiting());
    };

    let mut ids: Vec<u32> = offered.iter().map(|card| duel.cards[card].id.0).collect();
    ids.sort_unstable();

    ids
}

/// Mavuika's Elemental Skill, its Discover picked, then B passes.
fn named_moment(duel: &mut Duel, catalog: &CardCatalog) {
    attack(duel, catalog, A, SkillTag::Elemental);
    pick(duel, catalog, A);
    b_passes(duel, catalog);
}

#[test]
fn the_named_moment_enters_the_blessing_at_two_offers_the_flamestriders_and_attaches_the_ring() {
    let catalog = pack!();
    let mut duel = table(catalog, MAVUIKA, FOES);
    let before = hand_size(&duel, A);

    let loss = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let offer = offered(&duel);
    pick(&mut duel, catalog, A);

    assert_eq!((loss, offer), (0, FLAMESTRIDERS.to_vec()));
    assert_eq!(nightsoul(&duel, MAVUIKA_BLESSING), 2);
    assert_eq!(in_play(&duel, A, RING).len(), 1);
    assert_eq!(hand_size(&duel, A), before + 1);
}

#[test]
fn fighting_spirit_fills_to_six_on_the_sides_normal_attacks_and_spent_nightsoul_points() {
    let catalog = pack!();
    let mut duel = table(catalog, MAVUIKA, FOES);
    let mavuika = character(&duel, A, 0);
    let gauge = token(&duel, mavuika, TokenKey::MAX_SPECIAL_ENERGY);

    attack(&mut duel, catalog, A, SkillTag::Normal);
    b_passes(&mut duel, catalog);
    switch_to(&mut duel, catalog, 1);
    attack(&mut duel, catalog, A, SkillTag::Normal);
    spend_nightsoul(&mut duel, catalog, A);
    let gained = fighting_spirit(&duel);
    set_fighting_spirit(&mut duel, 6);
    attack(&mut duel, catalog, A, SkillTag::Normal);

    assert_eq!((gauge, gained), (6, 3));
    assert_eq!(fighting_spirit(&duel), 6);
    assert_eq!(duel.character(mavuika).unwrap().energy, 0);
}

#[test]
fn hour_of_burning_skies_needs_three_spirit_and_deals_all_of_it_with_the_crucible_at_six() {
    let catalog = pack!();
    let mut duel = table(catalog, MAVUIKA, FOES);
    let mavuika = character(&duel, A, 0);
    set_fighting_spirit(&mut duel, 2);
    let short = duel.may_use(catalog, mavuika, SkillId(13153));
    let listed = usable(&duel, catalog, 13153);
    set_fighting_spirit(&mut duel, 6);

    let burst = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let spirit = fighting_spirit(&duel);
    b_passes(&mut duel, catalog);
    let normal = skill_loss(&mut duel, catalog, SkillTag::Normal);
    let crucible = in_play(&duel, A, CRUCIBLE);

    assert_eq!((short, listed), (false, true));
    assert_eq!((burst, spirit, normal), (6, 0, 3));
    assert_eq!(nightsoul(&duel, MAVUIKA_BLESSING), 1);
    assert_eq!(in_play(&duel, A, RING).len(), 1);
    assert_eq!(token(&duel, crucible[0], TokenKey::LIFE), 1);
}

#[test]
fn hour_of_burning_skies_below_six_spirit_attaches_no_crucible() {
    let catalog = pack!();
    let mut duel = table(catalog, MAVUIKA, FOES);
    set_fighting_spirit(&mut duel, 4);

    let burst = skill_loss(&mut duel, catalog, SkillTag::Burst);

    assert_eq!(burst, 4);
    assert!(in_play(&duel, A, CRUCIBLE).is_empty());
}

#[test]
fn the_ring_hits_after_another_characters_normal_attack_and_leaves_with_the_blessing() {
    let catalog = pack!();
    let mut duel = table(catalog, MAVUIKA, FOES);
    named_moment(&mut duel, catalog);
    switch_to(&mut duel, catalog, 1);

    let first = hp(&duel, B, 0);
    attack(&mut duel, catalog, A, SkillTag::Normal);
    let barbara = first - hp(&duel, B, 0);
    let point = nightsoul(&duel, MAVUIKA_BLESSING);
    let spirit = fighting_spirit(&duel);
    attack(&mut duel, catalog, A, SkillTag::Normal);

    assert_eq!((point, spirit), (1, 2));
    assert_eq!(first - hp(&duel, B, 0), 2 * barbara);
    assert!(in_play(&duel, A, MAVUIKA_BLESSING).is_empty());
    assert!(in_play(&duel, A, RING).is_empty());
}

#[test]
fn soaring_ascent_deals_four_pyro_for_a_point_and_one_when_discarded() {
    let catalog = pack!();
    let mut duel = table(catalog, MAVUIKA, FOES);
    named_moment(&mut duel, catalog);
    let card = equip(&mut duel, catalog, SOARING_ASCENT, 0);

    let target = duel.active(B).unwrap();
    let before = duel.character(target).unwrap().hp;
    use_technique(&mut duel, catalog, A, 1131541);
    let technique = before - duel.character(target).unwrap().hp;
    hand(&mut duel, A, SOARING_ASCENT);
    let discard = r#"{"type": "DiscardCard", "card": 113154}"#;
    let discarded = loss(&mut duel, catalog, A, discard);

    assert_eq!((technique, discarded), (4, 1));
    assert_eq!(nightsoul(&duel, MAVUIKA_BLESSING), 1);
    assert_eq!(token(&duel, card, TokenKey::LIFE), 1);
}

#[test]
fn blazing_trail_runs_a_summons_end_phase_and_its_technique_switches_with_two_omni() {
    let catalog = pack!();
    let mut duel = table(catalog, MAVUIKA, FOES);
    let guoba = create(
        &mut duel,
        catalog,
        A,
        GUOBA,
        Place::Summon { side: Side::Own },
    );

    equip(&mut duel, catalog, BLAZING_TRAIL, 0);
    let guoba_hit = FOE_HP - hp(&duel, B, 0);
    duel.fields[A.index()].dice = Dice::new(vec![DieFace::Of(Element::Cryo); 4]);
    use_technique(&mut duel, catalog, A, 1131551);
    let faces = duel.field(A).dice.faces();
    let omni = faces.iter().filter(|face| **face == DieFace::Omni).count();

    assert_eq!((guoba_hit, token(&duel, guoba, TokenKey::LIFE)), (2, 1));
    assert_eq!(duel.active(A), Some(character(&duel, A, 1)));
    assert_eq!((omni, faces.len()), (2, 4));
    assert_eq!(duel.awaiting(), &Awaiting::Action { who: A });
}

#[test]
fn full_throttle_prepares_two_omni_for_the_next_round_and_draws_four_used_up() {
    let catalog = pack!();
    let mut duel = table(catalog, MAVUIKA, FOES);
    named_moment(&mut duel, catalog);
    equip(&mut duel, catalog, FULL_THROTTLE, 0);

    use_technique(&mut duel, catalog, A, 1131561);
    let point = nightsoul(&duel, MAVUIKA_BLESSING);
    let prepared = in_play(&duel, A, 113158).len();
    let before = hand_size(&duel, A);
    use_technique(&mut duel, catalog, A, 1131561);
    let drawn = hand_size(&duel, A) - before;
    duel.apply(catalog, A, Operation::Pass, T0).unwrap();
    for who in [A, B] {
        if duel.awaiting().waits_for(who) {
            let reroll = Operation::Reroll { dice: Vec::new() };
            duel.apply(catalog, who, reroll, T0).unwrap();
        }
    }

    assert_eq!((point, prepared, drawn), (1, 1, 4));
    assert!(in_play(&duel, A, FULL_THROTTLE).is_empty());
    assert!(in_play(&duel, A, 113158).is_empty());
    assert_eq!(dice(&duel, A), ROLLED_DICE + 2);
}

#[test]
fn humanitys_name_unfettered_offers_a_flamestrider_and_regains_a_point_once_a_round() {
    let catalog = pack!();
    let mut duel = table(catalog, MAVUIKA, FOES);
    named_moment(&mut duel, catalog);
    let mavuika = character(&duel, A, 0);

    let talent = hand(&mut duel, A, 213151);
    play(&mut duel, catalog, A, talent, &[mavuika]);
    let offer = offered(&duel);
    pick(&mut duel, catalog, A);
    set_nightsoul(&mut duel, 1);
    equip(&mut duel, catalog, SOARING_ASCENT, 0);
    let first = nightsoul(&duel, MAVUIKA_BLESSING);
    set_nightsoul(&mut duel, 1);
    equip(&mut duel, catalog, BLAZING_TRAIL, 0);

    assert_eq!((offer, first), (FLAMESTRIDERS.to_vec(), 2));
    assert_eq!(nightsoul(&duel, MAVUIKA_BLESSING), 1);
}

/// Day of Resistance's status: being hit, -1, four usages.
const DAY_OF_RESISTANCE: u32 = 300004;
/// Illusory Bubble: Mona's combat status, the next hit times 2.
const ILLUSORY_BUBBLE: u32 = 112032;
/// Full Plate: Noelle's combat status, a 2 point shield and Physical hits halved.
const FULL_PLATE: u32 = 116021;
/// A status adding 1 to its character's hits, two usages.
const PLUS_ONE: u32 = 303318;
const OWN_COMBAT: Place = Place::CombatStatus { side: Side::Own };
const ON_ACTIVE: Place = Place::Status { on: Target::Active };

#[test]
fn illusory_bubble_doubles_the_flat_sum_then_full_plate_halves_and_shields_it() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    create(&mut duel, catalog, A, PLUS_ONE, ON_ACTIVE);
    create(&mut duel, catalog, A, ILLUSORY_BUBBLE, OWN_COMBAT);
    create(&mut duel, catalog, B, DAY_OF_RESISTANCE, ON_ACTIVE);
    let plate = create(&mut duel, catalog, B, FULL_PLATE, OWN_COMBAT);
    let shield = u32::try_from(token(&duel, plate, TokenKey::LIFE)).unwrap();

    let lost = loss(
        &mut duel,
        catalog,
        A,
        &damage("Physical", 2, "OpponentActive"),
    );

    let doubled: u32 = (2 + 1 - 1) * 2;
    let halved = doubled / 2;
    assert_eq!(lost, halved.saturating_sub(shield));
    let absorbed = (doubled - halved) + shield.min(halved);
    assert_eq!(duel.stats[B.index()].shield_absorbed, absorbed);
}

#[test]
fn melt_joins_the_flat_sum_before_illusory_bubble_doubles_it() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    aura(&mut duel, B, Element::Cryo);
    create(&mut duel, catalog, A, ILLUSORY_BUBBLE, OWN_COMBAT);
    create(&mut duel, catalog, B, DAY_OF_RESISTANCE, ON_ACTIVE);

    let lost = loss(&mut duel, catalog, A, &damage("Pyro", 1, "OpponentActive"));

    assert_eq!(lost, (1 + 2 - 1) * 2);
}

const ICE_LOTUS: u32 = 111012;
const RAIN_SWORD: u32 = 112021;
/// The Rain Sword Xingqiu makes with his talent: at least 2, three usages.
const TALENTED_RAIN_SWORD: u32 = 112023;
const THE_SCENT_REMAINED: u32 = 212021;
const JADE_SCREEN: u32 = 116011;
const REFLECTION: u32 = 112031;
const BARON_BUNNY: u32 = 113041;
const USHI: u32 = 116051;
const OCEANIC_MIMIC_FROG: u32 = 122013;
const THUNDERBEASTS_TARGE: u32 = 114053;
const STONEHIDE: u32 = 126011;
const CRAGGY_GREATSHIELD: u32 = 136011;
const OWN_SUMMON: Place = Place::Summon { side: Side::Own };

/// HP A's active character loses to `amount` Physical from B's.
fn hit_on_a(duel: &mut Duel, catalog: &CardCatalog, amount: u32) -> u32 {
    loss(
        duel,
        catalog,
        B,
        &damage("Physical", amount, "OpponentActive"),
    )
}

/// `hit_on_a` doubled by an Illusory Bubble of B's.
fn doubled_hit_on_a(duel: &mut Duel, catalog: &CardCatalog, amount: u32) -> u32 {
    create(duel, catalog, B, ILLUSORY_BUBBLE, OWN_COMBAT);

    hit_on_a(duel, catalog, amount)
}

/// `key` of A's first card of id `id` in play, 0 once none is.
fn a_token(duel: &Duel, id: u32, key: TokenKey) -> i32 {
    in_play(duel, A, id)
        .first()
        .map_or(0, |card| token(duel, *card, key))
}

#[test]
fn ice_lotus_takes_one_from_a_hit_illusory_bubble_doubled() {
    let catalog = pack!();
    let mut duel = table(catalog, [1101, 1201, 1301], FOES);
    attack(&mut duel, catalog, A, SkillTag::Elemental);

    let lost = doubled_hit_on_a(&mut duel, catalog, 2);

    assert_eq!(lost, 2 * 2 - 1);
    assert_eq!(a_token(&duel, ICE_LOTUS, TokenKey::LIFE), 1);
}

#[test]
fn rain_sword_takes_one_only_from_a_hit_left_at_three_or_more() {
    let catalog = pack!();
    let mut duel = table(catalog, [1202, 1201, 1301], FOES);
    attack(&mut duel, catalog, A, SkillTag::Elemental);

    let small = hit_on_a(&mut duel, catalog, 2);
    let doubled = doubled_hit_on_a(&mut duel, catalog, 2);

    assert_eq!((small, doubled), (2, 2 * 2 - 1));
    assert_eq!(a_token(&duel, RAIN_SWORD, TokenKey::LIFE), 1);
}

#[test]
fn xingqiu_with_his_talent_trades_rain_sword_for_the_one_taking_one_from_hits_of_two() {
    let catalog = pack!();
    let mut duel = table(catalog, [1202, 1201, 1301], FOES);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    b_passes(&mut duel, catalog);
    equip(&mut duel, catalog, THE_SCENT_REMAINED, 0);

    let lost = hit_on_a(&mut duel, catalog, 2);

    assert!(in_play(&duel, A, RAIN_SWORD).is_empty());
    assert_eq!(lost, 1);
    assert_eq!(a_token(&duel, TALENTED_RAIN_SWORD, TokenKey::LIFE), 2);
}

#[test]
fn jade_screen_takes_one_only_from_a_hit_left_at_two_or_more() {
    let catalog = pack!();
    let mut duel = table(catalog, [1601, 1201, 1301], FOES);
    attack(&mut duel, catalog, A, SkillTag::Elemental);

    let small = hit_on_a(&mut duel, catalog, 1);
    let doubled = doubled_hit_on_a(&mut duel, catalog, 1);

    assert_eq!((small, doubled), (1, 1));
    assert_eq!(a_token(&duel, JADE_SCREEN, TokenKey::LIFE), 1);
}

#[test]
fn reflection_takes_one_from_a_doubled_hit_and_stays_once_spent() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    let reflection = create(&mut duel, catalog, A, REFLECTION, OWN_SUMMON);

    let doubled = doubled_hit_on_a(&mut duel, catalog, 2);
    let after = hit_on_a(&mut duel, catalog, 2);

    assert_eq!((doubled, after), (2 * 2 - 1, 2));
    assert_eq!(token(&duel, reflection, TokenKey::SHIELD), 0);
    assert_eq!(duel.cards[&reflection].zone, Zone::Summon);
}

#[test]
fn baron_bunny_takes_two_from_a_doubled_hit_and_stays_once_spent() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    let bunny = create(&mut duel, catalog, A, BARON_BUNNY, OWN_SUMMON);

    let lost = doubled_hit_on_a(&mut duel, catalog, 2);

    assert_eq!(lost, 2 * 2 - 2);
    assert_eq!(token(&duel, bunny, TokenKey::SHIELD), 0);
    assert_eq!(duel.cards[&bunny].zone, Zone::Summon);
}

#[test]
fn ushi_takes_one_from_a_hit_once() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    let ushi = create(&mut duel, catalog, A, USHI, OWN_SUMMON);

    let lost = hit_on_a(&mut duel, catalog, 3);

    assert_eq!(lost, 2);
    assert_eq!(token(&duel, ushi, TokenKey::SHIELD), 0);
}

#[test]
fn oceanic_mimic_frog_spends_nothing_on_a_hit_already_at_zero() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    create(&mut duel, catalog, A, DAY_OF_RESISTANCE, ON_ACTIVE);
    let frog = create(&mut duel, catalog, A, OCEANIC_MIMIC_FROG, OWN_SUMMON);

    let zero = hit_on_a(&mut duel, catalog, 1);
    let kept = token(&duel, frog, TokenKey::SHIELD);
    let lessened = hit_on_a(&mut duel, catalog, 2);

    assert_eq!((zero, kept), (0, 1));
    assert_eq!(lessened, 0);
    assert_eq!(token(&duel, frog, TokenKey::SHIELD), 0);
}

#[test]
fn thunderbeasts_targe_takes_one_from_a_hit_left_at_three_or_more_and_keeps_its_rounds() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    let targe = create(&mut duel, catalog, A, THUNDERBEASTS_TARGE, OWN_COMBAT);

    let small = hit_on_a(&mut duel, catalog, 2);
    let doubled = doubled_hit_on_a(&mut duel, catalog, 2);

    assert_eq!((small, doubled), (2, 2 * 2 - 1));
    assert_eq!(token(&duel, targe, TokenKey::ROUND_COUNT), 2);
    assert_eq!(token(&duel, targe, TokenKey::LIFE), 1);
}

#[test]
fn stonehide_spends_nothing_on_a_hit_already_at_zero() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    create(&mut duel, catalog, A, DAY_OF_RESISTANCE, ON_ACTIVE);
    let stonehide = create(&mut duel, catalog, A, STONEHIDE, ON_ACTIVE);

    let zero = hit_on_a(&mut duel, catalog, 1);
    let kept = token(&duel, stonehide, TokenKey::LIFE);
    let lessened = hit_on_a(&mut duel, catalog, 3);

    assert_eq!((zero, kept), (0, 3));
    assert_eq!(lessened, 3 - 1 - 1);
    assert_eq!(token(&duel, stonehide, TokenKey::LIFE), 2);
}

/// HP A's active character loses to `amount` Geo from B's.
fn geo_hit_on_a(duel: &mut Duel, catalog: &CardCatalog, amount: u32) -> u32 {
    loss(duel, catalog, B, &damage("Geo", amount, "OpponentActive"))
}

#[test]
fn stonehide_spends_one_more_usage_only_on_a_geo_hit_it_decreased() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    create(&mut duel, catalog, A, DAY_OF_RESISTANCE, ON_ACTIVE);
    let stonehide = create(&mut duel, catalog, A, STONEHIDE, ON_ACTIVE);

    let zero = geo_hit_on_a(&mut duel, catalog, 1);
    let kept = token(&duel, stonehide, TokenKey::LIFE);
    let lessened = geo_hit_on_a(&mut duel, catalog, 3);

    assert_eq!((zero, kept), (0, 3));
    assert_eq!(lessened, 3 - 1 - 1);
    assert_eq!(token(&duel, stonehide, TokenKey::LIFE), 3 - 2);
}

#[test]
fn craggy_greatshield_spends_one_more_usage_only_on_a_geo_hit_it_decreased() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    create(&mut duel, catalog, A, DAY_OF_RESISTANCE, ON_ACTIVE);
    let craggy = create(&mut duel, catalog, A, CRAGGY_GREATSHIELD, ON_ACTIVE);

    let zero = geo_hit_on_a(&mut duel, catalog, 1);
    let kept = token(&duel, craggy, TokenKey::LIFE);
    let lessened = geo_hit_on_a(&mut duel, catalog, 4);

    assert_eq!((zero, kept), (0, 3));
    assert_eq!(lessened, 4 - 1 - 2);
    assert_eq!(token(&duel, craggy, TokenKey::LIFE), 3 - 2);
}

#[test]
fn craggy_greatshield_takes_two_from_a_doubled_hit_for_one_usage() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    let craggy = create(&mut duel, catalog, A, CRAGGY_GREATSHIELD, ON_ACTIVE);

    let lost = doubled_hit_on_a(&mut duel, catalog, 2);

    assert_eq!(lost, 2 * 2 - 2);
    assert_eq!(token(&duel, craggy, TokenKey::LIFE), 2);
}

#[test]
fn full_plate_from_noelle_starts_with_two_points_and_shields_after_the_halving() {
    let catalog = pack!();
    let mut duel = table(catalog, [1602, 1201, 1301], FOES);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    let points = a_token(&duel, FULL_PLATE, TokenKey::LIFE);

    let lost = hit_on_a(&mut duel, catalog, 5);

    assert_eq!(points, 2);
    assert_eq!(lost, 5_u32.div_ceil(2) - 2);
    assert!(in_play(&duel, A, FULL_PLATE).is_empty());
}

/// Tidecaller: Surf Embrace: Beidou's 2 point shield while she prepares Wavestrider.
const TIDECALLER: u32 = 114051;

#[test]
fn tidecaller_keeps_preparing_once_its_shield_counted_in_usages_is_spent() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    let tidecaller = create(&mut duel, catalog, A, TIDECALLER, ON_ACTIVE);
    let points = token(&duel, tidecaller, TokenKey::LIFE);

    let lost = hit_on_a(&mut duel, catalog, 3);

    assert_eq!((points, lost), (2, 3 - 2));
    assert_eq!(token(&duel, tidecaller, TokenKey::LIFE), 0);
    assert_eq!(duel.cards[&tidecaller].zone, Zone::Modify);
}

/// Illuga with Hydro Barbara and Pyro Diluc.
const ILLUGA: [u32; 3] = [1612, 1201, 1301];
const AEDON: u32 = 116121;
const NIGHTINGALES_SONG: u32 = 116122;
const ELK_WITH_FANGED_ANTLERS: u32 = 216121;

/// A's first hand card of id `id` holding `mark`.
fn marked_in_hand(duel: &Duel, id: u32, mark: CardMark) -> Option<CardGuid> {
    let hand = &duel.fields[A.index()].hand;

    hand.iter().copied().find(|card| {
        duel.cards[card].id == CardId(id) && duel.cards[card].marks.contains_key(&mark)
    })
}

#[test]
fn dawnbearing_songbird_makes_an_aedon_and_the_first_new_hand_card_a_round_costs_one_less() {
    let catalog = pack!();
    let mut duel = table(catalog, ILLUGA, FOES);

    let songbird = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    b_passes(&mut duel, catalog);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    let aedons = hand_cards(&duel, A, AEDON);
    let reduced = marks(&duel, A, CardMark::CostReduction).0;
    let aedon = marked_in_hand(&duel, AEDON, CardMark::CostReduction).unwrap();
    let foe = character(&duel, B, 1);
    let before = (dice(&duel, A), hp(&duel, B, 1));
    play(&mut duel, catalog, A, aedon, &[foe]);

    assert_eq!((songbird, aedons, reduced), (3, 2, 1));
    assert_eq!(before.0 - dice(&duel, A), 1);
    assert_eq!(before.1 - hp(&duel, B, 1), 1);
}

#[test]
fn shadowless_reflection_leaves_three_songs_that_add_one_to_geo_hits_and_grow_per_summon() {
    let catalog = pack!();
    let mut duel = table(catalog, ILLUGA, FOES);

    let burst = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let song = in_play(&duel, A, NIGHTINGALES_SONG);
    let started = token(&duel, song[0], TokenKey::LIFE);
    let geo = loss(&mut duel, catalog, A, &damage("Geo", 1, "OpponentActive"));
    let physical = loss(
        &mut duel,
        catalog,
        A,
        &damage("Physical", 1, "OpponentActive"),
    );
    let spent = token(&duel, song[0], TokenKey::LIFE);
    create(
        &mut duel,
        catalog,
        A,
        115,
        Place::Summon { side: Side::Own },
    );

    assert_eq!((burst, started), (3, 3));
    assert_eq!((geo, physical, spent), (2, 1, 2));
    assert_eq!(token(&duel, song[0], TokenKey::LIFE), 3);
}

#[test]
fn elk_with_fanged_antlers_adds_a_song_and_makes_an_aedon_for_every_two_songs_spent() {
    let catalog = pack!();
    let mut duel = table(catalog, ILLUGA, FOES);
    let elsewhere = refused_on(&duel, catalog, ELK_WITH_FANGED_ANTLERS, 1);

    equip(&mut duel, catalog, ELK_WITH_FANGED_ANTLERS, 0);
    let stacks = token(
        &duel,
        in_play(&duel, A, NIGHTINGALES_SONG)[0],
        TokenKey::LIFE,
    );
    let burst = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let after_one = hand_cards(&duel, A, AEDON);
    let geo = loss(&mut duel, catalog, A, &damage("Geo", 1, "OpponentActive"));

    assert!(elsewhere);
    assert_eq!((stacks, burst, after_one), (1, 4, 0));
    assert_eq!(geo, 2);
    assert_eq!(hand_cards(&duel, A, AEDON), 1);
}

/// Lan Yan with Hydro Barbara and Pyro Diluc.
const LAN_YAN: [u32; 3] = [1512, 1201, 1301];
const SWALLOW_WISP_SHIELD: u32 = 115121;
const EFFICIENT_SWITCH: u32 = 169;
const DANCE_VESTMENTS: u32 = 215121;

fn swallow_wisp(duel: &Duel) -> i32 {
    in_play(duel, A, SWALLOW_WISP_SHIELD)
        .first()
        .map_or(0, |card| token(duel, *card, TokenKey::LIFE))
}

#[test]
fn swallow_wisp_pinion_dance_shields_two_with_an_efficient_switch_and_one_more_on_a_swirl() {
    let catalog = pack!();
    let mut duel = table(catalog, LAN_YAN, FOES);

    let plain = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let shielded = swallow_wisp(&duel);
    let switches = in_play(&duel, A, EFFICIENT_SWITCH).len();
    b_passes(&mut duel, catalog);
    aura(&mut duel, B, Element::Pyro);
    attack(&mut duel, catalog, A, SkillTag::Elemental);

    assert_eq!((plain, shielded, switches), (1, 2, 1));
    assert_eq!(swallow_wisp(&duel), 5);
}

#[test]
fn lustrous_moonrise_deals_three_and_its_two_shield_points_take_two_of_a_hit() {
    let catalog = pack!();
    let mut duel = table(catalog, LAN_YAN, FOES);

    let burst = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let shielded = swallow_wisp(&duel);
    let before = hp(&duel, A, 0);
    effect(
        &mut duel,
        catalog,
        B,
        &damage("Physical", 3, "OpponentActive"),
    );

    assert_eq!((burst, shielded), (3, 2));
    assert_eq!(before - hp(&duel, A, 0), 1);
    assert_eq!(swallow_wisp(&duel), 0);
}

#[test]
fn dance_vestments_uses_the_pinion_dance_and_shields_one_more_on_a_normal_attack_once_a_round() {
    let catalog = pack!();
    let mut duel = table(catalog, LAN_YAN, FOES);
    let elsewhere = refused_on(&duel, catalog, DANCE_VESTMENTS, 1);

    equip(&mut duel, catalog, DANCE_VESTMENTS, 0);
    let equipped = swallow_wisp(&duel);
    b_passes(&mut duel, catalog);
    attack(&mut duel, catalog, A, SkillTag::Normal);
    let first = swallow_wisp(&duel);
    attack(&mut duel, catalog, A, SkillTag::Normal);

    assert!(elsewhere);
    assert_eq!((equipped, first), (2, 3));
    assert_eq!(swallow_wisp(&duel), 3);
}

/// Mizuki with Hydro Barbara and Pyro Diluc.
const MIZUKI: [u32; 3] = [1514, 1201, 1301];
const DREAMDRIFTER: u32 = 115141;
const YUMEMI_SNACKS: u32 = 115142;
const MINI_BAKU: u32 = 115143;
const YOUR_ECHO: u32 = 215141;

fn deck_top(duel: &Duel, who: Controller) -> CardId {
    let top = duel.fields[who.index()].deck.last().unwrap();

    duel.cards[top].id
}

#[test]
fn aisa_utamakura_pilgrimage_deals_two_and_ending_the_round_brings_mizuki_back_for_one_anemo() {
    let catalog = pack!();
    let mut duel = table(catalog, MIZUKI, FOES);

    let pilgrimage = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let drifting = in_play(&duel, A, DREAMDRIFTER).len();
    b_passes(&mut duel, catalog);
    switch_to(&mut duel, catalog, 1);
    let foe = duel.active(B).unwrap();
    let before = duel.character(foe).unwrap().hp;
    duel.apply(catalog, A, Operation::Pass, T0).unwrap();

    assert_eq!((pilgrimage, drifting), (2, 1));
    assert_eq!(duel.active(A), Some(character(&duel, A, 0)));
    assert_eq!(before - duel.character(foe).unwrap().hp, 1);
    assert!(in_play(&duel, A, DREAMDRIFTER).is_empty());
}

#[test]
fn anraku_secret_spring_therapy_tops_the_deck_with_snacks_that_hit_or_heal_draw_and_leave() {
    let catalog = pack!();
    let mut duel = table(catalog, MIZUKI, FOES);
    let draw = r#"{"type": "Draw", "count": 1}"#;

    let burst = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let topped = deck_top(&duel, A);
    let summoned = in_play(&duel, A, MINI_BAKU).len();
    let hand_before = hand_size(&duel, A);
    let hit = loss(&mut duel, catalog, A, draw);
    let hand_after = hand_size(&duel, A);
    set_own_hp(&mut duel, [4, 10, 10]);
    create(
        &mut duel,
        catalog,
        A,
        YUMEMI_SNACKS,
        Place::Deck { side: Side::Own, at: DeckSpot::Top },
    );
    effect(&mut duel, catalog, A, draw);

    assert_eq!((burst, topped, summoned), (3, CardId(YUMEMI_SNACKS), 1));
    assert_eq!((hit, hand_after - hand_before), (1, 1));
    assert_eq!(hp(&duel, A, 0), 6);
    assert_eq!(hand_cards(&duel, A, YUMEMI_SNACKS), 0);
}

#[test]
fn mini_baku_tops_the_deck_with_snacks_each_end_phase_for_three_rounds() {
    let catalog = pack!();
    let mut duel = table(catalog, MIZUKI, FOES);
    let baku = create(
        &mut duel,
        catalog,
        A,
        MINI_BAKU,
        Place::Summon { side: Side::Own },
    );
    let started = token(&duel, baku, TokenKey::LIFE);

    next_round(&mut duel, catalog);

    assert_eq!((started, token(&duel, baku, TokenKey::LIFE)), (3, 2));
    assert_eq!(hand_cards(&duel, A, YUMEMI_SNACKS), 0);
}

#[test]
fn your_echo_i_meet_in_dreams_uses_the_pilgrimage_and_adds_one_to_two_elemental_hits_a_round() {
    let catalog = pack!();
    let mut duel = table(catalog, MIZUKI, FOES);
    let elsewhere = refused_on(&duel, catalog, YOUR_ECHO, 1);

    equip(&mut duel, catalog, YOUR_ECHO, 0);
    let drifting = in_play(&duel, A, DREAMDRIFTER).len();
    let physical = loss(
        &mut duel,
        catalog,
        A,
        &damage("Physical", 1, "OpponentActive"),
    );
    let hits = [0; 3].map(|_| {
        loss(
            &mut duel,
            catalog,
            A,
            &damage("Electro", 1, "OpponentActive"),
        )
    });

    assert!(elsewhere);
    assert_eq!((drifting, physical), (1, 1));
    assert_eq!(hits, [2, 2, 1]);
}

/// Dahlia with Hydro Barbara and Pyro Diluc.
const DAHLIA: [u32; 3] = [1215, 1201, 1301];
const SACRAMENTAL_SHOWER: u32 = 112152;
const FAVONIAN_FAVOR: u32 = 112151;
const SHIELD: u32 = 203;
const GO_OUT_WITH_JOY: u32 = 212151;

fn shield_points(duel: &Duel) -> i32 {
    in_play(duel, A, SHIELD)
        .first()
        .map_or(0, |card| token(duel, *card, TokenKey::LIFE))
}

fn favor(duel: &Duel) -> i32 {
    in_play(duel, A, FAVONIAN_FAVOR)
        .first()
        .map_or(0, |card| token(duel, *card, TokenKey::LIFE))
}

#[test]
fn immersive_ordinance_leaves_a_shower_that_hits_the_foe_switched_in() {
    let catalog = pack!();
    let mut duel = table(catalog, DAHLIA, FOES);

    let ordinance = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let showers = in_play(&duel, A, SACRAMENTAL_SHOWER).len();
    let foe = character(&duel, B, 1);
    pay(&mut duel, catalog, B, |dice| Operation::SelectOnStage {
        character: foe,
        dice,
    });

    assert_eq!((ordinance, showers), (2, 1));
    assert_eq!(hp(&duel, B, 1), FOE_HP - 1);
    assert!(in_play(&duel, A, SACRAMENTAL_SHOWER).is_empty());
}

#[test]
fn sacramental_shower_gives_a_basic_die_when_its_own_side_switches() {
    let catalog = pack!();
    let mut duel = table(catalog, DAHLIA, FOES);
    create(
        &mut duel,
        catalog,
        A,
        SACRAMENTAL_SHOWER,
        Place::CombatStatus { side: Side::Own },
    );
    let before = dice(&duel, A);

    switch_to(&mut duel, catalog, 1);

    assert_eq!(dice(&duel, A), before);
    assert!(in_play(&duel, A, SACRAMENTAL_SHOWER).is_empty());
}

#[test]
fn radiant_psalter_shields_two_and_its_favor_adds_a_shield_after_each_hit_taken() {
    let catalog = pack!();
    let mut duel = table(catalog, DAHLIA, FOES);

    let psalter = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let started = (shield_points(&duel), favor(&duel));
    let before = hp(&duel, A, 0);
    effect(
        &mut duel,
        catalog,
        B,
        &damage("Physical", 3, "OpponentActive"),
    );

    assert_eq!((psalter, started), (2, (2, 2)));
    assert_eq!(before - hp(&duel, A, 0), 1);
    assert_eq!((shield_points(&duel), favor(&duel)), (1, 1));
}

#[test]
fn you_shall_go_out_with_joy_bursts_on_equip_and_spends_every_favor_to_save_a_teammate() {
    let catalog = pack!();
    let mut duel = table(catalog, DAHLIA, FOES);
    let elsewhere = refused_on(&duel, catalog, GO_OUT_WITH_JOY, 1);
    charge_full(&mut duel, A, 0);

    equip(&mut duel, catalog, GO_OUT_WITH_JOY, 0);
    let equipped = favor(&duel);
    b_passes(&mut duel, catalog);
    switch_to(&mut duel, catalog, 1);
    effect(
        &mut duel,
        catalog,
        B,
        &damage("Piercing", 20, "OpponentActive"),
    );
    let saved = duel.character(character(&duel, A, 1)).unwrap();

    assert!(elsewhere);
    assert_eq!(equipped, 2);
    assert_eq!((saved.life, saved.hp), (Life::Alive, 2));
    assert!(in_play(&duel, A, FAVONIAN_FAVOR).is_empty());
}

/// Sethos with Hydro Barbara and Pyro Diluc.
const SETHOS: [u32; 3] = [1413, 1201, 1301];
const TWILIGHT_MEDITATION: u32 = 114131;
const THUNDER_CONVERGENCE: u32 = 114132;
const PYLON: u32 = 214131;

fn set_energy(duel: &mut Duel, slot: usize, energy: u32) {
    let guid = character(duel, A, slot);
    duel.character_mut(guid).unwrap().energy = energy;
}

fn own_energy(duel: &Duel, slot: usize) -> u32 {
    duel.character(character(duel, A, slot)).unwrap().energy
}

#[test]
fn ancient_rite_applies_electro_switches_out_and_charges_sethos_on_an_electro_reaction() {
    let catalog = pack!();
    let mut duel = table(catalog, SETHOS, FOES);

    attack(&mut duel, catalog, A, SkillTag::Elemental);
    let foe = duel.active(B).unwrap();
    let applied = duel.character(foe).unwrap().aura.elements().to_vec();
    let switched = duel.active(A) == Some(character(&duel, A, 1));
    let charged = own_energy(&duel, 0);
    loss(&mut duel, catalog, A, &damage("Hydro", 1, "OpponentActive"));

    assert_eq!(applied, vec![Element::Electro]);
    assert!(switched);
    assert_eq!((charged, own_energy(&duel, 0)), (1, 2));
    assert!(in_play(&duel, A, THUNDER_CONVERGENCE).is_empty());
}

#[test]
fn black_kites_enigma_spends_all_energy_to_pierce_the_lowest_hp_foe_for_one_more() {
    let catalog = pack!();
    let mut duel = table(catalog, SETHOS, FOES);
    let lowest = character(&duel, B, 2);
    set_hp(&mut duel, lowest, 10);

    attack(&mut duel, catalog, A, SkillTag::Normal);
    let uncharged = hp(&duel, B, 2);
    b_passes(&mut duel, catalog);
    set_energy(&mut duel, 0, 3);
    attack(&mut duel, catalog, A, SkillTag::Normal);

    assert_eq!(uncharged, 10);
    assert_eq!((own_energy(&duel, 0), hp(&duel, B, 2)), (0, 6));
}

#[test]
fn twilight_meditation_turns_normal_attacks_electro_cheaper_harder_and_piercing() {
    let catalog = pack!();
    let mut duel = table(catalog, SETHOS, FOES);
    let lowest = character(&duel, B, 1);
    set_hp(&mut duel, lowest, 10);

    let burst = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let meditating = in_play(&duel, A, TWILIGHT_MEDITATION).len();
    b_passes(&mut duel, catalog);
    let before = hp(&duel, B, 0);
    let cost = skill_cost(&mut duel, catalog, A, SkillTag::Normal);

    assert_eq!((burst, meditating), (3, 1));
    assert_eq!((cost, before - hp(&duel, B, 0)), (2, 3));
    assert_eq!(hp(&duel, B, 1), 9);
}

#[test]
fn pylon_charges_on_equip_and_gives_back_one_spent_point_once_a_round() {
    let catalog = pack!();
    let mut duel = table(catalog, SETHOS, FOES);
    let elsewhere = refused_on(&duel, catalog, PYLON, 1);
    let lowest = character(&duel, B, 2);
    set_hp(&mut duel, lowest, 10);

    equip(&mut duel, catalog, PYLON, 0);
    let equipped = own_energy(&duel, 0);
    attack(&mut duel, catalog, A, SkillTag::Normal);
    let refunded = own_energy(&duel, 0);
    b_passes(&mut duel, catalog);
    attack(&mut duel, catalog, A, SkillTag::Normal);

    assert!(elsewhere);
    assert_eq!((equipped, refunded), (1, 1));
    assert_eq!((own_energy(&duel, 0), hp(&duel, B, 2)), (0, 6));
}

/// Escoffier with Hydro Barbara and Pyro Diluc.
const ESCOFFIER: [u32; 3] = [1115, 1201, 1301];
const COLD_STORAGE_MEK: u32 = 111151;
const MULTI_USE_MEK: u32 = 111159;
const ESCOFFIER_FOODS: [u32; 4] = [111152, 111153, 111154, 111155];
const TEA_PARTIES: u32 = 211151;

#[test]
fn low_temperature_cooking_summons_a_mek_that_deals_one_cryo_each_end_phase() {
    let catalog = pack!();
    let mut duel = table(catalog, ESCOFFIER, FOES);

    let cooking = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let mek = in_play(&duel, A, COLD_STORAGE_MEK);
    let before = hp(&duel, B, 0);
    next_round(&mut duel, catalog);

    assert_eq!((cooking, mek.len()), (1, 1));
    assert_eq!(before - hp(&duel, B, 0), 1);
    assert_eq!(token(&duel, mek[0], TokenKey::LIFE), 1);
}

#[test]
fn scoring_cuts_deals_one_cryo_and_heals_every_character_two() {
    let catalog = pack!();
    let mut duel = table(catalog, ESCOFFIER, FOES);
    set_own_hp(&mut duel, [5, 5, 5]);

    let cuts = skill_loss(&mut duel, catalog, SkillTag::Burst);

    assert_eq!(cuts, 1);
    assert_eq!(own_hp(&duel), [7, 7, 7]);
}

#[test]
fn the_multi_use_mek_starts_in_play_and_makes_a_food_on_either_sides_cryo_reaction() {
    let catalog = pack!();
    let mut duel = table(catalog, ESCOFFIER, FOES);
    let mek = in_play(&duel, A, MULTI_USE_MEK);
    let foods = |duel: &Duel| {
        ESCOFFIER_FOODS
            .map(|id| hand_cards(duel, A, id))
            .iter()
            .sum::<usize>()
    };

    aura(&mut duel, B, Element::Pyro);
    loss(&mut duel, catalog, A, &damage("Cryo", 1, "OpponentActive"));
    let ours = foods(&duel);
    aura(&mut duel, A, Element::Cryo);
    effect(&mut duel, catalog, B, &damage("Pyro", 1, "OpponentActive"));

    assert_eq!(mek.len(), 1);
    assert_eq!((ours, foods(&duel)), (1, 2));
    assert!(in_play(&duel, A, MULTI_USE_MEK).is_empty());
}

#[test]
fn gilded_hall_and_autumn_frost_feed_one_character_once_a_round() {
    let catalog = pack!();
    let mut duel = table(catalog, ESCOFFIER, FOES);
    let escoffier = character(&duel, A, 0);
    let barbara = character(&duel, A, 1);
    set_own_hp(&mut duel, [10, 5, 10]);

    play_new(&mut duel, catalog, A, 111152, &[escoffier]);
    let fed_again = refused_on(&duel, catalog, 111153, 0);
    let hall = loss(
        &mut duel,
        catalog,
        A,
        &damage("Physical", 1, "OpponentActive"),
    );
    let after = loss(
        &mut duel,
        catalog,
        A,
        &damage("Physical", 1, "OpponentActive"),
    );
    play_new(&mut duel, catalog, A, 111153, &[barbara]);
    let frost = duel.character(barbara).unwrap();

    assert!(fed_again);
    assert_eq!((hall, after), (3, 1));
    assert_eq!((frost.hp, frost.max_hp), (7, 13));
}

#[test]
fn wave_kissed_sands_and_verdant_gift_feed_every_hungry_character() {
    let catalog = pack!();
    let mut duel = table(catalog, ESCOFFIER, FOES);

    play_new(&mut duel, catalog, A, 111154, &[]);
    play_new(&mut duel, catalog, A, 111155, &[]);
    let full = in_play(&duel, A, 111158).len();
    let cost = skill_cost(&mut duel, catalog, A, SkillTag::Elemental);
    next_round(&mut duel, catalog);
    b_passes(&mut duel, catalog);
    play_new(&mut duel, catalog, A, 111155, &[]);
    let gift = loss(
        &mut duel,
        catalog,
        A,
        &damage("Physical", 1, "OpponentActive"),
    );

    assert_eq!((full, cost, gift), (0, 2, 2));
    assert_eq!(in_play(&duel, A, 111158).len(), 2);
}

#[test]
fn tea_parties_cooks_on_equip_and_the_mek_hits_after_another_characters_normal_attack() {
    let catalog = pack!();
    let mut duel = table(catalog, ESCOFFIER, FOES);
    let elsewhere = refused_on(&duel, catalog, TEA_PARTIES, 1);

    equip(&mut duel, catalog, TEA_PARTIES, 0);
    let mek = in_play(&duel, A, COLD_STORAGE_MEK);
    b_passes(&mut duel, catalog);
    switch_to(&mut duel, catalog, 2);
    let first = skill_loss(&mut duel, catalog, SkillTag::Normal);
    let second = skill_loss(&mut duel, catalog, SkillTag::Normal);

    assert!(elsewhere);
    assert_eq!(mek.len(), 1);
    assert_eq!((first, second), (3, 2));
    assert_eq!(token(&duel, mek[0], TokenKey::LIFE), 2);
}

/// Durin with Hydro Barbara and Pyro Diluc.
const DURIN: [u32; 3] = [1317, 1201, 1301];
const DURIN_DARK: u32 = 6606;
const ESSENTIAL_TRANSMUTATION: u32 = 113175;
const CONFIRMATION_OF_PURITY: u32 = 113171;
const DENIAL_OF_DARKNESS: u32 = 113172;
const ADAMAHS_REDEMPTION: u32 = 213171;
const ODE_TO_ASCENSION: u32 = 213172;

fn durin_form(duel: &Duel) -> u32 {
    duel.cards[&character(duel, A, 0)].id.0
}

#[test]
fn binary_form_deals_three_and_transmutation_adds_pyro_and_efficient_switches() {
    let catalog = pack!();
    let mut duel = table(catalog, DURIN, FOES);

    let binary = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let transmuting = in_play(&duel, A, ESSENTIAL_TRANSMUTATION).len();
    let switches = in_play(&duel, A, EFFICIENT_SWITCH).len();
    b_passes(&mut duel, catalog);
    let normal = skill_loss(&mut duel, catalog, SkillTag::Normal);
    attack(&mut duel, catalog, A, SkillTag::Elemental);

    assert_eq!((binary, transmuting, switches), (3, 1, 0));
    assert_eq!(normal, 3);
    assert_eq!(in_play(&duel, A, EFFICIENT_SWITCH).len(), 1);
}

#[test]
fn light_manifest_turns_the_burst_dark_after_a_normal_attack_and_back_after_a_skill() {
    let catalog = pack!();
    let mut duel = table(catalog, DURIN, FOES);

    attack(&mut duel, catalog, A, SkillTag::Normal);
    let dark = (durin_form(&duel), usable(&duel, catalog, 13174));
    b_passes(&mut duel, catalog);
    attack(&mut duel, catalog, A, SkillTag::Elemental);

    assert_eq!(dark, (DURIN_DARK, true));
    assert_eq!(durin_form(&duel), 1317);
    assert!(usable(&duel, catalog, 13173));
}

#[test]
fn as_the_light_shifts_leaves_purity_that_adds_one_pyro_after_each_own_skill() {
    let catalog = pack!();
    let mut duel = table(catalog, DURIN, FOES);

    let burst = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let purity = in_play(&duel, A, CONFIRMATION_OF_PURITY);
    let started = token(&duel, purity[0], TokenKey::LIFE);
    b_passes(&mut duel, catalog);
    let normal = skill_loss(&mut duel, catalog, SkillTag::Normal);

    assert_eq!((burst, started), (1, 4));
    assert_eq!(normal, 3);
    assert_eq!(token(&duel, purity[0], TokenKey::LIFE), 3);
}

#[test]
fn as_the_stars_smolder_leaves_denial_that_deals_three_as_the_round_is_ended() {
    let catalog = pack!();
    let mut duel = table(catalog, DURIN, FOES);
    attack(&mut duel, catalog, A, SkillTag::Normal);
    b_passes(&mut duel, catalog);

    let burst = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let denial = in_play(&duel, A, DENIAL_OF_DARKNESS).len();
    let before = hp(&duel, B, 0);
    duel.apply(catalog, A, Operation::Pass, T0).unwrap();

    assert_eq!((burst, denial), (3, 1));
    assert_eq!(before - hp(&duel, B, 0), 3);
}

#[test]
fn adamahs_redemption_bursts_by_the_current_form_and_leaves_its_dragon() {
    let catalog = pack!();
    let mut white = table(catalog, DURIN, FOES);
    let elsewhere = refused_on(&white, catalog, ADAMAHS_REDEMPTION, 1);
    charge_full(&mut white, A, 0);
    equip(&mut white, catalog, ADAMAHS_REDEMPTION, 0);
    let flame = in_play(&white, A, 113173);
    let boosted = loss(
        &mut white,
        catalog,
        A,
        &damage("Physical", 1, "OpponentActive"),
    );

    let mut dark = table(catalog, DURIN, FOES);
    attack(&mut dark, catalog, A, SkillTag::Normal);
    b_passes(&mut dark, catalog);
    charge_full(&mut dark, A, 0);
    equip(&mut dark, catalog, ADAMAHS_REDEMPTION, 0);
    let decay = in_play(&dark, A, 113174).len();
    let durin = loss(
        &mut dark,
        catalog,
        A,
        &damage("Physical", 1, "OpponentActive"),
    );

    assert!(elsewhere);
    assert_eq!((flame.len(), boosted), (1, 2));
    assert_eq!(token(&white, flame[0], TokenKey::LIFE), 3);
    assert_eq!((decay, durin), (1, 3));
}

/// Venti with Hydro Barbara and Pyro Diluc.
const VENTI: [u32; 3] = [1503, 1201, 1301];
const STORMZONE: u32 = 115031;
const STORMEYE: u32 = 115034;
const TEMPORAL_WINDS_EULOGY: u32 = 215032;

#[test]
fn ode_to_ascension_needs_two_hexerei_cards_and_takes_durins_white_form_effect() {
    let catalog = pack!();
    let mut duel = table(catalog, [1317, 1503, 1201], FOES);

    equip(&mut duel, catalog, ODE_TO_ASCENSION, 0);
    let alone = in_play(&duel, A, 113176).len() + in_play(&duel, A, 113177).len();
    equip(&mut duel, catalog, TEMPORAL_WINDS_EULOGY, 1);
    equip(&mut duel, catalog, ODE_TO_ASCENSION, 0);
    let pyro = loss(&mut duel, catalog, A, &damage("Pyro", 1, "OpponentActive"));

    assert_eq!(alone, 0);
    assert_eq!(in_play(&duel, A, 113176).len(), 1);
    assert_eq!(pyro, 2);
}

#[test]
fn skyward_sonnet_leaves_a_stormzone_that_cuts_two_switches() {
    let catalog = pack!();
    let mut duel = table(catalog, VENTI, FOES);

    let sonnet = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    b_passes(&mut duel, catalog);
    let before = dice(&duel, A);
    switch_to(&mut duel, catalog, 1);
    switch_to(&mut duel, catalog, 0);
    let free = before - dice(&duel, A);
    switch_to(&mut duel, catalog, 1);

    assert_eq!((sonnet, free), (2, 0));
    assert_eq!(before - dice(&duel, A), 1);
    assert!(in_play(&duel, A, STORMZONE).is_empty());
}

#[test]
fn stormeye_takes_the_swirled_element_and_pulls_the_foe_nearest_the_active_in() {
    let catalog = pack!();
    let mut duel = table(catalog, VENTI, FOES);

    let burst = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let summoned = in_play(&duel, A, STORMEYE).len();
    aura(&mut duel, B, Element::Pyro);
    loss(&mut duel, catalog, A, &damage("Anemo", 1, "OpponentActive"));
    duel.fields[B.index()].active = Some(2);
    let before = hp(&duel, B, 2);
    next_round(&mut duel, catalog);

    assert_eq!((burst, summoned), (2, 1));
    assert_eq!(before - hp(&duel, B, 2), 2);
    assert!(
        duel.character(character(&duel, B, 2))
            .unwrap()
            .aura
            .elements()
            .contains(&Element::Pyro)
    );
    assert_eq!(duel.active(B), Some(character(&duel, B, 0)));
}

#[test]
fn temporal_winds_eulogy_summons_stormeye_and_makes_two_normal_attacks_anemo_and_cheaper() {
    let catalog = pack!();
    let mut duel = table(catalog, VENTI, FOES);

    equip(&mut duel, catalog, TEMPORAL_WINDS_EULOGY, 0);
    let summoned = in_play(&duel, A, STORMEYE).len();
    let first = skill_cost(&mut duel, catalog, A, SkillTag::Normal);
    let foe = duel.active(B).unwrap();
    let anemo = duel.character(foe).unwrap().aura.elements().is_empty();
    b_passes(&mut duel, catalog);
    let second = skill_cost(&mut duel, catalog, A, SkillTag::Normal);
    let third = skill_cost(&mut duel, catalog, A, SkillTag::Normal);

    assert_eq!(summoned, 1);
    assert!(anemo);
    assert_eq!((first, second, third), (1, 1, 3));
}

/// Emilie with Hydro Barbara and Pyro Diluc.
const EMILIE: [u32; 3] = [1710, 1201, 1301];
const LUMIDOUCE_1: u32 = 117101;
const LUMIDOUCE_2: u32 = 117102;
const LUMIDOUCE_3: u32 = 117103;
const LINGERING_FRAGRANCE: u32 = 117104;
const BURNING_FLAME: u32 = 115;
const MARCOTTE_SILLAGE: u32 = 217101;

#[test]
fn fragrance_extraction_summons_a_case_that_stacks_to_six_and_deals_one_each_end_phase() {
    let catalog = pack!();
    let mut duel = table(catalog, EMILIE, FOES);

    attack(&mut duel, catalog, A, SkillTag::Elemental);
    b_passes(&mut duel, catalog);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    let case = in_play(&duel, A, LUMIDOUCE_1);
    let stacked = token(&duel, case[0], TokenKey::LIFE);
    let before = hp(&duel, B, 0);
    duel.apply(catalog, A, Operation::Pass, T0).unwrap();

    assert_eq!((case.len(), stacked), (1, 6));
    assert_eq!(before - hp(&duel, B, 0), 1);
    assert_eq!(token(&duel, case[0], TokenKey::LIFE), 5);
}

#[test]
fn a_case_levels_up_after_burning_and_merges_into_a_level_two_already_out() {
    let catalog = pack!();
    let mut duel = table(catalog, EMILIE, FOES);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    b_passes(&mut duel, catalog);
    let first = in_play(&duel, A, LUMIDOUCE_1);

    aura(&mut duel, B, Element::Pyro);
    loss(
        &mut duel,
        catalog,
        A,
        &damage("Dendro", 1, "OpponentActive"),
    );
    let levelled = in_play(&duel, A, LUMIDOUCE_2);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    aura(&mut duel, B, Element::Pyro);
    loss(
        &mut duel,
        catalog,
        A,
        &damage("Dendro", 1, "OpponentActive"),
    );

    assert_eq!(levelled, first);
    assert_eq!(in_play(&duel, A, LUMIDOUCE_1), []);
    assert_eq!(in_play(&duel, A, LUMIDOUCE_2), first);
    assert_eq!(token(&duel, first[0], TokenKey::LIFE), 6);
}

#[test]
fn lingering_fragrance_fires_the_burning_flame_after_the_next_skill() {
    let catalog = pack!();
    let mut duel = table(catalog, EMILIE, FOES);

    aura(&mut duel, B, Element::Pyro);
    loss(
        &mut duel,
        catalog,
        A,
        &damage("Dendro", 1, "OpponentActive"),
    );
    let lingering = in_play(&duel, A, LINGERING_FRAGRANCE).len();
    let normal = skill_loss(&mut duel, catalog, SkillTag::Normal);

    assert_eq!(lingering, 1);
    assert_eq!(normal, 3);
    assert_eq!(in_play(&duel, A, BURNING_FLAME), []);
    assert_eq!(in_play(&duel, A, LINGERING_FRAGRANCE), []);
}

#[test]
fn aromatic_explication_summons_a_level_three_case_that_hits_every_opponent() {
    let catalog = pack!();
    let mut duel = table(catalog, EMILIE, FOES);

    let burst = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let summoned = in_play(&duel, A, LUMIDOUCE_3).len();
    b_passes(&mut duel, catalog);
    let before = [1, 2].map(|slot| hp(&duel, B, slot));
    duel.apply(catalog, A, Operation::Pass, T0).unwrap();

    assert_eq!((burst, summoned), (1, 1));
    assert_eq!(
        [1, 2].map(|slot| before[slot - 1] - hp(&duel, B, slot)),
        [1, 1]
    );
    assert_eq!(in_play(&duel, A, LUMIDOUCE_3), []);
}

#[test]
fn marcotte_sillage_turns_physical_to_dendro_and_has_the_highest_case_act_once_a_round() {
    let catalog = pack!();
    let mut duel = table(catalog, EMILIE, FOES);
    equip(&mut duel, catalog, MARCOTTE_SILLAGE, 0);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    b_passes(&mut duel, catalog);
    let case = in_play(&duel, A, LUMIDOUCE_1);

    let first = skill_loss(&mut duel, catalog, SkillTag::Normal);
    let dendro = duel
        .character(character(&duel, B, 0))
        .unwrap()
        .aura
        .elements()
        .to_vec();
    let second = skill_loss(&mut duel, catalog, SkillTag::Normal);

    assert_eq!(first, 3);
    assert!(dendro.contains(&Element::Dendro));
    assert_eq!(second, 2);
    assert_eq!(token(&duel, case[0], TokenKey::LIFE), 2);
}

/// Chasca with Hydro Barbara and Pyro Diluc.
const CHASCA: [u32; 3] = [1511, 1201, 1301];
const SHADOWHUNT_SHELL: u32 = 115113;
const SHINING_SHELL_HYDRO: u32 = 115115;
const CHASCA_BLESSING: u32 = 115111;
const SOULSNIPER: u32 = 115112;
const MULTITARGET_FIRE: u32 = 1151121;
const BULLET_TRICK: u32 = 215111;

fn last_hand_card(duel: &Duel, who: Controller) -> u32 {
    let card = duel.fields[who.index()].hand.last().unwrap();
    duel.cards[card].id.0
}

#[test]
fn shadowhunt_shell_takes_the_active_characters_element_as_it_joins_the_hand() {
    let catalog = pack!();
    let mut duel = table(catalog, CHASCA, FOES);
    let shell = r#"{"type": "CreateCard", "card": 115113, "place": {"type": "Hand"}}"#;

    let shuffled = in_deck(&duel, A, SHADOWHUNT_SHELL);
    effect(&mut duel, catalog, A, shell);
    let plain = last_hand_card(&duel, A);
    switch_to(&mut duel, catalog, 1);
    effect(&mut duel, catalog, A, shell);

    assert_eq!((shuffled, plain), (6, SHADOWHUNT_SHELL));
    assert_eq!(last_hand_card(&duel, A), SHINING_SHELL_HYDRO);
}

#[test]
fn a_played_shining_shell_deals_its_element_and_shuffles_a_plain_shell_in() {
    let catalog = pack!();
    let mut duel = table(catalog, CHASCA, FOES);
    let before = (hp(&duel, B, 0), in_deck(&duel, A, SHADOWHUNT_SHELL));

    play_new(&mut duel, catalog, A, SHINING_SHELL_HYDRO, &[]);
    let foe = duel.character(character(&duel, B, 0)).unwrap();

    assert_eq!(before.0 - foe.hp, 1);
    assert!(foe.aura.elements().contains(&Element::Hydro));
    assert_eq!(in_deck(&duel, A, SHADOWHUNT_SHELL), before.1 + 1);
}

#[test]
fn multitarget_fire_spends_a_point_and_discarded_shells_each_deal_one() {
    let catalog = pack!();
    let mut duel = table(catalog, CHASCA, FOES);
    let spirit = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let points = nightsoul(&duel, CHASCA_BLESSING);
    let again = usable(&duel, catalog, 15112);
    b_passes(&mut duel, catalog);
    duel.fields[A.index()].hand.clear();
    for _ in 0..3 {
        hand(&mut duel, A, SHADOWHUNT_SHELL);
    }

    let before = hp(&duel, B, 0);
    use_technique(&mut duel, catalog, A, MULTITARGET_FIRE);

    assert_eq!((spirit, points, again), (1, 2, false));
    assert_eq!(in_play(&duel, A, SOULSNIPER).len(), 1);
    assert_eq!(before - hp(&duel, B, 0), 4);
    assert_eq!(nightsoul(&duel, CHASCA_BLESSING), 1);
    assert_eq!(hand_size(&duel, A), 0);
}

#[test]
fn spirit_reins_draws_on_the_next_two_switches() {
    let catalog = pack!();
    let mut duel = table(catalog, CHASCA, FOES);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    b_passes(&mut duel, catalog);

    let before = hand_size(&duel, A);
    switch_to(&mut duel, catalog, 1);
    switch_to(&mut duel, catalog, 0);
    let drawn = hand_size(&duel, A) - before;
    switch_to(&mut duel, catalog, 1);

    assert_eq!(drawn, 2);
    assert_eq!(hand_size(&duel, A) - before, 2);
}

#[test]
fn bullet_trick_adds_a_shell_that_takes_the_active_element() {
    let catalog = pack!();
    let mut duel = table(catalog, CHASCA, FOES);
    switch_to(&mut duel, catalog, 1);
    b_passes(&mut duel, catalog);
    let chasca = character(&duel, A, 0);

    play_new(&mut duel, catalog, A, BULLET_TRICK, &[chasca]);

    assert_eq!(last_hand_card(&duel, A), SHINING_SHELL_HYDRO);
}

/// Ifa with Hydro Barbara and Pyro Diluc.
const IFA: [u32; 3] = [1515, 1201, 1301];
const IFA_BLESSING: u32 = 115151;
const CACUCU: u32 = 115152;
const SUPPORTING_FIRE: u32 = 1151521;
const SEDATION_MARK_PYRO: u32 = 115155;
const WARM_COMPRESS_BANDAGING: u32 = 215151;

#[test]
fn supporting_fire_hits_the_previous_foe_heals_and_ends_with_the_last_point() {
    let catalog = pack!();
    let mut duel = table(catalog, IFA, FOES);
    let prevention = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let points = nightsoul(&duel, IFA_BLESSING);
    b_passes(&mut duel, catalog);
    let hurt = character(&duel, A, 1);
    set_hp(&mut duel, hurt, 5);

    let before = hp(&duel, B, 2);
    use_technique(&mut duel, catalog, A, SUPPORTING_FIRE);
    let fired = (
        before - hp(&duel, B, 2),
        hp(&duel, A, 1),
        nightsoul(&duel, IFA_BLESSING),
    );
    use_technique(&mut duel, catalog, A, SUPPORTING_FIRE);

    assert_eq!((prevention, points), (2, 2));
    assert_eq!(fired, (1, 7, 1));
    assert_eq!(in_play(&duel, A, CACUCU), []);
    assert_eq!(in_play(&duel, A, IFA_BLESSING), []);
}

#[test]
fn compound_sedation_field_heals_and_a_swirl_leaves_a_mark_that_hits_before_the_foe_acts() {
    let catalog = pack!();
    let mut duel = table(catalog, IFA, FOES);
    let hurt = character(&duel, A, 1);
    set_hp(&mut duel, hurt, 5);
    aura(&mut duel, B, Element::Pyro);

    let burst = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let foe = duel.character(character(&duel, B, 0)).unwrap();

    assert_eq!(burst, 4);
    assert!(foe.aura.elements().contains(&Element::Pyro));
    assert_eq!(hp(&duel, A, 1), 7);
    assert_eq!(in_play(&duel, B, SEDATION_MARK_PYRO), []);
}

#[test]
fn warm_compress_bandaging_heals_when_played_and_after_a_swirl_twice_a_round() {
    let catalog = pack!();
    let mut duel = table(catalog, IFA, FOES);
    let hurt = character(&duel, A, 1);
    set_hp(&mut duel, hurt, 3);

    equip(&mut duel, catalog, WARM_COMPRESS_BANDAGING, 0);
    let played = hp(&duel, A, 1);
    for _ in 0..3 {
        aura(&mut duel, B, Element::Pyro);
        loss(&mut duel, catalog, A, &damage("Anemo", 1, "OpponentActive"));
    }

    assert_eq!(played, 4);
    assert_eq!(hp(&duel, A, 1), 6);
}

/// Ororon with Hydro Barbara and Pyro Diluc.
const ORORON: [u32; 3] = [1416, 1201, 1301];
const SPIRIT_ORB: u32 = 114162;
const SUPERSONIC_OCULUS: u32 = 114161;
const ORORON_BLESSING: u32 = 114163;

#[test]
fn nights_sling_leaves_an_orb_that_deals_one_electro_as_the_next_round_begins() {
    let catalog = pack!();
    let mut duel = table(catalog, ORORON, FOES);

    let sling = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let orb = in_play(&duel, A, SPIRIT_ORB).len();
    let before = hp(&duel, B, 0);
    next_round(&mut duel, catalog);

    assert_eq!((sling, orb), (2, 1));
    assert_eq!(before - hp(&duel, B, 0), 1);
    assert_eq!(in_play(&duel, A, SPIRIT_ORB), []);
}

#[test]
fn supersonic_oculus_shields_the_active_once_a_round_and_deals_one_each_end_phase() {
    let catalog = pack!();
    let mut duel = table(catalog, ORORON, FOES);

    let burst = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let oculus = in_play(&duel, A, SUPERSONIC_OCULUS);
    let first = loss(
        &mut duel,
        catalog,
        B,
        &damage("Physical", 2, "OpponentActive"),
    );
    let second = loss(
        &mut duel,
        catalog,
        B,
        &damage("Physical", 2, "OpponentActive"),
    );

    assert_eq!((burst, oculus.len()), (2, 1));
    assert_eq!((first, second), (1, 2));
    assert_eq!(token(&duel, oculus[0], TokenKey::LIFE), 2);
}

#[test]
fn nightshade_synesthesia_enters_nightsoul_on_hydro_or_electro_and_spends_two_on_electro_charged() {
    let catalog = pack!();
    let mut duel = table(catalog, ORORON, FOES);

    loss(&mut duel, catalog, A, &damage("Hydro", 1, "OpponentActive"));
    let entered = nightsoul(&duel, ORORON_BLESSING);
    loss(
        &mut duel,
        catalog,
        A,
        &damage("Electro", 1, "OpponentActive"),
    );
    let once = nightsoul(&duel, ORORON_BLESSING);
    next_round(&mut duel, catalog);
    loss(&mut duel, catalog, A, &damage("Hydro", 1, "OpponentActive"));
    let charged = loss(
        &mut duel,
        catalog,
        A,
        &damage("Electro", 1, "OpponentActive"),
    );

    assert_eq!((entered, once), (1, 1));
    assert_eq!(charged, 3);
    assert_eq!(in_play(&duel, A, ORORON_BLESSING), []);
}

/// Shikanoin Heizou with Hydro Barbara and Pyro Diluc.
const HEIZOU: [u32; 3] = [1513, 1201, 1301];
const PRE_EXISTING_GUILT: u32 = 115131;
const DECLENSION: u32 = 115132;
const WINDMUSTER_IRIS_PYRO: u32 = 115135;
const CURIOUS_CASEFILES: u32 = 215131;

/// Two Swirls by A's active character, so two stacks of Declension.
fn swirl_twice(duel: &mut Duel, catalog: &CardCatalog) {
    for _ in 0..2 {
        aura(duel, B, Element::Pyro);
        loss(duel, catalog, A, &damage("Anemo", 1, "OpponentActive"));
    }
}

#[test]
fn heartstopper_strike_prepares_a_four_damage_charge_for_the_next_turn() {
    let catalog = pack!();
    let mut duel = table(catalog, HEIZOU, FOES);

    let strike = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let guilt = in_play(&duel, A, PRE_EXISTING_GUILT).len();
    let before = hp(&duel, B, 0);
    b_passes(&mut duel, catalog);

    assert_eq!((strike, guilt), (0, 1));
    assert_eq!(before - hp(&duel, B, 0), 4);
    assert_eq!(in_play(&duel, A, PRE_EXISTING_GUILT), []);
}

#[test]
fn two_declension_stacks_make_the_strike_fast_and_the_charge_deal_five() {
    let catalog = pack!();
    let mut duel = table(catalog, HEIZOU, FOES);
    swirl_twice(&mut duel, catalog);
    let stacks = token(&duel, in_play(&duel, A, DECLENSION)[0], TokenKey::COUNTER);

    let strike = skill_loss(&mut duel, catalog, SkillTag::Elemental);

    assert_eq!((stacks, strike), (2, 5));
    assert_eq!(in_play(&duel, A, DECLENSION), []);
}

#[test]
fn windmuster_kick_marks_the_swirled_foe_and_stacks_declension() {
    let catalog = pack!();
    let mut duel = table(catalog, HEIZOU, FOES);
    aura(&mut duel, B, Element::Pyro);

    let kick = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let declension = in_play(&duel, A, DECLENSION);

    assert_eq!(kick, 5);
    assert_eq!(in_play(&duel, B, WINDMUSTER_IRIS_PYRO), []);
    assert_eq!(token(&duel, declension[0], TokenKey::COUNTER), 1);
}

#[test]
fn curious_casefiles_strikes_at_once_and_adds_one_more_to_a_declension_charge() {
    let catalog = pack!();
    let mut duel = table(catalog, HEIZOU, FOES);
    swirl_twice(&mut duel, catalog);

    let before = hp(&duel, B, 0);
    equip(&mut duel, catalog, CURIOUS_CASEFILES, 0);

    assert_eq!(before - hp(&duel, B, 0), 6);
    assert_eq!(in_play(&duel, A, PRE_EXISTING_GUILT), []);
}

/// Ineffa with Hydro Barbara and Pyro Diluc.
const INEFFA: [u32; 3] = [1417, 1201, 1301];
const BIRGITTA: u32 = 114171;
const THUNDERCLOUD: u32 = 205;
const RECTIFYING_PROCESSOR: u32 = 214171;

/// Stacks of `mark` over `who`'s hand cards.
fn hand_marks(duel: &Duel, who: Controller, mark: CardMark) -> u32 {
    let hand = &duel.fields[who.index()].hand;

    hand.iter()
        .filter_map(|card| duel.cards[card].marks.get(&mark))
        .sum()
}

/// `who`'s hand cards of id `id`.
fn held(duel: &Duel, who: Controller, id: u32) -> Vec<CardGuid> {
    let hand = &duel.fields[who.index()].hand;

    hand.iter()
        .copied()
        .filter(|card| duel.cards[card].id == CardId(id))
        .collect()
}

fn mark_count(duel: &Duel, card: CardGuid, mark: CardMark) -> u32 {
    duel.cards[&card].marks.get(&mark).copied().unwrap_or(0)
}

#[test]
fn ineffas_skill_shields_two_and_summons_birgitta_and_her_burst_deals_four() {
    let catalog = pack!();
    let mut duel = table(catalog, INEFFA, FOES);
    let mut bursting = table(catalog, INEFFA, FOES);

    let skill = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let summoned = in_play(&duel, A, BIRGITTA).len();
    let shield = shield_points(&duel);
    next_round(&mut duel, catalog);
    let burst = skill_loss(&mut bursting, catalog, SkillTag::Burst);

    assert_eq!((skill, summoned, shield), (0, 1, 2));
    assert_eq!(hp(&duel, B, 0), FOE_HP - 1);
    assert_eq!((burst, in_play(&bursting, A, BIRGITTA).len()), (4, 1));
}

#[test]
fn ineffas_passive_makes_electro_charged_a_thundercloud_and_an_untunable_electric_shock() {
    let catalog = pack!();
    let mut duel = table(catalog, INEFFA, FOES);
    aura(&mut duel, B, Element::Hydro);

    let charged = loss(
        &mut duel,
        catalog,
        A,
        &damage("Electro", 1, "OpponentActive"),
    );
    let clouds = in_play(&duel, A, THUNDERCLOUD).len();
    let shocked = hand_marks(&duel, B, CardMark::ElectricShock);
    let untunable = hand_marks(&duel, B, CardMark::Untunable);
    let standby = hp(&duel, B, 1);
    next_round(&mut duel, catalog);

    assert_eq!((charged, clouds, shocked, untunable), (1, 1, 1, 1));
    assert_eq!(standby, FOE_HP);
    assert_eq!(hp(&duel, B, 0), FOE_HP - 3);
    assert_eq!(hp(&duel, B, 1), FOE_HP - 1);
    assert!(in_play(&duel, A, THUNDERCLOUD).is_empty());
}

#[test]
fn rectifying_processor_marks_two_cost_increases_and_one_more_on_each_lunar_charged() {
    let catalog = pack!();
    let mut duel = table(catalog, INEFFA, FOES);
    let elsewhere = refused_on(&duel, catalog, RECTIFYING_PROCESSOR, 1);

    equip(&mut duel, catalog, RECTIFYING_PROCESSOR, 0);
    let equipped = hand_marks(&duel, B, CardMark::CostIncrease);
    aura(&mut duel, B, Element::Hydro);
    effect(
        &mut duel,
        catalog,
        A,
        &damage("Electro", 1, "OpponentActive"),
    );

    assert!(elsewhere);
    assert_eq!(equipped, 2);
    assert_eq!(hand_marks(&duel, B, CardMark::CostIncrease), 3);
}

/// Flins with Hydro Barbara and Pyro Diluc.
const FLINS: [u32; 3] = [1418, 1201, 1301];
const MANIFEST_FLAME: u32 = 114181;
const THUNDEROUS_SYMPHONY: u32 = 14185;
const PART_THE_VEIL_OF_SNOW: u32 = 214181;

#[test]
fn flins_skill_infuses_first_then_spends_two_energy_to_prepare_thunderous_symphony() {
    let catalog = pack!();
    let mut duel = table(catalog, FLINS, FOES);
    let skill = skill_of(catalog, CardId(1418), SkillTag::Elemental);

    let first = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let infused = in_play(&duel, A, MANIFEST_FLAME).len();
    b_passes(&mut duel, catalog);
    let normal = skill_loss(&mut duel, catalog, SkillTag::Normal);
    let mut short = duel.clone();
    set_energy(&mut short, 0, 1);
    let refused = (0..=8).all(|count| {
        let op = Operation::Attack { skill, dice: (0..count).collect() };
        short.clone().apply(catalog, A, op, T0).is_err()
    });

    set_energy(&mut duel, 0, 2);
    let second = skill_loss(&mut duel, catalog, SkillTag::Elemental);

    assert_eq!((first, infused, normal), (1, 1, 3));
    assert!(refused);
    assert_eq!(second, 2);
    assert_eq!(own_energy(&duel, 0), 1);
    assert!(in_play(&duel, A, MANIFEST_FLAME).is_empty());
}

#[test]
fn thunderous_symphony_deals_four_with_a_thundercloud_on_its_side() {
    let catalog = pack!();
    let mut duel = table(catalog, FLINS, FOES);
    let symphony = format!(r#"{{"type": "UseSkill", "skill": {THUNDEROUS_SYMPHONY}}}"#);

    let alone = loss(&mut duel, catalog, A, &symphony);
    create(
        &mut duel,
        catalog,
        A,
        THUNDERCLOUD,
        Place::Summon { side: Side::Own },
    );
    let clouded = loss(&mut duel, catalog, A, &symphony);

    assert_eq!((alone, clouded), (2, 4));
}

#[test]
fn flins_burst_pierces_the_standby_foes_and_his_passive_the_highest_hp_foe_on_a_shock() {
    let catalog = pack!();
    let mut duel = table(catalog, FLINS, FOES);

    let burst = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let standby = (hp(&duel, B, 1), hp(&duel, B, 2));
    effect(
        &mut duel,
        catalog,
        A,
        r#"{"type": "MarkCards", "marks": ["ElectricShock"], "pick": "Random",
        "side": "Opponent"}"#,
    );

    assert_eq!(burst, 6);
    assert_eq!(standby, (FOE_HP - 2, FOE_HP - 2));
    assert_eq!((hp(&duel, B, 1), hp(&duel, B, 2)), (FOE_HP - 3, FOE_HP - 2));
}

#[test]
fn part_the_veil_of_snow_charges_flins_on_equip_and_once_a_round_on_lunar_charged() {
    let catalog = pack!();
    let mut duel = table(catalog, FLINS, FOES);

    equip(&mut duel, catalog, PART_THE_VEIL_OF_SNOW, 0);
    let equipped = own_energy(&duel, 0);
    for _ in 0..2 {
        aura(&mut duel, B, Element::Hydro);
        effect(
            &mut duel,
            catalog,
            A,
            &damage("Electro", 1, "OpponentActive"),
        );
    }

    assert_eq!((equipped, own_energy(&duel, 0)), (1, 2));
}

/// Aino with Hydro Barbara and Pyro Diluc.
const AINO: [u32; 3] = [1216, 1201, 1301];
const DUCKY: u32 = 112161;
const AGILE_SWITCH: u32 = 170;
const CREATIVE_GENIUS: u32 = 212161;
const MARK_OWN_EMPOWERMENT: &str =
    r#"{"type": "MarkCards", "marks": ["Empowerment"], "pick": "Random"}"#;

#[test]
fn aino_skill_deals_three_with_an_empowered_hand_card_and_stacks_agile_switch() {
    let catalog = pack!();
    let mut duel = table(catalog, AINO, FOES);

    let plain = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    b_passes(&mut duel, catalog);
    let card = duel.fields[A.index()].hand[0];
    duel.cards
        .get_mut(&card)
        .unwrap()
        .marks
        .insert(CardMark::Empowerment, 1);
    let empowered = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let switches = in_play(&duel, A, AGILE_SWITCH);

    assert_eq!((plain, empowered), (2, 3));
    assert_eq!(token(&duel, switches[0], TokenKey::LIFE), 2);
}

#[test]
fn aino_burst_summons_ducky_and_her_passive_feeds_it_or_her_once_a_round_on_empowerment() {
    let catalog = pack!();
    let mut duel = table(catalog, AINO, FOES);
    let mut alone = table(catalog, AINO, FOES);

    let burst = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let ducky = in_play(&duel, A, DUCKY)[0];
    let started = token(&duel, ducky, TokenKey::LIFE);
    for _ in 0..2 {
        effect(&mut duel, catalog, A, MARK_OWN_EMPOWERMENT);
    }

    effect(&mut alone, catalog, A, MARK_OWN_EMPOWERMENT);

    assert_eq!((burst, started), (2, 2));
    assert_eq!(token(&duel, ducky, TokenKey::LIFE), 3);
    assert_eq!(own_energy(&alone, 0), 1);
}

#[test]
fn the_burden_of_creative_genius_bursts_then_adds_two_to_a_reaction_and_empowers_a_card() {
    let catalog = pack!();
    let mut duel = table(catalog, AINO, FOES);
    let elsewhere = refused_on(&duel, catalog, CREATIVE_GENIUS, 1);
    charge_full(&mut duel, A, 0);

    equip(&mut duel, catalog, CREATIVE_GENIUS, 0);
    let equipped = (hp(&duel, B, 0), in_play(&duel, A, DUCKY).len());
    b_passes(&mut duel, catalog);
    let mut reactions = Vec::new();
    for _ in 0..2 {
        aura(&mut duel, B, Element::Electro);
        reactions.push(loss(
            &mut duel,
            catalog,
            A,
            &damage("Hydro", 1, "OpponentActive"),
        ));
    }

    assert!(elsewhere);
    assert_eq!(equipped, (FOE_HP - 2, 1));
    assert_eq!(reactions, [4, 2]);
    assert_eq!(hand_marks(&duel, A, CardMark::Empowerment), 1);
}

/// Lauma with Hydro Barbara and Pyro Diluc.
const LAUMA: [u32; 3] = [1711, 1201, 1301];
const FROSTGROVE_SANCTUARY: u32 = 117111;
const PALE_HYMN: u32 = 117112;
const O_LIPS: u32 = 217111;

#[test]
fn lauma_skill_spends_a_cost_reduction_for_a_sanctuary_dealing_two() {
    let catalog = pack!();
    let mut duel = table(catalog, LAUMA, FOES);

    let plain = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let sanctuary = in_play(&duel, A, FROSTGROVE_SANCTUARY)[0];
    let plain_counter = token(&duel, sanctuary, COUNTER);
    b_passes(&mut duel, catalog);
    let card = duel.fields[A.index()].hand[0];
    duel.cards
        .get_mut(&card)
        .unwrap()
        .marks
        .insert(CardMark::CostReduction, 1);
    skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let spent = hand_marks(&duel, A, CardMark::CostReduction);
    let counter = token(&duel, sanctuary, COUNTER);
    duel.apply(catalog, A, Operation::Pass, T0).unwrap();

    assert_eq!((plain, plain_counter), (1, 1));
    assert_eq!((spent, counter), (0, 2));
    assert_eq!(hp(&duel, B, 0), FOE_HP - 4);
}

#[test]
fn lauma_burst_reduces_three_cards_and_pale_hymn_adds_to_her_lunar_bloom() {
    let catalog = pack!();
    let mut duel = table(catalog, LAUMA, FOES);

    let burst = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let reduced = hand_marks(&duel, A, CardMark::CostReduction);
    let hymn = in_play(&duel, A, PALE_HYMN)[0];
    let started = token(&duel, hymn, TokenKey::LIFE);
    b_passes(&mut duel, catalog);
    aura(&mut duel, B, Element::Dendro);
    let bloom = loss(&mut duel, catalog, A, &damage("Hydro", 1, "OpponentActive"));
    let deck = &duel.fields[A.index()].deck;
    let deck_reduced = deck
        .iter()
        .filter(|card| mark_count(&duel, **card, CardMark::CostReduction) > 0)
        .count();

    assert_eq!((burst, reduced, started), (0, 3, 3));
    assert_eq!(bloom, 3);
    assert_eq!(hand_marks(&duel, A, CardMark::CostReduction), 4);
    assert_eq!(deck_reduced, 1);
    assert_eq!(token(&duel, hymn, TokenKey::LIFE), 2);
}

#[test]
fn o_lips_weave_me_songs_uses_lauma_skill_and_heals_the_most_hurt_once_a_round_on_bloom() {
    let catalog = pack!();
    let mut duel = table(catalog, LAUMA, FOES);
    let elsewhere = refused_on(&duel, catalog, O_LIPS, 1);

    equip(&mut duel, catalog, O_LIPS, 0);
    let equipped = (
        hp(&duel, B, 0),
        in_play(&duel, A, FROSTGROVE_SANCTUARY).len(),
    );
    b_passes(&mut duel, catalog);
    let hurt = character(&duel, A, 1);
    set_hp(&mut duel, hurt, 5);
    for _ in 0..2 {
        aura(&mut duel, B, Element::Dendro);
        effect(&mut duel, catalog, A, &damage("Hydro", 1, "OpponentActive"));
    }

    assert!(elsewhere);
    assert_eq!(equipped, (FOE_HP - 1, 1));
    assert_eq!(hp(&duel, A, 1), 7);
}

/// Nefer with Hydro Barbara and Pyro Diluc.
const NEFER: [u32; 3] = [1712, 1201, 1301];
const SEEDS_OF_DECEIT: u32 = 117121;
const VICTORY_FLOWS: u32 = 217121;

#[test]
fn nefer_skill_guards_her_with_res_and_reduces_three_seeds_before_her_next_action() {
    let catalog = pack!();
    let mut duel = table(catalog, NEFER, FOES);
    let seeds: Vec<CardGuid> = (0..4)
        .map(|_| hand(&mut duel, A, SEEDS_OF_DECEIT))
        .collect();
    let reduced = |duel: &Duel| -> usize {
        seeds
            .iter()
            .filter(|card| mark_count(duel, **card, CardMark::CostReduction) > 0)
            .count()
    };

    let skill = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let waiting = reduced(&duel);
    b_passes(&mut duel, catalog);
    let opened = reduced(&duel);
    let guarded = loss(
        &mut duel,
        catalog,
        B,
        &damage("Physical", 3, "OpponentActive"),
    );

    assert_eq!((skill, waiting, opened), (1, 0, 3));
    assert_eq!(guarded, 2);
}

#[test]
fn nefer_burst_deals_one_more_for_each_seed_in_hand_up_to_two() {
    let catalog = pack!();

    let losses: Vec<u32> = (0..4)
        .map(|seeds| {
            let mut duel = table(catalog, NEFER, FOES);
            for _ in 0..seeds {
                hand(&mut duel, A, SEEDS_OF_DECEIT);
            }

            skill_loss(&mut duel, catalog, SkillTag::Burst)
        })
        .collect();

    assert_eq!(losses, [4, 5, 6, 6]);
}

#[test]
fn nefers_passive_makes_seeds_twice_a_round_on_lunar_bloom_which_play_phantasm_performance() {
    let catalog = pack!();
    let mut duel = table(catalog, NEFER, FOES);

    for _ in 0..3 {
        aura(&mut duel, B, Element::Dendro);
        effect(&mut duel, catalog, A, &damage("Hydro", 1, "OpponentActive"));
    }

    let made = held(&duel, A, SEEDS_OF_DECEIT);
    let before = hp(&duel, B, 0);
    play(&mut duel, catalog, A, made[0], &[]);

    assert_eq!(made.len(), 2);
    assert_eq!(before - hp(&duel, B, 0), 4);
    assert_eq!(own_energy(&duel, 0), 0);
}

#[test]
fn victory_flows_seeds_the_deck_and_reduces_every_seed_again_after_phantasm_performance() {
    let catalog = pack!();
    let mut duel = table(catalog, NEFER, FOES);
    let elsewhere = refused_on(&duel, catalog, VICTORY_FLOWS, 1);
    let stacks = |duel: &Duel| -> Vec<u32> {
        let deck = &duel.fields[A.index()].deck;
        deck.iter()
            .filter(|card| duel.cards[*card].id == CardId(SEEDS_OF_DECEIT))
            .map(|card| mark_count(duel, *card, CardMark::CostReduction))
            .collect()
    };

    equip(&mut duel, catalog, VICTORY_FLOWS, 0);
    let seeded = stacks(&duel);
    let seed = hand(&mut duel, A, SEEDS_OF_DECEIT);
    let before = hand_size(&duel, A);
    play(&mut duel, catalog, A, seed, &[]);

    assert!(elsewhere);
    assert_eq!(seeded, [1, 1, 1]);
    assert_eq!(hand_size(&duel, A), before);
    assert_eq!(stacks(&duel), [2, 2, 2]);
}

/// Jahoda with Hydro Barbara and Pyro Diluc.
const JAHODA: [u32; 3] = [1516, 1201, 1301];
const FLASK: u32 = 115161;
const FLASK_PYRO: u32 = 115162;
const ROBOTS: u32 = 115166;
const BACKSTREET_GUILE: u32 = 215161;

#[test]
fn jahoda_starts_with_a_flask_and_her_skill_switches_out_and_reduces_or_makes_flasks() {
    let catalog = pack!();
    let mut duel = table(catalog, JAHODA, FOES);
    let mut empty = table(catalog, JAHODA, FOES);
    let started = held(&duel, A, FLASK);
    empty.fields[A.index()]
        .hand
        .retain(|card| !started.contains(card));

    let skill = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let switched = duel.active(A) == Some(character(&duel, A, 1));
    let reduced = mark_count(&duel, started[0], CardMark::CostReduction);
    skill_loss(&mut empty, catalog, SkillTag::Elemental);
    let made = held(&empty, A, FLASK);

    assert_eq!(started.len(), 1);
    assert_eq!((skill, switched, reduced), (2, true, 1));
    assert_eq!(in_play(&duel, A, AGILE_SWITCH).len(), 1);
    assert_eq!(made.len(), 1);
    assert_eq!(mark_count(&empty, made[0], CardMark::CostReduction), 0);
}

#[test]
fn the_flask_takes_the_opposing_element_as_jahoda_switches_in_and_hits_twice() {
    let catalog = pack!();
    let mut duel = table(catalog, [1201, 1516, 1301], FOES);
    let flask = held(&duel, A, FLASK)[0];
    aura(&mut duel, B, Element::Pyro);

    switch_to(&mut duel, catalog, 1);
    let turned = duel.cards[&flask].id;
    b_passes(&mut duel, catalog);
    let before = hp(&duel, B, 0);
    play(&mut duel, catalog, A, flask, &[]);

    assert_eq!(turned, CardId(FLASK_PYRO));
    assert_eq!(before - hp(&duel, B, 0), 3);
}

#[test]
fn jahodas_burst_leaves_robots_that_hit_with_the_active_element_and_heal_the_most_hurt() {
    let catalog = pack!();
    let mut duel = table(catalog, JAHODA, FOES);

    let burst = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let robots = in_play(&duel, A, ROBOTS)[0];
    let hurt = character(&duel, A, 2);
    set_hp(&mut duel, hurt, 4);
    next_round(&mut duel, catalog);

    assert_eq!(burst, 3);
    assert_eq!(hp(&duel, B, 0), FOE_HP - 4);
    assert_eq!(hp(&duel, A, 2), 6);
    assert_eq!(token(&duel, robots, TokenKey::LIFE), 1);
}

#[test]
fn jahodas_passive_reduces_her_flasks_twice_a_round_after_a_swirl() {
    let catalog = pack!();
    let mut duel = table(catalog, JAHODA, FOES);
    let flask = held(&duel, A, FLASK)[0];

    for _ in 0..3 {
        aura(&mut duel, B, Element::Pyro);
        effect(&mut duel, catalog, A, &damage("Anemo", 1, "OpponentActive"));
    }

    assert_eq!(mark_count(&duel, flask, CardMark::CostReduction), 2);
}

#[test]
fn backstreet_guile_copies_two_opposing_cards_once_a_round_as_jahoda_switches_in() {
    let catalog = pack!();
    let mut duel = table(catalog, JAHODA, FOES);
    let elsewhere = refused_on(&duel, catalog, BACKSTREET_GUILE, 1);
    for _ in 0..4 {
        hand(&mut duel, B, FILLER);
    }

    equip(&mut duel, catalog, BACKSTREET_GUILE, 0);
    b_passes(&mut duel, catalog);
    let before = hand_size(&duel, A);
    switch_to(&mut duel, catalog, 0);
    let copied = hand_size(&duel, A) - before;
    switch_to(&mut duel, catalog, 1);
    switch_to(&mut duel, catalog, 0);

    assert!(elsewhere);
    assert_eq!(copied, 2);
    assert_eq!(hand_size(&duel, A), before + 2);
}

/// Iansan with Hydro Barbara and Pyro Diluc.
const IANSAN: [u32; 3] = [1414, 1201, 1301];
const IANSAN_BLESSING: u32 = 114141;
const KINETIC_ENERGY_SCALE: u32 = 114142;
const TEACHINGS_OF_PLENTY: u32 = 214141;
const AGILE_SWITCH_STACKS: u32 = 170;
/// Varesa's Guardian Vent: Volcano Kablam, a status preparing a skill.
const VOLCANO_KABLAM_PREPARING: u32 = 114153;

/// Puts A's active character in Iansan's Nightsoul's Blessing at `points`.
fn iansan_blessing(duel: &mut Duel, catalog: &CardCatalog, points: i32) -> CardGuid {
    let blessing = create(
        duel,
        catalog,
        A,
        IANSAN_BLESSING,
        Place::Status { on: Target::Active },
    );
    let tokens = &mut duel.cards.get_mut(&blessing).unwrap().tokens;
    tokens.insert(TokenKey::NYX_VALUE, points);

    blessing
}

fn switch_by_effect(duel: &mut Duel, catalog: &CardCatalog) {
    effect(
        duel,
        catalog,
        A,
        r#"{"type": "ChangeOnstage", "to": "Next"}"#,
    );
}

#[test]
fn iansans_skill_enters_nightsoul_with_an_agile_switch_and_her_burst_makes_a_scale() {
    let catalog = pack!();
    let mut duel = table(catalog, IANSAN, FOES);

    let skill = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let points = nightsoul(&duel, IANSAN_BLESSING);
    let switches = in_play(&duel, A, AGILE_SWITCH_STACKS);
    b_passes(&mut duel, catalog);
    let burst = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let scale = in_play(&duel, A, KINETIC_ENERGY_SCALE);

    assert_eq!((skill, points), (2, 1));
    assert_eq!(token(&duel, switches[0], TokenKey::LIFE), 1);
    assert_eq!((burst, nightsoul(&duel, IANSAN_BLESSING)), (2, 2));
    assert_eq!(token(&duel, scale[0], TokenKey::LIFE), 2);
}

#[test]
fn kinetic_energy_scale_adds_two_spending_a_usage_or_iansans_point_while_she_is_in_nightsoul() {
    let catalog = pack!();
    let mut duel = table(catalog, IANSAN, FOES);
    let combat = Place::CombatStatus { side: Side::Own };
    let scale = create(&mut duel, catalog, A, KINETIC_ENERGY_SCALE, combat);
    let hit = damage("Physical", 1, "OpponentActive");

    let plain = loss(&mut duel, catalog, A, &hit);
    let usages = token(&duel, scale, TokenKey::LIFE);
    iansan_blessing(&mut duel, catalog, 2);
    let blessed = loss(&mut duel, catalog, A, &hit);

    assert_eq!((plain, usages), (3, 1));
    assert_eq!(blessed, 3);
    assert_eq!(token(&duel, scale, TokenKey::LIFE), 1);
    assert_eq!(nightsoul(&duel, IANSAN_BLESSING), 1);
}

#[test]
fn caloric_balancing_plan_gains_a_point_on_a_prepare_then_heals_the_most_hurt() {
    let catalog = pack!();
    let mut duel = table(catalog, IANSAN, FOES);
    iansan_blessing(&mut duel, catalog, 1);
    set_own_hp(&mut duel, [11, 8, 4]);
    let on = |slot| Place::Status { on: Target::OwnCharacter(CardId(IANSAN[slot])) };

    create(&mut duel, catalog, A, VOLCANO_KABLAM_PREPARING, on(1));
    let gained = nightsoul(&duel, IANSAN_BLESSING);
    create(&mut duel, catalog, A, VOLCANO_KABLAM_PREPARING, on(2));

    assert_eq!(gained, 2);
    assert_eq!(nightsoul(&duel, IANSAN_BLESSING), 2);
    assert_eq!(own_hp(&duel), [11, 8, 5]);
}

#[test]
fn caloric_balancing_plan_acts_every_second_switch_three_times_a_round_in_nightsoul_only() {
    let catalog = pack!();
    let mut duel = table(catalog, IANSAN, FOES);
    let mut outside = table(catalog, IANSAN, FOES);
    iansan_blessing(&mut duel, catalog, 1);
    set_own_hp(&mut duel, [11, 4, 4]);

    switch_by_effect(&mut duel, catalog);
    let once = nightsoul(&duel, IANSAN_BLESSING);
    switch_by_effect(&mut duel, catalog);
    let twice = nightsoul(&duel, IANSAN_BLESSING);
    for _ in 0..6 {
        switch_by_effect(&mut duel, catalog);
    }

    for _ in 0..2 {
        switch_by_effect(&mut outside, catalog);
    }

    assert_eq!((once, twice), (1, 2));
    assert_eq!(own_hp(&duel), [11, 6, 4]);
    assert_eq!(in_play(&outside, A, IANSAN_BLESSING), []);
}

#[test]
fn teachings_of_the_collective_of_plenty_bursts_on_equip_and_its_scale_starts_with_three() {
    let catalog = pack!();
    let mut duel = table(catalog, IANSAN, FOES);
    let elsewhere = refused_on(&duel, catalog, TEACHINGS_OF_PLENTY, 1);
    charge_full(&mut duel, A, 0);

    equip(&mut duel, catalog, TEACHINGS_OF_PLENTY, 0);
    let scale = in_play(&duel, A, KINETIC_ENERGY_SCALE);

    assert!(elsewhere);
    assert_eq!(hp(&duel, B, 0), FOE_HP - 2);
    assert_eq!(token(&duel, scale[0], TokenKey::LIFE), 3);
}

/// Varesa with Hydro Barbara and Pyro Diluc.
const VARESA: [u32; 3] = [1415, 1201, 1301];
const VARESA_BLESSING: u32 = 114151;
const APEX_DRIVE: u32 = 114152;
const SUDDEN_ONRUSH: u32 = 114154;
const HERO_OF_JUSTICE: u32 = 214151;

fn forget_switches(duel: &mut Duel) {
    duel.fields[A.index()].round_vars.switched_in.clear();
}

#[test]
fn varesas_normal_attack_deals_two_and_enters_nightsoul_only_as_a_plunging_attack() {
    let catalog = pack!();
    let mut duel = table(catalog, VARESA, FOES);
    forget_switches(&mut duel);

    let plain = skill_loss(&mut duel, catalog, SkillTag::Normal);
    let entered = in_play(&duel, A, VARESA_BLESSING).len();
    b_passes(&mut duel, catalog);
    let active = character(&duel, A, 0);
    duel.fields[A.index()].round_vars.switched_in.insert(active);
    let plunging = skill_loss(&mut duel, catalog, SkillTag::Normal);

    assert_eq!((plain, entered), (1, 0));
    assert_eq!(plunging, 2);
    assert_eq!(nightsoul(&duel, VARESA_BLESSING), 1);
}

#[test]
fn varesas_skill_switches_out_and_sudden_onrush_switches_her_back_as_the_next_turn_opens() {
    let catalog = pack!();
    let mut duel = table(catalog, VARESA, FOES);
    let varesa = character(&duel, A, 0);

    let skill = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let away = duel.active(A).unwrap();
    let rushing = in_play(&duel, A, SUDDEN_ONRUSH).len();
    b_passes(&mut duel, catalog);

    assert_eq!((skill, rushing), (2, 1));
    assert_eq!(away, character(&duel, A, 1));
    assert_eq!(nightsoul(&duel, VARESA_BLESSING), 1);
    assert_eq!(duel.active(A), Some(varesa));
    assert_eq!(in_play(&duel, A, SUDDEN_ONRUSH), []);
}

#[test]
fn apex_drive_prepares_volcano_kablam_when_varesa_switches_in_and_it_deals_three() {
    let catalog = pack!();
    let mut duel = table(catalog, VARESA, FOES);

    let burst = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let driven = in_play(&duel, A, APEX_DRIVE).len();
    b_passes(&mut duel, catalog);
    switch_to(&mut duel, catalog, 1);
    switch_to(&mut duel, catalog, 0);

    assert_eq!((burst, driven), (3, 1));
    assert_eq!(in_play(&duel, A, APEX_DRIVE), []);
    assert_eq!(in_play(&duel, A, VOLCANO_KABLAM_PREPARING), []);
    assert_eq!(hp(&duel, B, 0), FOE_HP - 6);
}

#[test]
fn tag_team_triple_jump_trades_two_points_for_apex_drive_and_the_talent_charges_and_adds() {
    let catalog = pack!();
    let mut duel = table(catalog, VARESA, FOES);
    let mut bare = table(catalog, VARESA, FOES);
    for duel in [&mut duel, &mut bare] {
        forget_switches(duel);
        let blessing = create(
            duel,
            catalog,
            A,
            VARESA_BLESSING,
            Place::Status { on: Target::Active },
        );
        duel.cards
            .get_mut(&blessing)
            .unwrap()
            .tokens
            .insert(TokenKey::NYX_VALUE, 2);
    }

    equip(&mut duel, catalog, HERO_OF_JUSTICE, 0);

    attack(&mut duel, catalog, A, SkillTag::Normal);
    attack(&mut bare, catalog, A, SkillTag::Normal);
    let charged = own_energy(&duel, 0);
    b_passes(&mut duel, catalog);
    let burst = skill_loss(&mut duel, catalog, SkillTag::Burst);

    assert_eq!(in_play(&bare, A, VARESA_BLESSING), []);
    assert_eq!(in_play(&bare, A, APEX_DRIVE).len(), 1);
    assert_eq!((own_energy(&bare, 0), charged), (1, 2));
    assert_eq!(burst, 4);
}

/// Gaming with Hydro Barbara and Pyro Diluc.
const GAMING: [u32; 3] = [1316, 1201, 1301];
const WUSHOU_ARTS: u32 = 113161;
const SUANNI_MAN_CHAI: u32 = 113162;
const BRINGER_OF_BLESSING: u32 = 213161;

#[test]
fn gamings_skill_switches_out_and_wushou_arts_strikes_for_two_when_he_is_active_again() {
    let catalog = pack!();
    let mut duel = table(catalog, GAMING, FOES);

    let skill = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let away = duel.active(A) == Some(character(&duel, A, 1));
    let armed = in_play(&duel, A, WUSHOU_ARTS).len();
    b_passes(&mut duel, catalog);
    switch_to(&mut duel, catalog, 0);

    assert_eq!((skill, armed), (1, 1));
    assert!(away);
    assert_eq!(hp(&duel, B, 0), FOE_HP - 3);
    assert_eq!(in_play(&duel, A, WUSHOU_ARTS), []);
}

#[test]
fn suanni_man_chai_cuts_and_adds_to_his_skill_piercing_him_from_five_hp_else_using_a_usage() {
    let catalog = pack!();
    let mut duel = table(catalog, GAMING, FOES);
    let mut weak = table(catalog, GAMING, FOES);
    let on = Place::Status { on: Target::Active };
    let chai = create(&mut duel, catalog, A, SUANNI_MAN_CHAI, on);
    let weak_chai = create(&mut weak, catalog, A, SUANNI_MAN_CHAI, on);
    set_own_hp(&mut weak, [4, 10, 10]);

    let before = dice(&duel, A);
    let skill = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let spent = before - dice(&duel, A);
    attack(&mut weak, catalog, A, SkillTag::Elemental);

    assert_eq!((skill, spent), (2, 2));
    assert_eq!(
        (hp(&duel, A, 0), token(&duel, chai, TokenKey::LIFE)),
        (9, 2)
    );
    assert_eq!(
        (hp(&weak, A, 0), token(&weak, weak_chai, TokenKey::LIFE)),
        (4, 1)
    );
}

#[test]
fn suanni_gilded_dance_deals_two_and_attaches_man_chai_with_two_usages() {
    let catalog = pack!();
    let mut duel = table(catalog, GAMING, FOES);

    let burst = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let chai = in_play(&duel, A, SUANNI_MAN_CHAI);

    assert_eq!(burst, 2);
    assert_eq!(token(&duel, chai[0], TokenKey::LIFE), 2);
}

#[test]
fn bringer_of_blessing_bursts_on_equip_adds_one_to_a_plunge_and_heals_two_on_his_skill() {
    let catalog = pack!();
    let mut duel = table(catalog, GAMING, FOES);
    let elsewhere = refused_on(&duel, catalog, BRINGER_OF_BLESSING, 1);
    charge_full(&mut duel, A, 0);

    equip(&mut duel, catalog, BRINGER_OF_BLESSING, 0);
    let burst = FOE_HP - hp(&duel, B, 0);
    b_passes(&mut duel, catalog);
    let active = character(&duel, A, 0);
    duel.fields[A.index()].round_vars.switched_in.insert(active);
    let plunge = skill_loss(&mut duel, catalog, SkillTag::Normal);
    set_own_hp(&mut duel, [3, 10, 10]);
    attack(&mut duel, catalog, A, SkillTag::Elemental);

    assert!(elsewhere);
    assert_eq!((burst, plunge), (2, 3));
    // The card equipped first heals to 5, then 113162 sees 5 HP and pierces 1.
    assert_eq!(hp(&duel, A, 0), 4);
}

/// Mika with Hydro Barbara and Pyro Diluc.
const MIKA: [u32; 3] = [1117, 1201, 1301];
const SOULWIND: u32 = 111171;
const EAGLEPLUME_EXPERIENCE: u32 = 111172;
const SUPPRESSIVE_BARRAGE: u32 = 111173;
const DETECTOR: u32 = 111174;
const EAGLEPLUME_ENCOMIUM: u32 = 111176;
const COMPANIONS_COUNSEL: u32 = 211171;

#[test]
fn soulwind_leaves_the_attacker_a_normal_attack_two_cheaper_on_any_later_turn() {
    let catalog = pack!();
    let mut duel = table(catalog, MIKA, FOES);

    let skill = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let made = in_play(&duel, A, SOULWIND).len();
    b_passes(&mut duel, catalog);
    let first = skill_cost(&mut duel, catalog, A, SkillTag::Normal);
    let detected = in_play(&duel, A, DETECTOR).len();
    a_ends_round(&mut duel, catalog);
    if matches!(duel.awaiting(), Awaiting::Action { who: B }) {
        b_passes(&mut duel, catalog);
    }

    let later = skill_cost(&mut duel, catalog, A, SkillTag::Normal);

    assert_eq!((skill, made), (2, 1));
    assert_eq!((first, detected), (3, 1));
    assert_eq!(in_play(&duel, A, SOULWIND), []);
    assert_eq!(later, 1);
    assert_eq!(in_play(&duel, A, DETECTOR), []);
}

#[test]
fn skyfeather_song_heals_all_then_its_eagleplumes_cut_and_heal_normal_attacks() {
    let catalog = pack!();
    let mut duel = table(catalog, MIKA, FOES);
    set_own_hp(&mut duel, [5, 5, 5]);

    attack(&mut duel, catalog, A, SkillTag::Burst);
    let healed = own_hp(&duel);
    b_passes(&mut duel, catalog);
    let cost = skill_cost(&mut duel, catalog, A, SkillTag::Normal);

    assert_eq!(healed, [6, 6, 6]);
    assert_eq!(cost, 2);
    assert_eq!(own_hp(&duel), [7, 6, 6]);
    let experience = in_play(&duel, A, EAGLEPLUME_EXPERIENCE);
    let encomium = in_play(&duel, A, EAGLEPLUME_ENCOMIUM);
    assert_eq!(token(&duel, experience[0], TokenKey::LIFE), 1);
    assert_eq!(token(&duel, encomium[0], TokenKey::LIFE), 1);
}

#[test]
fn suppressive_barrage_adds_one_to_the_next_physical_hit_after_each_skill_twice_a_round() {
    let catalog = pack!();
    let mut duel = table(catalog, MIKA, FOES);
    let hit = damage("Physical", 1, "OpponentActive");

    attack(&mut duel, catalog, A, SkillTag::Elemental);
    let cryo = loss(&mut duel, catalog, A, &damage("Cryo", 1, "OpponentActive"));
    let boosted = loss(&mut duel, catalog, A, &hit);
    let plain = loss(&mut duel, catalog, A, &hit);
    b_passes(&mut duel, catalog);
    let first = skill_loss(&mut duel, catalog, SkillTag::Normal);
    let second = skill_loss(&mut duel, catalog, SkillTag::Normal);
    let after = loss(&mut duel, catalog, A, &hit);

    assert_eq!((cryo, boosted, plain), (1, 2, 1));
    assert_eq!((first, second, after), (2, 3, 1));
    assert_eq!(in_play(&duel, A, SUPPRESSIVE_BARRAGE), []);
}

#[test]
fn companions_counsel_uses_starfrost_swirl_and_soulwind_adds_two_to_that_next_normal_attack() {
    let catalog = pack!();
    let mut duel = table(catalog, MIKA, FOES);
    let elsewhere = refused_on(&duel, catalog, COMPANIONS_COUNSEL, 1);

    equip(&mut duel, catalog, COMPANIONS_COUNSEL, 0);
    let skill = FOE_HP - hp(&duel, B, 0);
    b_passes(&mut duel, catalog);
    let first = skill_loss(&mut duel, catalog, SkillTag::Normal);
    let second = skill_loss(&mut duel, catalog, SkillTag::Normal);

    assert!(elsewhere);
    assert_eq!(skill, 2);
    assert_eq!((first, second), (3, 5));
}

/// Varka with Hydro Barbara and Pyro Diluc.
const VARKA: [u32; 3] = [1517, 1201, 1301];
const STURM_UND_DRANG: u32 = 115171;
const WINDBOUND_EXECUTION: u32 = 115172;
const FOUR_WINDS_ASCENSION: u32 = 115173;
const AZURE_DEVOUR: u32 = 115174;
const FOUR_WINDS_IN_EFFECT: u32 = 115175;
const AZURE_DEVOUR_IN_EFFECT: u32 = 115176;
const FREEDOM_OF_SONG: u32 = 215171;
const DAWNS_RETURN: u32 = 215172;

#[test]
fn windbound_execution_infuses_pyro_and_sturm_und_drang_adds_anemo_and_a_card_on_two_attacks() {
    let catalog = pack!();
    let mut duel = table(catalog, VARKA, FOES);

    let skill = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let attached = in_play(&duel, A, STURM_UND_DRANG).len();
    b_passes(&mut duel, catalog);
    let first = skill_loss(&mut duel, catalog, SkillTag::Normal);
    let swirled = hp(&duel, B, 1);
    let none_yet = held(&duel, A, WINDBOUND_EXECUTION).len();
    attack(&mut duel, catalog, A, SkillTag::Normal);

    assert_eq!((skill, attached), (1, 1));
    assert_eq!((first, swirled, none_yet), (3, FOE_HP - 1, 0));
    assert_eq!(held(&duel, A, WINDBOUND_EXECUTION).len(), 1);
}

#[test]
fn northwind_avatar_deals_three_of_the_party_element_then_two_anemo() {
    let catalog = pack!();
    let mut duel = table(catalog, VARKA, FOES);

    let burst = skill_loss(&mut duel, catalog, SkillTag::Burst);

    assert_eq!(burst, 5);
    assert_eq!(hp(&duel, B, 1), FOE_HP - 1);
}

#[test]
fn windbound_execution_selects_four_winds_ascension_which_strikes_six_next_round() {
    let catalog = pack!();
    let mut duel = table(catalog, VARKA, FOES);
    let varka = character(&duel, A, 0);
    switch_to(&mut duel, catalog, 1);
    b_passes(&mut duel, catalog);

    let card = hand(&mut duel, A, WINDBOUND_EXECUTION);
    play(&mut duel, catalog, A, card, &[]);
    let offer = offered(&duel);
    pick_card(&mut duel, catalog, A, FOUR_WINDS_ASCENSION);
    let waiting = in_play(&duel, A, FOUR_WINDS_IN_EFFECT).len();
    let before = hp(&duel, B, 0);
    duel.apply(catalog, A, Operation::Pass, T0).unwrap();
    for who in [A, B] {
        if duel.awaiting().waits_for(who) {
            let reroll = Operation::Reroll { dice: Vec::new() };
            duel.apply(catalog, who, reroll, T0).unwrap();
        }
    }

    let rolled = dice(&duel, A);
    let switched = duel.active(A);
    b_passes(&mut duel, catalog);

    assert_eq!(offer, [FOUR_WINDS_ASCENSION, AZURE_DEVOUR]);
    assert_eq!(waiting, 1);
    assert_eq!(in_play(&duel, A, FOUR_WINDS_ASCENSION), []);
    assert_eq!((rolled, switched), (7, Some(varka)));
    assert_eq!(before - hp(&duel, B, 0), 6);
    assert_eq!(in_play(&duel, A, FOUR_WINDS_IN_EFFECT), []);
}

#[test]
fn azure_devour_takes_an_own_aura_as_infusion_and_strikes_twice_next_round() {
    let catalog = pack!();
    let mut duel = table(catalog, VARKA, FOES);

    let card = hand(&mut duel, A, WINDBOUND_EXECUTION);
    play(&mut duel, catalog, A, card, &[]);
    pick_card(&mut duel, catalog, A, AZURE_DEVOUR);
    aura(&mut duel, A, Element::Hydro);
    let before = hp(&duel, B, 0);
    pass_round(catalog, &mut duel);
    let removed = in_play(&duel, A, AZURE_DEVOUR_IN_EFFECT).is_empty();
    if matches!(duel.awaiting(), Awaiting::Action { who: B }) {
        b_passes(&mut duel, catalog);
    }

    assert!(removed);
    assert_eq!(before - hp(&duel, B, 0), 4);
    let foe = duel.character(character(&duel, B, 0)).unwrap();
    assert!(foe.aura.elements().contains(&Element::Hydro));
}

#[test]
fn freedom_of_song_uses_windbound_execution_and_a_swirl_adds_one_to_the_next_anemo_and_its_element()
{
    let catalog = pack!();
    let mut duel = table(catalog, VARKA, FOES);
    let elsewhere = refused_on(&duel, catalog, FREEDOM_OF_SONG, 1);

    equip(&mut duel, catalog, FREEDOM_OF_SONG, 0);
    let skill = FOE_HP - hp(&duel, B, 0);
    aura(&mut duel, B, Element::Pyro);
    effect(&mut duel, catalog, A, &damage("Anemo", 1, "OpponentActive"));
    let anemo = loss(&mut duel, catalog, A, &damage("Anemo", 1, "OpponentActive"));
    let pyro = loss(&mut duel, catalog, A, &damage("Pyro", 1, "OpponentActive"));
    let plain = loss(&mut duel, catalog, A, &damage("Anemo", 1, "OpponentActive"));

    assert!(elsewhere);
    assert_eq!(skill, 1);
    assert_eq!((anemo, pyro, plain), (2, 2, 1));
}

#[test]
fn dawns_return_creates_windbound_execution_and_reduces_one_after_each_normal_attack() {
    let catalog = pack!();
    let mut duel = table(catalog, VARKA, FOES);

    equip(&mut duel, catalog, DAWNS_RETURN, 0);
    let made = held(&duel, A, WINDBOUND_EXECUTION);
    attack(&mut duel, catalog, A, SkillTag::Normal);

    assert_eq!(made.len(), 1);
    assert_eq!(mark_count(&duel, made[0], CardMark::CostReduction), 1);
}

const CRYO_HYPOSTASIS: [u32; 3] = [2103, 1301, 1101];
const OVERWHELMING_ICE: u32 = 121031;
const PIERCING_ICERIDGE: u32 = 121033;
const CRYO_CRYSTAL_CORE: u32 = 121034;
const SHEER_COLD: u32 = 121022;
const STERNFROST_PRISM: u32 = 221031;
const WICKED_TORRENTS: [u32; 3] = [2203, 1301, 1101];
const WATERY_REBIRTH: u32 = 122031;
const RIPPLING_BLADES: u32 = 122032;
const CURSE_OF_THE_UNDERCURRENT: u32 = 122033;
const SURGING_UNDERCURRENT: u32 = 222031;
const HYDRO_HYPOSTASIS: [u32; 3] = [2208, 1301, 1101];
const HYDRO_CRYSTAL_CORE: u32 = 122081;
const WATER_DROPLET: u32 = 122082;
const SWELLING_TORRENT: u32 = 122083;
const ELECTRO_CICIN_MAGE: [u32; 3] = [2404, 1301, 1101];
const ELECTRO_CICIN: u32 = 124041;
const ELECTRO_CICIN_WARD: u32 = 124042;
const SURGING_THUNDER: u32 = 124043;
const ELECTRO_CICINS_GLEAM: u32 = 224041;
const DVALIN: [u32; 3] = [2502, 1301, 1101];
const TOTAL_COLLAPSE: u32 = 125021;
const DVALINS_CLEANSING: SkillId = SkillId(25023);
const RENDING_VORTEX: u32 = 225021;
const GOLDEN_WOLFLORD: [u32; 3] = [2603, 1301, 1101];
const GOLDEN_CORROSION: u32 = 126031;
const RIFTHOUND_SKULL: u32 = 126032;
const BEASTLY_CORROSION: u32 = 226031;
const LETHAL: &str = r#"{"type": "Damage", "element": "Physical", "amount": 20,
    "target": "OpponentActive"}"#;

fn holder(duel: &Duel, card: CardGuid) -> Option<CardGuid> {
    duel.cards[&card].attached_to
}

#[test]
fn the_gcg81_monster_slice_is_playable() {
    let catalog = pack!();
    let cards = [
        2103,
        STERNFROST_PRISM,
        2203,
        SURGING_UNDERCURRENT,
        2208,
        2404,
        ELECTRO_CICINS_GLEAM,
        2502,
        RENDING_VORTEX,
        2603,
        BEASTLY_CORROSION,
    ];

    let unplayable: Vec<u32> = cards
        .into_iter()
        .filter(|id| !catalog.is_playable(CardId(*id)))
        .collect();

    assert_eq!(unplayable, Vec::<u32>::new());
}

#[test]
fn ice_ring_waltz_arms_a_piercing_normal_attack_and_the_burst_summons_piercing_iceridge() {
    let catalog = pack!();
    let mut duel = table(catalog, CRYO_HYPOSTASIS, FOES);

    let waltz = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let armed = in_play(&duel, A, OVERWHELMING_ICE).len();
    b_passes(&mut duel, catalog);
    let shot = skill_loss(&mut duel, catalog, SkillTag::Normal);
    let pierced = FOE_HP - hp(&duel, B, 1);
    let burst = skill_loss(&mut duel, catalog, SkillTag::Burst);

    assert_eq!((waltz, armed), (3, 1));
    assert_eq!((shot, pierced), (1, 1));
    assert_eq!(in_play(&duel, A, OVERWHELMING_ICE), []);
    assert_eq!((burst, FOE_HP - hp(&duel, B, 1)), (2, 2));
    assert_eq!(in_play(&duel, A, PIERCING_ICERIDGE).len(), 1);
}

#[test]
fn cryo_crystal_core_saves_at_one_and_sternfrost_prism_restores_it_and_chills_the_foe() {
    let catalog = pack!();
    let mut duel = table(catalog, CRYO_HYPOSTASIS, FOES);
    let cored = in_play(&duel, A, CRYO_CRYSTAL_CORE).len();

    effect(&mut duel, catalog, B, LETHAL);
    let saved = (hp(&duel, A, 0), in_play(&duel, A, CRYO_CRYSTAL_CORE).len());
    equip(&mut duel, catalog, STERNFROST_PRISM, 0);
    let restored = in_play(&duel, A, CRYO_CRYSTAL_CORE).len();
    effect(&mut duel, catalog, B, LETHAL);
    let chilled = in_play(&duel, B, SHEER_COLD).len();
    let before = hp(&duel, B, 0);
    next_round(&mut duel, catalog);

    assert_eq!((cored, saved, restored), (1, (1, 0), 1));
    assert_eq!((hp(&duel, A, 0), chilled), (1, 1));
    assert_eq!(before - hp(&duel, B, 0), 1);
    assert_eq!(in_play(&duel, B, SHEER_COLD), []);
}

#[test]
fn vortex_edge_prepares_rippling_blades_for_the_next_turn() {
    let catalog = pack!();
    let mut duel = table(catalog, WICKED_TORRENTS, FOES);

    let edge = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let prepared = in_play(&duel, A, RIPPLING_BLADES).len();
    b_passes(&mut duel, catalog);

    assert_eq!((edge, prepared), (1, 1));
    assert_eq!(FOE_HP - hp(&duel, B, 0), 2);
    assert_eq!(in_play(&duel, A, RIPPLING_BLADES), []);
}

#[test]
fn torrential_shock_curses_the_foes_next_two_elemental_skills_with_one_more_die() {
    let catalog = pack!();
    let mut duel = table(catalog, WICKED_TORRENTS, FOES);

    let shock = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let first = skill_cost(&mut duel, catalog, B, SkillTag::Elemental);
    duel.apply(catalog, A, Operation::Pass, T0).unwrap();
    let second = skill_cost(&mut duel, catalog, B, SkillTag::Elemental);
    let cursed = in_play(&duel, B, CURSE_OF_THE_UNDERCURRENT).len();
    let third = skill_cost(&mut duel, catalog, B, SkillTag::Elemental);

    assert_eq!(shock, 3);
    assert_eq!((first, second, cursed, third), (4, 4, 0, 3));
}

#[test]
fn watery_rebirth_saves_at_four_then_physical_hits_turn_hydro_with_one_more() {
    let catalog = pack!();
    let mut duel = table(catalog, WICKED_TORRENTS, FOES);
    let mut reborn_first = table(catalog, WICKED_TORRENTS, FOES);

    equip(&mut duel, catalog, SURGING_UNDERCURRENT, 0);
    let early = in_play(&duel, B, CURSE_OF_THE_UNDERCURRENT).len();
    effect(&mut duel, catalog, B, LETHAL);
    let reborn = (hp(&duel, A, 0), in_play(&duel, A, WATERY_REBIRTH).len());
    let rebirth_curse = in_play(&duel, B, CURSE_OF_THE_UNDERCURRENT).len();
    let slash = skill_loss(&mut duel, catalog, SkillTag::Normal);
    effect(&mut reborn_first, catalog, B, LETHAL);
    equip(&mut reborn_first, catalog, SURGING_UNDERCURRENT, 0);

    assert_eq!((early, reborn, rebirth_curse), (0, (4, 0), 1));
    assert_eq!(slash, 3);
    assert_eq!(
        duel.character(character(&duel, B, 0))
            .unwrap()
            .aura
            .elements(),
        [Element::Hydro]
    );
    assert_eq!(
        in_play(&reborn_first, B, CURSE_OF_THE_UNDERCURRENT).len(),
        1
    );
}

#[test]
fn surging_undercurrent_curses_the_foe_when_the_herald_is_defeated() {
    let catalog = pack!();
    let mut duel = table(catalog, WICKED_TORRENTS, FOES);
    let clear = r#"{"type": "DestroyCard", "target": "CombatStatuses"}"#;

    equip(&mut duel, catalog, SURGING_UNDERCURRENT, 0);
    effect(&mut duel, catalog, B, LETHAL);
    effect(&mut duel, catalog, B, clear);
    let cleared = in_play(&duel, B, CURSE_OF_THE_UNDERCURRENT).len();
    effect(&mut duel, catalog, B, LETHAL);

    assert_eq!((cleared, hp(&duel, A, 0)), (0, 0));
    assert_eq!(in_play(&duel, B, CURSE_OF_THE_UNDERCURRENT).len(), 1);
}

#[test]
fn hydro_hypostasis_prepares_overflow_and_water_droplet_restores_its_core_or_hits() {
    let catalog = pack!();
    let mut duel = table(catalog, HYDRO_HYPOSTASIS, FOES);
    let cored = in_play(&duel, A, HYDRO_CRYSTAL_CORE).len();

    let tides = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let prepared = in_play(&duel, A, SWELLING_TORRENT).len();
    b_passes(&mut duel, catalog);
    let overflow = FOE_HP - tides - hp(&duel, B, 0);
    let burst = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let droplet = in_play(&duel, A, WATER_DROPLET)[0];
    effect(&mut duel, catalog, B, LETHAL);
    let saved = (hp(&duel, A, 0), in_play(&duel, A, HYDRO_CRYSTAL_CORE).len());
    let usage = token(&duel, droplet, TokenKey::LIFE);
    let before = hp(&duel, B, 0);
    a_ends_round(&mut duel, catalog);

    assert_eq!((cored, tides, prepared, overflow, burst), (1, 2, 1, 1, 3));
    assert_eq!((saved, usage), ((1, 1), 1));
    assert_eq!(before - hp(&duel, B, 0), 2);
    assert_eq!(in_play(&duel, A, WATER_DROPLET), []);
}

#[test]
fn water_droplet_reattaches_a_spent_hydro_crystal_core_instead_of_hitting() {
    let catalog = pack!();
    let mut duel = table(catalog, HYDRO_HYPOSTASIS, FOES);
    let spend_core = r#"{"type": "DestroyCard", "target": "Character", "card": 122081}"#;
    effect(&mut duel, catalog, A, spend_core);
    let spent = in_play(&duel, A, HYDRO_CRYSTAL_CORE).len();
    attack(&mut duel, catalog, A, SkillTag::Burst);
    let droplet = in_play(&duel, A, WATER_DROPLET)[0];

    let before = hp(&duel, B, 0);
    next_round(&mut duel, catalog);

    assert_eq!(spent, 0);
    assert_eq!(in_play(&duel, A, HYDRO_CRYSTAL_CORE).len(), 1);
    assert_eq!(hp(&duel, B, 0), before);
    assert_eq!(token(&duel, droplet, TokenKey::LIFE), 1);
}

#[test]
fn electro_cicin_mage_summons_cicin_and_the_burst_shields_by_its_usages_and_prepares() {
    let catalog = pack!();
    let mut duel = table(catalog, ELECTRO_CICIN_MAGE, FOES);

    let call = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let cicin = in_play(&duel, A, ELECTRO_CICIN)[0];
    let summoned = token(&duel, cicin, TokenKey::LIFE);
    aura(&mut duel, A, Element::Pyro);
    effect(&mut duel, catalog, B, &damage("Hydro", 1, "OpponentActive"));
    let reacted = token(&duel, cicin, TokenKey::LIFE);
    for _ in 0..3 {
        play_new(&mut duel, catalog, B, FILLER, &[]);
    }

    let regained = token(&duel, cicin, TokenKey::LIFE);
    duel.apply(catalog, B, Operation::Pass, T0).unwrap();
    let shield_and_thunder = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let ward = in_play(&duel, A, ELECTRO_CICIN_WARD)[0];

    assert_eq!((call, summoned, reacted, regained), (0, 3, 2, 3));
    assert_eq!(
        (shield_and_thunder, token(&duel, ward, TokenKey::LIFE)),
        (3, 4)
    );
    assert_eq!(in_play(&duel, A, SURGING_THUNDER), []);
    let mage = duel.character(character(&duel, A, 0)).unwrap();
    assert_eq!(mage.aura.elements(), [Element::Electro]);
}

#[test]
fn electro_cicins_gleam_calls_cicin_and_it_strikes_before_the_next_action_once_a_round() {
    let catalog = pack!();
    let mut duel = table(catalog, ELECTRO_CICIN_MAGE, FOES);

    equip(&mut duel, catalog, ELECTRO_CICINS_GLEAM, 0);
    let cicin = in_play(&duel, A, ELECTRO_CICIN)[0];
    b_passes(&mut duel, catalog);
    let struck = (
        FOE_HP - hp(&duel, B, 0),
        token(&duel, cicin, TokenKey::LIFE),
    );
    switch_to(&mut duel, catalog, 1);

    assert_eq!(struck, (1, 2));
    assert_eq!(FOE_HP - hp(&duel, B, 0), 1);
}

#[test]
fn tempestuous_barrage_collapses_the_target_for_two_more_physical_or_anemo() {
    let catalog = pack!();
    let mut duel = table(catalog, DVALIN, FOES);

    let barrage = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let collapsed = in_play(&duel, B, TOTAL_COLLAPSE).len();
    let physical = loss(
        &mut duel,
        catalog,
        A,
        &damage("Physical", 1, "OpponentActive"),
    );
    let after = loss(
        &mut duel,
        catalog,
        A,
        &damage("Physical", 1, "OpponentActive"),
    );

    assert_eq!((barrage, collapsed, physical, after), (2, 1, 3, 1));
}

#[test]
fn dvalins_cleansing_prepares_a_strike_on_the_next_then_the_previous_foe() {
    let catalog = pack!();
    let mut duel = table(catalog, DVALIN, FOES);

    pay(&mut duel, catalog, A, |dice| Operation::Attack {
        skill: DVALINS_CLEANSING,
        dice,
    });
    b_passes(&mut duel, catalog);

    let lost: Vec<u32> = (0..3).map(|slot| FOE_HP - hp(&duel, B, slot)).collect();
    assert_eq!(lost, [2, 1, 2]);
}

#[test]
fn caelestinum_collapses_the_standby_foes_and_rending_vortex_moves_a_spent_one_on() {
    let catalog = pack!();
    let mut duel = table(catalog, DVALIN, FOES);
    let mut vortex = table(catalog, DVALIN, FOES);

    let burst = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let standby: Vec<Option<CardGuid>> = in_play(&duel, B, TOTAL_COLLAPSE)
        .into_iter()
        .map(|card| holder(&duel, card))
        .collect();
    equip(&mut vortex, catalog, RENDING_VORTEX, 0);
    b_passes(&mut vortex, catalog);
    effect(
        &mut vortex,
        catalog,
        A,
        &damage("Physical", 1, "OpponentActive"),
    );
    let moved: Vec<Option<CardGuid>> = in_play(&vortex, B, TOTAL_COLLAPSE)
        .into_iter()
        .map(|card| holder(&vortex, card))
        .collect();
    effect(
        &mut vortex,
        catalog,
        A,
        &damage("Physical", 1, "OpponentStandby"),
    );

    assert_eq!(burst, 5);
    assert_eq!(standby.len(), 2);
    assert!(!standby.contains(&Some(character(&duel, B, 0))));
    assert_eq!(moved, [Some(character(&vortex, B, 1))]);
    assert_eq!(in_play(&vortex, B, TOTAL_COLLAPSE), []);
}

#[test]
fn howling_riftcall_corrodes_twice_and_corrosion_pierces_only_a_standby_holder() {
    let catalog = pack!();
    let mut duel = table(catalog, GOLDEN_WOLFLORD, FOES);

    let riftcall = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let corrosion = in_play(&duel, B, GOLDEN_CORROSION)[0];
    let stacks = token(&duel, corrosion, TokenKey::LIFE);
    let skulls = in_play(&duel, A, RIFTHOUND_SKULL).len();
    b_passes(&mut duel, catalog);
    let burst = skill_loss(&mut duel, catalog, SkillTag::Burst);
    effect(
        &mut duel,
        catalog,
        A,
        r#"{"type": "DestroyCard", "target": "Summons"}"#,
    );
    let before: Vec<u32> = (0..3).map(|slot| hp(&duel, B, slot)).collect();
    a_ends_round(&mut duel, catalog);
    let lost: Vec<u32> = (0..3)
        .map(|slot| before[slot] - hp(&duel, B, slot))
        .collect();

    assert_eq!((riftcall, stacks, skulls, burst), (2, 2, 1, 3));
    assert_eq!(in_play(&duel, B, GOLDEN_CORROSION).len(), 3);
    assert_eq!(token(&duel, corrosion, TokenKey::LIFE), 3);
    assert_eq!(lost, [0, 1, 1]);
}

#[test]
fn beastly_corrosion_stacks_golden_corrosion_to_five_and_pierces_the_active_holder_too() {
    let catalog = pack!();
    let mut duel = table(catalog, GOLDEN_WOLFLORD, FOES);

    equip(&mut duel, catalog, BEASTLY_CORROSION, 0);
    let corrosion = in_play(&duel, B, GOLDEN_CORROSION)[0];
    b_passes(&mut duel, catalog);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    let stacks = token(&duel, corrosion, TokenKey::LIFE);
    effect(
        &mut duel,
        catalog,
        A,
        r#"{"type": "DestroyCard", "target": "Summons"}"#,
    );
    let before = hp(&duel, B, 0);
    a_ends_round(&mut duel, catalog);

    assert_eq!(stacks, 5);
    assert_eq!(before - hp(&duel, B, 0), 5);
}

const BONECRUNCHERS_ENERGY_BLOCK: u32 = 124051;
const ENERGY_BLOCK_COOLDOWN: u32 = 124053;
const CONSECRATED_SCORPION: [u32; 3] = [2405, 1301, 1101];
const THUNDERBORE_TRAP: u32 = 124052;
const FATAL_FULMINATION: u32 = 224051;
const CONSECRATED_FLYING_SERPENT: [u32; 3] = [2503, 1301, 1101];
const DEATHLY_CYCLONE_IN_EFFECT: u32 = 125032;
const DEATHLY_CYCLONE: u32 = 225031;
const CONSECRATED_FANGED_BEAST: [u32; 3] = [2705, 1301, 1101];
const SPROUTS_OF_THE_BLIGHTED_ROT: u32 = 127051;
const WITHERED_REEDS_ECLIPSE_THE_SUN: u32 = 227051;
const CONSECRATED_HORNED_CROCODILE: [u32; 3] = [2207, 1301, 1101];
const DEATHLY_OVERFLOW: u32 = 222071;
const THUNDER_MANIFESTATION: [u32; 3] = [2402, 1301, 1101];
const LIGHTNING_STRIKE_PROBE: u32 = 124021;
const LIGHTNING_ROD: u32 = 124022;
const THUNDERING_SHACKLES: u32 = 124023;
const GRIEVING_ECHO: u32 = 224021;
const ROCKBREAKER_AX: [u32; 3] = [2604, 1301, 1101];
const MIGHT_OF_STONE: u32 = 126041;
const GREATAXE_STRIKE: u32 = 126042;
const MASTERS_STRIKE: u32 = 126043;
const ONCE_STOOD_AGAINST_THE_TIDE: u32 = 226041;
const LA_SIGNORA: [u32; 3] = [2102, 1301, 1101];
const CRIMSON_WITCH_OF_EMBERS: u32 = 6301;
const ICE_SEALED_CRIMSON_WITCH: u32 = 121021;
const BLAZING_HEAT: u32 = 163011;
const PAIN_FOR_PAIN: u32 = 221021;
const RAIDEN_SHOGUN: [u32; 3] = [1407, 1301, 1101];
const EYE_OF_STORMY_JUDGMENT: u32 = 114071;
const CHAKRA_DESIDERATA: u32 = 114072;
const WISHES_UNNUMBERED: u32 = 214071;
const WANDERER: [u32; 3] = [1506, 1301, 1101];
const WINDFAVORED: u32 = 115061;
const DESCENT: u32 = 115062;
const GALES_OF_REVERIE: u32 = 215061;
const VIOLET_LIGHTNING: [u32; 3] = [2406, 1301, 1101];
const ELECTRIC_REBIRTH: u32 = 124061;
const ELECTRIC_REBIRTH_HONED: u32 = 124062;
const CHAIN_LIGHTNING_CASCADE: u32 = 224061;
const HYPOSTASES: [u32; 3] = [2208, 2103, 1101];
const TREACHEROUS_TORRENT: u32 = 222081;
const WINDCUTTER: [u32; 3] = [2504, 1301, 1101];
const RECKLESS_STANCE: u32 = 125041;
const GALE_PURSUIT: u32 = 125042;
const RES: u32 = 210;
const ONCE_THE_LONE_WIND: u32 = 225041;
const PEARL_SEAHORSE: [u32; 3] = [2403, 1301, 1101];
const FONTEMER_PEARL: u32 = 124032;
const RESONANT_CORAL_ORB: u32 = 124031;
const PEARL_SOLIDIFICATION: u32 = 224031;

/// `who`'s Energy Blocks in its hand and deck.
fn energy_blocks(duel: &Duel, who: Controller) -> usize {
    held(duel, who, BONECRUNCHERS_ENERGY_BLOCK).len()
        + in_deck(duel, who, BONECRUNCHERS_ENERGY_BLOCK)
}

fn character_energy(duel: &Duel, who: Controller, slot: usize) -> u32 {
    duel.character(character(duel, who, slot)).unwrap().energy
}

fn set_energy_of(duel: &mut Duel, who: Controller, slot: usize, energy: u32) {
    let guid = character(duel, who, slot);
    duel.character_mut(guid).unwrap().energy = energy;
}

#[test]
fn the_gcg81_slice_two_is_playable() {
    let catalog = pack!();
    let cards = [
        2405,
        FATAL_FULMINATION,
        2503,
        DEATHLY_CYCLONE,
        2705,
        WITHERED_REEDS_ECLIPSE_THE_SUN,
        2207,
        DEATHLY_OVERFLOW,
        2402,
        GRIEVING_ECHO,
        2604,
        ONCE_STOOD_AGAINST_THE_TIDE,
        2102,
        PAIN_FOR_PAIN,
        1407,
        WISHES_UNNUMBERED,
        1506,
        GALES_OF_REVERIE,
        2406,
        CHAIN_LIGHTNING_CASCADE,
        TREACHEROUS_TORRENT,
        2504,
        ONCE_THE_LONE_WIND,
        2403,
        PEARL_SOLIDIFICATION,
    ];

    let unplayable: Vec<u32> = cards
        .into_iter()
        .filter(|id| !catalog.is_playable(CardId(*id)))
        .collect();

    assert_eq!(unplayable, Vec::<u32>::new());
}

#[test]
fn an_energy_block_trades_the_costliest_hand_card_for_an_active_die_once_a_round() {
    let catalog = pack!();
    let mut duel = table(catalog, CONSECRATED_SCORPION, FOES);
    give_omni(&mut duel, A, 8);
    let cards = hand_size(&duel, A);

    play_new(&mut duel, catalog, A, BONECRUNCHERS_ENERGY_BLOCK, &[]);
    let electro = duel.fields[A.index()]
        .dice
        .faces()
        .iter()
        .filter(|face| **face == DieFace::Of(Element::Electro))
        .count();
    let gained = dice(&duel, A);
    let cooling = in_play(&duel, A, ENERGY_BLOCK_COOLDOWN).len();
    let second = refused(&duel, catalog, BONECRUNCHERS_ENERGY_BLOCK);
    next_round(&mut duel, catalog);

    assert_eq!(
        (hand_size(&duel, A), electro, gained),
        (cards - 1 + 2, 1, 9)
    );
    assert_eq!((cooling, second), (1, true));
    assert!(!refused(&duel, catalog, BONECRUNCHERS_ENERGY_BLOCK));
}

#[test]
fn consecrated_fanged_beast_buries_two_blocks_and_lets_a_second_one_be_played_a_round() {
    let catalog = pack!();
    let mut duel = table(catalog, CONSECRATED_FANGED_BEAST, FOES);
    let deck = &duel.fields[A.index()].deck;
    let bottom = [deck[0], deck[1]].map(|card| duel.cards[&card].id);

    play_new(&mut duel, catalog, A, BONECRUNCHERS_ENERGY_BLOCK, &[]);
    play_new(&mut duel, catalog, A, BONECRUNCHERS_ENERGY_BLOCK, &[]);

    assert_eq!(bottom, [CardId(BONECRUNCHERS_ENERGY_BLOCK); 2]);
    assert_eq!(in_deck(&duel, A, BONECRUNCHERS_ENERGY_BLOCK), 2);
    assert!(refused(&duel, catalog, BONECRUNCHERS_ENERGY_BLOCK));
}

#[test]
fn stinging_spine_hides_a_block_near_the_top_and_the_round_end_adds_two() {
    let catalog = pack!();
    let mut duel = table(catalog, CONSECRATED_SCORPION, FOES);

    let spine = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let deck = &duel.fields[A.index()].deck;
    let near_top = deck[deck.len() - 3..]
        .iter()
        .filter(|card| duel.cards[*card].id == CardId(BONECRUNCHERS_ENERGY_BLOCK))
        .count();
    let before = energy_blocks(&duel, A);
    b_passes(&mut duel, catalog);
    a_ends_round(&mut duel, catalog);

    assert_eq!((spine, near_top, before), (3, 1, 1));
    assert_eq!(energy_blocks(&duel, A), 3);
}

#[test]
fn thunderbore_blast_traps_the_foe_once_per_block_and_the_trap_strikes_after_its_skill() {
    let catalog = pack!();
    let mut duel = table(catalog, CONSECRATED_SCORPION, FOES);
    hand(&mut duel, A, BONECRUNCHERS_ENERGY_BLOCK);
    hand(&mut duel, A, BONECRUNCHERS_ENERGY_BLOCK);

    let blast = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let trap = in_play(&duel, B, THUNDERBORE_TRAP)[0];
    let usages = token(&duel, trap, TokenKey::LIFE);
    let before = hp(&duel, B, 0);
    attack(&mut duel, catalog, B, SkillTag::Normal);

    assert_eq!((blast, usages), (3, 2));
    assert_eq!(held(&duel, A, BONECRUNCHERS_ENERGY_BLOCK), []);
    assert_eq!(before - hp(&duel, B, 0), 2);
    assert_eq!(token(&duel, trap, TokenKey::LIFE), 1);
}

#[test]
fn fatal_fulmination_adds_a_block_and_each_block_played_draws_and_shuffles_one_in() {
    let catalog = pack!();
    let mut duel = table(catalog, CONSECRATED_SCORPION, FOES);

    equip(&mut duel, catalog, FATAL_FULMINATION, 0);
    let block = held(&duel, A, BONECRUNCHERS_ENERGY_BLOCK);
    let cards = hand_size(&duel, A);
    play(&mut duel, catalog, A, block[0], &[]);

    assert_eq!(block.len(), 1);
    assert_eq!(hand_size(&duel, A), cards - 2 + 1);
    assert_eq!(in_deck(&duel, A, BONECRUNCHERS_ENERGY_BLOCK), 1);
}

#[test]
fn scattershot_vortex_doubles_once_for_every_two_blocks_it_discards() {
    let catalog = pack!();
    let mut duel = table(catalog, CONSECRATED_FLYING_SERPENT, FOES);
    let spread = in_deck(&duel, A, BONECRUNCHERS_ENERGY_BLOCK);
    let cards = hand_size(&duel, A);

    let squall = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let drawn = hand_size(&duel, A) - cards;
    b_passes(&mut duel, catalog);
    for _ in 0..4 {
        hand(&mut duel, A, BONECRUNCHERS_ENERGY_BLOCK);
    }

    let vortex = skill_loss(&mut duel, catalog, SkillTag::Burst);

    assert_eq!((spread, squall, drawn), (6, 3, 1));
    assert_eq!(vortex, 2 * 4);
    assert_eq!(held(&duel, A, BONECRUNCHERS_ENERGY_BLOCK), []);
}

#[test]
fn deathly_cyclone_gives_a_die_of_the_new_active_after_the_next_switch() {
    let catalog = pack!();
    let mut duel = table(catalog, CONSECRATED_FLYING_SERPENT, FOES);

    equip(&mut duel, catalog, DEATHLY_CYCLONE, 0);
    let block = held(&duel, A, BONECRUNCHERS_ENERGY_BLOCK)[0];
    play(&mut duel, catalog, A, block, &[]);
    let armed = in_play(&duel, A, DEATHLY_CYCLONE_IN_EFFECT).len();
    let before = dice(&duel, A);
    switch_to(&mut duel, catalog, 1);

    assert_eq!(armed, 1);
    assert_eq!(dice(&duel, A), before);
    assert_eq!(in_play(&duel, A, DEATHLY_CYCLONE_IN_EFFECT), []);
}

#[test]
fn siphon_wave_draws_a_block_and_sprawling_vines_spends_it_on_a_prepared_strike() {
    let catalog = pack!();
    let mut duel = table(catalog, CONSECRATED_FANGED_BEAST, FOES);

    let wave = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let drawn = held(&duel, A, BONECRUNCHERS_ENERGY_BLOCK).len();
    b_passes(&mut duel, catalog);
    let vines_and_sprouts = skill_loss(&mut duel, catalog, SkillTag::Burst);

    assert_eq!((wave, drawn), (2, 1));
    assert_eq!(vines_and_sprouts, 4 + 2);
    assert_eq!(held(&duel, A, BONECRUNCHERS_ENERGY_BLOCK), []);
    assert_eq!(in_play(&duel, A, SPROUTS_OF_THE_BLIGHTED_ROT), []);
}

#[test]
fn withered_reeds_draws_once_a_round_after_a_block_is_played() {
    let catalog = pack!();
    let mut duel = table(catalog, CONSECRATED_FANGED_BEAST, FOES);
    equip(&mut duel, catalog, WITHERED_REEDS_ECLIPSE_THE_SUN, 0);
    let cards = hand_size(&duel, A);

    play_new(&mut duel, catalog, A, BONECRUNCHERS_ENERGY_BLOCK, &[]);
    let first = hand_size(&duel, A);
    play_new(&mut duel, catalog, A, BONECRUNCHERS_ENERGY_BLOCK, &[]);

    assert_eq!(first, cards - 1 + 1);
    assert_eq!(hand_size(&duel, A), first - 1);
}

#[test]
fn reptilian_rage_heals_and_grows_the_most_hurt_for_each_block_discarded() {
    let catalog = pack!();
    let mut duel = table(catalog, CONSECRATED_HORNED_CROCODILE, FOES);
    let cards = hand_size(&duel, A);

    let surge = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let traded = (
        hand_size(&duel, A),
        held(&duel, A, BONECRUNCHERS_ENERGY_BLOCK).len(),
    );
    b_passes(&mut duel, catalog);
    hand(&mut duel, A, BONECRUNCHERS_ENERGY_BLOCK);
    let crocodile = character(&duel, A, 0);
    set_hp(&mut duel, crocodile, 5);
    let rage = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let healed = duel.character(crocodile).unwrap();

    assert_eq!((surge, traded), (3, (cards, 1)));
    assert_eq!(rage, 4);
    assert_eq!((healed.hp, healed.max_hp), (5 + 2 * 3, 13));
}

#[test]
fn deathly_overflow_adds_a_block_and_heals_the_most_hurt_once_more_when_one_is_played() {
    let catalog = pack!();
    let mut duel = table(catalog, CONSECRATED_HORNED_CROCODILE, FOES);
    let crocodile = character(&duel, A, 0);

    equip(&mut duel, catalog, DEATHLY_OVERFLOW, 0);
    set_hp(&mut duel, crocodile, 5);
    let block = held(&duel, A, BONECRUNCHERS_ENERGY_BLOCK)[0];
    play(&mut duel, catalog, A, block, &[]);

    assert_eq!(hp(&duel, A, 0), 7);
}

#[test]
fn strifeful_lightning_finds_the_lightning_rod_the_probe_sets_after_a_foes_skill() {
    let catalog = pack!();
    let mut duel = table(catalog, THUNDER_MANIFESTATION, FOES);
    let probes = in_play(&duel, B, LIGHTNING_STRIKE_PROBE).len();

    let unmarked = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    attack(&mut duel, catalog, B, SkillTag::Normal);
    let rods = in_play(&duel, B, LIGHTNING_ROD).len();
    let marked = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    b_passes(&mut duel, catalog);
    let shackles = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let summoned = in_play(&duel, A, THUNDERING_SHACKLES).len();
    let before = hp(&duel, B, 0);
    a_ends_round(&mut duel, catalog);

    assert_eq!((probes, unmarked, rods, marked), (1, 3, 1, 3 + 1));
    assert_eq!(in_play(&duel, B, LIGHTNING_ROD), []);
    assert_eq!((shackles, summoned), (2, 1));
    assert_eq!(before - hp(&duel, B, 0), 3);
}

#[test]
fn grieving_echo_draws_when_the_rod_holder_takes_damage() {
    let catalog = pack!();
    let mut duel = table(catalog, THUNDER_MANIFESTATION, FOES);

    equip(&mut duel, catalog, GRIEVING_ECHO, 0);
    let struck = FOE_HP - hp(&duel, B, 0);
    attack(&mut duel, catalog, B, SkillTag::Normal);
    let cards = hand_size(&duel, A);
    attack(&mut duel, catalog, A, SkillTag::Normal);

    assert_eq!(struck, 3);
    assert_eq!(hand_size(&duel, A), cards + 1);
}

#[test]
fn grieving_echo_draws_on_a_rod_holder_hit_while_the_holders_side_is_acting() {
    let catalog = pack!();
    let mut duel = table(catalog, THUNDER_MANIFESTATION, FOES);

    equip(&mut duel, catalog, GRIEVING_ECHO, 0);
    attack(&mut duel, catalog, B, SkillTag::Normal);
    duel.apply(catalog, A, Operation::Pass, T0).unwrap();
    let cards = hand_size(&duel, A);
    effect(
        &mut duel,
        catalog,
        A,
        &damage("Electro", 1, "OpponentActive"),
    );

    assert_eq!(duel.current, B);
    assert_eq!(in_play(&duel, B, LIGHTNING_ROD), []);
    assert_eq!(hand_size(&duel, A), cards + 1);
}

#[test]
fn stone_stance_prepares_greataxe_strike_then_masters_strike() {
    let catalog = pack!();
    let mut duel = table(catalog, ROCKBREAKER_AX, FOES);

    let stance = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let prepared = in_play(&duel, A, GREATAXE_STRIKE).len();
    b_passes(&mut duel, catalog);

    assert_eq!((stance, prepared), (0, 1));
    assert_eq!(FOE_HP - hp(&duel, B, 0), 3 + 3);
    assert_eq!(in_play(&duel, A, GREATAXE_STRIKE), []);
    assert_eq!(in_play(&duel, A, MASTERS_STRIKE), []);
}

#[test]
fn might_of_stone_stacks_after_a_skill_on_a_shielded_foe_and_adds_one_to_a_bare_one() {
    let catalog = pack!();
    let mut duel = table(catalog, ROCKBREAKER_AX, FOES);

    attack(&mut duel, catalog, A, SkillTag::Normal);
    let bare = in_play(&duel, A, MIGHT_OF_STONE).len();
    b_passes(&mut duel, catalog);
    let ward = r#"{"type": "CreateCard", "card": 111, "shield": 5,
        "place": {"type": "CombatStatus", "side": "Own"}}"#;
    effect(&mut duel, catalog, B, ward);
    attack(&mut duel, catalog, A, SkillTag::Normal);
    let might = in_play(&duel, A, MIGHT_OF_STONE);
    effect(
        &mut duel,
        catalog,
        B,
        r#"{"type": "DestroyCard", "target": "CombatStatuses"}"#,
    );
    let mighty = skill_loss(&mut duel, catalog, SkillTag::Normal);

    assert_eq!((bare, might.len()), (0, 1));
    assert_eq!(mighty, 2 + 1);
    assert_eq!(in_play(&duel, A, MIGHT_OF_STONE), []);
}

#[test]
fn once_stood_against_the_tide_applies_geo_to_the_knight_when_played_and_each_round() {
    let catalog = pack!();
    let mut duel = table(catalog, ROCKBREAKER_AX, FOES);
    let knight = character(&duel, A, 0);

    aura(&mut duel, A, Element::Hydro);
    equip(&mut duel, catalog, ONCE_STOOD_AGAINST_THE_TIDE, 0);
    let played = duel.character(knight).unwrap().aura.elements().to_vec();
    aura(&mut duel, A, Element::Hydro);
    next_round(&mut duel, catalog);

    assert_eq!(played, []);
    assert_eq!(duel.character(knight).unwrap().aura.elements(), []);
}

#[test]
fn carmine_chrysalis_breaks_the_seal_into_the_crimson_witch_and_her_lash_burns() {
    let catalog = pack!();
    let mut duel = table(catalog, LA_SIGNORA, FOES);
    let signora = character(&duel, A, 0);
    let sealed = in_play(&duel, A, ICE_SEALED_CRIMSON_WITCH).len();

    let shards = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let chilled = in_play(&duel, B, SHEER_COLD).len();
    b_passes(&mut duel, catalog);
    set_hp(&mut duel, signora, 6);
    let chrysalis = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let witch = (duel.cards[&signora].id, hp(&duel, A, 0));
    let foe = character(&duel, B, 0);
    duel.character_mut(foe).unwrap().aura.clear();
    let lash = skill_loss(&mut duel, catalog, SkillTag::Elemental);

    assert_eq!((sealed, shards, chilled), (1, 2, 1));
    assert_eq!(
        (chrysalis, witch),
        (4, (CardId(CRIMSON_WITCH_OF_EMBERS), 8))
    );
    assert_eq!(in_play(&duel, A, ICE_SEALED_CRIMSON_WITCH), []);
    assert_eq!(lash, 2);
    assert_eq!(in_play(&duel, B, BLAZING_HEAT).len(), 1);
    assert_eq!(in_play(&duel, B, SHEER_COLD), []);
}

#[test]
fn the_ice_seal_saves_la_signora_at_one_or_breaks_at_four_hp_as_a_round_opens() {
    let catalog = pack!();
    let mut saved = table(catalog, LA_SIGNORA, FOES);
    let mut worn = table(catalog, LA_SIGNORA, FOES);

    effect(&mut saved, catalog, B, LETHAL);
    let signora = character(&worn, A, 0);
    set_hp(&mut worn, signora, 4);
    next_round(&mut worn, catalog);

    assert_eq!(hp(&saved, A, 0), 1);
    assert_eq!(
        saved.cards[&character(&saved, A, 0)].id,
        CardId(CRIMSON_WITCH_OF_EMBERS)
    );
    assert_eq!(worn.cards[&signora].id, CardId(CRIMSON_WITCH_OF_EMBERS));
}

#[test]
fn pain_for_pain_gives_three_dice_and_negates_one_of_the_first_big_hit_a_round() {
    let catalog = pack!();
    let mut duel = table(catalog, LA_SIGNORA, FOES);

    equip(&mut duel, catalog, PAIN_FOR_PAIN, 0);
    let refunded = dice(&duel, A);
    let first = loss(
        &mut duel,
        catalog,
        B,
        &damage("Physical", 3, "OpponentActive"),
    );
    let chilled = in_play(&duel, B, SHEER_COLD).len();
    let second = loss(
        &mut duel,
        catalog,
        B,
        &damage("Physical", 3, "OpponentActive"),
    );

    assert_eq!(refunded, DICE);
    assert_eq!((first, chilled, second), (2, 1, 3));
}

#[test]
fn pain_for_pain_chills_even_when_a_shield_takes_the_whole_negated_hit() {
    let catalog = pack!();
    let mut duel = table(catalog, LA_SIGNORA, FOES);
    let ward = r#"{"type": "CreateCard", "card": 111, "shield": 2,
        "place": {"type": "CombatStatus", "side": "Own"}}"#;
    let hit = damage("Physical", 3, "OpponentActive");

    equip(&mut duel, catalog, PAIN_FOR_PAIN, 0);
    effect(&mut duel, catalog, A, ward);
    let shielded = loss(&mut duel, catalog, B, &hit);
    let chilled = in_play(&duel, B, SHEER_COLD).len();
    let second = loss(&mut duel, catalog, B, &hit);

    assert_eq!((shielded, chilled, second), (0, 1, 3));
}

#[test]
fn pain_for_pain_burns_the_foe_once_la_signora_is_the_crimson_witch() {
    let catalog = pack!();
    let mut duel = table(catalog, LA_SIGNORA, FOES);
    let signora = character(&duel, A, 0);

    equip(&mut duel, catalog, PAIN_FOR_PAIN, 0);
    set_hp(&mut duel, signora, 4);
    next_round(&mut duel, catalog);
    let witch = duel.cards[&signora].id;
    let first = loss(
        &mut duel,
        catalog,
        B,
        &damage("Physical", 3, "OpponentActive"),
    );

    assert_eq!((witch, first), (CardId(CRIMSON_WITCH_OF_EMBERS), 2));
    assert_eq!(in_play(&duel, B, BLAZING_HEAT).len(), 1);
    assert_eq!(in_play(&duel, B, SHEER_COLD), []);
}

#[test]
fn musou_shinsetsu_charges_the_others_and_spends_resolve_from_their_bursts() {
    let catalog = pack!();
    let mut duel = table(catalog, RAIDEN_SHOGUN, FOES);

    attack(&mut duel, catalog, A, SkillTag::Elemental);
    let eye = in_play(&duel, A, EYE_OF_STORMY_JUDGMENT)[0];
    let usages = token(&duel, eye, TokenKey::LIFE);
    b_passes(&mut duel, catalog);
    switch_to(&mut duel, catalog, 1);
    attack(&mut duel, catalog, A, SkillTag::Burst);
    let chakra = in_play(&duel, A, CHAKRA_DESIDERATA)[0];
    let resolve = token(&duel, chakra, COUNTER);
    switch_to(&mut duel, catalog, 0);
    let foe = character(&duel, B, 0);
    duel.character_mut(foe).unwrap().aura.clear();
    let musou = skill_loss(&mut duel, catalog, SkillTag::Burst);

    assert_eq!((usages, resolve), (3, 1));
    assert_eq!(musou, 3 + 1 + 1);
    assert_eq!(token(&duel, chakra, COUNTER), 0);
    assert_eq!(
        (character_energy(&duel, A, 1), character_energy(&duel, A, 2)),
        (2, 2)
    );
}

#[test]
fn wishes_unnumbered_bursts_on_equip_with_one_more_per_resolve() {
    let catalog = pack!();
    let mut duel = table(catalog, RAIDEN_SHOGUN, FOES);
    let chakra = in_play(&duel, A, CHAKRA_DESIDERATA)[0];
    duel.cards
        .get_mut(&chakra)
        .unwrap()
        .tokens
        .insert(COUNTER, 2);
    set_energy_of(&mut duel, A, 0, 2);

    equip(&mut duel, catalog, WISHES_UNNUMBERED, 0);

    assert_eq!(FOE_HP - hp(&duel, B, 0), 3 + 2 + 2);
}

#[test]
fn windfavored_sends_a_normal_attack_to_the_next_foe_and_kyougen_spends_it() {
    let catalog = pack!();
    let mut duel = table(catalog, WANDERER, FOES);

    let hanega = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let favored = in_play(&duel, A, WINDFAVORED).len();
    b_passes(&mut duel, catalog);
    let active = skill_loss(&mut duel, catalog, SkillTag::Normal);
    let next = FOE_HP - hp(&duel, B, 1);
    let kyougen = skill_loss(&mut duel, catalog, SkillTag::Burst);

    assert_eq!((hanega, favored), (2, 1));
    assert_eq!((active, next), (0, 1 + 2));
    assert_eq!(kyougen, 8);
    assert_eq!(in_play(&duel, A, WINDFAVORED), []);
}

#[test]
fn gales_of_reverie_turns_a_favored_charged_attack_into_a_cheaper_striking_switch() {
    let catalog = pack!();
    let mut duel = table(catalog, WANDERER, FOES);

    equip(&mut duel, catalog, GALES_OF_REVERIE, 0);
    let favored = in_play(&duel, A, WINDFAVORED).len();
    b_passes(&mut duel, catalog);
    charged_loss(&mut duel, catalog);
    let descent = in_play(&duel, A, DESCENT).len();
    let (before, foe) = (dice(&duel, A), hp(&duel, B, 0));
    switch_to(&mut duel, catalog, 1);

    assert_eq!((favored, descent), (1, 1));
    assert_eq!(dice(&duel, A), before);
    assert_eq!(foe - hp(&duel, B, 0), 1);
    assert_eq!(in_play(&duel, A, DESCENT), []);
}

#[test]
fn gales_of_reverie_descends_after_a_charged_attack_on_windfavoreds_last_usage() {
    let catalog = pack!();
    let mut duel = table(catalog, WANDERER, FOES);

    equip(&mut duel, catalog, GALES_OF_REVERIE, 0);
    b_passes(&mut duel, catalog);
    give_omni(&mut duel, A, DICE - 1);
    attack(&mut duel, catalog, A, SkillTag::Normal);
    let plain = in_play(&duel, A, DESCENT).len();
    charged_loss(&mut duel, catalog);

    assert_eq!(plain, 0);
    assert_eq!(in_play(&duel, A, WINDFAVORED), []);
    assert_eq!(in_play(&duel, A, DESCENT).len(), 1);
}

#[test]
fn violet_lightning_steals_energy_from_an_electro_foe_and_bursts_harder_on_an_empty_one() {
    let catalog = pack!();
    let mut duel = table(catalog, VIOLET_LIGHTNING, FOES);
    set_energy_of(&mut duel, B, 0, 1);
    aura(&mut duel, B, Element::Electro);

    attack(&mut duel, catalog, A, SkillTag::Elemental);
    let stolen = (character_energy(&duel, B, 0), character_energy(&duel, A, 0));
    b_passes(&mut duel, catalog);
    let empty = skill_loss(&mut duel, catalog, SkillTag::Burst);
    set_energy_of(&mut duel, B, 0, 2);
    let charged = skill_loss(&mut duel, catalog, SkillTag::Burst);

    assert_eq!(stolen, (0, 2));
    assert_eq!((empty, charged), (5, 3));
}

#[test]
fn electric_rebirth_saves_at_four_then_hones_electro_and_chain_lightning_drains_a_point() {
    let catalog = pack!();
    let mut duel = table(catalog, VIOLET_LIGHTNING, FOES);
    let mut late = table(catalog, VIOLET_LIGHTNING, FOES);

    set_energy_of(&mut duel, B, 0, 2);
    equip(&mut duel, catalog, CHAIN_LIGHTNING_CASCADE, 0);
    effect(&mut duel, catalog, B, LETHAL);
    let reborn = (hp(&duel, A, 0), in_play(&duel, A, ELECTRIC_REBIRTH).len());
    let honed = in_play(&duel, A, ELECTRIC_REBIRTH_HONED).len();
    let electro = loss(
        &mut duel,
        catalog,
        A,
        &damage("Electro", 1, "OpponentActive"),
    );
    effect(&mut late, catalog, B, LETHAL);
    set_energy_of(&mut late, B, 0, 2);
    equip(&mut late, catalog, CHAIN_LIGHTNING_CASCADE, 0);

    assert_eq!((reborn, honed, electro), ((4, 0), 1, 2));
    assert_eq!(in_play(&duel, A, CHAIN_LIGHTNING_CASCADE), []);
    assert_eq!(character_energy(&duel, B, 0), 1);
    assert_eq!(character_energy(&late, B, 0), 1);
}

#[test]
fn chain_lightning_cascade_drains_a_point_when_violet_lightning_is_defeated() {
    let catalog = pack!();
    let mut duel = table(catalog, VIOLET_LIGHTNING, FOES);

    effect(&mut duel, catalog, B, LETHAL);
    set_energy_of(&mut duel, B, 0, 2);
    equip(&mut duel, catalog, CHAIN_LIGHTNING_CASCADE, 0);
    let played = character_energy(&duel, B, 0);
    effect(&mut duel, catalog, B, LETHAL);

    assert_eq!((played, hp(&duel, A, 0)), (1, 0));
    assert_eq!(character_energy(&duel, B, 0), 0);
}

#[test]
fn treacherous_torrent_heals_the_lowest_hp_monster_after_the_hypostasis_deals_damage() {
    let catalog = pack!();
    let mut duel = table(catalog, HYPOSTASES, FOES);
    equip(&mut duel, catalog, TREACHEROUS_TORRENT, 0);
    let (monster, ganyu) = (character(&duel, A, 1), character(&duel, A, 2));
    set_hp(&mut duel, monster, 4);
    set_hp(&mut duel, ganyu, 2);

    attack(&mut duel, catalog, A, SkillTag::Normal);

    assert_eq!((hp(&duel, A, 1), hp(&duel, A, 2)), (5, 2));
}

#[test]
fn treacherous_torrent_heals_three_times_a_round_and_after_a_water_droplet_hit() {
    let catalog = pack!();
    let mut duel = table(catalog, HYPOSTASES, FOES);
    let monster = character(&duel, A, 1);
    let hit = damage("Physical", 1, "OpponentActive");
    let droplet_hit = r#"{"type": "TriggerEndPhase", "target": "Summons"}"#;

    equip(&mut duel, catalog, TREACHEROUS_TORRENT, 0);
    set_hp(&mut duel, monster, 2);
    for _ in 0..4 {
        effect(&mut duel, catalog, A, &hit);
    }

    let capped = hp(&duel, A, 1);
    next_round(&mut duel, catalog);
    create(
        &mut duel,
        catalog,
        A,
        WATER_DROPLET,
        Place::Summon { side: Side::Own },
    );
    let (before, foe) = (hp(&duel, A, 1), hp(&duel, B, 0));
    effect(&mut duel, catalog, A, droplet_hit);

    assert_eq!(capped, 2 + 3);
    assert_eq!(foe - hp(&duel, B, 0), 2);
    assert_eq!(hp(&duel, A, 1), before + 1);
}

#[test]
fn guard_stance_prepares_reckless_stance_then_gale_pursuit_each_shedding_the_costliest_card() {
    let catalog = pack!();
    let mut duel = table(catalog, WINDCUTTER, FOES);
    let cards = hand_size(&duel, A);

    let stance = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let prepared = in_play(&duel, A, RECKLESS_STANCE).len();
    b_passes(&mut duel, catalog);

    assert_eq!((stance, prepared), (0, 1));
    assert_eq!(FOE_HP - hp(&duel, B, 0), 3 + 3);
    assert_eq!(hand_size(&duel, A), cards - 2);
    assert_eq!(in_play(&duel, A, GALE_PURSUIT), []);
}

#[test]
fn vanguard_momentum_draws_once_a_round_on_a_swirl_or_a_lost_foe_combat_status() {
    let catalog = pack!();
    let mut duel = table(catalog, WINDCUTTER, FOES);
    let mut guarded = table(catalog, WINDCUTTER, FOES);
    let cards = hand_size(&duel, A);

    aura(&mut duel, B, Element::Pyro);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    let swirled = hand_size(&duel, A);
    b_passes(&mut duel, catalog);
    aura(&mut duel, B, Element::Pyro);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    let ward = r#"{"type": "CreateCard", "card": 111,
        "place": {"type": "CombatStatus", "side": "Own"}}"#;
    effect(&mut guarded, catalog, B, ward);
    let before = hand_size(&guarded, A);
    effect(
        &mut guarded,
        catalog,
        B,
        r#"{"type": "DestroyCard", "target": "CombatStatuses"}"#,
    );

    assert_eq!(swirled, cards + 2);
    assert_eq!(hand_size(&duel, A), swirled + 1);
    assert_eq!(hand_size(&guarded, A), before + 1);
}

#[test]
fn vanguard_momentum_names_the_swirl_of_every_rule() {
    let catalog = pack!();
    let script = catalog.script(SkillId(25044)).unwrap();
    let Condition::All { of } = &script.triggers[0].when else {
        panic!("Vanguard Momentum's Swirl trigger checks its side and the reaction");
    };

    let named = of
        .iter()
        .find_map(|condition| match condition {
            Condition::CurSkillIn { skills } => Some(skills.clone()),
            _ => None,
        })
        .unwrap();

    let swirled = [
        Element::Cryo,
        Element::Hydro,
        Element::Pyro,
        Element::Electro,
    ];

    for rule in 1..=3 {
        let enabled = &catalog.rule(RuleId(rule)).unwrap().reactions;
        for element in swirled {
            let swirl = catalog
                .reactions()
                .find(element, Element::Anemo, enabled)
                .unwrap();
            assert!(named.contains(&swirl.skill), "rule {rule}: {swirl:?}");
        }
    }
}

#[test]
fn the_lone_wind_slashes_on_equip_and_gives_res_to_crowded_hands_as_a_round_opens() {
    let catalog = pack!();
    let mut duel = table(catalog, WINDCUTTER, FOES);

    equip(&mut duel, catalog, ONCE_THE_LONE_WIND, 0);
    let slash = FOE_HP - hp(&duel, B, 0);
    next_round(&mut duel, catalog);
    let theirs = in_play(&duel, B, RES)[0];
    let ours = in_play(&duel, A, RES)[0];

    assert_eq!(slash, 3);
    assert_eq!(token(&duel, theirs, TokenKey::LIFE), 1);
    assert_eq!(token(&duel, ours, TokenKey::LIFE), 2);
}

#[test]
fn fontemer_pearl_spares_its_usage_on_the_first_summon_hit_a_round() {
    let catalog = pack!();
    let mut duel = table(catalog, PEARL_SEAHORSE, FOES);
    let pearl = in_play(&duel, A, FONTEMER_PEARL)[0];
    let orb_hit = r#"{"type": "TriggerEndPhase", "target": "Summons"}"#;
    create(
        &mut duel,
        catalog,
        B,
        RESONANT_CORAL_ORB,
        Place::Summon { side: Side::Own },
    );

    effect(&mut duel, catalog, B, orb_hit);
    let spared = (hp(&duel, A, 0), token(&duel, pearl, TokenKey::LIFE));
    effect(&mut duel, catalog, B, orb_hit);
    let spent = (hp(&duel, A, 0), token(&duel, pearl, TokenKey::LIFE));
    let hit = loss(
        &mut duel,
        catalog,
        B,
        &damage("Physical", 3, "OpponentActive"),
    );

    assert_eq!((spared, spent), ((8, 2), (8, 1)));
    assert_eq!(hit, 2);
    assert_eq!(in_play(&duel, A, FONTEMER_PEARL), []);
}

#[test]
fn swirling_school_adds_a_pearl_usage_once_a_round_and_the_pearl_draws_on_a_declared_end() {
    let catalog = pack!();
    let mut duel = table(catalog, PEARL_SEAHORSE, FOES);
    let pearl = in_play(&duel, A, FONTEMER_PEARL)[0];

    let school = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let grown = token(&duel, pearl, TokenKey::LIFE);
    b_passes(&mut duel, catalog);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    let again = token(&duel, pearl, TokenKey::LIFE);
    let hoarthunder = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let cards = hand_size(&duel, A);
    a_ends_round(&mut duel, catalog);

    assert_eq!((school, grown, again), (3, 3, 3));
    assert_eq!(hoarthunder, 1);
    assert_eq!(token(&duel, pearl, TokenKey::LIFE), 2);
    assert_eq!(in_play(&duel, A, RESONANT_CORAL_ORB).len(), 1);
    assert_eq!(hand_size(&duel, A), cards + 1 + 2);
}

#[test]
fn swirling_school_adds_its_pearl_usage_on_the_rounds_first_use_with_a_pearl() {
    let catalog = pack!();
    let mut duel = table(catalog, PEARL_SEAHORSE, FOES);
    let drop_pearl = r#"{"type": "DestroyCard", "target": "Character", "card": 124032}"#;

    effect(&mut duel, catalog, A, drop_pearl);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    b_passes(&mut duel, catalog);
    attack(&mut duel, catalog, A, SkillTag::Burst);
    let pearl = in_play(&duel, A, FONTEMER_PEARL)[0];
    let fresh = token(&duel, pearl, TokenKey::LIFE);
    attack(&mut duel, catalog, A, SkillTag::Elemental);

    assert_eq!((fresh, token(&duel, pearl, TokenKey::LIFE)), (2, 3));
}

#[test]
fn pearl_solidification_adds_a_usage_and_a_second_spared_summon_hit() {
    let catalog = pack!();
    let mut duel = table(catalog, PEARL_SEAHORSE, FOES);
    let pearl = in_play(&duel, A, FONTEMER_PEARL)[0];
    let orb = Place::Summon { side: Side::Own };
    let orb_hit = r#"{"type": "TriggerEndPhase", "target": "Summons"}"#;

    equip(&mut duel, catalog, PEARL_SOLIDIFICATION, 0);
    let usages = token(&duel, pearl, TokenKey::LIFE);
    let spares = token(&duel, pearl, COUNTER);
    create(&mut duel, catalog, B, RESONANT_CORAL_ORB, orb);
    effect(&mut duel, catalog, B, orb_hit);
    effect(&mut duel, catalog, B, orb_hit);
    let spared = (hp(&duel, A, 0), token(&duel, pearl, TokenKey::LIFE));
    create(&mut duel, catalog, B, RESONANT_CORAL_ORB, orb);
    effect(&mut duel, catalog, B, orb_hit);

    assert_eq!((usages, spares), (3, 2));
    assert_eq!(spared, (8, 3));
    assert_eq!(token(&duel, pearl, TokenKey::LIFE), 2);
}

const SUPERCONDUCT_BLESSING: u32 = 331004;
const VAPORIZE_BLESSING: u32 = 331005;
const BLOOM_BLESSING: u32 = 331006;
const LAVA_BLESSING: u32 = 331007;
const RIMEGRASS_BLESSING: u32 = 331008;
const STORMGALE_BLESSING: u32 = 331009;
const AQUABREEZE_BLESSING: u32 = 331010;
const THUNDERBLOOM_BLESSING: u32 = 331011;
const BURNING_BLESSING: u32 = 331013;
const DEEP_FREEZE: u32 = 303041;
const ELECTRIC_SURGE: u32 = 303042;
const WILD_WAVES: u32 = 303051;
const WILD_WAVES_IN_EFFECT: u32 = 303053;
const SEARING_BURN: u32 = 303052;
const AMRITA: u32 = 303061;
const OVERGROW: u32 = 303062;
const TURNFIRE: u32 = 303071;
/// A character status of 1 Shield point.
const SHIELD_STATUS: u32 = 301026;
const REMELTING: u32 = 303072;
const THORN_FROST: u32 = 303081;
const COLD_VINE: u32 = 303082;
const SWIFT_BOLT: u32 = 303091;
const WIND_FORCE: u32 = 303092;
const WATERBURST: u32 = 303101;
const VORTEX: u32 = 303102;
const SHATTERBOLT: u32 = 303111;
const NEXUS: u32 = 3003112;
const THUNDERSTRIKE: u32 = 303122;
const MAXIMAL_FEROCITY: u32 = 303131;
const SUPREME_SYMPHONY: u32 = 3003132;
const CATALYZING_FIELD: u32 = 117;
const TRAILS_AMIDST_THE_FOREST_FOG: u32 = 214161;
const TALENT_STORMZONE: u32 = 115032;
const WINDS_OF_HARMONY: u32 = 115033;
const EMBRACE_OF_WINDS: u32 = 215031;

/// Applies each of `elements` to B's character in `slot`, none reacting.
fn auras(duel: &mut Duel, catalog: &CardCatalog, slot: usize, elements: &[Element]) {
    let guid = character(duel, B, slot);
    let aura = &mut duel.character_mut(guid).unwrap().aura;
    aura.clear();

    for element in elements {
        aura.apply(*element, catalog.reactions(), &[]);
    }
}

fn aura_of(duel: &Duel, who: Controller, slot: usize) -> Vec<Element> {
    let guid = character(duel, who, slot);

    duel.character(guid).unwrap().aura.elements().to_vec()
}

fn faces_of(duel: &Duel, who: Controller, element: Element) -> usize {
    let faces = duel.fields[who.index()].dice.faces();

    faces
        .iter()
        .filter(|face| **face == DieFace::Of(element))
        .count()
}

fn max_hp(duel: &Duel, who: Controller, slot: usize) -> u32 {
    duel.character(character(duel, who, slot)).unwrap().max_hp
}

#[test]
fn the_gcg81_slice_three_is_playable() {
    let catalog = pack!();
    let cards = [
        SUPERCONDUCT_BLESSING,
        VAPORIZE_BLESSING,
        BLOOM_BLESSING,
        LAVA_BLESSING,
        RIMEGRASS_BLESSING,
        STORMGALE_BLESSING,
        AQUABREEZE_BLESSING,
        THUNDERBLOOM_BLESSING,
        BURNING_BLESSING,
        TRAILS_AMIDST_THE_FOREST_FOG,
        EMBRACE_OF_WINDS,
        GOLDFLAME_TYRANT[0],
        FLAMELORDS_BLESSING,
        YUMKASAUR_KING[0],
        THE_ALL_DEVOURER,
        APEP[0],
        A_THOUSAND_YOUNG,
        HYDRO_TULPA[0],
        FLOW_CONVERGENCE,
        HILICHURL_ROGUE[0],
        FEATHERWEIGHT_FOAM,
    ];

    let unplayable: Vec<u32> = cards
        .into_iter()
        .filter(|id| !catalog.is_playable(CardId(*id)))
        .collect();

    assert_eq!(unplayable, Vec::<u32>::new());
}

#[test]
fn a_transfiguration_offers_its_two_blessings_after_its_reaction_and_leaves() {
    let catalog = pack!();
    let mut duel = table(catalog, ORORON, FOES);
    play_new(&mut duel, catalog, A, SUPERCONDUCT_BLESSING, &[]);
    aura(&mut duel, B, Element::Cryo);

    attack(&mut duel, catalog, A, SkillTag::Elemental);
    let offer = offered(&duel);
    pick(&mut duel, catalog, A);

    assert_eq!(offer, [DEEP_FREEZE, ELECTRIC_SURGE]);
    assert_eq!(in_play(&duel, A, SUPERCONDUCT_BLESSING), []);
    assert_eq!(held(&duel, A, DEEP_FREEZE).len(), 1);
}

#[test]
fn rimegrass_transfiguration_trades_itself_as_a_turn_opens_on_a_cryo_and_dendro_foe() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    play_new(&mut duel, catalog, A, RIMEGRASS_BLESSING, &[]);
    auras(&mut duel, catalog, 1, &[Element::Cryo, Element::Dendro]);

    attack(&mut duel, catalog, A, SkillTag::Normal);
    b_passes(&mut duel, catalog);

    assert_eq!(offered(&duel), [THORN_FROST, COLD_VINE]);
}

#[test]
fn a_blessing_fixes_two_dice_of_each_of_its_elements_in_the_roll() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    support(&mut duel, catalog, ELECTRIC_SURGE);

    pass_round(catalog, &mut duel);

    assert!(faces_of(&duel, A, Element::Cryo) >= 2);
    assert!(faces_of(&duel, A, Element::Electro) >= 2);
}

#[test]
fn electric_surge_pierces_the_healthiest_foe_after_superconduct() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    support(&mut duel, catalog, ELECTRIC_SURGE);
    let healthiest = character(&duel, B, 1);
    set_hp(&mut duel, healthiest, FOE_HP + 5);
    aura(&mut duel, B, Element::Cryo);

    effect(
        &mut duel,
        catalog,
        A,
        &damage("Electro", 1, "OpponentActive"),
    );

    assert_eq!(hp(&duel, B, 1), FOE_HP + 5 - 2);
    assert_eq!(hp(&duel, B, 2), FOE_HP - 1);
}

#[test]
fn deep_freeze_marks_a_foe_hand_card_after_each_of_two_physical_or_cryo_hits() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    support(&mut duel, catalog, DEEP_FREEZE);

    for element in ["Physical", "Cryo", "Physical"] {
        effect(&mut duel, catalog, A, &damage(element, 1, "OpponentActive"));
    }

    assert_eq!(marks(&duel, B, CardMark::Untunable).0, 2);
    assert_eq!(marks(&duel, B, CardMark::CostIncrease).0, 2);
}

#[test]
fn wild_waves_heals_the_lowest_after_vaporize_and_its_next_hit_adds_one() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    support(&mut duel, catalog, WILD_WAVES);
    let lowest = character(&duel, A, 1);
    set_hp(&mut duel, lowest, 5);
    aura(&mut duel, B, Element::Pyro);

    effect(&mut duel, catalog, A, &damage("Hydro", 1, "OpponentActive"));
    let marked = holder(&duel, in_play(&duel, A, WILD_WAVES_IN_EFFECT)[0]);
    switch_to(&mut duel, catalog, 1);
    let next = loss(
        &mut duel,
        catalog,
        A,
        &damage("Physical", 1, "OpponentActive"),
    );

    assert_eq!((hp(&duel, A, 1), marked), (6, Some(lowest)));
    assert_eq!(next, 2);
    assert_eq!(in_play(&duel, A, WILD_WAVES_IN_EFFECT), []);
}

#[test]
fn searing_burn_cuts_a_pyro_elemental_skill_twice_a_round() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    support(&mut duel, catalog, SEARING_BURN);
    switch_to(&mut duel, catalog, 1);

    let costs: Vec<usize> = (0..3)
        .map(|_| {
            b_passes_once(&mut duel, catalog);
            skill_cost(&mut duel, catalog, A, SkillTag::Elemental)
        })
        .collect();

    assert_eq!(costs, [2, 2, 3]);
}

/// B passes unless it already has, so A keeps the turn.
fn b_passes_once(duel: &mut Duel, catalog: &CardCatalog) {
    if duel.current() == B {
        b_passes(duel, catalog);
    }
}

#[test]
fn amrita_grows_the_most_hurt_on_the_rounds_second_play() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    support(&mut duel, catalog, AMRITA);
    let hurt = character(&duel, A, 2);
    set_hp(&mut duel, hurt, 5);
    let before = max_hp(&duel, A, 2);

    play_new(&mut duel, catalog, A, FREE_EVENT, &[]);
    let after_one = max_hp(&duel, A, 2);
    play_new(&mut duel, catalog, A, FREE_EVENT, &[]);

    assert_eq!(after_one, before);
    assert_eq!((max_hp(&duel, A, 2), hp(&duel, A, 2)), (before + 2, 7));
}

#[test]
fn overgrow_adds_a_hydro_hit_after_the_rounds_first_reaction() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    support(&mut duel, catalog, OVERGROW);

    let losses: Vec<u32> = (0..2)
        .map(|_| {
            aura(&mut duel, B, Element::Pyro);
            loss(&mut duel, catalog, A, &damage("Hydro", 1, "OpponentActive"))
        })
        .collect();

    assert_eq!(losses, [3 + 1, 3]);
}

#[test]
fn turnfire_adds_one_to_pyro_and_geo_while_shielded() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    support(&mut duel, catalog, TURNFIRE);
    let bare = loss(&mut duel, catalog, A, &damage("Pyro", 1, "OpponentActive"));
    create(
        &mut duel,
        catalog,
        A,
        SHIELD,
        Place::CombatStatus { side: Side::Own },
    );

    let pyro = loss(&mut duel, catalog, A, &damage("Pyro", 1, "OpponentActive"));
    let physical = loss(
        &mut duel,
        catalog,
        A,
        &damage("Physical", 1, "OpponentActive"),
    );
    auras(&mut duel, catalog, 0, &[]);
    let geo = loss(&mut duel, catalog, A, &damage("Geo", 1, "OpponentActive"));

    assert_eq!((bare, pyro, physical, geo), (1, 2, 1, 2));
}

#[test]
fn turnfire_counts_a_shield_status_on_either_standby_character() {
    let catalog = pack!();

    let losses = [Target::Next, Target::Previous].map(|on| {
        let mut duel = table(catalog, PARTY, FOES);
        support(&mut duel, catalog, TURNFIRE);
        create(&mut duel, catalog, A, SHIELD_STATUS, Place::Status { on });

        loss(&mut duel, catalog, A, &damage("Pyro", 1, "OpponentActive"))
    });

    assert_eq!(losses, [2, 2]);
}

#[test]
fn remelting_shields_two_once_a_round_after_a_pyro_or_geo_hit() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    support(&mut duel, catalog, REMELTING);

    effect(&mut duel, catalog, A, &damage("Geo", 1, "OpponentActive"));
    effect(&mut duel, catalog, A, &damage("Pyro", 1, "OpponentActive"));

    let shield = in_play(&duel, A, SHIELD);
    assert_eq!(shield.len(), 1);
    assert_eq!(token(&duel, shield[0], TokenKey::LIFE), 2);
}

#[test]
fn thorn_frost_pierces_and_clears_cryo_and_dendro_foes_in_the_end_phase() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    support(&mut duel, catalog, THORN_FROST);
    auras(&mut duel, catalog, 0, &[Element::Cryo]);
    auras(&mut duel, catalog, 1, &[Element::Cryo, Element::Dendro]);

    pass_round(catalog, &mut duel);

    let hps = [0, 1, 2].map(|slot| hp(&duel, B, slot));
    assert_eq!(hps, [FOE_HP - 2, FOE_HP - 2, FOE_HP]);
    assert_eq!(
        (aura_of(&duel, B, 0), aura_of(&duel, B, 1)),
        (vec![], vec![])
    );
}

#[test]
fn cold_vine_strips_cryo_strikes_draws_and_heals_after_a_skill() {
    let catalog = pack!();
    let mut duel = table(catalog, [1301, 1201, 1101], FOES);
    support(&mut duel, catalog, COLD_VINE);
    auras(&mut duel, catalog, 0, &[Element::Cryo, Element::Dendro]);
    let hurt = character(&duel, A, 1);
    set_hp(&mut duel, hurt, 5);
    let cards = hand_size(&duel, A);

    let lost = skill_loss(&mut duel, catalog, SkillTag::Normal);

    assert_eq!(lost, 2 + 2);
    assert_eq!(aura_of(&duel, B, 0), [Element::Dendro]);
    assert_eq!((hand_size(&duel, A), hp(&duel, A, 1)), (cards + 1, 6));
}

#[test]
fn swift_bolt_charges_one_for_each_electro_foe_in_the_end_phase() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    support(&mut duel, catalog, SWIFT_BOLT);
    auras(&mut duel, catalog, 0, &[Element::Electro]);
    auras(&mut duel, catalog, 2, &[Element::Electro]);

    pass_round(catalog, &mut duel);

    assert_eq!((character_energy(&duel, A, 0), energy(&duel, A)), (2, 2));
}

#[test]
fn wind_force_adds_two_anemo_after_the_rounds_first_swirl() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    support(&mut duel, catalog, WIND_FORCE);

    let losses: Vec<u32> = (0..2)
        .map(|_| {
            aura(&mut duel, B, Element::Pyro);
            loss(&mut duel, catalog, A, &damage("Anemo", 1, "OpponentActive"))
        })
        .collect();

    assert_eq!(losses, [1 + 2, 1]);
}

#[test]
fn waterburst_strikes_for_two_anemo_once_a_round_when_healed() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    support(&mut duel, catalog, WATERBURST);
    let active = character(&duel, A, 0);
    set_hp(&mut duel, active, 5);
    let heal = r#"{"type": "Heal", "amount": 1, "target": "Active"}"#;

    effect(&mut duel, catalog, A, heal);
    effect(&mut duel, catalog, A, heal);

    assert_eq!(hp(&duel, B, 0), FOE_HP - 2);
}

#[test]
fn vortex_adds_one_to_a_swirl_and_heals_the_most_hurt() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    support(&mut duel, catalog, VORTEX);
    let hurt = character(&duel, A, 2);
    set_hp(&mut duel, hurt, 5);
    aura(&mut duel, B, Element::Pyro);

    let lost = loss(&mut duel, catalog, A, &damage("Anemo", 1, "OpponentActive"));

    assert_eq!((lost, hp(&duel, A, 2)), (2, 6));
}

#[test]
fn thunderbloom_blessings_cut_bursts_and_skills_while_a_catalyzing_field_is_out() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    support(&mut duel, catalog, SHATTERBOLT);
    support(&mut duel, catalog, NEXUS);
    let bare = skill_cost(&mut duel, catalog, A, SkillTag::Elemental);
    let place = Place::CombatStatus { side: Side::Own };
    create(&mut duel, catalog, A, CATALYZING_FIELD, place);

    let mut costs = Vec::new();
    for tag in [SkillTag::Burst, SkillTag::Burst, SkillTag::Elemental] {
        b_passes_once(&mut duel, catalog);
        costs.push(skill_cost(&mut duel, catalog, A, tag));
    }

    assert_eq!(bare, 3);
    assert_eq!(costs, [1, 3, 2]);
}

#[test]
fn thunderstrike_pierces_the_new_foe_for_one_more_each_switch_up_to_three() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    support(&mut duel, catalog, THUNDERSTRIKE);
    let switch = r#"{"type": "ChangeOnstage", "to": "Next"}"#;

    let losses: Vec<u32> = (0..4)
        .map(|_| {
            effect(&mut duel, catalog, B, switch);
            let active = duel.active(B).unwrap();

            FOE_HP - duel.character(active).unwrap().hp
        })
        .collect();

    assert_eq!(losses, [1, 2, 3, 1 + 3]);
}

#[test]
fn maximal_ferocity_stacks_burning_flame_and_a_free_card_sets_it_off() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    support(&mut duel, catalog, MAXIMAL_FEROCITY);
    aura(&mut duel, B, Element::Dendro);

    effect(&mut duel, catalog, A, &damage("Pyro", 1, "OpponentActive"));
    let flame = in_play(&duel, A, BURNING_FLAME)[0];
    let usages = token(&duel, flame, TokenKey::LIFE);
    let before = hp(&duel, B, 0);
    play_new(&mut duel, catalog, A, FREE_EVENT, &[]);

    assert_eq!(usages, 2);
    assert_eq!(before - hp(&duel, B, 0), 1);
    assert_eq!(token(&duel, flame, TokenKey::LIFE), 1);
}

#[test]
fn supreme_symphony_adds_one_to_burning_flame_per_costly_card_up_to_three() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    support(&mut duel, catalog, SUPREME_SYMPHONY);
    for _ in 0..3 {
        play_new(&mut duel, catalog, A, FILLER, &[]);
    }

    let place = Place::Summon { side: Side::Own };
    let flame = create(&mut duel, catalog, A, BURNING_FLAME, place);
    let before = hp(&duel, B, 0);

    let end_phase = r#"{"type": "TriggerEndPhase", "target": "Summons"}"#;
    effect(&mut duel, catalog, A, end_phase);

    assert_eq!(before - hp(&duel, B, 0), 1 + 3);
    assert!(!duel.in_play(flame));
}

#[test]
fn trails_amidst_the_forest_fog_pierces_once_more_on_the_rounds_first_electro_charged() {
    let catalog = pack!();
    let mut duel = table(catalog, ORORON, FOES);
    equip(&mut duel, catalog, TRAILS_AMIDST_THE_FOREST_FOG, 0);

    let losses: Vec<u32> = (0..2)
        .map(|_| {
            let before = hp(&duel, B, 1);
            aura(&mut duel, B, Element::Hydro);
            effect(
                &mut duel,
                catalog,
                A,
                &damage("Electro", 1, "OpponentActive"),
            );

            before - hp(&duel, B, 1)
        })
        .collect();

    assert_eq!(losses, [2, 1]);
}

#[test]
fn embrace_of_winds_makes_stormzone_cut_the_next_normal_attack_after_a_switch() {
    let catalog = pack!();
    let mut duel = table(catalog, VENTI, FOES);

    equip(&mut duel, catalog, EMBRACE_OF_WINDS, 0);
    let zones = (
        in_play(&duel, A, STORMZONE).len(),
        in_play(&duel, A, TALENT_STORMZONE).len(),
    );
    b_passes(&mut duel, catalog);
    let before = dice(&duel, A);
    switch_to(&mut duel, catalog, 1);
    let switch = before - dice(&duel, A);
    let harmony = in_play(&duel, A, WINDS_OF_HARMONY).len();
    let normal = skill_cost(&mut duel, catalog, A, SkillTag::Normal);

    assert_eq!(zones, (0, 1));
    assert_eq!((switch, harmony, normal), (0, 1, 2));
}

#[test]
fn embrace_of_winds_leaves_winds_of_harmony_only_after_a_switch_stormzone_cut() {
    let catalog = pack!();
    let mut duel = table(catalog, VENTI, FOES);
    equip(&mut duel, catalog, EMBRACE_OF_WINDS, 0);
    b_passes(&mut duel, catalog);

    effect(
        &mut duel,
        catalog,
        A,
        r#"{"type": "ChangeOnstage", "to": "Next"}"#,
    );
    let by_effect = in_play(&duel, A, WINDS_OF_HARMONY).len();
    switch_to(&mut duel, catalog, 0);

    assert_eq!(by_effect, 0);
    assert_eq!(in_play(&duel, A, WINDS_OF_HARMONY).len(), 1);
}

const GOLDFLAME_TYRANT: [u32; 3] = [2306, 1301, 1101];
const GOLDFLAME_STATE: u32 = 123061;
const FLYING_SWIRL: u32 = 123062;
const FLAMELORDS_BLESSING: u32 = 223061;
const YUMKASAUR_KING: [u32; 3] = [2704, 1301, 1101];
const WELL_FED_AND_STRONG: u32 = 127041;
const WELL_FED_AND_STURDY: u32 = 127042;
const THE_ALL_DEVOURER: u32 = 227041;
const JUEYUN_GUOBA: u32 = 333001;
const SATIATED: u32 = 303300;
const APEP: [u32; 3] = [2702, 1301, 1101];
const NPC_APEP: [u32; 3] = [4705, 1301, 1101];
const AWAKEN_MY_KINDRED: u32 = 127021;
const PROLIFERATED_ORGANISMS: [u32; 4] = [127022, 127023, 127024, 127025];
const OASIS_NOURISHMENT: u32 = 127026;
const REIGNITED_HEART_OF_OASIS: u32 = 127027;
const HEART_OF_OASIS: u32 = 127029;
const A_THOUSAND_YOUNG: u32 = 227021;
const HYDRO_TULPA: [u32; 3] = [2206, 1301, 1101];
const NPC_HYDRO_TULPA: [u32; 3] = [4210, 1301, 1101];
const HALF_TULPAS: [u32; 4] = [122061, 122062, 122063, 122064];
const ELEMENTAL_LIFEFORM_HYDRO: u32 = 222062;
const FLOW_CONVERGENCE: u32 = 222061;
const HILICHURL_ROGUE: [u32; 3] = [2205, 1301, 1101];
const MIST_BUBBLE_SLIME: u32 = 122051;
const MIST_BUBBLE_PRISON: u32 = 122052;
const BUBBLE_BATTLE_TACTICS: u32 = 1220511;
const FEATHERWEIGHT_FOAM: u32 = 222051;

fn all_in_play(duel: &Duel, who: Controller, ids: &[u32]) -> usize {
    ids.iter().map(|id| in_play(duel, who, *id).len()).sum()
}

fn fill_energy(duel: &mut Duel, slot: usize) {
    let guid = character(duel, A, slot);
    let state = duel.character_mut(guid).unwrap();
    state.energy = state.max_energy;
}

#[test]
fn rising_scorchwind_swirls_twice_and_each_swirl_takes_one_off_a_hit() {
    let catalog = pack!();
    let mut duel = table(catalog, GOLDFLAME_TYRANT, FOES);

    let scorchwind = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let swirl = in_play(&duel, A, FLYING_SWIRL)[0];
    let usages = token(&duel, swirl, TokenKey::LIFE);
    let taken = loss(
        &mut duel,
        catalog,
        B,
        &damage("Physical", 2, "OpponentActive"),
    );

    assert_eq!((scorchwind, usages, taken), (1, 2, 1));
    assert_eq!(token(&duel, swirl, TokenKey::LIFE), 1);
}

#[test]
fn goldflame_detonation_pierces_and_goldflame_burns_its_active_holder_in_the_end_phase() {
    let catalog = pack!();
    let mut duel = table(catalog, GOLDFLAME_TYRANT, FOES);

    let detonation = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let standby = FOE_HP - hp(&duel, B, 1);
    let before = [0, 1].map(|slot| hp(&duel, B, slot));
    pass_round(catalog, &mut duel);
    let burned = [0, 1].map(|slot| before[slot] - hp(&duel, B, slot));

    assert_eq!((detonation, standby), (3, 1));
    let fresh = in_play(&duel, A, GOLDFLAME_STATE);
    assert_eq!(burned, [1, 1]);
    assert_eq!(token(&duel, fresh[0], TokenKey::LIFE), 1);
}

#[test]
fn ancient_bloodline_attaches_goldflame_as_even_rounds_open() {
    let catalog = pack!();
    let mut duel = table(catalog, GOLDFLAME_TYRANT, FOES);

    pass_round(catalog, &mut duel);

    assert_eq!(in_play(&duel, A, GOLDFLAME_STATE).len(), 1);
}

#[test]
fn flamelords_blessing_feeds_goldflame_the_cost_of_a_random_discarded_hand_card() {
    let catalog = pack!();
    let mut duel = table(catalog, GOLDFLAME_TYRANT, FOES);
    fill_energy(&mut duel, 0);
    equip(&mut duel, catalog, FLAMELORDS_BLESSING, 0);
    duel.fields[A.index()].hand.clear();
    hand(&mut duel, A, FILLER);
    let before = hp(&duel, B, 0);

    b_passes(&mut duel, catalog);
    a_ends_round(&mut duel, catalog);

    assert_eq!(before - hp(&duel, B, 0), 1 + 3);
}

#[test]
fn gluttonous_rex_eats_twice_a_round_without_ever_being_satiated() {
    let catalog = pack!();
    let mut duel = table(catalog, YUMKASAUR_KING, FOES);
    let king = character(&duel, A, 0);
    let fed = |duel: &Duel| {
        all_in_play(duel, A, &[WELL_FED_AND_STRONG, WELL_FED_AND_STURDY])
            + (max_hp(duel, A, 0) - 8) as usize
    };

    let after: Vec<usize> = (0..3)
        .map(|_| {
            play_new(&mut duel, catalog, A, JUEYUN_GUOBA, &[king]);
            fed(&duel)
        })
        .collect();

    assert_eq!(after, [1, 2, 2]);
    assert_eq!(in_play(&duel, A, SATIATED), []);
}

#[test]
fn flying_fruit_draws_a_food_and_well_fed_and_strong_adds_up_to_two_to_a_hit() {
    let catalog = pack!();
    let mut duel = table(catalog, YUMKASAUR_KING, FOES);
    stack_deck(&mut duel, A, &[JUEYUN_GUOBA, FILLER, FILLER]);

    let fruit = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let place = Place::Status { on: Target::Active };
    let strong = create(&mut duel, catalog, A, WELL_FED_AND_STRONG, place);
    duel.cards
        .get_mut(&strong)
        .unwrap()
        .tokens
        .insert(TokenKey::LIFE, 3);
    let hit = loss(
        &mut duel,
        catalog,
        A,
        &damage("Physical", 1, "OpponentActive"),
    );

    assert_eq!((fruit, held(&duel, A, JUEYUN_GUOBA).len()), (2, 1));
    assert_eq!(hit, 3);
    assert_eq!(token(&duel, strong, TokenKey::LIFE), 1);
}

#[test]
fn the_all_devourer_feeds_the_foe_a_card_then_steals_its_costliest() {
    let catalog = pack!();
    let mut duel = table(catalog, YUMKASAUR_KING, FOES);
    let (ours, theirs) = (hand_size(&duel, A), hand_size(&duel, B));

    equip(&mut duel, catalog, THE_ALL_DEVOURER, 0);

    assert_eq!(
        (hand_size(&duel, A), hand_size(&duel, B)),
        (ours + 1, theirs)
    );
}

#[test]
fn awaken_my_kindred_summons_organisms_until_four_reignite_the_guardians_heart() {
    let catalog = pack!();
    let mut duel = table(catalog, APEP, FOES);
    let seeded = (
        in_deck(&duel, A, AWAKEN_MY_KINDRED),
        in_play(&duel, A, HEART_OF_OASIS).len(),
    );

    let stream = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let drawn = held(&duel, A, AWAKEN_MY_KINDRED);
    b_passes(&mut duel, catalog);
    let before = dice(&duel, A);
    play(&mut duel, catalog, A, drawn[0], &[]);
    let paid = before - dice(&duel, A);
    hand(&mut duel, A, AWAKEN_MY_KINDRED);
    let discard = r#"{"type": "DiscardCard", "card": 127021}"#;
    effect(&mut duel, catalog, A, discard);
    for _ in 0..2 {
        play_new(&mut duel, catalog, A, AWAKEN_MY_KINDRED, &[]);
    }

    assert_eq!(seeded, (5, 1));
    assert_eq!((stream, drawn.len(), paid), (2, 1, 1));
    assert_eq!(all_in_play(&duel, A, &PROLIFERATED_ORGANISMS), 4);
    assert_eq!(in_play(&duel, A, REIGNITED_HEART_OF_OASIS).len(), 1);
    assert_eq!(in_play(&duel, A, HEART_OF_OASIS), []);
}

#[test]
fn an_npc_guardian_gains_the_reignited_heart_after_four_organisms() {
    let catalog = pack!();
    let mut duel = table(catalog, NPC_APEP, FOES);
    let place = Place::Summon { side: Side::Own };

    for organism in PROLIFERATED_ORGANISMS {
        create(&mut duel, catalog, A, organism, place);
    }

    let heart = in_play(&duel, A, REIGNITED_HEART_OF_OASIS);
    assert_eq!(heart.len(), 1);
    assert_eq!(
        duel.cards[&heart[0]].attached_to,
        Some(character(&duel, A, 0))
    );
}

#[test]
fn reignited_heart_adds_three_and_spends_the_nourishment_on_healing() {
    let catalog = pack!();
    let mut duel = table(catalog, APEP, FOES);
    let place = Place::Status { on: Target::Active };
    create(&mut duel, catalog, A, REIGNITED_HEART_OF_OASIS, place);
    let combat = Place::CombatStatus { side: Side::Own };
    let nourishment = create(&mut duel, catalog, A, OASIS_NOURISHMENT, combat);
    duel.cards
        .get_mut(&nourishment)
        .unwrap()
        .tokens
        .insert(TokenKey::LIFE, 2);
    let guardian = character(&duel, A, 0);
    set_hp(&mut duel, guardian, 5);

    let strike = skill_loss(&mut duel, catalog, SkillTag::Normal);

    assert_eq!((strike, hp(&duel, A, 0)), (2 + 3, 7));
    assert_eq!(in_play(&duel, A, OASIS_NOURISHMENT), []);
}

#[test]
fn a_thousand_young_seeds_four_kindred_and_adds_one_to_each_organism() {
    let catalog = pack!();
    let mut duel = table(catalog, APEP, FOES);
    let before = in_deck(&duel, A, AWAKEN_MY_KINDRED);

    equip(&mut duel, catalog, A_THOUSAND_YOUNG, 0);
    let place = Place::Summon { side: Side::Own };
    create(&mut duel, catalog, A, PROLIFERATED_ORGANISMS[0], place);
    let end_phase = r#"{"type": "TriggerEndPhase", "target": "Summons"}"#;
    let organism = loss(&mut duel, catalog, A, end_phase);

    assert_eq!(in_deck(&duel, A, AWAKEN_MY_KINDRED), before + 4);
    assert_eq!(organism, 2);
}

#[test]
fn storm_surge_sets_off_a_summon_and_a_lost_half_tulpa_heals_the_tulpa() {
    let catalog = pack!();
    let mut duel = table(catalog, HYDRO_TULPA, FOES);
    let place = Place::Summon { side: Side::Own };
    let half = create(&mut duel, catalog, A, HALF_TULPAS[0], place);

    let surge = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let pierced = hp(&duel, A, 0);
    b_passes(&mut duel, catalog);
    let tide = skill_loss(&mut duel, catalog, SkillTag::Burst);

    assert_eq!((surge, pierced), (2 + 1, 9));
    assert_eq!(tide, 4 + 1);
    assert!(!duel.in_play(half));
    assert_eq!(hp(&duel, A, 0), 10);
}

#[test]
fn a_lost_half_tulpa_heals_an_npc_hydro_tulpa() {
    let catalog = pack!();
    let mut duel = table(catalog, NPC_HYDRO_TULPA, FOES);
    let tulpa = character(&duel, A, 0);
    set_hp(&mut duel, tulpa, 5);
    let place = Place::Summon { side: Side::Own };
    create(&mut duel, catalog, A, HALF_TULPAS[0], place);

    effect(
        &mut duel,
        catalog,
        A,
        r#"{"type": "DestroyCard", "target": "Summons", "card": 122061}"#,
    );

    assert_eq!(hp(&duel, A, 0), 5 + 2);
}

#[test]
fn branching_flow_splits_off_a_half_tulpa_once_a_round_when_another_summon_leaves() {
    let catalog = pack!();
    let mut duel = table(catalog, HYDRO_TULPA, FOES);
    let place = Place::Summon { side: Side::Own };
    let remove = r#"{"type": "DestroyCard", "target": "Summons", "card": 115}"#;

    for _ in 0..2 {
        create(&mut duel, catalog, A, BURNING_FLAME, place);
        effect(&mut duel, catalog, A, remove);
    }

    assert_eq!(hp(&duel, A, 0), 10 - 2);
    assert_eq!(all_in_play(&duel, A, &HALF_TULPAS), 1);
}

#[test]
fn flow_convergence_shells_the_tulpa_in_hydro_and_splits_a_half_tulpa_on_a_declared_end() {
    let catalog = pack!();
    let mut duel = table(catalog, HYDRO_TULPA, FOES);

    equip(&mut duel, catalog, FLOW_CONVERGENCE, 0);
    let shelled = in_play(&duel, A, ELEMENTAL_LIFEFORM_HYDRO).len();
    let hydro = loss(&mut duel, catalog, B, &damage("Hydro", 2, "OpponentActive"));
    pass_round(catalog, &mut duel);

    assert_eq!((shelled, hydro), (1, 0));
    assert_eq!(all_in_play(&duel, A, &HALF_TULPAS), 1);
    assert_eq!(hp(&duel, A, 0), 10 - 2);
}

fn prisons(duel: &Duel) -> usize {
    let id = CardId(MIST_BUBBLE_PRISON);

    duel.cards
        .values()
        .filter(|card| card.id == id && card.zone == Zone::Modify)
        .count()
}

#[test]
fn bubblefloat_blitz_hands_a_slime_whose_technique_prepares_a_prison() {
    let catalog = pack!();
    let mut duel = table(catalog, HILICHURL_ROGUE, FOES);

    let blitz = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let slime = held(&duel, A, MIST_BUBBLE_SLIME);
    b_passes(&mut duel, catalog);
    let rogue = character(&duel, A, 0);
    play(&mut duel, catalog, A, slime[0], &[rogue]);
    let before = hp(&duel, B, 0);
    use_technique(&mut duel, catalog, A, BUBBLE_BATTLE_TACTICS);

    assert_eq!((blitz, slime.len()), (4, 1));
    assert_eq!(token(&duel, slime[0], TokenKey::LIFE), 1);
    assert_eq!((before - hp(&duel, B, 0), prisons(&duel)), (1, 1));
}

#[test]
fn featherweight_foam_cuts_a_technique_by_one_die_once_a_round() {
    let catalog = pack!();
    let mut duel = table(catalog, HILICHURL_ROGUE, FOES);
    equip(&mut duel, catalog, FEATHERWEIGHT_FOAM, 0);
    b_passes(&mut duel, catalog);
    let rogue = character(&duel, A, 0);
    let slime = hand(&mut duel, A, MIST_BUBBLE_SLIME);
    play(&mut duel, catalog, A, slime, &[rogue]);

    let before = dice(&duel, A);
    use_technique(&mut duel, catalog, A, BUBBLE_BATTLE_TACTICS);

    assert_eq!(dice(&duel, A), before);
}

const SPIRITSPEAKER: [u32; 3] = [2105, 1201, 1301];
const RADIANT_HUES: u32 = 121051;
const RADIANT_REFLECTION: u32 = 121052;
/// Icicle, Echoes, Manifestation, Pillar, Solid Ice and Swift Shadow.
const HUES_ENHANCEMENTS: [u32; 6] = [121054, 121055, 121056, 121057, 121058, 121059];
const FLOW_OF_FORMS: u32 = 221051;
const BATTLE_PLAN: u32 = 172;

fn enhance(duel: &mut Duel, catalog: &CardCatalog, id: u32, selections: i32) {
    let card = create(
        duel,
        catalog,
        A,
        id,
        Place::CombatStatus { side: Side::Own },
    );
    duel.cards
        .get_mut(&card)
        .unwrap()
        .tokens
        .insert(COUNTER, selections);
}

#[test]
fn radiance_in_flux_puts_radiant_hues_third_and_offers_an_enhancement_four_times() {
    let catalog = pack!();
    let mut duel = table(catalog, SPIRITSPEAKER, FOES);

    let mut uses = Vec::new();
    for round in 0..5 {
        give_omni(&mut duel, A, DICE);
        let loss = skill_loss(&mut duel, catalog, SkillTag::Elemental);
        let deck = &duel.fields[A.index()].deck;
        let third = duel.cards[&deck[deck.len() - 3]].id;
        let offered = matches!(duel.awaiting(), Awaiting::Discover { .. });
        if offered {
            pick(&mut duel, catalog, A);
        }

        if round == 0 {
            b_passes(&mut duel, catalog);
        }

        uses.push((loss, third, offered));
    }

    let selections: i32 = HUES_ENHANCEMENTS
        .iter()
        .flat_map(|id| in_play(&duel, A, *id))
        .map(|card| token(&duel, card, COUNTER))
        .sum();
    assert_eq!(uses[0], (1, CardId(RADIANT_HUES), true));
    let offers: Vec<bool> = uses.iter().map(|(_, _, offered)| *offered).collect();
    assert_eq!(offers, [true, true, true, true, false]);
    assert_eq!(selections, 4);
}

#[test]
fn radiant_hues_shields_two_and_each_enhancement_adds_once_per_selection() {
    let catalog = pack!();
    let mut duel = table(catalog, SPIRITSPEAKER, FOES);
    for id in HUES_ENHANCEMENTS {
        enhance(&mut duel, catalog, id, 2);
    }

    let cards = hand_size(&duel, A);

    let icicle = foe_loss(&mut duel, |duel| {
        play_new(duel, catalog, A, RADIANT_HUES, &[]);
    });

    let drawn = hand_size(&duel, A) - cards;
    let shields = shield_points(&duel);
    let reduced = marks(&duel, A, CardMark::CostReduction).0;
    let active = duel.active(A).unwrap();
    let plan = duel.character(active).unwrap().attachments.clone();
    let reflection = in_play(&duel, A, RADIANT_REFLECTION);
    let echoes = foe_loss(&mut duel, |duel| {
        pass_round(catalog, duel);
    });

    assert_eq!((icicle, drawn, shields, reduced), (2, 2, 2 + 2, 2));
    let plans: Vec<i32> = plan
        .iter()
        .filter(|card| duel.cards[card].id == CardId(BATTLE_PLAN))
        .map(|card| token(&duel, *card, TokenKey::LIFE))
        .collect();
    assert_eq!(plans, [2]);
    assert_eq!((reflection.len(), echoes), (1, 2));
}

/// HP `B`'s active character loses to what `act` does.
fn foe_loss(duel: &mut Duel, act: impl FnOnce(&mut Duel)) -> u32 {
    let target = duel.active(B).unwrap();
    let before = duel.character(target).unwrap().hp;
    act(duel);

    before - duel.character(target).unwrap().hp
}

#[test]
fn iridescent_silhouette_spreads_three_radiant_hues_and_flow_of_forms_shields_once_a_round() {
    let catalog = pack!();
    let mut duel = table(catalog, SPIRITSPEAKER, FOES);
    let spread = in_deck(&duel, A, RADIANT_HUES);

    equip(&mut duel, catalog, FLOW_OF_FORMS, 0);
    let handed = held(&duel, A, RADIANT_HUES);
    play(&mut duel, catalog, A, handed[0], &[]);
    let first = shield_points(&duel);
    b_passes(&mut duel, catalog);
    play_new(&mut duel, catalog, A, RADIANT_HUES, &[]);

    assert_eq!((spread, handed.len()), (3, 1));
    assert_eq!((first, shield_points(&duel)), (4, 6));
}

const RING_DANCER: [u32; 3] = [2703, 1201, 1301];
const SERPENT_BLESSING: u32 = 127033;
const SPIRIT_OF_OMEN: u32 = 127032;
const VINY_RAZORSCALE: u32 = 1_270_321;
const SPIRIT_SERPENTS_SWIRL: u32 = 227031;

fn technique_loss(duel: &mut Duel, catalog: &CardCatalog) -> u32 {
    fill_energy(duel, 0);

    foe_loss(duel, |duel| {
        use_technique(duel, catalog, A, VINY_RAZORSCALE);
    })
}

#[test]
fn spiraling_whirl_blesses_the_serpent_technique_and_the_burst_hands_it_once_a_match() {
    let catalog = pack!();
    let mut duel = table(catalog, RING_DANCER, FOES);

    let whirl = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let blessing = in_play(&duel, A, SERPENT_BLESSING);
    let blessings = token(&duel, blessing[0], TokenKey::LIFE);
    b_passes(&mut duel, catalog);
    let awakening = skill_loss(&mut duel, catalog, SkillTag::Burst);
    skill_loss(&mut duel, catalog, SkillTag::Burst);
    let spirits = held(&duel, A, SPIRIT_OF_OMEN);
    let dancer = character(&duel, A, 0);
    play(&mut duel, catalog, A, spirits[0], &[dancer]);
    let blessed = technique_loss(&mut duel, catalog);
    let spared = token(&duel, spirits[0], TokenKey::LIFE);
    let plain = technique_loss(&mut duel, catalog);

    assert_eq!((whirl, blessings), (3, 1));
    assert_eq!((awakening, spirits.len()), (4, 1));
    assert_eq!((blessed, spared), (2, 2));
    assert!(in_play(&duel, A, SERPENT_BLESSING).is_empty());
    assert_eq!((plain, token(&duel, spirits[0], TokenKey::LIFE)), (1, 1));
}

#[test]
fn spirit_serpents_swirl_strikes_once_a_round_on_switching_to_the_serpent_holder() {
    let catalog = pack!();
    let mut duel = table(catalog, RING_DANCER, FOES);
    equip(&mut duel, catalog, SPIRIT_SERPENTS_SWIRL, 0);
    b_passes(&mut duel, catalog);
    let holder = character(&duel, A, 1);
    play_new(&mut duel, catalog, A, SPIRIT_OF_OMEN, &[holder]);

    let first = foe_loss(&mut duel, |duel| switch_to(duel, catalog, 1));
    switch_to(&mut duel, catalog, 0);
    let second = foe_loss(&mut duel, |duel| switch_to(duel, catalog, 1));

    assert_eq!((first, second), (1, 0));
}

const FIELD_GENERATOR: [u32; 3] = [2605, 1301, 1101];
const LOW_GRAVITY_BACKGROUND: u32 = 126051;
const SHOCK_BLAST: u32 = 126052;
const FORCE_FIELD_MANIPULATION: u32 = 126054;
const GRAVITY_FIELD: u32 = 226051;

#[test]
fn point_null_makes_two_efficient_switches_and_field_reduction_cuts_standby_normal_attacks() {
    let catalog = pack!();
    let mut duel = table(catalog, FIELD_GENERATOR, FOES);

    let point_null = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let switches = in_play(&duel, A, EFFICIENT_SWITCH);
    let efficient = token(&duel, switches[0], TokenKey::LIFE);
    b_passes(&mut duel, catalog);
    let reduction = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let fields: Vec<CardGuid> = in_play(&duel, A, FORCE_FIELD_MANIPULATION)
        .into_iter()
        .filter_map(|card| duel.cards[&card].attached_to)
        .collect();
    let before = dice(&duel, A);
    switch_to(&mut duel, catalog, 1);
    let switch_cost = before - dice(&duel, A);
    let normal_cost = skill_cost(&mut duel, catalog, A, SkillTag::Normal);

    assert_eq!((point_null, efficient), (2, 2));
    assert_eq!(reduction, 3);
    assert_eq!(fields, [character(&duel, A, 1), character(&duel, A, 2)]);
    assert_eq!((switch_cost, normal_cost), (0, 2));
}

#[test]
fn low_gravity_evades_and_moves_on_each_skill_user_and_shock_blast_spares_the_evaded() {
    let catalog = pack!();
    let mut duel = table(catalog, FIELD_GENERATOR, FOES);
    let own = Place::CombatStatus { side: Side::Own };
    create(&mut duel, catalog, A, LOW_GRAVITY_BACKGROUND, own);
    create(&mut duel, catalog, A, SHOCK_BLAST, own);

    attack(&mut duel, catalog, A, SkillTag::Normal);
    let moved = duel.active(A) == Some(character(&duel, A, 1));
    attack(&mut duel, catalog, B, SkillTag::Normal);
    let foe_moved = duel.active(B) == Some(character(&duel, B, 1));
    let before: Vec<u32> = (0..3).map(|slot| hp(&duel, B, slot)).collect();
    pass_round(catalog, &mut duel);
    let lost: Vec<u32> = (0..3)
        .map(|slot| before[slot] - hp(&duel, B, slot))
        .collect();

    assert!(moved && foe_moved);
    assert_eq!(lost, [0, 1, 1]);
}

#[test]
fn gravity_field_moves_a_side_on_as_it_declares_the_end_and_adds_one_to_two_plunges_a_round() {
    let catalog = pack!();
    let mut duel = table(catalog, FIELD_GENERATOR, FOES);
    equip(&mut duel, catalog, GRAVITY_FIELD, 0);
    switch_to(&mut duel, catalog, 1);
    b_passes(&mut duel, catalog);
    let foe_moved = duel.active(B) == Some(character(&duel, B, 1));

    let first = skill_loss(&mut duel, catalog, SkillTag::Normal);
    switch_to(&mut duel, catalog, 2);
    let second = skill_loss(&mut duel, catalog, SkillTag::Normal);
    switch_to(&mut duel, catalog, 0);
    let third = skill_loss(&mut duel, catalog, SkillTag::Normal);

    assert!(foe_moved);
    assert_eq!((first, second, third), (3, 3, 2));
}

const FROST_OPERATIVE: [u32; 3] = [2104, 1201, 1301];
const ONSLAUGHT_STANCE: u32 = 121042;
const RIMEFLOW_RAPIER: u32 = 221041;

fn bonds(duel: &Duel, who: Controller, slot: usize) -> i32 {
    let holder = duel.character(character(duel, who, slot)).unwrap();

    holder
        .attachments
        .iter()
        .filter(|card| duel.cards[card].id == CardId(BOND_OF_LIFE))
        .map(|card| token(duel, *card, TokenKey::LIFE))
        .sum()
}

#[test]
fn blood_bonded_shadow_bonds_the_foe_for_the_skills_damage_less_two() {
    let catalog = pack!();
    let mut duel = table(catalog, FROST_OPERATIVE, FOES);

    let frosty = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let after_frosty = bonds(&duel, B, 0);
    b_passes(&mut duel, catalog);
    let onslaught = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let after_onslaught = bonds(&duel, B, 0);
    skill_loss(&mut duel, catalog, SkillTag::Normal);

    assert_eq!((frosty, after_frosty), (3, 1));
    assert_eq!((onslaught, after_onslaught), (5, 1 + 3));
    assert_eq!(bonds(&duel, B, 0), 4);
    assert_eq!(in_play(&duel, A, ONSLAUGHT_STANCE).len(), 1);
}

#[test]
fn onslaught_stance_pierces_each_bonded_foe_in_two_end_phases() {
    let catalog = pack!();
    let mut duel = table(catalog, FROST_OPERATIVE, FOES);
    attack(&mut duel, catalog, A, SkillTag::Burst);

    let mut pierced = Vec::new();
    for _ in 0..3 {
        let before: Vec<u32> = (0..3).map(|slot| hp(&duel, B, slot)).collect();
        next_round(&mut duel, catalog);
        let lost: Vec<u32> = (0..3)
            .map(|slot| before[slot] - hp(&duel, B, slot))
            .collect();
        pierced.push(lost);
    }

    assert_eq!(pierced, [[1, 0, 0], [1, 0, 0], [0, 0, 0]]);
}

#[test]
fn rimeflow_rapier_uses_frosty_interjection_and_doubles_the_foes_bond_of_life() {
    let catalog = pack!();
    let mut duel = table(catalog, FROST_OPERATIVE, FOES);

    let frosty = foe_loss(&mut duel, |duel| {
        equip(duel, catalog, RIMEFLOW_RAPIER, 0);
    });

    assert_eq!((frosty, bonds(&duel, B, 0)), (3, 2));
}

const PRIMAL_FIRE: [u32; 3] = [2305, 1201, 1301];
const RESENTMENT: u32 = 123051;
const UNDYING_FURY: u32 = 223051;
const UNDYING_FURY_IN_EFFECT: u32 = 223052;

fn deck_size(duel: &Duel, who: Controller) -> usize {
    duel.fields[who.index()].deck.len()
}

fn resentment(duel: &Duel) -> i32 {
    in_play(duel, A, RESENTMENT)
        .first()
        .map_or(0, |card| token(duel, *card, TokenKey::LIFE))
}

#[test]
fn severing_primal_fire_discards_both_decks_and_every_six_discards_breed_resentment() {
    let catalog = pack!();
    let mut duel = table(catalog, PRIMAL_FIRE, FOES);
    let decks = [deck_size(&duel, A), deck_size(&duel, B)];

    let feathers = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    b_passes(&mut duel, catalog);
    let standby = hp(&duel, B, 1);
    let severing = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let pierced = standby - hp(&duel, B, 1);
    let discarded = [
        decks[0] - deck_size(&duel, A),
        decks[1] - deck_size(&duel, B),
    ];
    let after_burst = resentment(&duel);
    let fifth = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let sixth = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let after_six = resentment(&duel);
    let claw = skill_loss(&mut duel, catalog, SkillTag::Normal);

    assert_eq!((feathers, severing, pierced), (3, 1, 1));
    assert_eq!((discarded, after_burst), ([4, 3], 1));
    assert_eq!((fifth, sixth, after_six), (3 + 1, 3 + 1, 2));
    assert_eq!(claw, 2 + 2);
}

#[test]
fn resentment_adds_to_the_bursts_piercing_and_a_tune_is_no_discard() {
    let catalog = pack!();
    let mut duel = table(catalog, PRIMAL_FIRE, FOES);
    let lord = character(&duel, A, 0);
    let card = duel.fields[A.index()].hand[0];
    duel.apply(catalog, A, Operation::Tune { card, die: 0 }, T0)
        .unwrap();
    let tuned = token(&duel, lord, COUNTER);
    let stacks = r#"{"type": "CreateCard", "card": 123051, "usage": 2,
        "place": {"type": "Status", "on": "Character"}}"#;
    effect(&mut duel, catalog, A, stacks);

    let standby = hp(&duel, B, 1);
    let severing = skill_loss(&mut duel, catalog, SkillTag::Burst);

    assert_eq!(tuned, 0);
    assert_eq!((severing, standby - hp(&duel, B, 1)), (1 + 2, 1 + 2));
}

#[test]
fn undying_fury_charges_and_strengthens_once_a_round_when_the_foe_plays_an_outside_card() {
    let catalog = pack!();
    let mut duel = table(catalog, PRIMAL_FIRE, FOES);
    equip(&mut duel, catalog, UNDYING_FURY, 0);
    attack(&mut duel, catalog, A, SkillTag::Normal);
    let before = energy(&duel, A);

    play_new(&mut duel, catalog, B, FREE_EVENT, &[]);
    play_new(&mut duel, catalog, B, FREE_EVENT, &[]);
    let charged = energy(&duel, A) - before;
    let fury = in_play(&duel, A, UNDYING_FURY_IN_EFFECT).len();
    b_passes(&mut duel, catalog);
    let claw = skill_loss(&mut duel, catalog, SkillTag::Normal);

    assert_eq!((charged, fury, claw), (1, 1, 2 + 1));
    assert_eq!(in_play(&duel, A, UNDYING_FURY_IN_EFFECT).len(), 0);
}

const ALHAITHAM: [u32; 3] = [1706, 1201, 1301];
const CHISEL_LIGHT_MIRROR: u32 = 117061;
const STRUCTURATION: u32 = 217061;

fn mirror(duel: &Duel) -> i32 {
    in_play(duel, A, CHISEL_LIGHT_MIRROR)
        .first()
        .map_or(0, |card| token(duel, *card, TokenKey::ROUND_COUNT))
}

#[test]
fn chisel_light_mirror_turns_physical_dendro_and_a_charged_attack_lengthens_it_to_three() {
    let catalog = pack!();
    let mut duel = table(catalog, ALHAITHAM, FOES);

    let elaboration = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let applied = mirror(&duel);
    b_passes(&mut duel, catalog);
    give_omni(&mut duel, A, DICE - 1);
    let plain = skill_loss(&mut duel, catalog, SkillTag::Normal);
    let after_plain = mirror(&duel);
    let charged = charged_loss(&mut duel, catalog);
    let after_charged = mirror(&duel);
    charged_loss(&mut duel, catalog);

    let foe = duel.active(B).unwrap();
    assert_eq!((elaboration, applied), (2, 2));
    assert_eq!((plain, after_plain), (2 + 1, 2));
    assert_eq!((charged, after_charged), (2 + 1, 3));
    assert_eq!(mirror(&duel), 3);
    assert!(
        duel.character(foe)
            .unwrap()
            .aura
            .elements()
            .contains(&Element::Dendro)
    );
}

#[test]
fn fetters_of_phenomena_adds_the_rounds_it_consumes_and_reapplies_the_rest() {
    let catalog = pack!();
    let mut duel = table(catalog, ALHAITHAM, FOES);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    b_passes(&mut duel, catalog);

    let mut bursts = Vec::new();
    for elemental_first in [false, false, true, false] {
        give_omni(&mut duel, A, DICE);
        if elemental_first {
            attack(&mut duel, catalog, A, SkillTag::Elemental);
        }

        let loss = skill_loss(&mut duel, catalog, SkillTag::Burst);
        bursts.push((loss, mirror(&duel)));
    }

    assert_eq!(bursts, [(4 + 2, 1), (4 + 1, 2), (4 + 3, 0), (4, 3)]);
}

#[test]
fn structuration_bursts_on_equip_and_a_consumed_mirror_always_returns_at_three_with_a_card() {
    let catalog = pack!();
    let mut duel = table(catalog, ALHAITHAM, FOES);

    fill_energy(&mut duel, 0);
    let equipped = foe_loss(&mut duel, |duel| {
        equip(duel, catalog, STRUCTURATION, 0);
    });

    let unconsumed = mirror(&duel);
    b_passes(&mut duel, catalog);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    let cards = hand_size(&duel, A);
    let fetters = skill_loss(&mut duel, catalog, SkillTag::Burst);

    assert_eq!((equipped, unconsumed), (4, 3));
    assert_eq!((fetters, mirror(&duel)), (4 + 3, 3));
    assert_eq!(hand_size(&duel, A), cards + 1);
}

const NAHIDA: [u32; 3] = [1703, 1201, 1401];
const NAHIDA_WITH_PYRO: [u32; 3] = [1703, 1301, 1101];
const SEED_OF_SKANDHA: u32 = 117031;
const SHRINE_OF_MAYA: u32 = 117032;
const LONG_SHRINE_OF_MAYA: u32 = 117033;
const STORED_KNOWLEDGE: u32 = 217031;

fn seeds(duel: &Duel) -> Vec<i32> {
    (0..3)
        .map(|slot| {
            let holder = duel.character(character(duel, B, slot)).unwrap();
            holder
                .attachments
                .iter()
                .filter(|card| duel.cards[card].id == CardId(SEED_OF_SKANDHA))
                .map(|card| token(duel, *card, TokenKey::LIFE))
                .sum()
        })
        .collect()
}

/// HP each of `B`'s standby characters loses to `A` burning its active one.
fn seeds_set_off(duel: &mut Duel, catalog: &CardCatalog) -> Vec<u32> {
    let before = [hp(duel, B, 1), hp(duel, B, 2)];
    effect(duel, catalog, A, &damage("Pyro", 1, "OpponentActive"));

    vec![before[0] - hp(duel, B, 1), before[1] - hp(duel, B, 2)]
}

#[test]
fn all_schemes_to_know_seeds_the_target_then_every_foe_and_a_reaction_pierces_each_seed() {
    let catalog = pack!();
    let mut duel = table(catalog, NAHIDA, FOES);

    let schemes = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let first = seeds(&duel);
    b_passes(&mut duel, catalog);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    let second = seeds(&duel);
    let pierced = seeds_set_off(&mut duel, catalog);

    assert_eq!((schemes, first), (2, vec![2, 0, 0]));
    assert_eq!(second, [2, 2, 2]);
    assert_eq!(pierced, [1, 1]);
    assert_eq!(seeds(&duel), [1, 2, 2]);
}

#[test]
fn illusory_heart_raises_a_shrine_that_adds_one_to_each_reaction() {
    let catalog = pack!();
    let mut duel = table(catalog, NAHIDA, FOES);

    let heart = skill_loss(&mut duel, catalog, SkillTag::Burst);
    let shrines = in_play(&duel, A, SHRINE_OF_MAYA);
    let burning = loss(&mut duel, catalog, A, &damage("Pyro", 1, "OpponentActive"));

    assert_eq!((heart, shrines.len()), (4, 1));
    assert_eq!(token(&duel, shrines[0], TokenKey::ROUND_COUNT), 2);
    assert_eq!(burning, 1 + 1 + 1);
}

#[test]
fn stored_knowledge_lengthens_the_shrine_with_hydro_and_feeds_the_seeds_with_electro() {
    let catalog = pack!();
    let mut duel = table(catalog, NAHIDA, FOES);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    b_passes(&mut duel, catalog);
    attack(&mut duel, catalog, A, SkillTag::Elemental);

    fill_energy(&mut duel, 0);
    equip(&mut duel, catalog, STORED_KNOWLEDGE, 0);
    let shrines = in_play(&duel, A, LONG_SHRINE_OF_MAYA);
    let fed = seeds(&duel);
    let pierced = seeds_set_off(&mut duel, catalog);

    assert_eq!(shrines.len(), 1);
    assert_eq!(token(&duel, shrines[0], TokenKey::ROUND_COUNT), 3);
    assert_eq!(fed, [3, 3, 3]);
    assert_eq!(pierced, [1, 1]);
    let standby = duel.character(character(&duel, B, 1)).unwrap();
    assert!(standby.aura.elements().is_empty());
}

#[test]
fn stored_knowledge_with_pyro_turns_the_seeds_piercing_into_dendro() {
    let catalog = pack!();
    let mut duel = table(catalog, NAHIDA_WITH_PYRO, FOES);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    b_passes(&mut duel, catalog);
    attack(&mut duel, catalog, A, SkillTag::Elemental);

    fill_energy(&mut duel, 0);
    equip(&mut duel, catalog, STORED_KNOWLEDGE, 0);
    let shrines = in_play(&duel, A, SHRINE_OF_MAYA);
    let pierced = seeds_set_off(&mut duel, catalog);

    assert_eq!(shrines.len(), 1);
    assert_eq!(pierced, [1, 1]);
    let standby = duel.character(character(&duel, B, 1)).unwrap();
    assert_eq!(standby.aura.elements(), [Element::Dendro]);
}

const EMPEROR: [u32; 3] = [2304, 1201, 1301];
const ARMORED_CRAB_CARAPACE: u32 = 123041;
const MOLTEN_MAIL: u32 = 223041;

fn carapace(duel: &Duel) -> i32 {
    in_play(duel, A, ARMORED_CRAB_CARAPACE)
        .first()
        .map_or(0, |card| token(duel, *card, TokenKey::LIFE))
}

#[test]
fn imperial_panoply_starts_at_five_and_swallows_other_shields_after_an_action() {
    let catalog = pack!();
    let mut duel = table(catalog, EMPEROR, FOES);
    let start = carapace(&duel);
    let shield = r#"{"type": "CreateCard", "card": 203, "usage": 2,
        "place": {"type": "CombatStatus", "side": "Own"}}"#;
    effect(&mut duel, catalog, A, shield);

    attack(&mut duel, catalog, A, SkillTag::Normal);

    assert_eq!(start, 5);
    assert_eq!(in_play(&duel, A, SHIELD), []);
    assert_eq!(carapace(&duel), 5 + 2);
}

#[test]
fn imperial_panoply_keeps_other_shields_through_a_switch_an_effect_made() {
    let catalog = pack!();
    let mut duel = table(catalog, EMPEROR, FOES);
    let shield = r#"{"type": "CreateCard", "card": 203, "usage": 2,
        "place": {"type": "CombatStatus", "side": "Own"}}"#;
    let switch = r#"{"type": "ChangeOnstage", "to": "Next"}"#;
    effect(&mut duel, catalog, A, shield);

    effect(&mut duel, catalog, A, switch);

    assert_eq!(in_play(&duel, A, SHIELD).len(), 1);
    assert_eq!(carapace(&duel), 5);
}

#[test]
fn buster_blaze_adds_one_at_seven_stacks_and_searing_blast_grows_with_each_pair() {
    let catalog = pack!();
    let mut duel = table(catalog, EMPEROR, FOES);

    let first = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    b_passes(&mut duel, catalog);
    let second = skill_loss(&mut duel, catalog, SkillTag::Elemental);
    let stacks = carapace(&duel);
    let standby = hp(&duel, B, 1);
    let before = hp(&duel, B, 0);
    attack(&mut duel, catalog, A, SkillTag::Burst);

    assert_eq!((first, second, stacks), (1, 2, 9));
    assert_eq!(before - hp(&duel, B, 0), 1 + 4);
    assert_eq!(standby - hp(&duel, B, 1), 2);
}

#[test]
fn molten_mail_applies_pyro_and_gains_two_stacks_once_a_round_when_a_shield_leaves() {
    let catalog = pack!();
    let mut duel = table(catalog, EMPEROR, FOES);
    equip(&mut duel, catalog, MOLTEN_MAIL, 0);
    let emperor = duel.character(character(&duel, A, 0)).unwrap();
    let pyro = emperor.aura.elements().to_vec();
    let start = carapace(&duel);
    let shield = r#"{"type": "CreateCard", "card": 203, "usage": 1,
        "place": {"type": "CombatStatus", "side": "Own"}}"#;
    let drop = r#"{"type": "DestroyCard", "target": "CombatStatuses", "card": 203}"#;

    for _ in 0..2 {
        effect(&mut duel, catalog, A, shield);
        effect(&mut duel, catalog, A, drop);
    }

    assert_eq!(pyro, [Element::Pyro]);
    assert_eq!(carapace(&duel), start + 2);
}

#[test]
fn the_gcg81_slice_four_is_playable() {
    let catalog = pack!();
    let cards = [
        SPIRITSPEAKER[0],
        FLOW_OF_FORMS,
        RING_DANCER[0],
        SPIRIT_SERPENTS_SWIRL,
        FIELD_GENERATOR[0],
        GRAVITY_FIELD,
        FROST_OPERATIVE[0],
        RIMEFLOW_RAPIER,
        PRIMAL_FIRE[0],
        UNDYING_FURY,
        ALHAITHAM[0],
        STRUCTURATION,
        NAHIDA[0],
        STORED_KNOWLEDGE,
        EMPEROR[0],
        MOLTEN_MAIL,
        OVERLOAD_BLESSING,
    ];

    let unplayable: Vec<u32> = cards
        .into_iter()
        .filter(|id| !catalog.is_playable(CardId(*id)))
        .collect();

    assert_eq!(unplayable, Vec::<u32>::new());
}

const OVERLOAD_BLESSING: u32 = 331012;
const PURSUING_FIRE: u32 = 303121;

#[test]
fn overload_blessing_offers_pursuing_fire_or_thunderstrike_after_an_overloaded_and_leaves() {
    let catalog = pack!();
    let mut duel = table(catalog, [1301, 1201, 1101], FOES);
    play_new(&mut duel, catalog, A, OVERLOAD_BLESSING, &[]);
    aura(&mut duel, B, Element::Electro);

    attack(&mut duel, catalog, A, SkillTag::Elemental);
    let offer = offered(&duel);
    let left = in_play(&duel, A, OVERLOAD_BLESSING).len();
    pick_card(&mut duel, catalog, A, PURSUING_FIRE);

    assert_eq!(offer, [PURSUING_FIRE, THUNDERSTRIKE]);
    assert_eq!(left, 0);
    assert_eq!(held(&duel, A, PURSUING_FIRE).len(), 1);
}

#[test]
fn pursuing_fire_draws_and_plays_the_costliest_card_free_after_three_opposing_switches() {
    let catalog = pack!();
    let mut duel = table(catalog, PARTY, FOES);
    play_new(&mut duel, catalog, A, PURSUING_FIRE, &[]);
    let switch = r#"{"type": "ChangeOnstage", "to": "OpponentNext"}"#;
    for _ in 0..3 {
        effect(&mut duel, catalog, A, switch);
    }

    attack(&mut duel, catalog, A, SkillTag::Normal);
    let (cards, rolled) = (hand_size(&duel, A), dice(&duel, A));

    b_passes(&mut duel, catalog);

    let fire = in_play(&duel, A, PURSUING_FIRE)[0];
    assert_eq!(in_play(&duel, A, FILLER).len(), 1);
    assert_eq!((hand_size(&duel, A), dice(&duel, A)), (cards, rolled));
    assert_eq!(token(&duel, fire, COUNTER), 0);
}

const SKIRK: [u32; 3] = [1116, 1201, 1301];
const SEVEN_PHASE_SKIRK: u32 = 6605;
const MENTORSHIP: u32 = 111161;
const SEVEN_PHASE_FLASH: u32 = 111162;
const VOID_RIFT: u32 = 111163;
const FAR_TO_FALL: u32 = 211161;
const HAVOC_RUIN: u32 = 11163;
const HAVOC_EXTINCTION: u32 = 11165;

fn subtlety(duel: &Duel) -> i32 {
    token(duel, character(duel, A, 0), TokenKey::SKIRK_SPECIAL_ENERGY)
}

fn set_subtlety(duel: &mut Duel, value: i32) {
    let skirk = character(duel, A, 0);
    let tokens = &mut duel.cards.get_mut(&skirk).unwrap().tokens;
    tokens.insert(TokenKey::SKIRK_SPECIAL_ENERGY, value);
}

/// A's Skirk takes Seven-Phase Flash from a Mutual Weapons Mentorship.
fn seven_phase(duel: &mut Duel, catalog: &CardCatalog) {
    let skirk = character(duel, A, 0);
    play_new(duel, catalog, A, MENTORSHIP, &[skirk]);
}

#[test]
fn havoc_warp_gains_two_subtlety_up_to_seven_and_a_mentorship_once_a_round() {
    let catalog = pack!();
    let mut duel = table(catalog, SKIRK, FOES);
    let skirk = character(&duel, A, 0);
    let gauge = token(&duel, skirk, TokenKey::MAX_SKIRK_SPECIAL_ENERGY);

    attack(&mut duel, catalog, A, SkillTag::Elemental);
    b_passes(&mut duel, catalog);
    let gained = subtlety(&duel);
    let again = usable(&duel, catalog, 11162);
    a_ends_round(&mut duel, catalog);
    b_passes(&mut duel, catalog);
    set_subtlety(&mut duel, 6);
    attack(&mut duel, catalog, A, SkillTag::Elemental);

    assert_eq!((gauge, gained, again), (7, 2, false));
    assert_eq!(hand_cards(&duel, A, MENTORSHIP), 1);
    assert_eq!(subtlety(&duel), 7);
    assert_eq!(duel.character(skirk).unwrap().energy, 0);
}

#[test]
fn havoc_ruin_needs_two_subtlety_and_deals_all_of_it_piercing_three_at_seven() {
    let catalog = pack!();
    let mut duel = table(catalog, SKIRK, FOES);
    let skirk = character(&duel, A, 0);
    set_subtlety(&mut duel, 1);
    let short = duel.may_use(catalog, skirk, SkillId(HAVOC_RUIN));
    let listed = usable(&duel, catalog, HAVOC_RUIN);
    set_subtlety(&mut duel, 2);
    let enough = duel.may_use(catalog, skirk, SkillId(HAVOC_RUIN));
    set_subtlety(&mut duel, 7);

    attack(&mut duel, catalog, A, SkillTag::Burst);

    assert_eq!((short, listed, enough), (false, true, true));
    assert_eq!(hp(&duel, B, 0), FOE_HP - 7);
    assert_eq!((hp(&duel, B, 1), hp(&duel, B, 2)), (FOE_HP - 3, FOE_HP - 3));
    assert_eq!(subtlety(&duel), 0);
}

#[test]
fn havoc_ruin_below_seven_subtlety_pierces_standby_foes_for_two() {
    let catalog = pack!();
    let mut duel = table(catalog, SKIRK, FOES);
    set_subtlety(&mut duel, 4);

    attack(&mut duel, catalog, A, SkillTag::Burst);

    assert_eq!(hp(&duel, B, 0), FOE_HP - 4);
    assert_eq!(hp(&duel, B, 1), FOE_HP - 2);
}

#[test]
fn reason_beyond_reason_makes_a_void_rift_after_an_own_cryo_reaction_three_times_a_round() {
    let catalog = pack!();
    let mut duel = table(catalog, SKIRK, FOES);

    for _ in 0..4 {
        aura(&mut duel, B, Element::Hydro);
        effect(&mut duel, catalog, A, &damage("Cryo", 1, "OpponentActive"));
    }

    aura(&mut duel, B, Element::Pyro);
    effect(&mut duel, catalog, A, &damage("Cryo", 1, "OpponentActive"));

    assert_eq!(hand_cards(&duel, A, VOID_RIFT), 3);
}

#[test]
fn mutual_weapons_mentorship_turns_skirk_to_seven_phase_flash_for_the_round() {
    let catalog = pack!();
    let mut duel = table(catalog, SKIRK, FOES);
    let skirk = character(&duel, A, 0);

    seven_phase(&mut duel, catalog);
    let form = duel.cards[&skirk].id;
    let burst = skill_of(catalog, form, SkillTag::Burst);
    set_subtlety(&mut duel, 3);
    let cost = skill_cost(&mut duel, catalog, A, SkillTag::Normal);
    let (left, hit) = (subtlety(&duel), FOE_HP - hp(&duel, B, 0));
    let aura = duel
        .character(character(&duel, B, 0))
        .unwrap()
        .aura
        .elements()
        .to_vec();
    next_round(&mut duel, catalog);

    assert_eq!(form, CardId(SEVEN_PHASE_SKIRK));
    assert_eq!(burst, SkillId(HAVOC_EXTINCTION));
    assert_eq!((cost, left, hit), (1, 1, 2));
    assert_eq!(aura, [Element::Cryo]);
    assert!(in_play(&duel, A, SEVEN_PHASE_FLASH).is_empty());
    assert_eq!(duel.cards[&skirk].id, CardId(1116));
}

#[test]
fn seven_phase_flash_cuts_one_die_for_a_last_point_of_subtlety() {
    let catalog = pack!();
    let mut duel = table(catalog, SKIRK, FOES);
    seven_phase(&mut duel, catalog);
    set_subtlety(&mut duel, 1);

    let cost = skill_cost(&mut duel, catalog, A, SkillTag::Normal);

    assert_eq!((cost, subtlety(&duel)), (2, 0));
}

#[test]
fn a_mentorship_in_hand_is_discarded_for_a_subtlety_after_a_switch_and_as_a_round_starts() {
    let catalog = pack!();
    let mut duel = table(catalog, SKIRK, FOES);
    hand(&mut duel, A, MENTORSHIP);

    switch_to(&mut duel, catalog, 1);
    let (held, gained) = (hand_cards(&duel, A, MENTORSHIP), subtlety(&duel));
    hand(&mut duel, A, MENTORSHIP);
    next_round(&mut duel, catalog);

    assert_eq!((held, gained), (0, 1));
    assert_eq!(hand_cards(&duel, A, MENTORSHIP), 0);
    assert_eq!(subtlety(&duel), 2);
}

#[test]
fn havoc_extinction_turns_two_dice_cryo_and_discards_two_free_cards_for_subtlety() {
    let catalog = pack!();
    let mut duel = table(catalog, SKIRK, FOES);
    seven_phase(&mut duel, catalog);
    for _ in 0..3 {
        hand(&mut duel, A, VOID_RIFT);
    }

    let costly = hand_cards(&duel, A, FILLER);
    let mut faces = vec![DieFace::Of(Element::Pyro); 4];
    faces.insert(0, DieFace::Of(Element::Cryo));
    duel.fields[0].dice = Dice::new(faces);

    let cost = skill_cost(&mut duel, catalog, A, SkillTag::Burst);

    let cryo = duel.fields[0]
        .dice
        .faces()
        .iter()
        .filter(|face| **face == DieFace::Of(Element::Cryo))
        .count();
    assert_eq!((cost, cryo), (1, 2));
    assert_eq!(hand_cards(&duel, A, VOID_RIFT), 1);
    assert_eq!(hand_cards(&duel, A, FILLER), costly);
    assert_eq!(subtlety(&duel), 2);
}

#[test]
fn havoc_extinction_leaves_omni_dice_alone() {
    let catalog = pack!();
    let mut duel = table(catalog, SKIRK, FOES);
    seven_phase(&mut duel, catalog);
    let mut faces = vec![DieFace::Omni; 3];
    faces.push(DieFace::Of(Element::Pyro));
    duel.fields[0].dice = Dice::new(faces);

    let cost = skill_cost(&mut duel, catalog, A, SkillTag::Burst);

    let omni = duel.fields[0]
        .dice
        .faces()
        .iter()
        .filter(|face| **face == DieFace::Omni)
        .count();
    assert_eq!(cost, 1);
    assert_eq!(omni + dice_of(&duel, A, Element::Cryo), 3);
    assert_eq!(dice_of(&duel, A, Element::Pyro), 0);
    assert!(omni >= 2);
}

#[test]
fn void_rift_discards_a_card_costing_three_for_two_subtlety() {
    let catalog = pack!();
    let mut duel = table(catalog, SKIRK, FOES);
    duel.fields[0].hand.clear();
    hand(&mut duel, A, FILLER);

    play_new(&mut duel, catalog, A, VOID_RIFT, &[]);
    let (left, gained) = (hand_size(&duel, A), subtlety(&duel));
    b_passes(&mut duel, catalog);
    play_new(&mut duel, catalog, A, VOID_RIFT, &[]);

    assert_eq!((left, gained), (0, 2));
    assert_eq!(subtlety(&duel), 2);
}

#[test]
fn far_to_fall_strikes_once_a_round_when_a_void_rift_is_played_or_discarded() {
    let catalog = pack!();
    let mut duel = table(catalog, SKIRK, FOES);
    equip(&mut duel, catalog, FAR_TO_FALL, 0);

    play_new(&mut duel, catalog, A, VOID_RIFT, &[]);
    let first = FOE_HP - hp(&duel, B, 0);
    b_passes(&mut duel, catalog);
    play_new(&mut duel, catalog, A, VOID_RIFT, &[]);
    let second = FOE_HP - hp(&duel, B, 0);
    a_ends_round(&mut duel, catalog);
    hand(&mut duel, A, VOID_RIFT);
    effect(
        &mut duel,
        catalog,
        A,
        r#"{"type": "DiscardHand", "random": 1, "cost": 0}"#,
    );

    assert_eq!((first, second), (1, 1));
    assert_eq!(FOE_HP - hp(&duel, B, 0), 2);
}

#[test]
fn the_gcg81_slice_five_skirk_is_playable() {
    let catalog = pack!();

    for id in [SKIRK[0], FAR_TO_FALL] {
        assert!(catalog.is_playable(CardId(id)), "{id}");
    }
}

const AZHDAHA: [u32; 3] = [2602, 1201, 1301];
const CRYO_AZHDAHA: u32 = 6601;
const HYDRO_AZHDAHA: u32 = 6602;
const ABSORPTION: u32 = 126021;
const CRYSTALLIZATION: u32 = 126022;
const LUNAR_CYCLES_UNENDING: u32 = 226022;

fn dice_of(duel: &Duel, who: Controller, element: Element) -> usize {
    let faces = duel.fields[who.index()].dice.faces();

    faces
        .iter()
        .filter(|face| **face == DieFace::Of(element))
        .count()
}

fn holds_card(duel: &Duel, holder: CardGuid, id: u32) -> bool {
    let attachments = &duel.character(holder).unwrap().attachments;

    attachments
        .iter()
        .any(|card| duel.cards[card].id == CardId(id))
}

/// The elements Azhdaha's Elemental Absorption has recorded.
fn absorbed(duel: &Duel) -> i32 {
    token(duel, in_play(duel, A, ABSORPTION)[0], COUNTER)
}

#[test]
fn aura_of_majesty_absorbs_the_element_it_crystallizes_and_gains_its_skill() {
    let catalog = pack!();
    let mut duel = table(catalog, AZHDAHA, FOES);
    let azhdaha = character(&duel, A, 0);
    aura(&mut duel, B, Element::Cryo);
    let cryo = dice_of(&duel, A, Element::Cryo);

    attack(&mut duel, catalog, A, SkillTag::Elemental);

    let skills = &catalog.character(duel.cards[&azhdaha].id).unwrap().skills;
    assert_eq!(duel.cards[&azhdaha].id, CardId(CRYO_AZHDAHA));
    assert!(skills.contains(&SkillId(66013)));
    assert_eq!(dice_of(&duel, A, Element::Cryo), cryo + 1);
    assert_eq!(absorbed(&duel), 1);
    assert!(!holds_card(&duel, azhdaha, CRYSTALLIZATION));
}

#[test]
fn aura_of_majesty_without_a_crystallize_attaches_crystallization_which_absorbs_a_hit() {
    let catalog = pack!();
    let mut duel = table(catalog, AZHDAHA, FOES);
    let azhdaha = character(&duel, A, 0);

    attack(&mut duel, catalog, A, SkillTag::Elemental);
    let attached = holds_card(&duel, azhdaha, CRYSTALLIZATION);
    let hydro = dice_of(&duel, A, Element::Hydro);
    effect(&mut duel, catalog, B, &damage("Hydro", 1, "OpponentActive"));

    assert!(attached);
    assert!(!holds_card(&duel, azhdaha, CRYSTALLIZATION));
    assert_eq!(duel.cards[&azhdaha].id, CardId(HYDRO_AZHDAHA));
    assert_eq!(dice_of(&duel, A, Element::Hydro), hydro + 1);
}

#[test]
fn decimating_rockfall_deals_one_more_per_element_absorbed_and_a_repeat_counts_once() {
    let catalog = pack!();
    let mut duel = table(catalog, AZHDAHA, FOES);
    let azhdaha = character(&duel, A, 0);
    let foe = character(&duel, B, 0);
    aura(&mut duel, B, Element::Cryo);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    b_passes(&mut duel, catalog);
    for (skill, element) in [(66013, "Hydro"), (66023, "Cryo")] {
        pay(&mut duel, catalog, A, |dice| Operation::Attack {
            skill: SkillId(skill),
            dice,
        });
        duel.character_mut(azhdaha).unwrap().aura.clear();
        effect(&mut duel, catalog, B, &damage(element, 1, "OpponentActive"));
    }

    let form = duel.cards[&azhdaha].id;
    duel.character_mut(foe).unwrap().aura.clear();
    let before = hp(&duel, B, 0);

    attack(&mut duel, catalog, A, SkillTag::Burst);

    assert_eq!(form, CardId(CRYO_AZHDAHA));
    assert_eq!(absorbed(&duel), 2);
    assert_eq!(before - hp(&duel, B, 0), 6);
}

#[test]
fn lunar_cycles_unending_attaches_crystallization_and_gives_a_die_per_party_element() {
    let catalog = pack!();
    let mut duel = table(catalog, AZHDAHA, FOES);
    let azhdaha = character(&duel, A, 0);
    duel.fields[0].dice = Dice::new(vec![DieFace::Omni; 8]);
    let before = [Element::Geo, Element::Hydro, Element::Pyro, Element::Cryo]
        .map(|element| dice_of(&duel, A, element));

    play_new(&mut duel, catalog, A, LUNAR_CYCLES_UNENDING, &[azhdaha]);

    let after = [Element::Geo, Element::Hydro, Element::Pyro, Element::Cryo]
        .map(|element| dice_of(&duel, A, element));
    assert!(holds_card(&duel, azhdaha, CRYSTALLIZATION));
    assert_eq!(
        after[..3],
        before[..3]
            .iter()
            .map(|count| count + 1)
            .collect::<Vec<_>>()
    );
    assert_eq!(after[3], before[3]);
}

#[test]
fn the_gcg81_slice_five_azhdaha_is_playable() {
    let catalog = pack!();

    for id in [AZHDAHA[0], LUNAR_CYCLES_UNENDING] {
        assert!(catalog.is_playable(CardId(id)), "{id}");
    }
}

const NARWHAL: [u32; 3] = [2204, 1201, 1301];
const DOMAIN: u32 = 122041;
const ANATOMY: u32 = 122042;
const DARK_SHADOW: u32 = 122043;
const LIGHTLESS_FEEDING: u32 = 222041;
/// Toss-Up, Strategize and Magic Guide: no dice, one and two.
const COSTING: [u32; 3] = [332003, 332004, 311101];

/// `ids` become A's whole hand, then an effect discards all of it.
fn devour(duel: &mut Duel, catalog: &CardCatalog, ids: &[u32]) {
    duel.fields[0].hand.clear();
    for id in ids {
        hand(duel, A, *id);
    }

    effect(duel, catalog, A, r#"{"type": "DiscardHand"}"#);
}

fn domain_pending(duel: &Duel) -> i32 {
    token(duel, in_play(duel, A, DOMAIN)[0], TokenKey::SHIELD)
}

#[test]
fn the_domain_devours_three_discards_of_one_cost_into_three_max_hp_as_the_round_ends() {
    let catalog = pack!();
    let mut duel = table(catalog, NARWHAL, FOES);
    let narwhal = character(&duel, A, 0);
    let max_hp = duel.character(narwhal).unwrap().max_hp;

    devour(&mut duel, catalog, &[FILLER; 3]);
    let pending = domain_pending(&duel);
    let highest = [21, 22].map(|key| token(&duel, narwhal, TokenKey(key)));
    next_round(&mut duel, catalog);

    let anatomy = in_play(&duel, A, ANATOMY);
    assert_eq!((pending, highest), (3, [3, 3]));
    assert_eq!(duel.character(narwhal).unwrap().max_hp, max_hp + 3);
    assert_eq!(hp(&duel, A, 0), max_hp + 3);
    assert_eq!(token(&duel, anatomy[0], TokenKey::LIFE), 3);
    assert_eq!(domain_pending(&duel), 0);
}

#[test]
fn the_domain_grows_one_for_three_costs_apart_and_two_for_a_pair() {
    let catalog = pack!();
    let mut duel = table(catalog, NARWHAL, FOES);

    devour(&mut duel, catalog, &COSTING);
    let apart = domain_pending(&duel);
    devour(
        &mut duel,
        catalog,
        &[FILLER, COSTING[1], FILLER, COSTING[0]],
    );

    assert_eq!(apart, 1);
    assert_eq!(domain_pending(&duel), 3);
}

#[test]
fn the_domain_leaves_a_deck_top_discard_alone() {
    let catalog = pack!();
    let mut duel = table(catalog, NARWHAL, FOES);
    let narwhal = character(&duel, A, 0);

    for _ in 0..3 {
        effect(&mut duel, catalog, A, r#"{"type": "DiscardDeckTop"}"#);
    }

    assert_eq!(domain_pending(&duel), 0);
    assert_eq!(token(&duel, narwhal, TokenKey(21)), 0);
}

#[test]
fn a_tuned_card_is_devoured_too() {
    let catalog = pack!();
    let mut duel = table(catalog, NARWHAL, FOES);
    duel.fields[0].hand.clear();
    let card = hand(&mut duel, A, FILLER);
    duel.fields[0].dice = Dice::new(vec![DieFace::Of(Element::Pyro)]);

    let tune = Operation::Tune { card, die: 0 };
    duel.apply(catalog, A, tune, T0).unwrap();

    let narwhal = character(&duel, A, 0);
    assert_eq!(token(&duel, narwhal, TokenKey(21)), 3);
}

#[test]
fn starfall_shower_deals_one_more_per_three_anatomy_stacks_and_discards_the_costliest() {
    let catalog = pack!();
    let mut duel = table(catalog, NARWHAL, FOES);
    duel.fields[0].hand.clear();
    for id in [COSTING[0], FILLER, COSTING[1]] {
        hand(&mut duel, A, id);
    }

    let anatomy = create(
        &mut duel,
        catalog,
        A,
        ANATOMY,
        Place::Status { on: Target::Active },
    );
    duel.cards
        .get_mut(&anatomy)
        .unwrap()
        .tokens
        .insert(TokenKey::LIFE, 7);

    attack(&mut duel, catalog, A, SkillTag::Elemental);

    assert_eq!(FOE_HP - hp(&duel, B, 0), 3);
    assert_eq!(hand_cards(&duel, A, FILLER), 0);
    assert_eq!(hand_size(&duel, A), 2);
}

#[test]
fn ravaging_devourer_summons_a_dark_shadow_from_the_costliest_devoured_cards() {
    let catalog = pack!();
    let mut duel = table(catalog, NARWHAL, FOES);
    devour(&mut duel, catalog, &[FILLER, COSTING[2], FILLER]);

    attack(&mut duel, catalog, A, SkillTag::Burst);
    let shadow = in_play(&duel, A, DARK_SHADOW)[0];
    let (power, usages) = (
        token(&duel, shadow, COUNTER),
        token(&duel, shadow, TokenKey::LIFE),
    );
    let pierced = FOE_HP - hp(&duel, B, 1);
    let taken = loss(
        &mut duel,
        catalog,
        B,
        &damage("Physical", 2, "OpponentActive"),
    );

    assert_eq!((power, usages, pierced), (3, 2, 1));
    assert_eq!(taken, 1);
    assert!(in_play(&duel, A, DARK_SHADOW).is_empty());
}

#[test]
fn a_second_ravaging_devourer_refreshes_dark_shadow_from_the_devoured_cards() {
    let catalog = pack!();
    let mut duel = table(catalog, NARWHAL, FOES);
    devour(&mut duel, catalog, &[FILLER, COSTING[2], FILLER]);
    attack(&mut duel, catalog, A, SkillTag::Burst);
    let shadow = in_play(&duel, A, DARK_SHADOW)[0];
    let tokens = &mut duel.cards.get_mut(&shadow).unwrap().tokens;
    tokens.insert(COUNTER, 1);
    tokens.insert(TokenKey::LIFE, 1);
    b_passes(&mut duel, catalog);

    attack(&mut duel, catalog, A, SkillTag::Burst);

    assert_eq!(in_play(&duel, A, DARK_SHADOW), [shadow]);
    assert_eq!(
        (
            token(&duel, shadow, COUNTER),
            token(&duel, shadow, TokenKey::LIFE)
        ),
        (3, 2)
    );
}

#[test]
fn dark_shadow_deals_its_attack_power_as_electro_in_the_end_phase() {
    let catalog = pack!();
    let mut duel = table(catalog, NARWHAL, FOES);
    devour(&mut duel, catalog, &[FILLER, FILLER, FILLER]);
    attack(&mut duel, catalog, A, SkillTag::Burst);
    let foe = character(&duel, B, 0);
    duel.character_mut(foe).unwrap().aura.clear();
    let before = hp(&duel, B, 0);

    next_round(&mut duel, catalog);

    let shadow = in_play(&duel, A, DARK_SHADOW)[0];
    assert_eq!(before - hp(&duel, B, 0), 3);
    assert_eq!(token(&duel, shadow, TokenKey::LIFE), 2);
}

#[test]
fn lightless_feeding_heals_the_narwhal_by_the_cost_of_the_card_starfall_shower_discards() {
    let catalog = pack!();
    let mut duel = table(catalog, NARWHAL, FOES);
    let narwhal = character(&duel, A, 0);
    duel.character_mut(narwhal).unwrap().hp = 1;
    duel.fields[0].hand.clear();
    for id in [FILLER, COSTING[0], FILLER] {
        hand(&mut duel, A, id);
    }

    equip(&mut duel, catalog, LIGHTLESS_FEEDING, 0);
    let healed = hp(&duel, A, 0);
    b_passes(&mut duel, catalog);
    attack(&mut duel, catalog, A, SkillTag::Elemental);

    assert_eq!(healed, 4);
    assert_eq!(hp(&duel, A, 0), 4);
    assert_eq!(hand_size(&duel, A), 1);
}

#[test]
fn the_gcg81_slice_five_narwhal_is_playable() {
    let catalog = pack!();

    for id in [NARWHAL[0], LIGHTLESS_FEEDING] {
        assert!(catalog.is_playable(CardId(id)), "{id}");
    }
}

const COLUMBINA: [u32; 3] = [1217, 1201, 1301];
const LUNAR_DOMAIN: u32 = 112171;
const GRAVITY_RIPPLE: u32 = 112172;
const COLUMBINA_RES: u32 = 112173;
const MOONDRIFT_HARMONY: u32 = 211;
const MOONDRIFT: u32 = 212;
const RADIANCE_OVER_BLOSSOMS: u32 = 212171;

/// HP B's active character loses when A's active one hits it with `element` over Hydro.
fn lunar_hit(duel: &mut Duel, catalog: &CardCatalog, element: &str) -> u32 {
    aura(duel, B, Element::Hydro);

    loss(duel, catalog, A, &damage(element, 1, "OpponentActive"))
}

#[test]
fn columbina_turns_a_foes_hydro_crystallize_into_lunar_crystallize_and_a_moondrift_harmony() {
    let catalog = pack!();
    let mut duel = table(catalog, COLUMBINA, FOES);
    let columbina = character(&duel, A, 0);

    let lost = lunar_hit(&mut duel, catalog, "Geo");

    assert_eq!(lost, 3);
    assert_eq!(hand_cards(&duel, A, MOONDRIFT_HARMONY), 1);
    assert_eq!(token(&duel, columbina, TokenKey(19)), 1);
}

#[test]
fn moonsign_benediction_strikes_after_a_lunar_reaction_once_a_round() {
    let catalog = pack!();
    let mut duel = table(catalog, COLUMBINA, FOES);

    let first = lunar_hit(&mut duel, catalog, "Electro");
    let second = lunar_hit(&mut duel, catalog, "Electro");

    assert_eq!((first, second), (2, 1));
    assert_eq!(in_play(&duel, A, THUNDERCLOUD).len(), 1);
}

#[test]
fn lunar_domain_raises_lunar_charged_by_two_with_three_more_shocks_and_thundercloud_to_three() {
    let catalog = pack!();
    let mut duel = table(catalog, COLUMBINA, FOES);
    attack(&mut duel, catalog, A, SkillTag::Burst);
    let domain = in_play(&duel, A, LUNAR_DOMAIN)[0];

    let lost = lunar_hit(&mut duel, catalog, "Electro");
    let shocks = marks(&duel, B, CardMark::ElectricShock).0;
    let left = token(&duel, domain, TokenKey::LIFE);
    let before = hp(&duel, B, 0);
    effect(
        &mut duel,
        catalog,
        A,
        r#"{"type": "TriggerEndPhase", "target": "Summons"}"#,
    );

    assert_eq!((lost, shocks, left), (4, 4, 2));
    assert_eq!(before - hp(&duel, B, 0), 3);
}

#[test]
fn a_thundercloud_set_to_three_keeps_it_once_the_domain_is_gone_and_others_deal_two() {
    let catalog = pack!();
    let mut duel = table(catalog, COLUMBINA, FOES);
    attack(&mut duel, catalog, A, SkillTag::Burst);
    let cloud =
        r#"{"type": "CreateCard", "card": 205, "place": {"type": "Summon", "side": "Own"}}"#;
    let end_phase = r#"{"type": "TriggerEndPhase", "target": "Summons"}"#;
    let foe = character(&duel, B, 0);
    duel.character_mut(foe).unwrap().aura.clear();
    effect(&mut duel, catalog, A, cloud);
    let before = hp(&duel, B, 0);
    effect(&mut duel, catalog, A, end_phase);
    let plain = before - hp(&duel, B, 0);

    lunar_hit(&mut duel, catalog, "Electro");
    effect(
        &mut duel,
        catalog,
        A,
        r#"{"type": "DestroyCard", "target": "CombatStatuses", "card": 112171}"#,
    );
    duel.character_mut(foe).unwrap().aura.clear();
    let before = hp(&duel, B, 0);
    effect(&mut duel, catalog, A, end_phase);

    assert_eq!(plain, 2);
    assert!(in_play(&duel, A, LUNAR_DOMAIN).is_empty());
    assert_eq!(before - hp(&duel, B, 0), 3);
}

#[test]
fn lunar_domain_makes_lunar_bloom_reduce_three_cards_and_lunar_crystallize_make_three_harmonies() {
    let catalog = pack!();
    let mut duel = table(catalog, COLUMBINA, FOES);
    attack(&mut duel, catalog, A, SkillTag::Burst);
    let domain = in_play(&duel, A, LUNAR_DOMAIN)[0];
    let reduced = marks(&duel, A, CardMark::CostReduction).0;

    lunar_hit(&mut duel, catalog, "Dendro");
    let bloomed = marks(&duel, A, CardMark::CostReduction).0;
    lunar_hit(&mut duel, catalog, "Geo");

    assert_eq!(bloomed - reduced, 3);
    assert_eq!(hand_cards(&duel, A, MOONDRIFT_HARMONY), 3);
    assert_eq!(token(&duel, domain, TokenKey::LIFE), 1);
}

#[test]
fn lunar_domains_three_cost_reductions_are_separate_picks_that_may_repeat() {
    let catalog = pack!();
    let mut duel = table(catalog, COLUMBINA, FOES);
    attack(&mut duel, catalog, A, SkillTag::Burst);
    duel.fields[0].hand.clear();
    let card = hand(&mut duel, A, FILLER);

    lunar_hit(&mut duel, catalog, "Dendro");

    let reductions = duel.cards[&card].marks.get(&CardMark::CostReduction);
    assert_eq!(reductions, Some(&3));
}

#[test]
fn eternal_tides_leaves_gravity_ripple_dealing_one_hydro_each_end_phase() {
    let catalog = pack!();
    let mut duel = table(catalog, COLUMBINA, FOES);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    let ripple = in_play(&duel, A, GRAVITY_RIPPLE)[0];
    let before = hp(&duel, B, 0);

    next_round(&mut duel, catalog);

    assert_eq!(before - hp(&duel, B, 0), 1);
    assert_eq!(token(&duel, ripple, TokenKey::LIFE), 1);
}

#[test]
fn moondrift_harmony_summons_moondrift_and_its_third_effect_deals_three_geo() {
    let catalog = pack!();
    let mut duel = table(catalog, COLUMBINA, FOES);

    play_new(&mut duel, catalog, A, MOONDRIFT_HARMONY, &[]);
    let moondrift = in_play(&duel, A, MOONDRIFT)[0];
    let first = (
        token(&duel, moondrift, COUNTER),
        token(&duel, moondrift, TokenKey::LIFE),
    );
    play_new(&mut duel, catalog, A, MOONDRIFT_HARMONY, &[]);
    let before = hp(&duel, B, 0);
    play_new(&mut duel, catalog, A, MOONDRIFT_HARMONY, &[]);

    assert_eq!(first, (1, 2));
    assert_eq!(before - hp(&duel, B, 0), 3);
    assert_eq!(token(&duel, moondrift, COUNTER), 1);
}

#[test]
fn a_second_moondrift_harmony_resummons_moondrift_then_adds_an_effect() {
    let catalog = pack!();
    let mut duel = table(catalog, COLUMBINA, FOES);
    play_new(&mut duel, catalog, A, MOONDRIFT_HARMONY, &[]);
    let moondrift = in_play(&duel, A, MOONDRIFT)[0];
    next_round(&mut duel, catalog);
    let worn = token(&duel, moondrift, TokenKey::LIFE);

    play_new(&mut duel, catalog, A, MOONDRIFT_HARMONY, &[]);

    assert_eq!(worn, 1);
    assert_eq!(
        (
            token(&duel, moondrift, COUNTER),
            token(&duel, moondrift, TokenKey::LIFE)
        ),
        (2, 2)
    );
}

#[test]
fn moondew_cascade_tops_the_deck_with_a_reduced_card_and_strikes_from_the_third_lunar_reaction() {
    let catalog = pack!();
    let mut duel = table(catalog, COLUMBINA, FOES);

    let hits = [0; 4].map(|_| lunar_hit(&mut duel, catalog, "Dendro"));

    assert_eq!(hits, [3, 2, 3, 2]);
    assert!(marks(&duel, A, CardMark::CostReduction).1 > 0);
}

#[test]
fn radiance_over_blossoms_and_peaks_answers_each_lunar_reaction() {
    let catalog = pack!();
    let mut duel = table(catalog, COLUMBINA, FOES);
    equip(&mut duel, catalog, RADIANCE_OVER_BLOSSOMS, 0);
    let ripple = in_play(&duel, A, GRAVITY_RIPPLE).len();
    let charged = energy(&duel, A);

    lunar_hit(&mut duel, catalog, "Electro");
    let charged = energy(&duel, A) - charged;
    lunar_hit(&mut duel, catalog, "Dendro");
    let res = in_play(&duel, A, COLUMBINA_RES).len();
    let taken = loss(
        &mut duel,
        catalog,
        B,
        &damage("Physical", 2, "OpponentActive"),
    );
    for _ in 0..3 {
        lunar_hit(&mut duel, catalog, "Geo");
    }

    assert_eq!((ripple, charged, res, taken), (1, 1, 1, 1));
    assert_eq!(in_play(&duel, A, MOONDRIFT).len(), 1);
    assert_eq!(hand_cards(&duel, A, MOONDRIFT_HARMONY), 1);
}

#[test]
fn the_gcg81_slice_five_columbina_is_playable() {
    let catalog = pack!();

    for id in [COLUMBINA[0], RADIANCE_OVER_BLOSSOMS, MOONDRIFT_HARMONY] {
        assert!(catalog.is_playable(CardId(id)), "{id}");
    }
}

/// Eula with Barbara and Diluc.
const EULA: [u32; 3] = [1106, 1201, 1301];
const LIGHTFALL_SWORD: u32 = 111062;

#[test]
fn eula_charges_from_her_skills_until_lightfall_sword_takes_the_energy_as_zeal() {
    let catalog = pack!();
    let mut duel = table(catalog, EULA, FOES);

    attack(&mut duel, catalog, A, SkillTag::Normal);
    b_passes(&mut duel, catalog);
    attack(&mut duel, catalog, A, SkillTag::Elemental);
    let charged = own_energy(&duel, 0);
    attack(&mut duel, catalog, A, SkillTag::Burst);
    attack(&mut duel, catalog, A, SkillTag::Normal);
    let sword = in_play(&duel, A, LIGHTFALL_SWORD);

    assert_eq!((charged, own_energy(&duel, 0)), (2, 0));
    assert_eq!(token(&duel, sword[0], COUNTER), 2);
}

/// Abyss Lector: Fathomless Flames with Barbara and Diluc.
const LECTOR: [u32; 3] = [2302, 1201, 1301];
const FIERY_REBIRTH: u32 = 123022;
const AEGIS_OF_ABYSSAL_FLAME: u32 = 123024;
const EMBERS_REKINDLED: u32 = 223021;

#[test]
fn embers_rekindled_gives_the_revived_lector_aegis_of_abyssal_flame() {
    let catalog = pack!();
    let mut duel = table(catalog, LECTOR, FOES);
    equip(&mut duel, catalog, EMBERS_REKINDLED, 0);
    let early = in_play(&duel, A, AEGIS_OF_ABYSSAL_FLAME).len();

    effect(
        &mut duel,
        catalog,
        B,
        &damage("Piercing", 10, "OpponentActive"),
    );
    let aegis = in_play(&duel, A, AEGIS_OF_ABYSSAL_FLAME);

    assert_eq!(early, 0);
    assert_eq!(hp(&duel, A, 0), 4);
    assert!(in_play(&duel, A, FIERY_REBIRTH).is_empty());
    assert!(in_play(&duel, A, EMBERS_REKINDLED).is_empty());
    assert_eq!(aegis.len(), 1);
    assert_eq!(token(&duel, aegis[0], TokenKey::LIFE), 2);
}

#[test]
fn fiery_rebirth_alone_heals_the_lector_to_four_and_adds_one_pyro_but_no_aegis() {
    let catalog = pack!();
    let mut duel = table(catalog, LECTOR, FOES);
    let pyro = damage("Pyro", 1, "OpponentActive");
    let before = loss(&mut duel, catalog, A, &pyro);

    effect(
        &mut duel,
        catalog,
        B,
        &damage("Piercing", 10, "OpponentActive"),
    );
    let after = loss(&mut duel, catalog, A, &pyro);

    assert_eq!(hp(&duel, A, 0), 4);
    assert!(in_play(&duel, A, FIERY_REBIRTH).is_empty());
    assert!(in_play(&duel, A, AEGIS_OF_ABYSSAL_FLAME).is_empty());
    assert_eq!((before, after), (1, 2));
}
