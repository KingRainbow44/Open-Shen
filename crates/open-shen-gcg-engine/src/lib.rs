//! The card duel (Genius Invokation) as a pure, deterministic state machine.

mod catalog;
mod damage;
mod dice;
mod error;
mod ids;
mod phase;
mod rng;
mod setup;
#[cfg(any(test, feature = "test-catalog"))]
mod testing;

pub use catalog::{
    CardCatalog, CardDef, CardKind, CharacterDef, DeckLimits, GenericDamage, Reaction,
    ReactionTable, RuleConfig, SkillDef, SkillRun, SkillTag, generic_damage,
};
pub use damage::DamageElement;
pub use dice::{Cost, CostItem, CostKind, Dice, DieFace, Element, Payment, pay};
pub use error::{CatalogError, OpError, SetupError, StoreError};
pub use ids::{CardGuid, CardId, Controller, DeckId, DuelTime, RuleId, SkillId, TokenKey};
pub use phase::{Awaiting, Phase};
pub use rng::DuelRng;
pub use setup::{DeckList, DuelSetup, FirstHand, PhaseTimers, SeatKind, SeatSetup};
#[cfg(any(test, feature = "test-catalog"))]
pub use testing::TestCatalog;
