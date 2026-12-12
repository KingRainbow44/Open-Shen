//! Which events some server plugin in this process listens to.

use std::any::TypeId;
use std::sync::Arc;

use crate::prelude::*;

/// The plugin event kinds, and the Rust events mapping to them, some plugin listens to.
///
/// Fixed once every plugin's service `init` ran, then cloned into each world.
#[derive(Resource, Clone, Debug, Default)]
pub struct PluginListeners {
    /// One bit per plugin event kind, by its index.
    kinds: u128,
    types: Arc<[TypeId]>,
}

impl PluginListeners {
    /// Panics on a kind index past 127, which the bitset can't hold.
    pub fn new(
        kinds: impl IntoIterator<Item = u8>,
        types: impl IntoIterator<Item = TypeId>,
    ) -> Self {
        let kinds = kinds.into_iter().fold(0, |bits, kind| {
            bits | bit(kind).expect("plugin event kinds fit the 128-bit bitset")
        });

        Self { kinds, types: types.into_iter().collect() }
    }

    pub fn listens(&self, kind: u8) -> bool {
        bit(kind).is_some_and(|bit| self.kinds & bit != 0)
    }

    pub fn hears<E: Event>(&self) -> bool {
        self.types.contains(&TypeId::of::<E>())
    }
}

/// Builds and queues `E` only when a plugin listens to it.
///
/// For events no Rust code subscribes to: without a listener nothing is built or counted.
pub fn emit_listened<E: Event>(world: &mut World, build: impl FnOnce() -> E) {
    if listened::<E>(world) {
        emit(world, build());
    }
}

/// Does a plugin listen to `E`, so building it is worth the cost?
pub fn listened<E: Event>(world: &World) -> bool {
    world
        .get_resource::<PluginListeners>()
        .is_some_and(PluginListeners::hears::<E>)
}

fn bit(kind: u8) -> Option<u128> {
    1u128.checked_shl(u32::from(kind))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    struct Heard;
    impl Event for Heard {}

    #[derive(Debug)]
    struct Unheard;
    impl Event for Unheard {}

    #[test]
    fn only_the_given_kinds_are_listened() {
        let listeners = PluginListeners::new([0, 52, 127], []);
        assert!(listeners.listens(0) && listeners.listens(52) && listeners.listens(127));
        assert!(!listeners.listens(1) && !listeners.listens(126));
    }

    #[test]
    fn a_kind_past_the_bitset_is_never_listened() {
        assert!(!PluginListeners::new(0..128, []).listens(128));
    }

    #[test]
    fn only_the_given_event_types_are_heard() {
        let listeners = PluginListeners::new([], [TypeId::of::<Heard>()]);
        assert!(listeners.hears::<Heard>());
        assert!(!listeners.hears::<Unheard>());
    }

    #[test]
    #[should_panic(expected = "bitset")]
    fn a_kind_index_past_127_is_refused() {
        PluginListeners::new([128], []);
    }
}
