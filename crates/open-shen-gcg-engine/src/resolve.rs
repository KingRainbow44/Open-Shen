use std::collections::VecDeque;

use tracing::{debug, error};

use crate::catalog::{CardCatalog, SkillRun};
use crate::damage::Damage;
use crate::ids::{CardGuid, CardId, Controller, SkillId, TokenKey};
use crate::modifier::{Spend, Used};
use crate::output::{Msg, Reason};
use crate::script::{Effect, TriggerPoint};
use crate::setup::ReserveCard;
use crate::state::{Duel, EndReason, Life, Zone};
use crate::trigger::{Event, ScriptCtx};

/// More actions than this in one resolve is a trigger loop in content; the duel ends.
pub(crate) const ACTION_CAP: usize = 4096;

/// How a skill came to run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SkillUse {
    /// A character's own skill: framed by `UseSkill` and `UseSkillEnd`, with its energy gain.
    Active,
    /// A card's skill or a reaction's: only its effects.
    Effect,
    /// A prepared skill: framed and counted as `Active`, but raising no skill triggers.
    Prepared,
    /// A Technique of a card attached to the character, framed as `Prepared`.
    Technique,
}

/// One step of a resolve, the shape of official `GCGActionMgr::tryLoop`'s queue entries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    UseSkill {
        source: CardGuid,
        skill: SkillId,
        from_seq: u32,
        use_kind: SkillUse,
        /// The character a reaction skill reacted on, its scripts' `EventCharacter`.
        reacted: Option<CardGuid>,
        /// A played card's chosen targets, its scripts' `Selected`.
        targets: Vec<CardGuid>,
    },
    Damage(Damage),
    /// A character skill's energy gain and `UseSkillEnd`, after everything it set off.
    SkillEnd {
        source: CardGuid,
        skill: SkillId,
    },
    /// Queued just before the reaction skill (official `GCGSkill::doElementReaction`).
    ReactionBegin {
        card: CardGuid,
        skill: SkillId,
    },
    ReactionEnd {
        skill: SkillId,
    },
    Effect {
        ctx: ScriptCtx,
        effect: Effect,
    },
    /// One trigger collected when its event was raised; its condition is read as it runs.
    Trigger {
        card: CardGuid,
        skill: SkillId,
        index: usize,
        event: Event,
    },
    /// Collects the event's triggers as it runs, so they see the board as it is then.
    Fire(Event),
    Consume {
        card: CardGuid,
        count: u8,
    },
    /// A modifier that acted gives up a usage (or its `spend` token) and a per-round use.
    Spend(Used),
    /// A free-played card joins the played count once what it set off resolved, as a play does.
    CountPlayed {
        who: Controller,
        card: CardId,
    },
}

/// `Action::UseSkill`'s fields past the source and skill.
struct SkillRunning {
    from_seq: u32,
    use_kind: SkillUse,
    reacted: Option<CardGuid>,
    targets: Vec<CardGuid>,
}

impl Duel {
    /// Runs `actions` with what each sets off going first, then defeats and their triggers.
    pub(crate) fn resolve(&mut self, catalog: &CardCatalog, actions: Vec<Action>) {
        let mut queue: VecDeque<Action> = actions.into();
        let mut count = 0;
        while self.outcome.is_none() {
            let Some(action) = queue.pop_front() else {
                let fired = self.defeat_fresh(catalog, true);
                if fired.is_empty() {
                    break;
                }
                queue.extend(fired);
                continue;
            };
            count += 1;
            if count > ACTION_CAP {
                error!("resolve passed {ACTION_CAP} actions at {action:?}; ending the duel");
                self.finish(None, EndReason::Effect);
                return;
            }
            let triggered = self.run(catalog, action);
            if self.finish_if_beaten(catalog) {
                return;
            }
            for action in triggered.into_iter().rev() {
                queue.push_front(action);
            }
        }

        if self.outcome.is_none() {
            self.settle_defeats();
        }
    }

    fn run(&mut self, catalog: &CardCatalog, action: Action) -> Vec<Action> {
        match action {
            Action::UseSkill {
                source,
                skill,
                from_seq,
                use_kind,
                reacted,
                targets,
            } => {
                let run = SkillRunning {
                    from_seq,
                    use_kind,
                    reacted,
                    targets,
                };
                self.use_skill(catalog, source, skill, run)
            }
            Action::Damage(damage) => self.deal(catalog, damage),
            Action::SkillEnd { source, skill } => {
                self.end_skill(catalog, source, skill);
                Vec::new()
            }
            Action::ReactionBegin { card, skill } => {
                self.emit(Msg::ReactionBegin { card, skill });
                Vec::new()
            }
            Action::ReactionEnd { skill } => {
                self.emit(Msg::ReactionEnd { skill });
                Vec::new()
            }
            Action::Effect { ctx, effect } => self.run_effect(catalog, &ctx, &effect),
            Action::Trigger {
                card,
                skill,
                index,
                event,
            } => self.run_trigger(catalog, card, skill, index, event),
            Action::Fire(event) => self.collect(catalog, &event),
            Action::Consume { card, count } => self.consume(catalog, card, count),
            Action::Spend(used) => self.spend_use(catalog, used),
            Action::CountPlayed { who, card } => {
                *self.fields[who.index()].played.entry(card).or_default() += 1;
                Vec::new()
            }
        }
    }

    fn spend_use(&mut self, catalog: &CardCatalog, used: Used) -> Vec<Action> {
        if !self.in_play(used.card) {
            return Vec::new();
        }
        self.mark_round_use(catalog, used.card, used.skill);

        let (token, amount) = match used.spend {
            Spend::Usage(count) => return self.consume(catalog, used.card, count),
            Spend::Nothing => return Vec::new(),
            Spend::Token(token, amount) => (token, amount),
        };
        let held = self.cards[&used.card]
            .tokens
            .get(&token)
            .copied()
            .unwrap_or(0);
        self.set_token(
            catalog,
            used.card,
            token,
            (held - amount).max(0),
            Reason::Effect,
        )
    }

    fn use_skill(
        &mut self,
        catalog: &CardCatalog,
        source: CardGuid,
        skill: SkillId,
        run: SkillRunning,
    ) -> Vec<Action> {
        let SkillRunning {
            from_seq,
            use_kind,
            reacted,
            targets,
        } = run;
        if use_kind == SkillUse::Active {
            self.use_intended(source, skill);
        }
        if use_kind != SkillUse::Effect {
            self.emit(Msg::UseSkill {
                card: source,
                skill,
            });
            let owner = self.owner(source).index();
            let uses = &mut self.fields[owner].round_vars.skill_uses;
            *uses.entry((source, skill)).or_default() += 1;
            *self.match_skill_uses.entry((source, skill)).or_default() += 1;
            self.skill_hits.clear();
            self.skill_damage = 0;
            self.skill_side = Some(self.owner(source));
            self.skill_reactions.clear();
        }

        let owner = self.owner(source);
        let created_before = self.next_guid;
        let skill_event = |point| Event {
            character: Some(source),
            skill: Some(skill),
            ..Event::at(point, owner)
        };
        let mut actions = Vec::new();
        if use_kind == SkillUse::Active {
            actions.extend(self.collect(catalog, &skill_event(TriggerPoint::BeforeSkill)));
        }
        match catalog.skill(skill).map(|def| def.run) {
            Some(SkillRun::Generic(generic)) => {
                let target = self.active(self.owner(source).other());
                if let Some(target) = target {
                    actions.push(Action::Damage(Damage {
                        source,
                        target,
                        element: generic.element,
                        amount: generic.amount,
                        skill,
                        from_seq,
                    }));
                }
            }
            Some(SkillRun::Attack(attack)) => {
                actions.extend(self.attack_hits(catalog, source, skill, from_seq, attack));
            }
            Some(SkillRun::Script) => {
                let script = catalog
                    .script(skill)
                    .expect("a script skill has its script");
                let event = reacted.map(|character| Event {
                    character: Some(character),
                    skill: Some(skill),
                    ..Event::at(TriggerPoint::Reaction, owner)
                });
                let ctx = ScriptCtx {
                    event,
                    from_seq,
                    targets,
                    ..ScriptCtx::new(source, skill)
                };
                actions.extend(script.on_use.iter().map(|effect| Action::Effect {
                    ctx: ctx.clone(),
                    effect: effect.clone(),
                }));
            }
            Some(SkillRun::Unwritten) | None => debug!("skill {skill:?} has no runnable effect"),
        }
        if use_kind == SkillUse::Active {
            actions.push(Action::Fire(Event {
                created_before: Some(created_before),
                ..skill_event(TriggerPoint::AfterSkill)
            }));
        }
        if use_kind == SkillUse::Technique {
            actions.push(Action::Fire(Event {
                character: self.own_character(source),
                card: Some(source),
                ..skill_event(TriggerPoint::AfterTechnique)
            }));
        }
        if use_kind != SkillUse::Effect {
            actions.push(Action::SkillEnd { source, skill });
        }

        actions
    }

    fn end_skill(&mut self, catalog: &CardCatalog, source: CardGuid, skill: SkillId) {
        let owner = self.owner(source).index();
        self.fields[owner].round_vars.switched_in.remove(&source);

        let recharge = match self.energy_blocked(catalog, source, skill) {
            true => 0,
            false => catalog.skill(skill).map_or(0, |def| def.energy_recharge),
        };
        if let Some(character) = self.character_mut(source)
            && character.life == Life::Alive
            && recharge > 0
        {
            let before = character.energy;
            character.energy = (before + recharge).min(character.max_energy);
            let after = character.energy;
            if after != before {
                self.emit_token(source, TokenKey::ENERGY, before, after, Reason::Attack);
            }
        }

        self.emit(Msg::UseSkillEnd {
            card: source,
            skill,
        });
    }

    /// Processes fresh defeats, then the hit sides' reserves if `reserve`; their triggers.
    fn defeat_fresh(&mut self, catalog: &CardCatalog, reserve: bool) -> Vec<Action> {
        let mut fired = Vec::new();
        let mut sides = Vec::new();
        for guid in std::mem::take(&mut self.fresh_defeats) {
            if self.life(guid) != Some(Life::Defeated) {
                continue;
            }
            fired.extend(self.defeat(catalog, guid));
            let owner = self.owner(guid);
            let event = Event {
                character: Some(guid),
                ..Event::at(TriggerPoint::CharacterDefeated, owner)
            };
            fired.extend(self.collect(catalog, &event));
            if !sides.contains(&owner) {
                sides.push(owner);
            }
        }

        if reserve && !self.preview {
            for side in sides {
                fired.extend(self.enter_reserve(catalog, side));
            }
        }

        fired
    }

    /// Official `onCardDie`: a side with no living character ends the duel, dropping the queue.
    fn finish_if_beaten(&mut self, catalog: &CardCatalog) -> bool {
        if self.fresh_defeats.is_empty() {
            return false;
        }
        let beaten: Vec<Controller> = Controller::ALL
            .into_iter()
            .filter(|controller| self.all_defeated(*controller) && !self.has_reserve(*controller))
            .collect();
        let winner = match beaten.as_slice() {
            [] => return false,
            [loser] => Some(loser.other()),
            _ => None,
        };

        // Official `toFinPhase` clears every queued action, the defeat's own triggers included.
        self.defeat_fresh(catalog, false);
        self.finish(winner, EndReason::Defeated);

        true
    }

    /// Whose active character must be replaced.
    fn settle_defeats(&mut self) {
        for controller in [self.current.other(), self.current] {
            let fallen = self
                .active(controller)
                .is_some_and(|active| self.life(active) == Some(Life::Defeated));
            if fallen && !self.die_queue.contains(&controller) {
                self.die_queue.push(controller);
            }
        }
    }

    /// Strips the character; its attachments' `LeavePlay` triggers come back (`onDelCard`).
    fn defeat(&mut self, catalog: &CardCatalog, guid: CardGuid) -> Vec<Action> {
        let owner = self.owner(guid);
        self.emit(Msg::CharDie {
            controller: owner,
            card: guid,
        });
        self.drop_intentions(guid);
        self.stats[owner.index()].defeated_characters += 1;
        let id = self.cards[&guid].id;
        self.stats[owner.index()].defeated_cards.push(id);
        self.fields[owner.index()].round_vars.defeats += 1;

        let character = self
            .character_mut(guid)
            .expect("only characters are defeated");
        character.energy = 0;
        character.aura.clear();
        let attachments = std::mem::take(&mut character.attachments);
        if attachments.is_empty() {
            return Vec::new();
        }
        let mut left = Vec::new();
        for card in &attachments {
            let event = Event {
                card: Some(*card),
                ..Event::at(TriggerPoint::LeavePlay, owner)
            };
            left.extend(self.collect(catalog, &event));
            left.push(Action::Fire(Event {
                point: TriggerPoint::CardLeavePlay,
                ..event
            }));
            let state = self.cards.get_mut(card).expect("attachments exist");
            state.zone = Zone::Removed;
            state.attached_to = None;
        }
        self.emit(Msg::ModifyRemove {
            controller: owner,
            owner: guid,
            cards: attachments,
            reason: Reason::CharacterDie,
        });

        left
    }

    fn has_reserve(&self, controller: Controller) -> bool {
        let seat = &self.seats[controller.index()];

        seat.reserve.len() > seat.reserve_taken
    }

    /// Official `processWaitingCharacter`: front entries join while the side's living count allows.
    fn enter_reserve(&mut self, catalog: &CardCatalog, owner: Controller) -> Vec<Action> {
        let mut actions = Vec::new();
        while let Some(next) = self.ready_reserve(owner) {
            self.seats[owner.index()].reserve_taken += 1;
            let guid = self.join_character(catalog, owner, next.id);
            self.place_mode_statuses(guid);
            actions.push(Action::Fire(Event {
                character: Some(guid),
                ..Event::at(TriggerPoint::AddCharacter, owner)
            }));
        }
        if actions.is_empty() {
            return actions;
        }

        let taken = self.seats[owner.index()].reserve_taken;
        let cur_index = u32::try_from(taken).expect("a reserve index fits u32");
        self.emit(Msg::WaitingListChange {
            controller: owner,
            cur_index,
        });

        actions
    }

    /// The front reserve entry, once its side has `cond_count` or fewer living characters.
    fn ready_reserve(&self, owner: Controller) -> Option<ReserveCard> {
        let seat = &self.seats[owner.index()];
        let next = *seat.reserve.get(seat.reserve_taken)?;
        let living = self.fields[owner.index()]
            .characters
            .iter()
            .filter(|character| self.life(**character) == Some(Life::Alive))
            .count();
        let allowed = usize::try_from(next.cond_count).expect("a u32 fits usize");

        (living <= allowed).then_some(next)
    }

    /// Official `addNewCharacter`: just before the active character, or last if it is first.
    fn join_character(&mut self, catalog: &CardCatalog, owner: Controller, id: CardId) -> CardGuid {
        let def = catalog
            .character(id)
            .expect("reserve cards checked by check_seat");
        let guid = self.add_character(def, owner, def.hp);

        let field = &mut self.fields[owner.index()];
        let slot = match field.active {
            Some(active) if active > 0 => {
                field.active = Some(active + 1);
                active
            }
            _ => field.characters.len(),
        };
        field.characters.insert(slot, guid);

        let card = self.snapshot(guid);
        self.emit(Msg::NewCard { card });
        self.emit(Msg::AddCards {
            controller: owner,
            zone: Zone::Character,
            cards: vec![guid],
            reason: Reason::Default,
            pos: u32::try_from(slot).expect("a character slot fits u32"),
        });

        guid
    }

    fn all_defeated(&self, controller: Controller) -> bool {
        self.fields[controller.index()]
            .characters
            .iter()
            .all(|guid| self.life(*guid) == Some(Life::Defeated))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use open_shen_resources::GcgCardType;

    use super::*;
    use crate::catalog::SkillTag;
    use crate::damage::DamageElement;
    use crate::dice::Element;
    use crate::error::OpError;
    use crate::ops::Operation;
    use crate::phase::{Awaiting, Phase};
    use crate::script::{Place, Side, Target};
    use crate::setup::{DuelMode, DuelSetup, ReserveCard};
    use crate::testing::{
        T0, create, give_omni, in_main, msgs, set_hp, setup, started, to_main, with_card,
    };

    const HITTING: u32 = 900_001;
    const GUARD: u32 = 900_002;

    fn normal_attack() -> Operation {
        Operation::Attack {
            skill: SkillId(11011),
            dice: vec![0, 1, 2],
        }
    }

    #[test]
    fn a_defeated_active_character_forces_a_die_select_before_anything_else() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let victim = duel.active(Controller::B).unwrap();
        set_hp(&mut duel, victim, 1);

        let packs = duel
            .apply(&catalog, Controller::A, normal_attack(), T0)
            .unwrap();

        assert!(msgs(&packs).contains(&&Msg::CharDie {
            controller: Controller::B,
            card: victim
        }));
        assert_eq!(duel.phase(), Phase::Die);
        assert_eq!(
            duel.awaiting(),
            &Awaiting::DieSelect {
                who: BTreeSet::from([Controller::B])
            }
        );
        assert_eq!(
            duel.apply(&catalog, Controller::B, Operation::Pass, T0),
            Err(OpError::WrongPhase(Phase::Die))
        );
        assert_eq!(
            duel.apply(&catalog, Controller::A, Operation::Pass, T0),
            Err(OpError::NotYourTurn)
        );
        let pick = Operation::SelectOnStage {
            character: victim,
            dice: Vec::new(),
        };
        assert_eq!(
            duel.apply(&catalog, Controller::B, pick, T0),
            Err(OpError::Defeated)
        );
        let next = duel.field(Controller::B).characters[1];
        let pick = Operation::SelectOnStage {
            character: next,
            dice: Vec::new(),
        };
        duel.apply(&catalog, Controller::B, pick, T0).unwrap();
        assert_eq!(duel.active(Controller::B), Some(next));
        assert_eq!(duel.phase(), Phase::Main);
        assert_eq!(duel.awaiting(), &Awaiting::Action { who: Controller::B });
    }

    #[test]
    fn both_sides_choose_at_once_when_both_active_characters_fall() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let [a, b] = Controller::ALL.map(|side| duel.active(side).unwrap());
        set_hp(&mut duel, a, 1);
        set_hp(&mut duel, b, 1);
        let hit = |source, target| {
            Action::Damage(Damage {
                source,
                target,
                element: DamageElement::Physical,
                amount: 1,
                skill: SkillId(1),
                from_seq: 0,
            })
        };

        duel.resolve(&catalog, vec![hit(a, b), hit(b, a)]);
        duel.hand_turn(&catalog);

        let both: BTreeSet<Controller> = Controller::ALL.into_iter().collect();
        assert_eq!(duel.phase(), Phase::Die);
        assert_eq!(duel.awaiting(), &Awaiting::DieSelect { who: both });
        let die = msgs(&duel.take_log())
            .into_iter()
            .find_map(|msg| match msg {
                Msg::PhaseChange { after, allowed, .. } if *after == Phase::Die => {
                    Some(allowed.len())
                }
                _ => None,
            });
        assert_eq!(die, Some(2));
        let pick = |duel: &Duel, side: Controller| Operation::SelectOnStage {
            character: duel.field(side).characters[1],
            dice: Vec::new(),
        };
        duel.apply(&catalog, Controller::A, pick(&duel, Controller::A), T0)
            .unwrap();
        assert_eq!(
            duel.awaiting(),
            &Awaiting::DieSelect {
                who: BTreeSet::from([Controller::B])
            }
        );
        duel.apply(&catalog, Controller::B, pick(&duel, Controller::B), T0)
            .unwrap();
        assert_eq!(duel.phase(), Phase::Main);
        assert_eq!(duel.awaiting(), &Awaiting::Action { who: Controller::A });
    }

    #[test]
    fn a_defeated_characters_attachments_run_their_leave_play() {
        let catalog = with_card(
            CardCatalog::for_tests(),
            900_001,
            GcgCardType::State,
            r#""triggers": [{"point": "LeavePlay", "then": [{"type": "Damage",
                "element": "Piercing", "amount": 1, "target": "OpponentActive"}]}]"#,
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let [a, b] = Controller::ALL.map(|side| duel.active(side).unwrap());
        let on = Place::Status {
            on: Target::Character,
        };
        let status = create(&mut duel, &catalog, Controller::B, 900_001, on);
        set_hp(&mut duel, b, 1);

        duel.apply(&catalog, Controller::A, normal_attack(), T0)
            .unwrap();

        assert_eq!(duel.card(status).unwrap().zone, Zone::Removed);
        assert_eq!(duel.character(a).unwrap().hp, 9);
    }

    #[test]
    fn defeating_all_three_characters_ends_the_duel_with_a_winner() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let characters = duel.field(Controller::B).characters.clone();
        set_hp(&mut duel, characters[1], 0);
        set_hp(&mut duel, characters[2], 0);
        set_hp(&mut duel, characters[0], 2);

        let packs = duel
            .apply(&catalog, Controller::A, normal_attack(), T0)
            .unwrap();

        let outcome = duel.outcome().unwrap();
        assert_eq!(outcome.winner, Some(Controller::A));
        assert_eq!(outcome.reason, EndReason::Defeated);
        assert_eq!(
            packs.last().unwrap().msgs.last(),
            Some(&Msg::GameOver {
                winner: Some(Controller::A),
                reason: EndReason::Defeated
            })
        );
        assert_eq!(duel.awaiting(), &Awaiting::Nothing);
    }

    /// A's turn in round 1, B's first character active, with B's reserve `(id, cond_count)`s.
    fn against_a_reserve(catalog: &CardCatalog, setup: DuelSetup, reserve: &[(u32, u32)]) -> Duel {
        let mut setup = setup;
        setup.seats[1].reserve = reserve
            .iter()
            .map(|&(id, cond_count)| ReserveCard {
                id: CardId(id),
                cond_count,
            })
            .collect();
        let mut duel = started(catalog, setup, 1);
        to_main(catalog, &mut duel, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);

        duel
    }

    fn waiting_list_changes(msgs: &[&Msg]) -> Vec<u32> {
        msgs.iter()
            .filter_map(|msg| match msg {
                Msg::WaitingListChange { cur_index, .. } => Some(*cur_index),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_reserve_card_joins_as_a_new_character_after_the_lineup_of_a_first_slot_active() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = against_a_reserve(&catalog, setup(), &[(1701, 2), (1701, 2)]);
        let fallen = duel.field(Controller::B).characters[0];
        set_hp(&mut duel, fallen, 2);

        let packs = duel
            .apply(&catalog, Controller::A, normal_attack(), T0)
            .unwrap();

        let characters = &duel.field(Controller::B).characters;
        assert_eq!(characters.len(), 4);
        let joined = characters[3];
        let card = duel.card(joined).unwrap();
        let character = card.character.as_ref().unwrap();
        assert_eq!(card.id, CardId(1701));
        assert_eq!(
            (character.life, character.hp, character.energy),
            (Life::Alive, 10, 0)
        );
        assert_eq!(duel.card(fallen).unwrap().id, CardId(1101));
        assert_eq!(duel.life(fallen), Some(Life::Defeated));
        assert!(matches!(duel.awaiting(), Awaiting::DieSelect { .. }));
        let msgs = msgs(&packs);
        let died = msgs
            .iter()
            .position(|msg| matches!(msg, Msg::CharDie { .. }));
        let joined_at = msgs
            .iter()
            .position(|msg| matches!(msg, Msg::NewCard { card } if card.guid == joined));
        assert!(died.unwrap() < joined_at.unwrap(), "{msgs:?}");
        assert!(msgs.contains(&&Msg::AddCards {
            controller: Controller::B,
            zone: Zone::Character,
            cards: vec![joined],
            reason: Reason::Default,
            pos: 3,
        }));
        assert_eq!(waiting_list_changes(&msgs), [1]);
        assert_eq!(duel.stats[1].defeated_cards, [CardId(1101)]);
    }

    #[test]
    fn a_reserve_card_joins_just_before_a_later_slot_active() {
        let catalog = CardCatalog::for_tests().build();
        let mut setup = setup();
        setup.seats[1].reserve = vec![ReserveCard {
            id: CardId(1701),
            cond_count: 2,
        }];
        let mut duel = started(&catalog, setup, 1);
        to_main(&catalog, &mut duel, [0, 1]);
        let lineup = duel.field(Controller::B).characters.clone();
        set_hp(&mut duel, lineup[0], 0);
        duel.fresh_defeats.push(lineup[0]);

        duel.resolve(&catalog, Vec::new());

        let characters = &duel.field(Controller::B).characters;
        assert_eq!(characters.len(), 4);
        let joined = characters[1];
        assert_eq!(duel.card(joined).unwrap().id, CardId(1701));
        assert_eq!(
            [characters[0], characters[2], characters[3]],
            [lineup[0], lineup[1], lineup[2]]
        );
        assert_eq!(duel.active(Controller::B), Some(lineup[1]));
        let log = duel.take_log();
        assert!(msgs(&log).contains(&&Msg::AddCards {
            controller: Controller::B,
            zone: Zone::Character,
            cards: vec![joined],
            reason: Reason::Default,
            pos: 1,
        }));
    }

    #[test]
    fn climbing_cond_counts_bring_every_reserve_card_they_allow_at_once() {
        let catalog = CardCatalog::for_tests().build();
        let reserve = [(1701, 0), (1101, 1), (1201, 2), (1301, 0)];
        let mut duel = against_a_reserve(&catalog, setup(), &reserve);
        let lineup = duel.field(Controller::B).characters.clone();
        set_hp(&mut duel, lineup[1], 0);
        set_hp(&mut duel, lineup[2], 0);
        set_hp(&mut duel, lineup[0], 2);

        let packs = duel
            .apply(&catalog, Controller::A, normal_attack(), T0)
            .unwrap();

        assert!(duel.outcome().is_none());
        let joined: Vec<CardId> = duel.field(Controller::B).characters[3..]
            .iter()
            .map(|guid| duel.card(*guid).unwrap().id)
            .collect();
        assert_eq!(joined, [CardId(1701), CardId(1101), CardId(1201)]);
        assert_eq!(waiting_list_changes(&msgs(&packs)), [3]);
    }

    #[test]
    fn a_reserve_card_waits_while_more_of_its_side_live_than_its_cond_count() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = against_a_reserve(&catalog, setup(), &[(1701, 1)]);
        let fallen = duel.field(Controller::B).characters[0];
        set_hp(&mut duel, fallen, 2);

        duel.apply(&catalog, Controller::A, normal_attack(), T0)
            .unwrap();

        assert_eq!(duel.field(Controller::B).characters.len(), 3);
        assert_eq!(duel.life(fallen), Some(Life::Defeated));
        assert!(matches!(duel.awaiting(), Awaiting::DieSelect { .. }));
    }

    #[test]
    fn an_entering_reserve_card_runs_its_add_character_triggers() {
        let body = r#"{"name": "Test_Passive", "triggers": [{"point": "AddCharacter",
            "then": [{"type": "ChangeCardVar", "token": 100, "op": "Add", "value": 1}]}]}"#;
        let catalog = CardCatalog::for_tests()
            .character(1701, 10, 2, Element::Dendro, &[17011, 17012, 17013, 17014])
            .skill(17014, "Test_Passive", SkillTag::Passive, &[], 0)
            .script("Test_Passive", body)
            .build();
        let mut duel = against_a_reserve(&catalog, setup(), &[(1701, 2)]);
        let fallen = duel.field(Controller::B).characters[0];
        set_hp(&mut duel, fallen, 2);

        duel.apply(&catalog, Controller::A, normal_attack(), T0)
            .unwrap();

        let joined = duel.field(Controller::B).characters[3];
        let tokens = &duel.card(joined).unwrap().tokens;
        assert_eq!(tokens.get(&TokenKey(100)), Some(&1));
    }

    #[test]
    fn an_entering_reserve_card_takes_the_mode_s_statuses_but_not_those_held_for_the_choice() {
        let catalog = with_card(CardCatalog::for_tests(), GUARD, GcgCardType::State, "");
        let catalog = with_card(catalog, HITTING, GcgCardType::State, "").build();
        let mut setup = setup();
        setup.mode = DuelMode {
            character_statuses: vec![CardId(GUARD)],
            ..DuelMode::default()
        };
        let mut duel = against_a_reserve(&catalog, setup, &[(1701, 2)]);
        let fallen = duel.active(Controller::B).unwrap();
        set_hp(&mut duel, fallen, 0);
        duel.fresh_defeats.push(fallen);

        let place = Place::Status {
            on: Target::ActiveOrChosen,
        };
        create(&mut duel, &catalog, Controller::B, HITTING, place);

        let joined = duel.field(Controller::B).characters[3];
        let held: Vec<CardId> = duel
            .character(joined)
            .unwrap()
            .attachments
            .iter()
            .map(|card| duel.card(*card).unwrap().id)
            .collect();
        assert_eq!(held, [CardId(GUARD)]);
        assert_eq!(duel.chosen_statuses.len(), 1);
    }

    #[test]
    fn the_last_character_falls_into_the_reserve_until_it_is_spent() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = against_a_reserve(&catalog, setup(), &[(1701, 2)]);
        let characters = duel.field(Controller::B).characters.clone();
        set_hp(&mut duel, characters[1], 0);
        set_hp(&mut duel, characters[2], 0);
        set_hp(&mut duel, characters[0], 2);

        duel.apply(&catalog, Controller::A, normal_attack(), T0)
            .unwrap();
        assert!(duel.outcome().is_none());
        let joined = duel.field(Controller::B).characters[3];
        let select = Operation::SelectOnStage {
            character: joined,
            dice: Vec::new(),
        };
        duel.apply(&catalog, Controller::B, select, T0).unwrap();
        duel.apply(&catalog, Controller::B, Operation::Pass, T0)
            .unwrap();
        set_hp(&mut duel, joined, 2);
        duel.apply(&catalog, Controller::A, normal_attack(), T0)
            .unwrap();

        let outcome = duel.outcome().unwrap();
        assert_eq!(outcome.winner, Some(Controller::A));
        assert_eq!(
            outcome.stats[1].defeated_cards,
            [CardId(1101), CardId(1701)]
        );
    }

    #[test]
    fn no_reserve_card_enters_once_the_other_side_has_lost() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = against_a_reserve(&catalog, setup(), &[(1701, 2)]);
        let [a, b] = Controller::ALL.map(|side| duel.active(side).unwrap());
        for character in duel.field(Controller::A).characters.clone() {
            set_hp(&mut duel, character, u32::from(character == a));
        }
        set_hp(&mut duel, b, 1);
        let hit = |source, target| {
            Action::Damage(Damage {
                source,
                target,
                element: DamageElement::Physical,
                amount: 1,
                skill: SkillId(1),
                from_seq: 0,
            })
        };

        duel.resolve(&catalog, vec![hit(a, b), hit(b, a)]);

        assert_eq!(duel.outcome().unwrap().winner, Some(Controller::B));
        assert_eq!(duel.field(Controller::B).characters.len(), 3);
        assert_eq!(duel.life(b), Some(Life::Defeated));
        let log = duel.take_log();
        assert!(waiting_list_changes(&msgs(&log)).is_empty());
    }

    #[test]
    fn the_first_lethal_end_phase_hit_wins_the_duel() {
        let hitting = r#""triggers": [{"point": "EndPhase", "then": [{"type": "Damage",
            "element": "Piercing", "amount": 1, "target": "OpponentActive"}]}]"#;
        let catalog = with_card(
            CardCatalog::for_tests(),
            HITTING,
            GcgCardType::Summon,
            hitting,
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let summon = Place::Summon { side: Side::Own };
        create(&mut duel, &catalog, Controller::A, HITTING, summon);
        let theirs = create(&mut duel, &catalog, Controller::B, HITTING, summon);
        give_omni(&mut duel, Controller::A, 8);
        let switch = Operation::SelectOnStage {
            character: duel.field(Controller::A).characters[1],
            dice: vec![0],
        };
        duel.apply(&catalog, Controller::A, switch, T0).unwrap();
        for side in Controller::ALL {
            let characters = duel.field(side).characters.clone();
            let active = duel.active(side).unwrap();
            for character in characters {
                set_hp(&mut duel, character, u32::from(character == active));
            }
        }

        let mut packs = duel
            .apply(&catalog, Controller::B, Operation::Pass, T0)
            .unwrap();
        packs.extend(
            duel.apply(&catalog, Controller::A, Operation::Pass, T0)
                .unwrap(),
        );

        let hits: Vec<CardGuid> = msgs(&packs)
            .into_iter()
            .filter_map(|msg| match msg {
                Msg::SkillResult { source, .. } => Some(*source),
                _ => None,
            })
            .collect();
        assert_eq!(hits, [theirs]);
        let outcome = duel.outcome().unwrap();
        assert_eq!(outcome.winner, Some(Controller::B));
        assert_eq!(outcome.reason, EndReason::Defeated);
    }

    #[test]
    fn a_would_be_defeated_trigger_on_the_last_character_lets_the_duel_go_on() {
        let guard = r#""triggers": [{"point": "WouldBeDefeated", "then": [
            {"type": "Heal", "amount": 2, "target": "Character"}]}]"#;
        let catalog = with_card(CardCatalog::for_tests(), GUARD, GcgCardType::State, guard).build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let foes = duel.field(Controller::B).characters.clone();
        let on = Place::Status { on: Target::Active };
        create(&mut duel, &catalog, Controller::B, GUARD, on);
        set_hp(&mut duel, foes[1], 0);
        set_hp(&mut duel, foes[2], 0);
        set_hp(&mut duel, foes[0], 2);

        duel.apply(&catalog, Controller::A, normal_attack(), T0)
            .unwrap();

        assert_eq!(duel.outcome(), None);
        let saved = duel.character(foes[0]).unwrap();
        assert_eq!((saved.life, saved.hp), (Life::Alive, 2));
    }

    #[test]
    fn an_effect_loop_past_the_action_cap_ends_the_duel_with_effect() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let hit = Action::Damage(Damage {
            source: duel.active(Controller::A).unwrap(),
            target: duel.active(Controller::B).unwrap(),
            element: DamageElement::Physical,
            amount: 0,
            skill: SkillId(1),
            from_seq: 0,
        });

        duel.resolve(&catalog, vec![hit; ACTION_CAP + 1]);

        let outcome = duel.outcome().unwrap();
        assert_eq!(outcome.winner, None);
        assert_eq!(outcome.reason, EndReason::Effect);
    }

    #[test]
    fn triggered_effects_resolve_before_the_rest_of_the_skill() {
        let catalog = CardCatalog::for_tests()
            .skill(101, "Effect_Damage_Physic_1", SkillTag::Passive, &[], 0)
            .build();
        let mut duel = in_main(&catalog, [2, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let target = duel.active(Controller::B).unwrap();
        let aura = &mut duel.character_mut(target).unwrap().aura;
        aura.apply(Element::Cryo, catalog.reactions(), &[101]);

        let attack = Operation::Attack {
            skill: SkillId(13011),
            dice: vec![0, 1, 2],
        };
        let physical = duel.apply(&catalog, Controller::A, attack, T0).unwrap();
        give_omni(&mut duel, Controller::B, 8);
        duel.apply(&catalog, Controller::B, Operation::Pass, T0)
            .unwrap();
        let elemental = Operation::Attack {
            skill: SkillId(13012),
            dice: vec![0, 1, 2],
        };
        let packs = duel.apply(&catalog, Controller::A, elemental, T0).unwrap();

        assert!(
            !msgs(&physical)
                .iter()
                .any(|msg| matches!(msg, Msg::ReactionBegin { .. }))
        );
        let all = msgs(&packs);
        let position = |wanted: &dyn Fn(&Msg) -> bool| {
            all.iter()
                .position(|msg| wanted(msg))
                .expect("every ordered message is sent")
        };
        let reaction_hit = position(
            &|msg| matches!(msg, Msg::SkillResult { skill, .. } if *skill == SkillId(101)),
        );
        let reaction_end = position(&|msg| matches!(msg, Msg::ReactionEnd { .. }));
        let energy = position(
            &|msg| matches!(msg, Msg::TokenChange { token, .. } if *token == TokenKey::ENERGY),
        );
        let skill_end = position(&|msg| matches!(msg, Msg::UseSkillEnd { .. }));
        assert!(reaction_hit < reaction_end);
        assert!(reaction_end < energy);
        assert!(energy < skill_end);
    }

    #[test]
    fn outcome_stats_count_defeats_damage_reactions_and_cards_per_controller() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [2, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let card = duel.field(Controller::A).hand[0];
        let target = duel.active(Controller::B).unwrap();
        let aura = &mut duel.character_mut(target).unwrap().aura;
        aura.apply(Element::Cryo, catalog.reactions(), &[101]);
        set_hp(&mut duel, target, 4);

        let play = Operation::PlayCard {
            card,
            dice: vec![0],
            targets: Vec::new(),
            replace: None,
        };
        duel.apply(&catalog, Controller::A, play, T0).unwrap();
        let elemental = Operation::Attack {
            skill: SkillId(13012),
            dice: vec![0, 1, 2],
        };
        duel.apply(&catalog, Controller::A, elemental, T0).unwrap();
        duel.apply(&catalog, Controller::A, Operation::Surrender, T0)
            .unwrap();

        let stats = &duel.outcome().unwrap().stats;
        assert_eq!(stats[0].cards_played, 1);
        assert_eq!(stats[0].reactions, 1);
        assert_eq!(stats[0].max_single_hit, 3);
        assert_eq!(stats[1].damage_taken, 4);
        assert_eq!(stats[1].defeated_characters, 1);
        assert_eq!(stats[1].alive_hp_sum, 20);
        assert_eq!(stats[0].alive_hp_sum, 30);
        assert_eq!(stats[0].defeated_characters, 0);
    }

    #[test]
    fn each_skill_use_is_counted_for_its_character_until_the_round_ends() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        give_omni(&mut duel, Controller::A, 3);

        duel.apply(&catalog, Controller::A, normal_attack(), T0)
            .unwrap();
        let counted = duel.skill_uses(a, SkillId(11011));
        crate::testing::pass_round(&catalog, &mut duel);

        assert_eq!(counted, 1);
        assert_eq!(duel.skill_uses(a, SkillId(11011)), 0);
    }
}
