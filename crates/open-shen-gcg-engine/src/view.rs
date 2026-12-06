use crate::dice::DieFace;
use crate::ids::{CardGuid, CardId, Controller, DuelTime};
use crate::output::{CardSnapshot, Msg, Pack};
use crate::phase::{Awaiting, Phase};
use crate::setup::ReserveCard;
use crate::state::{Duel, Zone};

/// One side's board as a viewer sees it; the opponent's dice show only as a count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldView {
    pub controller: Controller,
    pub deck_count: usize,
    pub hand: Vec<CardGuid>,
    pub characters: Vec<CardGuid>,
    pub active: Option<CardGuid>,
    pub combat_statuses: Vec<CardGuid>,
    pub summons: Vec<CardGuid>,
    pub supports: Vec<CardGuid>,
    /// Each die's client slot and face.
    pub dice: Vec<(u32, DieFace)>,
    pub dice_count: usize,
    pub passed: bool,
    pub card_back: u32,
    pub field_show: u32,
    /// The side's whole reserve lineup, entered cards included, as official `waiting_list`.
    pub reserve: Vec<ReserveCard>,
    pub discover_refreshes: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimerView {
    pub controller: Controller,
    pub begin: DuelTime,
    pub deadline: DuelTime,
}

/// What `GCGDuel` needs for one viewer: cards in hand, in play or on offer, both fields, waits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DuelView {
    pub viewer: Controller,
    pub round: u32,
    pub phase: Phase,
    pub current: Controller,
    pub awaiting: Awaiting,
    /// Indexed by `Controller::index`.
    pub fields: [FieldView; 2],
    pub cards: Vec<CardSnapshot>,
    pub timers: Vec<TimerView>,
}

impl Duel {
    pub fn view(&self, viewer: Controller) -> DuelView {
        let offered = match &self.awaiting {
            Awaiting::Discover { offered, .. } => offered.as_slice(),
            _ => &[],
        };
        let cards = self
            .cards
            .values()
            .filter(|card| match card.zone {
                Zone::Deck => false,
                Zone::Removed => offered.contains(&card.guid),
                _ => true,
            })
            .map(|card| redact(self.snapshot(card.guid), viewer))
            .collect();
        let timers = Controller::ALL
            .into_iter()
            .filter_map(|controller| {
                let deadline = self.deadlines[controller.index()]?;
                Some(TimerView {
                    controller,
                    begin: deadline.begin,
                    deadline: deadline.end,
                })
            })
            .collect();

        DuelView {
            viewer,
            round: self.round,
            phase: self.phase,
            current: self.current,
            awaiting: self.awaiting.clone(),
            fields: Controller::ALL.map(|controller| self.field_view(controller, viewer)),
            cards,
            timers,
        }
    }

    fn field_view(&self, controller: Controller, viewer: Controller) -> FieldView {
        let field = &self.fields[controller.index()];
        let seat = &self.seats[controller.index()];
        let dice = if controller == viewer {
            field.dice.slot_faces()
        } else {
            Vec::new()
        };

        FieldView {
            controller,
            deck_count: field.deck.len(),
            hand: field.hand.clone(),
            characters: field.characters.clone(),
            active: self.active(controller),
            combat_statuses: field.combat_statuses.clone(),
            summons: field.summons.clone(),
            supports: field.supports.clone(),
            dice,
            dice_count: field.dice.len(),
            passed: field.passed,
            card_back: seat.card_back,
            field_show: seat.field_show,
            reserve: seat.reserve.clone(),
            discover_refreshes: field.discover_refreshes,
        }
    }

    /// The same pack as `viewer` may see it: the opponent's hidden cards and dice faces go.
    pub fn render(&self, pack: &Pack, viewer: Controller) -> Pack {
        let msgs = pack
            .msgs
            .iter()
            .cloned()
            .map(|msg| render_msg(msg, viewer))
            .collect();

        Pack {
            action: pack.action,
            controller: pack.controller,
            msgs,
        }
    }
}

fn render_msg(msg: Msg, viewer: Controller) -> Msg {
    match msg {
        Msg::NewCard { card } => Msg::NewCard {
            card: redact(card, viewer),
        },
        Msg::CardUpdate { card } => Msg::CardUpdate {
            card: redact(card, viewer),
        },
        Msg::CardHenshin { card, skills } => {
            let card = redact(card, viewer);
            let skills = if card.show { skills } else { Vec::new() };

            Msg::CardHenshin { card, skills }
        }
        Msg::DiceRoll {
            controller, count, ..
        } if controller != viewer => Msg::DiceRoll {
            controller,
            faces: Vec::new(),
            count,
        },
        Msg::DiceReroll { controller, .. } if controller != viewer => Msg::DiceReroll {
            controller,
            selected: Vec::new(),
            faces: Vec::new(),
        },
        Msg::AddDice {
            controller,
            before,
            after,
            reason,
        } if controller != viewer => Msg::DiceCount {
            controller,
            before: before.len(),
            after: after.len(),
            reason,
        },
        Msg::CostRevise { controller, .. } if controller != viewer => Msg::CostRevise {
            controller,
            revise: None,
        },
        Msg::DiscoverRefresh {
            controller, count, ..
        } if controller != viewer => Msg::DiscoverRefresh {
            controller,
            offered: Vec::new(),
            count,
        },
        other => other,
    }
}

/// The opponent's unrevealed card in hand, deck or outside every zone shows as a back.
fn redact(card: CardSnapshot, viewer: Controller) -> CardSnapshot {
    let hidden = card.controller != viewer
        && !card.revealed
        && matches!(card.zone, Zone::Hand | Zone::Deck | Zone::Removed);
    if !hidden {
        return card;
    }

    CardSnapshot {
        id: CardId(0),
        face: 0,
        tokens: Vec::new(),
        show: false,
        ..card
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::GcgCardType;

    use super::*;
    use crate::catalog::CardCatalog;
    use crate::dice::{Dice, Element};
    use crate::ids::SkillId;
    use crate::ops::Operation;
    use crate::output::{ActionKind, Reason};
    use crate::testing::{T0, TestCatalog, give_omni, in_main, setup, started, with_card};

    #[test]
    fn opponent_hand_cards_render_with_id_zero() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = Duel::new(&catalog, setup(), 1).unwrap();
        let packs = duel.start(&catalog, crate::testing::T0);
        let draw_b = packs
            .iter()
            .find(|pack| pack.action == ActionKind::Draw && pack.controller == Some(Controller::B))
            .unwrap();

        let seen_by_a = duel.render(draw_b, Controller::A);
        let seen_by_b = duel.render(draw_b, Controller::B);

        let cards = |pack: &Pack| -> Vec<CardSnapshot> {
            pack.msgs
                .iter()
                .filter_map(|msg| match msg {
                    Msg::NewCard { card } => Some(card.clone()),
                    _ => None,
                })
                .collect()
        };
        assert_eq!(cards(&seen_by_a).len(), 5);
        assert!(
            cards(&seen_by_a)
                .iter()
                .all(|card| card.id == CardId(0) && !card.show)
        );
        assert!(
            cards(&seen_by_b)
                .iter()
                .all(|card| card.id != CardId(0) && card.show)
        );
        let view = duel.view(Controller::A);
        let hidden = view
            .cards
            .iter()
            .filter(|card| card.id == CardId(0))
            .count();
        assert_eq!(hidden, 5);
        assert_eq!(view.fields[1].hand.len(), 5);
    }

    #[test]
    fn a_henshin_in_the_opponents_hand_renders_as_a_card_back() {
        let catalog = CardCatalog::for_tests().build();
        let duel = in_main(&catalog, [0, 0]);
        let card = CardSnapshot {
            guid: duel.field(Controller::B).hand[0],
            id: TestCatalog::SUPPORT,
            controller: Controller::B,
            zone: Zone::Hand,
            face: 0,
            tokens: Vec::new(),
            show: true,
            revealed: false,
        };
        let skills = vec![SkillId(1)];
        let henshin = Pack {
            action: ActionKind::PlayCard,
            controller: Some(Controller::B),
            msgs: vec![Msg::CardHenshin {
                card: card.clone(),
                skills: skills.clone(),
            }],
        };

        let seen_by_a = duel.render(&henshin, Controller::A);

        let hidden = CardSnapshot {
            id: CardId(0),
            show: false,
            ..card
        };
        let back = Msg::CardHenshin {
            card: hidden,
            skills: Vec::new(),
        };
        assert_eq!(seen_by_a.msgs, [back]);
        assert_eq!(duel.render(&henshin, Controller::B), henshin);
    }

    /// A's two-card `Discover` event played and waiting on the pick, with the packs so far.
    fn pending_discover() -> (CardCatalog, Duel, Vec<Pack>, Vec<CardGuid>) {
        let (event, offers) = (900_020, [900_021, 900_022]);
        let body = r#""on_use": [{"type": "Discover", "cards": [900021, 900022],
            "offer": 2, "place": {"type": "Hand"}}]"#;
        let catalog = offers
            .into_iter()
            .fold(CardCatalog::for_tests(), |catalog, offer| {
                catalog.card(offer, GcgCardType::Event, &[], &[])
            });
        let catalog = with_card(catalog, event, GcgCardType::Event, body).build();

        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 1);
        let card = duel.add_card(CardId(event), Controller::A, Zone::Hand);
        duel.fields[0].hand.push(card);
        let play = Operation::PlayCard {
            card,
            dice: vec![0],
            targets: Vec::new(),
            replace: None,
        };
        let packs = duel.apply(&catalog, Controller::A, play, T0).unwrap();

        let Awaiting::Discover { offered, .. } = duel.awaiting().clone() else {
            panic!("no discover wait: {:?}", duel.awaiting());
        };

        (catalog, duel, packs, offered)
    }

    #[test]
    fn a_discover_offer_and_its_pick_show_only_to_the_picker() {
        let (catalog, mut duel, mut packs, offered) = pending_discover();
        let pick = Operation::Discover { card: offered[0] };
        packs.extend(duel.apply(&catalog, Controller::A, pick, T0).unwrap());

        let new_cards = |viewer| -> Vec<CardSnapshot> {
            packs
                .iter()
                .flat_map(|pack| duel.render(pack, viewer).msgs)
                .filter_map(|msg| match msg {
                    Msg::NewCard { card } => Some(card),
                    _ => None,
                })
                .collect()
        };
        let seen_by_b = new_cards(Controller::B);
        let seen_by_a = new_cards(Controller::A);

        assert_eq!(seen_by_b.len(), 2);
        assert!(
            seen_by_b
                .iter()
                .all(|card| card.id == CardId(0) && !card.show)
        );
        assert_eq!(seen_by_a.len(), 2);
        assert!(
            seen_by_a
                .iter()
                .all(|card| card.id != CardId(0) && card.show)
        );
    }

    #[test]
    fn a_refreshed_offer_shows_its_cards_to_the_picker_and_only_the_count_to_the_opponent() {
        let (_, duel, _, offered) = pending_discover();
        let refreshed = Pack {
            action: ActionKind::Trigger,
            controller: Some(Controller::A),
            msgs: vec![Msg::DiscoverRefresh {
                controller: Controller::A,
                offered: offered.clone(),
                count: 2,
            }],
        };

        let seen_by_b = duel.render(&refreshed, Controller::B).msgs;
        let seen_by_a = duel.render(&refreshed, Controller::A).msgs;

        let count_only = Msg::DiscoverRefresh {
            controller: Controller::A,
            offered: Vec::new(),
            count: 2,
        };
        assert_eq!(seen_by_b, [count_only]);
        assert_eq!(seen_by_a, refreshed.msgs);
    }

    #[test]
    fn a_pending_discover_offer_is_in_the_view_and_hidden_from_the_opponent() {
        let (_, duel, _, offered) = pending_discover();

        let removed = |view: &DuelView| -> Vec<CardSnapshot> {
            view.cards
                .iter()
                .filter(|card| card.zone == Zone::Removed)
                .cloned()
                .collect()
        };
        let picker = removed(&duel.view(Controller::A));
        let opponent = removed(&duel.view(Controller::B));

        let guids = |cards: &[CardSnapshot]| cards.iter().map(|card| card.guid).collect::<Vec<_>>();
        assert_eq!(guids(&picker), offered);
        assert_eq!(guids(&opponent), offered);
        assert!(picker.iter().all(|card| card.id != CardId(0) && card.show));
        assert!(
            opponent
                .iter()
                .all(|card| card.id == CardId(0) && !card.show)
        );
    }

    #[test]
    fn opponent_dice_render_as_a_count() {
        let catalog = CardCatalog::for_tests().build();
        let duel = in_main(&catalog, [0, 0]);
        let roll = Pack {
            action: ActionKind::Roll,
            controller: Some(Controller::B),
            msgs: vec![Msg::DiceRoll {
                controller: Controller::B,
                faces: duel.field(Controller::B).dice.faces().to_vec(),
                count: 8,
            }],
        };

        let seen_by_a = duel.render(&roll, Controller::A);
        let view = duel.view(Controller::A);

        assert_eq!(
            seen_by_a.msgs,
            [Msg::DiceRoll {
                controller: Controller::B,
                faces: Vec::new(),
                count: 8
            }]
        );
        assert_eq!(duel.render(&roll, Controller::B), roll);
        assert!(view.fields[1].dice.is_empty());
        assert_eq!(view.fields[1].dice_count, 8);
        assert_eq!(view.fields[0].dice.len(), 8);
    }

    #[test]
    fn the_opponent_sees_how_many_dice_came_but_not_their_slots_or_faces() {
        let catalog = CardCatalog::for_tests().build();
        let duel = in_main(&catalog, [0, 0]);
        let pyro = DieFace::Of(Element::Pyro);
        let gain = Msg::AddDice {
            controller: Controller::B,
            before: vec![(0, DieFace::Omni)],
            after: vec![(0, DieFace::Omni), (1, pyro), (2, pyro)],
            reason: Reason::Effect,
        };
        let pack = Pack {
            action: ActionKind::Trigger,
            controller: Some(Controller::B),
            msgs: vec![gain],
        };

        let seen_by_a = duel.render(&pack, Controller::A);

        assert_eq!(
            seen_by_a.msgs,
            [Msg::DiceCount {
                controller: Controller::B,
                before: 1,
                after: 3,
                reason: Reason::Effect,
            }]
        );
        assert_eq!(duel.render(&pack, Controller::B), pack);
    }

    #[test]
    fn a_played_card_shows_its_id_to_the_opponent() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let support = duel.add_card(TestCatalog::SUPPORT, Controller::A, Zone::Hand);
        duel.fields[0].hand.push(support);
        let event = duel.field(Controller::A).hand[0];

        let mut packs = Vec::new();
        for card in [support, event] {
            let play = Operation::PlayCard {
                card,
                dice: vec![0],
                targets: Vec::new(),
                replace: None,
            };
            packs.extend(duel.apply(&catalog, Controller::A, play, T0).unwrap());
        }

        let seen: Vec<Msg> = packs
            .iter()
            .flat_map(|pack| duel.render(pack, Controller::B).msgs)
            .collect();
        let update = |guid: CardGuid| {
            seen.iter().position(
                |msg| matches!(msg, Msg::CardUpdate { card } if card.guid == guid && card.show),
            )
        };
        let leaves = |guid: CardGuid| {
            seen.iter().position(|msg| match msg {
                Msg::RemoveCards { cards, .. } | Msg::MoveCard { cards, .. } => {
                    cards.contains(&guid)
                }
                _ => false,
            })
        };
        let shown = |guid: CardGuid| match &seen[update(guid).unwrap()] {
            Msg::CardUpdate { card } => card.clone(),
            _ => unreachable!(),
        };
        for guid in [support, event] {
            assert!(update(guid) < leaves(guid), "{guid:?}: {seen:?}");
            assert_eq!(shown(guid).zone, Zone::Hand);
        }
        assert_eq!(shown(support).id, TestCatalog::SUPPORT);
        assert_eq!(shown(event).id, duel.cards[&event].id);
    }

    #[test]
    fn a_card_burned_past_the_hand_limit_shows_only_to_its_owner() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        for _ in 0..4 {
            let guid = duel.add_card(TestCatalog::EVENT, Controller::A, Zone::Hand);
            duel.fields[0].hand.push(guid);
        }
        duel.apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();

        let packs = duel
            .apply(&catalog, Controller::B, Operation::Pass, T0)
            .unwrap();

        let draw = packs
            .iter()
            .find(|pack| pack.action == ActionKind::Draw && pack.controller == Some(Controller::A))
            .unwrap();
        let (moved, burned) = draw
            .msgs
            .iter()
            .enumerate()
            .find_map(|(index, msg)| match msg {
                Msg::MoveCard { failed, .. } if failed.len() == 1 => Some((index, failed[0])),
                _ => None,
            })
            .unwrap();
        let reveal = |viewer| {
            duel.render(draw, viewer)
                .msgs
                .into_iter()
                .enumerate()
                .find_map(|(index, msg)| match msg {
                    Msg::NewCard { card } if card.guid == burned => Some((index, card)),
                    _ => None,
                })
                .unwrap()
        };
        let (index, own) = reveal(Controller::A);
        assert!(index < moved);
        assert_eq!(own.id, duel.cards[&burned].id);
        assert!(own.show);
        let (_, other) = reveal(Controller::B);
        assert_eq!(other.id, CardId(0));
        assert!(!other.show);
    }

    #[test]
    fn the_opponent_sees_neither_tuned_faces_nor_rerolled_indices() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = started(&catalog, setup(), 1);
        for controller in Controller::ALL {
            let op = Operation::Redraw { cards: Vec::new() };
            duel.apply(&catalog, controller, op, T0).unwrap();
        }
        for controller in Controller::ALL {
            let character = duel.field(controller).characters[0];
            let op = Operation::SelectOnStage {
                character,
                dice: Vec::new(),
            };
            duel.apply(&catalog, controller, op, T0).unwrap();
        }
        let reroll = Operation::Reroll { dice: vec![0, 1] };
        let rerolled = duel.apply(&catalog, Controller::A, reroll, T0).unwrap();
        duel.apply(
            &catalog,
            Controller::B,
            Operation::Reroll { dice: Vec::new() },
            T0,
        )
        .unwrap();
        duel.fields[0].dice = Dice::new(vec![DieFace::Of(Element::Geo); 3]);
        let card = duel.field(Controller::A).hand[0];
        let tuned = duel
            .apply(
                &catalog,
                Controller::A,
                Operation::Tune { card, die: 1 },
                T0,
            )
            .unwrap();

        let seen_by = |packs: &[Pack], viewer| -> Vec<Msg> {
            packs
                .iter()
                .flat_map(|pack| duel.render(pack, viewer).msgs)
                .filter(|msg| {
                    matches!(
                        msg,
                        Msg::AddDice { .. } | Msg::DiceCount { .. } | Msg::DiceReroll { .. }
                    )
                })
                .collect()
        };
        let opponent = [
            seen_by(&rerolled, Controller::B),
            seen_by(&tuned, Controller::B),
        ];
        assert!(matches!(
            &opponent[0][..],
            [Msg::DiceReroll { selected, faces, .. }] if selected.is_empty() && faces.is_empty()
        ));
        assert!(matches!(
            &opponent[1][..],
            [Msg::DiceCount {
                controller: Controller::A,
                before: 3,
                after: 3,
                ..
            }]
        ));
        let own = seen_by(&tuned, Controller::A);
        let shown = |msg: &Msg| matches!(msg, Msg::AddDice { before, .. } if before.len() == 3);
        assert!(own.len() == 1 && shown(&own[0]));
    }

    #[test]
    fn the_view_places_every_visible_card_and_no_deck_card() {
        let catalog = CardCatalog::for_tests().build();
        let duel = started(&catalog, setup(), 2);

        let view = duel.view(Controller::B);

        assert_eq!(view.cards.len(), 6 + 10);
        assert_eq!(view.fields[0].deck_count, 25);
        assert!(view.cards.iter().all(|card| card.zone != Zone::Deck));
        let character = &view.cards[0];
        assert_eq!(character.zone, Zone::Character);
        assert!(character.tokens.contains(&(crate::ids::TokenKey::HP, 10)));
    }

    #[test]
    fn a_side_sees_only_its_own_costs() {
        let catalog = CardCatalog::for_tests().build();
        let duel = in_main(&catalog, [0, 0]);
        let revise = Msg::CostRevise {
            controller: Controller::B,
            revise: Some(crate::CostRevise::default()),
        };
        let pack = Pack {
            action: ActionKind::NotifyCost,
            controller: None,
            msgs: vec![revise.clone()],
        };

        let seen_by_a = duel.render(&pack, Controller::A);
        let seen_by_b = duel.render(&pack, Controller::B);

        let hidden = Msg::CostRevise {
            controller: Controller::B,
            revise: None,
        };
        assert_eq!(seen_by_a.msgs, [hidden]);
        assert_eq!(seen_by_b.msgs, [revise]);
    }
}
