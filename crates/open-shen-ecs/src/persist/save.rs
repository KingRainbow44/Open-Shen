use std::any::TypeId;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};

use bevy_ecs::archetype::ArchetypeId;
use bevy_ecs::system::SystemChangeTick;
use open_shen_types::Guid;

use super::{
    LinkSlot, PartError, PersistEntry, PersistError, PersistRegistry, PersistScope,
    PreservedComponents, SaveEnvelope, StoredBlob,
};
use crate::prelude::*;

pub struct SaveCx<'w> {
    world: &'w World,
    root: Entity,
    objects: &'w [(Guid, Entity)],
    unresolved: &'w [(LinkSlot, Guid)],
    gone: &'w HashMap<Entity, Guid>,
}

impl<'w> SaveCx<'w> {
    pub fn world(&self) -> &'w World {
        self.world
    }

    pub fn root(&self) -> EntityRef<'w> {
        self.world.entity(self.root)
    }

    /// Every object of the root in ascending guid order, `Disabled` ones included.
    pub fn objects(&self) -> impl Iterator<Item = (Guid, EntityRef<'w>)> + '_ {
        self.objects
            .iter()
            .map(|(guid, entity)| (*guid, self.world.entity(*entity)))
    }

    /// Also the guid of a link that dangled again after the restart, so its save does not fail.
    pub fn guid_of(&self, entity: Entity) -> Result<Guid, PartError> {
        if let Some(guid) = self.gone.get(&entity) {
            return Ok(*guid);
        }
        let guid = self
            .world
            .get::<ObjectGuid>(entity)
            .ok_or(PartError::Unsaved(entity))?
            .0;
        match self.objects.binary_search_by_key(&guid, |(guid, _)| *guid) {
            Ok(index) if self.objects[index].1 == entity => Ok(guid),
            _ => Err(PartError::ForeignObject(guid)),
        }
    }

    /// By slot: guids this tag's `link` gave `None` while a part not loaded may own them.
    pub fn unresolved(&self) -> &'w [(LinkSlot, Guid)] {
        self.unresolved
    }
}

/// A `changed_on_entities` list: the entry's tag and the component asked about.
type OutsideKey = (&'static str, TypeId);
/// Each entity of a list with its archetype at the last snapshot, `None` if it was despawned.
type OutsideLists = HashMap<OutsideKey, Vec<(Entity, Option<ArchetypeId>)>>;

pub struct DirtyCx<'w> {
    save: SaveCx<'w>,
    last: Tick,
    now: Tick,
    membership_changed: bool,
    root_archetype: ArchetypeId,
    members: &'w [(Guid, ArchetypeId)],
    outside: &'w OutsideLists,
    tag: Cell<&'static str>,
    asked: RefCell<HashMap<OutsideKey, Vec<Entity>>>,
}

impl<'w> DirtyCx<'w> {
    fn new(
        world: &'w World,
        root: Entity,
        objects: &'w [(Guid, Entity)],
        cursor: &'w SaveCursor,
        now: Tick,
    ) -> Self {
        let membership_changed = !objects
            .iter()
            .map(|(guid, _)| *guid)
            .eq(cursor.members.iter().map(|(guid, _)| *guid));
        Self {
            save: SaveCx {
                world,
                root,
                objects,
                unresolved: &[],
                gone: &cursor.gone,
            },
            last: cursor.last,
            now,
            membership_changed,
            root_archetype: cursor.root_archetype,
            members: &cursor.members,
            outside: &cursor.outside,
            tag: Cell::new(""),
            asked: RefCell::default(),
        }
    }

    fn entry_changed(&self, entry: &PersistEntry) -> bool {
        self.tag.set(entry.tag);
        (entry.changed)(self)
    }

    pub fn save_cx(&self) -> &SaveCx<'w> {
        &self.save
    }

    pub fn last(&self) -> Tick {
        self.last
    }

    pub fn now(&self) -> Tick {
        self.now
    }

    /// An object joined or left the tree since the last snapshot.
    pub fn membership_changed(&self) -> bool {
        self.membership_changed
    }

    /// Added, changed, or held by `was` (its archetype at the last snapshot) and gone since.
    fn changed<C: Component>(&self, entity: EntityRef, was: ArchetypeId) -> bool {
        if let Some(ticks) = entity.get_change_ticks::<C>() {
            return ticks.is_changed(self.last, self.now);
        }
        let world = self.save.world;

        world.component_id::<C>().is_some_and(|id| {
            world
                .archetypes()
                .get(was)
                .is_some_and(|archetype| archetype.contains(id))
        })
    }
}

/// `C` on the root was added, changed or removed.
pub fn changed_on_root<C: Component>(cx: &DirtyCx) -> bool {
    cx.changed::<C>(cx.save.root(), cx.root_archetype)
}

/// `C` on any object was added, changed or removed, or an object joined or left.
pub fn changed_on_objects<C: Component>(cx: &DirtyCx) -> bool {
    if cx.membership_changed {
        return true;
    }

    let Some(component) = cx.save.world.component_id::<C>() else {
        return false;
    };

    cx.save
        .objects()
        .zip(cx.members)
        .any(|((_, object), (_, was))| {
            let archetype = object.archetype();
            let untouched = archetype.id() == *was && !archetype.contains(component);
            !untouched && cx.changed::<C>(object, *was)
        })
}

/// `C` on `entities` (outside the tree) changed, or the list did.
///
/// Whole list, never skipped.
pub fn changed_on_entities<C: Component>(cx: &DirtyCx, entities: &[Entity]) -> bool {
    let key = (cx.tag.get(), TypeId::of::<C>());
    cx.asked.borrow_mut().insert(key, entities.to_vec());
    let Some(was) = cx.outside.get(&key) else {
        return true;
    };

    if !was
        .iter()
        .map(|(entity, _)| *entity)
        .eq(entities.iter().copied())
    {
        return true;
    }

    was.iter().any(
        |(entity, archetype)| match cx.save.world.get_entity(*entity) {
            Ok(entity) => archetype.is_none_or(|archetype| cx.changed::<C>(entity, archetype)),
            Err(_) => archetype.is_some(),
        },
    )
}

/// Runtime only: scopes, last snapshot tick, blobs, and the root's and each object's archetype.
#[derive(Component)]
pub struct SaveCursor {
    pub(super) scopes: &'static [PersistScope],
    pub(super) last: Tick,
    pub(super) cache: BTreeMap<&'static str, StoredBlob>,
    /// Links that gave `None` while a part not loaded may own the object. Saves write them back.
    pub(super) unresolved: BTreeMap<&'static str, Vec<(LinkSlot, Guid)>>,
    /// Linked objects the restore despawned unclaimed after its restart, with their guids.
    pub(super) gone: HashMap<Entity, Guid>,
    /// Bevy never frees an archetype, so these still say which components were saved.
    pub(super) root_archetype: ArchetypeId,
    pub(super) members: Vec<(Guid, ArchetypeId)>,
    pub(super) outside: OutsideLists,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveNeed {
    Clean,
    Dirty,
}

#[derive(Debug)]
pub struct SaveOutcome {
    pub envelope: SaveEnvelope,
    pub encoded: u32,
    pub reused: u32,
}

/// A root without a cursor is `Dirty`, so the missing restore surfaces in `snapshot`.
pub fn needs_save(world: &World, registry: &PersistRegistry, root: Entity) -> SaveNeed {
    let Some(cursor) = world.get::<SaveCursor>(root) else {
        return SaveNeed::Dirty;
    };

    let objects = collect_objects(world, root);
    let dirty = DirtyCx::new(world, root, &objects, cursor, world.read_change_tick());
    let stale = registry
        .in_scopes(cursor.scopes)
        .any(|entry| !cursor.cache.contains_key(entry.tag) || dirty.entry_changed(entry));
    if stale {
        SaveNeed::Dirty
    } else {
        SaveNeed::Clean
    }
}

pub fn snapshot(
    world: &mut World,
    registry: &PersistRegistry,
    root: Entity,
) -> Result<SaveOutcome, PersistError> {
    let now = world.change_tick();
    let world_ref: &World = world;
    let cursor = world_ref
        .get::<SaveCursor>(root)
        .ok_or(PersistError::NoCursor(root))?;
    let objects = collect_objects(world_ref, root);
    let dirty = DirtyCx::new(world_ref, root, &objects, cursor, now);

    let (mut outcome, cache) = encode_parts(registry, cursor, &dirty)?;
    if let Some(preserved) = world_ref.get::<PreservedComponents>(root) {
        outcome.envelope.components.extend(preserved.0.clone());
    }

    let members = archetypes_of(world_ref, &objects);
    let root_archetype = world_ref.entity(root).archetype().id();
    let outside = record_outside(world_ref, &cursor.outside, dirty.asked.into_inner());

    let mut cursor = world
        .get_mut::<SaveCursor>(root)
        .expect("checked at the top of snapshot");
    cursor.cache = cache;
    cursor.root_archetype = root_archetype;
    cursor.members = members;
    cursor.outside = outside;
    cursor.last = now;

    // Changes after this point are stamped `now + 1` or later, so the next snapshot sees them.
    world.increment_change_tick();

    Ok(outcome)
}

/// Encodes each tag in scope, reusing the cached blob of an unchanged one.
fn encode_parts(
    registry: &PersistRegistry,
    cursor: &SaveCursor,
    dirty: &DirtyCx,
) -> Result<(SaveOutcome, BTreeMap<&'static str, StoredBlob>), PersistError> {
    let mut outcome = SaveOutcome {
        envelope: SaveEnvelope::default(),
        encoded: 0,
        reused: 0,
    };

    let mut cache = BTreeMap::new();
    for entry in registry.in_scopes(cursor.scopes) {
        // Run even without a cache, so `changed_on_entities` records its lists.
        let changed = dirty.entry_changed(entry);
        let blob = match cursor.cache.get(entry.tag).filter(|_| !changed) {
            Some(blob) => {
                outcome.reused += 1;
                blob.clone()
            }
            None => {
                let save = SaveCx {
                    unresolved: cursor.unresolved.get(entry.tag).map_or(&[], Vec::as_slice),
                    ..dirty.save
                };
                let mut data = Vec::new();
                (entry.save)(&save, &mut data)
                    .map_err(|source| PersistError::Part { tag: entry.tag, source })?;
                outcome.encoded += 1;
                StoredBlob { schema: entry.schema, data: data.into() }
            }
        };

        outcome
            .envelope
            .components
            .insert(entry.tag.to_owned(), blob.clone());
        cache.insert(entry.tag, blob);
    }

    Ok((outcome, cache))
}

/// After a save dbgate never acknowledged: drops the cache, so every tag is re-encoded.
pub fn mark_dirty(world: &mut World, root: Entity) {
    if let Some(mut cursor) = world.get_mut::<SaveCursor>(root) {
        cursor.cache.clear();
    }
}

/// Bevy clamps only its own ticks to `Tick::MAX` old.
///
/// An unclamped `last` wraps and hides changes.
pub(crate) fn clamp_save_cursors(
    mut cursors: Query<&mut SaveCursor, Allow<Disabled>>,
    ticks: SystemChangeTick,
) {
    let now = ticks.this_run().get();
    for mut cursor in &mut cursors {
        if now.wrapping_sub(cursor.last.get()) > Tick::MAX.get() {
            cursor.last = Tick::new(now.wrapping_sub(Tick::MAX.get()));
        }
    }
}

/// Lists asked this snapshot are re-read.
///
/// One not asked keeps its record, pending removals too.
fn record_outside(
    world: &World,
    old: &OutsideLists,
    asked: HashMap<OutsideKey, Vec<Entity>>,
) -> OutsideLists {
    let mut recorded = old.clone();
    for (key, entities) in asked {
        let archetypes = entities
            .into_iter()
            .map(|entity| {
                let archetype = world.get_entity(entity).ok().map(|e| e.archetype().id());
                (entity, archetype)
            })
            .collect();
        recorded.insert(key, archetypes);
    }

    recorded
}

pub(super) fn archetypes_of(world: &World, objects: &[(Guid, Entity)]) -> Vec<(Guid, ArchetypeId)> {
    objects
        .iter()
        .map(|(guid, entity)| (*guid, world.entity(*entity).archetype().id()))
        .collect()
}

/// `ObjectGuid` descendants over `Children`, by guid.
///
/// A child without one hides its subtree.
pub(super) fn collect_objects(world: &World, root: Entity) -> Vec<(Guid, Entity)> {
    let mut objects = Vec::new();
    let mut parents = vec![root];
    while let Some(parent) = parents.pop() {
        let Some(children) = world.get::<Children>(parent) else {
            continue;
        };

        for &child in children {
            if let Some(object) = world.get::<ObjectGuid>(child) {
                objects.push((object.0, child));
                parents.push(child);
            }
        }
    }

    objects.sort_unstable_by_key(|(guid, _)| *guid);

    objects
}

#[cfg(test)]
mod tests {
    use bevy_ecs::change_detection::CHECK_TICK_THRESHOLD;
    use open_shen_types::Uid;

    use super::*;
    use crate::persist::test_entries::*;
    use crate::persist::{PersistEntry, WorldRole, restore_into, restore_player};

    const PLAYER_TAGS: &[PersistEntry] = &[LEVEL, BAG, LINKS];

    fn restored(entries: &[PersistEntry]) -> (World, PersistRegistry, Entity) {
        let mut world = world();
        let registry = registry(entries);
        let player = restore_player(
            &mut world,
            &registry,
            UID,
            &full_envelope(),
            WorldRole::Owner,
        )
        .unwrap();

        (world, registry, player)
    }

    fn object(world: &World, seq: u32) -> Entity {
        world.resource::<GuidIndex>().get(guid(seq)).unwrap()
    }

    fn blob<'a>(envelope: &'a SaveEnvelope, tag: &str) -> &'a [u8] {
        &envelope.components[tag].data
    }

    #[test]
    fn a_restored_player_snapshots_to_an_equal_envelope() {
        let (mut world, registry, player) = restored(PLAYER_TAGS);
        let reused = snapshot(&mut world, &registry, player).unwrap();
        assert_eq!(reused.envelope, full_envelope());

        mark_dirty(&mut world, player);
        let encoded = snapshot(&mut world, &registry, player).unwrap();
        assert_eq!((encoded.encoded, encoded.reused), (3, 0));
        assert_eq!(encoded.envelope, full_envelope());
    }

    #[test]
    fn a_freshly_restored_player_needs_no_save() {
        let (world, registry, player) = restored(PLAYER_TAGS);
        assert_eq!(needs_save(&world, &registry, player), SaveNeed::Clean);
    }

    #[test]
    fn changing_a_saved_component_makes_the_player_dirty() {
        let (mut world, registry, player) = restored(PLAYER_TAGS);
        world.get_mut::<Level>(player).unwrap().0 = 6;
        assert_eq!(needs_save(&world, &registry, player), SaveNeed::Dirty);

        let outcome = snapshot(&mut world, &registry, player).unwrap();
        assert_eq!((outcome.encoded, outcome.reused), (1, 2));
        assert_eq!(blob(&outcome.envelope, "test/level"), level_bytes(6));
    }

    #[test]
    fn a_second_snapshot_without_changes_reuses_every_blob() {
        let (mut world, registry, player) = restored(PLAYER_TAGS);
        world.get_mut::<Item>(object(&world, 1)).unwrap().0 = 11;
        let first = snapshot(&mut world, &registry, player).unwrap();
        assert_eq!(first.encoded, 1);

        assert_eq!(needs_save(&world, &registry, player), SaveNeed::Clean);
        let second = snapshot(&mut world, &registry, player).unwrap();
        assert_eq!((second.encoded, second.reused), (0, 3));
        assert_eq!(second.envelope, first.envelope);
    }

    #[test]
    fn despawning_an_owned_object_makes_collection_tags_dirty() {
        let (mut world, registry, player) = restored(&[LEVEL, BAG, LINKS]);
        let extra = spawn_object(&mut world, player, guid(3)).unwrap();
        world.entity_mut(extra).insert(Item(30));
        snapshot(&mut world, &registry, player).unwrap();

        world.despawn(extra);
        assert_eq!(needs_save(&world, &registry, player), SaveNeed::Dirty);
        let outcome = snapshot(&mut world, &registry, player).unwrap();
        assert_eq!((outcome.encoded, outcome.reused), (1, 2));
        assert_eq!(
            blob(&outcome.envelope, "test/bag"),
            bag_bytes(&[(1, 10), (2, 20)])
        );
    }

    #[test]
    fn removing_a_saved_root_component_makes_the_player_dirty() {
        let (mut world, registry, player) = restored(PLAYER_TAGS);
        world.entity_mut(player).remove::<Level>();
        assert_eq!(needs_save(&world, &registry, player), SaveNeed::Dirty);

        let outcome = snapshot(&mut world, &registry, player).unwrap();
        assert_eq!((outcome.encoded, outcome.reused), (1, 2));
        assert_eq!(blob(&outcome.envelope, "test/level"), level_bytes(0));
        assert_eq!(needs_save(&world, &registry, player), SaveNeed::Clean);
    }

    #[test]
    fn removing_a_saved_object_component_makes_collection_tags_dirty() {
        let (mut world, registry, player) = restored(PLAYER_TAGS);
        let second = object(&world, 2);
        world.entity_mut(second).remove::<Item>();
        assert_eq!(needs_save(&world, &registry, player), SaveNeed::Dirty);

        let outcome = snapshot(&mut world, &registry, player).unwrap();
        assert_eq!((outcome.encoded, outcome.reused), (1, 2));
        assert_eq!(blob(&outcome.envelope, "test/bag"), bag_bytes(&[(1, 10)]));
        assert_eq!(needs_save(&world, &registry, player), SaveNeed::Clean);
    }

    /// A group root with two outside members holding an `Item`, snapshotted once.
    fn crowd() -> (World, PersistRegistry, Entity, [Entity; 2]) {
        crowd_of(CROWD)
    }

    fn crowd_of(entry: PersistEntry) -> (World, PersistRegistry, Entity, [Entity; 2]) {
        let mut world = world();
        let registry = registry(&[entry]);
        let group = world.spawn_empty().id();
        let empty = SaveEnvelope::default();
        restore_into(&mut world, &registry, group, PersistScope::Group, &empty).unwrap();
        let members = [world.spawn(Item(1)).id(), world.spawn(Item(2)).id()];
        world.entity_mut(group).insert(Members(members.to_vec()));
        snapshot(&mut world, &registry, group).unwrap();

        (world, registry, group, members)
    }

    #[test]
    fn removing_a_component_from_an_outside_entity_makes_its_tag_dirty() {
        let (mut world, registry, group, members) = crowd();
        assert_eq!(needs_save(&world, &registry, group), SaveNeed::Clean);
        world.get_mut::<Item>(members[0]).unwrap().0 = 3;
        assert_eq!(needs_save(&world, &registry, group), SaveNeed::Dirty);
        snapshot(&mut world, &registry, group).unwrap();

        world.entity_mut(members[1]).remove::<Item>();
        assert_eq!(needs_save(&world, &registry, group), SaveNeed::Dirty);
        let outcome = snapshot(&mut world, &registry, group).unwrap();
        assert_eq!(blob(&outcome.envelope, "test/crowd"), level_bytes(1));
        assert_eq!(needs_save(&world, &registry, group), SaveNeed::Clean);
    }

    #[test]
    fn an_outside_entity_leaving_the_list_makes_its_tag_dirty() {
        let (mut world, registry, group, members) = crowd();
        world.get_mut::<Members>(group).unwrap().0.pop();
        assert_eq!(needs_save(&world, &registry, group), SaveNeed::Dirty);
        let outcome = snapshot(&mut world, &registry, group).unwrap();
        assert_eq!(blob(&outcome.envelope, "test/crowd"), level_bytes(1));
        assert_eq!(needs_save(&world, &registry, group), SaveNeed::Clean);

        world.despawn(members[0]);
        assert_eq!(needs_save(&world, &registry, group), SaveNeed::Dirty);
    }

    #[test]
    fn a_list_not_asked_keeps_its_pending_removal() {
        let (mut world, registry, group, members) = crowd_of(SHY_CROWD);
        world.entity_mut(members[1]).remove::<Item>();
        let hidden = world.entity_mut(group).take::<Members>().unwrap();
        let skipped = snapshot(&mut world, &registry, group).unwrap();
        assert_eq!(skipped.encoded, 0);

        world.entity_mut(group).insert(hidden);
        assert_eq!(needs_save(&world, &registry, group), SaveNeed::Dirty);
        let outcome = snapshot(&mut world, &registry, group).unwrap();
        assert_eq!(blob(&outcome.envelope, "test/crowd"), level_bytes(1));
    }

    #[test]
    fn a_change_right_after_a_snapshot_is_seen_by_the_next_one() {
        let (mut world, registry, player) = restored(PLAYER_TAGS);
        world.get_mut::<Level>(player).unwrap().0 = 6;
        snapshot(&mut world, &registry, player).unwrap();
        world.get_mut::<Level>(player).unwrap().0 = 7;
        assert_eq!(needs_save(&world, &registry, player), SaveNeed::Dirty);
        let outcome = snapshot(&mut world, &registry, player).unwrap();
        assert_eq!(blob(&outcome.envelope, "test/level"), level_bytes(7));
    }

    #[test]
    fn a_change_made_by_a_schedule_system_is_seen() {
        fn level_up(mut levels: Query<&mut Level>) {
            for mut level in &mut levels {
                level.0 += 1;
            }
        }

        let (mut world, registry, player) = restored(PLAYER_TAGS);
        let mut schedule = Schedule::default();
        schedule.add_systems(level_up);
        schedule.run(&mut world);
        assert_eq!(needs_save(&world, &registry, player), SaveNeed::Dirty);
        snapshot(&mut world, &registry, player).unwrap();

        schedule.run(&mut world);
        assert_eq!(needs_save(&world, &registry, player), SaveNeed::Dirty);
        let outcome = snapshot(&mut world, &registry, player).unwrap();
        assert_eq!(blob(&outcome.envelope, "test/level"), level_bytes(7));
    }

    #[test]
    #[ignore = "advances the world tick 2^32 - 1 times, about 30s in a debug build"]
    fn a_change_after_the_tick_wraps_past_an_idle_root_is_seen() {
        let (mut world, registry, player) = restored(PLAYER_TAGS);
        let mut tick = Schedule::default();
        tick.add_systems(clamp_save_cursors);
        for step in 0..u32::MAX {
            world.increment_change_tick();
            if step % CHECK_TICK_THRESHOLD == 0 {
                tick.run(&mut world);
            }
        }

        assert_eq!(needs_save(&world, &registry, player), SaveNeed::Clean);
        world.get_mut::<Level>(player).unwrap().0 = 6;
        assert_eq!(needs_save(&world, &registry, player), SaveNeed::Dirty);
    }

    #[test]
    fn disabled_owned_objects_are_still_saved() {
        let (mut world, registry, player) = restored(PLAYER_TAGS);
        let disabled = object(&world, 2);
        world.entity_mut(disabled).insert(Disabled);
        mark_dirty(&mut world, player);
        let outcome = snapshot(&mut world, &registry, player).unwrap();
        assert_eq!(
            blob(&outcome.envelope, "test/bag"),
            bag_bytes(&[(1, 10), (2, 20)])
        );
    }

    #[test]
    fn children_without_a_guid_are_skipped() {
        let (mut world, registry, player) = restored(PLAYER_TAGS);
        let gadget = world.spawn((ChildOf(object(&world, 1)), Item(99))).id();
        world.spawn((ObjectGuid(guid(8)), ChildOf(gadget), Item(98)));
        let loose = world.spawn((ChildOf(player), Item(97))).id();
        world.spawn((ObjectGuid(guid(9)), ChildOf(loose), Item(96)));

        assert_eq!(needs_save(&world, &registry, player), SaveNeed::Clean);
        mark_dirty(&mut world, player);
        let outcome = snapshot(&mut world, &registry, player).unwrap();
        assert_eq!(
            blob(&outcome.envelope, "test/bag"),
            bag_bytes(&[(1, 10), (2, 20)])
        );
    }

    #[test]
    fn objects_are_saved_in_ascending_guid_order() {
        let mut world = world();
        let registry = registry(&[BAG]);
        let unordered = envelope(&[("test/bag", 1, bag_bytes(&[(3, 30), (1, 10), (2, 20)]))]);
        let player =
            restore_player(&mut world, &registry, UID, &unordered, WorldRole::Owner).unwrap();
        mark_dirty(&mut world, player);
        let outcome = snapshot(&mut world, &registry, player).unwrap();
        assert_eq!(
            blob(&outcome.envelope, "test/bag"),
            bag_bytes(&[(1, 10), (2, 20), (3, 30)])
        );
    }

    #[test]
    fn a_root_marked_dirty_after_a_failed_save_needs_save() {
        let (mut world, registry, player) = restored(PLAYER_TAGS);
        snapshot(&mut world, &registry, player).unwrap();
        mark_dirty(&mut world, player);
        assert_eq!(needs_save(&world, &registry, player), SaveNeed::Dirty);
        let outcome = snapshot(&mut world, &registry, player).unwrap();
        assert_eq!((outcome.encoded, outcome.reused), (3, 0));
        assert_eq!(needs_save(&world, &registry, player), SaveNeed::Clean);
    }

    #[test]
    fn a_group_root_restored_with_restore_into_snapshots_only_group_tags() {
        let mut world = world();
        let registry = registry(&[LEVEL, SUITE, FURNISH, BAG]);
        let group = world.spawn_empty().id();
        let saved = envelope(&[("test/suite", 1, level_bytes(4))]);
        restore_into(&mut world, &registry, group, PersistScope::Group, &saved).unwrap();
        assert_eq!(world.get::<Suite>(group), Some(&Counter(4)));
        assert!(world.get::<Level>(group).is_none());
        assert!(world.get::<PreservedComponents>(group).is_none());

        mark_dirty(&mut world, group);
        let outcome = snapshot(&mut world, &registry, group).unwrap();
        assert_eq!(outcome.envelope, saved);
        assert_eq!(outcome.encoded, 1);
    }

    #[test]
    fn a_home_root_needs_no_save_right_after_restore() {
        let mut world = world();
        let registry = registry(&[LEVEL, FURNISH]);
        let home = world.spawn_empty().id();
        let saved = envelope(&[("test/furnish", 1, level_bytes(12))]);
        restore_into(&mut world, &registry, home, PersistScope::Home, &saved).unwrap();
        assert_eq!(needs_save(&world, &registry, home), SaveNeed::Clean);

        world.get_mut::<Furnish>(home).unwrap().0 = 13;
        assert_eq!(needs_save(&world, &registry, home), SaveNeed::Dirty);
    }

    #[test]
    fn snapshot_of_a_root_without_a_cursor_fails() {
        let mut world = world();
        let registry = registry(PLAYER_TAGS);
        let player = spawn_player(&mut world, UID).unwrap();
        assert_eq!(needs_save(&world, &registry, player), SaveNeed::Dirty);
        assert!(matches!(
            snapshot(&mut world, &registry, player),
            Err(PersistError::NoCursor(root)) if root == player
        ));
    }

    #[test]
    fn saving_a_link_to_an_object_outside_the_tree_fails_with_its_tag() {
        let (mut world, registry, player) = restored(PLAYER_TAGS);
        let stranger = spawn_player(&mut world, Uid(20002)).unwrap();
        let foreign = spawn_object(&mut world, stranger, Guid::new(Uid(20002), 1)).unwrap();
        let gadget = world.spawn_empty().id();
        world.get_mut::<Links>(player).unwrap().0 = vec![foreign];
        assert!(matches!(
            snapshot(&mut world, &registry, player),
            Err(PersistError::Part { tag: "test/links", source: PartError::ForeignObject(g) })
                if g == Guid::new(Uid(20002), 1)
        ));
        world.get_mut::<Links>(player).unwrap().0 = vec![gadget];
        assert!(matches!(
            snapshot(&mut world, &registry, player),
            Err(PersistError::Part { tag: "test/links", source: PartError::Unsaved(e) })
                if e == gadget
        ));
    }
}
