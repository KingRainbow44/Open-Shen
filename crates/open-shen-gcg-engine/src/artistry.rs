//! Automatic Artistry (Heated Battle Mode `ABC`, game `PVE_ABC`): its stats and its turns.

use std::iter;

use tracing::warn;

use crate::catalog::{AttackDamage, AttackReach, CardCatalog, SkillTag};
use crate::damage::Damage;
use crate::error::OpError;
use crate::ids::{CardGuid, Controller, SkillId, TokenKey};
use crate::output::{ActionKind, Msg, Reason};
use crate::phase::{Awaiting, Phase, both};
use crate::resolve::Action;
use crate::script::TriggerPoint;
use crate::state::{Duel, EndReason, Life};
use crate::trigger::Event;

/// Turns one battle plays before it ends as a draw (agent: rule 3's unnamed 500).
pub(crate) const AUTO_ACTIONS_MAX: u32 = 500;

impl Duel {
    /// `start` once the first hand is known: no hands or dice, straight to the preparation.
    pub(crate) fn start_automatic(&mut self) {
        self.change_phase_in_pack(Phase::AutoBattleStart, Vec::new());
        self.emit(Msg::DuelDataChange { round: self.round });
        for controller in Controller::ALL {
            let count = self.fields[controller.index()].discover_refreshes;
            if count > 0 {
                self.emit(Msg::DiscoverRefreshCount { controller, count });
            }
        }

        self.open_pack(ActionKind::NextPhase, None);
        self.change_phase_in_pack(Phase::AutoBattlePreMain, Controller::ALL.to_vec());
        self.set_clocks(|timers| timers.round_bonus_ms);
        self.wait(Awaiting::Prep { who: both() });
    }

    /// Op 3: `characters` is `who`'s character zone in its new order.
    pub(crate) fn reorder(
        &mut self,
        who: Controller,
        characters: Vec<CardGuid>,
    ) -> Result<(), OpError> {
        let mut given = characters.clone();
        given.sort();
        let mut held = self.fields[who.index()].characters.clone();
        held.sort();
        if given != held {
            return Err(OpError::BadOrder);
        }

        self.open_pack(ActionKind::SendMessage, Some(who));
        self.fields[who.index()].characters.clone_from(&characters);
        self.emit(Msg::CharacterOrder {
            controller: who,
            characters,
        });

        Ok(())
    }

    /// `who` starts the battle; it begins once both sides have.
    pub(crate) fn ready(&mut self, catalog: &CardCatalog, who: Controller) {
        self.done_waiting(who);
        if !self.awaiting.waits_for(who.other()) {
            self.enter_battle(catalog);
        }
    }

    /// Each side's leftmost living character goes on stage and the first side's turn opens.
    fn enter_battle(&mut self, catalog: &CardCatalog) {
        self.open_pack(ActionKind::NextPhase, None);
        self.change_phase_in_pack(Phase::AutoBattleMain, Vec::new());
        self.open_pack(ActionKind::SelectOnStage, None);
        for controller in Controller::ALL {
            let Some(slot) = self.leftmost_living(controller) else {
                continue;
            };
            let field = &mut self.fields[controller.index()];
            field.active = Some(slot);
            let card = field.characters[slot];
            self.emit(Msg::SelectOnStage {
                controller,
                card,
                reason: Reason::InitOnStage,
            });
        }
        self.recalculate(catalog);
        self.auto_next = [0; 2];
        self.auto_actions = 0;
        self.current = self.first;
        for card in self.cards.values_mut() {
            card.round_uses.clear();
        }

        if self.run_triggers(catalog, self.added_characters()) && self.outcome.is_some() {
            return;
        }
        if self.run_phase_triggers(catalog, TriggerPoint::RoundStart) && self.outcome.is_some() {
            return;
        }
        self.hand_turn(catalog);
    }

    /// What the client shows of each side's stats, written again where they changed.
    fn recalculate(&mut self, catalog: &CardCatalog) {
        self.write_attacks(catalog);
        self.write_masteries(catalog);
    }

    /// Official `GCG_REASON_ABC_RECALCULATE`: each living character's ATK as the client shows it.
    fn write_attacks(&mut self, catalog: &CardCatalog) {
        for controller in Controller::ALL {
            for character in self.living_in_order(controller) {
                let attack = self.attack_of(catalog, character);
                let tokens = &mut self.cards.get_mut(&character).expect("on the field").tokens;
                let before = tokens
                    .insert(TokenKey::ABC_ATK, number(attack))
                    .unwrap_or(0);
                let before = u32::try_from(before).unwrap_or(0);
                if before != attack {
                    self.emit_token(
                        character,
                        TokenKey::ABC_ATK,
                        before,
                        attack,
                        Reason::AbcRecalculate,
                    );
                }
            }
        }
    }

    /// Sends each side's Elemental Mastery that moved since the client was last told it.
    fn write_masteries(&mut self, catalog: &CardCatalog) {
        for controller in Controller::ALL {
            let value = u32::try_from(self.mastery_of(catalog, controller)).unwrap_or(0);
            if self.sent_mastery[controller.index()] == value {
                continue;
            }

            self.sent_mastery[controller.index()] = value;
            self.emit(Msg::ElementMasteryChange { controller, value });
        }
    }

    /// Each side whose active character fell takes its leftmost living one, no choice offered.
    pub(crate) fn replace_fallen(&mut self, catalog: &CardCatalog) {
        for side in self.die_queue.clone() {
            if self.outcome.is_some() {
                return;
            }
            // A turn handed on by an earlier replacement may have replaced this side already.
            if !self.die_queue.contains(&side) {
                continue;
            }
            let Some(slot) = self.leftmost_living(side) else {
                self.drop_fallen(catalog, side);
                continue;
            };
            let character = self.fields[side.index()].characters[slot];
            if let Err(error) = self.choose_after_defeat(catalog, side, character, &[]) {
                warn!("automatic replacement of {side:?}'s fallen character refused: {error}");
                self.drop_fallen(catalog, side);
            }
        }
    }

    /// Gives up on replacing `side`, handing the turn on as `choose_after_defeat` would.
    fn drop_fallen(&mut self, catalog: &CardCatalog, side: Controller) {
        self.die_queue.retain(|queued| *queued != side);
        if self.die_queue.is_empty() {
            self.hand_turn(catalog);
        }
    }

    /// Plays every owed automatic turn, until one waits on a player or the battle ends.
    pub(crate) fn play_automatic_turns(&mut self, catalog: &CardCatalog) {
        if !self.auto_due {
            return;
        }

        while self.auto_due && self.outcome.is_none() {
            self.auto_due = false;
            if self.auto_actions >= AUTO_ACTIONS_MAX {
                self.finish(None, EndReason::RoundLimit);
                return;
            }
            self.auto_actions += 1;
            self.recalculate(catalog);
            self.auto_turn(catalog);
        }

        if self.outcome.is_none() {
            self.recalculate(catalog);
        }
    }

    /// `current`'s next living character, left to right after its last actor, takes the turn.
    fn auto_turn(&mut self, catalog: &CardCatalog) {
        let side = self.current;
        let Some(slot) = self.next_actor(side) else {
            return self.skip_turn(catalog, side);
        };
        self.auto_next[side.index()] = slot + 1;

        let actor = self.fields[side.index()].characters[slot];
        if self.active(side) != Some(actor) {
            self.auto_switch(catalog, side, slot);
            if self.outcome.is_some() {
                return;
            }
        }
        if self.active(side) != Some(actor) {
            return self.skip_turn(catalog, side);
        }

        for skill in self.auto_skills(catalog, actor) {
            if self.attack(catalog, side, skill, &[]).is_ok() {
                return;
            }
        }
        self.skip_turn(catalog, side);
    }

    /// The Burst first, then the rest of the row in order: what an automatic turn tries.
    fn auto_skills(&self, catalog: &CardCatalog, actor: CardGuid) -> Vec<SkillId> {
        let Some(def) = catalog.character(self.cards[&actor].id) else {
            return Vec::new();
        };
        let is_burst = |skill: &SkillId| {
            catalog
                .skill(*skill)
                .is_some_and(|def| def.tag == Some(SkillTag::Burst))
        };
        let bursts = def.skills.iter().copied().filter(is_burst);
        let rest = def.skills.iter().copied().filter(|skill| !is_burst(skill));

        bursts.chain(rest).collect()
    }

    /// The side's actor has nothing it can use: the turn goes to the other side.
    fn skip_turn(&mut self, catalog: &CardCatalog, side: Controller) {
        self.current = side.other();
        self.hand_turn(catalog);
    }

    /// A free switch to the actor, as `switch` without its cost or its end of turn.
    fn auto_switch(&mut self, catalog: &CardCatalog, side: Controller, slot: usize) {
        let from = self.active(side);
        let field = &mut self.fields[side.index()];
        field.active = Some(slot);
        let character = field.characters[slot];
        field.round_vars.switched_in.insert(character);

        self.open_pack(ActionKind::SelectOnStage, Some(side));
        self.emit(Msg::SelectOnStage {
            controller: side,
            card: character,
            reason: Reason::SelectOnStage,
        });
        let switched = Event {
            character: Some(character),
            from,
            ..Event::at(TriggerPoint::AfterSwitch, side)
        };
        self.resolve(catalog, vec![Action::Fire(switched)]);
    }

    /// The side's first living slot from its cursor on, wrapping.
    fn next_actor(&self, side: Controller) -> Option<usize> {
        let characters = &self.fields[side.index()].characters;
        let count = characters.len();
        let from = self.auto_next[side.index()];

        (0..count)
            .map(|step| (from + step) % count)
            .find(|slot| self.life(characters[*slot]) == Some(Life::Alive))
    }

    fn leftmost_living(&self, side: Controller) -> Option<usize> {
        let characters = &self.fields[side.index()].characters;

        characters
            .iter()
            .position(|guid| self.life(*guid) == Some(Life::Alive))
    }

    /// A character's ATK: its card's and attachments' base and bonus less their decrease.
    pub(crate) fn attack_of(&self, catalog: &CardCatalog, character: CardGuid) -> u32 {
        let Some(state) = self.character(character) else {
            return 0;
        };

        let mut total = 0_i32;
        for card in iter::once(character).chain(state.attachments.iter().copied()) {
            let held = |key| self.abc_token(catalog, card, key);
            // Frostbite keeps its stacks in `LIFE` and lowers ATK by one a stack.
            let stacks = self.cards[&card].tokens.get(&TokenKey::LIFE).copied();
            let down = held(TokenKey::ABC_ATK_DOWN).saturating_mul(stacks.unwrap_or(1).max(1));
            let gain = held(TokenKey::ABC_ATK_BASE).saturating_add(held(TokenKey::ABC_ATK_ADD));
            total = total.saturating_add(gain).saturating_sub(down);
        }

        u32::try_from(total).unwrap_or(0)
    }

    /// A side's Elemental Mastery: its cards' raises less their cuts, floored at 0.
    pub(crate) fn mastery_of(&self, catalog: &CardCatalog, side: Controller) -> i32 {
        let mut total = 0_i32;
        for card in self.board(side) {
            if self.owner(card) != side {
                continue;
            }
            let held = |key| self.abc_token(catalog, card, key);
            let net = held(TokenKey::ABC_ELEMENT_MASTERY_ADD)
                .saturating_sub(held(TokenKey::ABC_ELEMENT_MASTERY_DOWN));
            total = total.saturating_add(net);
        }

        total.max(0)
    }

    /// An `Effect_ABC_Damage*` skill's hits: the user's ATK to the active foe or to every foe.
    pub(crate) fn attack_hits(
        &self,
        catalog: &CardCatalog,
        source: CardGuid,
        skill: SkillId,
        from_seq: u32,
        attack: AttackDamage,
    ) -> Vec<Action> {
        let foe = self.owner(source).other();
        let targets = match attack.reach {
            AttackReach::OpponentActive => self.active(foe).into_iter().collect(),
            AttackReach::Opponents => self.living_in_order(foe),
        };
        let amount = self.attack_of(catalog, source);

        targets
            .into_iter()
            .map(|target| {
                Action::Damage(Damage {
                    source,
                    target,
                    element: attack.element,
                    amount,
                    skill,
                    from_seq,
                })
            })
            .collect()
    }

    /// `side`'s living characters, left to right.
    fn living_in_order(&self, side: Controller) -> Vec<CardGuid> {
        let characters = self.fields[side.index()].characters.iter().copied();

        characters
            .filter(|guid| self.life(*guid) == Some(Life::Alive))
            .collect()
    }

    /// The card's own value of `key`, else its row's.
    fn abc_token(&self, catalog: &CardCatalog, card: CardGuid, key: TokenKey) -> i32 {
        let state = &self.cards[&card];
        if let Some(value) = state.tokens.get(&key) {
            return *value;
        }

        let row = match state.character {
            Some(_) => catalog.character(state.id).map(|def| &def.starting_tokens),
            None => catalog.card(state.id).map(|def| &def.abc_tokens),
        };
        row.and_then(|tokens| tokens.get(&key))
            .copied()
            .unwrap_or(0)
    }
}

fn number(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_resources::GcgCardType;

    use super::AUTO_ACTIONS_MAX;
    use crate::catalog::{CardCatalog, SkillTag};
    use crate::dice::Element;
    use crate::error::OpError;
    use crate::ids::{CardGuid, Controller, SkillId, TokenKey};
    use crate::ops::Operation;
    use crate::output::{Msg, Pack, Reason};
    use crate::phase::{Awaiting, Phase, both};
    use crate::script::{Place, Target};
    use crate::setup::DuelSetup;
    use crate::state::{Duel, EndReason, Life};
    use crate::testing::{T0, TestCatalog, create, in_main, msgs, set_hp, setup};

    const WEAPON: u32 = 900_001;
    const ARTIFACT: u32 = 900_002;
    const FROSTBITE: u32 = 150;
    const ATK_BASE: &str = "GCG_TOKEN_ABC_ATK_BASE";
    const ON_ACTIVE: Place = Place::Status { on: Target::Active };

    /// Character 1101 at ATK 3, a weapon of 2 and a Frostbite of 1 a stack.
    fn armed() -> TestCatalog {
        CardCatalog::for_tests()
            .card(WEAPON, GcgCardType::Modify, &[], &[])
            .card(FROSTBITE, GcgCardType::State, &[], &[])
            .row_tokens(1101, &[(ATK_BASE, 3)])
            .row_tokens(WEAPON, &[(ATK_BASE, 2)])
            .row_tokens(FROSTBITE, &[("GCG_TOKEN_ABC_ATK_DOWN", 1)])
    }

    fn tokens_of(duel: &mut Duel, card: CardGuid) -> &mut BTreeMap<TokenKey, i32> {
        &mut duel.cards.get_mut(&card).unwrap().tokens
    }

    fn hp_of(duel: &Duel, characters: &[CardGuid]) -> Vec<u32> {
        let hp = |guid: &CardGuid| duel.character(*guid).unwrap().hp;

        characters.iter().map(hp).collect()
    }

    #[test]
    fn a_character_starts_with_its_rows_automatic_artistry_tokens() {
        let catalog = armed().build();
        let duel = in_main(&catalog, [0, 0]);

        let a = duel.active(Controller::A).unwrap();

        let tokens = &duel.card(a).unwrap().tokens;
        assert_eq!(tokens.get(&TokenKey::ABC_ATK_BASE), Some(&3));
    }

    #[test]
    fn attack_sums_the_character_and_its_equipment_less_frostbite_per_stack() {
        let catalog = armed().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        assert_eq!(duel.attack_of(&catalog, a), 3);

        create(&mut duel, &catalog, Controller::A, WEAPON, ON_ACTIVE);
        assert_eq!(duel.attack_of(&catalog, a), 5);

        let frostbite = create(&mut duel, &catalog, Controller::A, FROSTBITE, ON_ACTIVE);
        tokens_of(&mut duel, frostbite).insert(TokenKey::LIFE, 2);
        assert_eq!(duel.attack_of(&catalog, a), 3);

        tokens_of(&mut duel, frostbite).insert(TokenKey::LIFE, 9);
        assert_eq!(duel.attack_of(&catalog, a), 0);
    }

    #[test]
    fn a_live_token_overrides_the_rows_value() {
        let catalog = armed().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();

        tokens_of(&mut duel, a).insert(TokenKey::ABC_ATK_ADD, 4);
        tokens_of(&mut duel, a).insert(TokenKey::ABC_ATK_BASE, 1);

        assert_eq!(duel.attack_of(&catalog, a), 5);
    }

    #[test]
    fn an_abc_damage_skill_deals_its_users_attack_and_the_all_one_hits_every_opponent() {
        let catalog = armed()
            .skill(11011, "Effect_ABC_Damage_Ice", SkillTag::Normal, &[], 1)
            .skill(
                11012,
                "Effect_ABC_DamageAll_Physic",
                SkillTag::Elemental,
                &[],
                1,
            )
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let foes = duel.field(Controller::B).characters.clone();
        let attack = |skill| Operation::Attack {
            skill: SkillId(skill),
            dice: Vec::new(),
        };

        duel.apply(&catalog, Controller::A, attack(11011), T0)
            .unwrap();
        let aura = duel.character(foes[0]).unwrap().aura.elements().to_vec();
        assert_eq!(hp_of(&duel, &foes), [7, 10, 10]);
        assert_eq!(aura, [Element::Cryo]);

        duel.apply(&catalog, Controller::B, Operation::Pass, T0)
            .unwrap();
        duel.apply(&catalog, Controller::A, attack(11012), T0)
            .unwrap();
        assert_eq!(hp_of(&duel, &foes), [4, 7, 7]);
    }

    /// Both standard decks as an Automatic Artistry duel with one refresh each, A first.
    fn automatic() -> DuelSetup {
        let mut setup = setup();
        setup.mode.automatic = true;
        setup.mode.discover_refreshes = 1;

        setup
    }

    fn prepared(catalog: &CardCatalog) -> (Duel, Vec<Pack>) {
        let mut duel = Duel::new(catalog, automatic(), 1).unwrap();
        let packs = duel.start(catalog, T0);

        (duel, packs)
    }

    /// Both sides pass the preparation; the battle plays out in the second pass.
    fn battle(catalog: &CardCatalog, duel: &mut Duel) -> Vec<Pack> {
        let mut packs = duel
            .apply(catalog, Controller::A, Operation::Pass, T0)
            .unwrap();
        packs.extend(
            duel.apply(catalog, Controller::B, Operation::Pass, T0)
                .unwrap(),
        );

        packs
    }

    /// Each character skill used, by its user, in order.
    fn skills_used(packs: &[Pack]) -> Vec<(CardGuid, SkillId)> {
        let own = |skill: &SkillId| matches!(skill.0 / 10, 1101 | 1201 | 1301);

        msgs(packs)
            .into_iter()
            .filter_map(|msg| match msg {
                Msg::UseSkill { card, skill } if own(skill) => Some((*card, *skill)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn an_automatic_duel_opens_its_preparation_with_no_hand_or_dice() {
        let catalog = CardCatalog::for_tests().build();

        let (duel, packs) = prepared(&catalog);

        assert_eq!(duel.phase(), Phase::AutoBattlePreMain);
        assert_eq!(duel.awaiting(), &Awaiting::Prep { who: both() });
        for side in Controller::ALL {
            assert!(duel.field(side).hand.is_empty());
            assert!(duel.field(side).dice.is_empty());
            assert_eq!(duel.field(side).discover_refreshes, 1);
            let count = Msg::DiscoverRefreshCount {
                controller: side,
                count: 1,
            };
            assert!(msgs(&packs).contains(&&count));
        }
        let opened = msgs(&packs).into_iter().any(|msg| {
            matches!(
                msg,
                Msg::PhaseChange {
                    after: Phase::AutoBattleStart,
                    ..
                }
            )
        });
        assert!(opened);
        assert_eq!(duel.default_operation(Controller::A), Operation::Pass);
    }

    #[test]
    fn the_preparation_reorders_a_side_and_refuses_a_list_that_is_not_its_zone() {
        let catalog = CardCatalog::for_tests().build();
        let (mut duel, _) = prepared(&catalog);
        let own = duel.field(Controller::A).characters.clone();
        let foe = duel.field(Controller::B).characters[0];
        let reorder = |characters: Vec<CardGuid>| Operation::ChangeCharacterIndex { characters };

        let order = vec![own[2], own[0], own[1]];
        let packs = duel
            .apply(&catalog, Controller::A, reorder(order.clone()), T0)
            .unwrap();

        assert_eq!(duel.field(Controller::A).characters, order);
        let sent = Msg::CharacterOrder {
            controller: Controller::A,
            characters: order.clone(),
        };
        assert!(msgs(&packs).contains(&&sent));
        assert!(duel.awaiting().waits_for(Controller::A));
        for bad in [
            vec![own[0], own[1]],
            vec![own[0], own[0], own[1]],
            vec![own[0], own[1], foe],
        ] {
            let refused = duel.apply(&catalog, Controller::A, reorder(bad), T0);
            assert_eq!(refused.unwrap_err(), OpError::BadOrder);
        }
        assert_eq!(duel.field(Controller::A).characters, order);
    }

    #[test]
    fn both_passes_start_a_battle_whose_sides_take_turns_left_to_right_until_one_falls() {
        let catalog = CardCatalog::for_tests().build();
        let (mut duel, _) = prepared(&catalog);
        let a = duel.field(Controller::A).characters.clone();
        let b = duel.field(Controller::B).characters.clone();

        let after_a = duel
            .apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();
        assert!(skills_used(&after_a).is_empty());
        assert_eq!(
            duel.awaiting(),
            &Awaiting::Prep {
                who: [Controller::B].into()
            }
        );
        let packs = duel
            .apply(&catalog, Controller::B, Operation::Pass, T0)
            .unwrap();

        let users: Vec<CardGuid> = skills_used(&packs)
            .into_iter()
            .map(|(user, _)| user)
            .collect();
        assert_eq!(users[..6], [a[0], b[0], a[1], b[1], a[2], b[2]]);
        let outcome = duel.outcome().unwrap();
        assert_eq!(outcome.reason, EndReason::Defeated);
        assert!(outcome.winner.is_some());
        let battle = msgs(&packs).into_iter().any(|msg| {
            matches!(msg, Msg::PhaseChange { after: Phase::AutoBattleMain, allowed, .. }
                if allowed.is_empty())
        });
        assert!(battle);
    }

    #[test]
    fn a_character_with_full_energy_uses_its_burst_else_its_first_other_skill() {
        let catalog = CardCatalog::for_tests().build();
        let (mut duel, _) = prepared(&catalog);
        let a = duel.field(Controller::A).characters.clone();
        let b = duel.field(Controller::B).characters.clone();
        duel.character_mut(a[0]).unwrap().energy = 2;

        let packs = battle(&catalog, &mut duel);

        let used = skills_used(&packs);
        assert_eq!(used[0], (a[0], SkillId(11013)));
        assert_eq!(used[1], (b[0], SkillId(11011)));
    }

    #[test]
    fn a_fallen_active_character_gives_way_to_the_leftmost_living_one_without_a_wait() {
        let catalog = CardCatalog::for_tests().build();
        let (mut duel, _) = prepared(&catalog);
        let b = duel.field(Controller::B).characters.clone();
        set_hp(&mut duel, b[0], 0);
        duel.character_mut(b[0]).unwrap().life = Life::Alive;
        duel.character_mut(b[0]).unwrap().hp = 1;

        let packs = battle(&catalog, &mut duel);

        let replaced = Msg::SelectOnStage {
            controller: Controller::B,
            card: b[1],
            reason: Reason::DieOnStage,
        };
        assert!(msgs(&packs).contains(&&replaced));
        assert_eq!(skills_used(&packs)[1].0, b[1]);
        assert!(duel.outcome().is_some());
    }

    #[test]
    fn a_side_that_cannot_be_replaced_still_hands_the_turn_on() {
        let catalog = CardCatalog::for_tests().build();
        let (mut duel, _) = prepared(&catalog);
        for guid in duel.field(Controller::B).characters.clone() {
            duel.character_mut(guid).unwrap().life = Life::Defeated;
        }
        duel.die_queue = vec![Controller::B];

        duel.replace_fallen(&catalog);

        assert!(duel.die_queue.is_empty());
        assert!(duel.auto_due);
    }

    #[test]
    fn a_battle_past_its_action_cap_ends_in_a_draw() {
        let catalog = CardCatalog::for_tests().build();
        let mut setup = automatic();
        for seat in &mut setup.seats {
            seat.hp_override = vec![5000; 3];
        }
        let mut duel = Duel::new(&catalog, setup, 1).unwrap();
        duel.start(&catalog, T0);

        battle(&catalog, &mut duel);

        let outcome = duel.outcome().unwrap();
        assert_eq!(outcome.winner, None);
        assert_eq!(outcome.reason, EndReason::RoundLimit);
        assert_eq!(duel.auto_actions, AUTO_ACTIONS_MAX);
    }

    #[test]
    fn the_battle_start_writes_each_characters_attack_for_the_client() {
        let catalog = armed().build();
        let (mut duel, _) = prepared(&catalog);
        let a = duel.field(Controller::A).characters[0];

        let packs = battle(&catalog, &mut duel);

        let written = Msg::TokenChange {
            card: a,
            token: TokenKey::ABC_ATK,
            before: 0,
            after: 3,
            reason: Reason::AbcRecalculate,
        };
        assert!(msgs(&packs).contains(&&written));
    }

    #[test]
    fn an_attack_change_during_the_battle_is_written_again_after_the_turn() {
        let arm = r#"{"name": "Test_Arm", "on_use": [
            {"type": "CreateCard", "card": 900001,
                "place": {"type": "Status", "on": "Character"}}]}"#;
        let catalog = armed()
            .skill(11011, "Test_Arm", SkillTag::Normal, &[], 1)
            .script("Test_Arm", arm)
            .build();
        let (mut duel, _) = prepared(&catalog);
        let a = duel.field(Controller::A).characters[0];

        let packs = battle(&catalog, &mut duel);

        let rewritten = Msg::TokenChange {
            card: a,
            token: TokenKey::ABC_ATK,
            before: 3,
            after: 5,
            reason: Reason::AbcRecalculate,
        };
        assert!(msgs(&packs).contains(&&rewritten));
    }

    /// Each Elemental Mastery `side` was sent, in order.
    fn masteries_sent(packs: &[Pack], side: Controller) -> Vec<u32> {
        msgs(packs)
            .into_iter()
            .filter_map(|msg| match msg {
                Msg::ElementMasteryChange { controller, value } if *controller == side => {
                    Some(*value)
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_battle_start_sends_a_sides_mastery_that_is_not_zero() {
        let catalog = CardCatalog::for_tests().build();
        let (mut duel, _) = prepared(&catalog);
        let a = duel.field(Controller::A).characters[1];
        tokens_of(&mut duel, a).insert(TokenKey::ABC_ELEMENT_MASTERY_ADD, 8);

        let packs = battle(&catalog, &mut duel);

        assert_eq!(masteries_sent(&packs, Controller::A).first(), Some(&8));
        assert!(masteries_sent(&packs, Controller::B).is_empty());
    }

    #[test]
    fn a_battle_whose_mastery_never_moves_sends_none() {
        let catalog = CardCatalog::for_tests().build();
        let (mut duel, _) = prepared(&catalog);

        let packs = battle(&catalog, &mut duel);

        for side in Controller::ALL {
            assert!(masteries_sent(&packs, side).is_empty());
        }
    }

    #[test]
    fn a_mastery_change_during_the_battle_is_sent_for_its_side_only_when_it_moves() {
        let gain = r#"{"name": "Test_Gain", "on_use": [
            {"type": "CreateCard", "card": 900002,
                "place": {"type": "Status", "on": "Character"}}]}"#;
        let catalog = CardCatalog::for_tests()
            .card(ARTIFACT, GcgCardType::Modify, &[], &[])
            .row_tokens(ARTIFACT, &[("GCG_TOKEN_ABC_ELEMENT_MASTERY_ADD", 8)])
            .skill(11011, "Test_Gain", SkillTag::Normal, &[], 1)
            .script("Test_Gain", gain)
            .build();
        let (mut duel, _) = prepared(&catalog);

        let packs = battle(&catalog, &mut duel);

        for side in Controller::ALL {
            let sent = masteries_sent(&packs, side);
            assert_eq!(sent.first(), Some(&8));
            assert!(sent.windows(2).all(|pair| pair[0] != pair[1]));
        }
    }

    #[test]
    fn a_final_blow_on_a_sides_mastery_holder_sends_nothing_after_the_game_over() {
        let catalog = CardCatalog::for_tests().build();
        let (mut duel, _) = prepared(&catalog);
        let b = duel.field(Controller::B).characters.clone();
        set_hp(&mut duel, b[1], 0);
        set_hp(&mut duel, b[2], 0);
        duel.character_mut(b[0]).unwrap().hp = 1;
        tokens_of(&mut duel, b[0]).insert(TokenKey::ABC_ELEMENT_MASTERY_ADD, 8);

        let packs = battle(&catalog, &mut duel);

        assert_eq!(masteries_sent(&packs, Controller::B), [8]);
        let sent = msgs(&packs);
        let over = sent
            .iter()
            .position(|msg| matches!(msg, Msg::GameOver { .. }))
            .unwrap();
        assert_eq!(over, sent.len() - 1);
    }
}
