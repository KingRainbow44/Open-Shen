//! Instanced ids, to move to `world-combat` once it lands, as buffs and auras store them.

/// An ability instance id, local to its entity.
///
/// Embryos take 1..n, the client picks the rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InstancedAbilityId(pub u32);

/// Chosen by the client, one space per `ModifierScope`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InstancedModifierId(pub u32);
