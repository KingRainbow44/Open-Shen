use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::fmt::Display;
use std::hash::Hash;
use std::sync::atomic::{AtomicU32, Ordering};

use bevy_ecs::lifecycle::HookContext;
use bevy_ecs::world::DeferredWorld;
use open_shen_types::{Guid, Uid};
use tracing::error;

use crate::prelude::*;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[component(immutable, on_insert = index_player, on_discard = unindex_player)]
pub struct PlayerUid(pub Uid);

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[component(immutable, on_insert = index_guid, on_discard = unindex_guid)]
pub struct ObjectGuid(pub Guid);

#[derive(Resource, Default, Debug)]
pub struct PlayerIndex(HashMap<Uid, Entity>);

#[derive(Resource, Default, Debug)]
pub struct GuidIndex(HashMap<Guid, Entity>);

impl PlayerIndex {
    pub fn get(&self, uid: Uid) -> Option<Entity> {
        self.0.get(&uid).copied()
    }

    /// In uid order, since the map's own order changes from one process to the next.
    pub fn iter(&self) -> impl Iterator<Item = (Uid, Entity)> + '_ {
        let mut players: Vec<(Uid, Entity)> =
            self.0.iter().map(|(uid, entity)| (*uid, *entity)).collect();
        players.sort_unstable();

        players.into_iter()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl GuidIndex {
    pub fn get(&self, guid: Guid) -> Option<Entity> {
        self.0.get(&guid).copied()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum IdError {
    #[error("uid {0} already has an entity in this world")]
    DuplicateUid(Uid),
    #[error("guid {0} already has an entity in this world")]
    DuplicateGuid(Guid),
    #[error("owner {0} is not a player entity")]
    NotAPlayer(Entity),
}

pub fn spawn_player(world: &mut World, uid: Uid) -> Result<Entity, IdError> {
    if world
        .get_resource_or_init::<PlayerIndex>()
        .get(uid)
        .is_some()
    {
        return Err(IdError::DuplicateUid(uid));
    }

    Ok(world.spawn(PlayerUid(uid)).id())
}

/// Spawns `ChildOf(owner)`, so the object goes when its player is despawned.
pub fn spawn_object(world: &mut World, owner: Entity, guid: Guid) -> Result<Entity, IdError> {
    if world.get::<PlayerUid>(owner).is_none() {
        return Err(IdError::NotAPlayer(owner));
    }
    if world
        .get_resource_or_init::<GuidIndex>()
        .get(guid)
        .is_some()
    {
        return Err(IdError::DuplicateGuid(guid));
    }

    Ok(world.spawn((ObjectGuid(guid), ChildOf(owner))).id())
}

/// Walks `ChildOf` up to the nearest `PlayerUid`.
pub fn owner_of(world: &World, entity: Entity) -> Option<(Entity, Uid)> {
    let mut current = entity;
    loop {
        if let Some(player) = world.get::<PlayerUid>(current) {
            return Some((current, player.0));
        }
        current = world.get::<ChildOf>(current)?.parent();
    }
}

fn index_player(mut world: DeferredWorld, context: HookContext) {
    let uid = world
        .get::<PlayerUid>(context.entity)
        .map(|player| player.0);
    if let (Some(uid), Some(mut index)) = (uid, world.get_resource_mut::<PlayerIndex>()) {
        insert_first(&mut index.0, uid, context.entity);
    }
}

fn unindex_player(mut world: DeferredWorld, context: HookContext) {
    let uid = world
        .get::<PlayerUid>(context.entity)
        .map(|player| player.0);
    if let (Some(uid), Some(mut index)) = (uid, world.get_resource_mut::<PlayerIndex>()) {
        remove_if_owned(&mut index.0, uid, context.entity);
    }
}

fn index_guid(mut world: DeferredWorld, context: HookContext) {
    let guid = world
        .get::<ObjectGuid>(context.entity)
        .map(|object| object.0);
    if let (Some(guid), Some(mut index)) = (guid, world.get_resource_mut::<GuidIndex>()) {
        insert_first(&mut index.0, guid, context.entity);
    }
}

fn unindex_guid(mut world: DeferredWorld, context: HookContext) {
    let guid = world
        .get::<ObjectGuid>(context.entity)
        .map(|object| object.0);
    if let (Some(guid), Some(mut index)) = (guid, world.get_resource_mut::<GuidIndex>()) {
        remove_if_owned(&mut index.0, guid, context.entity);
    }
}

fn insert_first<K: Copy + Eq + Hash + Display>(
    index: &mut HashMap<K, Entity>,
    key: K,
    entity: Entity,
) {
    match index.entry(key) {
        Entry::Vacant(slot) => {
            slot.insert(entity);
        }
        Entry::Occupied(slot) if *slot.get() != entity => {
            static DUPLICATES: AtomicU32 = AtomicU32::new(0);
            let count = DUPLICATES.fetch_add(1, Ordering::Relaxed) + 1;
            if count == 1 || count.is_power_of_two() {
                error!(
                    "id {key} is already on {}, not indexing {entity} ({count} so far)",
                    slot.get()
                );
            }
        }
        Entry::Occupied(_) => {}
    }
}

fn remove_if_owned<K: Eq + Hash>(index: &mut HashMap<K, Entity>, key: K, entity: Entity) {
    if index.get(&key) == Some(&entity) {
        index.remove(&key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> World {
        let mut world = World::new();
        world.init_resource::<PlayerIndex>();
        world.init_resource::<GuidIndex>();

        world
    }

    #[test]
    fn player_index_tracks_spawn_and_despawn() {
        let mut world = world();
        let player = spawn_player(&mut world, Uid(10001)).unwrap();
        assert_eq!(
            world.resource::<PlayerIndex>().get(Uid(10001)),
            Some(player)
        );
        assert_eq!(world.resource::<PlayerIndex>().len(), 1);

        world.despawn(player);
        assert_eq!(world.resource::<PlayerIndex>().get(Uid(10001)), None);
        assert!(world.resource::<PlayerIndex>().is_empty());
    }

    #[test]
    fn player_index_iterates_in_uid_order() {
        let mut world = world();
        let uids = [9, 3, 12, 1, 7, 15, 4, 10];
        for uid in uids {
            spawn_player(&mut world, Uid(uid)).unwrap();
        }

        let listed: Vec<u32> = world
            .resource::<PlayerIndex>()
            .iter()
            .map(|(uid, _)| uid.0)
            .collect();
        assert_eq!(listed, [1, 3, 4, 7, 9, 10, 12, 15]);
    }

    #[test]
    fn spawning_a_second_player_with_the_same_uid_fails() {
        let mut world = world();
        let first = spawn_player(&mut world, Uid(7)).unwrap();
        assert!(matches!(
            spawn_player(&mut world, Uid(7)),
            Err(IdError::DuplicateUid(Uid(7)))
        ));
        assert_eq!(world.resource::<PlayerIndex>().get(Uid(7)), Some(first));
    }

    #[test]
    fn a_hand_inserted_duplicate_uid_keeps_the_first_mapping() {
        let mut world = world();
        let first = spawn_player(&mut world, Uid(7)).unwrap();
        let second = world.spawn(PlayerUid(Uid(7))).id();
        assert_eq!(world.resource::<PlayerIndex>().get(Uid(7)), Some(first));

        world.despawn(second);
        assert_eq!(world.resource::<PlayerIndex>().get(Uid(7)), Some(first));
    }

    #[test]
    fn despawning_a_player_removes_its_objects_from_the_guid_index() {
        let mut world = world();
        let player = spawn_player(&mut world, Uid(1)).unwrap();
        let guid = Guid::new(Uid(1), 5);
        let avatar = spawn_object(&mut world, player, guid).unwrap();
        assert_eq!(world.resource::<GuidIndex>().get(guid), Some(avatar));
        assert!(matches!(
            spawn_object(&mut world, player, guid),
            Err(IdError::DuplicateGuid(_))
        ));

        world.despawn(player);
        assert!(world.get_entity(avatar).is_err());
        assert_eq!(world.resource::<GuidIndex>().get(guid), None);
    }

    #[test]
    fn spawning_an_object_under_a_non_player_fails() {
        let mut world = world();
        let stranger = world.spawn_empty().id();
        assert!(matches!(
            spawn_object(&mut world, stranger, Guid(9)),
            Err(IdError::NotAPlayer(entity)) if entity == stranger
        ));
    }

    #[test]
    fn owner_of_walks_up_to_the_player() {
        let mut world = world();
        let player = spawn_player(&mut world, Uid(3)).unwrap();
        let avatar = spawn_object(&mut world, player, Guid::new(Uid(3), 1)).unwrap();
        let weapon_gadget = world.spawn(ChildOf(avatar)).id();
        let loose = world.spawn_empty().id();

        assert_eq!(owner_of(&world, weapon_gadget), Some((player, Uid(3))));
        assert_eq!(owner_of(&world, avatar), Some((player, Uid(3))));
        assert_eq!(owner_of(&world, player), Some((player, Uid(3))));
        assert_eq!(owner_of(&world, loose), None);
    }
}
