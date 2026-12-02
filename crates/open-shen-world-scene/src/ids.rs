use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU32, Ordering};

use bevy_ecs::lifecycle::HookContext;
use bevy_ecs::world::DeferredWorld;
use open_shen_ecs::prelude::*;
use open_shen_types::{EntityCategory, EntityId};
use tracing::{error, warn};

use crate::error::SceneError;
use crate::scene::SceneRoot;

/// On every scene entity: that scene's counter (official `Scene::next_entity_index_`).
#[derive(Component, Clone, Debug)]
pub struct EntityIdAlloc {
    next: u32,
    max_index: u32,
    reserved: HashSet<u32>,
}

impl EntityIdAlloc {
    /// `max_index` is `open_shen_proto::ENTITY_MAX_INDEX` outside tests.
    pub fn new(max_index: u32) -> Self {
        Self {
            next: 1,
            max_index,
            reserved: HashSet::new(),
        }
    }

    /// Next index free in `scene` in every category, held until spawned as `SpawnId::Reserved`.
    pub fn allocate(
        &mut self,
        category: EntityCategory,
        scene: Entity,
        index: &EntityIndex,
    ) -> Result<EntityId, SceneError> {
        let id = self.allocate_unless(category, scene, |taken| index.holds_index(scene, taken))?;
        self.reserved.insert(id.index());
        Ok(id)
    }

    pub(crate) fn release(&mut self, index: u32) {
        self.reserved.remove(&index);
    }

    #[cfg(test)]
    pub(crate) fn reserved_len(&self) -> usize {
        self.reserved.len()
    }

    pub(crate) fn allocate_unless(
        &mut self,
        category: EntityCategory,
        scene: Entity,
        taken: impl Fn(u32) -> bool,
    ) -> Result<EntityId, SceneError> {
        for _ in 0..self.max_index {
            let index = self.next;
            if index >= self.max_index {
                warn!(
                    "entity id counter of scene {scene} rewound past {}",
                    self.max_index
                );
                self.next = 1;
            } else {
                self.next = index + 1;
            }
            if !taken(index) && !self.reserved.contains(&index) {
                return Ok(EntityId::new(category, index)
                    .expect("indexes stay in 1..=max_index, below the neutral layout's limit"));
            }
        }
        Err(SceneError::IdsExhausted)
    }
}

/// Scene membership and runtime id together; immutable, replaced on every scene change.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
#[component(immutable, on_insert = index_entity, on_discard = unindex_entity)]
pub struct InScene {
    pub scene: Entity,
    pub id: EntityId,
}

/// Keyed by scene and id: the scenes of one world count independently.
#[derive(Resource, Default, Debug)]
pub struct EntityIndex(HashMap<(Entity, EntityId), Entity>);

impl EntityIndex {
    pub fn get(&self, scene: Entity, id: EntityId) -> Option<Entity> {
        self.0.get(&(scene, id)).copied()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// `index` is in use in `scene` under any category, with or without `CLIENT_ID_BIT`.
    pub(crate) fn holds_index(&self, scene: Entity, index: u32) -> bool {
        (1..=u8::MAX)
            .map_while(EntityCategory::from_code)
            .filter_map(|category| EntityId::new(category, index).ok())
            .flat_map(|id| [id, EntityId::from_raw(id.raw() | CLIENT_ID_BIT)])
            .any(|id| self.0.contains_key(&(scene, id)))
    }
}

/// The 7.2 client sets it over the category of ids it allocates, as 3.4 set bits 29 and up.
pub(crate) const CLIENT_ID_BIT: u32 = 1 << 31;

/// `id` without `CLIENT_ID_BIT`, so its category reads.
pub(crate) const fn unmarked(id: EntityId) -> EntityId {
    EntityId::from_raw(id.raw() & !CLIENT_ID_BIT)
}

/// The 7.2 client's hard-coded `SceneEntity` id; 3.4's `0x13800001` reads as a monster at shift 27.
pub const SCENE_ENTITY_ID: EntityId = EntityId::from_raw(0x9810_0001);

/// The entity for a client-sent id (already decoded by the gate), only if it is in `scene`.
pub fn entity_by_id(world: &World, scene: Entity, id: EntityId) -> Option<Entity> {
    if id == SCENE_ENTITY_ID {
        return world.get::<SceneRoot>(scene).map(|_| scene);
    }
    world.resource::<EntityIndex>().get(scene, id)
}

/// Entities out of a query, put in one order whatever the archetype layout; unplaced ones last.
pub fn sort_by_entity_id(world: &World, entities: &mut [Entity]) {
    entities.sort_unstable_by_key(|&entity| entity_id_order(world, entity));
}

/// [`sort_by_entity_id`]'s key, for lists that carry more than the entity.
pub fn entity_id_order(world: &World, entity: Entity) -> (bool, Option<u32>, Entity) {
    let id = world
        .get::<InScene>(entity)
        .map(|in_scene| in_scene.id.raw());

    (id.is_none(), id, entity)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AreaId(pub u32);

/// A weather row's `areaID`, not its `weatherAreaId`: official looks weather up by `areaID`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WeatherAreaId(pub u32);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SceneTagId(pub u32);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LevelTagId(pub u32);

fn index_entity(mut world: DeferredWorld, context: HookContext) {
    let Some(in_scene) = world.get::<InScene>(context.entity).copied() else {
        return;
    };
    let Some(mut index) = world.get_resource_mut::<EntityIndex>() else {
        return;
    };
    match index.0.entry((in_scene.scene, in_scene.id)) {
        Entry::Vacant(slot) => {
            slot.insert(context.entity);
        }
        Entry::Occupied(slot) if *slot.get() != context.entity => {
            static DUPLICATES: AtomicU32 = AtomicU32::new(0);
            let count = DUPLICATES.fetch_add(1, Ordering::Relaxed) + 1;
            if count == 1 || count.is_power_of_two() {
                error!(
                    "entity id {:?} is already on {}, not indexing {} ({count} so far)",
                    in_scene.id,
                    slot.get(),
                    context.entity
                );
            }
        }
        Entry::Occupied(_) => {}
    }
}

fn unindex_entity(mut world: DeferredWorld, context: HookContext) {
    let Some(in_scene) = world.get::<InScene>(context.entity).copied() else {
        return;
    };
    let Some(mut index) = world.get_resource_mut::<EntityIndex>() else {
        return;
    };
    let key = (in_scene.scene, in_scene.id);
    if index.0.get(&key) == Some(&context.entity) {
        index.0.remove(&key);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::{SceneId, Uid};

    use super::*;
    use crate::kind::SceneKind;

    fn world() -> World {
        let mut world = World::new();
        world.init_resource::<EntityIndex>();
        world
    }

    fn id(category: EntityCategory, index: u32) -> EntityId {
        EntityId::new(category, index).unwrap()
    }

    #[test]
    fn entities_sort_by_entity_id_with_the_unplaced_last() {
        let mut world = world();
        let scene = world.spawn_empty().id();
        let unplaced = world.spawn_empty().id();
        let high = world
            .spawn(InScene {
                scene,
                id: id(EntityCategory::Monster, 9),
            })
            .id();
        let low = world
            .spawn(InScene {
                scene,
                id: id(EntityCategory::Monster, 2),
            })
            .id();

        let mut entities = vec![unplaced, high, low];
        sort_by_entity_id(&world, &mut entities);
        assert_eq!(entities, [low, high, unplaced]);
    }

    #[test]
    fn allocated_ids_carry_their_category() {
        let mut world = world();
        let scene = world.spawn_empty().id();
        let mut alloc = EntityIdAlloc::new(100);
        let index = world.resource::<EntityIndex>();

        let avatar = alloc
            .allocate(EntityCategory::Avatar, scene, index)
            .unwrap();
        let monster = alloc
            .allocate(EntityCategory::Monster, scene, index)
            .unwrap();
        assert_eq!(avatar, id(EntityCategory::Avatar, 1));
        assert_eq!(monster, id(EntityCategory::Monster, 2));
        assert_eq!(monster.category(), Some(EntityCategory::Monster));
    }

    #[test]
    fn the_counter_wraps_to_one_after_the_max_index() {
        let mut world = world();
        let scene = world.spawn_empty().id();
        let mut alloc = EntityIdAlloc::new(3);
        let index = world.resource::<EntityIndex>();
        let indexes: Vec<u32> = (0..5)
            .map(|_| {
                let id = alloc
                    .allocate(EntityCategory::Gadget, scene, index)
                    .unwrap();
                alloc.release(id.index());
                id.index()
            })
            .collect();
        assert_eq!(indexes, [1, 2, 3, 1, 2]);
    }

    #[test]
    fn two_scenes_count_their_ids_independently() {
        let mut world = world();
        let (first, second) = (world.spawn_empty().id(), world.spawn_empty().id());
        let (mut first_alloc, mut second_alloc) = (EntityIdAlloc::new(9), EntityIdAlloc::new(9));
        let index = world.resource::<EntityIndex>();
        first_alloc
            .allocate(EntityCategory::Gadget, first, index)
            .unwrap();
        let in_second = second_alloc
            .allocate(EntityCategory::Gadget, second, index)
            .unwrap();
        assert_eq!(in_second.index(), 1);
    }

    #[test]
    fn a_wrapped_counter_skips_indexes_still_in_use() {
        let mut world = world();
        let scene = world.spawn_empty().id();
        world.spawn(InScene {
            scene,
            id: id(EntityCategory::Monster, 1),
        });
        world.spawn(InScene {
            scene,
            id: id(EntityCategory::Gadget, 2),
        });
        let mut alloc = EntityIdAlloc::new(3);
        alloc.next = 3;
        let index = world.resource::<EntityIndex>();

        let third = alloc.allocate(EntityCategory::Npc, scene, index).unwrap();
        alloc.release(third.index());
        let wrapped = alloc.allocate(EntityCategory::Npc, scene, index).unwrap();
        assert_eq!((third.index(), wrapped.index()), (3, 3));
        let mut full = EntityIdAlloc::new(2);
        assert!(matches!(
            full.allocate(EntityCategory::Npc, scene, index),
            Err(SceneError::IdsExhausted)
        ));
    }

    #[test]
    fn a_reserved_index_is_skipped_until_released() {
        let mut world = world();
        let scene = world.spawn_empty().id();
        let mut alloc = EntityIdAlloc::new(2);
        let index = world.resource::<EntityIndex>();

        let reserved = alloc
            .allocate(EntityCategory::Weapon, scene, index)
            .unwrap();
        alloc
            .allocate(EntityCategory::Weapon, scene, index)
            .unwrap();
        assert!(matches!(
            alloc.allocate(EntityCategory::Weapon, scene, index),
            Err(SceneError::IdsExhausted)
        ));
        alloc.release(reserved.index());
        let again = alloc
            .allocate(EntityCategory::Weapon, scene, index)
            .unwrap();
        assert_eq!(again, reserved);
    }

    #[test]
    fn replacing_in_scene_moves_the_index_entry() {
        let mut world = world();
        let (old_scene, new_scene) = (world.spawn_empty().id(), world.spawn_empty().id());
        let old_id = id(EntityCategory::Avatar, 4);
        let new_id = id(EntityCategory::Avatar, 9);
        let avatar = world
            .spawn(InScene {
                scene: old_scene,
                id: old_id,
            })
            .id();

        world.entity_mut(avatar).insert(InScene {
            scene: new_scene,
            id: new_id,
        });
        let index = world.resource::<EntityIndex>();
        assert_eq!(index.get(old_scene, old_id), None);
        assert_eq!(index.get(new_scene, new_id), Some(avatar));
        assert_eq!(index.len(), 1);

        world.entity_mut(avatar).remove::<InScene>();
        assert!(world.resource::<EntityIndex>().is_empty());
    }

    #[test]
    fn the_scene_entity_id_finds_the_scene_itself() {
        let mut world = world();
        let root = SceneRoot {
            id: SceneId(3),
            kind: SceneKind::BigWorld,
            owner: Uid(1),
        };
        let scene = world.spawn(root).id();
        let not_a_scene = world.spawn_empty().id();

        assert_eq!(entity_by_id(&world, scene, SCENE_ENTITY_ID), Some(scene));
        assert_eq!(entity_by_id(&world, not_a_scene, SCENE_ENTITY_ID), None);
    }

    #[test]
    fn no_allocated_id_can_be_the_scene_entity_id() {
        assert_eq!(SCENE_ENTITY_ID.category(), None);
    }

    #[test]
    fn the_scene_entity_id_is_the_one_the_7_2_client_names_in_its_invokes() {
        assert_eq!(SCENE_ENTITY_ID.raw(), 0x9810_0001);
    }

    #[test]
    fn entity_by_id_ignores_entities_of_another_scene() {
        let mut world = world();
        let (here, there) = (world.spawn_empty().id(), world.spawn_empty().id());
        let monster = id(EntityCategory::Monster, 5);
        let entity = world
            .spawn(InScene {
                scene: there,
                id: monster,
            })
            .id();
        assert_eq!(entity_by_id(&world, here, monster), None);
        assert_eq!(entity_by_id(&world, there, monster), Some(entity));
    }
}
