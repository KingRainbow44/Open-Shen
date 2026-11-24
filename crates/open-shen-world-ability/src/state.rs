use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_resources::{AbilityKey, AbilityState};
use open_shen_types::{AbilityHash, EntityId, Uid};
use open_shen_world_combat::{HpGuards, Pile, PileSlot, original_player};
use open_shen_world_scene::ids::{InScene, entity_by_id};

use crate::modifier::ModifierKey;

/// How many applied modifiers hold each state; a state is on while its count is above 0.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct AbilityStates(BTreeMap<AbilityState, u32>);

impl AbilityStates {
    pub fn has(&self, state: AbilityState) -> bool {
        self.0.contains_key(&state)
    }
}

/// The enabled talents' `UnlockTalentParam` entries, by ability name and `talentParam`.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct TalentParams(pub(crate) BTreeSet<(AbilityHash, AbilityKey)>);

impl TalentParams {
    /// Official `ByUnlockTalentParam`, asked of the caster's top owner avatar.
    pub fn has(&self, ability: AbilityHash, param: AbilityKey) -> bool {
        self.0.contains(&(ability, param))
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

/// Official `state_first_source_entity_id_map_` and `state_start_player_time_ms_map_`.
#[derive(Component, Clone, Debug, Default)]
pub(crate) struct StateSources(BTreeMap<AbilityState, StateSource>);

#[derive(Clone, Copy, Debug)]
struct StateSource {
    first: EntityId,
    /// The source's player and its player clock, on a holder `StateTimerHooks` times.
    start: Option<(Uid, u64)>,
}

/// Which holders official times a state on; the game installs its non-animal monster test.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct StateTimerHooks {
    pub timed: Option<fn(&World, Entity) -> bool>,
}

/// Official `triggerAbilityStatePassTime`'s input, for the player who started a timed state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AbilityStatePassed {
    pub uid: Uid,
    pub state: AbilityState,
    pub pass_time_ms: u64,
}

impl Event for AbilityStatePassed {}

/// Official `findAbilityStateFirstSource`: who first gave `holder` the state, in its scene.
pub fn first_source(world: &World, holder: Entity, state: AbilityState) -> Option<Entity> {
    let first = world.get::<StateSources>(holder)?.0.get(&state)?.first;
    let scene = world.get::<InScene>(holder)?.scene;
    entity_by_id(world, scene, first)
}

/// `apply_entity_id` 0 is the holder, as official's `real_apply_entity_id`.
pub(crate) fn push_state(
    world: &mut World,
    entity: Entity,
    state: AbilityState,
    apply_entity_id: u32,
) {
    let mut holder = world.entity_mut(entity);
    let mut states = holder.entry::<AbilityStates>().or_default().into_mut();
    let count = states.0.entry(state).or_default();
    *count += 1;
    if *count == 1 {
        set_guard(world, entity, state, true);
        record_source(world, entity, state, apply_entity_id);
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
    report_pass_time(world, entity, state);
    emit(
        world,
        AbilityStateChanged {
            entity,
            state,
            change: StateChange::Removed,
        },
    );
}

fn record_source(world: &mut World, holder: Entity, state: AbilityState, apply_entity_id: u32) {
    let Some(in_scene) = world.get::<InScene>(holder).copied() else {
        return;
    };
    let first = match apply_entity_id {
        0 => in_scene.id,
        raw => EntityId::from_raw(raw),
    };
    let timed = world
        .get_resource::<StateTimerHooks>()
        .and_then(|hooks| hooks.timed)
        .is_some_and(|timed| timed(world, holder));
    let start = entity_by_id(world, in_scene.scene, first)
        .filter(|_| timed)
        .and_then(|source| original_player(world, source))
        .and_then(|uid| Some((uid, player_ms(world, uid)?)));

    let mut entity = world.entity_mut(holder);
    let mut sources = entity.entry::<StateSources>().or_default().into_mut();
    sources.0.insert(state, StateSource { first, start });
}

/// Official `removeAbilityState` at 0: a start at or past now passes 0 ms.
fn report_pass_time(world: &mut World, holder: Entity, state: AbilityState) {
    let source = world
        .get_mut::<StateSources>(holder)
        .and_then(|mut sources| sources.0.remove(&state));
    let Some((uid, start_ms)) = source.and_then(|source| source.start) else {
        return;
    };
    let Some(now_ms) = player_ms(world, uid) else {
        return;
    };

    let passed = AbilityStatePassed {
        uid,
        state,
        pass_time_ms: now_ms.saturating_sub(start_ms),
    };
    emit(world, passed);
}

/// Official `getPlayerTimeMs`; `None` once the player is gone, as official's expired `weak_ptr`.
fn player_ms(world: &World, uid: Uid) -> Option<u64> {
    let player = world.resource::<PlayerIndex>().get(uid)?;
    Some(world.get::<PausableClock>(player)?.now_ms())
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

/// Official `Actor_HpThresholdRatio` pile: 0 at index 0, each modifier at the lowest free index.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub(crate) struct HpThresholdRatios {
    by_index: BTreeMap<u32, f32>,
    index_of: BTreeMap<ModifierKey, u32>,
}

impl HpThresholdRatios {
    /// Official `PileValue::updateValue` with stack method `Top`.
    fn top(&self) -> f32 {
        self.by_index.values().next_back().copied().unwrap_or(0.0)
    }
}

pub(crate) fn add_threshold(world: &mut World, entity: Entity, key: ModifierKey, ratio: f32) {
    let mut holder = world.entity_mut(entity);
    let mut pile = holder.entry::<HpThresholdRatios>().or_default().into_mut();
    let index = (1..)
        .find(|index| !pile.by_index.contains_key(index))
        .expect("a pile holds fewer than u32::MAX modifiers");
    pile.by_index.insert(index, ratio);
    pile.index_of.insert(key, index);
    let top = pile.top();

    holder
        .entry::<HpGuards>()
        .or_default()
        .into_mut()
        .hp_threshold_ratio = top;
}

pub(crate) fn remove_threshold(world: &mut World, entity: Entity, key: ModifierKey) {
    let Some(mut pile) = world.get_mut::<HpThresholdRatios>(entity) else {
        return;
    };
    let Some(index) = pile.index_of.remove(&key) else {
        return;
    };
    pile.by_index.remove(&index);
    let top = pile.top();

    if let Some(mut guards) = world.get_mut::<HpGuards>(entity) {
        guards.hp_threshold_ratio = top;
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::Vec3;

    use super::*;
    use crate::ids::InstancedAbilityId;
    use crate::modifier::{AppliedModifier, ModifierScope, apply_modifier, remove_modifier};
    use crate::testing::{Harness, OWNER, modifier};

    struct Shocked {
        harness: Harness,
        player: Entity,
        avatar: Entity,
        monster: Entity,
    }

    impl Shocked {
        fn new() -> Self {
            let mut harness = Harness::new();
            let scene = harness.big_world();
            let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
            let monster = harness.monster(scene, OWNER);
            let player = harness.player(OWNER);
            Self {
                harness,
                player,
                avatar,
                monster,
            }
        }

        fn apply(&mut self, id: u32, state: AbilityState, applier: u32) {
            let applied = AppliedModifier {
                state: Some(state),
                apply_entity_id: applier,
                ..modifier(self.monster, InstancedAbilityId(1), id)
            };
            apply_modifier(&mut self.harness.world, self.monster, applied).unwrap();
        }

        fn remove(&mut self, id: u32) {
            let key = (ModifierScope::Ability, crate::ids::InstancedModifierId(id));
            remove_modifier(&mut self.harness.world, self.monster, key).unwrap();
            self.harness.settle();
        }

        fn applier(&self) -> u32 {
            self.harness.entity_id(self.avatar)
        }

        fn player_clock(&mut self, ms: u64) {
            let now = self.harness.world.resource::<WallClock>().now();
            let clock = PausableClock::new(ms, now);
            self.harness.world.entity_mut(self.player).insert(clock);
        }

        fn time_every_holder(&mut self) {
            let hooks = StateTimerHooks {
                timed: Some(|_, _| true),
            };
            self.harness.world.insert_resource(hooks);
        }

        fn first(&self, state: AbilityState) -> Option<Entity> {
            first_source(&self.harness.world, self.monster, state)
        }
    }

    #[test]
    fn the_first_applier_stays_the_states_source_until_the_state_goes() {
        let mut shocked = Shocked::new();
        let (avatar, monster) = (shocked.avatar, shocked.monster);
        let applier = shocked.applier();

        shocked.apply(1, AbilityState::ElementShock, applier);
        shocked.apply(2, AbilityState::ElementShock, 0);
        assert_eq!(shocked.first(AbilityState::ElementShock), Some(avatar));
        shocked.remove(1);
        shocked.remove(2);
        assert_eq!(shocked.first(AbilityState::ElementShock), None);

        shocked.apply(3, AbilityState::ElementShock, 0);
        assert_eq!(shocked.first(AbilityState::ElementShock), Some(monster));
    }

    #[test]
    fn a_timed_state_tells_its_sources_player_how_long_it_held() {
        let mut shocked = Shocked::new();
        shocked.time_every_holder();
        shocked.player_clock(1_000);
        let applier = shocked.applier();

        shocked.apply(1, AbilityState::ElementFrozen, applier);
        shocked.player_clock(5_000);
        shocked.remove(1);

        let passed = AbilityStatePassed {
            uid: OWNER,
            state: AbilityState::ElementFrozen,
            pass_time_ms: 4_000,
        };
        assert_eq!(shocked.harness.events::<AbilityStatePassed>(), [passed]);
    }

    #[test]
    fn an_untimed_holder_or_a_holder_of_its_own_state_tells_nobody() {
        let mut shocked = Shocked::new();
        shocked.player_clock(1_000);
        let applier = shocked.applier();

        shocked.apply(1, AbilityState::ElementFrozen, applier);
        shocked.remove(1);
        shocked.time_every_holder();
        shocked.apply(2, AbilityState::ElementFrozen, 0);
        shocked.remove(2);

        assert!(shocked.harness.events::<AbilityStatePassed>().is_empty());
    }
}
