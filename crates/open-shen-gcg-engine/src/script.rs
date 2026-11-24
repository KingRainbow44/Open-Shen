use std::collections::BTreeMap;

use serde::Deserialize;

use crate::catalog::{CardKind, SkillTag};
use crate::damage::DamageElement;
use crate::dice::{DieFace, Element};
use crate::ids::{CardId, TokenKey};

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
}

impl SkillScript {
    /// Every card id a `CreateCard` of this script names, triggers included.
    pub fn created_cards(&self) -> Vec<CardId> {
        let triggered = self.triggers.iter().flat_map(|trigger| &trigger.then);

        self.on_use
            .iter()
            .chain(triggered)
            .filter_map(|effect| match effect {
                Effect::CreateCard { card, .. } => Some(*card),
                _ => None,
            })
            .collect()
    }

    /// Every `Value::Declared` key the script reads, conditions included.
    pub(crate) fn declared_keys(&self) -> Vec<i32> {
        let mut values: Vec<Value> = self.usage.iter().map(|usage| usage.count).collect();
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
                Value::Const(_) | Value::Var { .. } => None,
            })
            .collect()
    }

    /// True for a `DamageRevise` in a trigger, or in `on_use` of a skill no reaction names.
    pub(crate) fn misplaces_damage_revise(&self, reaction_skill: bool) -> bool {
        let revise = |effect: &Effect| matches!(effect, Effect::DamageRevise { .. });
        let mut triggered = self.triggers.iter().flat_map(|trigger| &trigger.then);
        triggered.any(revise) || (!reaction_skill && self.on_use.iter().any(revise))
    }

    pub(crate) fn adds_shield(&self) -> bool {
        self.modifiers
            .iter()
            .any(|modifier| matches!(modifier, Modifier::AddShield { .. }))
    }
}

/// The card's `GCG_TOKEN_LIFE` as it enters play; the card leaves when it reaches 0.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Usage {
    pub count: Value,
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
    },
    DestroyCard {
        target: Target,
    },
    TransferModifyCard {
        target: Target,
    },
    Draw {
        count: Value,
        #[serde(default)]
        filter: Option<CardFilter>,
    },
    GenDice {
        face: DiceGen,
        count: Value,
    },
    Reroll {
        times: Value,
    },
    /// Official `maxAbsorbNumTotal`; the count absorbed is added to `token` of this card.
    AbsorbUnusedDice {
        max: Value,
        token: TokenKey,
    },
    Charge {
        amount: Value,
        target: Target,
    },
    TransferEnergy {
        from: Target,
        to: Target,
    },
    ChangeOnstage {
        to: SwitchTo,
    },
    ChangeCardVar {
        token: TokenKey,
        op: VarOp,
        value: Value,
    },
    /// A reaction skill's bonus to the hit that set it off; the load refuses it anywhere else.
    DamageRevise {
        delta: Value,
    },
    FinishDuel {
        winner: Side,
    },
}

impl Effect {
    fn values(&self, out: &mut Vec<Value>) {
        match self {
            Self::Damage { amount, .. }
            | Self::Heal { amount, .. }
            | Self::Charge { amount, .. } => {
                out.push(*amount);
            }
            Self::Revive { hp, .. } => out.push(*hp),
            Self::Draw { count, .. } | Self::GenDice { count, .. } => out.push(*count),
            Self::Reroll { times } => out.push(*times),
            Self::AbsorbUnusedDice { max, .. } => out.push(*max),
            Self::ChangeCardVar { value, .. } => out.push(*value),
            Self::DamageRevise { delta } => out.push(*delta),
            Self::CreateCard { max_stack, .. } => out.extend(max_stack),
            Self::AttachElement { .. }
            | Self::DestroyCard { .. }
            | Self::TransferModifyCard { .. }
            | Self::TransferEnergy { .. }
            | Self::ChangeOnstage { .. }
            | Self::FinishDuel { .. } => {}
        }
    }
}

/// Official `GCGEffect*`.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum Modifier {
    AddShield {
        points: Value,
    },
    BeingHitDamageRevise {
        delta: Value,
        #[serde(default)]
        when: Condition,
    },
    BeingHitDamageReduceToHalf,
    DamageRevise {
        delta: Value,
        #[serde(default)]
        when: Condition,
        #[serde(default)]
        scope: ReviseScope,
    },
    AttachPhysicDamageToElement {
        element: Element,
    },
    SkillUseCostRevise {
        delta: CostDelta,
        #[serde(default)]
        when: Condition,
    },
    PlayCardCostRevise {
        delta: CostDelta,
        #[serde(default)]
        when: Condition,
    },
    ChangeCharacterReviseCost {
        delta: CostDelta,
    },
    ChangeCharacterSetQuick,
    FixRerollDice {
        face: DieFace,
    },
}

impl Modifier {
    fn values(&self, out: &mut Vec<Value>) {
        match self {
            Self::AddShield { points } => out.push(*points),
            Self::BeingHitDamageRevise { delta, when } | Self::DamageRevise { delta, when, .. } => {
                out.push(*delta);
                when.values(out);
            }
            Self::SkillUseCostRevise { when, .. } | Self::PlayCardCostRevise { when, .. } => {
                when.values(out);
            }
            Self::BeingHitDamageReduceToHalf
            | Self::AttachPhysicDamageToElement { .. }
            | Self::ChangeCharacterReviseCost { .. }
            | Self::ChangeCharacterSetQuick
            | Self::FixRerollDice { .. } => {}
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
            Self::CurCharacterHp { value, .. } | Self::CurCharacterEnergy { value, .. } => {
                out.push(*value);
            }
            Self::Always
            | Self::CurSkillHasTag { .. }
            | Self::CurCardHasTag { .. }
            | Self::CheckParity { .. }
            | Self::CurRoundHasCharacterDie
            | Self::CurDamageElement { .. }
            | Self::DamageToOpponentActive => {}
        }
    }
}

/// A number: literal, from the skill's `Gcg_DeclaredValueSet` entry, or a token of this card.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum Value {
    Const(i32),
    /// The file's signed key hash, as written there.
    Declared {
        declared: i32,
    },
    Var {
        token: TokenKey,
    },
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
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum Place {
    Status { on: Target },
    CombatStatus { side: Side },
    Summon { side: Side },
    Support { side: Side },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub enum Side {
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
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub enum DiceGen {
    Omni,
    Of(Element),
    /// The owner's active character's element.
    ActiveElement,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub enum SwitchTo {
    Next,
    Previous,
    OpponentNext,
    OpponentPrevious,
    /// The event character's side, only while that character is its living active one.
    EventCharacterNext,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub enum VarOp {
    Set,
    Add,
    Sub,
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
                count: Value::Const(2)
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
                }
            }
        );
        assert_eq!(
            script.modifiers[2],
            Modifier::SkillUseCostRevise {
                delta: CostDelta(-1),
                when: Condition::Always
            }
        );
        let Modifier::DamageRevise { when, .. } = &script.modifiers[0] else {
            panic!("{:?}", script.modifiers[0]);
        };
        assert!(matches!(when, Condition::All { of } if of.len() == 2));
        assert!(!script.adds_shield());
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
}
