//! Under `OPEN_SHEN_TEST_PACK`: the monsters and bosses computer opponents field, played as seats.

use super::pack_cards::{A, B, COUNTER, catalog, character, hand, hp, pack, play, seat, token};
use crate::ai::{AiTree, decide};
use crate::catalog::CardCatalog;
use crate::dice::Element;
use crate::ids::{CardGuid, CardId, Controller, RuleId, SkillId, TokenKey};
use crate::ops::Operation;
use crate::phase::Awaiting;
use crate::setup::{DeckList, DuelMode, DuelSetup, FirstHand, PveRule, SeatSetup};
use crate::state::{CharacterState, Duel};
use crate::testing::{T0, give_omni, set_hp, started};

const DILUC: u32 = 1301;
const KAEYA: u32 = 1103;
const NINGGUANG: u32 = 1601;
const FISCHL: u32 = 1401;
const KEQING: u32 = 1403;
const BARBARA: u32 = 1201;
const COLLEI: u32 = 1701;
/// Whose Arkhe stops a Pneuma Mek.
const LYNEY: u32 = 1310;
/// Whose Arkhe stops an Ousia Mek.
const CLORINDE: u32 = 1412;
const PARTY: [u32; 3] = [DILUC, KAEYA, NINGGUANG];
/// Enough that no test defeats one of ours.
const PARTY_HP: u32 = 90;

const PHYSICAL_2: u32 = 13011;
const PYRO_3: u32 = 13012;
const CRYO_3: u32 = 11032;
const HYDRO_1: u32 = 12011;
const ELECTRO_3: u32 = 14032;
const FISCHL_SKILL: u32 = 14012;

/// An opponent whose turns no test needs.
const RIFTHOUND: u32 = 3602;
const LARGE_HYDRO_SLIME: u32 = 3207;
const GROUNDED_GEOSHROOM: u32 = 3605;
const SIGNORA: u32 = 4103;

const FROZEN: u32 = 106;
const STUN: u32 = 100_001;
const HIDDEN_WARD: u32 = 100_002;
const LIFE: TokenKey = TokenKey::LIFE;
const OMNI: usize = 16;

/// Our three characters against a monster seat, which attacks free of dice.
struct Fight {
    catalog: &'static CardCatalog,
    duel: Duel,
}

/// Skips a pack from before the opponents were scripted.
macro_rules! opponents {
    () => {{
        let catalog = pack!();
        if !catalog.is_playable(CardId(SIGNORA)) {
            eprintln!("skipped: the pack leaves these opponents unscripted");
            return;
        }

        catalog
    }};
}

fn fight_setup(ours: [u32; 3], theirs: &[u32]) -> DuelSetup {
    let party = seat(ours);
    let monsters = DeckList {
        characters: theirs.iter().copied().map(CardId).collect(),
        cards: Vec::new(),
    };

    DuelSetup {
        rule: RuleId(2),
        first: FirstHand::Fixed(A),
        seats: [
            SeatSetup {
                deck: DeckList { cards: Vec::new(), ..party.deck.clone() },
                hp_override: vec![PARTY_HP; ours.len()],
                ..party.clone()
            },
            SeatSetup {
                deck: monsters,
                pve_rule: Some(PveRule::default()),
                ..party
            },
        ],
        timers: None,
        mode: DuelMode::default(),
        last_round: None,
    }
}

impl Fight {
    /// On our first turn, the first of each side on stage.
    fn new(catalog: &'static CardCatalog, ours: [u32; 3], theirs: &[u32]) -> Self {
        let duel = started(catalog, fight_setup(ours, theirs), 1);
        let mut fight = Self { catalog, duel };
        fight.settle();

        fight
    }

    fn apply(&mut self, who: Controller, op: Operation) {
        self.duel.apply(self.catalog, who, op, T0).unwrap();
    }

    /// Default choices until a turn opens or the duel ends.
    fn settle(&mut self) {
        while !matches!(
            self.duel.awaiting(),
            Awaiting::Action { .. } | Awaiting::Nothing
        ) {
            for who in Controller::ALL {
                if self.duel.awaiting().waits_for(who) {
                    let op = self.duel.default_operation(who);
                    self.apply(who, op);
                }
            }
        }
    }

    fn acting(&self) -> Controller {
        match self.duel.awaiting() {
            Awaiting::Action { who } => *who,
            other => panic!("no turn is open: {other:?}"),
        }
    }

    fn pass(&mut self) {
        let who = self.acting();
        self.apply(who, Operation::Pass);
        self.settle();
    }

    /// `who`'s turn, which the other side passes for when it has to.
    fn turn(&mut self, who: Controller) {
        if self.acting() != who {
            self.pass();
        }

        assert_eq!(self.acting(), who);
        give_omni(&mut self.duel, A, OMNI);
    }

    fn next_round(&mut self) {
        let round = self.duel.round();
        while self.duel.round() == round {
            self.pass();
        }
    }

    /// False when the active character of `who` can't use `skill` now.
    fn try_attack(&mut self, who: Controller, skill: u32) -> bool {
        self.turn(who);
        for count in 0..=8 {
            let dice = match who {
                Controller::A => (0..count).collect(),
                Controller::B => Vec::new(),
            };
            let op = Operation::Attack { skill: SkillId(skill), dice };
            if self.duel.apply(self.catalog, who, op, T0).is_ok() {
                self.settle();
                return true;
            }
        }

        false
    }

    /// HP the active opponent loses to our `skill`.
    fn hit(&mut self, skill: u32) -> u32 {
        let slot = self.duel.field(B).active.unwrap();
        let before = hp(&self.duel, B, slot);
        assert!(self.try_attack(A, skill), "{skill} is refused");

        before.saturating_sub(hp(&self.duel, B, slot))
    }

    /// HP each of ours loses to the active opponent's `skill`.
    fn struck_by(&mut self, skill: u32) -> [u32; 3] {
        let before = self.party_hp();
        assert!(self.try_attack(B, skill), "{skill} is refused");
        let after = self.party_hp();

        [0, 1, 2].map(|slot| before[slot] - after[slot])
    }

    /// The active opponent uses `normal` until it can pay for `burst`, then that.
    fn burst(&mut self, normal: u32, burst: u32) {
        while !self.try_attack(B, burst) {
            self.struck_by(normal);
        }
    }

    fn switch(&mut self, slot: usize) {
        self.turn(A);
        let switch = Operation::SelectOnStage {
            character: character(&self.duel, A, slot),
            dice: vec![0],
        };
        self.apply(A, switch);
        self.settle();
    }

    fn play_event(&mut self, id: u32) {
        self.turn(A);
        let card = hand(&mut self.duel, A, id);
        play(&mut self.duel, self.catalog, A, card, &[]);
    }

    fn set_foe_hp(&mut self, slot: usize, hp: u32) {
        let foe = character(&self.duel, B, slot);
        set_hp(&mut self.duel, foe, hp);
    }

    fn party_hp(&self) -> [u32; 3] {
        [0, 1, 2].map(|slot| hp(&self.duel, A, slot))
    }

    fn foe_hp(&self) -> u32 {
        hp(&self.duel, B, 0)
    }

    fn foe(&self) -> &CharacterState {
        self.duel.character(character(&self.duel, B, 0)).unwrap()
    }

    fn foe_id(&self) -> CardId {
        self.duel.cards[&character(&self.duel, B, 0)].id
    }

    /// The elements applied to the first opponent.
    fn foe_aura(&self) -> Vec<Element> {
        self.foe().aura.elements().to_vec()
    }

    /// Token `key` of status `id` on a character, `None` without that status.
    fn status(&self, who: Controller, slot: usize, id: u32, key: TokenKey) -> Option<i32> {
        let holder = self.duel.character(character(&self.duel, who, slot))?;

        self.token_among(&holder.attachments, id, key)
    }

    /// The usages of status `id` on the first opponent.
    fn foe_status(&self, id: u32) -> Option<i32> {
        self.status(B, 0, id, LIFE)
    }

    fn combat_status(&self, who: Controller, id: u32, key: TokenKey) -> Option<i32> {
        self.token_among(&self.duel.field(who).combat_statuses, id, key)
    }

    fn token_among(&self, cards: &[CardGuid], id: u32, key: TokenKey) -> Option<i32> {
        let card = cards
            .iter()
            .find(|card| self.duel.cards[card].id == CardId(id))?;

        Some(token(&self.duel, *card, key))
    }

    /// The opponent plays its own choices until the round ends, ours pass: the skills it used.
    fn foe_round(&mut self) -> Vec<u32> {
        let round = self.duel.round();
        let mut used = Vec::new();
        while self.duel.round() == round && self.duel.outcome().is_none() {
            if self.acting() == A {
                self.pass();
                continue;
            }

            let op = decide(&self.duel, self.catalog, AiTree::built_in(), B);
            if let Operation::Attack { skill, .. } = op {
                used.push(skill.0);
            }

            self.apply(B, op);
            self.settle();
        }

        used
    }
}

const CORROSION: u32 = 136_021;
/// A Rifthound with its Normal Attack, before its Elemental Skill and Burst by id.
const RIFTHOUND_CLAWS: [(u32, u32); 2] = [(3602, 36021), (3409, 34091)];

#[test]
fn a_rifthounds_corrosion_stacks_to_three_and_spares_a_weak_standby_character() {
    let catalog = opponents!();

    for (hound, claw) in RIFTHOUND_CLAWS {
        let mut fight = Fight::new(catalog, PARTY, &[hound, RIFTHOUND]);
        assert_eq!(fight.struck_by(claw), [1, 0, 0]);
        assert_eq!(fight.combat_status(A, CORROSION, LIFE), Some(1));
        assert_eq!(fight.struck_by(claw + 1), [2, 0, 0]);
        assert_eq!(fight.combat_status(A, CORROSION, LIFE), Some(2));
        fight.struck_by(claw);
        fight.struck_by(claw);
        assert_eq!(fight.combat_status(A, CORROSION, LIFE), Some(3));
        assert_eq!(fight.struck_by(claw + 2), [6, 0, 0]);

        let [active, ..] = fight.party_hp();
        for (slot, hp) in [(1, 3), (2, 4)] {
            let standby = character(&fight.duel, A, slot);
            set_hp(&mut fight.duel, standby, hp);
        }

        fight.next_round();
        assert_eq!(fight.party_hp(), [active - 1, 3, 3]);
        assert_eq!(fight.combat_status(A, CORROSION, LIFE), Some(2));
        fight.next_round();
        fight.next_round();
        assert_eq!(fight.party_hp(), [active - 3, 3, 3]);
        assert_eq!(fight.combat_status(A, CORROSION, LIFE), None);
    }
}

#[test]
fn a_rifthound_takes_two_more_from_its_own_element_after_two_such_hits() {
    let catalog = opponents!();
    let geo = (NINGGUANG, 16011, 3602, 136_022, 36021);
    let electro = (FISCHL, FISCHL_SKILL, 3409, 134_091, 34091);

    for (ours, skill, hound, devourer, claw) in [geo, electro] {
        let mut fight = Fight::new(catalog, [ours, KAEYA, DILUC], &[hound, RIFTHOUND]);
        let devoured = |fight: &Fight| fight.status(B, 0, devourer, COUNTER);

        assert_eq!(devoured(&fight), Some(0));
        let first = fight.hit(skill);
        assert_eq!(devoured(&fight), Some(1));
        assert_eq!(fight.hit(skill), first);
        assert_eq!(devoured(&fight), Some(2));
        assert_eq!(fight.hit(skill), first + 2);
        assert_eq!(devoured(&fight), Some(2));

        fight.next_round();
        assert_eq!(fight.struck_by(claw)[0], 2);
    }
}

const VANGUARD: u32 = 3407;
const VANGUARD_NORMAL: u32 = 34071;
const VANGUARD_BURST: u32 = 34073;
const ELECTRO_EQUIPMENT: u32 = 134_071;

#[test]
fn a_vanguards_equipment_adds_one_cuts_one_and_only_a_reaction_wears_it_down() {
    let catalog = opponents!();
    let mut fight = Fight::new(catalog, PARTY, &[VANGUARD, RIFTHOUND]);
    assert_eq!(fight.foe().energy, 2);
    fight.burst(VANGUARD_NORMAL, VANGUARD_BURST);
    assert_eq!(fight.foe_status(ELECTRO_EQUIPMENT), Some(2));

    assert_eq!(fight.struck_by(VANGUARD_NORMAL)[0], 3);
    assert_eq!(fight.foe_status(ELECTRO_EQUIPMENT), Some(2));
    fight.next_round();
    assert_eq!(fight.hit(PHYSICAL_2), 1);
    assert_eq!(fight.foe_status(ELECTRO_EQUIPMENT), Some(2));
    fight.hit(PYRO_3);
    assert_eq!(fight.foe_status(ELECTRO_EQUIPMENT), Some(1));
}

#[test]
fn a_vanguard_whose_equipment_broke_is_stunned_until_the_round_ends() {
    let catalog = opponents!();
    let mut fight = Fight::new(catalog, PARTY, &[VANGUARD, VANGUARD]);
    fight.burst(VANGUARD_NORMAL, VANGUARD_BURST);
    fight.next_round();
    fight.switch(1);
    for _ in 0..2 {
        fight.set_foe_hp(0, 10);
        fight.hit(CRYO_3);
    }

    assert_eq!(fight.foe_status(ELECTRO_EQUIPMENT), None);
    assert_eq!(fight.status(B, 0, STUN, TokenKey::ROUND_COUNT), Some(1));
    fight.next_round();
    assert_eq!(fight.foe_status(STUN), None);
    assert_eq!(fight.struck_by(VANGUARD_NORMAL), [0, 2, 0]);
}

/// One of two equal opponents, with the skills that arm it and the one of ours that breaks it.
struct Twin {
    id: u32,
    normal_and_burst: Option<(u32, u32)>,
    guard: u32,
    ours: u32,
    skill: u32,
}

const TWINS: [Twin; 8] = [
    Twin {
        id: 3203,
        normal_and_burst: Some((32031, 32033)),
        guard: 132_031,
        ours: KEQING,
        skill: ELECTRO_3,
    },
    Twin {
        id: 3104,
        normal_and_burst: Some((31041, 31043)),
        guard: 131_041,
        ours: DILUC,
        skill: PYRO_3,
    },
    Twin {
        id: 3306,
        normal_and_burst: Some((33061, 33063)),
        guard: 133_061,
        ours: KAEYA,
        skill: CRYO_3,
    },
    Twin {
        id: VANGUARD,
        normal_and_burst: Some((VANGUARD_NORMAL, VANGUARD_BURST)),
        guard: ELECTRO_EQUIPMENT,
        ours: KAEYA,
        skill: CRYO_3,
    },
    Twin {
        id: 3103,
        normal_and_burst: None,
        guard: 131_031,
        ours: DILUC,
        skill: PYRO_3,
    },
    Twin {
        id: 3201,
        normal_and_burst: None,
        guard: 132_012,
        ours: DILUC,
        skill: PYRO_3,
    },
    Twin {
        id: 3301,
        normal_and_burst: None,
        guard: 133_011,
        ours: KAEYA,
        skill: CRYO_3,
    },
    Twin {
        id: 3404,
        normal_and_burst: None,
        guard: 134_042,
        ours: KAEYA,
        skill: CRYO_3,
    },
];

#[test]
fn a_broken_guard_stuns_its_holder_and_not_the_equal_character_beside_it() {
    let catalog = opponents!();

    for twin in TWINS {
        let mut fight = Fight::new(catalog, [twin.ours, NINGGUANG, COLLEI], &[twin.id, twin.id]);
        if let Some((normal, burst)) = twin.normal_and_burst {
            fight.burst(normal, burst);
            fight.next_round();
        }

        while fight.foe_status(twin.guard).is_some() {
            fight.set_foe_hp(0, 10);
            fight.hit(twin.skill);
        }

        let stunned = [0, 1].map(|slot| fight.status(B, slot, STUN, LIFE).is_some());
        assert_eq!(stunned, [true, false], "{}", twin.id);
    }
}

#[test]
fn a_geochanters_two_wards_cut_one_each_and_a_geo_hit_costs_two_usages() {
    const GEO_EQUIPMENT: u32 = 136_041;
    const CRYSTAL_WARD: u32 = 136_042;
    let catalog = opponents!();
    let mut fight = Fight::new(catalog, PARTY, &[3604, RIFTHOUND]);
    let wards = |fight: &Fight| {
        (
            fight.foe_status(GEO_EQUIPMENT),
            fight.combat_status(B, CRYSTAL_WARD, LIFE),
        )
    };

    fight.burst(36041, 36043);
    assert_eq!(wards(&fight), (Some(3), Some(3)));
    fight.next_round();
    assert_eq!(fight.hit(PHYSICAL_2), 0);
    assert_eq!(wards(&fight), (Some(2), Some(2)));
    fight.switch(2);
    fight.hit(16012);
    assert_eq!(wards(&fight), (None, None));
}

const WOODEN_MITACHURL: u32 = 3702;
const WOODEN_SHIELD: u32 = 137_021;

#[test]
fn a_wooden_shield_cuts_two_until_two_reactions_break_it_without_a_stun() {
    let catalog = opponents!();
    let mut fight = Fight::new(catalog, PARTY, &[WOODEN_MITACHURL, RIFTHOUND]);
    assert_eq!(fight.foe_status(WOODEN_SHIELD), Some(2));
    assert_eq!(fight.foe_aura(), [Element::Dendro]);

    assert_eq!(fight.hit(PHYSICAL_2), 0);
    assert_eq!(fight.foe_status(WOODEN_SHIELD), Some(2));
    fight.hit(PYRO_3);
    fight.hit(PYRO_3);
    assert_eq!(fight.foe_status(WOODEN_SHIELD), None);

    fight.set_foe_hp(0, 8);
    fight.next_round();
    assert_eq!(fight.hit(PHYSICAL_2), 2);
    assert_eq!(fight.struck_by(37021)[0], 2);
}

/// Equipment, the opponent it arms and the one of ours whose element it shares.
struct Armed {
    id: u32,
    normal: u32,
    burst: u32,
    equipment: u32,
    ours: u32,
    skill: u32,
}

#[test]
fn shields_and_equipment_let_their_own_element_through_less_their_cut() {
    let catalog = opponents!();

    let mut fight = Fight::new(
        catalog,
        [COLLEI, KEQING, NINGGUANG],
        &[WOODEN_MITACHURL, RIFTHOUND],
    );
    assert_eq!(fight.hit(17012), 1);
    assert_eq!(fight.foe_status(WOODEN_SHIELD), Some(2));

    let mut fight = Fight::new(catalog, [KAEYA, KEQING, NINGGUANG], &[3101, RIFTHOUND]);
    assert_eq!(fight.hit(CRYO_3), 1);
    assert_eq!(fight.foe_status(131_011), Some(2));

    for armed in [
        Armed {
            id: VANGUARD,
            normal: VANGUARD_NORMAL,
            burst: VANGUARD_BURST,
            equipment: ELECTRO_EQUIPMENT,
            ours: KEQING,
            skill: ELECTRO_3,
        },
        Armed {
            id: 3104,
            normal: 31041,
            burst: 31043,
            equipment: 131_041,
            ours: KAEYA,
            skill: CRYO_3,
        },
        Armed {
            id: 3306,
            normal: 33061,
            burst: 33063,
            equipment: 133_061,
            ours: DILUC,
            skill: PYRO_3,
        },
    ] {
        let party = [armed.ours, NINGGUANG, BARBARA];
        let plain = Fight::new(catalog, party, &[RIFTHOUND, armed.id]).hit(armed.skill);
        let mut fight = Fight::new(catalog, party, &[armed.id, RIFTHOUND]);
        fight.burst(armed.normal, armed.burst);
        fight.next_round();

        assert_eq!(fight.hit(armed.skill), plain - 1, "{}", armed.id);
        assert_eq!(fight.foe_status(armed.equipment), Some(2), "{}", armed.id);
    }
}

#[test]
fn a_wooden_shield_applies_its_element_again_after_each_reaction() {
    const SETHOS: u32 = 1413;
    const ELECTRO_WITHOUT_A_HIT: u32 = 14132;
    let catalog = opponents!();
    let mut fight = Fight::new(
        catalog,
        [BARBARA, SETHOS, NINGGUANG],
        &[WOODEN_MITACHURL, RIFTHOUND],
    );

    fight.hit(HYDRO_1);
    assert_eq!(fight.foe_aura(), [Element::Dendro]);
    assert_eq!(fight.foe_status(WOODEN_SHIELD), Some(1));
    fight.switch(1);
    fight.hit(ELECTRO_WITHOUT_A_HIT);
    assert_eq!(fight.foe_aura(), [Element::Dendro]);
    assert_eq!(fight.foe_status(WOODEN_SHIELD), Some(1));
}

#[test]
fn equipment_taken_up_under_another_element_reacts_and_leaves_its_own() {
    let catalog = opponents!();
    let party = [KAEYA, NINGGUANG, BARBARA];
    let mut fight = Fight::new(catalog, party, &[VANGUARD, RIFTHOUND]);
    fight.hit(CRYO_3);

    fight.burst(VANGUARD_NORMAL, VANGUARD_BURST);

    assert_eq!(fight.foe_aura(), [Element::Electro]);
}

#[test]
fn a_cryo_slime_is_immune_to_cryo_and_is_never_frozen() {
    let catalog = opponents!();
    let party = [KAEYA, BARBARA, FISCHL];
    let mut fight = Fight::new(catalog, party, &[3108, 3107]);

    assert_eq!(fight.hit(CRYO_3), 0);
    assert_eq!(fight.foe_aura(), [Element::Cryo]);
    fight.switch(1);
    assert!(fight.hit(HYDRO_1) >= 2);
    assert_eq!(fight.foe_status(FROZEN), None);
    assert_eq!(fight.foe_aura(), [Element::Cryo]);
}

#[test]
fn a_hydro_phantasm_is_never_frozen_but_a_hydro_slime_is() {
    let catalog = opponents!();

    for (id, freezes) in [(3209, false), (LARGE_HYDRO_SLIME, true)] {
        let party = [KAEYA, BARBARA, FISCHL];
        let mut fight = Fight::new(catalog, party, &[id, LARGE_HYDRO_SLIME]);
        assert_eq!(fight.foe_aura(), [Element::Hydro], "{id}");
        fight.hit(CRYO_3);
        assert_eq!(fight.foe_status(FROZEN).is_some(), freezes, "{id}");
    }
}

/// An opponent immune to its own element, and the one of ours that deals it.
struct Immune {
    id: u32,
    ours: u32,
    skill: u32,
    element: Element,
}

const fn immune(id: u32, element: Element) -> Immune {
    let (ours, skill) = match element {
        Element::Cryo => (KAEYA, CRYO_3),
        Element::Pyro => (DILUC, PYRO_3),
        Element::Electro => (KEQING, ELECTRO_3),
        // Mona's Mirror Reflection of Doom.
        _ => (1203, 12032),
    };

    Immune { id, ours, skill, element }
}

#[test]
fn slimes_phantasms_and_warded_mages_take_nothing_from_their_own_element() {
    let catalog = opponents!();

    for foe in [
        immune(3107, Element::Cryo),
        immune(3204, Element::Hydro),
        immune(3209, Element::Hydro),
        immune(3406, Element::Electro),
        immune(3103, Element::Cryo),
        immune(3201, Element::Hydro),
        immune(3301, Element::Pyro),
        immune(3404, Element::Electro),
    ] {
        let party = [foe.ours, BARBARA, NINGGUANG];
        let mut fight = Fight::new(catalog, party, &[foe.id, RIFTHOUND]);
        assert_eq!(fight.hit(foe.skill), 0, "{}", foe.id);
        assert_eq!(fight.foe_aura(), [foe.element], "{}", foe.id);
    }
}

#[test]
fn slimes_take_damage_from_another_element_and_keep_their_own() {
    const KLEE: u32 = 1306;
    let catalog = opponents!();

    for id in [3107, 3204, 3406] {
        let mut fight = Fight::new(catalog, [KLEE, NINGGUANG, BARBARA], &[id, RIFTHOUND]);
        assert!(fight.hit(13061) > 0, "{id}");
        assert_eq!(fight.foe_aura().len(), 1, "{id}");
    }
}

#[test]
fn a_hydro_phantasm_changes_its_skills_at_five_hp() {
    let catalog = opponents!();
    let mut fight = Fight::new(catalog, PARTY, &[3209, RIFTHOUND]);

    assert_eq!(fight.struck_by(32091), [1, 1, 1]);
    fight.set_foe_hp(0, 6);
    assert_eq!(fight.struck_by(32092), [2, 1, 1]);
    fight.set_foe_hp(0, 5);
    assert_eq!(fight.struck_by(32091), [3, 0, 0]);
}

#[test]
fn a_hydro_slimes_bubble_holds_its_target_until_the_round_ends() {
    const GURGLING_BUBBLE: u32 = 132_071;
    let catalog = opponents!();
    let mut fight = Fight::new(catalog, PARTY, &[LARGE_HYDRO_SLIME, RIFTHOUND]);
    fight.hit(PHYSICAL_2);
    let bubble = |fight: &Fight| fight.status(A, 0, GURGLING_BUBBLE, TokenKey::ROUND_COUNT);

    assert_eq!(fight.struck_by(32072)[0], 2);
    assert_eq!(bubble(&fight), Some(1));
    assert!(!fight.try_attack(A, PHYSICAL_2));
    fight.next_round();
    assert_eq!(bubble(&fight), None);
    assert!(fight.try_attack(A, PHYSICAL_2));
}

const TERRAIN_ADVANTAGE: u32 = 132_051;
const AERIAL_SUPERIORITY: u32 = 137_011;
const SCORCHED: u32 = 137_012;
const ACTIVATED: u32 = 137_013;

#[test]
fn a_grounded_shroom_takes_full_damage_and_is_scorched_by_pyro() {
    let catalog = opponents!();
    let party = [DILUC, FISCHL, KAEYA];
    let mut fight = Fight::new(catalog, party, &[3205, GROUNDED_GEOSHROOM]);
    assert_eq!(fight.foe_status(TERRAIN_ADVANTAGE), Some(0));
    assert_eq!(fight.struck_by(32051)[0], 2);

    fight.next_round();
    assert_eq!(fight.hit(PHYSICAL_2), 2);
    fight.hit(PYRO_3);

    assert_eq!(fight.foe_status(TERRAIN_ADVANTAGE), None);
    assert_eq!(fight.foe_status(SCORCHED), Some(0));
}

#[test]
fn an_activated_shroom_gains_one_energy_each_round() {
    let catalog = opponents!();
    let party = [FISCHL, DILUC, KAEYA];
    let mut fight = Fight::new(catalog, party, &[GROUNDED_GEOSHROOM, 3205]);
    fight.hit(FISCHL_SKILL);
    assert!(fight.foe_status(TERRAIN_ADVANTAGE).is_none());
    assert!(fight.foe_status(ACTIVATED).is_some());

    let before = fight.foe().energy;
    fight.next_round();

    assert_eq!(fight.foe().energy, before + 1);
}

#[test]
fn a_winged_shroom_cuts_one_until_pyro_scorches_it() {
    let catalog = opponents!();
    let party = [DILUC, FISCHL, KAEYA];
    let mut fight = Fight::new(catalog, party, &[3105, GROUNDED_GEOSHROOM]);

    assert_eq!(fight.hit(PHYSICAL_2), 1);
    fight.hit(PYRO_3);

    assert!(fight.foe_status(AERIAL_SUPERIORITY).is_none());
    assert!(fight.foe_status(SCORCHED).is_some());
}

#[test]
fn an_abyss_mage_wards_itself_again_the_round_after_its_ward_broke() {
    let catalog = opponents!();
    let hydro = (5201, 132_012, FISCHL, FISCHL_SKILL, 32011);
    let pyro = (5301, 133_011, BARBARA, HYDRO_1, 33011);

    for (mage, ward, ours, skill, normal) in [hydro, pyro] {
        let mut fight = Fight::new(catalog, [ours, DILUC, KAEYA], &[mage, RIFTHOUND]);
        fight.hit(skill);
        fight.hit(skill);
        assert_eq!(fight.foe_status(ward), None, "{mage}");
        assert!(fight.foe_status(STUN).is_some(), "{mage}");

        fight.set_foe_hp(0, 6);
        fight.next_round();
        fight.struck_by(normal);
        assert_eq!(fight.foe_status(ward), Some(2), "{mage}");
        assert_eq!(fight.foe_aura().len(), 1, "{mage}");
    }
}

#[test]
fn a_cryo_mage_freezes_only_once_its_ward_is_gone() {
    const CRYO_WARD: u32 = 131_031;
    let catalog = opponents!();
    let party = [BARBARA, DILUC, NINGGUANG];
    let mut fight = Fight::new(catalog, party, &[3103, RIFTHOUND]);

    for ward in [Some(1), None] {
        fight.hit(HYDRO_1);
        assert_eq!(fight.foe_status(CRYO_WARD), ward);
        assert_eq!(fight.foe_status(FROZEN), None);
    }

    fight.hit(HYDRO_1);
    assert!(fight.foe_status(FROZEN).is_some());
}

/// An Abyss Lector or Herald that rises again behind a ward.
struct Lector {
    id: u32,
    rebirth: u32,
    ward: u32,
    /// What a broken ward leaves, which ends its holder.
    embers: u32,
    normal: u32,
}

const HERALD: Lector = Lector {
    id: 4206,
    rebirth: 122_031,
    ward: 122_035,
    embers: 122_036,
    normal: 22031,
};
const PYRO_LECTOR: Lector = Lector {
    id: 4304,
    rebirth: 123_022,
    ward: 123_023,
    embers: 123_025,
    normal: 23021,
};
const ELECTRO_LECTOR: Lector = Lector {
    id: 4409,
    rebirth: 124_061,
    ward: 124_063,
    embers: 124_064,
    normal: 24061,
};
const RISEN_HP: u32 = 4;
const RAZOR: u32 = 1402;
const RAZOR_SKILL: u32 = 14022;

#[test]
fn an_abyss_lector_rises_behind_a_ward_and_falls_a_round_after_it_breaks() {
    let catalog = opponents!();
    let breakers = [
        (HERALD, RAZOR, RAZOR_SKILL),
        (PYRO_LECTOR, BARBARA, HYDRO_1),
        (ELECTRO_LECTOR, KAEYA, CRYO_3),
    ];

    for (lector, ours, skill) in breakers {
        let id = lector.id;
        let mut fight = Fight::new(catalog, [ours, NINGGUANG, COLLEI], &[id, RIFTHOUND]);
        assert!(fight.foe_status(lector.rebirth).is_some(), "{id}");
        fight.set_foe_hp(0, 1);
        fight.hit(skill);
        assert_eq!(fight.foe_hp(), RISEN_HP, "{id}");
        assert_eq!(fight.foe_status(lector.rebirth), None, "{id}");
        assert_eq!(fight.foe_status(lector.ward), Some(2), "{id}");
        assert_eq!(fight.hit(skill), 0, "{id}");
        assert_eq!(fight.foe_status(lector.ward), Some(1), "{id}");

        fight.next_round();
        fight.struck_by(lector.normal);
        fight.next_round();
        fight.set_foe_hp(0, 6);
        fight.hit(skill);
        assert_eq!(fight.foe_status(lector.ward), None, "{id}");
        assert!(fight.foe_status(lector.embers).is_some(), "{id}");
        assert!(!fight.try_attack(B, lector.normal), "{id}");
        assert_eq!(fight.foe_hp(), 6, "{id}");
        fight.next_round();
        assert!(fight.duel.character_on(B, CardId(id)).is_none(), "{id}");
    }
}

#[test]
fn a_risen_lectors_ward_keeps_both_usages_through_the_reaction_that_raised_it() {
    let catalog = opponents!();
    let pyro = (DILUC, PYRO_3);
    let cryo = (KAEYA, CRYO_3);
    let hydro = (BARBARA, HYDRO_1);

    for (lector, first, second) in [
        (HERALD, pyro, cryo),
        (HERALD, cryo, pyro),
        (PYRO_LECTOR, hydro, cryo),
        (PYRO_LECTOR, (RAZOR, RAZOR_SKILL), cryo),
        (ELECTRO_LECTOR, pyro, cryo),
        (ELECTRO_LECTOR, hydro, cryo),
    ] {
        let id = lector.id;
        let party = [first.0, second.0, NINGGUANG];
        let mut fight = Fight::new(catalog, party, &[id, RIFTHOUND]);
        fight.hit(first.1);
        fight.switch(1);
        fight.set_foe_hp(0, 1);

        for ward in [Some(2), Some(1), None] {
            fight.hit(second.1);
            assert_eq!(fight.foe_hp(), RISEN_HP, "{id} {first:?}");
            assert_eq!(fight.foe_status(lector.ward), ward, "{id} {first:?}");
        }

        assert!(fight.foe_status(lector.embers).is_some(), "{id} {first:?}");
    }
}

#[test]
fn a_risen_lectors_ward_holds_against_a_status_on_the_lector_and_leaves_no_cover_behind() {
    const HU_TAO: u32 = 1307;
    const BLOOD_BLOSSOM: u32 = 113_072;
    let catalog = opponents!();

    for lector in [HERALD, PYRO_LECTOR, ELECTRO_LECTOR] {
        let id = lector.id;
        let mut fight = Fight::new(catalog, [HU_TAO, KAEYA, BARBARA], &[id]);
        fight.set_foe_hp(0, 1);
        for skill in [13071, 13072, 13071] {
            fight.hit(skill);
        }

        assert!(fight.foe_status(BLOOD_BLOSSOM).is_some(), "{id}");
        fight.next_round();
        assert_eq!(fight.foe_hp(), RISEN_HP, "{id}");

        fight.switch(1);
        while fight.foe_status(lector.ward).is_some() {
            fight.hit(CRYO_3);
        }

        assert_eq!(fight.foe_status(HIDDEN_WARD), None, "{id}");
        assert_eq!(fight.hit(11031), 2, "{id}");
    }
}

#[test]
fn a_twin_lector_keeps_its_rebirth_when_the_other_rises() {
    const HONED: u32 = 124_062;
    let catalog = opponents!();
    let party = [KAEYA, NINGGUANG, COLLEI];
    let id = ELECTRO_LECTOR.id;
    let mut fight = Fight::new(catalog, party, &[id, id]);
    fight.set_foe_hp(0, 1);
    fight.hit(CRYO_3);

    for (status, holders) in [
        (HONED, [true, false]),
        (ELECTRO_LECTOR.ward, [true, false]),
        (ELECTRO_LECTOR.rebirth, [false, true]),
    ] {
        let held = [0, 1].map(|slot| fight.status(B, slot, status, LIFE).is_some());
        assert_eq!(held, holders, "{status}");
    }
}

const SUPPRESSION_MEK: u32 = 3308;
const ASSAULT_MEK: u32 = 3408;

#[test]
fn a_mek_is_stunned_by_the_opposite_arkhe_until_the_round_ends() {
    let catalog = opponents!();
    let party = [CLORINDE, KAEYA, DILUC];
    let mut fight = Fight::new(catalog, party, &[SUPPRESSION_MEK, ASSAULT_MEK]);

    assert_eq!(fight.struck_by(33082), [1, 1, 1]);
    fight.next_round();
    fight.hit(14121);
    assert!(fight.foe_status(STUN).is_some());
    assert!(!fight.try_attack(B, 33081));
    fight.next_round();
    assert!(fight.try_attack(B, 33081));
}

#[test]
fn a_mek_is_not_stunned_by_a_character_without_an_arkhe() {
    let catalog = opponents!();
    let mut fight = Fight::new(catalog, PARTY, &[ASSAULT_MEK, SUPPRESSION_MEK]);

    fight.hit(PHYSICAL_2);

    assert_eq!(fight.foe_status(STUN), None);
}

#[test]
fn an_assault_mek_shields_itself_then_answers_with_shield_slice() {
    const SHIELD_BLOCK: u32 = 134_081;
    let catalog = opponents!();
    let mut fight = Fight::new(catalog, PARTY, &[ASSAULT_MEK, SUPPRESSION_MEK]);
    fight.hit(PHYSICAL_2);
    assert!(fight.try_attack(B, 34082));
    assert_eq!(fight.status(B, 0, SHIELD_BLOCK, TokenKey::SHIELD), Some(2));

    let [before, ..] = fight.party_hp();
    assert_eq!(fight.hit(PHYSICAL_2), 0);

    assert_eq!(fight.party_hp()[0], before - 3);
    assert_eq!(fight.foe_status(SHIELD_BLOCK), None);
}

#[test]
fn a_suppression_meks_burst_prepares_two_more_shots_that_spend_its_next_turns() {
    const CALIBRATED_SHOT: u32 = 133_082;
    let catalog = opponents!();
    let mut fight = Fight::new(catalog, PARTY, &[SUPPRESSION_MEK, ASSAULT_MEK]);
    for _ in 0..2 {
        fight.hit(PHYSICAL_2);
        fight.struck_by(33081);
    }

    fight.set_foe_hp(0, 10);
    fight.hit(PHYSICAL_2);
    assert_eq!(fight.struck_by(33083)[0], 2);
    let [before, ..] = fight.party_hp();

    for (lost, prepares) in [(2, true), (4, false)] {
        fight.set_foe_hp(0, 10);
        fight.hit(PHYSICAL_2);
        assert_eq!(fight.party_hp()[0], before - lost);
        assert_eq!(fight.foe_status(CALIBRATED_SHOT).is_some(), prepares);
    }
}

const OUSIA_ENHANCER: u32 = 3009;
const PNEUMA_ENHANCER: u32 = 3010;

#[test]
fn an_ousia_enhancer_adds_one_to_its_side_and_one_more_while_boosted() {
    let catalog = opponents!();
    let mut fight = Fight::new(catalog, PARTY, &[RIFTHOUND, OUSIA_ENHANCER]);
    assert_eq!(fight.struck_by(36021)[0], 2);

    let mut fight = Fight::new(catalog, PARTY, &[OUSIA_ENHANCER, RIFTHOUND]);
    for (skill, damage) in [(30091, 3), (30092, 3), (30091, 4)] {
        assert_eq!(fight.struck_by(skill)[0], damage, "{skill}");
    }

    fight.next_round();
    assert_eq!(fight.struck_by(30091)[0], 3);
}

#[test]
fn a_pneuma_enhancer_heals_its_side_and_is_stunned_by_ousia() {
    let catalog = opponents!();
    let mut fight = Fight::new(catalog, PARTY, &[PNEUMA_ENHANCER, RIFTHOUND]);
    fight.set_foe_hp(1, 5);
    for (skill, healed) in [(30101, 6), (30102, 8)] {
        fight.struck_by(skill);
        assert_eq!(hp(&fight.duel, B, 1), healed, "{skill}");
    }

    let party = [LYNEY, KAEYA, NINGGUANG];
    let mut fight = Fight::new(catalog, party, &[PNEUMA_ENHANCER, RIFTHOUND]);
    fight.hit(13101);
    assert!(fight.foe_status(STUN).is_some());
}

#[test]
fn an_annihilation_mek_answers_every_third_card_we_play_until_it_is_stunned() {
    const FREE_EVENT: u32 = 332_001;
    let catalog = opponents!();
    let pneuma = (3411, 134_111, LYNEY, 13101);
    let ousia = (3208, 132_081, CLORINDE, 14121);

    for (mek, alert, ours, normal) in [pneuma, ousia] {
        let party = [ours, KAEYA, NINGGUANG];
        let mut fight = Fight::new(catalog, party, &[mek, RIFTHOUND]);
        let [before, ..] = fight.party_hp();
        assert_eq!(fight.combat_status(B, alert, COUNTER), Some(0));

        for (counted, lost) in [(1, 0), (2, 0), (0, 1)] {
            fight.play_event(FREE_EVENT);
            assert_eq!(fight.combat_status(B, alert, COUNTER), Some(counted));
            assert_eq!(fight.party_hp()[0], before - lost);
        }

        fight.hit(normal);
        assert_eq!(fight.combat_status(B, alert, COUNTER), None);
        assert!(fight.foe_status(STUN).is_some());
    }
}

#[test]
fn a_samachurls_staff_strikes_as_we_end_our_round_and_not_as_the_opponent_does() {
    const THUNDERCALL_STAFF: u32 = 134_101;
    let catalog = opponents!();
    let mut fight = Fight::new(catalog, PARTY, &[3410, RIFTHOUND]);
    fight.hit(PHYSICAL_2);
    assert_eq!(fight.struck_by(34102)[0], 2);
    assert_eq!(fight.combat_status(A, THUNDERCALL_STAFF, LIFE), Some(2));

    let [before, ..] = fight.party_hp();
    for _ in Controller::ALL {
        fight.pass();
        assert_eq!(fight.party_hp()[0], before - 1);
        assert_eq!(fight.combat_status(A, THUNDERCALL_STAFF, LIFE), Some(1));
    }
}

#[test]
fn an_eremite_daythunder_awakens_below_its_mark_with_one_more_energy_and_damage() {
    const AWAKENING: u32 = 134_121;
    let catalog = opponents!();
    let party = [DILUC, FISCHL, NINGGUANG];
    let mut fight = Fight::new(catalog, party, &[3412, RIFTHOUND]);
    fight.set_foe_hp(0, 8);
    let before = fight.foe().energy;

    fight.hit(PHYSICAL_2);

    assert_eq!(
        fight.status(B, 0, AWAKENING, TokenKey::ROUND_COUNT),
        Some(2)
    );
    assert_eq!(fight.foe().energy, before + 1);
    assert_eq!(fight.struck_by(34121)[0], 3);
}

#[test]
fn a_ring_dancer_and_a_hydro_rogue_gain_their_statuses_from_their_bursts() {
    let catalog = opponents!();
    let party = [DILUC, FISCHL, NINGGUANG];
    let ring_dancer = (4707, 27031, 27035, 127_032);
    let rogue = (4209, 22051, 22056, 122_051);

    for (id, normal, burst, status) in [ring_dancer, rogue] {
        let mut fight = Fight::new(catalog, party, &[id, RIFTHOUND]);
        fight.burst(normal, burst);
        assert_eq!(fight.foe_status(status), Some(2), "{id}");
    }
}

/// A Hypostasis whose core saves it `times` times over.
struct Hypostasis {
    id: u32,
    core: u32,
    recovering: u32,
    saved_hp: u32,
    times: u32,
}

const HYPOSTASES: [Hypostasis; 4] = [
    Hypostasis {
        id: 4106,
        core: 121_035,
        recovering: 121_037,
        saved_hp: 6,
        times: 1,
    },
    Hypostasis {
        id: 4107,
        core: 121_036,
        recovering: 121_038,
        saved_hp: 10,
        times: 1,
    },
    Hypostasis {
        id: 4401,
        core: 124_015,
        recovering: 124_017,
        saved_hp: 6,
        times: 2,
    },
    Hypostasis {
        id: 4402,
        core: 124_016,
        recovering: 124_018,
        saved_hp: 10,
        times: 2,
    },
];

#[test]
fn a_hypostasis_grows_its_core_back_the_next_round_a_set_number_of_times() {
    let catalog = opponents!();

    for foe in HYPOSTASES {
        let id = foe.id;
        let mut fight = Fight::new(catalog, PARTY, &[id]);
        let last_hit = |fight: &mut Fight| {
            fight.set_foe_hp(0, 1);
            assert!(fight.try_attack(A, PHYSICAL_2));
        };

        for _ in 0..foe.times {
            assert!(fight.foe_status(foe.core).is_some(), "{id}");
            last_hit(&mut fight);
            assert_eq!(fight.foe_hp(), foe.saved_hp, "{id}");
            assert_eq!(fight.foe_status(foe.core), None, "{id}");
            assert_eq!(fight.foe_status(foe.recovering), Some(1), "{id}");
            fight.next_round();
            assert_eq!(fight.foe_status(foe.recovering), None, "{id}");
        }

        last_hit(&mut fight);
        assert_eq!(fight.foe_hp(), foe.saved_hp, "{id}");
        fight.next_round();
        assert_eq!(fight.foe_status(foe.core), None, "{id}");
        assert_eq!(fight.foe_status(foe.recovering), None, "{id}");
        last_hit(&mut fight);
        assert_eq!(fight.duel.outcome().unwrap().winner, Some(A), "{id}");
    }
}

#[test]
fn an_emperor_of_fire_and_iron_hardens_and_blasts_on_its_next_turn() {
    const CARAPACE: u32 = 123_041;
    const ACCRUING_POWER: u32 = 123_043;
    let catalog = opponents!();

    for (id, burst, gained) in [(4306, 23048, 3), (4307, 23049, 6)] {
        let mut fight = Fight::new(catalog, PARTY, &[id]);
        assert_eq!(fight.foe_status(CARAPACE), Some(5), "{id}");
        for _ in 0..2 {
            fight.hit(PHYSICAL_2);
            fight.struck_by(23041);
        }

        fight.hit(PHYSICAL_2);
        let held = fight.foe_status(CARAPACE).unwrap_or(0);
        fight.struck_by(burst);
        assert_eq!(fight.foe_status(CARAPACE), Some(held + gained), "{id}");
        assert!(fight.foe_status(ACCRUING_POWER).is_some(), "{id}");

        let [_, standby, _] = fight.party_hp();
        fight.hit(PHYSICAL_2);
        assert_eq!(fight.party_hp()[1], standby - 2, "{id}");
    }
}

#[test]
fn a_qucusaur_draws_a_card_each_round_and_keeps_its_goldflame() {
    const GOLDFLAME: u32 = 123_061;
    let catalog = opponents!();

    for id in [4310, 4311] {
        let mut fight = Fight::new(catalog, PARTY, &[id]);
        for cards in [1, 2] {
            assert_eq!(fight.foe_status(GOLDFLAME), Some(1), "{id}");
            assert_eq!(fight.duel.field(B).hand.len(), cards, "{id}");
            fight.next_round();
        }
    }
}

const SEAHORSES: [u32; 2] = [4406, 4407];
const FONTEMER_PEARL: u32 = 124_033;
const SEAHORSE_NORMAL: u32 = 24031;

#[test]
fn a_seahorses_pearl_adds_one_and_gains_one_usage_a_round_from_its_skill() {
    let catalog = opponents!();
    let party = [DILUC, FISCHL, NINGGUANG];

    for id in SEAHORSES {
        let mut fight = Fight::new(catalog, party, &[id]);
        assert_eq!(fight.struck_by(SEAHORSE_NORMAL)[0], 3, "{id}");
        assert_eq!(fight.foe_status(FONTEMER_PEARL), Some(2), "{id}");
        for _ in 0..2 {
            fight.struck_by(24038);
            assert_eq!(fight.foe_status(FONTEMER_PEARL), Some(3), "{id}");
        }
    }
}

#[test]
fn a_seahorses_pearl_cuts_one_per_usage_and_its_burst_restores_it() {
    let catalog = opponents!();
    let party = [DILUC, FISCHL, NINGGUANG];

    for id in SEAHORSES {
        let mut fight = Fight::new(catalog, party, &[id]);
        assert_eq!(fight.hit(PHYSICAL_2), 1, "{id}");
        assert_eq!(fight.foe_status(FONTEMER_PEARL), Some(1), "{id}");

        fight.burst(SEAHORSE_NORMAL, 24036);
        assert_eq!(fight.foe_status(FONTEMER_PEARL), Some(2), "{id}");
        assert_eq!(fight.duel.field(B).summons.len(), 1, "{id}");
    }
}

/// A La Signora, the HP that breaks her seal, and the card she turns into.
struct Signora {
    id: u32,
    seal: u32,
    mark: u32,
    witch: u32,
}

const SIGNORAS: [Signora; 4] = [
    Signora { id: 2102, seal: 121_021, mark: 4, witch: 6301 },
    Signora { id: SIGNORA, seal: 121_023, mark: 15, witch: 6302 },
    Signora { id: 4104, seal: 121_024, mark: 25, witch: 6303 },
    Signora { id: 4105, seal: 121_021, mark: 4, witch: 6304 },
];
const SIGNORA_NORMAL: u32 = 21021;
const SIGNORA_BURST: u32 = 21023;
/// Every active skill of a Crimson Witch of Embers.
const WITCH_SKILLS: [u32; 3] = [63011, 63012, 63013];

#[test]
fn signora_turns_into_the_witch_at_her_own_mark_as_a_round_starts() {
    let catalog = opponents!();

    for boss in SIGNORAS {
        let mut fight = Fight::new(catalog, PARTY, &[boss.id]);
        assert!(fight.foe_status(boss.seal).is_some(), "{}", boss.id);
        for (hp, card) in [(boss.mark + 1, boss.id), (boss.mark, boss.witch)] {
            fight.set_foe_hp(0, hp);
            fight.next_round();
            assert_eq!(fight.foe_id(), CardId(card), "{} at {hp}", boss.id);
        }
    }
}

#[test]
fn signora_turns_into_the_witch_by_her_burst_and_at_one_hp_by_a_last_hit() {
    let catalog = opponents!();

    for boss in SIGNORAS {
        let mut fight = Fight::new(catalog, PARTY, &[boss.id]);
        fight.burst(SIGNORA_NORMAL, SIGNORA_BURST);
        assert_eq!(fight.foe_id(), CardId(boss.witch));

        let mut fight = Fight::new(catalog, PARTY, &[boss.id]);
        fight.set_foe_hp(0, 1);
        fight.hit(PHYSICAL_2);
        assert_eq!(fight.foe_id(), CardId(boss.witch));
        assert_eq!(fight.foe_hp(), 1);
    }
}

/// Did the opponent use a witch's skills, and nothing else?
fn only_witch_skills(used: &[u32]) -> bool {
    !used.is_empty() && used.iter().all(|skill| WITCH_SKILLS.contains(skill))
}

#[test]
fn signora_attacks_as_the_witch_in_the_round_that_opens_with_her_change() {
    let catalog = opponents!();

    for boss in SIGNORAS {
        let mut fight = Fight::new(catalog, PARTY, &[boss.id]);
        fight.set_foe_hp(0, boss.mark);
        fight.next_round();

        let used = fight.foe_round();

        assert!(only_witch_skills(&used), "{}: {used:?}", boss.id);
        assert_eq!(used.len(), 2, "{}: {used:?}", boss.id);
    }
}

#[test]
fn signora_brought_down_early_in_a_round_fights_on_as_the_witch_in_it() {
    let catalog = opponents!();

    for boss in SIGNORAS {
        let mut fight = Fight::new(catalog, PARTY, &[boss.id]);
        fight.set_foe_hp(0, 1);
        fight.hit(PHYSICAL_2);

        let used = fight.foe_round();

        assert!(only_witch_skills(&used), "{}: {used:?}", boss.id);
    }
}

#[test]
fn signora_uses_what_her_burst_left_of_the_round_as_the_witch() {
    let catalog = opponents!();

    for boss in SIGNORAS {
        let mut fight = Fight::new(catalog, PARTY, &[boss.id]);
        fight.foe_round();

        let used = fight.foe_round();

        let [SIGNORA_BURST, rest @ ..] = used.as_slice() else {
            panic!("{}: {used:?}", boss.id);
        };
        assert!(only_witch_skills(rest), "{}: {used:?}", boss.id);
    }
}

#[test]
fn signora_uses_two_skills_in_the_round_she_changes_however_many_dice_it_has() {
    let catalog = opponents!();

    for boss in SIGNORAS {
        let mut fight = Fight::new(catalog, PARTY, &[boss.id]);
        while fight.duel.round() < 4 {
            fight.next_round();
        }
        let foe = character(&fight.duel, B, 0);
        let state = fight.duel.character_mut(foe).unwrap();
        state.energy = state.max_energy;
        fight.next_round();

        let used = fight.foe_round();

        assert_eq!(used.first(), Some(&SIGNORA_BURST), "{}: {used:?}", boss.id);
        assert_eq!(used.len(), 2, "{}: {used:?}", boss.id);
    }
}

#[test]
fn a_hydrogunners_equipment_cuts_one_and_adds_one_healing() {
    const EQUIPMENT: u32 = 132_031;
    let catalog = opponents!();
    let party = [KEQING, DILUC, NINGGUANG];
    let mut fight = Fight::new(catalog, party, &[3203, 3203]);
    fight.burst(32031, 32033);
    fight.next_round();
    assert_eq!(fight.hit(14031), 1);
    assert_eq!(fight.foe_status(EQUIPMENT), Some(2));

    fight.set_foe_hp(1, 3);
    fight.struck_by(32032);
    assert_eq!(hp(&fight.duel, B, 1), 5);
}
