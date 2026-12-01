use std::collections::BTreeMap;

use serde::Deserialize;

use crate::catalog::{CardKind, SkillTag};
use crate::damage::DamageElement;
use crate::dice::Element;
use crate::ids::{CardId, SkillId, TokenKey};

/// One `Server/Gcg/Skill/<skillJson>.json` file; the names follow the official config classes.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SkillScript {
    pub name: String,
    /// Skills, event cards, and a card entering play.
    #[serde(default)]
    pub on_use: Vec<Effect>,
    /// Statuses, summons, supports and equipment while in play.
    #[serde(default)]
    pub triggers: Vec<Trigger>,
    /// Passive while the card is in play.
    #[serde(default)]
    pub modifiers: Vec<Modifier>,
    #[serde(default)]
    pub usage: Option<Usage>,
    /// The card's `GCG_TOKEN_ROUND_COUNT` as it enters play; it leaves when that reaches 0.
    #[serde(default)]
    pub duration: Option<Duration>,
    /// Times its triggers and modifiers may act in one round, all of them together.
    #[serde(default)]
    pub per_round: Option<u8>,
    /// A card is refused from the hand unless this holds for its skill's script.
    #[serde(default)]
    pub play_when: Condition,
    /// On its side's active character, that side's next turn is spent using this skill.
    #[serde(default)]
    pub prepare: Option<SkillId>,
    /// As `prepare`, with its holder's Normal Attack.
    #[serde(default)]
    pub prepare_normal_attack: bool,
}

impl SkillScript {
    /// Every card id a `CreateCard`, `CreateRandomCard` or `ConvertHealing` of this script names.
    pub fn created_cards(&self) -> Vec<CardId> {
        let mut cards = Vec::new();
        for effect in self.effects() {
            effect.created_cards(&mut cards);
        }
        for modifier in &self.modifiers {
            if let Modifier::ConvertHealing { card, .. } = modifier {
                cards.push(*card);
            }
        }

        cards
    }

    /// Every card id a `Henshin` of this script names, either half of each pair.
    pub fn henshin_cards(&self) -> Vec<CardId> {
        let mut cards = Vec::new();
        for effect in self.effects() {
            effect.henshin_cards(&mut cards);
        }

        cards
    }

    /// Every reaction row a `ConvertReaction` of this script turns reactions into.
    pub fn converted_reactions(&self) -> Vec<u32> {
        self.modifiers
            .iter()
            .filter_map(|modifier| match modifier {
                Modifier::ConvertReaction { to } => Some(*to),
                _ => None,
            })
            .collect()
    }

    fn effects(&self) -> impl Iterator<Item = &Effect> {
        let triggered = self.triggers.iter().flat_map(|trigger| &trigger.then);

        self.on_use.iter().chain(triggered)
    }

    /// Every `Value::Declared` key the script reads, conditions included.
    pub(crate) fn declared_keys(&self) -> Vec<i32> {
        let mut values: Vec<Value> = self.usage.iter().map(|usage| usage.count).collect();
        values.extend(self.duration.iter().map(|duration| duration.rounds));
        self.play_when.values(&mut values);
        for effect in &self.on_use {
            effect.values(&mut values);
        }
        for trigger in &self.triggers {
            trigger.when.values(&mut values);
            for effect in &trigger.then {
                effect.values(&mut values);
            }
        }
        for modifier in &self.modifiers {
            modifier.values(&mut values);
        }

        values
            .into_iter()
            .filter_map(|value| match value {
                Value::Declared { declared } => Some(declared),
                Value::Const(_)
                | Value::Var { .. }
                | Value::Attached { .. }
                | Value::Count { .. }
                | Value::Card { .. }
                | Value::InPlay { .. }
                | Value::Event { .. }
                | Value::Mastery { .. } => None,
            })
            .collect()
    }

    /// True for a `DamageRevise` in a trigger, a branch, or `on_use` of a skill no reaction names.
    pub(crate) fn misplaces_damage_revise(&self, reaction_skill: bool) -> bool {
        let revise = |effect: &Effect| {
            matches!(
                effect,
                Effect::DamageRevise { .. } | Effect::DamageBonus { .. }
            )
        };
        let branched = |effect: &Effect| effect.inner().any(Effect::holds_damage_revise);
        let mut triggered = self.triggers.iter().flat_map(|trigger| &trigger.then);
        triggered.any(|effect| effect.holds_damage_revise())
            || self.on_use.iter().any(branched)
            || (!reaction_skill && self.on_use.iter().any(revise))
    }
}

/// The card's `GCG_TOKEN_LIFE` as it enters play; the card leaves when it reaches 0.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Usage {
    pub count: Value,
    /// Holds the count in this token instead; the card then stays in play at 0.
    #[serde(default)]
    pub token: Option<TokenKey>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Duration {
    pub rounds: Value,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Trigger {
    pub point: TriggerPoint,
    #[serde(default)]
    pub when: Condition,
    pub then: Vec<Effect>,
    /// Usages taken each time it fires.
    #[serde(default)]
    pub consume: u8,
    /// Hears every event of both sides, whatever character it is about.
    #[serde(default)]
    pub either_side: bool,
    /// Heard only while this card is in its owner's hand.
    #[serde(default)]
    pub in_hand: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub enum TriggerPoint {
    RoundStart,
    EndPhase,
    BeforeSkill,
    AfterSkill,
    AfterPlayCard,
    AfterSwitch,
    DealDamage,
    TakeDamage,
    Reaction,
    CharacterDefeated,
    EnterPlay,
    LeavePlay,
    /// Each character as round 1's action phase begins (official `GCG_TRIGGER_ON_ADD_CHARACTER`).
    AddCharacter,
    /// A character of `side` gained HP from a heal; the event's `amount` is the HP gained.
    Healed,
    /// `side` declared the end of its round (official `GCG_TRIGGER_ACTION_PASS_POST`).
    DeclareEnd,
    /// `side`'s turn opens in Main (official `GCG_TRIGGER_PHASE_ONSTAGE_SELECT_ACTION_BEFORE`).
    BeforeAction,
    /// A card of `side` left play, as every one does (official `GCG_TRIGGER_ON_CARD_DIE`).
    CardLeavePlay,
    /// A card left `side`'s hand by a discard effect or a tune; the cur card is that card.
    Discard,
    /// An effect gave `side` one die; heard once per die.
    GainDice,
    /// The holder of this card would be defeated; the first that holds keeps it alive at 0 HP.
    WouldBeDefeated,
    /// `side` drew a card; heard once per card kept, the cur card that card.
    Draw,
    /// A Technique resolved; about its holder, its card the cur card (`ACTION_VEHICLE_POST`).
    AfterTechnique,
    /// A summon newly entered `side`'s zone, the cur card (official `GCG_TRIGGER_ON_ADD_SUMMON`).
    AddSummon,
    /// A card's `GCG_TOKEN_NYX_VALUE` went down; about its holder, the points spent the amount.
    NightsoulSpent,
    /// A card's `GCG_TOKEN_NYX_VALUE` went up; about its holder, the points gained the amount.
    NightsoulGained,
    /// A card gained a mark, on its owner's side, the card the cur card.
    Marked,
    /// A card that prepares a skill entered play, about its holder, that card the cur card.
    Prepare,
    /// The side picked a Select (Discover) offer, the picked card the cur card.
    Select,
    /// A card joined its owner's hand (drawn, created or returned), that card the cur card.
    AddHandCard,
    /// The side adventured, about no character, the spot whose experience rose the cur card.
    Adventure,
}

/// Official `GCGExecEffect*`.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum Effect {
    Damage {
        element: DamageElement,
        amount: Value,
        target: Target,
    },
    Heal {
        amount: Value,
        target: Target,
        /// Only the targets whose rows carry this tag.
        #[serde(default)]
        tag: Option<CardTag>,
        /// Only the one of them with the least HP, the first of a tie.
        #[serde(default)]
        lowest: bool,
    },
    Revive {
        hp: Value,
        target: Target,
    },
    AttachElement {
        element: Element,
        target: Target,
    },
    CreateCard {
        card: CardId,
        place: Place,
        /// A copy already there adds its starting tokens up to this, instead of resetting them.
        #[serde(default)]
        max_stack: Option<Value>,
        /// Rounds it lasts, over its own script's; for cards that have no script.
        #[serde(default)]
        duration: Option<Value>,
        /// Starts its `GCG_TOKEN_COUNTER` at this, for a variant its scripts read.
        #[serde(default)]
        counter: Option<Value>,
        /// A status of this id on another character of the side leaves first.
        #[serde(default)]
        one_per_side: bool,
        /// Starts its `GCG_TOKEN_LIFE` at this, over its scripts'.
        #[serde(default)]
        usage: Option<Value>,
        /// Starts its `GCG_TOKEN_SHIELD` at this, over its scripts'.
        #[serde(default)]
        shield: Option<Value>,
        /// The card prepares this skill, as a `prepare` of its own scripts would.
        #[serde(default)]
        prepare: Option<SkillId>,
    },
    /// `count` picks of `cards`; `prefer_absent` first picks ids not in `place` nor picked yet.
    CreateRandomCard {
        cards: Vec<CardId>,
        count: Value,
        place: Place,
        #[serde(default)]
        prefer_absent: bool,
    },
    DestroyCard {
        target: Target,
        /// Only cards of this id: attachments of the characters `target` names, else the targets.
        #[serde(default)]
        card: Option<CardId>,
        /// Only one of the cards it would take, at random.
        #[serde(default)]
        random: bool,
        /// Only cards whose rows carry this tag, taken as `card` takes them.
        #[serde(default)]
        tag: Option<CardTag>,
        /// Never a card of this id.
        #[serde(default)]
        except: Option<CardId>,
    },
    /// One copy of `card` leaves the owner's hand.
    DiscardCard {
        card: CardId,
    },
    /// Moves this card, or with `from` the `tag` attachment of that character, to `target`.
    TransferModifyCard {
        target: Target,
        #[serde(default)]
        from: Option<Target>,
        #[serde(default)]
        tag: Option<CardTag>,
        /// Clears the moved card's per-round uses.
        #[serde(default)]
        reset_round_uses: bool,
    },
    Draw {
        count: Value,
        #[serde(default)]
        filter: Option<CardFilter>,
        /// Whose deck draws, from this card's owner.
        #[serde(default)]
        side: Side,
        /// Random deck cards of the highest or the lowest current cost instead of the top ones.
        #[serde(default)]
        extreme_cost: bool,
    },
    GenDice {
        face: DiceGen,
        count: Value,
    },
    Reroll {
        times: Value,
    },
    /// Dice into `token` of this card until it holds `max` (official `maxAbsorbNumTotal`).
    AbsorbUnusedDice {
        max: Value,
        token: TokenKey,
        /// At most one die of each basic element, and never Omni.
        #[serde(default)]
        distinct: bool,
    },
    Charge {
        amount: Value,
        target: Target,
        /// Only the targets of this element.
        #[serde(default)]
        element: Option<Element>,
        /// Only the targets whose rows carry this tag.
        #[serde(default)]
        tag: Option<CardTag>,
        /// Only the first target left.
        #[serde(default)]
        first: bool,
    },
    /// One point from each of up to `givers` characters of `from` with energy, to `to`.
    TransferEnergy {
        from: Target,
        to: Target,
        #[serde(default = "one")]
        givers: u8,
    },
    ChangeOnstage {
        to: SwitchTo,
    },
    ChangeCardVar {
        token: TokenKey,
        op: VarOp,
        value: Value,
        /// The cards changed; this card unless named.
        #[serde(default = "this")]
        target: Target,
        /// Only cards of this id: attachments of the characters `target` names, else the targets.
        #[serde(default)]
        card: Option<CardId>,
        /// Only attachments of the characters `target` names whose rows carry this tag.
        #[serde(default)]
        tag: Option<CardTag>,
        /// An `Add` stops here; a value already above it stays.
        #[serde(default)]
        max: Option<Value>,
    },
    /// A reaction skill's bonus to the hit that set it off; the load refuses it anywhere else.
    DamageRevise {
        delta: Value,
    },
    /// As `DamageRevise`, another 100% of the hit per time, after every multiply.
    DamageBonus {
        times: Value,
    },
    FinishDuel {
        winner: Side,
    },
    /// The character this card is attached to, or is, uses `skill` as if from its own action.
    UseSkill {
        skill: SkillId,
        /// The owner's living character of this id uses it instead.
        #[serde(default)]
        by: Option<CardId>,
    },
    /// Runs `then` when `when` holds as it is reached, else `otherwise`.
    Conditional {
        when: Condition,
        then: Vec<Effect>,
        #[serde(default)]
        otherwise: Vec<Effect>,
    },
    /// The owner picks one of `offer` random distinct `cards`, which is then created at `place`.
    Discover {
        cards: Vec<CardId>,
        #[serde(default = "three")]
        offer: Value,
        place: Place,
    },
    /// Runs `then` with a chance of `percent` times `times` out of a hundred.
    Chance {
        percent: Value,
        #[serde(default = "once")]
        times: Value,
        then: Vec<Effect>,
    },
    /// Runs `then` once for each living character `target` names, as its `Selected` one.
    ForEach {
        target: Target,
        then: Vec<Effect>,
    },
    /// This support moves to the opponent's support zone, unless that zone is full.
    TransferToOpponent,
    /// The first living character `by` names uses its Normal Attack as if from its own action.
    UseNormalAttack {
        by: Target,
    },
    /// The attached cards `target` names go back to their owner's hand, fresh.
    ReturnToHand {
        target: Target,
    },
    /// The dice this card absorbed into `token` go back to its owner, and `token` to 0.
    ReclaimDice {
        token: TokenKey,
    },
    /// The owner's whole hand, or that many of its highest current cost cards, ties at random.
    DiscardHand {
        #[serde(default)]
        highest: Option<Value>,
        /// That many random hand cards instead.
        #[serde(default)]
        random: Option<Value>,
        /// Only hand cards whose current dice cost is this.
        #[serde(default)]
        cost: Option<Value>,
    },
    /// Copies of the top `count` cards of `side`'s deck go to the owner's hand, the top first.
    CopyDeckTop {
        side: Side,
        #[serde(default = "once")]
        count: Value,
    },
    /// The top card of the owner's deck is discarded; `then` hears it, its current cost the amount.
    /// That many of the highest current cost hand cards to the deck's bottom, then as many drawn.
    CycleHand {
        highest: Value,
    },
    DiscardDeckTop {
        #[serde(default)]
        then: Vec<Effect>,
        /// Whose deck, from this card's owner.
        #[serde(default)]
        side: Side,
    },
    /// A copy of the event's card goes to the owner's hand.
    CopyEventCard,
    /// One random card of `side`'s hand without Invalidation gains it, or with `kind` every one.
    Invalidate {
        side: Side,
        #[serde(default)]
        kind: Option<CardKind>,
    },
    /// The owner's dice, or that many of them, become `face`.
    ConvertDice {
        face: DiceGen,
        #[serde(default)]
        count: Option<Value>,
        /// Omni dice stay as they are, so fewer convert when too few others are held.
        #[serde(default)]
        keep_omni: bool,
    },
    /// Living targets gain that much maximum HP and as much HP.
    IncreaseMaxHp {
        amount: Value,
        target: Target,
        /// Only the targets whose rows carry this tag.
        #[serde(default)]
        tag: Option<CardTag>,
        /// Only one of them, at random.
        #[serde(default)]
        random: bool,
    },
    /// The End Phase triggers of the summons `target` names, or of one of them at random, run now.
    TriggerEndPhase {
        target: Target,
        #[serde(default)]
        random: bool,
        /// Only the summons whose rows carry this tag.
        #[serde(default)]
        tag: Option<CardTag>,
        /// Only the summons of this id.
        #[serde(default)]
        card: Option<CardId>,
    },
    /// That many of the opponent's highest current cost hand cards move to the owner's hand.
    StealHand {
        highest: Value,
    },
    /// The owner's costliest playable hand card is played free, on the first target it takes.
    PlayHighest {
        /// Only hand cards this filter takes.
        #[serde(default)]
        filter: Option<CardFilter>,
    },
    /// One random hand card of the owner that `filter` takes goes to its deck's top.
    HandToDeckTop {
        filter: CardFilter,
    },
    /// The owner's spot among `spots` gains an Adventure Experience, else `spots` are offered.
    Adventure {
        spots: Vec<CardId>,
    },
    /// `times` times, one of `options` at random, repeats allowed.
    PickRandom {
        options: Vec<Effect>,
        #[serde(default = "once")]
        times: Value,
    },
    /// Both sides may play an Arcane Legend card again.
    RestoreLegend,
    /// `count` cards of `side` picked by `pick` each gain one of every mark in `marks`.
    MarkCards {
        marks: Vec<CardMark>,
        pick: MarkPick,
        #[serde(default)]
        side: Side,
        #[serde(default = "once")]
        count: Value,
        /// Only cards this filter takes are picked.
        #[serde(default)]
        filter: Option<CardFilter>,
    },
    /// Living targets' HP becomes `hp`, at most their maximum, as no heal or damage.
    SetHp {
        hp: Value,
        target: Target,
    },
    /// Up to `count` of `side`'s hand cards picked by current cost go to its deck's bottom.
    HandToDeckBottom {
        count: Value,
        pick: HandPick,
        #[serde(default)]
        side: Side,
    },
    /// The two hands change sides.
    SwapHands,
    /// The owner's living characters share their HP out equally, the remainder from the active on.
    EqualizeHp,
    /// Once the operation resolves the owner may switch any hand cards, as in the opening redraw.
    Redraw,
    /// The card whose id this card's `token` holds joins the owner's hand with one of each mark.
    CreateFromToken {
        token: TokenKey,
        #[serde(default)]
        marks: Vec<CardMark>,
    },
    /// The owner keeps the turn once its current action ends.
    ActAgain,
    /// The owner's cards in play of one id of a pair become the other, keeping all they hold.
    Henshin {
        pairs: Vec<[CardId; 2]>,
    },
    /// This card, while in its owner's hand, takes the id `card`.
    HenshinInHand {
        card: CardId,
    },
    /// One random hand card of the owner holding `mark` loses every stack of it.
    Unmark {
        mark: CardMark,
    },
    /// Copies of `count` random distinct cards of the opponent's hand join the owner's hand.
    CopyOpponentHand {
        count: Value,
    },
    /// Living targets lose these applied elements, as no reaction.
    RemoveAura {
        elements: Vec<Element>,
        target: Target,
    },
}

/// Which hand cards a `HandToDeckBottom` takes; ties at random.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub enum HandPick {
    Highest,
    Lowest,
}

const fn one() -> u8 {
    1
}

const fn shield_token() -> TokenKey {
    TokenKey::SHIELD
}

const fn one_i32() -> i32 {
    1
}

const fn one_damage() -> u32 {
    1
}

const fn three() -> Value {
    Value::Const(3)
}

const fn once() -> Value {
    Value::Const(1)
}

const fn this() -> Target {
    Target::This
}

const fn character() -> Target {
    Target::Character
}

impl Effect {
    /// The effects a `Conditional` or `ForEach` runs.
    fn inner(&self) -> impl Iterator<Item = &Effect> {
        let (first, second): (&[Effect], &[Effect]) = match self {
            Self::Conditional {
                then, otherwise, ..
            } => (then, otherwise),
            Self::ForEach { then, .. }
            | Self::DiscardDeckTop { then, .. }
            | Self::Chance { then, .. }
            | Self::PickRandom { options: then, .. } => (then, &[]),
            _ => (&[], &[]),
        };

        first.iter().chain(second)
    }

    fn created_cards(&self, out: &mut Vec<CardId>) {
        match self {
            Self::CreateCard { card, .. } => out.push(*card),
            Self::CreateRandomCard { cards, .. }
            | Self::Discover { cards, .. }
            | Self::Adventure { spots: cards } => {
                out.extend(cards);
            }
            _ => {
                for effect in self.inner() {
                    effect.created_cards(out);
                }
            }
        }
    }

    fn henshin_cards(&self, out: &mut Vec<CardId>) {
        match self {
            Self::Henshin { pairs } => out.extend(pairs.iter().flatten()),
            Self::HenshinInHand { card } => out.push(*card),
            _ => {
                for effect in self.inner() {
                    effect.henshin_cards(out);
                }
            }
        }
    }

    fn holds_damage_revise(&self) -> bool {
        match self {
            Self::DamageRevise { .. } | Self::DamageBonus { .. } => true,
            _ => self.inner().any(Self::holds_damage_revise),
        }
    }

    fn values(&self, out: &mut Vec<Value>) {
        match self {
            Self::Damage { amount, .. }
            | Self::Heal { amount, .. }
            | Self::Charge { amount, .. }
            | Self::IncreaseMaxHp { amount, .. } => {
                out.push(*amount);
            }
            Self::Revive { hp, .. } => out.push(*hp),
            Self::Draw { count, .. } | Self::GenDice { count, .. } => out.push(*count),
            Self::Reroll { times } => out.push(*times),
            Self::Discover { offer, .. } => out.push(*offer),
            Self::AbsorbUnusedDice { max, .. } => out.push(*max),
            Self::ChangeCardVar { value, max, .. } => out.extend(max.iter().chain([value])),
            Self::DamageRevise { delta } => out.push(*delta),
            Self::DamageBonus { times } => out.push(*times),
            Self::CreateCard {
                max_stack,
                duration,
                counter,
                usage,
                shield,
                ..
            } => {
                let starts = [max_stack, duration, counter, usage, shield];
                out.extend(starts.into_iter().flatten());
            }
            Self::CreateRandomCard { count, .. } => out.push(*count),
            Self::CycleHand { highest } | Self::StealHand { highest } => out.push(*highest),
            Self::SetHp { hp, .. } => out.push(*hp),
            Self::HandToDeckBottom { count, .. } => out.push(*count),
            Self::MarkCards { count, .. } => out.push(*count),
            Self::DiscardHand {
                highest,
                random,
                cost,
            } => {
                out.extend(highest.iter().chain(random).chain(cost).copied());
            }
            Self::ConvertDice { count, .. } => out.extend(count.iter().copied()),
            Self::Conditional { when, .. } => {
                when.values(out);
                for effect in self.inner() {
                    effect.values(out);
                }
            }
            Self::ForEach { .. } | Self::DiscardDeckTop { .. } => {
                for effect in self.inner() {
                    effect.values(out);
                }
            }
            Self::Chance { percent, times, .. } => {
                out.extend([*percent, *times]);
                for effect in self.inner() {
                    effect.values(out);
                }
            }
            Self::PickRandom { times, .. } => {
                out.push(*times);
                for effect in self.inner() {
                    effect.values(out);
                }
            }
            Self::CopyDeckTop { count, .. } | Self::CopyOpponentHand { count } => out.push(*count),
            Self::AttachElement { .. }
            | Self::UseSkill { .. }
            | Self::DestroyCard { .. }
            | Self::DiscardCard { .. }
            | Self::TransferModifyCard { .. }
            | Self::TransferEnergy { .. }
            | Self::ChangeOnstage { .. }
            | Self::FinishDuel { .. }
            | Self::TransferToOpponent
            | Self::UseNormalAttack { .. }
            | Self::ReturnToHand { .. }
            | Self::ReclaimDice { .. }
            | Self::Adventure { .. }
            | Self::RestoreLegend
            | Self::CopyEventCard
            | Self::Invalidate { .. }
            | Self::SwapHands
            | Self::EqualizeHp
            | Self::Redraw
            | Self::CreateFromToken { .. }
            | Self::ActAgain
            | Self::Henshin { .. }
            | Self::HenshinInHand { .. }
            | Self::Unmark { .. }
            | Self::RemoveAura { .. }
            | Self::PlayHighest { .. }
            | Self::HandToDeckTop { .. }
            | Self::TriggerEndPhase { .. } => {}
        }
    }
}

/// Official `GCGEffect*`.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum Modifier {
    /// Official `GCGEffectAddShield`, acting on what the multiplies and halving left.
    AddShield {
        /// Starting points in `token`; the card leaves once they are spent.
        #[serde(default)]
        points: Option<Value>,
        #[serde(default = "shield_token")]
        token: TokenKey,
        #[serde(default = "one_damage")]
        deduction_per_shield: u32,
        /// Points one hit may spend, 0 for no limit.
        #[serde(default)]
        limit_one_times: u32,
        /// A hit left below this passes untouched.
        #[serde(default)]
        min_damage_limit: u32,
        /// Takes its share and spends no point.
        #[serde(default)]
        ignore_shield_cost: bool,
    },
    BeingHitDamageRevise {
        delta: Value,
        #[serde(default)]
        when: Condition,
        #[serde(default)]
        scope: HitScope,
        /// Takes one of this token per use, instead of a usage, and never leaves play for it.
        #[serde(default)]
        spend: Option<TokenKey>,
        /// Takes no usage.
        #[serde(default)]
        keep_usage: bool,
        /// Usages one use takes.
        #[serde(default = "one")]
        usages: u8,
    },
    BeingHitDamageReduceToHalf {
        #[serde(default)]
        when: Condition,
        /// Takes no usage.
        #[serde(default)]
        keep_usage: bool,
    },
    DamageRevise {
        delta: Value,
        #[serde(default)]
        when: Condition,
        #[serde(default)]
        scope: ReviseScope,
        /// Takes no usage; a trigger of the card spends it.
        #[serde(default)]
        keep_usage: bool,
    },
    /// Multiplies the hit after every `DamageRevise`.
    DamageMultiply {
        factor: Value,
        #[serde(default)]
        when: Condition,
    },
    AttachPhysicDamageToElement {
        element: Element,
        #[serde(default)]
        when: Condition,
    },
    /// Any non-piercing damage of what the card covers becomes `element`.
    SetDamageElement {
        element: Element,
        #[serde(default)]
        when: Condition,
    },
    /// The character holding it keeps `element` applied and takes no damage of it.
    ElementShell { element: Element },
    SkillUseCostRevise {
        delta: CostDelta,
        #[serde(default)]
        when: Condition,
        #[serde(default)]
        on: Option<CostSlot>,
        /// Takes no usage, so another modifier of the card can spend it.
        #[serde(default)]
        keep_usage: bool,
        #[serde(default)]
        scope: ReviseScope,
        /// Takes one of this token per use instead of a usage.
        #[serde(default)]
        spend: Option<TokenKey>,
    },
    PlayCardCostRevise {
        delta: CostDelta,
        #[serde(default)]
        when: Condition,
        #[serde(default)]
        on: Option<CostSlot>,
        /// Takes one of this token per use instead of a usage.
        #[serde(default)]
        spend: Option<TokenKey>,
    },
    ChangeCharacterReviseCost {
        delta: CostDelta,
        #[serde(default)]
        when: Condition,
        /// Whose switches it revises, from the holder's side.
        #[serde(default)]
        side: Side,
    },
    /// A card whose dice cost this card's `token` holds is free; the token pays that cost.
    PlayCardCostFromToken {
        token: TokenKey,
        #[serde(default)]
        when: Condition,
    },
    /// Rerolls each Dice phase grants on top of the rule's one.
    ExtraReroll { count: u8 },
    ChangeCharacterSetQuick {
        #[serde(default)]
        when: Condition,
    },
    FixRerollDice {
        face: DiceGen,
        #[serde(default)]
        when: Condition,
    },
    /// A skill of the owner's characters gains no energy while `when` holds on its event.
    NoEnergyGain {
        #[serde(default)]
        when: Condition,
    },
    /// A heal to the covered character loses one HP per usage, the card taking that many.
    NegateHealing,
    /// A heal to the covered character gives nothing while `when` holds, its skill the cur one.
    NoHealing {
        #[serde(default)]
        when: Condition,
    },
    /// As `NoHealing`, and the heal's amount, before the HP cap, is added to a `card` status on it.
    ConvertHealing {
        card: CardId,
        #[serde(default)]
        when: Condition,
    },
    /// A reaction on the holder's opponent, on the element pair of reaction row `to`, is `to`.
    ConvertReaction { to: u32 },
}

impl Modifier {
    fn values(&self, out: &mut Vec<Value>) {
        match self {
            Self::AddShield { points, .. } => out.extend(*points),
            Self::BeingHitDamageRevise { delta, when, .. }
            | Self::DamageRevise { delta, when, .. }
            | Self::DamageMultiply {
                factor: delta,
                when,
            } => {
                out.push(*delta);
                when.values(out);
            }
            Self::SkillUseCostRevise { when, .. }
            | Self::PlayCardCostRevise { when, .. }
            | Self::ChangeCharacterReviseCost { when, .. }
            | Self::PlayCardCostFromToken { when, .. }
            | Self::ChangeCharacterSetQuick { when }
            | Self::BeingHitDamageReduceToHalf { when, .. }
            | Self::AttachPhysicDamageToElement { when, .. }
            | Self::SetDamageElement { when, .. }
            | Self::FixRerollDice { when, .. }
            | Self::NoEnergyGain { when }
            | Self::NoHealing { when }
            | Self::ConvertHealing { when, .. } => {
                when.values(out);
            }
            Self::ElementShell { .. }
            | Self::ExtraReroll { .. }
            | Self::NegateHealing
            | Self::ConvertReaction { .. } => {}
        }
    }
}

/// Whose damage a `DamageRevise` adds to.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
pub enum ReviseScope {
    /// The damage of what the card covers.
    #[default]
    Covered,
    /// Any damage the owner's characters and summons deal.
    OwnSide,
}

/// Whose hits a `BeingHitDamageRevise` lessens.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
pub enum HitScope {
    /// The character the card covers.
    #[default]
    Covered,
    /// The owner's active character, whatever zone the card is in.
    OwnActive,
}

/// The part of a cost a revision may change.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub enum CostSlot {
    Element(Element),
    Matching,
    Unaligned,
}

/// Official `ConfigGCGCondition*`, added as scripts need them.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum Condition {
    #[default]
    Always,
    All {
        of: Vec<Condition>,
    },
    Any {
        of: Vec<Condition>,
    },
    Not {
        of: Box<Condition>,
    },
    CurSkillHasTag {
        tag: SkillTag,
    },
    CurCharacterHp {
        cmp: Cmp,
        value: Value,
    },
    CurCharacterEnergy {
        cmp: Cmp,
        value: Value,
    },
    CurCardHasTag {
        tag: CardTag,
    },
    CheckParity {
        of: Count,
        parity: Parity,
    },
    CurRoundHasCharacterDie,
    /// The damage being revised is one of `of` (official `GlobalCheckCurSkillDamageElementType`).
    CurDamageElement {
        of: Vec<DamageElement>,
    },
    /// The damage being revised goes to the active character of this card's opponent.
    DamageToOpponentActive,
    /// This round's uses of `skill` (else the cur skill) by the cur character, this one included.
    SkillUsesThisRound {
        cmp: Cmp,
        value: Value,
        #[serde(default)]
        skill: Option<SkillId>,
    },
    CountOf {
        of: Count,
        cmp: Cmp,
        value: Value,
        #[serde(default)]
        side: Side,
    },
    /// A token of this card, 0 when absent.
    CardVar {
        token: TokenKey,
        cmp: Cmp,
        value: Value,
    },
    CurSkillIn {
        skills: Vec<SkillId>,
    },
    /// A card of id `card` is in play on `side`, attached or not.
    CardInPlay {
        card: CardId,
        side: Side,
    },
    /// The first character `target` names holds a card of id `card`.
    TargetHolds {
        target: Target,
        card: CardId,
    },
    /// The cur character is its side's active one.
    CurCharacterActive,
    /// `target` names at least one card.
    TargetExists {
        target: Target,
    },
    /// HP of the damage's target, before the hit.
    TargetHp {
        cmp: Cmp,
        value: Value,
    },
    /// The damage's target is defeated.
    TargetDefeated,
    /// How many of `tags` at least one card of the owner's starting deck carries.
    DeckTagKinds {
        tags: Vec<CardTag>,
        cmp: Cmp,
        value: Value,
    },
    /// Cards of the owner's starting deck carrying `tag`.
    DeckTagCards {
        tag: CardTag,
        cmp: Cmp,
        value: Value,
        /// Counts each card id once.
        #[serde(default)]
        distinct: bool,
    },
    /// The last skill a character used dealt damage of one of `of`, reactions' hits included.
    SkillDealt {
        of: Vec<DamageElement>,
    },
    /// The last skill a character used set off a reaction.
    SkillReacted,
    /// The cur card is of this kind.
    CurCardKind {
        kind: CardKind,
    },
    /// The dice of the cost being revised, as revised so far.
    CostDice {
        cmp: Cmp,
        value: Value,
    },
    /// The first character `target` names has `element` applied.
    HasAura {
        target: Target,
        element: Element,
    },
    /// The event's switch left a character of id `card`.
    SwitchedFrom {
        card: CardId,
    },
    /// The damage's target had `element` applied before the hit.
    TargetAura {
        element: Element,
    },
    /// The cur card has id `card`.
    CurCardIs {
        card: CardId,
    },
    /// The cur card is this card itself, not another copy of it.
    CurCardIsThis,
    /// The `Discard` event's card was tuned, not discarded by an effect.
    Tuned,
    /// The `Discard` event's card left the hand, by an effect or a tune, not the deck's top.
    FromHand,
    /// The event is its side's own action: no effect switched or played a card for it.
    PlayerAction,
    /// The mark a `Marked` event's card gained is one of these.
    MarkIn {
        marks: Vec<CardMark>,
    },
    /// The owner played a card of the cur card's id earlier this match.
    CurCardPlayedBefore,
    /// The last skill a character used set off one of these reaction skills (a Swirl's element).
    SkillReactionIn {
        skills: Vec<SkillId>,
    },
    /// Uses this duel of the cur skill by the cur character, the running one included.
    SkillUsesThisMatch {
        cmp: Cmp,
        value: Value,
    },
    /// The event's character belongs to `side`, from this card's owner; else the event's side does.
    EventOnSide {
        side: Side,
    },
    /// The damage being revised, as revised so far.
    DamageAmount {
        cmp: Cmp,
        value: Value,
    },
    /// The damage being revised sets off one of these reaction skills.
    HitReactionIn {
        skills: Vec<SkillId>,
    },
    /// The cur character's row carries `tag`.
    CurCharacterHasTag {
        tag: CardTag,
    },
    /// The cur card's id is not in `side`'s starting deck.
    CurCardNotInStartingDeck {
        side: Side,
    },
    /// The character that dealt the hit heard carries `tag`.
    DamagedByTag {
        tag: CardTag,
    },
    /// The owner's characters, defeated ones included, whose rows carry `tag`.
    CharactersWithTag {
        tag: CardTag,
        cmp: Cmp,
        value: Value,
    },
    /// A token of the cur character's first attachment of id `card`, 0 when it has none.
    AttachmentVar {
        card: CardId,
        token: TokenKey,
        cmp: Cmp,
        value: Value,
    },
    /// The event's character has id `card`.
    EventCharacterIs {
        card: CardId,
    },
    /// The event's character is a character, not a summon or status acting for itself.
    EventByCharacter,
    /// The owner's hand holds a card of id `card`.
    CardInHand {
        card: CardId,
    },
    /// The cur skill is a Normal Attack begun on an even count of its side's dice.
    ChargedAttack,
    /// The dice and energy of the cur skill's cost as its row writes it.
    CurSkillCost {
        cmp: Cmp,
        value: Value,
    },
    /// The dice of the cur skill's cost as its row writes it, energy left out.
    CurSkillDice {
        cmp: Cmp,
        value: Value,
    },
    /// `side` declared the end of its round.
    Passed {
        side: Side,
    },
    /// A token of the owner's first card in play of id `card`, 0 when there is none.
    InPlayVar {
        card: CardId,
        token: TokenKey,
        cmp: Cmp,
        value: Value,
    },
    /// The event's damage set off a reaction.
    HitReacted,
    /// The first character `target` names is below its maximum HP.
    Hurt {
        target: Target,
    },
    /// The cur skill (a skill's own on its effects) is its character's first Normal Attack since
    /// switching in this round, or any skill of a holder of a `GCG_TAG_FALL_ATTACK` card.
    PlungingAttack,
    /// The dice of the cur card's cost as its row writes it.
    CurCardCost {
        cmp: Cmp,
        value: Value,
    },
    /// The owner's living characters holding a card tagged `tag`.
    CharactersHolding {
        tag: CardTag,
        cmp: Cmp,
        value: Value,
    },
    /// HP of the first living character `target` names; never holds when none lives.
    CharacterHp {
        target: Target,
        cmp: Cmp,
        value: Value,
    },
    /// Energy of the first living character `target` names; never holds when none lives.
    CharacterEnergy {
        target: Target,
        cmp: Cmp,
        value: Value,
    },
    /// The first character `target` names is its side's living active one.
    Active {
        target: Target,
    },
    Compare {
        value: Value,
        cmp: Cmp,
        than: Value,
    },
    /// The event's character is a summon, so the damage being revised is a summon's.
    EventBySummon,
    /// The hit heard was dealt by a character, summon or card of one of these ids.
    DamagedBy {
        cards: Vec<CardId>,
    },
    /// The cur character's element is `element`.
    CurCharacterElement {
        element: Element,
    },
    /// The owner's hand cards carrying any of `tags`.
    HandCards {
        tags: Vec<CardTag>,
        cmp: Cmp,
        value: Value,
    },
    /// This card holds `mark`, as a played card may.
    Marked {
        mark: CardMark,
    },
    /// The event is about the character this card is attached to.
    EventAboutHolder,
    /// The first character `target` names holds a card with shield points, or while active its
    /// side has a combat status with them.
    Shielded {
        target: Target,
    },
    /// The event's character's row carries `tag`.
    EventCharacterHasTag {
        tag: CardTag,
    },
    /// It is this card's owner's turn in the action phase.
    Acting,
    /// The damage goes to a character of this card's opponent.
    DamageToOpponent,
    /// This card's shield took some of the damage taken, or the switch used its modifier.
    DecreasedByThis,
    /// The event's switch left the character this card is attached to.
    SwitchedFromHolder,
    /// The owner's hand holds a card whose id is not in its starting deck.
    HandOutsideStartingDeck,
    /// Cards carrying `tag` the owner played this match, the one being played left out.
    PlayedWithTag {
        tag: CardTag,
        cmp: Cmp,
        value: Value,
    },
    /// The first character `target` names holds a card whose row carries `tag`.
    TargetHoldsTag {
        target: Target,
        tag: CardTag,
    },
    /// The first character `target` names has id `card`, as it is now.
    CharacterIs {
        target: Target,
        card: CardId,
    },
    /// One of the owner's living characters has HP `cmp` `value`.
    AnyCharacterHp {
        cmp: Cmp,
        value: Value,
    },
    /// The owner's hand cards `filter` takes.
    HandMatching {
        filter: CardFilter,
        cmp: Cmp,
        value: Value,
    },
}

impl Condition {
    fn values(&self, out: &mut Vec<Value>) {
        match self {
            Self::All { of } | Self::Any { of } => {
                for inner in of {
                    inner.values(out);
                }
            }
            Self::Not { of } => of.values(out),
            Self::Compare { value, than, .. } => out.extend([*value, *than]),
            Self::CurCharacterHp { value, .. }
            | Self::CurCharacterEnergy { value, .. }
            | Self::SkillUsesThisRound { value, .. }
            | Self::CountOf { value, .. }
            | Self::CardVar { value, .. }
            | Self::TargetHp { value, .. }
            | Self::DeckTagKinds { value, .. }
            | Self::DeckTagCards { value, .. }
            | Self::SkillUsesThisMatch { value, .. }
            | Self::DamageAmount { value, .. }
            | Self::CharactersWithTag { value, .. }
            | Self::AttachmentVar { value, .. }
            | Self::CurSkillCost { value, .. }
            | Self::CurSkillDice { value, .. }
            | Self::InPlayVar { value, .. }
            | Self::CurCardCost { value, .. }
            | Self::CharactersHolding { value, .. }
            | Self::CharacterHp { value, .. }
            | Self::CharacterEnergy { value, .. }
            | Self::CostDice { value, .. }
            | Self::HandCards { value, .. }
            | Self::AnyCharacterHp { value, .. }
            | Self::HandMatching { value, .. }
            | Self::PlayedWithTag { value, .. } => {
                out.push(*value);
            }
            Self::Always
            | Self::CurSkillHasTag { .. }
            | Self::CurCardHasTag { .. }
            | Self::CheckParity { .. }
            | Self::CurRoundHasCharacterDie
            | Self::CurDamageElement { .. }
            | Self::DamageToOpponentActive
            | Self::CurSkillIn { .. }
            | Self::CardInPlay { .. }
            | Self::TargetHolds { .. }
            | Self::CurCharacterActive
            | Self::TargetExists { .. }
            | Self::TargetDefeated
            | Self::SkillDealt { .. }
            | Self::SkillReacted
            | Self::SkillReactionIn { .. }
            | Self::CurCardKind { .. }
            | Self::CurCardIs { .. }
            | Self::CurCardIsThis
            | Self::Tuned
            | Self::FromHand
            | Self::PlayerAction
            | Self::MarkIn { .. }
            | Self::CurCardPlayedBefore
            | Self::TargetAura { .. }
            | Self::HasAura { .. }
            | Self::SwitchedFrom { .. }
            | Self::EventOnSide { .. }
            | Self::HitReactionIn { .. }
            | Self::CurCharacterHasTag { .. }
            | Self::CurCardNotInStartingDeck { .. }
            | Self::DamagedByTag { .. }
            | Self::EventCharacterIs { .. }
            | Self::EventByCharacter
            | Self::CardInHand { .. }
            | Self::ChargedAttack
            | Self::HitReacted
            | Self::Hurt { .. }
            | Self::PlungingAttack
            | Self::Passed { .. }
            | Self::Active { .. }
            | Self::EventBySummon
            | Self::DamagedBy { .. }
            | Self::Marked { .. }
            | Self::EventAboutHolder
            | Self::Shielded { .. }
            | Self::EventCharacterHasTag { .. }
            | Self::Acting
            | Self::DamageToOpponent
            | Self::DecreasedByThis
            | Self::SwitchedFromHolder
            | Self::HandOutsideStartingDeck
            | Self::TargetHoldsTag { .. }
            | Self::CharacterIs { .. }
            | Self::CurCharacterElement { .. } => {}
        }
    }
}

/// A number: literal, the skill's `Gcg_DeclaredValueSet` entry, a token of this card, or a count.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum Value {
    Const(i32),
    /// The file's signed key hash, as written there.
    Declared {
        declared: i32,
    },
    /// A token of the first character `target` names, of its first attachment of id `attached`.
    Attached {
        attached: CardId,
        token: TokenKey,
        #[serde(default = "character")]
        target: Target,
    },
    /// A token of the first card `card` names, 0 when it names none.
    Card {
        card: Target,
        token: TokenKey,
    },
    /// A token of `side`'s first card in play of id `in_play`, 0 when there is none.
    InPlay {
        in_play: CardId,
        token: TokenKey,
        #[serde(default)]
        side: Side,
        /// Divides the token, rounding down.
        #[serde(default = "one_i32")]
        per: i32,
    },
    /// Untagged, so it comes after every other variant holding a `token`.
    Var {
        token: TokenKey,
    },
    /// That count of the owner's, or of the opponent's with `of`.
    Count {
        count: Count,
        #[serde(default)]
        of: Side,
    },
    /// A number the firing event carries, 0 when it has none.
    Event {
        event: EventValue,
    },
    /// `mastery` raised by itself per `every` Elemental Mastery of the reacting side.
    Mastery {
        mastery: i32,
        #[serde(default = "one_i32")]
        every: i32,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub enum EventValue {
    /// The damage being revised or dealt, or the HP a heal gave.
    Amount,
    /// The id of the event's cur card.
    Card,
    /// The current dice cost of the event's cur card, its marks counted.
    CardCost,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub enum Target {
    /// The card running the script.
    This,
    /// The character this card is attached to or is, else the owner's active one.
    Character,
    Active,
    /// The owner's characters other than the active one.
    Standby,
    AllCharacters,
    OpponentActive,
    OpponentStandby,
    OpponentCharacters,
    /// The character the firing event is about; a reaction skill's is the reacted one.
    EventCharacter,
    /// The characters on the event character's side but it.
    EventCharacterOthers,
    /// The first card the player chose as the played card's target.
    Selected,
    SelectedSecond,
    Summons,
    OpponentSummons,
    /// The owner's combat statuses.
    CombatStatuses,
    /// The owner's standby character missing the most HP, the first of a tie; none unhurt.
    StandbyMostHurt,
    /// The owner's living characters below their maximum energy, the active one then the next.
    MissingEnergy,
    /// `MissingEnergy` but the active character.
    StandbyMissingEnergy,
    /// The owner's character of this id.
    OwnCharacter(CardId),
    /// The opponent's character of this id.
    OpponentCharacter(CardId),
    /// The character the event's damage goes to.
    DamageTarget,
    /// The owner's living character missing the most HP, the first of a tie; none unhurt.
    MostHurt,
    /// The opponent's next living character after its active one.
    OpponentNext,
    /// `Active`; a status created on it while it is defeated goes on the one its side picks next.
    ActiveOrChosen,
    /// The character the card leaving play was attached to.
    EventHolder,
    /// The firing event's cur card.
    EventCard,
    /// The opponent's living character nearest the cur character's position, the lower on a tie.
    OpponentNearest,
    /// The owner's next living character after its active one.
    Next,
    /// The living character of either side with the most HP, the opponent's first on a tie.
    FieldHighestHp,
    /// The owner's first combat status holding shield points.
    ShieldCombatStatus,
    /// The owner's living character missing the least HP, the first of a tie.
    LeastHurt,
    /// The opponent's living character with the least HP, the first of a tie.
    OpponentLowestHp,
    /// The opponent's living character before its active one, wrapping; none when it is alone.
    OpponentPrevious,
    /// The opponent's living character with the most HP, the first of a tie.
    OpponentHighestHp,
    /// The opponent's 2 living characters with the least HP, the first of a tie.
    OpponentTwoLowestHp,
    /// One of the opponent's living characters at random for a `Damage`; elsewhere all of them.
    OpponentRandom,
    /// The event character's side, it included.
    EventCharacterSide,
    /// The event character's side's living character before its active one, wrapping.
    EventCharacterPrevious,
    /// The owner's living character with the least HP, the first of a tie.
    LowestHp,
    /// The owner's living character before its active one, wrapping; none when it is alone.
    Previous,
    /// The owner's characters whose kit holds this skill, an NPC variant's included.
    OwnCharacterWithSkill(SkillId),
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum Place {
    Status {
        on: Target,
    },
    CombatStatus {
        side: Side,
    },
    Summon {
        side: Side,
    },
    Support {
        side: Side,
    },
    /// The owner's hand; nothing past the hand limit.
    Hand,
    Deck {
        side: Side,
        #[serde(default)]
        at: DeckSpot,
    },
}

/// Where in a deck a created card goes.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
pub enum DeckSpot {
    #[default]
    Random,
    Top,
    /// The start of stretch `part` of `parts` equal ones, counted from the bottom.
    Spread {
        part: u8,
        parts: u8,
    },
    /// Anywhere among the deck's top this many cards.
    WithinTop(u8),
    /// The deck's `n`th card from the top, or its bottom when it is shorter.
    FromTop(u8),
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
pub enum Side {
    #[default]
    Own,
    Opponent,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CardFilter {
    #[serde(default)]
    pub kind: Option<CardKind>,
    #[serde(default)]
    pub tag: Option<CardTag>,
    #[serde(default)]
    pub mark: Option<CardMark>,
    /// Only cards of this id.
    #[serde(default)]
    pub card: Option<CardId>,
}

/// The 7.2 attachment cards 201, 202, 204, 206 and 207 a hand or deck card can hold.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub enum CardMark {
    CostIncrease,
    CostReduction,
    /// Its element and matching dice are unaligned; tuned, it gives an Omni die.
    Empowerment,
    Untunable,
    /// Its owner's character with the most HP takes its stacks as Piercing after the End Phase.
    ElectricShock,
}

/// Which cards a `MarkCards` picks.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub enum MarkPick {
    Random,
    /// The highest current cost hand cards, ties at random.
    Highest,
    /// Random hand cards whose current cost is at least this many dice.
    AtLeast(u32),
    DeckTop,
    DeckRandom,
    /// This card, while it is in its owner's hand.
    This,
    /// The firing event's cur card, while it is in its owner's hand.
    EventCard,
    /// Every hand card the filter takes.
    All,
    /// Every deck card the filter takes.
    DeckAll,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub enum DiceGen {
    Omni,
    Of(Element),
    /// The owner's active character's element.
    ActiveElement,
    /// The cur character's element.
    CharacterElement,
    /// Each die a different random basic element.
    DifferentBasic,
    /// The element of the owner's next living character after the active one.
    NextElement,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub enum SwitchTo {
    Next,
    Previous,
    OpponentNext,
    OpponentPrevious,
    /// The event character's side, only while that character is its living active one.
    EventCharacterNext,
    /// As `EventCharacterNext` to the previous one, which then takes the event character's place.
    EventCharacterPreviousSwapping,
    /// The owner's living character of this id.
    Character(CardId),
    /// The played card's first target, the owner's living character.
    Selected,
    /// The living character this card is attached to.
    Holder,
    /// The opponent's living character nearest the cur character's position, the lower on a tie.
    OpponentNearest,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub enum VarOp {
    Set,
    Add,
    Sub,
    /// Half the token, rounded down; the value is ignored.
    Halve,
}

/// Dice added to a cost; a negative delta takes element, then matching, then unaligned dice.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub struct CostDelta(pub i8);

/// A `GCG_TAG_*` name from a card row's `tagList`.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct CardTag(pub String);

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub enum Cmp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl Cmp {
    pub fn holds(self, left: i32, right: i32) -> bool {
        match self {
            Self::Eq => left == right,
            Self::Ne => left != right,
            Self::Lt => left < right,
            Self::Le => left <= right,
            Self::Gt => left > right,
            Self::Ge => left >= right,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub enum Count {
    Round,
    /// The owner's dice.
    Dice,
    /// The owner's hand.
    Hand,
    /// The owner's summons.
    Summons,
    /// Cards the owner played this round, the running one included.
    Plays,
    /// Distinct elements of the owner's characters, defeated ones included.
    ElementKinds,
    /// Dice of the row costs of the cards attached to the owner's characters.
    EquippedCost,
    /// Distinct faces among the owner's dice, Omni included.
    DiceKinds,
    /// The owner's supports that left play this match.
    SupportsDiscarded,
    /// The owner's supports in play.
    Supports,
    /// Cards the owner discarded or tuned this round.
    Discards,
    /// The owner's defeated characters.
    Defeated,
    /// Kinds of mark, Invalidation included, on the owner's hand cards.
    HandMarkKinds,
    /// Damage the last skill a character used dealt before shields, reactions' hits included.
    SkillDamage,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub enum Parity {
    Even,
    Odd,
}

/// One `Gcg_DeclaredValueSet` file's numbers by key hash.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeclaredValues(pub BTreeMap<i32, i32>);

impl DeclaredValues {
    pub fn get(&self, key: i32) -> Option<i32> {
        self.0.get(&key).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_summon_script_parses_with_its_trigger_usage_and_declared_damage() {
        let json = r#"{
            "name": "Summon_115011",
            "triggers": [{
                "point": "EndPhase",
                "then": [{"type": "Damage", "element": {"Of": "Anemo"},
                          "amount": {"declared": -2060930438}, "target": "OpponentActive"}],
                "consume": 1
            }],
            "usage": {"count": 2}
        }"#;

        let script: SkillScript = serde_json::from_str(json).unwrap();

        assert_eq!(
            script.usage,
            Some(Usage {
                count: Value::Const(2),
                token: None,
            })
        );
        let trigger = &script.triggers[0];
        assert_eq!(
            (trigger.point, trigger.consume),
            (TriggerPoint::EndPhase, 1)
        );
        assert_eq!(trigger.when, Condition::Always);
        assert_eq!(
            trigger.then,
            [Effect::Damage {
                element: DamageElement::Of(Element::Anemo),
                amount: Value::Declared {
                    declared: -2_060_930_438
                },
                target: Target::OpponentActive,
            }]
        );
    }

    #[test]
    fn modifiers_conditions_and_values_parse_in_every_shape() {
        let json = r#"{
            "name": "Status_Test",
            "on_use": [
                {"type": "CreateCard", "card": 111,
                    "place": {"type": "Status", "on": "Character"}},
                {"type": "ChangeCardVar", "token": 8, "op": "Add", "value": {"token": 7}}],
            "modifiers": [
                {"type": "DamageRevise", "delta": 1, "when": {"type": "All", "of": [
                    {"type": "CurSkillHasTag", "tag": "Normal"},
                    {"type": "Not", "of": {"type": "CheckParity", "of": "Round",
                        "parity": "Odd"}}]}},
                {"type": "BeingHitDamageReduceToHalf"},
                {"type": "SkillUseCostRevise", "delta": -1},
                {"type": "FixRerollDice", "face": "Omni"}
            ]
        }"#;

        let script: SkillScript = serde_json::from_str(json).unwrap();

        assert_eq!(script.created_cards(), [CardId(111)]);
        assert_eq!(
            script.on_use[1],
            Effect::ChangeCardVar {
                token: TokenKey::LIFE,
                op: VarOp::Add,
                value: Value::Var {
                    token: TokenKey::SHIELD
                },
                target: Target::This,
                card: None,
                tag: None,
                max: None,
            }
        );
        assert_eq!(
            script.modifiers[2],
            Modifier::SkillUseCostRevise {
                delta: CostDelta(-1),
                when: Condition::Always,
                on: None,
                keep_usage: false,
                scope: ReviseScope::Covered,
                spend: None,
            }
        );
        let Modifier::DamageRevise { when, .. } = &script.modifiers[0] else {
            panic!("{:?}", script.modifiers[0]);
        };
        assert!(matches!(when, Condition::All { of } if of.len() == 2));
    }

    #[test]
    fn an_unknown_effect_or_field_fails_to_parse() {
        let unknown_effect = r#"{"name": "x", "on_use": [{"type": "Teleport"}]}"#;
        let unknown_field = r#"{"name": "x", "trigers": []}"#;

        assert!(serde_json::from_str::<SkillScript>(unknown_effect).is_err());
        assert!(serde_json::from_str::<SkillScript>(unknown_field).is_err());
    }

    #[test]
    fn comparisons_hold_as_named() {
        assert!(Cmp::Le.holds(3, 3) && !Cmp::Lt.holds(3, 3));
        assert!(Cmp::Ne.holds(1, 2) && Cmp::Ge.holds(2, 1) && Cmp::Gt.holds(2, 1));
        assert!(Cmp::Eq.holds(0, 0));
    }

    #[test]
    fn branches_and_random_picks_report_their_cards_and_declared_keys() {
        let json = r#"{
            "name": "Char_Skill_22014",
            "duration": {"rounds": {"declared": 4}},
            "per_round": 1,
            "play_when": {"type": "CountOf", "of": "Summons", "cmp": "Ge",
                "value": {"declared": 5}},
            "on_use": [{"type": "Conditional",
                "when": {"type": "SkillUsesThisRound", "cmp": "Eq", "value": {"declared": 1}},
                "then": [{"type": "CreateCard", "card": 7,
                    "place": {"type": "Summon", "side": "Own"}, "duration": {"declared": 2}}],
                "otherwise": [{"type": "CreateRandomCard", "cards": [8, 9],
                    "count": {"declared": 3}, "place": {"type": "Summon", "side": "Own"}}]}]
        }"#;

        let script: SkillScript = serde_json::from_str(json).unwrap();

        assert_eq!(script.created_cards(), [CardId(7), CardId(8), CardId(9)]);
        let mut keys = script.declared_keys();
        keys.sort_unstable();
        assert_eq!(keys, [1, 2, 3, 4, 5]);
        assert_eq!(script.per_round, Some(1));
        assert!(!script.misplaces_damage_revise(false));
    }

    #[test]
    fn a_damage_revise_inside_a_branch_is_misplaced_even_for_a_reaction_skill() {
        let json = r#"{"name": "x", "on_use": [{"type": "Conditional",
            "when": {"type": "Always"}, "then": [{"type": "DamageRevise", "delta": 1}]}]}"#;

        let script: SkillScript = serde_json::from_str(json).unwrap();

        assert!(script.misplaces_damage_revise(true));
    }

    #[test]
    fn the_wave_two_shapes_parse() {
        let json = r#"{
            "name": "Wave_Two",
            "triggers": [{"point": "AfterSkill", "either_side": true, "then": [
                {"type": "CreateCard", "card": 7, "place": {"type": "Hand"}, "usage": 3},
                {"type": "ChangeOnstage", "to": {"Character": 1403}},
                {"type": "GenDice", "face": "DifferentBasic", "count": 3},
                {"type": "UseSkill", "skill": 14032, "by": 1403},
                {"type": "DiscardCard", "card": 7}]}],
            "modifiers": [{"type": "ChangeCharacterSetQuick"},
                {"type": "PlayCardCostFromToken", "token": 16,
                    "when": {"type": "DeckTagKinds", "tags": ["GCG_TAG_WEAPON"], "cmp": "Ge",
                        "value": {"declared": 9}}}]
        }"#;

        let script: SkillScript = serde_json::from_str(json).unwrap();

        assert!(script.triggers[0].either_side);
        assert_eq!(script.created_cards(), [CardId(7)]);
        assert_eq!(script.declared_keys(), [9]);
        assert_eq!(
            script.triggers[0].then[1],
            Effect::ChangeOnstage {
                to: SwitchTo::Character(CardId(1403))
            }
        );
        assert_eq!(
            script.modifiers[0],
            Modifier::ChangeCharacterSetQuick {
                when: Condition::Always
            }
        );
    }

    #[test]
    fn the_wave_three_shapes_parse() {
        let json = r#"{
            "name": "Wave_Three",
            "prepare": 14054,
            "modifiers": [
                {"type": "SkillUseCostRevise", "delta": -1, "keep_usage": true,
                    "when": {"type": "ChargedAttack"}},
                {"type": "NoEnergyGain", "when": {"type": "SkillUsesThisRound", "cmp": "Ge",
                    "value": 1, "skill": 14054}}]
        }"#;

        let script: SkillScript = serde_json::from_str(json).unwrap();

        assert_eq!(script.prepare, Some(SkillId(14054)));
        assert_eq!(
            script.modifiers[0],
            Modifier::SkillUseCostRevise {
                delta: CostDelta(-1),
                when: Condition::ChargedAttack,
                on: None,
                keep_usage: true,
                scope: ReviseScope::Covered,
                spend: None,
            }
        );
        assert_eq!(
            script.modifiers[1],
            Modifier::NoEnergyGain {
                when: Condition::SkillUsesThisRound {
                    cmp: Cmp::Ge,
                    value: Value::Const(1),
                    skill: Some(SkillId(14054)),
                }
            }
        );
    }

    #[test]
    fn the_last_pool_shapes_parse() {
        let json = r#"{
            "name": "Last_Pool",
            "prepare_normal_attack": true,
            "triggers": [{"point": "AfterSkill", "in_hand": true,
                "when": {"type": "EventCharacterHasTag", "tag": "GCG_TAG_CAMP_MONSTER"},
                "then": [
                    {"type": "MarkCards", "marks": ["CostReduction"], "pick": "This"},
                    {"type": "IncreaseMaxHp", "amount": 1, "target": "AllCharacters",
                        "tag": "GCG_TAG_CAMP_MONSTER", "random": true},
                    {"type": "Draw", "count": 1, "extreme_cost": true},
                    {"type": "Redraw"},
                    {"type": "ActAgain"},
                    {"type": "CreateFromToken", "token": 120,
                        "marks": ["CostReduction", "CostReduction"]},
                    {"type": "ChangeCardVar", "token": 120, "op": "Set",
                        "value": {"event": "Card"}, "target": "ShieldCombatStatus"}]}]
        }"#;

        let script: SkillScript = serde_json::from_str(json).unwrap();

        assert!(script.prepare_normal_attack);
        assert!(script.triggers[0].in_hand);
        let then = &script.triggers[0].then;
        assert_eq!(
            then[5],
            Effect::CreateFromToken {
                token: TokenKey(120),
                marks: vec![CardMark::CostReduction; 2],
            }
        );
        assert!(matches!(
            then[6],
            Effect::ChangeCardVar {
                value: Value::Event {
                    event: EventValue::Card
                },
                target: Target::ShieldCombatStatus,
                ..
            }
        ));
        assert!(script.declared_keys().is_empty());
    }
}
