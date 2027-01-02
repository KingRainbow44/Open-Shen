use crate::dice::DieFace;
use crate::error::StoreError;
use crate::ids::{CardGuid, CardId, Controller, RuleId, SkillId};
use crate::ops::Operation;
use crate::ops::gm::GmChange;
use crate::proto::{self, operation_bin::Op};
use crate::setup::{
    DeckList, DiceCurve, DuelMode, DuelSetup, FirstHand, FixedRoll, PhaseTimers, PveRule,
    ReserveCard, SeatKind, SeatSetup, StartingCard,
};

impl DuelSetup {
    pub fn to_bin(&self) -> proto::DuelSetupBin {
        let first = match self.first {
            FirstHand::Random => 0,
            FirstHand::Fixed(controller) => controller.wire(),
        };
        let timers = self.timers.map(|timers| proto::PhaseTimersBin {
            turn_ms: timers.turn_ms,
            start_bonus_ms: timers.start_bonus_ms,
            roll_bonus_ms: timers.roll_bonus_ms,
            round_bonus_ms: timers.round_bonus_ms,
            ..Default::default()
        });

        proto::DuelSetupBin {
            rule: self.rule.0,
            first,
            seats: self.seats.iter().map(seat_bin).collect(),
            timers,
            mode_combat_statuses: self.mode.combat_statuses.iter().map(|id| id.0).collect(),
            mode_skip_reroll: self.mode.skip_reroll,
            mode_character_statuses: self.mode.character_statuses.iter().map(|id| id.0).collect(),
            mode_automatic: self.mode.automatic,
            mode_discover_refreshes: self.mode.discover_refreshes,
            last_round: self.last_round.unwrap_or(0),
            mode_skip_redraw: self.mode.skip_redraw,
            mode_keep_deck_order: self.mode.keep_deck_order,
            ..Default::default()
        }
    }

    pub fn from_bin(bin: proto::DuelSetupBin) -> Result<Self, StoreError> {
        let first = match bin.first {
            0 => FirstHand::Random,
            value => FirstHand::Fixed(
                Controller::from_wire(value)
                    .ok_or(StoreError::Invalid { field: "first", value: u64::from(value) })?,
            ),
        };

        let count = bin.seats.len();
        let [first_seat, second_seat]: [proto::SeatSetupBin; 2] = bin
            .seats
            .try_into()
            .map_err(|_| StoreError::Invalid { field: "seats", value: count as u64 })?;
        let timers = bin.timers.map(|timers| PhaseTimers {
            turn_ms: timers.turn_ms,
            start_bonus_ms: timers.start_bonus_ms,
            roll_bonus_ms: timers.roll_bonus_ms,
            round_bonus_ms: timers.round_bonus_ms,
        });

        Ok(Self {
            rule: RuleId(bin.rule),
            first,
            seats: [seat_setup(first_seat)?, seat_setup(second_seat)?],
            timers,
            mode: DuelMode {
                combat_statuses: bin.mode_combat_statuses.into_iter().map(CardId).collect(),
                character_statuses: bin
                    .mode_character_statuses
                    .into_iter()
                    .map(CardId)
                    .collect(),
                skip_reroll: bin.mode_skip_reroll,
                skip_redraw: bin.mode_skip_redraw,
                keep_deck_order: bin.mode_keep_deck_order,
                automatic: bin.mode_automatic,
                discover_refreshes: bin.mode_discover_refreshes,
            },
            last_round: (bin.last_round > 0).then_some(bin.last_round),
        })
    }
}

fn fixed_roll_bin(fixed: &FixedRoll) -> proto::FixedRollBin {
    let sides = |faces: &[DieFace]| faces.iter().map(|face| face.wire()).collect();

    proto::FixedRollBin {
        roll: sides(&fixed.roll),
        reroll: sides(&fixed.reroll),
        ..Default::default()
    }
}

fn fixed_roll(bin: proto::FixedRollBin) -> Result<FixedRoll, StoreError> {
    let faces = |sides: Vec<u32>| {
        sides
            .into_iter()
            .map(|side| {
                DieFace::from_wire(side)
                    .ok_or(StoreError::Invalid { field: "fixed roll", value: u64::from(side) })
            })
            .collect::<Result<Vec<_>, _>>()
    };

    Ok(FixedRoll { roll: faces(bin.roll)?, reroll: faces(bin.reroll)? })
}

fn seat_bin(seat: &SeatSetup) -> proto::SeatSetupBin {
    proto::SeatSetupBin {
        characters: seat.deck.characters.iter().map(|id| id.0).collect(),
        cards: seat.deck.cards.iter().map(|id| id.0).collect(),
        card_faces: seat
            .card_faces
            .iter()
            .map(|(id, face)| (id.0, *face))
            .collect(),
        card_back: seat.card_back,
        field_show: seat.field_show,
        hp_override: seat.hp_override.clone(),
        fixed_deck: seat.kind == SeatKind::Fixed,
        pve_rule: seat.pve_rule.as_ref().map(pve_rule_bin),
        reserve: seat.reserve.iter().map(reserve_card_bin).collect(),
        opening: seat.opening.map_or(0, |slot| {
            u32::try_from(slot + 1).expect("a character slot fits u32")
        }),
        fixed_rolls: seat.fixed_rolls.iter().map(fixed_roll_bin).collect(),
        starting_cards: seat.starting_cards.iter().map(starting_card_bin).collect(),
        ..Default::default()
    }
}

fn starting_card_bin(card: &StartingCard) -> proto::StartingCardBin {
    proto::StartingCardBin {
        card: card.id.0,
        slot: card.slot.map_or(0, |slot| {
            u32::try_from(slot + 1).expect("a character slot fits u32")
        }),
        ..Default::default()
    }
}

fn reserve_card_bin(card: &ReserveCard) -> proto::ReserveCardBin {
    proto::ReserveCardBin {
        card: card.id.0,
        cond_count: card.cond_count,
        ..Default::default()
    }
}

fn pve_rule_bin(rule: &PveRule) -> proto::PveRuleBin {
    proto::PveRuleBin {
        element_dice: Some(dice_curve_bin(rule.element_dice)),
        any_dice: Some(dice_curve_bin(rule.any_dice)),
        unaligned_priority: rule.unaligned_priority,
        energy_priority: rule.energy_priority,
        ..Default::default()
    }
}

fn dice_curve_bin(curve: DiceCurve) -> proto::DiceCurveBin {
    proto::DiceCurveBin {
        first: curve.first,
        growth: curve.growth,
        growth_max: curve.growth_max,
        ..Default::default()
    }
}

fn seat_setup(bin: proto::SeatSetupBin) -> Result<SeatSetup, StoreError> {
    let kind = if bin.fixed_deck {
        SeatKind::Fixed
    } else {
        SeatKind::Built
    };

    Ok(SeatSetup {
        kind,
        deck: DeckList {
            characters: bin.characters.into_iter().map(CardId).collect(),
            cards: bin.cards.into_iter().map(CardId).collect(),
        },
        card_faces: bin
            .card_faces
            .into_iter()
            .map(|(id, face)| (CardId(id), face))
            .collect(),
        card_back: bin.card_back,
        field_show: bin.field_show,
        hp_override: bin.hp_override,
        pve_rule: bin.pve_rule.map(pve_rule),
        reserve: bin.reserve.into_iter().map(reserve_card).collect(),
        opening: bin.opening.checked_sub(1).map(|slot| slot as usize),
        fixed_rolls: bin
            .fixed_rolls
            .into_iter()
            .map(fixed_roll)
            .collect::<Result<_, _>>()?,
        starting_cards: bin.starting_cards.into_iter().map(starting_card).collect(),
    })
}

fn starting_card(bin: proto::StartingCardBin) -> StartingCard {
    StartingCard {
        id: CardId(bin.card),
        slot: bin.slot.checked_sub(1).map(|slot| slot as usize),
    }
}

fn reserve_card(bin: proto::ReserveCardBin) -> ReserveCard {
    ReserveCard { id: CardId(bin.card), cond_count: bin.cond_count }
}

fn pve_rule(bin: proto::PveRuleBin) -> PveRule {
    PveRule {
        element_dice: dice_curve(bin.element_dice.unwrap_or_default()),
        any_dice: dice_curve(bin.any_dice.unwrap_or_default()),
        unaligned_priority: bin.unaligned_priority,
        energy_priority: bin.energy_priority,
    }
}

fn dice_curve(bin: proto::DiceCurveBin) -> DiceCurve {
    DiceCurve {
        first: bin.first,
        growth: bin.growth,
        growth_max: bin.growth_max,
    }
}

impl Operation {
    pub fn to_bin(&self) -> proto::OperationBin {
        let guids = |cards: &[CardGuid]| cards.iter().map(|card| card.get()).collect();
        let op = match self {
            Self::Redraw { cards } => {
                Op::Redraw(proto::RedrawBin { cards: guids(cards), ..Default::default() })
            }
            Self::SelectOnStage { character, dice } => Op::SelectOnStage(proto::SelectOnStageBin {
                character: character.get(),
                dice: dice.clone(),
                ..Default::default()
            }),
            Self::Reroll { dice } => {
                Op::Reroll(proto::RerollBin { dice: dice.clone(), ..Default::default() })
            }
            Self::Attack { skill, dice } => Op::Attack(proto::AttackBin {
                skill: skill.0,
                dice: dice.clone(),
                ..Default::default()
            }),
            Self::PlayCard { card, dice, targets, replace } => Op::PlayCard(proto::PlayCardBin {
                card: card.get(),
                dice: dice.clone(),
                targets: guids(targets),
                replace: replace.map_or(0, CardGuid::get),
                ..Default::default()
            }),
            Self::Tune { card, die } => {
                Op::Tune(proto::TuneBin { card: card.get(), die: *die, ..Default::default() })
            }
            Self::Pass => Op::Pass(proto::PassBin::default()),
            Self::Surrender => Op::Surrender(proto::SurrenderBin::default()),
            Self::Discover { card } => {
                Op::Discover(proto::DiscoverBin { card: card.get(), ..Default::default() })
            }
            Self::DiscoverRefresh => Op::DiscoverRefresh(proto::DiscoverRefreshBin::default()),
            Self::ChangeCharacterIndex { characters } => {
                Op::ChangeCharacterIndex(proto::ChangeCharacterIndexBin {
                    characters: guids(characters),
                    ..Default::default()
                })
            }
            Self::Gm(GmChange::SetHp { character, hp }) => Op::GmSetHp(proto::GmSetHpBin {
                character: character.get(),
                hp: *hp,
                ..Default::default()
            }),
            Self::Gm(GmChange::SetDice { faces }) => Op::GmSetDice(proto::GmSetDiceBin {
                faces: faces.iter().map(|face| face.wire()).collect(),
                ..Default::default()
            }),
            Self::Gm(GmChange::AddHand { card }) => {
                Op::GmAddHand(proto::GmAddHandBin { card: card.0, ..Default::default() })
            }
        };

        proto::OperationBin { op: Some(op), ..Default::default() }
    }

    pub fn from_bin(bin: proto::OperationBin) -> Result<Self, StoreError> {
        let op = match bin.op.ok_or(StoreError::Missing("op"))? {
            Op::Redraw(bin) => Self::Redraw { cards: guids("cards", bin.cards)? },
            Op::SelectOnStage(bin) => Self::SelectOnStage {
                character: guid("character", bin.character)?,
                dice: bin.dice,
            },
            Op::Reroll(bin) => Self::Reroll { dice: bin.dice },
            Op::Attack(bin) => Self::Attack { skill: SkillId(bin.skill), dice: bin.dice },
            Op::PlayCard(bin) => Self::PlayCard {
                card: guid("card", bin.card)?,
                dice: bin.dice,
                targets: guids("targets", bin.targets)?,
                replace: CardGuid::new(bin.replace),
            },
            Op::Tune(bin) => Self::Tune { card: guid("card", bin.card)?, die: bin.die },
            Op::Pass(_) => Self::Pass,
            Op::Surrender(_) => Self::Surrender,
            Op::Discover(bin) => Self::Discover { card: guid("card", bin.card)? },
            Op::DiscoverRefresh(_) => Self::DiscoverRefresh,
            Op::ChangeCharacterIndex(bin) => {
                Self::ChangeCharacterIndex { characters: guids("characters", bin.characters)? }
            }
            Op::GmSetHp(bin) => Self::Gm(GmChange::SetHp {
                character: guid("character", bin.character)?,
                hp: bin.hp,
            }),
            Op::GmSetDice(bin) => Self::Gm(GmChange::SetDice { faces: faces("faces", bin.faces)? }),
            Op::GmAddHand(bin) => Self::Gm(GmChange::AddHand { card: CardId(bin.card) }),
        };

        Ok(op)
    }
}

fn guid(field: &'static str, value: u32) -> Result<CardGuid, StoreError> {
    CardGuid::new(value).ok_or(StoreError::Invalid { field, value: u64::from(value) })
}

fn guids(field: &'static str, values: Vec<u32>) -> Result<Vec<CardGuid>, StoreError> {
    values.into_iter().map(|value| guid(field, value)).collect()
}

fn faces(field: &'static str, values: Vec<u32>) -> Result<Vec<DieFace>, StoreError> {
    let face = |value: u32| {
        DieFace::from_wire(value).ok_or(StoreError::Invalid { field, value: u64::from(value) })
    };

    values.into_iter().map(face).collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_protobuf::Message;

    use super::*;
    use crate::ai::{self, AiTree};
    use crate::catalog::CardCatalog;
    use crate::dice::Element;
    use crate::error::OpError;
    use crate::ids::{CardGuid, CardId, Controller, DuelTime, RuleId, SkillId};
    use crate::setup::{
        DeckList, DiceCurve, DuelMode, FirstHand, FixedRoll, PhaseTimers, PveRule, SeatKind,
        SeatSetup,
    };
    use crate::state::Duel;
    use crate::testing::{T0, timed};
    use crate::view::DuelView;
    use crate::view::output::Pack;

    fn guid(value: u32) -> CardGuid {
        CardGuid::new(value).unwrap()
    }

    fn golden_setup() -> DuelSetup {
        let player = SeatSetup {
            kind: SeatKind::Built,
            deck: DeckList {
                characters: vec![CardId(1101)],
                cards: vec![CardId(330_001)],
            },
            card_faces: BTreeMap::from([(CardId(330_001), 7)]),
            card_back: 2,
            field_show: 3,
            hp_override: Vec::new(),
            pve_rule: None,
            reserve: Vec::new(),
            opening: None,
            fixed_rolls: Vec::new(),
            starting_cards: Vec::new(),
        };
        let fixed = SeatSetup {
            kind: SeatKind::Fixed,
            deck: DeckList { characters: vec![CardId(1201)], cards: Vec::new() },
            card_faces: BTreeMap::new(),
            card_back: 0,
            field_show: 0,
            hp_override: vec![0, 20],
            pve_rule: None,
            reserve: Vec::new(),
            opening: None,
            fixed_rolls: Vec::new(),
            starting_cards: Vec::new(),
        };

        DuelSetup {
            rule: RuleId(1),
            first: FirstHand::Fixed(Controller::B),
            seats: [player, fixed],
            timers: Some(PhaseTimers {
                turn_ms: 1000,
                start_bonus_ms: 0,
                roll_bonus_ms: 300,
                round_bonus_ms: 0,
            }),
            mode: DuelMode::default(),
            last_round: None,
        }
    }

    const GOLDEN_SETUP: &[u8] = b"\x08\x01\x10\x02\
        \x1a\x15\x0a\x02\xcd\x08\x12\x03\x91\x92\x14\
        \x1a\x06\x08\x91\x92\x14\x10\x07\x20\x02\x28\x03\
        \x1a\x0a\x0a\x02\xb1\x09\x32\x02\x00\x14\x38\x01\
        \x22\x06\x08\xe8\x07\x18\xac\x02";

    #[test]
    fn a_monster_seat_s_rule_round_trips_through_the_setup_bin() {
        let mut setup = golden_setup();
        setup.seats[1].pve_rule = Some(PveRule {
            element_dice: DiceCurve { first: 6, growth: 1, growth_max: 2 },
            any_dice: DiceCurve { first: 4, growth: 2, growth_max: 3 },
            unaligned_priority: 7,
            energy_priority: -1000,
        });

        let bytes = setup.to_bin().encode_to_vec();

        let decoded = proto::DuelSetupBin::decode(bytes.as_slice()).unwrap();
        assert_eq!(DuelSetup::from_bin(decoded), Ok(setup));
    }

    #[test]
    fn a_heated_battle_mode_round_trips_through_the_setup_bin() {
        let mut setup = golden_setup();
        setup.mode = DuelMode {
            combat_statuses: vec![CardId(510_101)],
            character_statuses: vec![CardId(510_202)],
            skip_reroll: true,
            ..DuelMode::default()
        };

        let bytes = setup.to_bin().encode_to_vec();

        let decoded = proto::DuelSetupBin::decode(bytes.as_slice()).unwrap();
        assert_eq!(DuelSetup::from_bin(decoded), Ok(setup));
    }

    #[test]
    fn a_guide_game_s_kept_hands_and_deck_order_round_trip_through_the_setup_bin() {
        let mut setup = golden_setup();
        setup.mode = DuelMode {
            skip_redraw: true,
            keep_deck_order: true,
            ..DuelMode::default()
        };

        let bytes = setup.to_bin().encode_to_vec();

        let decoded = proto::DuelSetupBin::decode(bytes.as_slice()).unwrap();
        assert_eq!(DuelSetup::from_bin(decoded), Ok(setup));
    }

    #[test]
    fn scripted_dice_round_trip_through_the_setup_bin() {
        let mut setup = golden_setup();
        setup.seats[0].fixed_rolls = vec![
            FixedRoll::default(),
            FixedRoll {
                roll: vec![DieFace::Omni; 8],
                reroll: vec![DieFace::Of(Element::Geo)],
            },
        ];

        let bytes = setup.to_bin().encode_to_vec();

        let decoded = proto::DuelSetupBin::decode(bytes.as_slice()).unwrap();
        assert_eq!(DuelSetup::from_bin(decoded), Ok(setup));
    }

    #[test]
    fn a_preset_opening_slot_round_trips_through_the_setup_bin() {
        let mut setup = golden_setup();
        setup.seats[0].opening = Some(0);

        let bytes = setup.to_bin().encode_to_vec();

        let decoded = proto::DuelSetupBin::decode(bytes.as_slice()).unwrap();
        assert_eq!(DuelSetup::from_bin(decoded), Ok(setup));
    }

    #[test]
    fn starting_cards_round_trip_through_the_setup_bin() {
        let mut setup = golden_setup();
        setup.seats[1].starting_cards = vec![
            StartingCard { id: CardId(322_007), slot: None },
            StartingCard { id: CardId(211_021), slot: Some(0) },
        ];

        let bytes = setup.to_bin().encode_to_vec();

        let decoded = proto::DuelSetupBin::decode(bytes.as_slice()).unwrap();
        assert_eq!(DuelSetup::from_bin(decoded), Ok(setup));
    }

    #[test]
    fn an_endless_swarm_reserve_and_last_round_round_trip_through_the_setup_bin() {
        let mut setup = golden_setup();
        setup.seats[1].reserve = vec![
            ReserveCard { id: CardId(3201), cond_count: 3 },
            ReserveCard { id: CardId(3406), cond_count: 0 },
        ];
        setup.last_round = Some(4);

        let bytes = setup.to_bin().encode_to_vec();

        let decoded = proto::DuelSetupBin::decode(bytes.as_slice()).unwrap();
        assert_eq!(DuelSetup::from_bin(decoded), Ok(setup));
    }

    #[test]
    fn an_automatic_artistry_mode_round_trips_through_the_setup_bin() {
        let mut setup = golden_setup();
        setup.mode = DuelMode {
            automatic: true,
            discover_refreshes: 2,
            ..DuelMode::default()
        };

        let bytes = setup.to_bin().encode_to_vec();

        let decoded = proto::DuelSetupBin::decode(bytes.as_slice()).unwrap();
        assert_eq!(DuelSetup::from_bin(decoded), Ok(setup));
    }

    #[test]
    fn duel_setup_and_operation_store_bins_match_their_golden_bytes_and_round_trip() {
        let setup = golden_setup();
        let play = Operation::PlayCard {
            card: guid(5),
            dice: vec![0, 2],
            targets: vec![guid(3)],
            replace: None,
        };

        let setup_bytes = setup.to_bin().encode_to_vec();
        let play_bytes = play.to_bin().encode_to_vec();

        assert_eq!(setup_bytes, GOLDEN_SETUP);
        assert_eq!(play_bytes, b"\x2a\x09\x08\x05\x12\x02\x00\x02\x1a\x01\x03");
        let decoded = proto::DuelSetupBin::decode(GOLDEN_SETUP).unwrap();
        assert_eq!(DuelSetup::from_bin(decoded), Ok(setup));
        let ops = [
            Operation::Redraw { cards: vec![guid(9), guid(4)] },
            Operation::SelectOnStage { character: guid(2), dice: vec![1] },
            Operation::Reroll { dice: Vec::new() },
            Operation::Attack { skill: SkillId(11_011), dice: vec![0, 1, 2] },
            play,
            Operation::PlayCard {
                card: guid(6),
                dice: Vec::new(),
                targets: Vec::new(),
                replace: Some(guid(7)),
            },
            Operation::Tune { card: guid(8), die: 3 },
            Operation::Pass,
            Operation::Surrender,
            Operation::DiscoverRefresh,
            Operation::ChangeCharacterIndex { characters: vec![guid(3), guid(1), guid(2)] },
            Operation::Gm(GmChange::SetHp { character: guid(2), hp: 0 }),
            Operation::Gm(GmChange::SetDice {
                faces: vec![DieFace::Omni, DieFace::Of(Element::Pyro)],
            }),
            Operation::Gm(GmChange::AddHand { card: CardId(330_001) }),
        ];

        for op in ops {
            let bytes = op.to_bin().encode_to_vec();
            let decoded = proto::OperationBin::decode(bytes.as_slice()).unwrap();
            assert_eq!(Operation::from_bin(decoded), Ok(op));
        }
    }

    #[test]
    fn bins_that_name_no_card_or_seat_are_refused() {
        let empty = proto::OperationBin::default();
        let no_card = proto::OperationBin {
            op: Some(proto::operation_bin::Op::Tune(proto::TuneBin::default())),
            ..Default::default()
        };

        let mut one_seat = golden_setup().to_bin();
        one_seat.seats.pop();
        let mut bad_first = golden_setup().to_bin();
        bad_first.first = 3;

        assert_eq!(Operation::from_bin(empty), Err(StoreError::Missing("op")));
        assert_eq!(
            Operation::from_bin(no_card),
            Err(StoreError::Invalid { field: "card", value: 0 })
        );
        assert_eq!(
            DuelSetup::from_bin(one_seat),
            Err(StoreError::Invalid { field: "seats", value: 1 })
        );
        assert_eq!(
            DuelSetup::from_bin(bad_first),
            Err(StoreError::Invalid { field: "first", value: 3 })
        );
    }

    type Log = Vec<(Controller, Vec<u8>)>;

    const AI_MOVES: usize = 2;

    /// What a host does on restore: decode the snapshot, then `new`, `start` and `apply` in order.
    fn replay(
        catalog: &CardCatalog,
        setup: &[u8],
        seed: u64,
        log: &Log,
        now: DuelTime,
    ) -> Result<(Duel, usize), OpError> {
        let setup = DuelSetup::from_bin(proto::DuelSetupBin::decode(setup).unwrap()).unwrap();
        let mut duel = Duel::new(catalog, setup, seed).unwrap();
        let mut packs = duel.start(catalog, now).len();
        for (who, bytes) in log {
            let op = Operation::from_bin(proto::OperationBin::decode(bytes.as_slice()).unwrap());
            packs += duel.apply(catalog, *who, op.unwrap(), now)?.len();
        }

        Ok((duel, packs))
    }

    fn untimed(mut view: DuelView) -> DuelView {
        view.timers.clear();
        view
    }

    /// A timed duel driven by hand, by timeouts and by the AI, logged the way a host logs it.
    fn played(catalog: &CardCatalog) -> (Duel, usize, Log) {
        let mut duel = Duel::new(catalog, timed(), 7).unwrap();
        let mut packs = duel.start(catalog, T0).len();
        let mut log = Log::new();
        let mut record = |log: &mut Log, applied: Vec<(Controller, Operation, Vec<Pack>)>| {
            for (who, op, out) in applied {
                packs += out.len();
                log.push((who, op.to_bin().encode_to_vec()));
            }
        };

        let apply = |duel: &mut Duel, who: Controller, op: Operation| {
            let now = DuelTime(500);
            let out = duel.apply(catalog, who, op.clone(), now).unwrap();

            vec![(who, op, out)]
        };

        let redraw = duel.field(Controller::A).hand[..2].to_vec();
        let applied = apply(
            &mut duel,
            Controller::A,
            Operation::Redraw { cards: redraw },
        );
        record(&mut log, applied);
        let applied = duel.tick(catalog, DuelTime(1000));
        record(&mut log, applied);
        let character = duel.field(Controller::B).characters[1];
        let op = Operation::SelectOnStage { character, dice: Vec::new() };
        let applied = apply(&mut duel, Controller::B, op);
        record(&mut log, applied);
        let applied = duel.tick(catalog, DuelTime(2500));
        record(&mut log, applied);
        let op = Operation::Reroll { dice: vec![0, 1] };
        let applied = apply(&mut duel, Controller::A, op);
        record(&mut log, applied);
        let applied = duel.tick(catalog, DuelTime(5000));
        record(&mut log, applied);
        let character = duel.field(Controller::A).characters[2];
        let op = Operation::SelectOnStage { character, dice: vec![0] };
        let applied = apply(&mut duel, Controller::A, op);
        record(&mut log, applied);
        let applied = duel.tick(catalog, DuelTime(20_000));
        record(&mut log, applied);
        for _ in 0..AI_MOVES {
            let who = Controller::ALL
                .into_iter()
                .find(|controller| duel.awaiting().waits_for(*controller))
                .expect("the duel waits for someone");
            let op = ai::decide(&duel, catalog, AiTree::built_in(), who);
            let applied = apply(&mut duel, who, op);
            record(&mut log, applied);
        }

        (duel, packs, log)
    }

    #[test]
    fn replaying_the_logged_operations_reaches_the_same_state_and_pack_count() {
        let catalog = CardCatalog::for_tests().build();
        let (duel, packs, log) = played(&catalog);
        let setup = timed().to_bin().encode_to_vec();

        let (replayed, replayed_packs) =
            replay(&catalog, &setup, 7, &log, DuelTime(90_000)).unwrap();

        assert_eq!(log.len(), 8 + AI_MOVES);
        assert_eq!(replayed_packs, packs);
        for viewer in Controller::ALL {
            assert_eq!(untimed(replayed.view(viewer)), untimed(duel.view(viewer)));
        }

        assert_eq!(replayed.round(), duel.round());
    }

    #[test]
    fn a_replay_entry_apply_refuses_fails_the_replay() {
        let catalog = CardCatalog::for_tests().build();
        let (_, _, mut log) = played(&catalog);
        let setup = timed().to_bin().encode_to_vec();
        log.remove(0);

        let replayed = replay(&catalog, &setup, 7, &log, DuelTime(90_000));

        assert!(replayed.is_err());
    }
}
