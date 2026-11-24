use tracing::debug;

use crate::catalog::{CardCatalog, CardKind};
use crate::damage::DamageElement;
use crate::ids::{CardGuid, Controller, SkillId};
use crate::resolve::Action;
use crate::script::{Condition, Count, Parity, TriggerPoint, Value};
use crate::state::{Duel, Life, Zone};

/// Something that happened, as the cards of `side` hear it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Event {
    pub(crate) point: TriggerPoint,
    pub(crate) side: Controller,
    /// The character it is about; only that character's own cards hear it.
    pub(crate) character: Option<CardGuid>,
    /// The cur card: the card played, entering or leaving play.
    pub(crate) card: Option<CardGuid>,
    /// The cur skill.
    pub(crate) skill: Option<SkillId>,
    /// The element of the damage being revised.
    pub(crate) element: Option<DamageElement>,
    /// The character the damage being revised goes to.
    pub(crate) target: Option<CardGuid>,
}

impl Event {
    pub(crate) fn at(point: TriggerPoint, side: Controller) -> Self {
        Self {
            point,
            side,
            character: None,
            card: None,
            skill: None,
            element: None,
            target: None,
        }
    }
}

/// Where a script runs: its card, the skill the script belongs to, what fired it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ScriptCtx {
    pub(crate) this: CardGuid,
    pub(crate) skill: SkillId,
    pub(crate) event: Option<Event>,
    /// The result that set the script off, 0 for none.
    pub(crate) from_seq: u32,
}

impl ScriptCtx {
    pub(crate) fn new(this: CardGuid, skill: SkillId) -> Self {
        Self {
            this,
            skill,
            event: None,
            from_seq: 0,
        }
    }
}

impl Duel {
    /// Cards in play in trigger order (the fallback order in 076), `first`'s field first.
    pub(crate) fn board(&self, catalog: &CardCatalog, first: Controller) -> Vec<CardGuid> {
        let mut board = Vec::new();
        for side in [first, first.other()] {
            let field = &self.fields[side.index()];
            let mut characters: Vec<CardGuid> = self.active(side).into_iter().collect();
            characters.extend(
                field
                    .characters
                    .iter()
                    .filter(|guid| Some(**guid) != self.active(side)),
            );
            for character in characters {
                let Some(state) = self.character(character) else {
                    continue;
                };
                if state.life != Life::Alive {
                    continue;
                }
                let mut attachments = state.attachments.clone();
                attachments.sort_by_key(|card| self.kind(catalog, *card) != Some(CardKind::State));
                board.push(character);
                board.extend(attachments);
            }
            board.extend(&field.combat_statuses);
            board.extend(&field.summons);
            board.extend(&field.supports);
        }

        board
    }

    fn kind(&self, catalog: &CardCatalog, card: CardGuid) -> Option<CardKind> {
        catalog.card(self.cards[&card].id).map(|def| def.kind)
    }

    /// The skills of `card` that have a script, in its row's order.
    pub(crate) fn scripted_skills(&self, catalog: &CardCatalog, card: CardGuid) -> Vec<SkillId> {
        let id = self.cards[&card].id;
        let skills = match (catalog.character(id), catalog.card(id)) {
            (Some(character), _) => &character.skills,
            (None, Some(card)) => &card.skills,
            (None, None) => return Vec::new(),
        };

        skills
            .iter()
            .copied()
            .filter(|skill| catalog.script(*skill).is_some())
            .collect()
    }

    pub(crate) fn in_play(&self, card: CardGuid) -> bool {
        let Some(state) = self.cards.get(&card) else {
            return false;
        };
        match state.zone {
            Zone::Character => self.life(card) == Some(Life::Alive),
            Zone::Modify | Zone::Summon | Zone::Assist | Zone::OnStage => true,
            Zone::Deck | Zone::Hand | Zone::Removed => false,
        }
    }

    /// Every trigger on the board for `event`, in board order, as queue entries.
    pub(crate) fn collect(&self, catalog: &CardCatalog, event: &Event) -> Vec<Action> {
        let mut board = self.board(catalog, event.side);
        if let Some(card) = event.card.filter(|card| !board.contains(card)) {
            board.push(card);
        }

        let mut actions = Vec::new();
        for card in board {
            if !self.hears(card, event) {
                continue;
            }
            for skill in self.scripted_skills(catalog, card) {
                let script = catalog
                    .script(skill)
                    .expect("scripted skills have a script");
                for (index, trigger) in script.triggers.iter().enumerate() {
                    if trigger.point == event.point {
                        actions.push(Action::Trigger {
                            card,
                            skill,
                            index,
                            event: event.clone(),
                        });
                    }
                }
            }
        }

        actions
    }

    fn hears(&self, card: CardGuid, event: &Event) -> bool {
        if matches!(
            event.point,
            TriggerPoint::EnterPlay | TriggerPoint::LeavePlay
        ) {
            return event.card == Some(card);
        }
        let state = &self.cards[&card];
        if state.owner != event.side {
            return false;
        }

        match (self.own_character(card), event.character) {
            (Some(mine), Some(about)) => mine == about,
            _ => true,
        }
    }

    /// The character `card` is attached to, or `card` itself when it is one.
    pub(crate) fn own_character(&self, card: CardGuid) -> Option<CardGuid> {
        let state = &self.cards[&card];

        state
            .attached_to
            .or_else(|| state.character.as_ref().map(|_| card))
    }

    /// The condition's "cur character": its own character, else the owner's active one.
    pub(crate) fn cur_character(&self, card: CardGuid) -> Option<CardGuid> {
        self.own_character(card)
            .or_else(|| self.active(self.owner(card)))
    }

    /// Runs one collected trigger: still in play (or leaving), its condition, then its effects.
    pub(crate) fn run_trigger(
        &self,
        catalog: &CardCatalog,
        card: CardGuid,
        skill: SkillId,
        index: usize,
        event: Event,
    ) -> Vec<Action> {
        if event.point != TriggerPoint::LeavePlay && !self.in_play(card) {
            return Vec::new();
        }
        let trigger = &catalog
            .script(skill)
            .expect("collected from a script")
            .triggers[index];
        let ctx = ScriptCtx {
            event: Some(event),
            ..ScriptCtx::new(card, skill)
        };
        if !self.holds(catalog, &ctx, &trigger.when) {
            return Vec::new();
        }

        let mut actions: Vec<Action> = trigger
            .then
            .iter()
            .map(|effect| Action::Effect {
                ctx: ctx.clone(),
                effect: effect.clone(),
            })
            .collect();
        if trigger.consume > 0 {
            actions.push(Action::Consume {
                card,
                count: trigger.consume,
            });
        }

        actions
    }

    pub(crate) fn holds(
        &self,
        catalog: &CardCatalog,
        ctx: &ScriptCtx,
        condition: &Condition,
    ) -> bool {
        let event = ctx.event.as_ref();
        let owner = self.owner(ctx.this);
        match condition {
            Condition::Always => true,
            Condition::All { of } => of.iter().all(|inner| self.holds(catalog, ctx, inner)),
            Condition::Any { of } => of.iter().any(|inner| self.holds(catalog, ctx, inner)),
            Condition::Not { of } => !self.holds(catalog, ctx, of),
            Condition::CurSkillHasTag { tag } => event
                .and_then(|event| event.skill)
                .and_then(|skill| catalog.skill(skill))
                .is_some_and(|def| def.tag == Some(*tag)),
            Condition::CurCharacterHp { cmp, value } => {
                let hp = self.cur_state(ctx.this).map(|state| state.hp);
                hp.is_some_and(|hp| cmp.holds(number(hp), self.value(catalog, ctx, *value)))
            }
            Condition::CurCharacterEnergy { cmp, value } => {
                let energy = self.cur_state(ctx.this).map(|state| state.energy);
                energy.is_some_and(|energy| {
                    cmp.holds(number(energy), self.value(catalog, ctx, *value))
                })
            }
            Condition::CurCardHasTag { tag } => event
                .and_then(|event| event.card)
                .and_then(|card| catalog.card(self.cards[&card].id))
                .is_some_and(|def| def.tags.contains(tag)),
            Condition::CheckParity { of, parity } => {
                let field = &self.fields[owner.index()];
                let count = match of {
                    Count::Round => self.round as usize,
                    Count::Dice => field.dice.len(),
                    Count::Hand => field.hand.len(),
                };
                let even = count % 2 == 0;
                even == (*parity == Parity::Even)
            }
            Condition::CurRoundHasCharacterDie => self.fields[owner.index()].round_vars.defeats > 0,
            Condition::CurDamageElement { of } => event
                .and_then(|event| event.element)
                .is_some_and(|element| of.contains(&element)),
            Condition::DamageToOpponentActive => {
                event.and_then(|event| event.target).is_some_and(|target| {
                    let side = self.owner(target);
                    side != owner && self.active(side) == Some(target)
                })
            }
        }
    }

    fn cur_state(&self, card: CardGuid) -> Option<&crate::state::CharacterState> {
        self.character(self.cur_character(card)?)
    }

    /// A missing declared file or key reads 0, as official `getSkillDeclaredValue`.
    pub(crate) fn value(&self, catalog: &CardCatalog, ctx: &ScriptCtx, value: Value) -> i32 {
        match value {
            Value::Const(number) => number,
            Value::Declared { declared } => {
                let found = catalog
                    .declared(ctx.skill)
                    .and_then(|values| values.get(declared));
                found.unwrap_or_else(|| {
                    debug!(
                        "skill {:?} declares no value {declared}; reading 0",
                        ctx.skill
                    );
                    0
                })
            }
            Value::Var { token } => self
                .cards
                .get(&ctx.this)
                .and_then(|card| card.tokens.get(&token))
                .copied()
                .unwrap_or(0),
        }
    }
}

fn number(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

#[cfg(test)]
mod tests {
    use open_shen_resources::GcgCardType;

    use super::*;
    use crate::catalog::SkillTag;
    use crate::dice::Element;
    use crate::ids::{CardId, TokenKey};
    use crate::ops::Operation;
    use crate::output::{ActionKind, Msg};
    use crate::script::{CardTag, Cmp, Effect, Place, Side, Target};
    use crate::testing::{
        T0, TestCatalog, create, give_omni, in_main, msgs, pass_round, run, set_hp, with_card,
    };

    const CARD: u32 = 900_001;
    const OTHER: u32 = 900_002;
    const STAT: TokenKey = TokenKey(100);
    const ON_CHARACTER: Place = Place::Status {
        on: Target::Character,
    };
    const COMBAT: Place = Place::CombatStatus { side: Side::Own };

    /// A trigger at `point` that adds 1 to token 100 of its card.
    fn counting(point: &str) -> String {
        format!(
            r#""triggers": [{{"point": "{point}", "then": [{{"type": "ChangeCardVar",
                "token": 100, "op": "Add", "value": 1}}]}}]"#
        )
    }

    fn holding(card_type: GcgCardType, body: &str) -> CardCatalog {
        with_card(CardCatalog::for_tests(), CARD, card_type, body).build()
    }

    fn count(duel: &Duel, card: CardGuid) -> i32 {
        duel.cards[&card].tokens.get(&STAT).copied().unwrap_or(0)
    }

    /// A combat status of `A` and a context on it for `event`.
    fn ctx_on_status(event: Event) -> (CardCatalog, Duel, ScriptCtx) {
        let food = TestCatalog::EVENT.0 + 4;
        let catalog = with_card(
            CardCatalog::for_tests().tags(food, &["GCG_TAG_FOOD"]),
            CARD,
            GcgCardType::OnStage,
            "",
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let status = create(&mut duel, &catalog, Controller::A, CARD, COMBAT);
        let ctx = ScriptCtx {
            event: Some(event),
            ..ScriptCtx::new(status, SkillId(0))
        };

        (catalog, duel, ctx)
    }

    fn any_event() -> Event {
        Event::at(TriggerPoint::AfterPlayCard, Controller::A)
    }

    #[test]
    fn always_holds() {
        let (catalog, duel, ctx) = ctx_on_status(any_event());

        assert!(duel.holds(&catalog, &ctx, &Condition::Always));
    }

    #[test]
    fn all_holds_only_when_every_inner_condition_does() {
        let (catalog, duel, ctx) = ctx_on_status(any_event());
        let never = Condition::Not {
            of: Box::new(Condition::Always),
        };

        let both = Condition::All {
            of: vec![Condition::Always, Condition::Always],
        };
        let one = Condition::All {
            of: vec![Condition::Always, never],
        };

        assert!(duel.holds(&catalog, &ctx, &both));
        assert!(!duel.holds(&catalog, &ctx, &one));
    }

    #[test]
    fn any_holds_when_one_inner_condition_does() {
        let (catalog, duel, ctx) = ctx_on_status(any_event());
        let never = || Condition::Not {
            of: Box::new(Condition::Always),
        };

        let one = Condition::Any {
            of: vec![never(), Condition::Always],
        };
        let none = Condition::Any {
            of: vec![never(), never()],
        };

        assert!(duel.holds(&catalog, &ctx, &one));
        assert!(!duel.holds(&catalog, &ctx, &none));
    }

    #[test]
    fn not_inverts_its_condition() {
        let (catalog, duel, ctx) = ctx_on_status(any_event());

        let never = Condition::Not {
            of: Box::new(Condition::Always),
        };

        assert!(!duel.holds(&catalog, &ctx, &never));
    }

    #[test]
    fn cur_damage_element_reads_the_damage_being_revised() {
        let pyro = DamageElement::Of(Element::Pyro);
        let event = Event {
            element: Some(pyro),
            ..any_event()
        };
        let (catalog, duel, ctx) = ctx_on_status(event);
        let (_, _, without) = ctx_on_status(any_event());
        let of = |of: &[DamageElement]| Condition::CurDamageElement { of: of.to_vec() };

        assert!(duel.holds(&catalog, &ctx, &of(&[DamageElement::Physical, pyro])));
        assert!(!duel.holds(&catalog, &ctx, &of(&[DamageElement::Physical])));
        assert!(!duel.holds(&catalog, &without, &of(&[pyro])));
    }

    #[test]
    fn damage_to_opponent_active_needs_the_opposing_active_character_as_target() {
        let (catalog, duel, _) = ctx_on_status(any_event());
        let foes = duel.field(Controller::B).characters.clone();
        let own = duel.active(Controller::A).unwrap();
        let status = duel.field(Controller::A).combat_statuses[0];
        let to = |target| ScriptCtx {
            event: Some(Event {
                target: Some(target),
                ..any_event()
            }),
            ..ScriptCtx::new(status, SkillId(0))
        };
        let holds = |target| duel.holds(&catalog, &to(target), &Condition::DamageToOpponentActive);

        assert!(holds(foes[0]));
        assert!(!holds(foes[1]));
        assert!(!holds(own));
    }

    #[test]
    fn cur_skill_has_tag_reads_the_events_skill() {
        let event = Event {
            skill: Some(SkillId(11011)),
            ..any_event()
        };
        let (catalog, duel, ctx) = ctx_on_status(event);
        let tagged = |tag| Condition::CurSkillHasTag { tag };

        assert!(duel.holds(&catalog, &ctx, &tagged(SkillTag::Normal)));
        assert!(!duel.holds(&catalog, &ctx, &tagged(SkillTag::Burst)));
    }

    #[test]
    fn cur_character_hp_reads_the_owners_active_character_for_a_combat_status() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        let a = duel.active(Controller::A).unwrap();
        set_hp(&mut duel, a, 4);
        let hp = |cmp, value| Condition::CurCharacterHp {
            cmp,
            value: Value::Const(value),
        };

        assert!(duel.holds(&catalog, &ctx, &hp(Cmp::Le, 5)));
        assert!(!duel.holds(&catalog, &ctx, &hp(Cmp::Gt, 5)));
    }

    #[test]
    fn cur_character_energy_compares_the_characters_energy() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        let a = duel.active(Controller::A).unwrap();
        duel.character_mut(a).unwrap().energy = 2;
        let energy = |cmp, value| Condition::CurCharacterEnergy {
            cmp,
            value: Value::Const(value),
        };

        assert!(duel.holds(&catalog, &ctx, &energy(Cmp::Eq, 2)));
        assert!(!duel.holds(&catalog, &ctx, &energy(Cmp::Lt, 2)));
    }

    #[test]
    fn cur_card_has_tag_reads_the_events_card() {
        let (catalog, mut duel, mut ctx) = ctx_on_status(any_event());
        let food = duel.add_card(CardId(TestCatalog::EVENT.0 + 4), Controller::A, Zone::Hand);
        let plain = duel.add_card(TestCatalog::EVENT, Controller::A, Zone::Hand);
        let tagged = Condition::CurCardHasTag {
            tag: CardTag("GCG_TAG_FOOD".into()),
        };

        ctx.event.as_mut().unwrap().card = Some(food);
        let on_food = duel.holds(&catalog, &ctx, &tagged);
        ctx.event.as_mut().unwrap().card = Some(plain);

        assert!(on_food);
        assert!(!duel.holds(&catalog, &ctx, &tagged));
    }

    #[test]
    fn check_parity_reads_the_round_the_owners_dice_and_hand() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        give_omni(&mut duel, Controller::A, 2);
        let parity = |of, parity| Condition::CheckParity { of, parity };

        assert!(duel.holds(&catalog, &ctx, &parity(Count::Round, Parity::Odd)));
        assert!(duel.holds(&catalog, &ctx, &parity(Count::Dice, Parity::Even)));
        assert!(duel.holds(&catalog, &ctx, &parity(Count::Hand, Parity::Odd)));
        assert!(!duel.holds(&catalog, &ctx, &parity(Count::Hand, Parity::Even)));
    }

    #[test]
    fn cur_round_has_character_die_counts_the_owners_defeats_this_round() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        let died = Condition::CurRoundHasCharacterDie;

        let before = duel.holds(&catalog, &ctx, &died);
        duel.fields[0].round_vars.defeats = 1;

        assert!(!before);
        assert!(duel.holds(&catalog, &ctx, &died));
    }

    #[test]
    fn a_declared_value_reads_the_skills_file_and_a_missing_key_reads_zero() {
        let catalog = with_card(
            CardCatalog::for_tests(),
            CARD,
            GcgCardType::OnStage,
            r#""usage": {"count": {"declared": -2060930438}}"#,
        )
        .declared("Test_900001", &[(-2_060_930_438, 3), (7, 9)])
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let status = create(&mut duel, &catalog, Controller::A, CARD, COMBAT);
        let ctx = ScriptCtx::new(status, SkillId(CARD * 10));
        let other = ScriptCtx::new(status, SkillId(0));

        let missing = duel.value(&catalog, &ctx, Value::Declared { declared: 8 });
        let elsewhere = duel.value(&catalog, &other, Value::Declared { declared: 7 });

        assert_eq!(duel.cards[&status].tokens[&TokenKey::LIFE], 3);
        assert_eq!(
            duel.value(&catalog, &ctx, Value::Declared { declared: 7 }),
            9
        );
        assert_eq!((missing, elsewhere), (0, 0));
    }

    #[test]
    fn board_order_puts_the_acting_side_first_and_statuses_before_equipment() {
        let catalog = with_card(
            with_card(CardCatalog::for_tests(), CARD, GcgCardType::Modify, ""),
            OTHER,
            GcgCardType::State,
            "",
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let equipment = create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);
        let status = create(&mut duel, &catalog, Controller::A, OTHER, ON_CHARACTER);
        let own = duel.field(Controller::A).characters.clone();
        let foes = duel.field(Controller::B).characters.clone();

        let board = duel.board(&catalog, Controller::B);

        assert_eq!(board[..3], foes);
        assert_eq!(board[3..], [own[0], status, equipment, own[1], own[2]]);
    }

    #[test]
    fn round_start_triggers_run_in_premain_first_side_first() {
        let body = r#""triggers": [{"point": "RoundStart", "then": [{"type": "GenDice",
            "face": "Omni", "count": 1}]}]"#;
        let catalog = holding(GcgCardType::OnStage, body);
        let mut duel = in_main(&catalog, [0, 0]);
        create(&mut duel, &catalog, Controller::A, CARD, COMBAT);
        create(&mut duel, &catalog, Controller::B, CARD, COMBAT);

        let packs = pass_round(&catalog, &mut duel);

        assert_eq!(duel.field(Controller::A).dice.len(), 9);
        assert_eq!(duel.field(Controller::B).dice.len(), 9);
        let trigger = packs
            .iter()
            .rev()
            .find(|pack| pack.action == ActionKind::Trigger);
        let gains: Vec<Controller> = trigger
            .unwrap()
            .msgs
            .iter()
            .filter_map(|msg| match msg {
                Msg::AddDice { controller, .. } => Some(*controller),
                _ => None,
            })
            .collect();
        assert_eq!(gains, [Controller::A, Controller::B]);
    }

    #[test]
    fn end_phase_triggers_run_before_the_draws_and_use_up_their_card() {
        let body = r#""triggers": [{"point": "EndPhase", "consume": 1, "then": [{"type": "Damage",
            "element": "Physical", "amount": 1, "target": "OpponentActive"}]}],
            "usage": {"count": 2}"#;
        let catalog = holding(GcgCardType::Summon, body);
        let mut duel = in_main(&catalog, [0, 0]);
        let b = duel.active(Controller::B).unwrap();
        let summon = Place::Summon { side: Side::Own };
        let summon = create(&mut duel, &catalog, Controller::A, CARD, summon);

        let packs = pass_round(&catalog, &mut duel);
        let after_one = duel.character(b).unwrap().hp;
        pass_round(&catalog, &mut duel);

        let trigger = packs
            .iter()
            .position(|pack| pack.action == ActionKind::Trigger);
        let draw = packs
            .iter()
            .position(|pack| pack.action == ActionKind::Draw);
        assert!(trigger.is_some() && trigger < draw);
        assert_eq!(after_one, 9);
        assert_eq!(duel.character(b).unwrap().hp, 8);
        assert_eq!(duel.cards[&summon].zone, Zone::Removed);
    }

    #[test]
    fn before_and_after_skill_fire_around_a_characters_skill() {
        let body = r#""triggers": [
            {"point": "BeforeSkill", "then": [{"type": "Damage", "element": "Piercing",
                "amount": 1, "target": "OpponentActive"}]},
            {"point": "AfterSkill", "then": [{"type": "Damage", "element": "Piercing",
                "amount": 3, "target": "OpponentActive"}]}]"#;
        let catalog = holding(GcgCardType::State, body);
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);

        let normal = Operation::Attack {
            skill: SkillId(11011),
            dice: vec![0, 1, 2],
        };
        let packs = duel.apply(&catalog, Controller::A, normal, T0).unwrap();

        let all = msgs(&packs);
        let hits: Vec<u32> = all
            .iter()
            .filter_map(|msg| match msg {
                Msg::SkillResult { damage, .. } => Some(*damage),
                _ => None,
            })
            .collect();
        assert_eq!(hits, [1, 2, 3]);
        let last_hit = all
            .iter()
            .rposition(|msg| matches!(msg, Msg::SkillResult { .. }));
        let end = all
            .iter()
            .position(|msg| matches!(msg, Msg::UseSkillEnd { .. }));
        assert!(last_hit < end);
    }

    #[test]
    fn after_play_card_fires_after_the_card_and_reads_its_tags() {
        let food = TestCatalog::EVENT.0 + 4;
        let body = r#""triggers": [{"point": "AfterPlayCard",
            "when": {"type": "CurCardHasTag", "tag": "GCG_TAG_FOOD"},
            "then": [{"type": "GenDice", "face": "Omni", "count": 2}]}]"#;
        let catalog = with_card(
            CardCatalog::for_tests().tags(food, &["GCG_TAG_FOOD"]),
            CARD,
            GcgCardType::OnStage,
            body,
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 4);
        create(&mut duel, &catalog, Controller::A, CARD, COMBAT);
        let play = |duel: &mut Duel, id| {
            let card = duel.add_card(CardId(id), Controller::A, Zone::Hand);
            duel.fields[0].hand.push(card);
            let op = Operation::PlayCard {
                card,
                dice: vec![0],
                targets: Vec::new(),
                replace: None,
            };
            duel.apply(&catalog, Controller::A, op, T0).unwrap();
            duel.field(Controller::A).dice.len()
        };

        let after_plain = play(&mut duel, food + 1);
        let after_food = play(&mut duel, food);

        assert_eq!((after_plain, after_food), (3, 4));
    }

    #[test]
    fn after_switch_is_heard_only_by_the_new_active_characters_own_status() {
        let catalog = holding(GcgCardType::State, &counting("AfterSwitch"));
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let own = duel.field(Controller::A).characters.clone();
        let on = |slot| Place::Status {
            on: [Target::Active, Target::Standby][slot],
        };
        let active_status = create(&mut duel, &catalog, Controller::A, CARD, on(0));
        let standby_status = create(&mut duel, &catalog, Controller::A, CARD, on(1));

        let switch = Operation::SelectOnStage {
            character: own[1],
            dice: vec![0],
        };
        duel.apply(&catalog, Controller::A, switch, T0).unwrap();

        assert_eq!(duel.cards[&standby_status].attached_to, Some(own[1]));
        assert_eq!(count(&duel, standby_status), 1);
        assert_eq!(count(&duel, active_status), 0);
    }

    #[test]
    fn deal_and_take_damage_fire_for_the_source_and_target_sides() {
        let body = r#""triggers": [
            {"point": "DealDamage", "then": [{"type": "ChangeCardVar", "token": 100,
                "op": "Add", "value": 1}]},
            {"point": "TakeDamage", "then": [{"type": "ChangeCardVar", "token": 101,
                "op": "Add", "value": 1}]}]"#;
        let catalog = holding(GcgCardType::OnStage, body);
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let mine = create(&mut duel, &catalog, Controller::A, CARD, COMBAT);
        let theirs = create(&mut duel, &catalog, Controller::B, CARD, COMBAT);

        let normal = Operation::Attack {
            skill: SkillId(11011),
            dice: vec![0, 1, 2],
        };
        duel.apply(&catalog, Controller::A, normal, T0).unwrap();

        let tokens = |card| {
            let tokens = &duel.cards[&card].tokens;
            (
                tokens.get(&STAT).copied(),
                tokens.get(&TokenKey(101)).copied(),
            )
        };
        assert_eq!(tokens(mine), (Some(1), None));
        assert_eq!(tokens(theirs), (None, Some(1)));
    }

    #[test]
    fn reaction_fires_on_the_reacting_side() {
        let catalog = holding(GcgCardType::OnStage, &counting("Reaction"));
        let mut duel = in_main(&catalog, [2, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let mine = create(&mut duel, &catalog, Controller::A, CARD, COMBAT);
        let theirs = create(&mut duel, &catalog, Controller::B, CARD, COMBAT);
        let b = duel.active(Controller::B).unwrap();
        let aura = &mut duel.character_mut(b).unwrap().aura;
        aura.apply(Element::Cryo, catalog.reactions(), &[101]);

        let elemental = Operation::Attack {
            skill: SkillId(13012),
            dice: vec![0, 1, 2],
        };
        duel.apply(&catalog, Controller::A, elemental, T0).unwrap();

        assert_eq!((count(&duel, mine), count(&duel, theirs)), (1, 0));
    }

    #[test]
    fn a_reaction_from_attach_element_is_heard_by_the_acting_characters_status() {
        let catalog = holding(GcgCardType::State, &counting("Reaction"));
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let b = duel.active(Controller::B).unwrap();
        let status = create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);
        let aura = &mut duel.character_mut(b).unwrap().aura;
        aura.apply(Element::Cryo, catalog.reactions(), &[101]);

        let attach = Effect::AttachElement {
            element: Element::Pyro,
            target: Target::OpponentActive,
        };
        run(&mut duel, &catalog, a, attach);

        assert_eq!(count(&duel, status), 1);
    }

    #[test]
    fn a_status_hit_raises_deal_damage_and_reaction_for_the_character_it_is_on() {
        let hitting = r#""triggers": [{"point": "EndPhase", "then": [{"type": "Damage",
            "element": {"Of": "Pyro"}, "amount": 1, "target": "OpponentActive"}]}]"#;
        let listening = r#""triggers": [
            {"point": "DealDamage", "then": [{"type": "ChangeCardVar", "token": 100,
                "op": "Add", "value": 1}]},
            {"point": "Reaction", "then": [{"type": "ChangeCardVar", "token": 101,
                "op": "Add", "value": 1}]}]"#;
        let catalog = with_card(
            with_card(CardCatalog::for_tests(), CARD, GcgCardType::State, hitting),
            OTHER,
            GcgCardType::State,
            listening,
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);
        let listener = create(&mut duel, &catalog, Controller::A, OTHER, ON_CHARACTER);
        let b = duel.active(Controller::B).unwrap();
        let aura = &mut duel.character_mut(b).unwrap().aura;
        aura.apply(Element::Cryo, catalog.reactions(), &[101]);

        pass_round(&catalog, &mut duel);

        let reactions = duel.cards[&listener].tokens.get(&TokenKey(101)).copied();
        assert_eq!(count(&duel, listener), 2);
        assert_eq!(reactions, Some(1));
    }

    #[test]
    fn character_defeated_fires_before_the_win_check_so_a_revive_saves_the_side() {
        let body = r#""triggers": [{"point": "CharacterDefeated", "then": [{"type": "Revive",
            "hp": 1, "target": "EventCharacter"}]}]"#;
        let catalog = holding(GcgCardType::OnStage, body);
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        create(&mut duel, &catalog, Controller::B, CARD, COMBAT);
        let foes = duel.field(Controller::B).characters.clone();
        set_hp(&mut duel, foes[1], 0);
        set_hp(&mut duel, foes[2], 0);
        set_hp(&mut duel, foes[0], 2);

        let normal = Operation::Attack {
            skill: SkillId(11011),
            dice: vec![0, 1, 2],
        };
        let packs = duel.apply(&catalog, Controller::A, normal, T0).unwrap();

        assert!(msgs(&packs).contains(&&Msg::CharDie { card: foes[0] }));
        assert_eq!(duel.outcome(), None);
        assert_eq!(duel.character(foes[0]).unwrap().hp, 1);
        assert_eq!(duel.life(foes[0]), Some(Life::Alive));
        assert_eq!(duel.field(Controller::B).round_vars.defeats, 1);
    }

    #[test]
    fn a_take_damage_revive_saves_the_character_before_it_is_defeated() {
        let body = r#""triggers": [{"point": "TakeDamage", "then": [{"type": "Revive",
            "hp": 1, "target": "EventCharacter"}]}]"#;
        let catalog = holding(GcgCardType::OnStage, body);
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let b = duel.active(Controller::B).unwrap();
        create(&mut duel, &catalog, Controller::B, CARD, COMBAT);
        set_hp(&mut duel, b, 2);

        let normal = Operation::Attack {
            skill: SkillId(11011),
            dice: vec![0, 1, 2],
        };
        let packs = duel.apply(&catalog, Controller::A, normal, T0).unwrap();

        assert!(!msgs(&packs).contains(&&Msg::CharDie { card: b }));
        assert_eq!(duel.life(b), Some(Life::Alive));
        assert_eq!(duel.field(Controller::B).round_vars.defeats, 0);
    }

    #[test]
    fn a_card_used_up_by_its_first_trigger_does_not_run_its_second() {
        let gain = r#"{"type": "GenDice", "face": "Omni", "count": 1}"#;
        let body = format!(
            r#""usage": {{"count": 1}}, "triggers": [
                {{"point": "RoundStart", "consume": 1, "then": [{gain}]}},
                {{"point": "RoundStart", "then": [{gain}]}}]"#
        );
        let catalog = holding(GcgCardType::OnStage, &body);
        let mut duel = in_main(&catalog, [0, 0]);
        create(&mut duel, &catalog, Controller::A, CARD, COMBAT);

        pass_round(&catalog, &mut duel);

        assert_eq!(duel.field(Controller::A).dice.len(), 9);
    }

    #[test]
    fn change_onstage_fires_after_switch_for_the_new_active_character() {
        let catalog = holding(GcgCardType::State, &counting("AfterSwitch"));
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let standby = Place::Status {
            on: Target::Standby,
        };
        let status = create(&mut duel, &catalog, Controller::A, CARD, standby);

        let next = Effect::ChangeOnstage {
            to: crate::script::SwitchTo::Next,
        };
        run(&mut duel, &catalog, a, next);

        assert_eq!(count(&duel, status), 1);
    }

    #[test]
    fn enter_play_is_heard_by_the_entering_card_alone() {
        let catalog = with_card(
            with_card(
                CardCatalog::for_tests(),
                CARD,
                GcgCardType::OnStage,
                &counting("EnterPlay"),
            ),
            OTHER,
            GcgCardType::OnStage,
            "",
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);

        let first = create(&mut duel, &catalog, Controller::A, CARD, COMBAT);
        create(&mut duel, &catalog, Controller::A, OTHER, COMBAT);

        assert_eq!(count(&duel, first), 1);
    }
}
