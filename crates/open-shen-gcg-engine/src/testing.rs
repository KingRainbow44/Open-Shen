use std::collections::BTreeMap;

use open_shen_resources::{
    GcgCardAiRow, GcgCardPreviewRow, GcgCardRow, GcgCardType, GcgCharRow, GcgCharacterAiRow,
    GcgChooseRow, GcgCost, GcgCostType, GcgDeclaredValue, GcgElement, GcgLimits, GcgReactionRow,
    GcgRowToken, GcgRuleRow, GcgSkillAiRow, GcgSkillRow, GcgSkillTag, GcgTables, Row, Table,
};

use crate::catalog::{CardCatalog, SkillTag};
use crate::dice::{CostKind, Element};
use crate::error::CatalogError;
use crate::ids::{CardId, RuleId};
use crate::setup::DeckList;

/// Hand-made rows through `CardCatalog::load`: four characters, 15 events, reactions of Physical 1.
#[derive(Default)]
pub struct TestCatalog {
    characters: Vec<GcgCharRow>,
    cards: Vec<GcgCardRow>,
    skills: Vec<GcgSkillRow>,
    reactions: Vec<GcgReactionRow>,
    rules: Vec<GcgRuleRow>,
    card_ais: Vec<GcgCardAiRow>,
    skill_ais: Vec<GcgSkillAiRow>,
    character_ais: Vec<GcgCharacterAiRow>,
    card_previews: Vec<GcgCardPreviewRow>,
    chooses: Vec<GcgChooseRow>,
    scripts: BTreeMap<String, Box<[u8]>>,
    declared_values: BTreeMap<String, BTreeMap<i32, GcgDeclaredValue>>,
}

impl CardCatalog {
    pub fn for_tests() -> TestCatalog {
        TestCatalog::standard()
    }
}

impl TestCatalog {
    pub const RULE: RuleId = RuleId(1);
    /// Physical 1 to the opposing active character, one unaligned die.
    pub const EVENT: CardId = CardId(330_001);
    /// The same event, paid with the once-per-duel legend cost.
    pub const LEGEND: CardId = CardId(330_100);
    /// A support with no skill.
    pub const SUPPORT: CardId = CardId(321_001);
    /// An event whose skill has no script.
    pub const UNWRITTEN: CardId = CardId(332_001);
    pub const EVENT_SKILL: u32 = 3_300_001;
    pub const FILLER_EVENTS: u32 = 15;

    fn standard() -> Self {
        let mut catalog = Self::default().rule(Self::RULE.0, 2, &[101, 102, 106, 115, 116]);
        for (id, element, name) in [
            (1101, Element::Cryo, "Ice"),
            (1201, Element::Hydro, "Water"),
            (1301, Element::Pyro, "Fire"),
            (1701, Element::Dendro, "Grass"),
        ] {
            let skills = [id * 10 + 1, id * 10 + 2, id * 10 + 3];
            let own = CostKind::Element(element);
            catalog = catalog
                .character(id, 10, 2, element, &skills)
                .skill(
                    skills[0],
                    "Effect_Damage_Physic_2",
                    SkillTag::Normal,
                    &[(own, 1), (CostKind::Unaligned, 2)],
                    1,
                )
                .skill(
                    skills[1],
                    &format!("Effect_Damage_{name}_3"),
                    SkillTag::Elemental,
                    &[(own, 3)],
                    1,
                )
                .skill(
                    skills[2],
                    &format!("Effect_Damage_{name}_5"),
                    SkillTag::Burst,
                    &[(own, 3), (CostKind::Energy, 2)],
                    0,
                );
        }

        for (id, first, second) in [
            (101, Element::Cryo, Element::Pyro),
            (102, Element::Hydro, Element::Pyro),
            (106, Element::Cryo, Element::Hydro),
            (115, Element::Pyro, Element::Dendro),
            (116, Element::Hydro, Element::Dendro),
        ] {
            catalog = catalog.reaction(id, first, second, id).skill(
                id,
                "Effect_Damage_Physic_1",
                SkillTag::Passive,
                &[],
                0,
            );
        }

        catalog = catalog.skill(
            Self::EVENT_SKILL,
            "Effect_Damage_Physic_1",
            SkillTag::Normal,
            &[],
            0,
        );
        for offset in 0..Self::FILLER_EVENTS {
            catalog = catalog.card(
                Self::EVENT.0 + offset,
                GcgCardType::Event,
                &[(CostKind::Unaligned, 1)],
                &[Self::EVENT_SKILL],
            );
        }

        catalog
            .card(
                Self::LEGEND.0,
                GcgCardType::Event,
                &[(CostKind::Legend, 1)],
                &[Self::EVENT_SKILL],
            )
            .card(
                Self::SUPPORT.0,
                GcgCardType::Assist,
                &[(CostKind::Unaligned, 1)],
                &[],
            )
            .skill(3_320_011, "Card_Event_332001", SkillTag::Normal, &[], 0)
            .card(Self::UNWRITTEN.0, GcgCardType::Event, &[], &[3_320_011])
    }

    /// Cryo, Hydro and Pyro with two of each filler event.
    pub fn deck() -> DeckList {
        let cards = (0..Self::FILLER_EVENTS)
            .flat_map(|offset| [CardId(Self::EVENT.0 + offset); 2])
            .collect();

        DeckList {
            characters: vec![CardId(1101), CardId(1201), CardId(1301)],
            cards,
        }
    }

    pub fn character(
        mut self,
        id: u32,
        hp: u32,
        max_energy: u32,
        element: Element,
        skills: &[u32],
    ) -> Self {
        self.characters.retain(|row| row.id != id);
        self.characters.push(GcgCharRow {
            id,
            hp,
            max_energy,
            skill_list: skills.to_vec(),
            tag_list: vec![format!("GCG_TAG_ELEMENT_{}", tag_name(element))],
            tokens: Vec::new(),
            is_remove_after_die: false,
        });

        self
    }

    /// Each of `ids` leaves the character zone once defeated.
    pub fn remove_after_die(mut self, ids: &[u32]) -> Self {
        for row in &mut self.characters {
            row.is_remove_after_die |= ids.contains(&row.id);
        }

        self
    }

    pub fn skill(
        mut self,
        id: u32,
        script: &str,
        tag: SkillTag,
        cost: &[(CostKind, u8)],
        energy_recharge: u32,
    ) -> Self {
        self.skills.retain(|row| row.id != id);
        self.skills.push(GcgSkillRow {
            id,
            cost_list: costs(cost),
            energy_recharge,
            skill_tag_list: vec![skill_tag(tag)],
            skill_json: script.to_owned(),
            choose_target_list: Vec::new(),
            not_active: false,
        });

        self
    }

    pub fn card(
        mut self,
        id: u32,
        card_type: GcgCardType,
        cost: &[(CostKind, u8)],
        skills: &[u32],
    ) -> Self {
        self.cards.retain(|row| row.id != id);
        self.cards.push(GcgCardRow {
            id,
            card_type,
            cost_list: costs(cost),
            skill_list: skills.to_vec(),
            tag_list: Vec::new(),
            choose_target_list: Vec::new(),
            is_can_obtain: true,
            token_to_show: String::new(),
            tokens: Vec::new(),
        });

        self
    }

    pub fn reaction(mut self, id: u32, first: Element, second: Element, skill: u32) -> Self {
        self.reactions.retain(|row| row.id != id);
        self.reactions.push(GcgReactionRow {
            id,
            element_type1: gcg_element(first),
            element_type2: gcg_element(second),
            skill_id: skill,
        });

        self
    }

    pub fn rule(mut self, id: u32, draw_per_round: u32, reactions: &[u32]) -> Self {
        self.rules.retain(|row| row.id != id);
        self.rules.push(GcgRuleRow {
            id,
            draw_card_num: draw_per_round,
            element_reaction_list: reactions.to_vec(),
            init_time_out: 100,
            disconnect_time_out: 0,
            first_draw_num: 5,
            second_draw_num: 5,
            hand_card_limit: 10,
            ..GcgRuleRow::default()
        });

        self
    }

    /// A `Server/Gcg/Skill/<name>.json` file.
    pub fn script(mut self, name: &str, json: &str) -> Self {
        self.scripts
            .insert(name.to_owned(), Box::from(json.as_bytes()));

        self
    }

    /// A `Gcg_DeclaredValueSet/<name>.json` file of damage values by key.
    pub fn declared(mut self, name: &str, values: &[(i32, i32)]) -> Self {
        let values = values
            .iter()
            .map(|&(key, value)| (key, GcgDeclaredValue::Damage { value }));
        self.declared_values
            .insert(name.to_owned(), values.collect());

        self
    }

    /// Marks skill `id` `notActive`.
    pub fn not_active(mut self, id: u32) -> Self {
        for row in &mut self.skills {
            if row.id == id {
                row.not_active = true;
            }
        }

        self
    }

    /// Replaces the `tagList` of card `id`.
    pub fn tags(mut self, id: u32, tags: &[&str]) -> Self {
        for row in &mut self.cards {
            if row.id == id {
                row.tag_list = tags.iter().map(|tag| (*tag).to_owned()).collect();
            }
        }

        self
    }

    /// Replaces the `tokenToShow` of card `id`.
    pub fn shown_token(mut self, id: u32, token: &str) -> Self {
        for row in &mut self.cards {
            if row.id == id {
                token.clone_into(&mut row.token_to_show);
            }
        }

        self
    }

    /// Replaces the `chooseTargetList` of card `id`.
    pub fn choose(mut self, id: u32, choose: &[u32]) -> Self {
        for row in &mut self.cards {
            if row.id == id {
                row.choose_target_list = choose.to_vec();
            }
        }

        self
    }

    /// Replaces the starting tokens of the character or card row `id`, as `(name, value)`.
    pub fn row_tokens(mut self, id: u32, tokens: &[(&str, i32)]) -> Self {
        let tokens: Vec<GcgRowToken> = tokens
            .iter()
            .map(|(token, value)| GcgRowToken { token: (*token).to_owned(), value: *value })
            .collect();
        for row in self.characters.iter_mut().filter(|row| row.id == id) {
            row.tokens.clone_from(&tokens);
        }

        for row in self.cards.iter_mut().filter(|row| row.id == id) {
            row.tokens.clone_from(&tokens);
        }

        self
    }

    /// Adds to the `tagList` of character `id`.
    pub fn character_tags(mut self, id: u32, tags: &[&str]) -> Self {
        for row in &mut self.characters {
            if row.id == id {
                row.tag_list
                    .extend(tags.iter().map(|tag| (*tag).to_owned()));
            }
        }

        self
    }

    /// A `GCGChooseExcelConfigData` row.
    pub fn choose_row(mut self, row: GcgChooseRow) -> Self {
        self.chooses.retain(|old| old.id != row.id);
        self.chooses.push(row);

        self
    }

    /// A `Server/Gcg/CardAi.json` row.
    pub fn card_ai(mut self, row: GcgCardAiRow) -> Self {
        self.card_ais.retain(|old| old.card_id != row.card_id);
        self.card_ais.push(row);

        self
    }

    /// A `Server/Gcg/SkillAi.json` row.
    pub fn skill_ai(mut self, row: GcgSkillAiRow) -> Self {
        self.skill_ais.retain(|old| old.skill_id != row.skill_id);
        self.skill_ais.push(row);

        self
    }

    /// A `Server/Gcg/CharacterAi.json` row.
    pub fn max_intentions(mut self, character_id: u32, max_intentions: u32) -> Self {
        self.character_ais
            .push(GcgCharacterAiRow { character_id, max_intentions });

        self
    }

    /// A `Server/Gcg/CardPreview.json` row.
    pub fn card_preview(mut self, card_id: u32) -> Self {
        self.card_previews.push(GcgCardPreviewRow { card_id });

        self
    }

    /// The standard rule's opening hands and hand limit.
    pub fn hands(mut self, first: u32, second: u32, limit: u32) -> Self {
        for row in &mut self.rules {
            if row.id == Self::RULE.0 {
                (row.first_draw_num, row.second_draw_num) = (first, second);
                row.hand_card_limit = limit;
            }
        }

        self
    }

    /// The standard rule's `turnTime` and bonus pools, in seconds as the row holds them.
    pub fn rule_timers(mut self, turn: u32, start: u32, roll: u32, round: u32) -> Self {
        for row in &mut self.rules {
            if row.id == Self::RULE.0 {
                row.turn_time = turn;
                (row.start_bonus_time, row.roll_bonus_time, row.round_time) = (start, roll, round);
            }
        }

        self
    }

    pub fn tables(self) -> GcgTables {
        GcgTables {
            characters: table(self.characters),
            cards: table(self.cards),
            skills: table(self.skills),
            reactions: table(self.reactions),
            rules: table(self.rules),
            card_ais: table(self.card_ais),
            skill_ais: table(self.skill_ais),
            character_ais: table(self.character_ais),
            card_previews: table(self.card_previews),
            chooses: table(self.chooses),
            limits: GcgLimits {
                deck_size: 30,
                character_count: 3,
                copy_limit: 2,
                round_limit: 15,
            },
            scripts: self.scripts,
            declared_values: self.declared_values,
            ..GcgTables::default()
        }
    }

    pub fn try_build(self) -> Result<CardCatalog, Vec<CatalogError>> {
        CardCatalog::load(&self.tables())
    }

    pub fn build(self) -> CardCatalog {
        self.try_build().expect("test catalog loads")
    }
}

fn table<R: Row>(rows: Vec<R>) -> Table<R> {
    Table::from_rows("test", rows).expect("unique test rows")
}

fn costs(cost: &[(CostKind, u8)]) -> Vec<GcgCost> {
    cost.iter()
        .map(|&(kind, count)| GcgCost {
            cost_type: cost_type(kind),
            count: u32::from(count),
        })
        .collect()
}

fn cost_type(kind: CostKind) -> GcgCostType {
    match kind {
        CostKind::Element(Element::Cryo) => GcgCostType::DiceCryo,
        CostKind::Element(Element::Hydro) => GcgCostType::DiceHydro,
        CostKind::Element(Element::Pyro) => GcgCostType::DicePyro,
        CostKind::Element(Element::Electro) => GcgCostType::DiceElectro,
        CostKind::Element(Element::Anemo) => GcgCostType::DiceAnemo,
        CostKind::Element(Element::Geo) => GcgCostType::DiceGeo,
        CostKind::Element(Element::Dendro) => GcgCostType::DiceDendro,
        CostKind::Matching => GcgCostType::DiceSame,
        CostKind::Unaligned => GcgCostType::DiceVoid,
        CostKind::Energy => GcgCostType::Energy,
        CostKind::Legend => GcgCostType::Legend,
        CostKind::SpecialEnergy => GcgCostType::SpecialEnergy,
        CostKind::SkirkSpecialEnergy => GcgCostType::SkirkSpecialEnergy,
    }
}

fn skill_tag(tag: SkillTag) -> GcgSkillTag {
    match tag {
        SkillTag::Normal => GcgSkillTag::Normal,
        SkillTag::Elemental => GcgSkillTag::Elemental,
        SkillTag::Burst => GcgSkillTag::Burst,
        SkillTag::Passive => GcgSkillTag::Passive,
        SkillTag::Vehicle => GcgSkillTag::Vehicle,
    }
}

fn gcg_element(element: Element) -> GcgElement {
    match element {
        Element::Cryo => GcgElement::Cryo,
        Element::Hydro => GcgElement::Hydro,
        Element::Pyro => GcgElement::Pyro,
        Element::Electro => GcgElement::Electro,
        Element::Anemo => GcgElement::Anemo,
        Element::Geo => GcgElement::Geo,
        Element::Dendro => GcgElement::Dendro,
    }
}

fn tag_name(element: Element) -> &'static str {
    match element {
        Element::Cryo => "CRYO",
        Element::Hydro => "HYDRO",
        Element::Pyro => "PYRO",
        Element::Electro => "ELECTRO",
        Element::Anemo => "ANEMO",
        Element::Geo => "GEO",
        Element::Dendro => "DENDRO",
    }
}

#[cfg(test)]
pub(crate) use duels::*;

#[cfg(test)]
mod duels {
    use std::collections::BTreeMap;

    use open_shen_resources::GcgCardType;

    use super::TestCatalog;
    use crate::catalog::{CardCatalog, SkillTag};
    use crate::dice::{CostKind, Dice, DieFace};
    use crate::ids::{CardGuid, CardId, Controller, DuelTime, SkillId};
    use crate::ops::Operation;
    use crate::resolve::Action;
    use crate::script::trigger::ScriptCtx;
    use crate::script::{Effect, Place};
    use crate::setup::{DuelMode, DuelSetup, FirstHand, PhaseTimers, SeatKind, SeatSetup};
    use crate::state::{Duel, Life, Zone};
    use crate::view::output::{Msg, Pack};

    pub(crate) const T0: DuelTime = DuelTime(0);

    /// Adds card `id` whose one skill, `id * 10`, runs `body`: the script's fields after `name`.
    pub(crate) fn with_card(
        catalog: TestCatalog,
        id: u32,
        card_type: GcgCardType,
        body: &str,
    ) -> TestCatalog {
        let skill = id * 10;
        let name = format!("Test_{id}");
        let json = match body {
            "" => format!(r#"{{"name": "{name}"}}"#),
            _ => format!(r#"{{"name": "{name}", {body}}}"#),
        };

        catalog
            .skill(skill, &name, SkillTag::Passive, &[], 0)
            .card(id, card_type, &[(CostKind::Unaligned, 1)], &[skill])
            .script(&name, &json)
    }

    /// Resolves one effect as if `this` ran it from a skill with no declared values.
    pub(crate) fn run(duel: &mut Duel, catalog: &CardCatalog, this: CardGuid, effect: Effect) {
        let ctx = ScriptCtx::new(this, SkillId(0));
        duel.resolve(catalog, vec![Action::Effect { ctx, effect }]);
    }

    /// Creates card `id` from `owner`'s active character and returns the newest guid.
    pub(crate) fn create(
        duel: &mut Duel,
        catalog: &CardCatalog,
        owner: Controller,
        id: u32,
        place: Place,
    ) -> CardGuid {
        let this = duel.active(owner).unwrap();
        run(
            duel,
            catalog,
            this,
            Effect::CreateCard {
                card: CardId(id),
                place,
                max_stack: None,
                duration: None,
                counter: None,
                one_per_side: false,
                usage: None,
                shield: None,
                prepare: None,
            },
        );

        CardGuid::new(duel.next_guid - 1).unwrap()
    }

    /// Two test decks, A first, no timers.
    pub(crate) fn setup() -> DuelSetup {
        let seat = SeatSetup {
            kind: SeatKind::Built,
            deck: TestCatalog::deck(),
            card_faces: BTreeMap::new(),
            card_back: 0,
            field_show: 0,
            hp_override: Vec::new(),
            pve_rule: None,
            reserve: Vec::new(),
            opening: None,
            fixed_rolls: Vec::new(),
            starting_cards: Vec::new(),
        };

        DuelSetup {
            rule: TestCatalog::RULE,
            first: FirstHand::Fixed(Controller::A),
            seats: [seat.clone(), seat],
            timers: None,
            mode: DuelMode::default(),
            last_round: None,
        }
    }

    /// `setup` with every wait timed: turn 1s, pools of 0s to open, 1s to reroll, 2s a round.
    pub(crate) fn timed() -> DuelSetup {
        let mut setup = setup();
        setup.timers = Some(PhaseTimers {
            turn_ms: 1000,
            start_bonus_ms: 0,
            roll_bonus_ms: 1000,
            round_bonus_ms: 2000,
        });

        setup
    }

    pub(crate) fn started(catalog: &CardCatalog, setup: DuelSetup, seed: u64) -> Duel {
        let mut duel = Duel::new(catalog, setup, seed).unwrap();
        duel.start(catalog, T0);

        duel
    }

    /// Keeps both hands, puts the characters at `actives` on stage and keeps the dice.
    pub(crate) fn to_main(catalog: &CardCatalog, duel: &mut Duel, actives: [usize; 2]) {
        for controller in Controller::ALL {
            let op = Operation::Redraw { cards: Vec::new() };
            duel.apply(catalog, controller, op, T0).unwrap();
        }

        for controller in Controller::ALL {
            let character = duel.field(controller).characters[actives[controller.index()]];
            let op = Operation::SelectOnStage { character, dice: Vec::new() };
            duel.apply(catalog, controller, op, T0).unwrap();
        }

        for controller in Controller::ALL {
            let op = Operation::Reroll { dice: Vec::new() };
            duel.apply(catalog, controller, op, T0).unwrap();
        }
    }

    /// A's turn in round 1 of a standard duel with the given actives.
    pub(crate) fn in_main(catalog: &CardCatalog, actives: [usize; 2]) -> Duel {
        let mut duel = started(catalog, setup(), 1);
        to_main(catalog, &mut duel, actives);

        duel
    }

    pub(crate) fn give_omni(duel: &mut Duel, who: Controller, count: usize) {
        duel.fields[who.index()].dice = Dice::new(vec![DieFace::Omni; count]);
    }

    /// Puts a fresh card of `id` into `who`'s hand.
    pub(crate) fn add_to_hand(duel: &mut Duel, who: Controller, id: u32) -> CardGuid {
        let guid = duel.add_card(CardId(id), who, Zone::Hand);
        duel.fields[who.index()].hand.push(guid);

        guid
    }

    pub(crate) fn set_hp(duel: &mut Duel, character: CardGuid, hp: u32) {
        let state = duel.character_mut(character).unwrap();
        state.hp = hp;

        if hp == 0 {
            state.life = Life::Defeated;
        }
    }

    pub(crate) fn msgs(packs: &[Pack]) -> Vec<&Msg> {
        packs.iter().flat_map(|pack| &pack.msgs).collect()
    }

    /// Both sides pass, then both keep their next dice.
    pub(crate) fn pass_round(catalog: &CardCatalog, duel: &mut Duel) -> Vec<Pack> {
        let first = duel.current();
        let mut packs = duel.apply(catalog, first, Operation::Pass, T0).unwrap();
        packs.extend(
            duel.apply(catalog, first.other(), Operation::Pass, T0)
                .unwrap(),
        );
        for controller in Controller::ALL {
            if duel.awaiting().waits_for(controller) {
                let op = Operation::Reroll { dice: Vec::new() };
                packs.extend(duel.apply(catalog, controller, op, T0).unwrap());
            }
        }

        packs
    }
}
