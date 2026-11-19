use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_resources::AbilityState;
use open_shen_world_combat::{HpGuards, Pile, PileSlot};

/// How many applied modifiers hold each state; a state is on while its count is above 0.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct AbilityStates(BTreeMap<AbilityState, u32>);

impl AbilityStates {
    pub fn has(&self, state: AbilityState) -> bool {
        self.0.contains_key(&state)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateChange {
    Added,
    Removed,
}

/// Emitted when a state's count leaves or returns to 0 (047 reads `ElementFrozen`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AbilityStateChanged {
    pub entity: Entity,
    pub state: AbilityState,
    pub change: StateChange,
}

impl Event for AbilityStateChanged {}

pub(crate) fn push_state(world: &mut World, entity: Entity, state: AbilityState) {
    let mut holder = world.entity_mut(entity);
    let mut states = holder.entry::<AbilityStates>().or_default().into_mut();
    let count = states.0.entry(state).or_default();
    *count += 1;
    if *count == 1 {
        set_guard(world, entity, state, true);
        emit(
            world,
            AbilityStateChanged {
                entity,
                state,
                change: StateChange::Added,
            },
        );
    }
}

pub(crate) fn pop_state(world: &mut World, entity: Entity, state: AbilityState) {
    let Some(mut states) = world.get_mut::<AbilityStates>(entity) else {
        return;
    };
    let Some(count) = states.0.get_mut(&state) else {
        return;
    };
    *count -= 1;
    if *count > 0 {
        return;
    }
    states.0.remove(&state);
    set_guard(world, entity, state, false);
    emit(
        world,
        AbilityStateChanged {
            entity,
            state,
            change: StateChange::Removed,
        },
    );
}

/// Official `addAbilityState` and `removeAbilityState`; official reads `Limbo` as the state.
fn set_guard(world: &mut World, entity: Entity, state: AbilityState, on: bool) {
    let (pile, slot): (fn(&mut HpGuards) -> &mut Pile, PileSlot) = match state {
        AbilityState::Invincible => (|guards| &mut guards.invincible, PileSlot::InvincibleState),
        AbilityState::LockHP => (|guards| &mut guards.lock_hp, PileSlot::Base),
        AbilityState::NoHeal => (|guards| &mut guards.lock_heal, PileSlot::Base),
        AbilityState::Limbo => (|guards| &mut guards.limbo, PileSlot::Base),
        _ => return,
    };
    let mut holder = world.entity_mut(entity);
    let mut guards = holder.entry::<HpGuards>().or_default().into_mut();
    pile(&mut guards).set(slot, on);
}
