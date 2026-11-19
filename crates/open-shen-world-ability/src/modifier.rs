use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::AbilityAttachedModifier;
use open_shen_resources::{AbilityKey, AbilityState};
use open_shen_types::{AbilityHash, UnixMillis};
use tracing::debug;

use crate::error::AbilityError;
use crate::ids::{InstancedAbilityId, InstancedModifierId};
use crate::state::{add_threshold, pop_state, push_state, remove_threshold};

/// `[game.ability]`; the bound is official `modifier_id_error_num`, `u32::MAX` lifts it.
#[derive(Resource, Clone, Copy, Debug)]
pub struct AbilityConfig {
    pub max_instanced_modifier_id: u32,
    /// Official `is_use_server_override_map`: evals and syncs prefer the server's overrides.
    pub use_server_override_map: bool,
}

impl Default for AbilityConfig {
    fn default() -> Self {
        Self {
            max_instanced_modifier_id: 2000,
            use_server_override_map: false,
        }
    }
}

/// The two id spaces of official `findAppliedModifier(id, is_server_modifier)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ModifierScope {
    Ability,
    ServerBuff,
}

pub type ModifierKey = (ModifierScope, InstancedModifierId);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Durability {
    pub remaining: f32,
    pub reduce_ratio: f32,
}

/// One modifier the authority client applied, mirrored for sync to late joiners.
#[derive(Clone, Debug, PartialEq)]
pub struct AppliedModifier {
    pub id: InstancedModifierId,
    pub scope: ModifierScope,
    /// The head's `target_id`, else the entry's entity; `None` for an unresolved `target_id`.
    pub parent_entity: Option<Entity>,
    pub parent_ability: InstancedAbilityId,
    pub parent_name: AbilityHash,
    pub parent_override: AbilityKey,
    /// `modifier_local_id`, the index in the parent config's name-sorted modifiers.
    pub config_index: u32,
    pub state: Option<AbilityState>,
    /// Raw, as the client sent it; 0 is none.
    pub apply_entity_id: u32,
    pub attached: Option<AbilityAttachedModifier>,
    pub is_attached_parent_ability: bool,
    pub durability: Option<Durability>,
    pub is_durability_zero: bool,
    pub server_buff_uid: u32,
    pub properties: Vec<(AbilityKey, f32)>,
    /// The config's `Actor_HpThresholdRatio`, evaluated on the parent ability when applied.
    pub hp_threshold_ratio: Option<f32>,
    pub applied_at: UnixMillis,
}

impl AppliedModifier {
    pub fn key(&self) -> ModifierKey {
        (self.scope, self.id)
    }
}

#[derive(Component, Clone, Debug, Default)]
pub struct Modifiers(BTreeMap<ModifierKey, AppliedModifier>);

impl Modifiers {
    pub fn get(&self, key: ModifierKey) -> Option<&AppliedModifier> {
        self.0.get(&key)
    }

    pub fn get_mut(&mut self, key: ModifierKey) -> Option<&mut AppliedModifier> {
        self.0.get_mut(&key)
    }

    /// Ability scope first, each in id order.
    pub fn iter(&self) -> impl Iterator<Item = &AppliedModifier> {
        self.0.values()
    }
}

/// Official refuses id 0 and ids above `max_instanced_modifier_id`.
pub fn apply_modifier(
    world: &mut World,
    target: Entity,
    modifier: AppliedModifier,
) -> Result<(), AbilityError> {
    let id = modifier.id.0;
    let bound = world
        .get_resource::<AbilityConfig>()
        .copied()
        .unwrap_or_default()
        .max_instanced_modifier_id;
    if id == 0 || id > bound {
        return Err(AbilityError::ModifierIdRange(id));
    }

    let key = modifier.key();
    if remove_modifier(world, target, key).is_some() {
        debug!("{target}: modifier {key:?} replaced");
    }
    let (state, ratio) = (modifier.state, modifier.hp_threshold_ratio);
    world
        .entity_mut(target)
        .entry::<Modifiers>()
        .or_default()
        .into_mut()
        .0
        .insert(key, modifier);
    if let Some(ratio) = ratio {
        add_threshold(world, target, key, ratio);
    }
    if let Some(state) = state {
        push_state(world, target, state);
    }
    Ok(())
}

pub fn remove_modifier(
    world: &mut World,
    target: Entity,
    key: ModifierKey,
) -> Option<AppliedModifier> {
    let removed = world.get_mut::<Modifiers>(target)?.0.remove(&key)?;
    if removed.hp_threshold_ratio.is_some() {
        remove_threshold(world, target, key);
    }
    if let Some(state) = removed.state {
        pop_state(world, target, state);
    }
    Some(removed)
}

#[cfg(test)]
mod tests {
    use open_shen_world_combat::{HpGuards, PileSlot};

    use super::*;
    use crate::state::{AbilityStateChanged, AbilityStates, StateChange};
    use crate::testing::{self, Harness};

    fn invincible(owner: Entity, id: u32) -> AppliedModifier {
        holding(AbilityState::Invincible, owner, id)
    }

    fn holding(state: AbilityState, owner: Entity, id: u32) -> AppliedModifier {
        AppliedModifier {
            state: Some(state),
            ..testing::modifier(owner, InstancedAbilityId(1), id)
        }
    }

    fn key(id: u32) -> ModifierKey {
        (ModifierScope::Ability, InstancedModifierId(id))
    }

    fn guards(harness: &Harness, entity: Entity) -> HpGuards {
        *harness.world.get::<HpGuards>(entity).unwrap()
    }

    #[test]
    fn an_invincible_modifier_pushes_and_pops_the_guard() {
        let mut harness = Harness::new();
        let entity = harness.world.spawn(HpGuards::default()).id();

        for id in [1, 2] {
            apply_modifier(&mut harness.world, entity, invincible(entity, id)).unwrap();
        }
        remove_modifier(&mut harness.world, entity, key(1)).unwrap();
        assert!(guards(&harness, entity).invincible.is_set());

        remove_modifier(&mut harness.world, entity, key(2)).unwrap();
        assert_eq!(guards(&harness, entity), HpGuards::default());
    }

    #[test]
    fn an_invincible_state_keeps_the_config_slot_apart() {
        let mut harness = Harness::new();
        let mut config = HpGuards::default();
        config.invincible.set(PileSlot::Base, true);
        let entity = harness.world.spawn(config).id();

        apply_modifier(&mut harness.world, entity, invincible(entity, 1)).unwrap();
        remove_modifier(&mut harness.world, entity, key(1)).unwrap();

        assert!(guards(&harness, entity).invincible.is_set());
    }

    #[test]
    fn a_limbo_modifier_pushes_and_pops_the_limbo_pile() {
        let mut harness = Harness::new();
        let entity = harness.world.spawn_empty().id();

        let limbo = holding(AbilityState::Limbo, entity, 1);
        apply_modifier(&mut harness.world, entity, limbo).unwrap();
        assert!(guards(&harness, entity).limbo.is_set());
        assert!(!guards(&harness, entity).blocks_damage());

        remove_modifier(&mut harness.world, entity, key(1)).unwrap();
        assert!(!guards(&harness, entity).limbo.is_set());
    }

    #[test]
    fn removing_lock_hp_clears_the_config_lock_as_official() {
        let mut harness = Harness::new();
        let mut config = HpGuards::default();
        config.lock_hp.set(PileSlot::Base, true);
        let entity = harness.world.spawn(config).id();

        let lock = holding(AbilityState::LockHP, entity, 1);
        apply_modifier(&mut harness.world, entity, lock).unwrap();
        assert!(guards(&harness, entity).blocks_damage());

        remove_modifier(&mut harness.world, entity, key(1)).unwrap();
        assert!(!guards(&harness, entity).lock_hp.is_set());
    }

    #[test]
    fn a_no_heal_state_locks_heals() {
        let mut harness = Harness::new();
        let entity = harness.world.spawn(HpGuards::default()).id();

        let no_heal = holding(AbilityState::NoHeal, entity, 1);
        apply_modifier(&mut harness.world, entity, no_heal).unwrap();
        assert!(guards(&harness, entity).lock_heal.is_set());

        remove_modifier(&mut harness.world, entity, key(1)).unwrap();
        assert!(!guards(&harness, entity).lock_heal.is_set());
    }

    #[test]
    fn a_state_emits_added_once_and_removed_when_its_pile_empties() {
        let mut harness = Harness::new();
        let entity = harness.world.spawn_empty().id();

        for id in [1, 2] {
            apply_modifier(&mut harness.world, entity, invincible(entity, id)).unwrap();
        }
        remove_modifier(&mut harness.world, entity, key(1)).unwrap();
        assert!(
            harness
                .world
                .get::<AbilityStates>(entity)
                .unwrap()
                .has(AbilityState::Invincible)
        );
        remove_modifier(&mut harness.world, entity, key(2)).unwrap();
        harness.settle();

        let changes: Vec<_> = harness
            .events::<AbilityStateChanged>()
            .into_iter()
            .map(|changed| (changed.state, changed.change))
            .collect();
        assert_eq!(
            changes,
            [
                (AbilityState::Invincible, StateChange::Added),
                (AbilityState::Invincible, StateChange::Removed)
            ]
        );
        assert!(
            !harness
                .world
                .get::<AbilityStates>(entity)
                .unwrap()
                .has(AbilityState::Invincible)
        );
    }

    #[test]
    fn a_replaced_modifier_releases_its_state() {
        let mut harness = Harness::new();
        let entity = harness.world.spawn_empty().id();

        apply_modifier(&mut harness.world, entity, invincible(entity, 1)).unwrap();
        let plain = testing::modifier(entity, InstancedAbilityId(1), 1);
        apply_modifier(&mut harness.world, entity, plain).unwrap();

        let states = harness.world.get::<AbilityStates>(entity).unwrap();
        assert!(!states.has(AbilityState::Invincible));
    }

    #[test]
    fn the_threshold_ratio_is_the_highest_pile_index() {
        let mut harness = Harness::new();
        let entity = harness.world.spawn_empty().id();
        let world = &mut harness.world;
        let line = |id, ratio| AppliedModifier {
            hp_threshold_ratio: Some(ratio),
            ..testing::modifier(entity, InstancedAbilityId(1), id)
        };
        let ratio = |world: &World| world.get::<HpGuards>(entity).unwrap().hp_threshold_ratio;

        apply_modifier(world, entity, line(1, 0.5)).unwrap();
        assert_eq!(ratio(world), 0.5);
        apply_modifier(world, entity, line(2, 0.3)).unwrap();
        assert_eq!(ratio(world), 0.3);
        remove_modifier(world, entity, key(1)).unwrap();
        assert_eq!(ratio(world), 0.3);
        apply_modifier(world, entity, line(3, 0.7)).unwrap();
        assert_eq!(ratio(world), 0.3);
        remove_modifier(world, entity, key(2)).unwrap();
        assert_eq!(ratio(world), 0.7);
        remove_modifier(world, entity, key(3)).unwrap();
        assert_eq!(ratio(world), 0.0);
    }

    #[test]
    fn server_buff_modifiers_use_their_own_id_space() {
        let mut harness = Harness::new();
        let entity = harness.world.spawn_empty().id();
        let buff = AppliedModifier {
            scope: ModifierScope::ServerBuff,
            ..testing::modifier(entity, InstancedAbilityId(1), 1)
        };

        apply_modifier(
            &mut harness.world,
            entity,
            testing::modifier(entity, InstancedAbilityId(1), 1),
        )
        .unwrap();
        apply_modifier(&mut harness.world, entity, buff).unwrap();

        assert_eq!(
            harness
                .world
                .get::<Modifiers>(entity)
                .unwrap()
                .iter()
                .count(),
            2
        );
    }

    #[test]
    fn a_modifier_id_above_2000_is_refused_by_default_as_official() {
        let mut harness = Harness::new();
        let entity = harness.world.spawn_empty().id();

        let at_bound = testing::modifier(entity, InstancedAbilityId(1), 2000);
        apply_modifier(&mut harness.world, entity, at_bound).unwrap();
        let above = testing::modifier(entity, InstancedAbilityId(1), 2001);
        let error = apply_modifier(&mut harness.world, entity, above).unwrap_err();

        assert!(matches!(error, AbilityError::ModifierIdRange(2001)));
        assert_eq!(error.to_string(), "modifier id 2001 is out of range");
    }

    #[test]
    fn a_raised_bound_accepts_a_larger_modifier_id() {
        let mut harness = Harness::new();
        harness.world.insert_resource(AbilityConfig {
            max_instanced_modifier_id: u32::MAX,
            ..AbilityConfig::default()
        });
        let entity = harness.world.spawn_empty().id();
        let modifier = testing::modifier(entity, InstancedAbilityId(1), 5_000_000);

        apply_modifier(&mut harness.world, entity, modifier).unwrap();
    }

    #[test]
    fn modifier_id_zero_is_rejected_as_official() {
        let mut harness = Harness::new();
        let entity = harness.world.spawn_empty().id();
        let modifier = testing::modifier(entity, InstancedAbilityId(1), 0);

        let error = apply_modifier(&mut harness.world, entity, modifier).unwrap_err();
        assert!(matches!(error, AbilityError::ModifierIdRange(0)));
    }
}
