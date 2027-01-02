#[cfg(test)]
mod pack_cards;
#[cfg(test)]
mod pack_opponents;
mod tag;

use std::collections::{BTreeMap, BTreeSet};

use open_shen_resources::{
    GcgCardAiRow, GcgCardRow, GcgCardType, GcgCharRow, GcgCharacterAiRow, GcgChooseCamp,
    GcgChooseCond, GcgChooseRow, GcgChooseSortType, GcgCost, GcgCostType, GcgDeclaredValue,
    GcgElement, GcgLimits, GcgRowToken, GcgRuleRow, GcgSkillAiRow, GcgSkillRow, GcgSkillTag,
    GcgTables, Table,
};
use serde::Deserialize;

use crate::damage::DamageElement;
use crate::dice::{Cost, CostItem, CostKind, Element};
use crate::error::CatalogError;
use crate::ids::{CardId, DeckId, RuleId, SkillId, TokenKey};
use crate::script::builtin::with_builtins;
use crate::script::{CardTag, DeclaredValues, SkillScript};
use crate::setup::{DeckList, PhaseTimers};

/// Bump when an engine change alters the outcome of some operation list, so 037 settles rooms.
pub const RULES_REVISION: u32 = 32;

/// A monster character without an AI row, as most rows say.
const DEFAULT_MAX_INTENTIONS: usize = 2;

/// The `chooseTargetList` entry for one of the owner's defeated characters (Teyvat Fried Egg).
const CHOOSE_DEFEATED: u32 = 105;

/// Opening hand size when the rule row sets none.
const DEFAULT_OPENING_HAND: u32 = 4;
/// Hand limit when the rule row sets none.
const DEFAULT_HAND_LIMIT: u32 = 99;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CharacterDef {
    pub id: CardId,
    pub hp: u32,
    pub max_energy: u32,
    /// From its `GCG_TAG_ELEMENT_*` tag, which sorts its owner's dice.
    pub element: Option<Element>,
    pub skills: Vec<SkillId>,
    pub tags: Vec<CardTag>,
    /// Its row's Automatic Artistry, Fighting Spirit and Serpent's Subtlety, set at setup.
    pub starting_tokens: BTreeMap<TokenKey, i32>,
    /// `isRemoveAfterDie`: once defeated it leaves the character zone.
    pub remove_after_die: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum CardKind {
    Event,
    /// Equipment and talents, attached to a character.
    Modify,
    Assist,
    Summon,
    State,
    OnStage,
    Attachment,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardDef {
    pub id: CardId,
    pub kind: CardKind,
    /// `None` when a cost kind is one this engine cannot pay.
    pub cost: Option<Cost>,
    pub skills: Vec<SkillId>,
    pub tags: Vec<CardTag>,
    /// Its chosen target is one of its owner's defeated characters, not a card in play.
    pub targets_defeated: bool,
    /// Its row's Automatic Artistry tokens, read while the card holds no live value of its own.
    pub abc_tokens: BTreeMap<TokenKey, i32>,
    /// Its row's usages, shield and counter, which a card in play from the start holds.
    pub starting_tokens: BTreeMap<TokenKey, i32>,
    /// The AI's summon target sort `TOKEN_TO_SHOW` reads it.
    ///
    /// `None` reads 0.
    pub token_to_show: Option<TokenKey>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize)]
pub enum SkillTag {
    Normal,
    Elemental,
    Burst,
    Passive,
    Vehicle,
}

/// `Effect_Damage_<Element>_<N>`: `N` of that element to the opposing active character.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GenericDamage {
    pub element: DamageElement,
    pub amount: u32,
}

/// Who an `Effect_ABC_Damage*` skill hits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttackReach {
    OpponentActive,
    /// `Effect_ABC_DamageAll_<Element>`.
    Opponents,
}

/// `Effect_ABC_Damage_<Element>`: the user's Automatic Artistry ATK of that element.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttackDamage {
    pub element: DamageElement,
    pub reach: AttackReach,
}

/// How a skill runs.
///
/// A skill with neither a script nor a generic name is `Unwritten`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkillRun {
    Generic(GenericDamage),
    Attack(AttackDamage),
    /// The parsed `Server/Gcg/Skill/` file named by `SkillDef::script`.
    Script,
    Unwritten,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillDef {
    pub id: SkillId,
    pub cost: Option<Cost>,
    pub tag: Option<SkillTag>,
    pub energy_recharge: u32,
    pub script: String,
    pub run: SkillRun,
    /// Never used directly (`notActive`), as a prepared skill.
    pub not_active: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reaction {
    pub id: u32,
    pub skill: SkillId,
}

/// `GCGElementReactionExcelConfigData` by unordered element pair, rows in id order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReactionTable {
    pairs: BTreeMap<(Element, Element), Vec<Reaction>>,
}

impl ReactionTable {
    /// The first row for the pair that `enabled` (a rule's `elementReactionList`) allows.
    pub fn find(&self, first: Element, second: Element, enabled: &[u32]) -> Option<Reaction> {
        let rows = self.pairs.get(&pair(first, second))?;

        rows.iter()
            .find(|reaction| enabled.contains(&reaction.id))
            .copied()
    }

    /// Row `to`, when it shares row `from`'s element pair.
    pub(crate) fn paired(&self, from: u32, to: u32) -> Option<Reaction> {
        let rows = self
            .pairs
            .values()
            .find(|rows| rows.iter().any(|reaction| reaction.id == from))?;

        rows.iter().find(|reaction| reaction.id == to).copied()
    }

    fn by_id(&self, id: u32) -> Option<Reaction> {
        self.pairs
            .values()
            .flatten()
            .find(|reaction| reaction.id == id)
            .copied()
    }

    fn insert(&mut self, first: Element, second: Element, reaction: Reaction) {
        let rows = self.pairs.entry(pair(first, second)).or_default();
        rows.push(reaction);
        rows.sort_by_key(|reaction| reaction.id);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleConfig {
    pub id: RuleId,
    pub draw_per_round: u32,
    pub reactions: Vec<u32>,
    pub round_limit: u32,
    /// `initTimeOut`, the host's wait for every client to load before `Duel::start`.
    pub init_timeout_ms: Option<u64>,
    /// The opening hand of the side that acts first.
    pub first_hand: u32,
    pub second_hand: u32,
    pub hand_limit: u32,
    /// `None` for a row without them, which runs no timer unless multi's override sets one.
    pub timers: Option<PhaseTimers>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DeckLimits {
    pub deck_size: usize,
    pub character_count: usize,
    pub copy_limit: usize,
}

/// The card's AI columns, which only the NPC's card plans read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CardAi {
    pub priority_fix: i32,
    /// 0 is no bound, as is `max_dice`.
    pub min_dice: usize,
    pub max_dice: usize,
    /// Not planned while its owner has one of these in play.
    pub blocking: Vec<CardId>,
    /// `GCGTagType` values, where a character already holding a card with one is no target.
    pub target_exclude: Vec<u32>,
}

/// The skill's AI columns, which only the NPC's skill plans read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SkillAi {
    /// Held back while `blocking_count` of these are own cards in play.
    ///
    /// Empty blocks nothing.
    pub blocking: Vec<CardId>,
    pub blocking_count: u32,
    /// Held back while its side has this many summons, where 0 is no limit.
    pub blocking_summons: u32,
    /// A use the trees' per-round skill limit does not count.
    pub not_in_skill_limit: bool,
}

/// One `chooseTargetList` entry of a card.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ChooseConfig {
    pub(crate) camp: GcgChooseCamp,
    /// `Unknown` for an id the table lacks, which no target choice supports.
    pub(crate) kind: GcgCardType,
    pub(crate) tags: Vec<CardTag>,
    pub(crate) conds: Vec<GcgChooseCond>,
    pub(crate) sorts: Vec<ChooseSort>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ChooseSort {
    pub(crate) kind: GcgChooseSortType,
    pub(crate) larger: bool,
    /// `None` for `GCG_TAG_NONE`, which is skipped.
    pub(crate) tag: Option<CardTag>,
}

/// Everything a duel reads from the pack, by id.
#[derive(Clone, Debug, Default)]
pub struct CardCatalog {
    characters: BTreeMap<CardId, CharacterDef>,
    cards: BTreeMap<CardId, CardDef>,
    skills: BTreeMap<SkillId, SkillDef>,
    reactions: ReactionTable,
    rules: BTreeMap<RuleId, RuleConfig>,
    decks: BTreeMap<DeckId, DeckList>,
    limits: DeckLimits,
    scripts: BTreeMap<String, SkillScript>,
    script_bytes: BTreeMap<String, Box<[u8]>>,
    declared: BTreeMap<String, DeclaredValues>,
    /// Left out of `fingerprint`, as is `choose`: AI moves are replayed, never re-decided.
    card_ai: BTreeMap<CardId, CardAi>,
    /// Only its blocking cards enter `fingerprint`: a replay plans intentions anew.
    skill_ai: BTreeMap<SkillId, SkillAi>,
    max_intentions: BTreeMap<CardId, usize>,
    /// Cards flagged for preview, left out of `fingerprint` since previews change nothing.
    previewed: BTreeSet<CardId>,
    /// Each card's `chooseTargetList` resolved, with no entry for a card without one.
    choose: BTreeMap<CardId, Vec<ChooseConfig>>,
}

impl CardCatalog {
    pub fn load(tables: &GcgTables) -> Result<Self, Vec<CatalogError>> {
        let mut errors = Vec::new();

        let files = with_builtins(tables);
        let scripts = parse_scripts(&files, &mut errors);
        let skills: BTreeMap<SkillId, SkillDef> = tables
            .skills
            .iter()
            .map(|row| (SkillId(row.id), skill_def(row, &scripts)))
            .collect();

        check_listed_skills(tables, &skills, &mut errors);
        let reactions = reaction_table(tables, &skills, &mut errors);
        let declared = declared_values(tables);
        check_scripts(tables, &scripts, &skills, &declared, &mut errors);
        if !errors.is_empty() {
            return Err(errors);
        }

        Ok(Self::build(
            tables, scripts, files, skills, reactions, declared,
        ))
    }

    fn build(
        tables: &GcgTables,
        scripts: BTreeMap<String, SkillScript>,
        files: BTreeMap<String, Box<[u8]>>,
        skills: BTreeMap<SkillId, SkillDef>,
        reactions: ReactionTable,
        declared: BTreeMap<String, DeclaredValues>,
    ) -> Self {
        Self {
            characters: tables.characters.iter().map(character_def).collect(),
            cards: tables.cards.iter().map(card_def).collect(),
            skills,
            reactions,
            rules: rules(tables),
            decks: tables
                .decks
                .iter()
                .map(|row| {
                    (
                        DeckId(row.id),
                        deck_list(&row.character_list, &row.card_list),
                    )
                })
                .collect(),
            limits: deck_limits(tables.limits),
            scripts,
            script_bytes: files,
            declared,
            card_ai: tables.card_ais.iter().map(card_ai).collect(),
            skill_ai: tables.skill_ais.iter().map(skill_ai).collect(),
            max_intentions: tables.character_ais.iter().map(max_intentions).collect(),
            previewed: tables
                .card_previews
                .iter()
                .map(|row| CardId(row.card_id))
                .collect(),
            choose: tables
                .cards
                .iter()
                .filter(|row| !row.choose_target_list.is_empty())
                .map(|row| (CardId(row.id), choose_configs(row, &tables.chooses)))
                .collect(),
        }
    }

    /// True when the card is known, every skill of it can run and every card it creates is too.
    pub fn is_playable(&self, card: CardId) -> bool {
        self.playable_within(card, &mut BTreeSet::new())
    }

    /// `seen` breaks a script that creates its own card, which is a refresh.
    fn playable_within(&self, card: CardId, seen: &mut BTreeSet<CardId>) -> bool {
        if !seen.insert(card) {
            return true;
        }

        let (cost_known, skills) = match (self.characters.get(&card), self.cards.get(&card)) {
            (Some(character), _) => (true, &character.skills),
            (None, Some(card)) => (card.cost.is_some(), &card.skills),
            (None, None) => return false,
        };

        if !cost_known || !skills.iter().all(|skill| self.can_run(*skill)) {
            return false;
        }

        let scripts: Vec<&SkillScript> = skills
            .iter()
            .filter_map(|skill| self.script(*skill))
            .collect();
        let converts_to_runnable = |id: u32| {
            self.reactions
                .by_id(id)
                .is_some_and(|reaction| self.can_run(reaction.skill))
        };

        let mut converted = scripts
            .iter()
            .flat_map(|script| script.converted_reactions());
        if !converted.all(converts_to_runnable) {
            return false;
        }

        let created: Vec<CardId> = scripts
            .iter()
            .flat_map(|script| [script.created_cards(), script.henshin_cards()])
            .flatten()
            .collect();

        created
            .into_iter()
            .all(|created| self.playable_within(created, seen))
    }

    /// Characters and cards of `deck` that are not playable, sorted, each once.
    pub fn unplayable(&self, deck: &DeckList) -> Vec<CardId> {
        let mut unplayable: Vec<CardId> = deck
            .characters
            .iter()
            .chain(&deck.cards)
            .copied()
            .filter(|card| !self.is_playable(*card))
            .collect();
        unplayable.sort_unstable();
        unplayable.dedup();

        unplayable
    }

    /// Skills of the reactions `rule` enables that cannot run, sorted, each once.
    pub fn unrunnable_reactions(&self, rule: &RuleConfig) -> Vec<SkillId> {
        let mut skills: Vec<SkillId> = Vec::new();
        for reaction in self.reactions.pairs.values().flatten() {
            if rule.reactions.contains(&reaction.id) && !self.can_run(reaction.skill) {
                skills.push(reaction.skill);
            }
        }

        skills.sort_unstable();
        skills.dedup();

        skills
    }

    fn can_run(&self, skill: SkillId) -> bool {
        self.skills
            .get(&skill)
            .is_some_and(|skill| skill.cost.is_some() && skill.run != SkillRun::Unwritten)
    }

    /// The parsed script a `SkillRun::Script` skill runs.
    pub fn script(&self, skill: SkillId) -> Option<&SkillScript> {
        let def = self.skills.get(&skill)?;

        self.scripts.get(&def.script)
    }

    /// The skill's `Gcg_DeclaredValueSet` numbers, by its `skillJson` name.
    pub fn declared(&self, skill: SkillId) -> Option<&DeclaredValues> {
        let def = self.skills.get(&skill)?;

        self.declared.get(&def.script)
    }

    pub fn character(&self, id: CardId) -> Option<&CharacterDef> {
        self.characters.get(&id)
    }

    pub fn card(&self, id: CardId) -> Option<&CardDef> {
        self.cards.get(&id)
    }

    pub fn skill(&self, id: SkillId) -> Option<&SkillDef> {
        self.skills.get(&id)
    }

    /// The skills card `id` runs as it is played or created.
    ///
    /// A Technique waits to be used.
    pub(crate) fn entry_skills(&self, id: CardId) -> Vec<SkillId> {
        let technique = |skill: &SkillId| {
            self.skill(*skill)
                .is_some_and(|def| def.tag == Some(SkillTag::Vehicle))
        };

        self.card(id).map_or_else(Vec::new, |def| {
            def.skills
                .iter()
                .copied()
                .filter(|skill| !technique(skill))
                .collect()
        })
    }

    pub fn rule(&self, id: RuleId) -> Option<&RuleConfig> {
        self.rules.get(&id)
    }

    pub fn deck(&self, id: DeckId) -> Option<&DeckList> {
        self.decks.get(&id)
    }

    pub fn card_ai(&self, id: CardId) -> Option<&CardAi> {
        self.card_ai.get(&id)
    }

    pub fn skill_ai(&self, id: SkillId) -> Option<&SkillAi> {
        self.skill_ai.get(&id)
    }

    /// How many skills a monster character may plan for one round, `usize::MAX` for no limit.
    pub(crate) fn max_intentions(&self, id: CardId) -> usize {
        self.max_intentions
            .get(&id)
            .copied()
            .unwrap_or(DEFAULT_MAX_INTENTIONS)
    }

    /// The hand card's play is previewed as its turn opens.
    pub fn needs_preview(&self, id: CardId) -> bool {
        self.previewed.contains(&id)
    }

    /// The card's target choices in `chooseTargetList` order.
    ///
    /// Empty for a card that picks none.
    pub(crate) fn choose_configs(&self, id: CardId) -> &[ChooseConfig] {
        self.choose.get(&id).map_or(&[], Vec::as_slice)
    }

    pub fn reactions(&self) -> &ReactionTable {
        &self.reactions
    }

    pub fn limits(&self) -> DeckLimits {
        self.limits
    }

    /// Stable across processes and builds while the rules are unchanged.
    ///
    /// Never `DefaultHasher`.
    pub fn fingerprint(&self) -> u64 {
        self.fingerprint_at(RULES_REVISION)
    }

    fn fingerprint_at(&self, revision: u32) -> u64 {
        let mut out = Vec::new();
        put(&mut out, revision);
        self.write_characters(&mut out);
        self.write_cards(&mut out);
        self.write_skills(&mut out);
        self.write_reactions(&mut out);
        self.write_rules(&mut out);
        self.write_decks(&mut out);
        self.write_scripts(&mut out);
        self.write_declared(&mut out);
        self.write_planning(&mut out);

        xxhash_rust::xxh3::xxh3_64(&out)
    }

    fn write_characters(&self, out: &mut Vec<u8>) {
        put_len(out, self.characters.len());
        for def in self.characters.values() {
            put_all(out, &[def.id.0, def.hp, def.max_energy]);
            put(out, def.element.map_or(0, Element::die_side));
            put_ids(out, def.skills.iter().map(|id| id.0));
            put_len(out, def.tags.len());
            for tag in &def.tags {
                put_bytes(out, tag.0.as_bytes());
            }

            put_tokens(out, &def.starting_tokens);
            put(out, u32::from(def.remove_after_die));
        }
    }

    fn write_cards(&self, out: &mut Vec<u8>) {
        put_len(out, self.cards.len());
        for def in self.cards.values() {
            put_all(out, &[def.id.0, def.kind as u32]);
            put_cost(out, def.cost.as_ref());
            put_ids(out, def.skills.iter().map(|id| id.0));
            put_len(out, def.tags.len());
            for tag in &def.tags {
                put_bytes(out, tag.0.as_bytes());
            }

            put(out, u32::from(def.targets_defeated));
            put_tokens(out, &def.abc_tokens);
            put_tokens(out, &def.starting_tokens);
        }
    }

    fn write_skills(&self, out: &mut Vec<u8>) {
        put_len(out, self.skills.len());
        for def in self.skills.values() {
            put(out, def.id.0);
            put_cost(out, def.cost.as_ref());
            put(out, def.tag.map_or(0, |tag| tag as u32 + 1));
            put(out, def.energy_recharge);
            put(out, u32::from(def.not_active));
            put_bytes(out, def.script.as_bytes());
        }
    }

    fn write_reactions(&self, out: &mut Vec<u8>) {
        put_len(out, self.reactions.pairs.len());
        for ((first, second), reactions) in &self.reactions.pairs {
            put_all(out, &[first.die_side(), second.die_side()]);
            put_len(out, reactions.len());

            for reaction in reactions {
                put_all(out, &[reaction.id, reaction.skill.0]);
            }
        }
    }

    fn write_rules(&self, out: &mut Vec<u8>) {
        put_len(out, self.rules.len());
        for rule in self.rules.values() {
            put_all(out, &[rule.id.0, rule.draw_per_round, rule.round_limit]);
            put_all(out, &[rule.first_hand, rule.second_hand, rule.hand_limit]);
            put_ids(out, rule.reactions.iter().copied());
            let timers = rule.timers.unwrap_or_default();
            for ms in [
                timers.turn_ms,
                timers.start_bonus_ms,
                timers.roll_bonus_ms,
                timers.round_bonus_ms,
            ] {
                out.extend_from_slice(&ms.to_le_bytes());
            }
        }
    }

    fn write_decks(&self, out: &mut Vec<u8>) {
        put_len(out, self.decks.len());
        for (id, deck) in &self.decks {
            put(out, id.0);
            put_ids(out, deck.characters.iter().map(|id| id.0));
            put_ids(out, deck.cards.iter().map(|id| id.0));
        }

        let limits = self.limits;
        put_len(out, limits.deck_size);
        put_len(out, limits.character_count);
        put_len(out, limits.copy_limit);
    }

    fn write_scripts(&self, out: &mut Vec<u8>) {
        put_len(out, self.script_bytes.len());
        for (name, script) in &self.script_bytes {
            put_bytes(out, name.as_bytes());
            put_bytes(out, script);
        }
    }

    fn write_declared(&self, out: &mut Vec<u8>) {
        put_len(out, self.declared.len());
        for (name, values) in &self.declared {
            put_bytes(out, name.as_bytes());
            put_len(out, values.0.len());

            for (key, value) in &values.0 {
                put_all(out, &[key.cast_unsigned(), value.cast_unsigned()]);
            }
        }
    }

    fn write_planning(&self, out: &mut Vec<u8>) {
        put_len(out, self.max_intentions.len());
        for (id, max) in &self.max_intentions {
            put(out, id.0);
            put_len(out, *max);
        }

        put_len(out, self.skill_ai.len());
        for (id, ai) in &self.skill_ai {
            put(out, id.0);
            put_ids(out, ai.blocking.iter().map(|card| card.0));
            put(out, ai.blocking_count);
        }
    }
}

fn put(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_all(out: &mut Vec<u8>, values: &[u32]) {
    for &value in values {
        put(out, value);
    }
}

fn put_len(out: &mut Vec<u8>, len: usize) {
    out.extend_from_slice(&(len as u64).to_le_bytes());
}

fn put_ids(out: &mut Vec<u8>, ids: impl ExactSizeIterator<Item = u32>) {
    put_len(out, ids.len());
    ids.for_each(|id| put(out, id));
}

fn put_tokens(out: &mut Vec<u8>, tokens: &BTreeMap<TokenKey, i32>) {
    put_len(out, tokens.len());
    for (key, value) in tokens {
        put(out, key.0);
        out.extend_from_slice(&value.to_le_bytes());
    }
}

fn put_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    put_len(out, bytes.len());
    out.extend_from_slice(bytes);
}

/// Element costs take their die side.
///
/// The other kinds sit past every side.
fn put_cost(out: &mut Vec<u8>, cost: Option<&Cost>) {
    let Some(cost) = cost else {
        put_len(out, usize::MAX);
        return;
    };

    put_len(out, cost.0.len());

    for item in &cost.0 {
        let kind = match item.kind {
            CostKind::Element(element) => element.die_side(),
            CostKind::Matching => 100,
            CostKind::Unaligned => 101,
            CostKind::Energy => 102,
            CostKind::Legend => 103,
            CostKind::SpecialEnergy => 104,
            CostKind::SkirkSpecialEnergy => 105,
        };
        put_all(out, &[kind, u32::from(item.count)]);
    }
}

fn pair(first: Element, second: Element) -> (Element, Element) {
    (first.min(second), first.max(second))
}

fn element(element: GcgElement) -> Option<Element> {
    match element {
        GcgElement::Cryo => Some(Element::Cryo),
        GcgElement::Hydro => Some(Element::Hydro),
        GcgElement::Pyro => Some(Element::Pyro),
        GcgElement::Electro => Some(Element::Electro),
        GcgElement::Anemo => Some(Element::Anemo),
        GcgElement::Geo => Some(Element::Geo),
        GcgElement::Dendro => Some(Element::Dendro),
        GcgElement::Unknown => None,
    }
}

fn character_def(row: &GcgCharRow) -> (CardId, CharacterDef) {
    let element = row.tag_list.iter().find_map(|tag| {
        let name = tag.strip_prefix("GCG_TAG_ELEMENT_")?;
        Element::ALL
            .into_iter()
            .find(|element| format!("{element:?}").eq_ignore_ascii_case(name))
    });
    let def = CharacterDef {
        id: CardId(row.id),
        hp: row.hp,
        max_energy: row.max_energy,
        element,
        skills: row.skill_list.iter().copied().map(SkillId).collect(),
        tags: row.tag_list.iter().cloned().map(CardTag).collect(),
        starting_tokens: row_tokens(&row.tokens, TokenKey::starting_named),
        remove_after_die: row.is_remove_after_die,
    };

    (def.id, def)
}

fn row_tokens(
    tokens: &[GcgRowToken],
    named: fn(&str) -> Option<TokenKey>,
) -> BTreeMap<TokenKey, i32> {
    tokens
        .iter()
        .filter_map(|token| Some((named(&token.token)?, token.value)))
        .collect()
}

fn card_def(row: &GcgCardRow) -> (CardId, CardDef) {
    let kind = match row.card_type {
        GcgCardType::Event => CardKind::Event,
        GcgCardType::Modify => CardKind::Modify,
        GcgCardType::Assist => CardKind::Assist,
        GcgCardType::Summon => CardKind::Summon,
        GcgCardType::State => CardKind::State,
        GcgCardType::OnStage => CardKind::OnStage,
        GcgCardType::Attachment => CardKind::Attachment,
        GcgCardType::Character | GcgCardType::Unknown => CardKind::Unknown,
    };
    let def = CardDef {
        id: CardId(row.id),
        kind,
        cost: convert_cost(&row.cost_list),
        skills: row.skill_list.iter().copied().map(SkillId).collect(),
        tags: row.tag_list.iter().cloned().map(CardTag).collect(),
        targets_defeated: row.choose_target_list.contains(&CHOOSE_DEFEATED),
        abc_tokens: row_tokens(&row.tokens, TokenKey::abc_named),
        starting_tokens: row_tokens(&row.tokens, TokenKey::shown_named),
        token_to_show: TokenKey::shown_named(&row.token_to_show),
    };

    (def.id, def)
}

/// Every character and card must list skills that exist.
fn check_listed_skills(
    tables: &GcgTables,
    skills: &BTreeMap<SkillId, SkillDef>,
    errors: &mut Vec<CatalogError>,
) {
    let mut check = |owner: CardId, list: &[u32]| {
        let missing = list
            .iter()
            .filter(|id| !skills.contains_key(&SkillId(**id)));
        errors.extend(missing.map(|id| CatalogError::MissingSkill(owner, SkillId(*id))));
    };

    for row in tables.characters.iter() {
        check(CardId(row.id), &row.skill_list);
    }

    for row in tables.cards.iter() {
        check(CardId(row.id), &row.skill_list);
    }
}

fn reaction_table(
    tables: &GcgTables,
    skills: &BTreeMap<SkillId, SkillDef>,
    errors: &mut Vec<CatalogError>,
) -> ReactionTable {
    let mut reactions = ReactionTable::default();
    for row in tables.reactions.iter() {
        let skill = SkillId(row.skill_id);
        if !skills.contains_key(&skill) {
            errors.push(CatalogError::MissingReactionSkill(row.id, skill));
        }

        let (Some(first), Some(second)) = (element(row.element_type1), element(row.element_type2))
        else {
            continue;
        };

        reactions.insert(first, second, Reaction { id: row.id, skill });
    }

    reactions
}

/// Checks each script against the tables: placement, created and henshin cards, declared values.
fn check_scripts(
    tables: &GcgTables,
    scripts: &BTreeMap<String, SkillScript>,
    skills: &BTreeMap<SkillId, SkillDef>,
    declared: &BTreeMap<String, DeclaredValues>,
    errors: &mut Vec<CatalogError>,
) {
    let reaction_scripts: BTreeSet<&str> = tables
        .reactions
        .iter()
        .filter_map(|row| skills.get(&SkillId(row.skill_id)))
        .map(|def| def.script.as_str())
        .collect();
    for (name, script) in scripts {
        if script.misplaces_damage_revise(reaction_scripts.contains(name.as_str())) {
            errors.push(CatalogError::MisplacedDamageRevise(name.clone()));
        }

        let unknown = script
            .created_cards()
            .into_iter()
            .filter(|card| tables.cards.get(card.0).is_none());
        errors.extend(unknown.map(|card| CatalogError::UnknownCreatedCard(name.clone(), card)));

        let unknown = script.henshin_cards().into_iter().filter(|card| {
            tables.cards.get(card.0).is_none() && tables.characters.get(card.0).is_none()
        });
        errors.extend(unknown.map(|card| CatalogError::UnknownHenshinCard(name.clone(), card)));

        let values = declared.get(name);
        let undeclared = script
            .declared_keys()
            .into_iter()
            .filter(|key| values.and_then(|values| values.get(*key)).is_none());
        errors.extend(undeclared.map(|key| CatalogError::UnknownDeclaredValue(name.clone(), key)));
    }
}

fn parse_scripts(
    files: &BTreeMap<String, Box<[u8]>>,
    errors: &mut Vec<CatalogError>,
) -> BTreeMap<String, SkillScript> {
    let mut scripts = BTreeMap::new();
    for (name, bytes) in files {
        match serde_json::from_slice::<SkillScript>(bytes) {
            Ok(script) => {
                scripts.insert(name.clone(), script);
            }
            Err(error) => errors.push(CatalogError::BadScript(name.clone(), error.to_string())),
        }
    }

    scripts
}

/// The numeric declared values of each file.
///
/// The other kinds are no `Value`.
fn declared_values(tables: &GcgTables) -> BTreeMap<String, DeclaredValues> {
    let numbers = |values: &BTreeMap<i32, GcgDeclaredValue>| {
        let numbers = values
            .iter()
            .filter_map(|(key, value)| Some((*key, value.number()?)));
        DeclaredValues(numbers.collect())
    };

    tables
        .declared_values
        .iter()
        .map(|(name, values)| (name.clone(), numbers(values)))
        .collect()
}

fn skill_def(row: &GcgSkillRow, scripts: &BTreeMap<String, SkillScript>) -> SkillDef {
    let tag = row.skill_tag_list.iter().find_map(|tag| match tag {
        GcgSkillTag::Normal => Some(SkillTag::Normal),
        GcgSkillTag::Elemental => Some(SkillTag::Elemental),
        GcgSkillTag::Burst => Some(SkillTag::Burst),
        GcgSkillTag::Passive => Some(SkillTag::Passive),
        GcgSkillTag::Vehicle => Some(SkillTag::Vehicle),
        GcgSkillTag::None | GcgSkillTag::Unknown => None,
    });
    let run = if scripts.contains_key(&row.skill_json) {
        SkillRun::Script
    } else {
        generic_damage(&row.skill_json)
            .map(SkillRun::Generic)
            .or_else(|| attack_damage(&row.skill_json).map(SkillRun::Attack))
            .unwrap_or(SkillRun::Unwritten)
    };

    SkillDef {
        id: SkillId(row.id),
        cost: convert_cost(&row.cost_list),
        tag,
        energy_recharge: row.energy_recharge,
        script: row.skill_json.clone(),
        run,
        not_active: row.not_active,
    }
}

fn convert_cost(list: &[GcgCost]) -> Option<Cost> {
    let mut items = Vec::with_capacity(list.len());
    for cost in list {
        let kind = match cost.cost_type {
            GcgCostType::DiceCryo => CostKind::Element(Element::Cryo),
            GcgCostType::DiceHydro => CostKind::Element(Element::Hydro),
            GcgCostType::DicePyro => CostKind::Element(Element::Pyro),
            GcgCostType::DiceElectro => CostKind::Element(Element::Electro),
            GcgCostType::DiceAnemo => CostKind::Element(Element::Anemo),
            GcgCostType::DiceGeo => CostKind::Element(Element::Geo),
            GcgCostType::DiceDendro => CostKind::Element(Element::Dendro),
            GcgCostType::DiceSame => CostKind::Matching,
            GcgCostType::DiceVoid => CostKind::Unaligned,
            GcgCostType::Energy => CostKind::Energy,
            GcgCostType::Legend => CostKind::Legend,
            GcgCostType::SpecialEnergy => CostKind::SpecialEnergy,
            GcgCostType::SkirkSpecialEnergy => CostKind::SkirkSpecialEnergy,
            GcgCostType::Unknown => return None,
        };
        let count = u8::try_from(cost.count).ok()?;
        items.push(CostItem { kind, count });
    }

    Some(Cost(items))
}

fn rules(tables: &GcgTables) -> BTreeMap<RuleId, RuleConfig> {
    let rule = |row: &GcgRuleRow| RuleConfig {
        id: RuleId(row.id),
        draw_per_round: row.draw_card_num,
        reactions: row.element_reaction_list.clone(),
        round_limit: tables.limits.round_limit,
        init_timeout_ms: (row.init_time_out > 0).then(|| u64::from(row.init_time_out) * 1000),
        first_hand: or_default(row.first_draw_num, DEFAULT_OPENING_HAND),
        second_hand: or_default(row.second_draw_num, DEFAULT_OPENING_HAND),
        hand_limit: or_default(row.hand_card_limit, DEFAULT_HAND_LIMIT),
        timers: row_timers(row),
    };

    tables
        .rules
        .iter()
        .map(|row| (RuleId(row.id), rule(row)))
        .collect()
}

/// The row holds seconds.
fn row_timers(row: &GcgRuleRow) -> Option<PhaseTimers> {
    let ms = |secs: u32| u64::from(secs) * 1000;
    let timers = PhaseTimers {
        turn_ms: ms(row.turn_time),
        start_bonus_ms: ms(row.start_bonus_time),
        roll_bonus_ms: ms(row.roll_bonus_time),
        round_bonus_ms: ms(row.round_time),
    };

    (timers != PhaseTimers::default()).then_some(timers)
}

/// A rule row without the key keeps the rule's own default.
fn or_default(value: u32, default: u32) -> u32 {
    if value == 0 { default } else { value }
}

fn card_ai(row: &GcgCardAiRow) -> (CardId, CardAi) {
    let ai = CardAi {
        priority_fix: row.ai_priority_fix,
        min_dice: usize::try_from(row.min_dice).unwrap_or(usize::MAX),
        max_dice: usize::try_from(row.max_dice).unwrap_or(usize::MAX),
        blocking: row.blocking_card_ids.iter().copied().map(CardId).collect(),
        target_exclude: row.target_exclude_tags.clone(),
    };

    (CardId(row.card_id), ai)
}

fn max_intentions(row: &GcgCharacterAiRow) -> (CardId, usize) {
    let max = match row.max_intentions {
        0 => usize::MAX,
        max => usize::try_from(max).unwrap_or(usize::MAX),
    };

    (CardId(row.character_id), max)
}

fn skill_ai(row: &GcgSkillAiRow) -> (SkillId, SkillAi) {
    let ai = SkillAi {
        blocking: row.blocking_card_ids.iter().copied().map(CardId).collect(),
        blocking_count: row.blocking_card_count,
        blocking_summons: row.blocking_summon_count,
        not_in_skill_limit: row.not_in_skill_limit,
    };

    (SkillId(row.skill_id), ai)
}

fn choose_configs(card: &GcgCardRow, chooses: &Table<GcgChooseRow>) -> Vec<ChooseConfig> {
    card.choose_target_list
        .iter()
        .map(|id| chooses.get(*id).map(choose_config).unwrap_or_default())
        .collect()
}

fn choose_config(row: &GcgChooseRow) -> ChooseConfig {
    let sorts = row.sort_list.iter().filter_map(|sort| {
        Some(ChooseSort {
            kind: sort.kind?,
            larger: sort.larger,
            tag: Some(CardTag(sort.tag.clone())).filter(|tag| tag.wire().is_some()),
        })
    });

    ChooseConfig {
        camp: row.target_camp,
        kind: row.card_type,
        tags: row.tag_list.iter().cloned().map(CardTag).collect(),
        conds: row.cond_list.clone(),
        sorts: sorts.collect(),
    }
}

fn deck_list(characters: &[u32], cards: &[u32]) -> DeckList {
    DeckList {
        characters: characters.iter().copied().map(CardId).collect(),
        cards: cards.iter().copied().map(CardId).collect(),
    }
}

fn deck_limits(limits: GcgLimits) -> DeckLimits {
    let size = |value: u32| usize::try_from(value).expect("a deck limit fits usize");

    DeckLimits {
        deck_size: size(limits.deck_size),
        character_count: size(limits.character_count),
        copy_limit: size(limits.copy_limit),
    }
}

/// `Some` for an `Effect_Damage_<Element>_<N>` name, synthesised instead of a script.
pub fn generic_damage(name: &str) -> Option<GenericDamage> {
    let rest = name.strip_prefix("Effect_Damage_")?;
    let (element, amount) = rest.split_once('_')?;
    let element = named_element(element)?;
    let amount: u32 = amount.parse().ok().filter(|amount| *amount > 0)?;

    Some(GenericDamage { element, amount })
}

/// `Some` for an `Effect_ABC_Damage_<Element>` or `Effect_ABC_DamageAll_<Element>` name.
pub fn attack_damage(name: &str) -> Option<AttackDamage> {
    let rest = name.strip_prefix("Effect_ABC_Damage")?;
    let (reach, element) = match rest.strip_prefix("All_") {
        Some(element) => (AttackReach::Opponents, element),
        None => (AttackReach::OpponentActive, rest.strip_prefix('_')?),
    };
    let element = named_element(element)?;

    Some(AttackDamage { element, reach })
}

/// The element a generic damage skill's name spells.
fn named_element(element: &str) -> Option<DamageElement> {
    let element = match element {
        "Physic" => DamageElement::Physical,
        "Ice" => DamageElement::Of(Element::Cryo),
        "Water" => DamageElement::Of(Element::Hydro),
        "Fire" => DamageElement::Of(Element::Pyro),
        // The Automatic Artistry rows spell Electro `Elc`.
        "Elec" | "Elc" => DamageElement::Of(Element::Electro),
        "Wind" => DamageElement::Of(Element::Anemo),
        "Rock" => DamageElement::Of(Element::Geo),
        "Grass" => DamageElement::Of(Element::Dendro),
        _ => return None,
    };

    Some(element)
}

#[cfg(test)]
mod tests {
    use open_shen_resources::GcgCardType;

    use super::*;
    use crate::testing::{TestCatalog, with_card};

    #[test]
    fn abc_damage_skill_names_hit_the_active_or_every_opponent_with_the_users_attack() {
        let ice = attack_damage("Effect_ABC_Damage_Ice");
        let water = attack_damage("Effect_ABC_DamageAll_Water");

        assert_eq!(
            ice,
            Some(AttackDamage {
                element: DamageElement::Of(Element::Cryo),
                reach: AttackReach::OpponentActive
            })
        );
        assert_eq!(
            water,
            Some(AttackDamage {
                element: DamageElement::Of(Element::Hydro),
                reach: AttackReach::Opponents
            })
        );
        assert_eq!(
            attack_damage("Effect_ABC_Damage_Physic").map(|damage| damage.element),
            Some(DamageElement::Physical)
        );
        assert_eq!(
            attack_damage("Effect_ABC_Damage_Elc").map(|damage| damage.element),
            Some(DamageElement::Of(Element::Electro))
        );

        for name in [
            "Effect_ABC_Damage_Lava",
            "Effect_Damage_Ice_3",
            "_Global_ABC_Empty",
        ] {
            assert_eq!(attack_damage(name), None, "{name}");
        }
    }

    #[test]
    fn a_rows_automatic_artistry_tokens_load_and_the_rest_are_left_out() {
        let catalog = CardCatalog::for_tests()
            .row_tokens(
                1101,
                &[("GCG_TOKEN_ABC_ATK_BASE", 4), ("GCG_TOKEN_ATK_ELEMENT", 2)],
            )
            .row_tokens(TestCatalog::SUPPORT.0, &[("GCG_TOKEN_ABC_ATK_DOWN", 1)])
            .build();

        let character = &catalog.character(CardId(1101)).unwrap().starting_tokens;
        let card = &catalog.card(TestCatalog::SUPPORT).unwrap().abc_tokens;

        assert_eq!(character, &BTreeMap::from([(TokenKey::ABC_ATK_BASE, 4)]));
        assert_eq!(card, &BTreeMap::from([(TokenKey::ABC_ATK_DOWN, 1)]));
    }

    #[test]
    fn generic_damage_skill_names_synthesise_one_damage_effect() {
        let ice = generic_damage("Effect_Damage_Ice_3");
        let physical = generic_damage("Effect_Damage_Physic_10");

        assert_eq!(
            ice,
            Some(GenericDamage {
                element: DamageElement::Of(Element::Cryo),
                amount: 3
            })
        );
        assert_eq!(
            physical,
            Some(GenericDamage { element: DamageElement::Physical, amount: 10 })
        );
        assert_eq!(
            generic_damage("Effect_Damage_Grass_1").map(|damage| damage.element),
            Some(DamageElement::Of(Element::Dendro))
        );

        for name in [
            "Effect_Damage_Fire_0",
            "Effect_Damage_Lava_2",
            "Effect_Damage_Fire_2_Extra",
            "Char_Skill_11012",
        ] {
            assert_eq!(generic_damage(name), None, "{name}");
        }
    }

    #[test]
    fn a_card_is_playable_only_when_every_skill_can_run() {
        let catalog = CardCatalog::for_tests()
            .skill(9001, "Card_Event_9001", SkillTag::Normal, &[], 0)
            .character(1901, 10, 2, Element::Geo, &[19011, 9001])
            .skill(19011, "Effect_Damage_Rock_2", SkillTag::Normal, &[], 1)
            .build();

        assert!(catalog.is_playable(CardId(1101)));
        assert!(catalog.is_playable(TestCatalog::EVENT));
        assert!(catalog.is_playable(TestCatalog::SUPPORT));
        assert!(!catalog.is_playable(TestCatalog::UNWRITTEN));
        assert!(!catalog.is_playable(CardId(1901)));
        assert!(!catalog.is_playable(CardId(424242)));
    }

    #[test]
    fn unplayable_lists_each_unplayable_card_of_a_deck_once_in_order() {
        let catalog = CardCatalog::for_tests().build();
        let mut deck = TestCatalog::deck();
        deck.cards[0] = TestCatalog::UNWRITTEN;
        deck.cards[1] = TestCatalog::UNWRITTEN;
        deck.cards[2] = CardId(7);

        let unplayable = catalog.unplayable(&deck);

        assert_eq!(unplayable, [CardId(7), TestCatalog::UNWRITTEN]);
        assert!(catalog.unplayable(&TestCatalog::deck()).is_empty());
    }

    #[test]
    fn a_card_is_playable_only_when_every_card_it_turns_into_is() {
        let henshin =
            |to: u32| format!(r#""on_use": [{{"type": "Henshin", "pairs": [[1201, {to}]]}}]"#);
        let catalog = with_card(
            CardCatalog::for_tests(),
            900_001,
            GcgCardType::Event,
            &henshin(1202),
        );
        let catalog = with_card(catalog, 900_002, GcgCardType::Event, &henshin(1203))
            .character(1202, 10, 2, Element::Hydro, &[12011])
            .skill(12031, "Char_Skill_12031", SkillTag::Normal, &[], 0)
            .character(1203, 10, 2, Element::Hydro, &[12031])
            .build();

        assert!(catalog.is_playable(CardId(900_001)));
        assert!(!catalog.is_playable(CardId(900_002)));
    }

    #[test]
    fn a_card_is_playable_only_when_every_reaction_it_converts_to_can_run() {
        let convert =
            |to: u32| format!(r#""modifiers": [{{"type": "ConvertReaction", "to": {to}}}]"#);
        let catalog = CardCatalog::for_tests()
            .reaction(141, Element::Hydro, Element::Pyro, 141)
            .skill(141, "Effect_Damage_Physic_1", SkillTag::Passive, &[], 0)
            .reaction(142, Element::Hydro, Element::Dendro, 142)
            .skill(142, "Reaction_142", SkillTag::Passive, &[], 0);
        let catalog = with_card(catalog, 900_001, GcgCardType::State, &convert(141));
        let catalog = with_card(catalog, 900_002, GcgCardType::State, &convert(142)).build();

        assert!(catalog.is_playable(CardId(900_001)));
        assert!(!catalog.is_playable(CardId(900_002)));
    }

    #[test]
    fn a_henshin_naming_neither_a_card_nor_a_character_fails_the_load() {
        let body = r#""on_use": [{"type": "Henshin", "pairs": [[1201, 1299]]}]"#;
        let errors = with_card(CardCatalog::for_tests(), 900_001, GcgCardType::Event, body)
            .try_build()
            .unwrap_err();

        assert_eq!(
            errors,
            [CatalogError::UnknownHenshinCard(
                "Test_900001".to_owned(),
                CardId(1299)
            )]
        );
    }

    #[test]
    fn a_card_naming_a_missing_skill_fails_the_load() {
        let errors = CardCatalog::for_tests()
            .character(1901, 10, 2, Element::Geo, &[19011])
            .try_build()
            .unwrap_err();

        assert_eq!(
            errors,
            [CatalogError::MissingSkill(CardId(1901), SkillId(19011))]
        );
    }

    #[test]
    fn the_reaction_table_is_unordered_and_limited_by_the_rule() {
        let catalog = CardCatalog::for_tests()
            .reaction(121, Element::Cryo, Element::Pyro, 101)
            .build();
        let table = catalog.reactions();

        let melt = table.find(Element::Pyro, Element::Cryo, &[101, 102]);
        let other_rule = table.find(Element::Cryo, Element::Pyro, &[121]);

        assert_eq!(melt, Some(Reaction { id: 101, skill: SkillId(101) }));
        assert_eq!(other_rule.map(|reaction| reaction.id), Some(121));
        assert_eq!(table.find(Element::Cryo, Element::Pyro, &[102]), None);
        assert_eq!(table.find(Element::Cryo, Element::Dendro, &[101]), None);
    }

    #[test]
    fn rules_take_the_round_limit_and_deck_limits_from_the_constants() {
        let catalog = CardCatalog::for_tests().build();

        let rule = catalog.rule(TestCatalog::RULE).unwrap();

        assert_eq!(rule.round_limit, 15);
        assert_eq!(rule.draw_per_round, 2);
        assert_eq!(
            (rule.first_hand, rule.second_hand, rule.hand_limit),
            (5, 5, 10)
        );
        let unset = CardCatalog::for_tests().hands(0, 0, 0).build();
        let unset = unset.rule(TestCatalog::RULE).unwrap();
        assert_eq!(
            (unset.first_hand, unset.second_hand, unset.hand_limit),
            (4, 4, 99)
        );
        assert_eq!(rule.init_timeout_ms, Some(100_000));
        assert_eq!(
            catalog.limits(),
            DeckLimits { deck_size: 30, character_count: 3, copy_limit: 2 }
        );
    }

    #[test]
    fn a_rule_row_with_a_turn_time_carries_its_timers_and_one_without_none() {
        let timed = CardCatalog::for_tests().rule_timers(25, 45, 40, 60).build();
        let untimed = CardCatalog::for_tests().build();

        let timers = timed.rule(TestCatalog::RULE).unwrap().timers;

        assert_eq!(
            timers,
            Some(PhaseTimers {
                turn_ms: 25_000,
                start_bonus_ms: 45_000,
                roll_bonus_ms: 40_000,
                round_bonus_ms: 60_000,
            })
        );
        assert_eq!(untimed.rule(TestCatalog::RULE).unwrap().timers, None);
    }

    #[test]
    fn costs_convert_and_an_unknown_cost_kind_leaves_none() {
        let catalog = CardCatalog::for_tests().build();

        let burst = catalog.skill(SkillId(11013)).unwrap();

        assert_eq!(burst.cost.as_ref().unwrap().energy(), 2);
        assert_eq!(burst.cost.as_ref().unwrap().dice_count(), 3);
        assert_eq!(burst.tag, Some(SkillTag::Burst));
        assert_eq!(
            catalog.character(CardId(1101)).unwrap().element,
            Some(Element::Cryo)
        );
        let odd = [GcgCost { cost_type: GcgCostType::Unknown, count: 1 }];
        assert_eq!(convert_cost(&odd), None);
    }

    #[test]
    fn the_test_pack_loads_with_its_generic_skills_synthesised() {
        let Some(path) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
            return;
        };

        let config = open_shen_resources::ResourcesConfig { path: path.into() };
        let pack = open_shen_resources::PackDir::open(&config).unwrap();
        let tables = GcgTables::load(&pack).unwrap();

        let catalog = CardCatalog::load(&tables).unwrap();

        let normal = catalog.skill(SkillId(11011)).unwrap();
        assert_eq!(
            normal.run,
            SkillRun::Generic(GenericDamage { element: DamageElement::Physical, amount: 2 })
        );
        assert_eq!(normal.cost.as_ref().unwrap().dice_count(), 3);
        let rule = catalog.rule(RuleId(1)).unwrap();
        assert_eq!(rule.reactions.len(), 17);
        assert_eq!(
            (rule.first_hand, rule.second_hand, rule.hand_limit),
            (5, 5, 10)
        );
        let melt = catalog
            .reactions()
            .find(Element::Pyro, Element::Cryo, &[101]);
        assert_eq!(melt.map(|reaction| reaction.skill), Some(SkillId(101)));
        assert_eq!(catalog.deck(DeckId(1)).unwrap().cards.len(), 30);
        assert!(catalog.cards.keys().any(|&card| !catalog.is_playable(card)));
        let declared = catalog.declared(SkillId(11012)).unwrap();
        assert_eq!(declared.get(-2_060_930_438), Some(1));
        assert_eq!(declared.get(476_224_977), None);
    }

    #[test]
    fn every_test_pack_summon_showing_a_token_reads_it() {
        let Some(path) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
            return;
        };

        let config = open_shen_resources::ResourcesConfig { path: path.into() };
        let pack = open_shen_resources::PackDir::open(&config).unwrap();
        let tables = GcgTables::load(&pack).unwrap();

        let catalog = CardCatalog::load(&tables).unwrap();

        let unread: Vec<u32> = tables
            .cards
            .iter()
            .filter(|row| row.card_type == GcgCardType::Summon && !row.token_to_show.is_empty())
            .filter(|row| {
                catalog
                    .card(CardId(row.id))
                    .unwrap()
                    .token_to_show
                    .is_none()
            })
            .map(|row| row.id)
            .collect();

        assert!(unread.is_empty(), "{unread:?}");

        let summon = catalog.card(CardId(112011)).unwrap();
        assert_eq!(summon.token_to_show, Some(TokenKey::LIFE));
    }

    #[test]
    fn a_script_that_does_not_parse_or_creates_an_unknown_card_fails_the_load() {
        let creates = r#"{"name": "Card_Event_332001", "on_use": [{"type": "CreateCard",
            "card": 424242, "place": {"type": "CombatStatus", "side": "Own"}}]}"#;

        let broken = CardCatalog::for_tests()
            .script("Card_Event_332001", r#"{"name": 1}"#)
            .try_build()
            .unwrap_err();
        let unknown = CardCatalog::for_tests()
            .script("Card_Event_332001", creates)
            .try_build()
            .unwrap_err();

        assert!(
            matches!(&broken[..], [CatalogError::BadScript(name, _)] if name == "Card_Event_332001")
        );
        assert_eq!(
            unknown,
            [CatalogError::UnknownCreatedCard(
                "Card_Event_332001".into(),
                CardId(424242)
            )]
        );
    }

    #[test]
    fn a_script_reading_a_declared_value_its_set_lacks_fails_the_load() {
        let name = "Card_Event_332001";
        let script = r#"{"name": "Card_Event_332001", "on_use": [{"type": "Heal",
            "amount": {"declared": 5}, "target": "Active"}], "triggers": [{"point": "EndPhase",
            "when": {"type": "Not", "of": {"type": "CurCharacterHp", "cmp": "Lt",
            "value": {"declared": 6}}}, "then": []}],
            "modifiers": [{"type": "AddShield", "points": {"declared": 7}}]}"#;

        let lacking = CardCatalog::for_tests()
            .script(name, script)
            .declared(name, &[(5, 1)])
            .try_build()
            .unwrap_err();
        let complete = CardCatalog::for_tests()
            .script(name, script)
            .declared(name, &[(5, 1), (6, 2), (7, 3)])
            .try_build();

        assert_eq!(
            lacking,
            [
                CatalogError::UnknownDeclaredValue(name.into(), 6),
                CatalogError::UnknownDeclaredValue(name.into(), 7)
            ]
        );
        assert!(complete.is_ok());
    }

    fn with_revise(name: &str, body: &str) -> Result<CardCatalog, Vec<CatalogError>> {
        let script = format!(r#"{{"name": "{name}", {body}}}"#);
        CardCatalog::for_tests().script(name, &script).try_build()
    }

    #[test]
    fn a_damage_revise_in_a_trigger_fails_the_load_even_for_a_reaction_skill() {
        let reaction = "Effect_Damage_Physic_1";
        let body = r#""triggers": [{"point": "EndPhase",
            "then": [{"type": "DamageRevise", "delta": 1}]}]"#;
        let loaded = with_revise(reaction, body);
        assert_eq!(
            loaded.unwrap_err(),
            [CatalogError::MisplacedDamageRevise(reaction.into())]
        );
    }

    #[test]
    fn a_damage_revise_in_a_skill_no_reaction_names_fails_the_load() {
        let body = r#""on_use": [{"type": "DamageRevise", "delta": 1}]"#;

        let event = with_revise("Card_Event_332001", body);
        let reaction = with_revise("Effect_Damage_Physic_1", body);

        assert_eq!(
            event.unwrap_err(),
            [CatalogError::MisplacedDamageRevise(
                "Card_Event_332001".into()
            )]
        );
        assert!(reaction.is_ok());
    }

    #[test]
    fn a_script_runs_its_skill_and_wins_over_a_generic_name() {
        let catalog = CardCatalog::for_tests()
            .script("Card_Event_332001", r#"{"name": "Card_Event_332001"}"#)
            .script(
                "Effect_Damage_Physic_1",
                r#"{"name": "Effect_Damage_Physic_1"}"#,
            )
            .build();

        assert!(catalog.is_playable(TestCatalog::UNWRITTEN));
        assert_eq!(
            catalog.skill(SkillId(3_320_011)).unwrap().run,
            SkillRun::Script
        );
        let event_skill = SkillId(TestCatalog::EVENT_SKILL);
        assert_eq!(catalog.skill(event_skill).unwrap().run, SkillRun::Script);
        assert!(catalog.script(event_skill).is_some());
    }

    #[test]
    fn a_card_is_playable_only_when_every_card_it_creates_is() {
        let creates = |card: u32| {
            format!(
                r#"{{"name": "Card_Event_332001", "on_use": [{{"type": "CreateCard",
                    "card": {card}, "place": {{"type": "CombatStatus", "side": "Own"}}}}]}}"#
            )
        };

        let creating = |card: u32| {
            CardCatalog::for_tests()
                .skill(9_000_011, "Status_Unwritten", SkillTag::Passive, &[], 0)
                .card(900_001, GcgCardType::State, &[], &[9_000_011])
                .script("Card_Event_332001", &creates(card))
                .build()
        };

        let unwritten = creating(900_001);
        let itself = creating(TestCatalog::UNWRITTEN.0);
        let support = creating(TestCatalog::SUPPORT.0);

        assert!(!unwritten.is_playable(TestCatalog::UNWRITTEN));
        assert!(itself.is_playable(TestCatalog::UNWRITTEN));
        assert!(support.is_playable(TestCatalog::UNWRITTEN));
    }

    const GOLDEN_FINGERPRINT: u64 = 0xad18_e6d3_6ea8_16c4;

    #[test]
    fn the_fingerprint_is_stable_across_two_loads_of_the_same_tables() {
        let first = CardCatalog::for_tests().build();
        let second = CardCatalog::for_tests().build();

        assert_eq!(first.fingerprint(), second.fingerprint());
        assert_eq!(first.fingerprint(), GOLDEN_FINGERPRINT);
    }

    #[test]
    fn changing_a_row_a_tag_a_script_a_declared_value_or_the_revision_changes_the_fingerprint() {
        let base = CardCatalog::for_tests().build();
        let row = CardCatalog::for_tests()
            .character(1101, 11, 2, Element::Cryo, &[11011, 11012, 11013])
            .build();
        let mut tables = CardCatalog::for_tests().tables();
        tables.scripts.insert(
            "Card_Event_330001".into(),
            Box::from(&br#"{"name": "x"}"#[..]),
        );
        let script = CardCatalog::load(&tables).unwrap();
        let tagged = |tag| {
            CardCatalog::for_tests()
                .tags(TestCatalog::EVENT.0, &[tag])
                .build()
                .fingerprint()
        };

        let declared = |value| {
            CardCatalog::for_tests()
                .declared("Effect_Damage_Physic_2", &[(-1, value)])
                .build()
                .fingerprint()
        };

        let fingerprints = [
            base.fingerprint(),
            row.fingerprint(),
            CardCatalog::for_tests()
                .rule_timers(25, 45, 40, 60)
                .build()
                .fingerprint(),
            tagged("GCG_TAG_FOOD"),
            tagged("GCG_TAG_SLOWLY"),
            script.fingerprint(),
            base.fingerprint_at(RULES_REVISION + 1),
            declared(1),
            declared(2),
            CardCatalog::for_tests()
                .row_tokens(1101, &[("GCG_TOKEN_ABC_ATK_BASE", 1)])
                .build()
                .fingerprint(),
            CardCatalog::for_tests()
                .remove_after_die(&[1101])
                .build()
                .fingerprint(),
        ];

        for (index, fingerprint) in fingerprints.iter().enumerate() {
            assert!(!fingerprints[..index].contains(fingerprint), "{index}");
        }
    }

    #[test]
    fn changing_what_a_monster_plans_with_changes_the_fingerprint() {
        let limited = |max| {
            CardCatalog::for_tests()
                .max_intentions(1101, max)
                .build()
                .fingerprint()
        };

        let held_back = |card: CardId, count| {
            let row = GcgSkillAiRow {
                skill_id: 11012,
                blocking_card_ids: vec![card.0],
                blocking_card_count: count,
                ..GcgSkillAiRow::default()
            };
            CardCatalog::for_tests().skill_ai(row).build().fingerprint()
        };

        let fingerprints = BTreeSet::from([
            CardCatalog::for_tests().build().fingerprint(),
            limited(1),
            limited(3),
            held_back(TestCatalog::SUPPORT, 1),
            held_back(TestCatalog::SUPPORT, 2),
            held_back(TestCatalog::EVENT, 1),
        ]);

        assert_eq!(fingerprints.len(), 6);
    }
}
