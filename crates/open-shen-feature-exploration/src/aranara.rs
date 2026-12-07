//! Per-player aranara collection states.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    AddAranaraCollectionNotify, AranaraCollectionDataNotify, AranaraCollectionState,
    AranaraCollectionSuite,
};

use crate::events::AranaraStateChanged;
use crate::send_to;

pub const STATE_COLLECTABLE: u32 = 1;
pub const STATE_COLLECTED: u32 = 2;
/// `ARANARA_COLLECTION_STATE_FINISHED`, the last valid state.
const STATE_LAST: u32 = 3;

/// Collection type, then id, then state.
///
/// A state of 0 is never kept.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct AranaraCollections(pub BTreeMap<u32, BTreeMap<u32, u32>>);

/// Sets one collection's state for the quest exec.
///
/// Returns false for an invalid type, id or state.
pub fn set_state(
    world: &mut World,
    player: Entity,
    collection_type: u32,
    id: u32,
    state: u32,
) -> bool {
    if state > STATE_LAST || !is_valid(world, collection_type, id) {
        return false;
    }
    let from = self::state(world, player, collection_type, id);
    change(world, player, collection_type, id, from, state);

    true
}

/// An id the player never touched reads as 0.
pub fn state(world: &World, player: Entity, collection_type: u32, id: u32) -> u32 {
    world
        .get::<AranaraCollections>(player)
        .and_then(|record| record.0.get(&collection_type)?.get(&id).copied())
        .unwrap_or(0)
}

/// `ScriptLib.GetAranaraCollectableCountByTypeAndState`, on the scene owner.
pub fn count(world: &World, player: Entity, collection_type: u32, state: u32) -> u32 {
    let ids = ids_of(world, collection_type).into_iter();
    let matching = ids.filter(|&id| self::state(world, player, collection_type, id) == state);

    matching.count() as u32
}

/// `ScriptLib.RecieveAllAranaraCollectionByType`: every collectable one becomes collected.
pub fn receive_all(world: &mut World, player: Entity, collection_type: u32) -> u32 {
    let mut moved = 0;
    for id in ids_of(world, collection_type) {
        if state(world, player, collection_type, id) == STATE_COLLECTABLE {
            change(
                world,
                player,
                collection_type,
                id,
                STATE_COLLECTABLE,
                STATE_COLLECTED,
            );
            moved += 1;
        }
    }

    moved
}

/// Sends every collection's state to the client.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let record = world
        .get::<AranaraCollections>(player)
        .cloned()
        .unwrap_or_default();
    let suites = record.0.into_iter().map(|(collection_type, states)| {
        let states = states.into_iter().map(|(id, state)| (id, to_client(state)));
        AranaraCollectionSuite {
            collection_id_state_map: states.collect(),
            collection_type,
            ..AranaraCollectionSuite::default()
        }
    });
    let notify = AranaraCollectionDataNotify {
        collection_suite_list: suites.collect(),
        ..AranaraCollectionDataNotify::default()
    };
    send_to(world, player, notify);
}

/// Whether the collection row exists and is of that type.
pub fn is_valid(world: &World, collection_type: u32, id: u32) -> bool {
    let data = &world.resource::<GameData>().0;
    let row = data.exploration().aranara_collections.get(id);

    row.is_some_and(|row| row.kind.code() == Some(collection_type))
}

fn ids_of(world: &World, collection_type: u32) -> Vec<u32> {
    let rows = world
        .resource::<GameData>()
        .0
        .exploration()
        .aranara_collections
        .iter();
    let ids = rows
        .filter(|row| row.kind.code() == Some(collection_type))
        .map(|row| row.id);

    ids.collect()
}

/// Writes the new state, then emits the change event and the client notify.
fn change(world: &mut World, player: Entity, collection_type: u32, id: u32, from: u32, to: u32) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    if from == to {
        return;
    }

    let mut entity = world.entity_mut(player);
    let mut record = entity.entry::<AranaraCollections>().or_default().into_mut();
    let states = record.0.entry(collection_type).or_default();
    if to == 0 {
        states.remove(&id);
        if states.is_empty() {
            record.0.remove(&collection_type);
        }
    } else {
        states.insert(id, to);
    }

    let changed = AranaraStateChanged { uid, collection_type, id, state: to };
    emit(world, changed);
    let notify = AddAranaraCollectionNotify {
        from_state: to_client(from),
        collection_type,
        collection_id: id,
        target_state: to_client(to),
        ..AddAranaraCollectionNotify::default()
    };

    send_to(world, player, notify);
}

fn to_client(state: u32) -> AranaraCollectionState {
    AranaraCollectionState(state as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    const CATALOG: u32 = 1;

    fn set(harness: &mut Harness, id: u32, state: u32) -> bool {
        let player = harness.player;
        let done = set_state(&mut harness.world, player, CATALOG, id, state);
        harness.settle();

        done
    }

    #[test]
    fn set_state_emits_aranara_state_changed() {
        let mut harness = Harness::new();

        assert!(set(&mut harness, ARANARA_1, STATE_COLLECTABLE));

        let changed = AranaraStateChanged {
            uid: UID,
            collection_type: CATALOG,
            id: ARANARA_1,
            state: STATE_COLLECTABLE,
        };
        assert_eq!(harness.events_of::<AranaraStateChanged>(), [changed]);
        let notify = AddAranaraCollectionNotify {
            from_state: AranaraCollectionState::NONE,
            collection_type: CATALOG,
            collection_id: ARANARA_1,
            target_state: AranaraCollectionState::COLLECTABLE,
            ..AddAranaraCollectionNotify::default()
        };
        assert_eq!(harness.sent_of::<AddAranaraCollectionNotify>(), [notify]);
    }

    #[test]
    fn setting_the_same_state_again_sends_nothing() {
        let mut harness = Harness::new();
        set(&mut harness, ARANARA_1, STATE_COLLECTABLE);
        harness.sent();

        assert!(set(&mut harness, ARANARA_1, STATE_COLLECTABLE));
        assert!(set(&mut harness, ARANARA_2, 0));

        assert_eq!(harness.events_of::<AranaraStateChanged>().len(), 1);
        assert!(harness.sent_of::<AddAranaraCollectionNotify>().is_empty());
    }

    #[test]
    fn a_wrong_type_id_or_state_is_refused() {
        let mut harness = Harness::new();

        assert!(!set(&mut harness, ARANARA_UNTYPED, STATE_COLLECTABLE));
        assert!(!set(&mut harness, 99, STATE_COLLECTABLE));
        assert!(!set(&mut harness, ARANARA_1, STATE_LAST + 1));

        assert!(harness.events_of::<AranaraStateChanged>().is_empty());
    }

    #[test]
    fn going_back_to_state_0_drops_the_record() {
        let mut harness = Harness::new();
        set(&mut harness, ARANARA_1, STATE_COLLECTABLE);

        set(&mut harness, ARANARA_1, 0);

        let record = harness.world.get::<AranaraCollections>(harness.player);
        assert_eq!(record, Some(&AranaraCollections::default()));
        assert_eq!(state(&harness.world, harness.player, CATALOG, ARANARA_1), 0);
    }

    #[test]
    fn the_count_reads_untouched_ids_as_state_0() {
        let mut harness = Harness::new();
        let player = harness.player;
        assert_eq!(count(&harness.world, player, CATALOG, 0), 2);

        set(&mut harness, ARANARA_1, STATE_COLLECTABLE);

        assert_eq!(count(&harness.world, player, CATALOG, 0), 1);
        assert_eq!(count(&harness.world, player, CATALOG, STATE_COLLECTABLE), 1);
    }

    #[test]
    fn receiving_all_moves_only_collectable_ones() {
        let mut harness = Harness::new();
        set(&mut harness, ARANARA_1, STATE_COLLECTABLE);
        let player = harness.player;

        let moved = receive_all(&mut harness.world, player, CATALOG);
        harness.settle();

        assert_eq!(moved, 1);
        assert_eq!(
            state(&harness.world, player, CATALOG, ARANARA_1),
            STATE_COLLECTED
        );
        assert_eq!(state(&harness.world, player, CATALOG, ARANARA_2), 0);
    }

    #[test]
    fn the_data_notify_lists_each_type_with_its_states() {
        let mut harness = Harness::new();
        set(&mut harness, ARANARA_1, STATE_COLLECTED);
        harness.sent();
        let player = harness.player;

        notify_all(&mut harness.world, player);

        let suite = AranaraCollectionSuite {
            collection_id_state_map: BTreeMap::from([(
                ARANARA_1,
                AranaraCollectionState::COLLECTED,
            )]),
            collection_type: CATALOG,
            ..AranaraCollectionSuite::default()
        };
        let notify = AranaraCollectionDataNotify {
            collection_suite_list: vec![suite],
            ..AranaraCollectionDataNotify::default()
        };
        assert_eq!(harness.sent_of::<AranaraCollectionDataNotify>(), [notify]);
    }
}
