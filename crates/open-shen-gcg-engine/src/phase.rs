use std::collections::BTreeSet;

use crate::catalog::{CardCatalog, SkillRun, SkillTag};
use crate::damage::{Damage, DamageElement};
use crate::dice::{Cost, Dice};
use crate::ids::{CardGuid, CardId, Controller, DuelTime, SkillId, TokenKey};
use crate::ops::Operation;
use crate::resolve::{Action, SkillUse};
use crate::script::trigger::Event;
use crate::script::{CardMark, TriggerPoint};
use crate::setup::{FirstHand, FixedRoll, PhaseTimers};
use crate::state::{Clock, Deadline, Duel, EndReason, Life};
use crate::view::output::{ActionKind, CostRevise, Msg, Pack, PerformKind, Reason};

/// Dice in the opening roll.
const ROLL_DICE: u8 = 8;
const REROLLS: u8 = 1;
/// Electric Shock's (card 204) one skill in the 7.2 `GCGCardExcelConfigData`.
const ELECTRIC_SHOCK_SKILL: SkillId = SkillId(2041);

/// `GCGPhaseType`.
///
/// `Redraw`, `Reroll` and `Die` open inside another phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Start,
    Draw,
    OnStage,
    Dice,
    PreMain,
    Main,
    End,
    Die,
    Reroll,
    Redraw,
    Fin,
    Discover,
    /// Automatic Artistry's opening, 7.2 `GCG_PHASE_AUTO_BATTLE_CARD_START`.
    AutoBattleStart,
    /// Automatic Artistry's battle, whose turns play themselves.
    AutoBattleMain,
    /// Automatic Artistry's preparation.
    AutoBattlePreMain,
}

impl Phase {
    /// `GCGPhaseType`.
    pub const fn wire(self) -> u32 {
        match self {
            Self::Start => 1,
            Self::Draw => 2,
            Self::OnStage => 3,
            Self::Dice => 4,
            Self::Main => 5,
            Self::End => 6,
            Self::Die => 7,
            Self::Fin => 8,
            Self::PreMain => 9,
            Self::Reroll => 10,
            Self::Redraw => 11,
            Self::Discover => 12,
            Self::AutoBattleStart => 13,
            Self::AutoBattleMain => 14,
            Self::AutoBattlePreMain => 15,
        }
    }
}

/// Whose operation the duel waits for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Awaiting {
    Redraw {
        who: BTreeSet<Controller>,
    },
    SelectOnStage {
        who: BTreeSet<Controller>,
    },
    Reroll {
        who: BTreeSet<Controller>,
        left: [u8; 2],
    },
    Action {
        who: Controller,
    },
    /// Every side whose active character fell, choosing at once.
    DieSelect {
        who: BTreeSet<Controller>,
    },
    /// `who` picks one of `offered`.
    Discover {
        who: Controller,
        offered: Vec<CardGuid>,
    },
    /// Automatic Artistry's preparation: each side reorders, then passes to start the battle.
    Prep {
        who: BTreeSet<Controller>,
    },
    Nothing,
}

impl Awaiting {
    pub fn waits_for(&self, controller: Controller) -> bool {
        match self {
            Self::Redraw { who }
            | Self::SelectOnStage { who }
            | Self::Reroll { who, .. }
            | Self::DieSelect { who }
            | Self::Prep { who } => who.contains(&controller),
            Self::Action { who } | Self::Discover { who, .. } => *who == controller,
            Self::Nothing => false,
        }
    }
}

pub(crate) fn both() -> BTreeSet<Controller> {
    Controller::ALL.into_iter().collect()
}

impl Duel {
    /// Runs `Start` and `Draw` up to the redraw.
    ///
    /// A second call returns nothing.
    pub fn start(&mut self, catalog: &CardCatalog, now: DuelTime) -> Vec<Pack> {
        if self.phase != Phase::Start || self.awaiting != Awaiting::Nothing {
            return Vec::new();
        }

        self.now = now;

        // No `START` change: one allowing nobody ends the 7.2 client's wait for `DRAW`.
        self.open_pack(ActionKind::NextPhase, None);
        self.first = match self.first_hand {
            FirstHand::Fixed(controller) => controller,
            FirstHand::Random if self.rng.below(2) == 1 => Controller::A,
            FirstHand::Random => Controller::B,
        };

        self.current = self.first;
        self.emit(Msg::ClientPerform {
            kind: PerformKind::FirstHand,
            params: vec![self.first.wire()],
        });

        if self.automatic {
            self.start_automatic();
            return self.take_log();
        }

        self.change_phase_in_pack(Phase::Draw, Vec::new());

        let redrawing = self.redrawing();
        let hands = [self.rule.first_hand, self.rule.second_hand];
        for (controller, count) in [self.first, self.first.other()].into_iter().zip(hands) {
            self.draw(
                controller,
                usize::try_from(count).expect("a hand size fits usize"),
            );
        }

        self.set_clocks(|timers| timers.start_bonus_ms);
        if redrawing.is_empty() {
            self.finish_redraw(catalog);
            return self.take_log();
        }

        self.open_pack(ActionKind::SpecialPhase, None);
        self.change_phase_in_pack(Phase::Redraw, redrawing.iter().copied().collect());
        self.wait(Awaiting::Redraw { who: redrawing });

        self.take_log()
    }

    /// No redraw from an empty deck, nor any when redraw is ignored.
    fn redrawing(&self) -> BTreeSet<Controller> {
        if self.skip_redraw {
            return BTreeSet::new();
        }

        Controller::ALL
            .into_iter()
            .filter(|side| !self.fields[side.index()].deck.is_empty())
            .collect()
    }

    /// Runs the default operation of each expired wait and returns each with its packs, in order.
    pub fn tick(
        &mut self,
        catalog: &CardCatalog,
        now: DuelTime,
    ) -> Vec<(Controller, Operation, Vec<Pack>)> {
        let mut applied = Vec::new();
        while let Some(who) = self.expired(now) {
            let op = self.default_operation(who);
            match self.apply(catalog, who, op.clone(), now) {
                Ok(packs) => applied.push((who, op, packs)),
                Err(error) => {
                    tracing::warn!("default {op:?} for {who:?} refused: {error}");
                    self.deadlines[who.index()] = None;
                }
            }
        }

        applied
    }

    fn expired(&self, now: DuelTime) -> Option<Controller> {
        Controller::ALL.into_iter().find(|controller| {
            let deadline = self.deadlines[controller.index()];
            self.awaiting.waits_for(*controller) && deadline.is_some_and(|due| due.end <= now)
        })
    }

    /// What the default operation plays for `who` in the current wait.
    pub fn default_operation(&self, who: Controller) -> Operation {
        match self.awaiting {
            Awaiting::Redraw { .. } => Operation::Redraw { cards: Vec::new() },
            Awaiting::Reroll { .. } => Operation::Reroll { dice: Vec::new() },
            Awaiting::Action { .. } | Awaiting::Prep { .. } | Awaiting::Nothing => Operation::Pass,
            Awaiting::Discover { ref offered, .. } => Operation::Discover { card: offered[0] },
            Awaiting::SelectOnStage { .. } | Awaiting::DieSelect { .. } => {
                Operation::SelectOnStage {
                    character: self.first_living(who),
                    dice: Vec::new(),
                }
            }
        }
    }

    fn first_living(&self, who: Controller) -> CardGuid {
        let field = &self.fields[who.index()];
        let active = field.active.map(|index| field.characters[index]);
        let living = field
            .characters
            .iter()
            .copied()
            .find(|guid| Some(*guid) != active && self.life(*guid) == Some(Life::Alive));

        living.unwrap_or(field.characters[0])
    }

    /// Sets the wait and arms a timer for each controller it waits for.
    pub(crate) fn wait(&mut self, awaiting: Awaiting) {
        self.awaiting = awaiting;
        for controller in Controller::ALL {
            self.take_deadline(controller);
            if self.awaiting.waits_for(controller) {
                self.arm(controller);
            }
        }
    }

    /// Base plus what is left of the pool.
    ///
    /// Nothing runs when both are 0.
    pub(crate) fn arm(&mut self, who: Controller) {
        let clock = self.clocks[who.index()];
        let total = clock.base_ms.saturating_add(clock.bonus_ms);
        if total == 0 {
            return;
        }

        let deadline = Deadline {
            begin: self.now,
            end: DuelTime(self.now.0.saturating_add(total)),
        };

        self.deadlines[who.index()] = Some(deadline);
        self.emit(Msg::OpTimer {
            controller: who,
            phase: self.phase,
            begin: deadline.begin,
            deadline: deadline.end,
        });
    }

    /// Sets both sides' timers from the base and the pool.
    pub(crate) fn set_clocks(&mut self, pool: fn(&PhaseTimers) -> u64) {
        let Some(timers) = self.timers else {
            return;
        };

        self.clocks = [Clock { base_ms: timers.turn_ms, bonus_ms: pool(&timers) }; 2];
    }

    /// Time spent past the base comes off the pool.
    pub(crate) fn stop_clock(&mut self, who: Controller) {
        let Some(deadline) = self.take_deadline(who) else {
            return;
        };

        let clock = &mut self.clocks[who.index()];
        let spent = self.now.0.saturating_sub(deadline.begin.0);
        let overrun = spent.saturating_sub(clock.base_ms);
        clock.bonus_ms = clock.bonus_ms.saturating_sub(overrun);
    }

    /// A running timer is stopped with deadline 0.
    pub(crate) fn take_deadline(&mut self, who: Controller) -> Option<Deadline> {
        let deadline = self.deadlines[who.index()].take()?;
        self.emit(Msg::OpTimer {
            controller: who,
            phase: self.phase,
            begin: DuelTime(0),
            deadline: DuelTime(0),
        });

        Some(deadline)
    }

    /// A controller is done with its wait.
    ///
    /// Their timer stops and their seat is freed.
    pub(crate) fn done_waiting(&mut self, who: Controller) {
        self.take_deadline(who);
        let left = match &mut self.awaiting {
            Awaiting::Redraw { who: set }
            | Awaiting::SelectOnStage { who: set }
            | Awaiting::Reroll { who: set, .. }
            | Awaiting::DieSelect { who: set }
            | Awaiting::Prep { who: set } => {
                set.remove(&who);
                set.iter().copied().collect()
            }
            Awaiting::Discover { .. } => Vec::new(),
            _ => return,
        };

        // 7.2 holds a phase while its own seat is still allowed.
        self.emit(Msg::UpdateController { allowed: left });
    }

    /// Marks the side done as a combat action starts: nobody acts until the next turn.
    pub(crate) fn end_turn(&mut self) {
        if self
            .log
            .last()
            .is_none_or(|pack| pack.action != ActionKind::SendMessage)
        {
            self.open_pack(ActionKind::SendMessage, None);
        }

        self.emit(Msg::UpdateController { allowed: Vec::new() });
    }

    /// Opens the opening choice for each side without a preset character.
    ///
    /// Both opening hands are kept.
    pub(crate) fn finish_redraw(&mut self, catalog: &CardCatalog) {
        let choosing: BTreeSet<Controller> = Controller::ALL
            .into_iter()
            .filter(|side| self.opening[side.index()].is_none())
            .collect();

        self.open_pack(ActionKind::NextPhase, None);
        self.change_phase_in_pack(Phase::OnStage, choosing.iter().copied().collect());

        if choosing.is_empty() {
            self.reveal_opening(catalog);
        } else {
            self.wait(Awaiting::SelectOnStage { who: choosing });
        }
    }

    /// The round's dice: both rolls, then one reroll each.
    pub(crate) fn enter_dice(&mut self, catalog: &CardCatalog) {
        self.first = self.first_passer.take().unwrap_or(self.first);
        self.current = self.first;
        self.pending_rerolls = [0; 2];
        self.pending_redraws = [false; 2];
        for field in &mut self.fields {
            field.passed = false;
            field.round_vars = Default::default();
        }

        // 7.2 sets up a reroll only for an allowed seat.
        let rerolling = if self.skip_reroll {
            Vec::new()
        } else {
            Controller::ALL.to_vec()
        };

        self.open_pack(ActionKind::NextPhase, None);
        self.change_phase_in_pack(Phase::Dice, rerolling);
        for controller in Controller::ALL {
            self.open_pack(ActionKind::Roll, Some(controller));
            let mut faces = Dice::roll(ROLL_DICE, &mut self.rng).faces().to_vec();
            if let Some(fixed) = self.fixed_roll(controller) {
                for (face, fixed) in faces.iter_mut().zip(&fixed.roll) {
                    *face = *fixed;
                }
            }

            for (face, fixed) in faces.iter_mut().zip(self.fixed_faces(catalog, controller)) {
                *face = fixed;
            }

            let mut dice = Dice::new(faces);
            dice.sort(&self.dice_priority(controller));
            let faces = dice.faces().to_vec();
            // The client indexes a roll from 0 in list order, so the sort must not keep slots.
            self.fields[controller.index()].dice = Dice::new(faces.clone());
            self.emit(Msg::DiceRoll {
                controller,
                count: u32::try_from(faces.len()).expect("a roll is a handful of dice"),
                faces,
            });
        }

        self.plan_intentions(catalog);
        if self.skip_reroll {
            return self.enter_main(catalog);
        }

        self.set_clocks(|timers| timers.roll_bonus_ms);
        let left = Controller::ALL.map(|side| self.rerolls(catalog, side, REROLLS));
        self.wait(Awaiting::Reroll { who: both(), left });
    }

    /// The side's scripted dice this round.
    pub(crate) fn fixed_roll(&self, side: Controller) -> Option<&FixedRoll> {
        let index = self.round.checked_sub(1)?;
        self.seats[side.index()].fixed_rolls.get(index as usize)
    }

    /// Round-start triggers, first side then the other, then `current` acts.
    pub(crate) fn enter_main(&mut self, catalog: &CardCatalog) {
        self.open_pack(ActionKind::NextPhase, None);
        self.change_phase_in_pack(Phase::PreMain, Vec::new());
        // The skills' trigger vars reset here.
        for card in self.cards.values_mut() {
            card.round_uses.clear();
        }

        if self.round == 1 && self.run_triggers(catalog, self.added_characters()) {
            if self.outcome.is_some() {
                return;
            }
            self.open_pack(ActionKind::NextPhase, None);
        }

        if self.run_phase_triggers(catalog, TriggerPoint::RoundStart) {
            if self.outcome.is_some() {
                return;
            }
            self.open_pack(ActionKind::NextPhase, None);
        }

        self.change_phase_in_pack(Phase::Main, vec![self.current]);
        self.set_clocks(|timers| timers.round_bonus_ms);
        self.hand_turn(catalog);
    }

    /// Brings in reserves held for the picks, then waits for `current` or forced choices first.
    pub(crate) fn hand_turn(&mut self, catalog: &CardCatalog) {
        if self.settle_interrupts(catalog) {
            return;
        }

        if matches!(
            self.phase,
            Phase::Die | Phase::Reroll | Phase::Discover | Phase::Redraw
        ) {
            match self.automatic {
                true => self.change_phase_in_pack(Phase::AutoBattleMain, Vec::new()),
                false => self.change_phase_in_pack(Phase::Main, vec![self.current]),
            }
        }

        if let Some((card, skill)) = self.preparing(catalog, self.current) {
            self.before_action_heard = false;
            self.use_prepared(catalog, card, skill);

            return;
        }

        let opening = Event::at(TriggerPoint::BeforeAction, self.current);
        let heard = std::mem::replace(&mut self.before_action_heard, true);
        if !heard && self.run_triggers(catalog, vec![opening]) {
            if self.outcome.is_some() {
                return;
            }

            // A defeat, Discover, redraw or reroll it caused is settled before the turn opens anew.
            if self.interrupted() {
                self.hand_turn(catalog);
                return;
            }
        }

        self.before_action_heard = false;
        if self.automatic {
            self.wait(Awaiting::Nothing);
            self.auto_due = true;

            return;
        }

        self.emit(Msg::UpdateController { allowed: vec![self.current] });
        self.wait(Awaiting::Action { who: self.current });
        self.notify_cost(catalog);
        self.plan_newcomers(catalog, self.current);
    }

    /// A defeat, Discover, redraw or reroll is still to be settled, each in its own phase.
    pub(crate) fn interrupted(&self) -> bool {
        !self.die_queue.is_empty()
            || !self.discovers.is_empty()
            || self.pending_redraws.contains(&true)
            || self.pending_rerolls != [0; 2]
    }

    /// True when the duel ended or a wait was set, so the turn is not handed over yet.
    ///
    /// Steps run in order, and the first to return true stops the rest.
    fn settle_interrupts(&mut self, catalog: &CardCatalog) -> bool {
        self.enter_pending_reserves(catalog)
            || self.settle_die_queue(catalog)
            || self.offer_discover()
            || self.grant_redraw()
            || self.grant_reroll()
    }

    /// Brings in the reserves a pick left waiting.
    ///
    /// True when that ended the duel.
    fn enter_pending_reserves(&mut self, catalog: &CardCatalog) -> bool {
        if self.die_queue.is_empty()
            && let Some(first) = self.reserve_after_pick.take()
        {
            let actions = self.enter_reserves(catalog, first);
            self.resolve(catalog, actions);

            if self.outcome.is_some() {
                return true;
            }
        }

        false
    }

    /// Replaces the fallen automatically or waits for their sides to.
    ///
    /// True when any are queued.
    fn settle_die_queue(&mut self, catalog: &CardCatalog) -> bool {
        if self.die_queue.is_empty() {
            return false;
        }

        if self.automatic {
            self.replace_fallen(catalog);
            return true;
        }

        if self.phase != Phase::Die {
            self.change_phase_in_pack(Phase::Die, self.die_queue.clone());
        }

        let who = self.die_queue.iter().copied().collect();
        self.wait(Awaiting::DieSelect { who });

        true
    }

    /// Opens the first Discover offer.
    ///
    /// True when one was waiting.
    fn offer_discover(&mut self) -> bool {
        let Some(next) = self.discovers.first() else {
            return false;
        };

        let offered = next.offered.clone();
        let who = self.owner(offered[0]);
        for card in &offered {
            let card = self.snapshot(*card);
            self.emit(Msg::NewCard { card });
        }

        let before = self.phase;
        self.phase = Phase::Discover;
        self.emit(Msg::PhaseChange {
            before,
            after: Phase::Discover,
            allowed: vec![who],
            offered: offered.clone(),
            can_refresh: self.fields[who.index()].discover_refreshes > 0,
        });

        self.wait(Awaiting::Discover { who, offered });

        true
    }

    /// Opens the redraw of the first side owed one.
    ///
    /// True when there was one.
    fn grant_redraw(&mut self) -> bool {
        let redraw = Controller::ALL
            .into_iter()
            .find(|side| self.pending_redraws[side.index()]);
        let Some(side) = redraw else {
            return false;
        };

        self.pending_redraws[side.index()] = false;
        self.change_phase_in_pack(Phase::Redraw, vec![side]);
        self.wait(Awaiting::Redraw { who: BTreeSet::from([side]) });

        true
    }

    /// Opens the reroll of the first side owed some.
    ///
    /// True when there was one.
    fn grant_reroll(&mut self) -> bool {
        let granted = Controller::ALL
            .into_iter()
            .find(|side| self.pending_rerolls[side.index()] > 0);
        let Some(side) = granted else {
            return false;
        };

        let mut left = [0; 2];
        left[side.index()] = std::mem::take(&mut self.pending_rerolls[side.index()]);
        self.change_phase_in_pack(Phase::Reroll, vec![side]);
        self.wait(Awaiting::Reroll { who: BTreeSet::from([side]), left });

        true
    }

    /// Both sides' costs in one pack, before each Main operation.
    pub(crate) fn notify_cost(&mut self, catalog: &CardCatalog) {
        self.open_pack(ActionKind::NotifyCost, None);
        for controller in Controller::ALL {
            let revise = Some(self.cost_revise(catalog, controller));
            self.emit(Msg::CostRevise { controller, revise });
        }
    }

    /// The costs the client shows for `who`.
    ///
    /// 7.2 also needs the costs of an attached Technique.
    pub fn cost_revise(&self, catalog: &CardCatalog, who: Controller) -> CostRevise {
        let Some(active) = self.active(who) else {
            return CostRevise::default();
        };

        let can_attack = self.can_attack(catalog, active);
        let (skills, usable_skills) = self.skill_costs(catalog, who, active, can_attack);
        let switches = self.switch_costs(catalog, who, active);
        let (cards, usable_cards) = self.card_costs(catalog, who, active);

        let hand = &self.fields[who.index()].hand;
        let tunes = hand
            .iter()
            .filter_map(|&card| Some((card, self.tune_face(who, card)?)))
            .collect();

        CostRevise {
            can_attack,
            skills,
            usable_skills,
            switches,
            cards,
            usable_cards,
            tunes,
        }
    }

    /// The active character's skills with their revised costs, and the ones usable now.
    fn skill_costs(
        &self,
        catalog: &CardCatalog,
        who: Controller,
        active: CardGuid,
        can_attack: bool,
    ) -> (Vec<(SkillId, Cost)>, Vec<SkillId>) {
        let own = catalog
            .character(self.cards[&active].id)
            .map_or(&[][..], |def| &def.skills[..])
            .iter()
            .map(|&skill| (skill, active));
        let techniques = self.character(active).into_iter().flat_map(|state| {
            state.attachments.iter().flat_map(|&card| {
                catalog
                    .card(self.cards[&card].id)
                    .map_or(&[][..], |def| &def.skills[..])
                    .iter()
                    .filter(|skill| {
                        catalog
                            .skill(**skill)
                            .is_some_and(|def| def.tag == Some(SkillTag::Vehicle))
                    })
                    .map(move |&skill| (skill, card))
            })
        });

        let mut skills = Vec::new();
        let mut usable_skills = Vec::new();
        for (skill, source) in own.chain(techniques) {
            let Some(def) = catalog.skill(skill) else {
                continue;
            };

            let Some(cost) = def.cost.as_ref() else {
                continue;
            };

            skills.push((
                skill,
                self.skill_cost(catalog, who, active, skill, cost).cost,
            ));
            // The checks `attack` makes, short of the cost: the 7.2 client refuses a short one.
            let direct = def.tag != Some(SkillTag::Passive) && !def.not_active;
            let runnable = def.run != SkillRun::Unwritten;
            if direct && runnable && can_attack && self.play_when_holds(catalog, source, skill) {
                usable_skills.push(skill);
            }
        }

        (skills, usable_skills)
    }

    /// Each living standby character with its revised switch cost.
    fn switch_costs(
        &self,
        catalog: &CardCatalog,
        who: Controller,
        active: CardGuid,
    ) -> Vec<(CardGuid, Cost)> {
        self.fields[who.index()]
            .characters
            .iter()
            .filter(|&&character| character != active && self.life(character) == Some(Life::Alive))
            .map(|&character| {
                let (revised, _) = self.switch_cost(catalog, who, Some(character));
                (character, revised.cost)
            })
            .collect()
    }

    /// Each hand card with its revised play cost, and the playable ids.
    fn card_costs(
        &self,
        catalog: &CardCatalog,
        who: Controller,
        active: CardGuid,
    ) -> (Vec<(CardGuid, Cost)>, Vec<CardId>) {
        let mut cards = Vec::new();
        let mut usable_cards = Vec::new();
        for &card in &self.fields[who.index()].hand {
            let id = self.cards[&card].id;
            let Some(cost) = catalog.card(id).and_then(|def| def.cost.as_ref()) else {
                continue;
            };

            cards.push((
                card,
                self.card_cost(catalog, who, card, Some(active), cost).cost,
            ));

            if catalog.is_playable(id) && !usable_cards.contains(&id) {
                usable_cards.push(id);
            }
        }

        (cards, usable_cards)
    }

    /// The card on `who`'s active character preparing a skill, and that skill.
    fn preparing(&self, catalog: &CardCatalog, who: Controller) -> Option<(CardGuid, SkillId)> {
        let active = self.active(who)?;
        self.character(active)?
            .attachments
            .iter()
            .find_map(|card| Some((*card, self.prepared_skill(catalog, *card)?)))
    }

    /// The skill `card` prepares: the one its creator named, else a `prepare` of its scripts.
    pub(crate) fn prepared_skill(&self, catalog: &CardCatalog, card: CardGuid) -> Option<SkillId> {
        self.cards[&card].prepares.or_else(|| {
            self.scripted_skills(catalog, card)
                .into_iter()
                .find_map(|skill| {
                    let script = catalog.script(skill)?;
                    match script.prepare_normal_attack {
                        true => self.normal_attack(catalog, self.own_character(card)?),
                        false => script.prepare,
                    }
                })
        })
    }

    /// Spends `current`'s turn on the skill `card` prepares.
    ///
    /// A holder that can't attack drops it.
    fn use_prepared(&mut self, catalog: &CardCatalog, card: CardGuid, skill: SkillId) {
        let who = self.current;
        let character = self
            .own_character(card)
            .expect("a prepare card is attached");
        let attacks = self.can_attack(catalog, character);
        if attacks {
            self.end_turn();
            self.open_pack(ActionKind::Attack, Some(who));
            let prepared = Action::UseSkill {
                source: character,
                skill,
                from_seq: 0,
                use_kind: SkillUse::Prepared,
                reacted: None,
                targets: Vec::new(),
            };
            self.resolve(catalog, vec![prepared]);
        } else {
            self.open_pack(ActionKind::Trigger, None);
        }

        if self.outcome.is_none() && self.in_play(card) {
            let left = self.leave_play(catalog, card, Reason::Effect);
            self.resolve(catalog, left);
        }

        match attacks {
            true => self.after_combat_action(catalog, who),
            false if self.outcome.is_none() => self.hand_turn(catalog),
            false => {}
        }
    }

    /// Both passed: end-phase triggers, the round's draws, then the next round or the limit.
    pub(crate) fn enter_end(&mut self, catalog: &CardCatalog) {
        self.open_pack(ActionKind::NextPhase, None);
        self.change_phase_in_pack(Phase::End, Vec::new());
        self.run_phase_triggers(catalog, TriggerPoint::EndPhase);
        if self.outcome.is_some() {
            return;
        }

        self.electric_shocks(catalog);
        if self.outcome.is_some() {
            return;
        }

        let draws = usize::try_from(self.rule.draw_per_round).expect("a draw count fits usize");
        let mut drawn = Vec::new();
        for controller in [self.current, self.current.other()] {
            let before = self.fields[controller.index()].hand.len();
            self.draw(controller, draws);
            drawn.extend(self.draw_events(controller, before));
        }

        self.run_triggers(catalog, drawn);
        if self.outcome.is_some() {
            return;
        }

        // The round change never runs inside the last `Draw` pack.
        self.open_pack(ActionKind::PhaseExit, None);
        self.round += 1;
        self.emit(Msg::DuelDataChange { round: self.round });
        self.tick_durations(catalog);
        if self.outcome.is_some() {
            return;
        }

        // The limit ends the duel as the round reaches it.
        if self.round >= self.rule.round_limit {
            self.finish(None, EndReason::RoundLimit);
            return;
        }

        self.enter_dice(catalog);
    }

    /// Each hand card's Electric Shock, `current`'s side first, in one `Trigger` pack.
    fn electric_shocks(&mut self, catalog: &CardCatalog) {
        let mut opened = false;
        for side in [self.current, self.current.other()] {
            for card in self.fields[side.index()].hand.clone() {
                let Some(stacks) = self.cards[&card].marks.get(&CardMark::ElectricShock) else {
                    continue;
                };

                let amount = *stacks;
                let Some(target) = self.highest_hp(side) else {
                    continue;
                };

                if !opened {
                    self.open_pack(ActionKind::Trigger, None);
                    opened = true;
                }

                let hit = Damage {
                    source: card,
                    target,
                    element: DamageElement::Piercing,
                    amount,
                    skill: ELECTRIC_SHOCK_SKILL,
                    from_seq: 0,
                };

                self.resolve(catalog, vec![Action::Damage(hit)]);

                if self.outcome.is_some() {
                    return;
                }
            }
        }
    }

    /// Runs `point` for `current`, then the other side, in a `Trigger` pack.
    ///
    /// False if none fired.
    pub(crate) fn run_phase_triggers(
        &mut self,
        catalog: &CardCatalog,
        point: TriggerPoint,
    ) -> bool {
        let sides = [self.current, self.current.other()];
        self.run_triggers(catalog, sides.map(|side| Event::at(point, side)).to_vec())
    }

    /// Fires `events` in order in a `Trigger` pack.
    ///
    /// False, and no pack, when none is heard.
    pub(crate) fn run_triggers(&mut self, catalog: &CardCatalog, events: Vec<Event>) -> bool {
        let any = events
            .iter()
            .any(|event| !self.collect(catalog, event).is_empty());
        if !any {
            return false;
        }

        self.open_pack(ActionKind::Trigger, None);
        let fires = events.into_iter().map(Action::Fire).collect();
        self.resolve(catalog, fires);

        true
    }

    /// Every character's `AddCharacter`, controller 1's then 2's.
    pub(crate) fn added_characters(&self) -> Vec<Event> {
        let mut events = Vec::new();
        for side in Controller::ALL {
            for character in &self.fields[side.index()].characters {
                events.push(Event {
                    character: Some(*character),
                    ..Event::at(TriggerPoint::AddCharacter, side)
                });
            }
        }

        events
    }

    /// One round off every card on the board, which leaves at 0.
    fn tick_durations(&mut self, catalog: &CardCatalog) {
        let mut lasting = Vec::new();
        for card in self.board(self.current) {
            let state = &self.cards[&card];
            let rounds = state.tokens.get(&TokenKey::ROUND_COUNT).copied();
            let rounds = rounds.unwrap_or(0);
            if state.character.is_none() && rounds > 0 {
                lasting.push((card, rounds));
            }
        }

        let mut actions = Vec::new();
        for (card, rounds) in lasting {
            let after = rounds - 1;
            actions.extend(self.set_token(
                catalog,
                card,
                TokenKey::ROUND_COUNT,
                after,
                Reason::Effect,
            ));

            if after == 0 && self.in_play(card) {
                actions.extend(self.leave_play(catalog, card, Reason::Effect));
            }
        }

        self.resolve(catalog, actions);
    }

    pub(crate) fn change_phase_in_pack(&mut self, after: Phase, allowed: Vec<Controller>) {
        let before = self.phase;
        self.phase = after;
        self.emit(Msg::PhaseChange {
            before,
            after,
            allowed,
            offered: Vec::new(),
            can_refresh: false,
        });
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::GcgCardType;

    use super::*;
    use crate::dice::{Cost, CostItem, CostKind, DieFace, Element};
    use crate::error::SetupError;
    use crate::ids::CardId;
    use crate::script::{Effect, Place, Side, Target};
    use crate::setup::{DuelMode, DuelSetup, FixedRoll, SeatKind, StartingCard};
    use crate::testing::{
        T0, TestCatalog, create, give_omni, in_main, msgs, pass_round, run, setup, started, timed,
        to_main, with_card,
    };
    use crate::{Operation, Zone};

    fn phase_changes(packs: &[Pack]) -> Vec<Phase> {
        msgs(packs)
            .into_iter()
            .filter_map(|msg| match msg {
                Msg::PhaseChange { after, .. } => Some(*after),
                _ => None,
            })
            .collect()
    }

    /// Keeps both hands, puts both first characters on stage and returns the last packs.
    fn to_dice(catalog: &CardCatalog, duel: &mut Duel) -> Vec<Pack> {
        for controller in Controller::ALL {
            let op = Operation::Redraw { cards: Vec::new() };
            duel.apply(catalog, controller, op, T0).unwrap();
        }

        let mut packs = Vec::new();
        for controller in Controller::ALL {
            let character = duel.field(controller).characters[0];
            let op = Operation::SelectOnStage { character, dice: Vec::new() };
            packs = duel.apply(catalog, controller, op, T0).unwrap();
        }

        packs
    }

    /// Omnipotent Guide, the 7.2 combat status of Heated Battle Mode game 21.
    const GUIDE: u32 = 510_101;
    const GUIDE_SKILL: u32 = 77;
    /// A 7.2 artifact whose skill fixes two Pyro dice each roll.
    const ARTIFACT: u32 = 312_302;

    fn with_guide(catalog: TestCatalog) -> TestCatalog {
        catalog
            .skill(
                GUIDE_SKILL,
                "Effect_Fix_Paimon_8",
                SkillTag::Passive,
                &[],
                0,
            )
            .card(GUIDE, GcgCardType::OnStage, &[], &[GUIDE_SKILL])
    }

    fn guide_catalog() -> CardCatalog {
        with_guide(CardCatalog::for_tests()).build()
    }

    fn guide_setup() -> DuelSetup {
        let mut setup = setup();
        setup.mode = DuelMode {
            combat_statuses: vec![CardId(GUIDE)],
            skip_reroll: true,
            ..DuelMode::default()
        };

        setup
    }

    #[test]
    fn a_mode_s_combat_statuses_are_on_both_sides_from_the_start() {
        let catalog = guide_catalog();

        let duel = Duel::new(&catalog, guide_setup(), 1).unwrap();

        for controller in Controller::ALL {
            let ids: Vec<CardId> = duel
                .field(controller)
                .combat_statuses
                .iter()
                .map(|guid| duel.card(*guid).unwrap().id)
                .collect();
            assert_eq!(ids, [CardId(GUIDE)], "{controller:?}");
        }
    }

    const STARTING_SUPPORT: u32 = 322_901;
    const STARTING_TALENT: u32 = 211_901;

    fn starting_catalog() -> CardCatalog {
        let supports = with_card(
            CardCatalog::for_tests(),
            STARTING_SUPPORT,
            GcgCardType::Assist,
            r#""usage": {"count": 2}, "triggers": [{"point": "RoundStart",
                "then": [{"type": "Draw", "count": 1}]}]"#,
        );

        with_card(supports, STARTING_TALENT, GcgCardType::Modify, "").build()
    }

    #[test]
    fn a_starting_support_is_in_its_side_s_zone_with_its_usages() {
        let catalog = starting_catalog();
        let mut setup = setup();
        let support = StartingCard { id: CardId(STARTING_SUPPORT), slot: None };
        setup.seats[0].starting_cards = vec![support];

        let duel = Duel::new(&catalog, setup, 1).unwrap();

        let supports = &duel.field(Controller::A).supports;
        assert_eq!(supports.len(), 1);
        let card = duel.card(supports[0]).unwrap();
        assert_eq!((card.id, card.zone), (support.id, Zone::Assist));
        assert_eq!(card.tokens.get(&TokenKey::LIFE), Some(&2));
        assert!(duel.field(Controller::B).supports.is_empty());
    }

    #[test]
    fn a_starting_card_counts_from_its_row_and_not_from_being_played() {
        let counting = with_card(
            CardCatalog::for_tests(),
            STARTING_SUPPORT,
            GcgCardType::Assist,
            r#""usage": {"count": 1, "token": 16}"#,
        );
        let catalog = counting
            .row_tokens(STARTING_SUPPORT, &[("GCG_TOKEN_COUNTER", 0)])
            .build();
        let mut setup = setup();
        let support = StartingCard { id: CardId(STARTING_SUPPORT), slot: None };
        setup.seats[0].starting_cards = vec![support];

        let duel = Duel::new(&catalog, setup, 1).unwrap();

        let card = duel.field(Controller::A).supports[0];
        let counter = duel.card(card).unwrap().tokens.get(&TokenKey::COUNTER);
        assert_eq!(counter, Some(&0));
    }

    #[test]
    fn a_starting_talent_is_on_its_slot_s_character_only() {
        let catalog = starting_catalog();
        let mut setup = setup();
        let talent = StartingCard { id: CardId(STARTING_TALENT), slot: Some(1) };
        setup.seats[1].starting_cards = vec![talent];

        let duel = Duel::new(&catalog, setup, 1).unwrap();

        let characters = &duel.field(Controller::B).characters;
        let held = |slot: usize| &duel.character(characters[slot]).unwrap().attachments;
        assert_eq!(held(1).len(), 1);
        let card = duel.card(held(1)[0]).unwrap();
        assert_eq!((card.id, card.zone), (talent.id, Zone::Modify));
        assert_eq!(card.attached_to, Some(characters[1]));
        assert!(held(0).is_empty() && held(2).is_empty());
    }

    #[test]
    fn a_starting_card_for_a_missing_character_is_refused() {
        let catalog = starting_catalog();
        let mut setup = setup();
        let talent = StartingCard { id: CardId(STARTING_TALENT), slot: Some(3) };
        setup.seats[1].starting_cards = vec![talent];

        let refused = Duel::new(&catalog, setup, 1).unwrap_err();

        assert_eq!(refused, SetupError::StartingCardSlot(Controller::B, 3));
    }

    /// A character status with no script, standing in for Practice's 510202.
    const PER_CHARACTER: u32 = 510_202;

    fn per_character_setup() -> DuelSetup {
        let mut setup = setup();
        setup.mode = DuelMode {
            character_statuses: vec![CardId(PER_CHARACTER)],
            ..DuelMode::default()
        };

        setup
    }

    #[test]
    fn a_mode_s_character_statuses_are_on_every_character_of_both_sides() {
        let catalog = with_card(
            CardCatalog::for_tests(),
            PER_CHARACTER,
            GcgCardType::State,
            "",
        )
        .build();

        let duel = Duel::new(&catalog, per_character_setup(), 1).unwrap();

        for controller in Controller::ALL {
            for character in &duel.field(controller).characters {
                let attachments = &duel.character(*character).unwrap().attachments;
                let ids: Vec<CardId> = attachments
                    .iter()
                    .map(|guid| duel.card(*guid).unwrap().id)
                    .collect();
                assert_eq!(ids, [CardId(PER_CHARACTER)], "{controller:?}");
                let status = duel.card(attachments[0]).unwrap();
                assert_eq!(status.zone, Zone::Modify);
                assert_eq!(status.attached_to, Some(*character));
            }
        }
    }

    #[test]
    fn a_mode_character_status_the_catalog_cannot_run_is_refused_at_setup() {
        let catalog = CardCatalog::for_tests().build();

        let refused = Duel::new(&catalog, per_character_setup(), 1).unwrap_err();

        assert_eq!(
            refused,
            SetupError::UnplayableMode(vec![CardId(PER_CHARACTER)])
        );
    }

    /// Tutorial 30101's shape: fixed decks of characters and no action cards on both sides.
    fn card_less_setup() -> DuelSetup {
        let mut setup = setup();
        for seat in &mut setup.seats {
            seat.kind = SeatKind::Fixed;
            seat.deck.cards.clear();
        }

        setup
    }

    #[test]
    fn two_empty_decks_go_from_the_draw_straight_to_on_stage() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = Duel::new(&catalog, card_less_setup(), 1).unwrap();

        let packs = duel.start(&catalog, T0);

        assert_eq!(phase_changes(&packs), [Phase::Draw, Phase::OnStage]);
        assert_eq!(duel.awaiting(), &Awaiting::SelectOnStage { who: both() });
    }

    #[test]
    fn an_ignored_redraw_keeps_both_dealt_hands_and_goes_to_on_stage() {
        let catalog = CardCatalog::for_tests().build();
        let mut setup = setup();
        setup.mode.skip_redraw = true;
        let mut duel = Duel::new(&catalog, setup, 1).unwrap();

        let packs = duel.start(&catalog, T0);

        assert_eq!(phase_changes(&packs), [Phase::Draw, Phase::OnStage]);
        assert_eq!(duel.awaiting(), &Awaiting::SelectOnStage { who: both() });

        for controller in Controller::ALL {
            assert_eq!(duel.field(controller).hand.len(), 5);
        }
    }

    #[test]
    fn a_side_with_cards_redraws_alone_then_both_choose_a_character() {
        let catalog = CardCatalog::for_tests().build();
        let mut setup = card_less_setup();
        setup.seats[1] = crate::testing::setup().seats[1].clone();
        let mut duel = Duel::new(&catalog, setup, 1).unwrap();

        let packs = duel.start(&catalog, T0);
        let allowed = msgs(&packs).into_iter().find_map(|msg| match msg {
            Msg::PhaseChange { after: Phase::Redraw, allowed, .. } => Some(allowed.clone()),
            _ => None,
        });
        let refused = duel.apply(
            &catalog,
            Controller::A,
            Operation::Redraw { cards: Vec::new() },
            T0,
        );
        duel.apply(
            &catalog,
            Controller::B,
            Operation::Redraw { cards: Vec::new() },
            T0,
        )
        .unwrap();

        assert_eq!(allowed, Some(vec![Controller::B]));
        assert!(refused.is_err());
        assert_eq!(duel.awaiting(), &Awaiting::SelectOnStage { who: both() });
    }

    fn preset_opening_setup() -> DuelSetup {
        let mut setup = card_less_setup();
        setup.seats[0].opening = Some(1);

        setup
    }

    #[test]
    fn a_side_with_a_preset_opening_character_makes_no_choice() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = Duel::new(&catalog, preset_opening_setup(), 1).unwrap();

        let packs = duel.start(&catalog, T0);

        let allowed = msgs(&packs).into_iter().find_map(|msg| match msg {
            Msg::PhaseChange { after: Phase::OnStage, allowed, .. } => Some(allowed.clone()),
            _ => None,
        });
        assert_eq!(allowed, Some(vec![Controller::B]));
        assert!(duel.awaiting().waits_for(Controller::B));
        assert!(!duel.awaiting().waits_for(Controller::A));
    }

    #[test]
    fn a_preset_opening_character_goes_on_stage_once_the_other_side_chose() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = Duel::new(&catalog, preset_opening_setup(), 1).unwrap();
        duel.start(&catalog, T0);

        let character = duel.field(Controller::B).characters[0];
        let choice = Operation::SelectOnStage { character, dice: Vec::new() };
        duel.apply(&catalog, Controller::B, choice, T0).unwrap();

        let preset = duel.field(Controller::A).characters[1];
        assert_eq!(duel.active(Controller::A), Some(preset));
        assert_eq!(duel.phase(), Phase::Dice);
    }

    #[test]
    fn two_preset_opening_characters_go_straight_to_the_dice() {
        let catalog = CardCatalog::for_tests().build();
        let mut setup = preset_opening_setup();
        setup.seats[1].opening = Some(0);
        let mut duel = Duel::new(&catalog, setup, 1).unwrap();

        duel.start(&catalog, T0);

        assert_eq!(duel.phase(), Phase::Dice);
    }

    #[test]
    fn a_skipped_reroll_allows_no_seat_and_goes_to_the_first_action() {
        let catalog = guide_catalog();
        let mut duel = started(&catalog, guide_setup(), 1);

        let packs = to_dice(&catalog, &mut duel);

        let dice_allowed = msgs(&packs).into_iter().find_map(|msg| match msg {
            Msg::PhaseChange { after: Phase::Dice, allowed, .. } => Some(allowed.clone()),
            _ => None,
        });
        assert_eq!(dice_allowed, Some(Vec::new()));
        assert_eq!(duel.awaiting(), &Awaiting::Action { who: Controller::A });
        assert!(phase_changes(&packs).contains(&Phase::Main));
    }

    #[test]
    fn omnipotent_guide_rolls_eight_omni_dice_for_each_side() {
        let catalog = guide_catalog();
        let mut duel = started(&catalog, guide_setup(), 1);

        to_dice(&catalog, &mut duel);

        for controller in Controller::ALL {
            let faces = duel.field(controller).dice.faces().to_vec();
            assert_eq!(faces, [DieFace::Omni; 8], "{controller:?}");
        }
    }

    #[test]
    fn omnipotent_guide_s_omni_win_over_the_active_character_s_fixed_dice_next_round() {
        let pyro = r#"{"type": "FixRerollDice", "face": {"Of": "Pyro"}}"#;
        let body = format!(r#""modifiers": [{pyro}, {pyro}]"#);
        let artifact = with_card(
            CardCatalog::for_tests(),
            ARTIFACT,
            GcgCardType::Modify,
            &body,
        );
        let catalog = with_guide(artifact).build();
        let mut duel = started(&catalog, guide_setup(), 1);
        to_dice(&catalog, &mut duel);
        let on_character = Place::Status { on: Target::Character };
        create(&mut duel, &catalog, Controller::A, ARTIFACT, on_character);

        let first = duel.current();
        duel.apply(&catalog, first, Operation::Pass, T0).unwrap();
        duel.apply(&catalog, first.other(), Operation::Pass, T0)
            .unwrap();

        assert_eq!(duel.round(), 2);
        assert_eq!(duel.field(Controller::A).dice.faces(), [DieFace::Omni; 8]);
    }

    #[test]
    fn a_mode_card_the_catalog_cannot_run_is_refused_at_setup() {
        let catalog = CardCatalog::for_tests().build();

        let refused = Duel::new(&catalog, guide_setup(), 1).unwrap_err();

        assert_eq!(refused, SetupError::UnplayableMode(vec![CardId(GUIDE)]));
    }

    #[test]
    fn phases_run_draw_onstage_dice_premain_main_end_then_dice() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = Duel::new(&catalog, setup(), 1).unwrap();
        let mut packs = duel.start(&catalog, T0);

        for controller in Controller::ALL {
            let op = Operation::Redraw { cards: Vec::new() };
            packs.extend(duel.apply(&catalog, controller, op, T0).unwrap());
        }

        for controller in Controller::ALL {
            let character = duel.field(controller).characters[0];
            let op = Operation::SelectOnStage { character, dice: Vec::new() };
            packs.extend(duel.apply(&catalog, controller, op, T0).unwrap());
        }

        for controller in Controller::ALL {
            let op = Operation::Reroll { dice: Vec::new() };
            packs.extend(duel.apply(&catalog, controller, op, T0).unwrap());
        }

        packs.extend(pass_round(&catalog, &mut duel));

        assert_eq!(
            phase_changes(&packs),
            [
                Phase::Draw,
                Phase::Redraw,
                Phase::OnStage,
                Phase::Dice,
                Phase::PreMain,
                Phase::Main,
                Phase::Main,
                Phase::End,
                Phase::Dice,
                Phase::PreMain,
                Phase::Main
            ]
        );
        assert_eq!(duel.round(), 2);
    }

    #[test]
    fn each_rounds_roll_numbers_the_sorted_dice_from_zero_in_list_order() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = started(&catalog, setup(), 1);
        to_dice(&catalog, &mut duel);
        for controller in Controller::ALL {
            let op = Operation::Reroll { dice: Vec::new() };
            duel.apply(&catalog, controller, op, T0).unwrap();
        }

        let in_order = |duel: &Duel| {
            Controller::ALL.map(|side| {
                let dice = &duel.field(side).dice;
                dice.slots().iter().copied().eq(0..dice.len() as u32)
            })
        };

        assert_eq!(in_order(&duel), [true; 2], "round 1");

        pass_round(&catalog, &mut duel);

        assert_eq!(duel.round(), 2);
        assert_eq!(in_order(&duel), [true; 2], "round 2");
    }

    #[test]
    fn the_start_leaves_start_for_draw_without_announcing_start_again() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = Duel::new(&catalog, setup(), 1).unwrap();

        let packs = duel.start(&catalog, T0);

        let first_hand = Msg::ClientPerform {
            kind: PerformKind::FirstHand,
            params: vec![duel.current().wire()],
        };

        let to_draw = Msg::PhaseChange {
            before: Phase::Start,
            after: Phase::Draw,
            allowed: Vec::new(),
            offered: Vec::new(),
            can_refresh: false,
        };

        assert_eq!(packs[0].action, ActionKind::NextPhase);
        assert_eq!(packs[0].msgs, [first_hand, to_draw], "{packs:?}");
    }

    #[test]
    fn completing_the_opening_choice_announces_round_one_before_the_dice() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = started(&catalog, setup(), 1);
        for controller in Controller::ALL {
            let op = Operation::Redraw { cards: Vec::new() };
            duel.apply(&catalog, controller, op, T0).unwrap();
        }

        let round_before = duel.view(Controller::A).round;
        let mut packs = Vec::new();
        for controller in Controller::ALL {
            let character = duel.field(controller).characters[0];
            let op = Operation::SelectOnStage { character, dice: Vec::new() };
            packs = duel.apply(&catalog, controller, op, T0).unwrap();
        }

        assert_eq!((round_before, duel.view(Controller::A).round), (0, 1));
        let all = msgs(&packs);
        let round = all
            .iter()
            .position(|msg| **msg == Msg::DuelDataChange { round: 1 });
        let dice = all
            .iter()
            .position(|msg| matches!(msg, Msg::PhaseChange { after: Phase::Dice, .. }));
        assert!(round.is_some() && round < dice, "{all:?}");
    }

    #[test]
    fn the_opening_deals_five_cards_each_with_the_first_side_first() {
        let catalog = CardCatalog::for_tests().build();
        let mut setup = setup();
        setup.first = FirstHand::Fixed(Controller::B);

        let mut duel = Duel::new(&catalog, setup, 3).unwrap();
        let packs = duel.start(&catalog, T0);

        let draws: Vec<Option<Controller>> = packs
            .iter()
            .filter(|pack| pack.action == ActionKind::Draw)
            .map(|pack| pack.controller)
            .collect();
        assert_eq!(draws, [Some(Controller::B), Some(Controller::A)]);
        for controller in Controller::ALL {
            assert_eq!(duel.field(controller).hand.len(), 5);
            assert_eq!(duel.field(controller).deck.len(), 25);
        }

        assert_eq!(duel.current(), Controller::B);
        assert_eq!(
            duel.awaiting(),
            &Awaiting::Redraw { who: Controller::ALL.into_iter().collect() }
        );
    }

    #[test]
    fn each_kept_opening_hand_updates_the_allowed_controllers_before_on_stage() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = started(&catalog, setup(), 1);
        let keep = || Operation::Redraw { cards: Vec::new() };

        let first = duel.apply(&catalog, Controller::A, keep(), T0).unwrap();
        let second = duel.apply(&catalog, Controller::B, keep(), T0).unwrap();

        assert_eq!(
            msgs(&first),
            [&Msg::UpdateController { allowed: vec![Controller::B] }]
        );
        let second = msgs(&second);
        assert_eq!(second[0], &Msg::UpdateController { allowed: Vec::new() });
        assert!(matches!(
            second[1],
            Msg::PhaseChange { after: Phase::OnStage, .. }
        ));
    }

    #[test]
    fn the_change_to_dice_allows_both_sides_to_reroll() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = started(&catalog, setup(), 1);

        let packs = to_dice(&catalog, &mut duel);

        let allowed = msgs(&packs).into_iter().find_map(|msg| match msg {
            Msg::PhaseChange { after: Phase::Dice, allowed, .. } => Some(allowed.clone()),
            _ => None,
        });
        assert_eq!(allowed, Some(Controller::ALL.to_vec()));
    }

    #[test]
    fn a_scripted_round_gives_the_first_side_its_dice_and_rerolls() {
        let catalog = CardCatalog::for_tests().build();
        let mut setup = setup();
        let geo = DieFace::Of(Element::Geo);
        let fixed = FixedRoll { roll: vec![geo; 8], reroll: vec![DieFace::Omni; 2] };
        setup.seats[0].fixed_rolls = vec![fixed];
        let mut duel = started(&catalog, setup, 1);
        to_dice(&catalog, &mut duel);

        let rolls = Controller::ALL.map(|side| duel.field(side).dice.faces().to_vec());
        let reroll = Operation::Reroll { dice: vec![2, 5] };
        duel.apply(&catalog, Controller::A, reroll, T0).unwrap();

        assert_eq!(rolls[0], [geo; 8]);
        assert_ne!(rolls[1], [geo; 8]);
        let mut rerolled = vec![geo; 8];
        rerolled[..2].fill(DieFace::Omni);
        assert_eq!(duel.field(Controller::A).dice.faces(), rerolled);
    }

    #[test]
    fn a_reroll_updates_the_allowed_controllers_before_its_dice_reroll_pack() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = started(&catalog, setup(), 1);
        to_dice(&catalog, &mut duel);

        let reroll = Operation::Reroll { dice: vec![0] };
        let packs = duel.apply(&catalog, Controller::B, reroll, T0).unwrap();

        let update = Msg::UpdateController { allowed: vec![Controller::A] };
        assert_eq!(packs.len(), 2, "{packs:?}");
        assert_eq!(packs[0].action, ActionKind::SendMessage);
        assert_eq!(packs[0].msgs, [update]);
        assert_eq!(packs[1].action, ActionKind::Reroll);
        assert!(matches!(packs[1].msgs[..], [Msg::DiceReroll { .. }]));
    }

    #[test]
    fn a_reroll_after_a_cost_keeps_each_dies_slot() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = started(&catalog, setup(), 1);
        to_dice(&catalog, &mut duel);
        duel.fields[0].dice.remove(&[0]);
        let slots = duel.field(Controller::A).dice.slots().to_vec();

        let reroll = Operation::Reroll { dice: vec![0, 6] };
        let packs = duel.apply(&catalog, Controller::A, reroll, T0).unwrap();

        let dice = &duel.field(Controller::A).dice;
        let mut kept = dice.slots().to_vec();
        kept.sort_unstable();
        assert_eq!(kept, slots);
        let rerolled = msgs(&packs).into_iter().find_map(|msg| match msg {
            Msg::DiceReroll { selected, faces, .. } => Some((selected.clone(), faces.clone())),
            _ => None,
        });
        assert_eq!(rerolled, Some((vec![1, 7], dice.slot_faces())));
    }

    #[test]
    fn opening_hands_follow_the_rule_for_the_first_and_second_side() {
        let catalog = CardCatalog::for_tests().hands(3, 4, 10).build();
        let mut setup = setup();
        setup.first = FirstHand::Fixed(Controller::B);

        let duel = started(&catalog, setup, 3);

        assert_eq!(duel.field(Controller::B).hand.len(), 3);
        assert_eq!(duel.field(Controller::A).hand.len(), 4);
    }

    #[test]
    fn a_draw_past_the_hand_limit_removes_the_overflow() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        for _ in 0..4 {
            let guid = duel.add_card(CardId(330_001), Controller::A, Zone::Hand);
            duel.fields[0].hand.push(guid);
        }

        let deck = duel.field(Controller::A).deck.len();

        duel.apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();
        let packs = duel
            .apply(&catalog, Controller::B, Operation::Pass, T0)
            .unwrap();

        let field = duel.field(Controller::A);
        assert_eq!(field.hand.len(), 10);
        assert_eq!(field.deck.len(), deck - 2);
        let failed: Vec<CardGuid> = msgs(&packs)
            .into_iter()
            .find_map(|msg| match msg {
                Msg::MoveCard {
                    controller: Controller::A,
                    to: Zone::Hand,
                    cards,
                    failed,
                    ..
                } => {
                    assert_eq!(cards.len(), 2);
                    Some(failed.clone())
                }
                _ => None,
            })
            .unwrap();
        assert_eq!(failed.len(), 1);
        assert_eq!(duel.card(failed[0]).unwrap().zone, Zone::Removed);
        assert!(!field.hand.contains(&failed[0]));
    }

    #[test]
    fn the_end_phase_draws_alone_and_the_round_turns_in_its_own_phase_exit_pack() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        while duel.field(Controller::A).hand.len() < 10 {
            let guid = duel.add_card(CardId(330_001), Controller::A, Zone::Hand);
            duel.fields[0].hand.push(guid);
        }

        duel.apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();
        let packs = duel
            .apply(&catalog, Controller::B, Operation::Pass, T0)
            .unwrap();

        let kind = |msg: &Msg| {
            format!("{msg:?}")
                .split([' ', '{'])
                .next()
                .unwrap()
                .to_owned()
        };

        let shape: Vec<(ActionKind, Vec<String>)> = packs
            .iter()
            .map(|pack| (pack.action, pack.msgs.iter().map(kind).collect()))
            .collect();
        let end = shape
            .iter()
            .position(|(action, _)| *action == ActionKind::Draw)
            .unwrap();
        let draw = vec![
            "NewCard".to_owned(),
            "NewCard".to_owned(),
            "MoveCard".to_owned(),
        ];
        assert_eq!(
            shape[end..end + 3],
            [
                (ActionKind::Draw, draw.clone()),
                (ActionKind::Draw, draw),
                (ActionKind::PhaseExit, vec!["DuelDataChange".to_owned()]),
            ],
            "{shape:?}"
        );
        assert_eq!(shape[end + 3].0, ActionKind::NextPhase);
    }

    #[test]
    fn a_random_first_hand_follows_the_seed() {
        let catalog = CardCatalog::for_tests().build();
        let mut random = setup();
        random.first = FirstHand::Random;

        let firsts: BTreeSet<Controller> = (0..16)
            .map(|seed| started(&catalog, random.clone(), seed).current())
            .collect();
        let again = started(&catalog, random.clone(), 5).current();

        assert_eq!(firsts.len(), 2);
        assert_eq!(again, started(&catalog, random, 5).current());
    }

    #[test]
    fn redraw_returns_the_chosen_cards_and_draws_as_many() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = started(&catalog, setup(), 1);
        let returned: Vec<CardGuid> = duel.field(Controller::A).hand[..2].to_vec();

        let op = Operation::Redraw { cards: returned.clone() };
        duel.apply(&catalog, Controller::A, op, T0).unwrap();

        let field = duel.field(Controller::A);
        assert_eq!(field.hand.len(), 5);
        assert_eq!(field.deck.len(), 25);
        for guid in returned {
            let zone = duel.card(guid).unwrap().zone;
            assert!(zone == Zone::Deck || field.hand.contains(&guid));
        }

        assert!(duel.awaiting().waits_for(Controller::B));
        assert!(!duel.awaiting().waits_for(Controller::A));
    }

    #[test]
    fn redraw_never_brings_back_a_returned_card_id_while_others_remain() {
        let catalog = CardCatalog::for_tests().build();
        for seed in 0..32 {
            let mut duel = started(&catalog, setup(), seed);
            let returned: Vec<CardGuid> = duel.field(Controller::A).hand[..2].to_vec();
            let ids: BTreeSet<CardId> = returned.iter().map(|guid| duel.cards[guid].id).collect();

            let op = Operation::Redraw { cards: returned.clone() };
            duel.apply(&catalog, Controller::A, op, T0).unwrap();

            let hand = &duel.field(Controller::A).hand;
            let drawn: Vec<&CardGuid> = hand
                .iter()
                .filter(|guid| !returned.contains(guid))
                .collect();
            assert_eq!(hand.len(), 5, "seed {seed}");
            assert!(
                hand[3..]
                    .iter()
                    .all(|guid| !ids.contains(&duel.cards[guid].id)),
                "seed {seed}: {drawn:?}"
            );
        }
    }

    #[test]
    fn redraw_tops_up_with_returned_ids_when_nothing_else_is_left() {
        let catalog = CardCatalog::for_tests().build();
        for seed in 0..16 {
            let mut duel = started(&catalog, setup(), seed);
            let returned: Vec<CardGuid> = duel.field(Controller::A).hand[..2].to_vec();
            let ids: BTreeSet<CardId> = returned.iter().map(|guid| duel.cards[guid].id).collect();
            let other = duel.fields[0]
                .deck
                .iter()
                .copied()
                .find(|guid| !ids.contains(&duel.cards[guid].id))
                .unwrap();
            duel.fields[0]
                .deck
                .retain(|guid| *guid == other || ids.contains(&duel.cards[guid].id));

            let op = Operation::Redraw { cards: returned.clone() };
            duel.apply(&catalog, Controller::A, op, T0).unwrap();

            let hand = &duel.field(Controller::A).hand;
            assert!(hand[3..].contains(&other), "seed {seed}");
            assert!(
                ids.contains(&duel.cards[&hand[3]].id) || ids.contains(&duel.cards[&hand[4]].id)
            );
        }
    }

    #[test]
    fn main_ends_only_after_both_controllers_pass() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);

        duel.apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();

        assert_eq!(duel.phase(), Phase::Main);
        assert_eq!(duel.awaiting(), &Awaiting::Action { who: Controller::B });
        let packs = duel
            .apply(&catalog, Controller::B, Operation::Pass, T0)
            .unwrap();
        assert!(phase_changes(&packs).starts_with(&[Phase::End, Phase::Dice]));
        assert_eq!(duel.field(Controller::A).hand.len(), 7);
    }

    #[test]
    fn the_first_controller_to_pass_acts_first_next_round() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        crate::testing::give_omni(&mut duel, Controller::B, 8);
        let attack = Operation::Attack { skill: SkillId(11011), dice: vec![0, 1, 2] };

        duel.apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();
        duel.apply(&catalog, Controller::B, attack, T0).unwrap();
        duel.apply(&catalog, Controller::B, Operation::Pass, T0)
            .unwrap();
        for controller in Controller::ALL {
            let op = Operation::Reroll { dice: Vec::new() };
            duel.apply(&catalog, controller, op, T0).unwrap();
        }

        assert_eq!(duel.round(), 2);
        assert_eq!(duel.current(), Controller::A);
        assert_eq!(duel.awaiting(), &Awaiting::Action { who: Controller::A });
    }

    #[test]
    fn the_second_round_starts_with_whoever_passed_first() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        crate::testing::give_omni(&mut duel, Controller::A, 8);
        let switch = Operation::SelectOnStage {
            character: duel.field(Controller::A).characters[1],
            dice: vec![0],
        };

        duel.apply(&catalog, Controller::A, switch, T0).unwrap();
        duel.apply(&catalog, Controller::B, Operation::Pass, T0)
            .unwrap();
        duel.apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();

        assert_eq!(duel.current(), Controller::B);
    }

    #[test]
    fn the_duel_ends_without_a_winner_when_the_round_reaches_the_limit() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        assert_eq!(duel.round(), 1);

        for _ in 1..14 {
            pass_round(&catalog, &mut duel);
        }

        assert_eq!(duel.round(), 14);
        assert!(duel.outcome().is_none());
        duel.apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();
        let packs = duel
            .apply(&catalog, Controller::B, Operation::Pass, T0)
            .unwrap();

        let outcome = duel.outcome().unwrap();
        assert_eq!(outcome.winner, None);
        assert_eq!(outcome.reason, EndReason::RoundLimit);
        assert_eq!(outcome.rounds, 15);
        assert!(msgs(&packs).contains(&&Msg::DuelDataChange { round: 15 }));
        assert_eq!(
            packs.last().unwrap().msgs.last(),
            Some(&Msg::GameOver { winner: None, reason: EndReason::RoundLimit })
        );
        assert_eq!(duel.phase(), Phase::Fin);
    }

    #[test]
    fn a_last_round_ends_the_duel_after_that_round_s_end_phase() {
        let catalog = CardCatalog::for_tests().build();
        let mut setup = setup();
        setup.last_round = Some(2);
        let mut duel = started(&catalog, setup, 1);
        to_main(&catalog, &mut duel, [0, 0]);

        pass_round(&catalog, &mut duel);
        assert_eq!(duel.round(), 2);
        assert!(duel.outcome().is_none());
        pass_round(&catalog, &mut duel);

        let outcome = duel.outcome().unwrap();
        assert_eq!(outcome.winner, None);
        assert_eq!(outcome.reason, EndReason::RoundLimit);
        assert_eq!(duel.phase(), Phase::Fin);
    }

    #[test]
    fn timeouts_play_the_default_operation_of_each_phase() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = started(&catalog, timed(), 1);

        assert!(duel.tick(&catalog, DuelTime(999)).is_empty());
        duel.tick(&catalog, DuelTime(1000));
        assert!(matches!(duel.awaiting(), Awaiting::SelectOnStage { .. }));
        duel.tick(&catalog, DuelTime(2000));
        let first = duel.field(Controller::A).characters[0];
        assert_eq!(duel.field(Controller::A).active, Some(0));
        assert_eq!(duel.card(first).unwrap().zone, Zone::Character);
        assert!(matches!(duel.awaiting(), Awaiting::Reroll { .. }));
        duel.tick(&catalog, DuelTime(4000));
        assert_eq!(duel.awaiting(), &Awaiting::Action { who: Controller::A });
        duel.tick(&catalog, DuelTime(7000));
        assert_eq!(duel.awaiting(), &Awaiting::Action { who: Controller::B });
        duel.tick(&catalog, DuelTime(10_000));

        assert_eq!(duel.phase(), Phase::Dice);
        assert_eq!(duel.round(), 2);
    }

    #[test]
    fn tick_returns_each_default_operation_it_applied() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = started(&catalog, timed(), 1);

        let redraws = duel.tick(&catalog, DuelTime(2500));
        let choices = duel.tick(&catalog, DuelTime(3500));

        let ops = |applied: &[(Controller, Operation, Vec<Pack>)]| -> Vec<(Controller, Operation)> {
            applied
                .iter()
                .map(|(who, op, _)| (*who, op.clone()))
                .collect()
        };

        let keep = Operation::Redraw { cards: Vec::new() };
        assert_eq!(
            ops(&redraws),
            [(Controller::A, keep.clone()), (Controller::B, keep)]
        );
        let choose = |controller: Controller| Operation::SelectOnStage {
            character: duel.field(controller).characters[0],
            dice: Vec::new(),
        };

        assert_eq!(
            ops(&choices),
            [
                (Controller::A, choose(Controller::A)),
                (Controller::B, choose(Controller::B))
            ]
        );
        let timer = Msg::OpTimer {
            controller: Controller::B,
            phase: Phase::Dice,
            begin: DuelTime(3500),
            deadline: DuelTime(5500),
        };

        assert!(msgs(&choices[1].2).contains(&&timer));
    }

    #[test]
    fn an_overrun_drains_the_round_pool_for_the_next_wait() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = started(&catalog, timed(), 1);
        to_main(&catalog, &mut duel, [0, 0]);
        crate::testing::give_omni(&mut duel, Controller::A, 8);
        let card = duel.field(Controller::A).hand[0];

        let play = Operation::PlayCard {
            card,
            dice: vec![0],
            targets: Vec::new(),
            replace: None,
        };

        let packs = duel
            .apply(&catalog, Controller::A, play, DuelTime(2500))
            .unwrap();

        let timer = Msg::OpTimer {
            controller: Controller::A,
            phase: Phase::Main,
            begin: DuelTime(2500),
            deadline: DuelTime(4000),
        };

        assert!(msgs(&packs).contains(&&timer));
        assert!(duel.tick(&catalog, DuelTime(3999)).is_empty());
        assert_eq!(duel.tick(&catalog, DuelTime(4000)).len(), 1);
    }

    #[test]
    fn a_second_reroll_waits_on_what_is_left_of_the_pool() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = started(&catalog, timed(), 1);
        for controller in Controller::ALL {
            let op = Operation::Redraw { cards: Vec::new() };
            duel.apply(&catalog, controller, op, T0).unwrap();
        }

        for controller in Controller::ALL {
            let character = duel.field(controller).characters[0];
            let op = Operation::SelectOnStage { character, dice: Vec::new() };
            duel.apply(&catalog, controller, op, T0).unwrap();
        }

        if let Awaiting::Reroll { left, .. } = &mut duel.awaiting {
            *left = [2, 1];
        }

        let reroll = Operation::Reroll { dice: vec![0] };
        let packs = duel
            .apply(&catalog, Controller::A, reroll, DuelTime(1500))
            .unwrap();

        let timer = Msg::OpTimer {
            controller: Controller::A,
            phase: Phase::Dice,
            begin: DuelTime(1500),
            deadline: DuelTime(3000),
        };

        assert!(msgs(&packs).contains(&&timer));
    }

    #[test]
    fn a_side_done_with_a_shared_wait_gets_its_countdown_stopped() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = started(&catalog, timed(), 1);

        let keep = Operation::Redraw { cards: Vec::new() };
        let packs = duel
            .apply(&catalog, Controller::A, keep, DuelTime(500))
            .unwrap();

        let stop = Msg::OpTimer {
            controller: Controller::A,
            phase: Phase::Redraw,
            begin: DuelTime(0),
            deadline: DuelTime(0),
        };

        let update = Msg::UpdateController { allowed: vec![Controller::B] };
        assert_eq!(msgs(&packs), [&stop, &update]);
        let timers = duel.view(Controller::A).timers;
        assert_eq!(timers.len(), 1);
        assert_eq!(timers[0].controller, Controller::B);
    }

    #[test]
    fn a_surrender_stops_the_countdown_still_running_for_the_other_side() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = started(&catalog, timed(), 1);
        to_main(&catalog, &mut duel, [0, 0]);

        let packs = duel
            .apply(&catalog, Controller::B, Operation::Surrender, T0)
            .unwrap();

        let stop = Msg::OpTimer {
            controller: Controller::A,
            phase: Phase::Main,
            begin: DuelTime(0),
            deadline: DuelTime(0),
        };

        assert!(msgs(&packs).contains(&&stop), "{packs:?}");
    }

    #[test]
    fn the_operators_timers_override_the_rule_rows_own() {
        let catalog = CardCatalog::for_tests().rule_timers(60, 0, 60, 60).build();

        let mut duel = started(&catalog, timed(), 1);

        assert!(duel.tick(&catalog, DuelTime(999)).is_empty());
        duel.tick(&catalog, DuelTime(1000));
        assert!(matches!(duel.awaiting(), Awaiting::SelectOnStage { .. }));
    }

    #[test]
    fn without_operator_timers_the_rule_rows_own_time_the_duel() {
        let catalog = CardCatalog::for_tests().rule_timers(1, 0, 1, 2).build();

        let mut duel = started(&catalog, setup(), 1);

        assert!(duel.tick(&catalog, DuelTime(999)).is_empty());
        duel.tick(&catalog, DuelTime(1000));
        assert!(matches!(duel.awaiting(), Awaiting::SelectOnStage { .. }));
    }

    #[test]
    fn a_duel_without_timers_never_times_out() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = started(&catalog, setup(), 1);
        to_main(&catalog, &mut duel, [0, 0]);

        assert!(duel.tick(&catalog, DuelTime(u64::MAX)).is_empty());
    }

    #[test]
    fn the_end_phase_resolves_for_whoever_passed_first() {
        let hitting = r#""triggers": [{"point": "EndPhase", "then": [{"type": "Damage",
            "element": "Physical", "amount": 1, "target": "OpponentActive"}]}]"#;
        let catalog = with_card(
            CardCatalog::for_tests(),
            HITTING,
            GcgCardType::Summon,
            hitting,
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let summon = Place::Summon { side: Side::Own };
        let ours = create(&mut duel, &catalog, Controller::A, HITTING, summon);
        let theirs = create(&mut duel, &catalog, Controller::B, HITTING, summon);
        give_omni(&mut duel, Controller::A, 8);
        let switch = Operation::SelectOnStage {
            character: duel.field(Controller::A).characters[1],
            dice: vec![0],
        };

        duel.apply(&catalog, Controller::A, switch, T0).unwrap();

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
        assert_eq!(hits, [theirs, ours]);
    }

    #[test]
    fn round_counts_tick_down_on_the_current_sides_board_first() {
        let catalog =
            with_card(CardCatalog::for_tests(), HITTING, GcgCardType::OnStage, "").build();
        let mut duel = in_main(&catalog, [0, 0]);
        let combat = Place::CombatStatus { side: Side::Own };
        let theirs = create(&mut duel, &catalog, Controller::B, HITTING, combat);
        let ours = create(&mut duel, &catalog, Controller::A, HITTING, combat);
        for card in [theirs, ours] {
            let tokens = &mut duel.cards.get_mut(&card).unwrap().tokens;
            tokens.insert(TokenKey::ROUND_COUNT, 1);
        }

        let packs = pass_round(&catalog, &mut duel);

        let removed: Vec<CardGuid> = msgs(&packs)
            .into_iter()
            .filter_map(|msg| match msg {
                Msg::RemoveCards { cards, .. } => cards.first().copied(),
                _ => None,
            })
            .collect();
        assert_eq!(duel.current(), Controller::A);
        assert_eq!(removed, [ours, theirs]);
    }

    const PREPARING: u32 = 900_001;
    const WATCHING: u32 = 900_002;
    const FROZEN: u32 = 900_003;
    const SHIELDED: u32 = 900_004;
    /// `PREPARING` with its shield counted in its usages.
    const PREPARING_ON_USAGES: u32 = 900_005;
    const HITTING: u32 = 900_006;

    /// A 2-shield status preparing 11012 (Cryo 3), a combat status counting `AfterSkill`, a freeze.
    fn preparing_catalog() -> CardCatalog {
        let counting = r#""triggers": [{"point": "AfterSkill", "then": [{"type": "ChangeCardVar",
            "token": 100, "op": "Add", "value": 1}]}]"#;
        let catalog = with_card(CardCatalog::for_tests(), PREPARING, GcgCardType::State, "")
            .script(
                &format!("Test_{PREPARING}"),
                &format!(
                    r#"{{"name": "Test_{PREPARING}", "prepare": 11012,
                        "modifiers": [{{"type": "AddShield", "points": 2}}]}}"#
                ),
            );
        let catalog = with_card(catalog, WATCHING, GcgCardType::OnStage, counting);
        let catalog = with_card(catalog, PREPARING_ON_USAGES, GcgCardType::State, "").script(
            &format!("Test_{PREPARING_ON_USAGES}"),
            &format!(
                r#"{{"name": "Test_{PREPARING_ON_USAGES}", "prepare": 11012,
                    "modifiers": [{{"type": "AddShield", "token": 8, "points": 2}}]}}"#
            ),
        );

        let shielded = r#""modifiers": [{"type": "AddShield", "points": 2}]"#;
        let catalog = with_card(catalog, SHIELDED, GcgCardType::State, shielded);

        with_card(catalog, FROZEN, GcgCardType::State, "")
            .tags(FROZEN, &["GCG_TAG_FORBIDDEN_ATTACK"])
            .not_active(11012)
            .build()
    }

    const ON_ACTIVE: Place = Place::Status { on: Target::Active };

    #[test]
    fn a_prepared_skill_spends_its_sides_next_turn_and_its_card_leaves() {
        let catalog = preparing_catalog();
        let mut duel = in_main(&catalog, [0, 0]);
        let [a, b] = Controller::ALL.map(|side| duel.active(side).unwrap());
        let combat = Place::CombatStatus { side: Side::Own };
        let watching = create(&mut duel, &catalog, Controller::A, WATCHING, combat);
        let preparing = create(&mut duel, &catalog, Controller::A, PREPARING, ON_ACTIVE);
        duel.take_log();

        duel.hand_turn(&catalog);

        let packs = duel.take_log();
        let used = msgs(&packs).into_iter().any(|msg| {
            matches!(msg, Msg::UseSkill { card, skill } if *card == a && *skill == SkillId(11012))
        });

        assert!(used);
        assert_eq!(duel.character(b).unwrap().hp, 10 - 3);
        assert_eq!(duel.card(preparing).unwrap().zone, Zone::Removed);
        assert_eq!(duel.skill_uses(a, SkillId(11012)), 1);
        assert_eq!(
            duel.card(watching).unwrap().tokens.get(&TokenKey(100)),
            None
        );
        assert_eq!(duel.awaiting(), &Awaiting::Action { who: Controller::B });
    }

    #[test]
    fn a_character_that_cannot_attack_loses_its_preparation_and_acts() {
        let catalog = preparing_catalog();
        let mut duel = in_main(&catalog, [0, 0]);
        let b = duel.active(Controller::B).unwrap();
        create(&mut duel, &catalog, Controller::A, FROZEN, ON_ACTIVE);
        let preparing = create(&mut duel, &catalog, Controller::A, PREPARING, ON_ACTIVE);

        duel.hand_turn(&catalog);

        assert_eq!(duel.character(b).unwrap().hp, 10);
        assert_eq!(duel.card(preparing).unwrap().zone, Zone::Removed);
        assert_eq!(duel.awaiting(), &Awaiting::Action { who: Controller::A });
    }

    #[test]
    fn a_preparing_card_outlasts_its_emptied_shield_until_its_skill_is_used() {
        let catalog = preparing_catalog();
        let mut duel = in_main(&catalog, [0, 0]);
        let [a, b] = Controller::ALL.map(|side| duel.active(side).unwrap());
        let preparing = create(&mut duel, &catalog, Controller::A, PREPARING, ON_ACTIVE);
        let hit = Action::Damage(Damage {
            source: b,
            target: a,
            element: DamageElement::Physical,
            amount: 3,
            skill: SkillId(12011),
            from_seq: 0,
        });

        duel.resolve(&catalog, vec![hit]);
        let zone = duel.card(preparing).unwrap().zone;
        duel.hand_turn(&catalog);

        assert_eq!(zone, Zone::Modify);
        assert_eq!(duel.character(a).unwrap().hp, 10 - 1);
        assert_eq!(duel.character(b).unwrap().hp, 10 - 3);
        assert_eq!(duel.card(preparing).unwrap().zone, Zone::Removed);
    }

    #[test]
    fn a_preparing_card_outlasts_its_emptied_shield_counted_in_usages() {
        let catalog = preparing_catalog();
        let mut duel = in_main(&catalog, [0, 0]);
        let [a, b] = Controller::ALL.map(|side| duel.active(side).unwrap());
        let preparing = create(
            &mut duel,
            &catalog,
            Controller::A,
            PREPARING_ON_USAGES,
            ON_ACTIVE,
        );
        let hit = Action::Damage(Damage {
            source: b,
            target: a,
            element: DamageElement::Physical,
            amount: 3,
            skill: SkillId(12011),
            from_seq: 0,
        });

        duel.resolve(&catalog, vec![hit]);
        let card = duel.card(preparing).unwrap();
        let emptied = (card.zone, card.tokens[&TokenKey::LIFE]);
        duel.hand_turn(&catalog);

        assert_eq!(emptied, (Zone::Modify, 0));
        assert_eq!(duel.character(b).unwrap().hp, 10 - 3);
        assert_eq!(duel.card(preparing).unwrap().zone, Zone::Removed);
    }

    #[test]
    fn a_card_created_to_prepare_a_skill_keeps_its_emptied_shield_and_spends_the_turn() {
        let catalog = preparing_catalog();
        let mut duel = in_main(&catalog, [0, 0]);
        let [a, b] = Controller::ALL.map(|side| duel.active(side).unwrap());
        let shield = Effect::CreateCard {
            card: CardId(SHIELDED),
            place: ON_ACTIVE,
            max_stack: None,
            duration: None,
            counter: None,
            one_per_side: false,
            usage: None,
            shield: None,
            prepare: Some(SkillId(11012)),
        };

        run(&mut duel, &catalog, a, shield);
        let preparing = CardGuid::new(duel.next_guid - 1).unwrap();
        let hit = Action::Damage(Damage {
            source: b,
            target: a,
            element: DamageElement::Physical,
            amount: 3,
            skill: SkillId(12011),
            from_seq: 0,
        });

        duel.resolve(&catalog, vec![hit]);
        let zone = duel.card(preparing).unwrap().zone;
        duel.hand_turn(&catalog);

        assert_eq!(zone, Zone::Modify);
        assert_eq!(duel.character(b).unwrap().hp, 10 - 3);
        assert_eq!(duel.card(preparing).unwrap().zone, Zone::Removed);
        assert_eq!(duel.awaiting(), &Awaiting::Action { who: Controller::B });
    }

    fn cost(items: &[(CostKind, u8)]) -> Cost {
        Cost(
            items
                .iter()
                .map(|&(kind, count)| CostItem { kind, count })
                .collect(),
        )
    }

    #[test]
    fn a_turn_opens_with_both_sides_costs_after_its_controller_update() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);

        let packs = duel
            .apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();

        let last = packs.last().unwrap();
        assert_eq!(last.action, ActionKind::NotifyCost);
        let revises: Vec<(Controller, &CostRevise)> = last
            .msgs
            .iter()
            .filter_map(|msg| match msg {
                Msg::CostRevise { controller, revise: Some(revise) } => Some((*controller, revise)),
                _ => None,
            })
            .collect();
        assert_eq!(revises.len(), 2, "{last:?}");
        let (who, revise) = revises[1];
        let ice = Element::Cryo;
        let characters = &duel.field(Controller::B).characters;
        assert_eq!(who, Controller::B);
        assert!(revise.can_attack);
        assert_eq!(
            revise.skills,
            [
                (
                    SkillId(11011),
                    cost(&[(CostKind::Element(ice), 1), (CostKind::Unaligned, 2)])
                ),
                (SkillId(11012), cost(&[(CostKind::Element(ice), 3)])),
                (
                    SkillId(11013),
                    cost(&[(CostKind::Element(ice), 3), (CostKind::Energy, 2)])
                ),
            ]
        );
        let switch = cost(&[(CostKind::Unaligned, 1)]);
        assert_eq!(
            revise.switches,
            [(characters[1], switch.clone()), (characters[2], switch)]
        );
    }

    #[test]
    fn electric_shock_pierces_its_owners_highest_hp_character_by_its_stacks_after_the_end_phase() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        let foes = duel.field(Controller::B).characters.clone();
        for (character, hp) in own.iter().zip([5, 8, 8]) {
            duel.character_mut(*character).unwrap().hp = hp;
        }

        let hand = duel.field(Controller::A).hand.clone();
        let theirs = duel.field(Controller::B).hand[0];
        for (card, stacks) in [(hand[0], 2), (hand[1], 1), (theirs, 1)] {
            duel.cards
                .get_mut(&card)
                .unwrap()
                .marks
                .insert(CardMark::ElectricShock, stacks);
        }

        pass_round(&catalog, &mut duel);

        let hp = |characters: &[CardGuid]| -> Vec<u32> {
            characters
                .iter()
                .map(|guid| duel.character(*guid).unwrap().hp)
                .collect()
        };

        assert_eq!(hp(&own), [5, 6, 7]);
        assert_eq!(hp(&foes), [9, 10, 10]);
    }

    #[test]
    fn a_cost_revise_names_usable_skills_hand_card_costs_and_tuning_faces() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let hand = duel.field(Controller::A).hand.clone();
        duel.cards
            .get_mut(&hand[0])
            .unwrap()
            .marks
            .insert(CardMark::Untunable, 1);

        let revise = duel.cost_revise(&catalog, Controller::A);

        assert_eq!(
            revise.usable_skills,
            [SkillId(11011), SkillId(11012), SkillId(11013)]
        );
        let unaligned = cost(&[(CostKind::Unaligned, 1)]);
        let cards: Vec<(CardGuid, Cost)> =
            hand.iter().map(|&card| (card, unaligned.clone())).collect();
        assert_eq!(revise.cards, cards);
        let mut ids: Vec<CardId> = Vec::new();
        for card in &hand {
            let id = duel.cards[card].id;
            if !ids.contains(&id) {
                ids.push(id);
            }
        }

        assert_eq!(revise.usable_cards, ids);
        let ice = DieFace::Of(Element::Cryo);
        let tunes: Vec<(CardGuid, DieFace)> = hand[1..].iter().map(|&card| (card, ice)).collect();
        assert_eq!(revise.tunes, tunes);
    }

    #[test]
    fn a_cost_revise_lists_a_burst_short_of_fighting_spirit_for_the_client_to_refuse() {
        let burst_cost = [
            (CostKind::Element(Element::Cryo), 3),
            (CostKind::SpecialEnergy, 3),
        ];
        let catalog = CardCatalog::for_tests()
            .skill(
                11013,
                "Effect_Damage_Ice_5",
                SkillTag::Burst,
                &burst_cost,
                0,
            )
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let active = duel.active(Controller::A).unwrap();
        let tokens = &mut duel.cards.get_mut(&active).unwrap().tokens;
        tokens.insert(TokenKey::SPECIAL_ENERGY, 1);

        let revise = duel.cost_revise(&catalog, Controller::A);

        assert!(revise.usable_skills.contains(&SkillId(11013)));
    }

    #[test]
    fn a_card_preparing_a_normal_attack_spends_the_turn_on_its_holders_normal_attack() {
        let catalog = with_card(
            CardCatalog::for_tests(),
            PREPARING,
            GcgCardType::State,
            r#""prepare_normal_attack": true"#,
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let [a, b] = Controller::ALL.map(|side| duel.active(side).unwrap());
        let preparing = create(&mut duel, &catalog, Controller::A, PREPARING, ON_ACTIVE);
        duel.take_log();

        duel.hand_turn(&catalog);

        assert_eq!(duel.skill_uses(a, SkillId(11011)), 1);
        assert_eq!(duel.character(b).unwrap().hp, 10 - 2);
        assert_eq!(duel.card(preparing).unwrap().zone, Zone::Removed);
        assert_eq!(duel.awaiting(), &Awaiting::Action { who: Controller::B });
    }
}
