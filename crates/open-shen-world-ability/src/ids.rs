//! Instanced ids; they move to 043's `world-combat` once it lands, as buffs and auras store them.

/// Entity-local; embryos take 1..n, the client picks the rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InstancedAbilityId(pub u32);

/// Chosen by the client, one space per `ModifierScope`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InstancedModifierId(pub u32);
