//! The card duel (Genius Invokation) as a pure, deterministic state machine.

pub mod ai;
mod catalog;
mod damage;
mod dice;
mod error;
mod ids;
mod ops;
mod phase;
pub mod proto;
mod pve;
mod resolve;
mod script;
mod setup;
mod state;
mod store;
#[cfg(any(test, feature = "test-catalog"))]
mod testing;
mod view;

pub use catalog::{
    AttackDamage, AttackReach, CardCatalog, CardDef, CardKind, CharacterDef, DeckLimits,
    GenericDamage, RULES_REVISION, Reaction, ReactionTable, RuleConfig, SkillDef, SkillRun,
    SkillTag, attack_damage, generic_damage,
};
pub use damage::DamageElement;
pub use damage::reaction::{Aura, attach_token};
pub use dice::rng::DuelRng;
pub use dice::{Cost, CostItem, CostKind, Dice, DieFace, Element, Payment, pay};
pub use error::{AiError, CatalogError, OpError, SetupError, StoreError};
pub use ids::{CardGuid, CardId, Controller, DeckId, DuelTime, RuleId, SkillId, TokenKey};
pub use ops::Operation;
pub use ops::gm::GmChange;
pub use phase::{Awaiting, Phase};
pub use script::effect::DICE_MAX;
pub use script::{
    CardFilter, CardTag, Cmp, Condition, CostDelta, Count, DeclaredValues, DiceGen, Effect,
    Modifier, Parity, Place, Side, SkillScript, SwitchTo, Target, Trigger, TriggerPoint, Usage,
    Value, VarOp,
};
pub use setup::{
    DeckList, DiceCurve, DuelMode, DuelSetup, FirstHand, FixedRoll, PhaseTimers, PveRule,
    ReserveCard, SeatKind, SeatSetup, StartingCard,
};
pub use state::{
    CardState, CharacterState, Duel, DuelStats, EndReason, Field, Life, Outcome, RoundVars, Zone,
};
#[cfg(any(test, feature = "test-catalog"))]
pub use testing::TestCatalog;
pub use view::output::{
    ActionKind, CardSnapshot, CostRevise, DamageDetail, Msg, Pack, PerformKind, Reason,
};
pub use view::preview::{
    CardPreview, HpChange, HpChangeKind, PreviewCard, PreviewResult, ReactionPreview, SkillPreview,
    SwitchPreview, TokenPreview,
};
pub use view::{DuelView, FieldView, TimerView};
