use open_shen_ecs::prelude::Entity;
use open_shen_types::AbilityHash;

use crate::instance::ids::{InstancedAbilityId, InstancedModifierId};

/// `Display` is the `reason` of `AbilityInvocationFailNotify`.
#[derive(Debug, thiserror::Error)]
pub enum AbilityError {
    #[error("no ability config with hash {0:?}")]
    UnknownAbility(AbilityHash),
    #[error("{0:?} has no ability instance {1:?}")]
    NoInstance(Entity, InstancedAbilityId),
    /// The 7.2 client adds abilities in a payload its protocol lacks, so no fail is sent.
    #[error("{0:?} has no ability instance {1:?}, maybe one the client added unseen")]
    Unseen(Entity, InstancedAbilityId),
    #[error("{0:?} holds an embryo of another ability at {1:?}")]
    HeldEmbryo(Entity, InstancedAbilityId),
    #[error("{0:?} has no modifier {1:?}")]
    NoModifier(Entity, InstancedModifierId),
    #[error("ability {0:?} has no modifier local id {1}")]
    NoModifierConfig(AbilityHash, i32),
    #[error("modifier id {0} is out of range")]
    ModifierIdRange(u32),
    #[error("ability string without a str or hash")]
    EmptyKey,
}
