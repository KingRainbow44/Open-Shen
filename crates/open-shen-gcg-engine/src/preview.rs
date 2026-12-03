use std::collections::BTreeMap;

use crate::ai::choose_accepts;
use crate::catalog::{CardCatalog, SkillRun, SkillTag};
use crate::dice::{CostKind, Element};
use crate::ids::{CardGuid, CardId, Controller, SkillId, TokenKey};
use crate::output::{ActionKind, Msg, Pack, Reason};
use crate::phase::{Awaiting, Phase};
use crate::reaction::attach_token;
use crate::resolve::{Action, SkillUse};
use crate::script::TriggerPoint;
use crate::state::{Duel, Life, Zone};
use crate::trigger::Event;

/// Official `doSpecificControllerSkillPreview`: what each skill and switch would do now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillPreview {
    pub controller: Controller,
    pub active: CardGuid,
    pub skills: Vec<(SkillId, PreviewResult)>,
    pub switches: Vec<SwitchPreview>,
    pub cards: Vec<CardPreview>,
}

/// A flagged hand card played on `target`; a card that picks none still names each character.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardPreview {
    pub card: CardGuid,
    pub target: CardGuid,
    pub result: PreviewResult,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwitchPreview {
    pub to: CardGuid,
    pub quick: bool,
    pub result: PreviewResult,
}

/// Official `GCGSkillPreviewInfo` for one option.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PreviewResult {
    pub hp: BTreeMap<CardGuid, HpChange>,
    pub reactions: BTreeMap<CardGuid, ReactionPreview>,
    pub tokens: BTreeMap<CardGuid, Vec<TokenPreview>>,
    pub added: Vec<PreviewCard>,
    pub removed: Vec<PreviewCard>,
    /// Active characters an effect switched, the one before and the one after.
    pub switched: Vec<(CardGuid, CardGuid)>,
}

/// Damage taken subtracts from `sum`, healing adds to it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HpChange {
    pub sum: i32,
    pub damaged: bool,
    pub healed: bool,
}

/// `GCGSkillHpChangeType` without `NONE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HpChangeKind {
    Damage,
    Heal,
}

impl HpChange {
    /// Official `GCGSkillPreviewHp::toClient`: a hit counts as damage unless healing outweighs it.
    pub fn kind(&self) -> HpChangeKind {
        match self.damaged && self.sum <= 0 || !self.healed {
            true => HpChangeKind::Damage,
            false => HpChangeKind::Heal,
        }
    }

    pub fn value(&self) -> u32 {
        self.sum.unsigned_abs()
    }
}

/// Attach tokens: each reaction as (consumed, incoming), then what stays applied.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReactionPreview {
    pub reactions: Vec<(TokenKey, TokenKey)>,
    /// Applied before and still applied.
    pub kept: Vec<TokenKey>,
    /// Applied by the option.
    pub fresh: Vec<TokenKey>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TokenPreview {
    pub token: TokenKey,
    pub before: i32,
    pub after: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreviewCard {
    pub controller: Controller,
    pub zone: Zone,
    pub id: CardId,
    pub guid: CardGuid,
    pub owner: Option<CardGuid>,
}

/// One `react` on a preview clone; no message names the element a reaction consumed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Attach {
    pub(crate) target: CardGuid,
    pub(crate) before: Vec<Element>,
    pub(crate) incoming: Element,
    pub(crate) reacted_with: Option<Element>,
    pub(crate) after: Vec<Element>,
}

impl Duel {
    /// `None` unless `who` acts in `Main` with an active character that can attack.
    pub fn skill_preview(&self, catalog: &CardCatalog, who: Controller) -> Option<SkillPreview> {
        if self.phase != Phase::Main || self.awaiting != (Awaiting::Action { who }) {
            return None;
        }
        let active = self.active(who)?;
        if !self.can_attack(catalog, active) {
            return None;
        }

        let skills = self
            .previewed_skills(catalog, active)
            .into_iter()
            .map(|skill| {
                let result = self.preview(|copy| copy.preview_skill(catalog, who, active, skill));
                (skill, result)
            })
            .collect();
        let switches = self.fields[who.index()]
            .characters
            .iter()
            .copied()
            .filter(|to| *to != active && self.life(*to) == Some(Life::Alive))
            .map(|to| SwitchPreview {
                to,
                quick: self.switch_cost(catalog, who, Some(to)).1,
                result: self.preview(|copy| copy.preview_switch(catalog, who, to)),
            })
            .collect();

        Some(SkillPreview {
            controller: who,
            active,
            skills,
            switches,
            cards: self.card_previews(catalog, who),
        })
    }

    /// Official `isActivelyUse`: the character's own skills a player could pick.
    fn previewed_skills(&self, catalog: &CardCatalog, active: CardGuid) -> Vec<SkillId> {
        let Some(character) = catalog.character(self.cards[&active].id) else {
            return Vec::new();
        };

        character
            .skills
            .iter()
            .copied()
            .filter(|skill| {
                catalog.skill(*skill).is_some_and(|def| {
                    def.tag != Some(SkillTag::Passive)
                        && !def.not_active
                        && def.run != SkillRun::Unwritten
                })
            })
            .collect()
    }

    /// Official `doSpecificControllerSkillPreview`'s hand loop over the flagged cards.
    fn card_previews(&self, catalog: &CardCatalog, who: Controller) -> Vec<CardPreview> {
        let field = &self.fields[who.index()];
        let mut previews = Vec::new();
        for card in &field.hand {
            let id = self.cards[card].id;
            if !catalog.needs_preview(id) {
                continue;
            }
            let picks = !catalog.choose_configs(id).is_empty();
            for target in &field.characters {
                let targets = if picks { vec![*target] } else { Vec::new() };
                if picks && !choose_accepts(self, catalog, who, id, &targets) {
                    continue;
                }

                let mut played = false;
                let result = self.preview(|copy| {
                    played = copy.preview_play(catalog, who, *card, &targets);
                });
                if played {
                    previews.push(CardPreview {
                        card: *card,
                        target: *target,
                        result,
                    });
                }
            }
        }

        previews
    }

    /// Runs one option on a copy; the copy and everything it drew or rolled are dropped.
    fn preview(&self, run: impl FnOnce(&mut Self)) -> PreviewResult {
        let mut copy = self.clone();
        copy.attaches = Some(Vec::new());
        copy.preview = true;

        run(&mut copy);
        let packs = copy.take_log();
        let attaches = copy.attaches.take().unwrap_or_default();

        PreviewResult::read(self, &copy, &packs, &attaches)
    }

    /// Official `GCGActionPreviewAttack`: no dice, the energy cost as far as it goes, no turn end.
    fn preview_skill(
        &mut self,
        catalog: &CardCatalog,
        who: Controller,
        active: CardGuid,
        skill: SkillId,
    ) {
        self.open_pack(ActionKind::Attack, Some(who));

        let energy_cost: u32 = catalog
            .skill(skill)
            .and_then(|def| def.cost.as_ref())
            .map_or(0, |cost| {
                cost.0
                    .iter()
                    .filter(|item| item.kind == CostKind::Energy)
                    .map(|item| u32::from(item.count))
                    .sum()
            });
        let character = self
            .character_mut(active)
            .expect("the active character exists");
        let before = character.energy;
        character.energy -= energy_cost.min(before);
        let after = character.energy;
        if after != before {
            self.emit_token(active, TokenKey::ENERGY, before, after, Reason::Cost);
        }

        let used = Action::UseSkill {
            source: active,
            skill,
            from_seq: 0,
            use_kind: SkillUse::Active,
            reacted: None,
            targets: Vec::new(),
        };
        self.resolve(catalog, vec![used]);
    }

    /// Official `setOnStage` then `ACTION_CHANGE_CHARACTER_POST`: no dice, no turn end.
    fn preview_switch(&mut self, catalog: &CardCatalog, who: Controller, to: CardGuid) {
        let from = self.active(who);
        let field = &mut self.fields[who.index()];
        field.active = field.characters.iter().position(|guid| *guid == to);

        self.open_pack(ActionKind::SelectOnStage, Some(who));
        let switched = Event {
            character: Some(to),
            from,
            ..Event::at(TriggerPoint::AfterSwitch, who)
        };
        self.resolve(catalog, vec![Action::Fire(switched)]);
    }
}

impl PreviewResult {
    /// What `copy` emitted in `packs`, against `live` as it was before.
    fn read(live: &Duel, copy: &Duel, packs: &[Pack], attaches: &[Attach]) -> Self {
        let mut result = Self {
            reactions: reactions(attaches),
            ..Self::default()
        };
        let mut actives: BTreeMap<Controller, Option<CardGuid>> = Controller::ALL
            .into_iter()
            .map(|side| (side, live.active(side)))
            .collect();
        for msg in packs.iter().flat_map(|pack| &pack.msgs) {
            result.read_msg(copy, msg, &mut actives);
        }

        let touched: Vec<CardGuid> = result
            .added
            .iter()
            .chain(&result.removed)
            .map(|card| card.guid)
            .collect();
        result.tokens.retain(|card, _| !touched.contains(card));

        result
    }

    fn read_msg(
        &mut self,
        copy: &Duel,
        msg: &Msg,
        actives: &mut BTreeMap<Controller, Option<CardGuid>>,
    ) {
        let card = |guid: CardGuid, controller, zone, owner| PreviewCard {
            controller,
            zone,
            id: copy.cards[&guid].id,
            guid,
            owner,
        };
        match msg {
            Msg::SkillResult { target, damage, .. } => {
                let change = self.hp.entry(*target).or_default();
                change.sum -= i32::try_from(*damage).unwrap_or(i32::MAX);
                change.damaged = true;
            }
            Msg::TokenChange {
                card,
                token,
                before,
                after,
                reason,
            } => self.read_token(*card, *token, *before, *after, *reason),
            Msg::AddCards {
                controller,
                zone,
                cards,
                ..
            } if !hidden(*zone) => {
                let entered = cards
                    .iter()
                    .map(|guid| card(*guid, *controller, *zone, None));
                self.added.extend(entered);
            }
            Msg::RemoveCards {
                controller,
                zone,
                cards,
                ..
            } if !hidden(*zone) => {
                let left = cards
                    .iter()
                    .map(|guid| card(*guid, *controller, *zone, None));
                self.removed.extend(left);
            }
            Msg::ModifyAdd {
                controller,
                owner,
                cards,
                ..
            } => {
                let entered = cards
                    .iter()
                    .map(|guid| card(*guid, *controller, Zone::Modify, Some(*owner)));
                self.added.extend(entered);
            }
            Msg::ModifyRemove {
                controller,
                owner,
                cards,
                ..
            } => {
                let left = cards
                    .iter()
                    .map(|guid| card(*guid, *controller, Zone::Modify, Some(*owner)));
                self.removed.extend(left);
            }
            Msg::SelectOnStageByEffect {
                controller, card, ..
            } => {
                let before = actives.insert(*controller, Some(*card)).flatten();
                if let Some(before) = before {
                    self.switched.push((before, *card));
                }
            }
            _ => {}
        }
    }

    /// Heals count towards HP; other tokens keep their first before and last after.
    fn read_token(
        &mut self,
        card: CardGuid,
        token: TokenKey,
        before: i32,
        after: i32,
        reason: Reason,
    ) {
        if token == TokenKey::HP {
            if reason == Reason::EffectHeal {
                let change = self.hp.entry(card).or_default();
                change.sum += after - before;
                change.healed = true;
            }
            return;
        }
        if (TokenKey::ATTACH_CRYO..=TokenKey::ATTACH_ANEMO).contains(&token) {
            return;
        }

        let tokens = self.tokens.entry(card).or_default();
        match tokens.iter_mut().find(|seen| seen.token == token) {
            Some(seen) => seen.after = after,
            None => tokens.push(TokenPreview {
                token,
                before,
                after,
            }),
        }
    }
}

/// A preview must not show its side the cards it would draw, nor the opponent's hand.
fn hidden(zone: Zone) -> bool {
    matches!(zone, Zone::Hand | Zone::Deck)
}

/// Official `genPreviewReaction`, per character an element reached.
fn reactions(attaches: &[Attach]) -> BTreeMap<CardGuid, ReactionPreview> {
    let mut first_seen: BTreeMap<CardGuid, &[Element]> = BTreeMap::new();
    let mut last_seen: BTreeMap<CardGuid, &[Element]> = BTreeMap::new();
    let mut previews: BTreeMap<CardGuid, ReactionPreview> = BTreeMap::new();
    for attach in attaches {
        if attach.reacted_with.is_none() && attach.before == attach.after {
            continue;
        }
        first_seen.entry(attach.target).or_insert(&attach.before);
        last_seen.insert(attach.target, &attach.after);
        let preview = previews.entry(attach.target).or_default();
        if let Some(consumed) = attach.reacted_with {
            let pair = (attach_token(consumed), attach_token(attach.incoming));
            preview.reactions.push(pair);
        }
    }

    for (target, preview) in &mut previews {
        let source = first_seen[target];
        for element in last_seen[target] {
            match source.contains(element) {
                true => preview.kept.push(attach_token(*element)),
                false => preview.fresh.push(attach_token(*element)),
            }
        }
    }

    previews
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{
        GcgCardType, GcgChooseCamp, GcgChooseCond, GcgChooseCondType, GcgChooseRow,
    };

    use super::*;
    use crate::ops::Operation;
    use crate::script::{Place, Side, Target};
    use crate::setup::{DuelMode, ReserveCard};
    use crate::testing::{
        T0, add_to_hand, create, give_omni, in_main, msgs, set_hp, setup, started, to_main,
        with_card,
    };

    const STATUS: u32 = 900_001;
    const FLAGGED: u32 = 900_003;
    const CHOICE: u32 = 90_001;
    const ICE_ELEMENTAL: SkillId = SkillId(11012);

    fn preview_of(duel: &Duel, catalog: &CardCatalog, skill: SkillId) -> PreviewResult {
        let preview = duel.skill_preview(catalog, Controller::A).unwrap();

        preview
            .skills
            .into_iter()
            .find(|(id, _)| *id == skill)
            .map(|(_, result)| result)
            .unwrap()
    }

    fn attack(duel: &mut Duel, catalog: &CardCatalog, skill: SkillId) -> Vec<Pack> {
        give_omni(duel, Controller::A, 8);
        let op = Operation::Attack {
            skill,
            dice: vec![0, 1, 2],
        };

        duel.apply(catalog, Controller::A, op, T0).unwrap()
    }

    fn hp_of_every_character(duel: &Duel) -> BTreeMap<CardGuid, i32> {
        Controller::ALL
            .into_iter()
            .flat_map(|side| duel.field(side).characters.clone())
            .map(|guid| {
                (
                    guid,
                    i32::try_from(duel.character(guid).unwrap().hp).unwrap(),
                )
            })
            .collect()
    }

    fn predicted_hp(result: &PreviewResult, before: &BTreeMap<CardGuid, i32>) -> Vec<i32> {
        before
            .iter()
            .map(|(guid, hp)| hp + result.hp.get(guid).map_or(0, |change| change.sum))
            .collect()
    }

    const PHYSICAL_2: &str = r#""on_use": [
        {"type": "Damage", "element": "Physical", "amount": 2, "target": "OpponentActive"}]"#;

    /// Physical 2 to the opposing active character, flagged for a preview.
    fn flagged_catalog(choose: Option<GcgChooseRow>) -> CardCatalog {
        let catalog = with_card(
            CardCatalog::for_tests(),
            FLAGGED,
            GcgCardType::Event,
            PHYSICAL_2,
        )
        .card_preview(FLAGGED);

        match choose {
            Some(row) => catalog.choose(FLAGGED, &[row.id]).choose_row(row).build(),
            None => catalog.build(),
        }
    }

    fn active_choice() -> GcgChooseRow {
        GcgChooseRow {
            id: CHOICE,
            target_camp: GcgChooseCamp::Friendly,
            card_type: GcgCardType::Character,
            cond_list: vec![GcgChooseCond {
                kind: Some(GcgChooseCondType::Onstage),
                value: 1,
            }],
            ..GcgChooseRow::default()
        }
    }

    #[test]
    fn a_flagged_hand_card_is_previewed_on_each_character_its_choose_rule_takes() {
        let catalog = flagged_catalog(Some(active_choice()));
        let mut duel = in_main(&catalog, [0, 0]);
        let card = add_to_hand(&mut duel, Controller::A, FLAGGED);
        let (a, b) = (
            duel.active(Controller::A).unwrap(),
            duel.active(Controller::B).unwrap(),
        );

        let preview = duel.skill_preview(&catalog, Controller::A).unwrap();

        let hit = HpChange {
            sum: -2,
            damaged: true,
            healed: false,
        };
        assert_eq!(preview.cards.len(), 1, "{:?}", preview.cards);
        assert_eq!((preview.cards[0].card, preview.cards[0].target), (card, a));
        assert_eq!(preview.cards[0].result.hp, BTreeMap::from([(b, hit)]));
    }

    #[test]
    fn a_flagged_card_that_picks_no_target_is_listed_once_per_character() {
        let catalog = flagged_catalog(None);
        let mut duel = in_main(&catalog, [0, 0]);
        let card = add_to_hand(&mut duel, Controller::A, FLAGGED);

        let preview = duel.skill_preview(&catalog, Controller::A).unwrap();

        let listed: Vec<(CardGuid, CardGuid)> = preview
            .cards
            .iter()
            .map(|option| (option.card, option.target))
            .collect();
        let characters = duel.field(Controller::A).characters.clone();
        assert_eq!(
            listed,
            characters
                .into_iter()
                .map(|c| (card, c))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_hand_card_without_the_flag_is_not_previewed() {
        let catalog = with_card(
            CardCatalog::for_tests(),
            FLAGGED,
            GcgCardType::Event,
            r#""on_use": [{"type": "Draw", "count": 1}]"#,
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        add_to_hand(&mut duel, Controller::A, FLAGGED);

        let preview = duel.skill_preview(&catalog, Controller::A).unwrap();

        assert!(preview.cards.is_empty(), "{:?}", preview.cards);
    }

    #[test]
    fn previewing_a_card_leaves_it_in_hand_and_the_dice_unspent() {
        let catalog = flagged_catalog(Some(active_choice()));
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 3);
        let card = add_to_hand(&mut duel, Controller::A, FLAGGED);
        let b = duel.active(Controller::B).unwrap();
        let hp = duel.character(b).unwrap().hp;

        duel.skill_preview(&catalog, Controller::A).unwrap();

        assert!(duel.field(Controller::A).hand.contains(&card));
        assert_eq!(duel.field(Controller::A).dice.len(), 3);
        assert_eq!(duel.character(b).unwrap().hp, hp);
    }

    #[test]
    fn a_card_preview_counts_the_play_on_the_copy_only() {
        let catalog = flagged_catalog(Some(active_choice()));
        let mut duel = in_main(&catalog, [0, 0]);
        let card = add_to_hand(&mut duel, Controller::A, FLAGGED);
        let target = duel.active(Controller::A).unwrap();
        let mut copy = duel.clone();

        let played = copy.preview_play(&catalog, Controller::A, card, &[target]);

        assert!(played);
        let id = CardId(FLAGGED);
        assert_eq!(copy.field(Controller::A).played.get(&id), Some(&1));
        assert_eq!(duel.field(Controller::A).played.get(&id), None);
    }

    #[test]
    fn a_card_preview_fires_no_after_play_trigger_the_real_play_does() {
        let reacting = r#""triggers": [{"point": "AfterPlayCard", "then": [{"type": "Damage",
            "element": "Piercing", "amount": 1, "target": "OpponentActive"}]}]"#;
        let catalog = with_card(
            CardCatalog::for_tests(),
            STATUS,
            GcgCardType::State,
            reacting,
        );
        let catalog = with_card(catalog, FLAGGED, GcgCardType::Event, PHYSICAL_2)
            .card_preview(FLAGGED)
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let combat = Place::CombatStatus { side: Side::Own };
        create(&mut duel, &catalog, Controller::A, STATUS, combat);
        give_omni(&mut duel, Controller::A, 1);
        let card = add_to_hand(&mut duel, Controller::A, FLAGGED);
        let b = duel.active(Controller::B).unwrap();
        let hp = duel.character(b).unwrap().hp;

        let preview = duel.skill_preview(&catalog, Controller::A).unwrap();
        let play = Operation::PlayCard {
            card,
            dice: vec![0],
            targets: Vec::new(),
            replace: None,
        };
        duel.apply(&catalog, Controller::A, play, T0).unwrap();

        assert!(!preview.cards.is_empty());
        for option in &preview.cards {
            assert_eq!(option.result.hp[&b].sum, -2, "{:?}", option.result.hp);
        }
        assert_eq!(duel.character(b).unwrap().hp, hp - 3);
    }

    #[test]
    fn a_flagged_card_the_engine_refuses_to_play_is_not_listed() {
        let even_rounds_only =
            r#""play_when": {"type": "CheckParity", "of": "Round", "parity": "Even"}"#;
        let body = format!("{even_rounds_only}, {PHYSICAL_2}");
        let catalog = with_card(CardCatalog::for_tests(), FLAGGED, GcgCardType::Event, &body)
            .card_preview(FLAGGED)
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        add_to_hand(&mut duel, Controller::A, FLAGGED);

        let preview = duel.skill_preview(&catalog, Controller::A).unwrap();

        assert!(preview.cards.is_empty(), "{:?}", preview.cards);
    }

    #[test]
    fn a_skill_preview_predicts_the_damage_and_aura_the_attack_then_deals() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let (a, b) = (
            duel.active(Controller::A).unwrap(),
            duel.active(Controller::B).unwrap(),
        );
        let before = hp_of_every_character(&duel);

        let result = preview_of(&duel, &catalog, ICE_ELEMENTAL);
        attack(&mut duel, &catalog, ICE_ELEMENTAL);

        let hit = HpChange {
            sum: -3,
            damaged: true,
            healed: false,
        };
        assert_eq!(result.hp, BTreeMap::from([(b, hit)]));
        assert_eq!(hit.kind(), HpChangeKind::Damage);
        let cryo = ReactionPreview {
            fresh: vec![attach_token(Element::Cryo)],
            ..ReactionPreview::default()
        };
        assert_eq!(result.reactions, BTreeMap::from([(b, cryo)]));
        let energy = TokenPreview {
            token: TokenKey::ENERGY,
            before: 0,
            after: 1,
        };
        assert_eq!(result.tokens.get(&a), Some(&vec![energy]));
        let after: Vec<i32> = hp_of_every_character(&duel).into_values().collect();
        assert_eq!(predicted_hp(&result, &before), after);
        assert_eq!(duel.character(b).unwrap().aura.elements(), [Element::Cryo]);
    }

    #[test]
    fn a_skill_preview_predicts_the_reaction_the_attack_then_sets_off() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let b = duel.active(Controller::B).unwrap();
        duel.character_mut(b)
            .unwrap()
            .aura
            .apply(Element::Hydro, catalog.reactions(), &[]);
        let before = hp_of_every_character(&duel);

        let result = preview_of(&duel, &catalog, ICE_ELEMENTAL);
        let packs = attack(&mut duel, &catalog, ICE_ELEMENTAL);

        let frozen = ReactionPreview {
            reactions: vec![(attach_token(Element::Hydro), attach_token(Element::Cryo))],
            ..ReactionPreview::default()
        };
        assert_eq!(result.reactions, BTreeMap::from([(b, frozen)]));
        let reacted = msgs(&packs)
            .into_iter()
            .any(|msg| matches!(msg, Msg::ReactionBegin { card, .. } if *card == b));
        assert!(reacted);
        let after: Vec<i32> = hp_of_every_character(&duel).into_values().collect();
        assert_eq!(predicted_hp(&result, &before), after);
        assert!(duel.character(b).unwrap().aura.is_empty());
    }

    #[test]
    fn a_skill_preview_predicts_the_status_the_skill_creates() {
        let skill = r#"{"name": "Test_Guarded_Ice", "on_use": [
            {"type": "Damage", "element": {"Of": "Cryo"}, "amount": 1, "target": "OpponentActive"},
            {"type": "CreateCard", "card": 900001,
                "place": {"type": "Status", "on": "Character"}}]}"#;
        let catalog = with_card(CardCatalog::for_tests(), STATUS, GcgCardType::State, "")
            .skill(
                ICE_ELEMENTAL.0,
                "Test_Guarded_Ice",
                SkillTag::Elemental,
                &[(CostKind::Element(Element::Cryo), 3)],
                1,
            )
            .script("Test_Guarded_Ice", skill)
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();

        let result = preview_of(&duel, &catalog, ICE_ELEMENTAL);
        attack(&mut duel, &catalog, ICE_ELEMENTAL);

        let [added] = result.added.as_slice() else {
            panic!("{:?}", result.added);
        };
        assert_eq!(
            (added.controller, added.zone, added.id, added.owner),
            (Controller::A, Zone::Modify, CardId(STATUS), Some(a))
        );
        assert_eq!(duel.character(a).unwrap().attachments, [added.guid]);
        assert!(!result.tokens.contains_key(&added.guid));
    }

    #[test]
    fn a_killing_hit_preview_on_an_endless_enemy_shows_no_reserve_entry() {
        let catalog = with_card(CardCatalog::for_tests(), STATUS, GcgCardType::State, "").build();
        let mut setup = setup();
        setup.mode = DuelMode {
            character_statuses: vec![CardId(STATUS)],
            ..DuelMode::default()
        };
        setup.seats[1].reserve = vec![ReserveCard {
            id: CardId(1701),
            cond_count: 2,
        }];
        let mut duel = started(&catalog, setup, 1);
        to_main(&catalog, &mut duel, [0, 0]);
        let b = duel.active(Controller::B).unwrap();
        set_hp(&mut duel, b, 2);

        let result = preview_of(&duel, &catalog, ICE_ELEMENTAL);

        assert!(result.added.is_empty(), "{:?}", result.added);
        assert!(!result.hp[&b].healed);
    }

    #[test]
    fn a_switch_preview_predicts_the_damage_its_trigger_deals() {
        let catalog = with_card(
            CardCatalog::for_tests(),
            STATUS,
            GcgCardType::State,
            r#""triggers": [{"point": "AfterSwitch", "then": [{"type": "Damage",
                "element": "Piercing", "amount": 1, "target": "OpponentActive"}]}]"#,
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let combat = Place::CombatStatus { side: Side::Own };
        create(&mut duel, &catalog, Controller::A, STATUS, combat);
        let b = duel.active(Controller::B).unwrap();
        let standby = duel.field(Controller::A).characters[1..].to_vec();

        let preview = duel.skill_preview(&catalog, Controller::A).unwrap();
        give_omni(&mut duel, Controller::A, 8);
        let switch = Operation::SelectOnStage {
            character: standby[0],
            dice: vec![0],
        };
        duel.apply(&catalog, Controller::A, switch, T0).unwrap();

        let targets: Vec<CardGuid> = preview.switches.iter().map(|option| option.to).collect();
        assert_eq!(targets, standby);
        let first = &preview.switches[0];
        assert!(!first.quick);
        assert_eq!(first.result.hp[&b].sum, -1);
        assert!(first.result.switched.is_empty());
        assert_eq!(duel.character(b).unwrap().hp, 9);
    }

    #[test]
    fn previewing_leaves_the_live_duel_as_it_was() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let mut twin = duel.clone();

        let preview = duel.skill_preview(&catalog, Controller::A).unwrap();

        assert!(!preview.skills.is_empty());
        assert!(duel.log.is_empty() && duel.attaches.is_none());
        for viewer in Controller::ALL {
            assert_eq!(duel.view(viewer), twin.view(viewer));
        }
        let live = attack(&mut duel, &catalog, ICE_ELEMENTAL);
        let untouched = attack(&mut twin, &catalog, ICE_ELEMENTAL);
        assert_eq!(live, untouched);
        assert_eq!(duel.rng, twin.rng);
    }

    #[test]
    fn only_the_acting_side_with_an_able_active_character_gets_a_preview() {
        let catalog = with_card(CardCatalog::for_tests(), STATUS, GcgCardType::State, "")
            .tags(STATUS, &["GCG_TAG_FORBIDDEN_ATTACK"])
            .build();
        let mut duel = in_main(&catalog, [0, 0]);

        let waiting = duel.skill_preview(&catalog, Controller::B);
        let on_active = Place::Status { on: Target::Active };
        create(&mut duel, &catalog, Controller::A, STATUS, on_active);
        let frozen = duel.skill_preview(&catalog, Controller::A);

        assert_eq!(waiting, None);
        assert_eq!(frozen, None);
    }

    #[test]
    fn the_burst_and_every_active_skill_are_previewed_but_no_passive() {
        let catalog = CardCatalog::for_tests().build();
        let duel = in_main(&catalog, [0, 0]);

        let preview = duel.skill_preview(&catalog, Controller::A).unwrap();

        let skills: Vec<SkillId> = preview.skills.iter().map(|(id, _)| *id).collect();
        assert_eq!(skills, [SkillId(11011), SkillId(11012), SkillId(11013)]);
        assert_eq!(preview.active, duel.active(Controller::A).unwrap());
        assert_eq!(preview.controller, Controller::A);
    }
}
