use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};

use open_shen_ecs::prelude::*;
use tracing::{error, warn};

/// Facts open states, level locks and shop goods depend on; crates above player-core register them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CondKind {
    PlayerLevel,
    QuestFinished,
    MainQuestFinished,
    OfferingLevel,
    CityReputationLevel,
    GcgLevel,
    TribalReputationFinishNum,
    BeyondLevel,
    /// The treasure hunt V4 activity's region `params[0]` done.
    TreasureHuntV4RegionDone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CondKey {
    pub kind: CondKind,
    pub params: [u32; 2],
}

pub type CondFn = fn(&World, Entity, [u32; 2]) -> bool;

#[derive(Resource, Default)]
pub struct CondTable(BTreeMap<CondKind, CondFn>);

/// Called from a plugin's `init_world`; a second evaluator for one kind is an `error!` and ignored.
pub fn register_cond(world: &mut World, kind: CondKind, eval: CondFn) {
    let mut table = world.get_resource_or_init::<CondTable>();
    if table.0.contains_key(&kind) {
        error!("a second evaluator for cond {kind:?} was ignored");
        return;
    }
    table.0.insert(kind, eval);
}

/// Unregistered kinds are false, logged once per kind.
pub fn eval(world: &World, player: Entity, cond: CondKey) -> bool {
    let registered = world
        .get_resource::<CondTable>()
        .and_then(|table| table.0.get(&cond.kind).copied());
    let Some(evaluate) = registered else {
        static WARNED: AtomicU32 = AtomicU32::new(0);
        let bit = 1 << cond.kind as u32;
        if WARNED.fetch_or(bit, Ordering::Relaxed) & bit == 0 {
            warn!(
                "no evaluator registered for cond {:?}; it reads false",
                cond.kind
            );
        }
        return false;
    };
    evaluate(world, player, cond.params)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn always(_: &World, _: Entity, _: [u32; 2]) -> bool {
        true
    }

    fn never(_: &World, _: Entity, _: [u32; 2]) -> bool {
        false
    }

    fn key(kind: CondKind) -> CondKey {
        CondKey {
            kind,
            params: [1, 0],
        }
    }

    #[test]
    fn an_unregistered_cond_kind_is_false() {
        let mut world = World::new();
        let player = world.spawn_empty().id();
        assert!(!eval(&world, player, key(CondKind::GcgLevel)));
        world.init_resource::<CondTable>();
        assert!(!eval(&world, player, key(CondKind::GcgLevel)));
    }

    #[test]
    fn a_second_evaluator_for_a_kind_is_ignored() {
        let mut world = World::new();
        let player = world.spawn_empty().id();
        register_cond(&mut world, CondKind::OfferingLevel, always);
        register_cond(&mut world, CondKind::OfferingLevel, never);
        assert!(eval(&world, player, key(CondKind::OfferingLevel)));
    }
}
