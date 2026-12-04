//! The card duel (Genius Invokation) as a pure, deterministic state machine.

pub mod ai;
mod artistry;
mod builtin;
mod catalog;
mod damage;
mod dice;
mod effect;
mod error;
mod gm;
mod ids;
mod intention;
mod modifier;
mod ops;
mod output;
#[cfg(test)]
mod pack_cards;
mod phase;
mod preview;
pub mod proto;
mod reaction;
mod resolve;
mod rng;
mod script;
mod setup;
mod state;
mod store;
mod tag;
#[cfg(any(test, feature = "test-catalog"))]
mod testing;
mod trigger;
mod view;

pub use catalog::{
    AttackDamage, AttackReach, CardCatalog, CardDef, CardKind, CharacterDef, DeckLimits,
    GenericDamage, RULES_REVISION, Reaction, ReactionTable, RuleConfig, SkillDef, SkillRun,
    SkillTag, attack_damage, generic_damage,
};
pub use damage::DamageElement;
pub use dice::{Cost, CostItem, CostKind, Dice, DieFace, Element, Payment, pay};
pub use effect::DICE_MAX;
pub use error::{AiError, CatalogError, OpError, SetupError, StoreError};
pub use gm::GmChange;
pub use ids::{CardGuid, CardId, Controller, DeckId, DuelTime, RuleId, SkillId, TokenKey};
pub use ops::Operation;
pub use output::{
    ActionKind, CardSnapshot, CostRevise, DamageDetail, Msg, Pack, PerformKind, Reason,
};
pub use phase::{Awaiting, Phase};
pub use preview::{
    CardPreview, HpChange, HpChangeKind, PreviewCard, PreviewResult, ReactionPreview, SkillPreview,
    SwitchPreview, TokenPreview,
};
pub use reaction::{Aura, attach_token};
pub use rng::DuelRng;
pub use script::{
    CardFilter, CardTag, Cmp, Condition, CostDelta, Count, DeclaredValues, DiceGen, Effect,
    Modifier, Parity, Place, Side, SkillScript, SwitchTo, Target, Trigger, TriggerPoint, Usage,
    Value, VarOp,
};
pub use setup::{
    DeckList, DuelMode, DuelSetup, FirstHand, PhaseTimers, PlannedIntention, ReserveCard, SeatKind,
    SeatSetup,
};
pub use state::{
    CardState, CharacterState, Duel, DuelStats, EndReason, Field, Life, Outcome, RoundVars, Zone,
};
#[cfg(any(test, feature = "test-catalog"))]
pub use testing::TestCatalog;
pub use view::{DuelView, FieldView, TimerView};
