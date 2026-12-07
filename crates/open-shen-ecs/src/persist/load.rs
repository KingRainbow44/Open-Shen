use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use open_shen_types::{Guid, Uid};
use tracing::warn;

use super::save::{archetypes_of, collect_objects};
use super::{
    PartError, PersistEntry, PersistError, PersistRegistry, PersistScope, PreservedComponents,
    SaveCursor, SaveEnvelope, StoredBlob, migrate,
};
use crate::prelude::*;

/// Where a stored reference sits: the object holding it (`None` for the root), then a slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LinkSlot {
    pub owner: Option<Guid>,
    pub index: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorldRole {
    Owner,
    Guest,
}

pub struct LoadCx<'w> {
    world: &'w mut World,
    root: Entity,
    uid: Option<Uid>,
    tag: &'static str,
    /// Each object with the tag that mentioned it first.
    objects: HashMap<Guid, (Entity, &'static str)>,
    claimed: HashSet<Guid>,
    /// Each linked object with the tag that linked it first.
    linked: HashMap<Guid, &'static str>,
    /// Left unclaimed by the first pass, so `link` answers `None` on the restart.
    gone: HashSet<Guid>,
    /// Every link answered `None`, with the tag and slot that asked.
    dropped: BTreeSet<(&'static str, LinkSlot, Guid)>,
}

impl LoadCx<'_> {
    pub fn uid(&self) -> Option<Uid> {
        self.uid
    }

    pub fn root(&self) -> Entity {
        self.root
    }

    pub fn world(&mut self) -> &mut World {
        self.world
    }

    /// The entity for `guid` under this root, spawned on first mention by any tag.
    pub fn object(&mut self, guid: Guid) -> Result<Entity, PartError> {
        if let Some((entity, _)) = self.objects.get(&guid) {
            return Ok(*entity);
        }

        if self.uid.is_some_and(|uid| guid.owner() != uid) {
            return Err(PartError::ForeignObject(guid));
        }

        let entity = spawn_object(self.world, self.root, guid).map_err(|error| match error {
            IdError::NotAPlayer(_) => PartError::Invalid("objects need a player root"),
            IdError::DuplicateGuid(_) | IdError::DuplicateUid(_) => PartError::ForeignObject(guid),
        })?;

        self.objects.insert(guid, (entity, self.tag));

        Ok(entity)
    }

    /// Same, and records that this tag defines the object.
    ///
    /// Unclaimed ones are dropped or disabled.
    pub fn claim(&mut self, guid: Guid) -> Result<Entity, PartError> {
        let entity = self.object(guid)?;
        self.claimed.insert(guid);

        Ok(entity)
    }

    /// A stored reference: `object`, or `None` after a restart for a guid no tag claimed.
    pub fn link(&mut self, at: LinkSlot, guid: Guid) -> Result<Option<Entity>, PartError> {
        if self.gone.contains(&guid) {
            self.dropped.insert((self.tag, at, guid));
            return Ok(None);
        }

        let entity = self.object(guid)?;
        self.linked.entry(guid).or_insert(self.tag);

        Ok(Some(entity))
    }
}

/// Atomic: the player with every tag loaded, or the world as it was.
pub fn restore_player(
    world: &mut World,
    registry: &PersistRegistry,
    uid: Uid,
    envelope: &SaveEnvelope,
    role: WorldRole,
) -> Result<Entity, PersistError> {
    if world
        .get_resource::<PlayerIndex>()
        .and_then(|index| index.get(uid))
        .is_some()
    {
        return Err(PersistError::AlreadyOnline(uid));
    }

    let scopes = match role {
        WorldRole::Owner => OWNER_SCOPES,
        WorldRole::Guest => GUEST_SCOPES,
    };

    let (mut player, mut pass) =
        load_player(world, registry, uid, scopes, envelope, HashSet::new())?;
    // One restart only: a link still dangling after it breaks the claim rule; fix that load.
    if let Some(gone) = pass.dangling() {
        world.despawn(player);
        (player, pass) = load_player(world, registry, uid, scopes, envelope, gone)?;
    }

    finish_root(world, registry, player, scopes, envelope, pass);

    Ok(player)
}

/// Group and home roots: the root already exists, there is no uid and no role.
///
/// Inserts the cursor.
pub fn restore_into(
    world: &mut World,
    registry: &PersistRegistry,
    root: Entity,
    scope: PersistScope,
    envelope: &SaveEnvelope,
) -> Result<(), PersistError> {
    let scopes: &'static [PersistScope] = match scope {
        PersistScope::Player | PersistScope::WorldOwner => {
            return Err(PersistError::PlayerScope(scope));
        }
        PersistScope::Group => &[PersistScope::Group],
        PersistScope::Home => &[PersistScope::Home],
    };

    if world.get::<SaveCursor>(root).is_some() {
        return Err(PersistError::AlreadyRestored(root));
    }

    let pass = load_pass(
        world,
        registry,
        root,
        None,
        scopes,
        envelope,
        HashSet::new(),
    )?;
    finish_root(world, registry, root, scopes, envelope, pass);

    Ok(())
}

const OWNER_SCOPES: &[PersistScope] = &[PersistScope::Player, PersistScope::WorldOwner];
const GUEST_SCOPES: &[PersistScope] = &[PersistScope::Player];

/// What one load of every tag left behind, before the cursor exists.
struct Pass {
    cache: BTreeMap<&'static str, StoredBlob>,
    objects: HashMap<Guid, (Entity, &'static str)>,
    claimed: HashSet<Guid>,
    linked: HashMap<Guid, &'static str>,
    dropped: BTreeSet<(&'static str, LinkSlot, Guid)>,
}

impl Pass {
    /// Every unclaimed object, when a first pass linked one of them.
    fn dangling(&self) -> Option<HashSet<Guid>> {
        let unclaimed: HashSet<_> = self
            .objects
            .keys()
            .filter(|guid| !self.claimed.contains(guid))
            .copied()
            .collect();
        let restart = unclaimed.iter().any(|guid| self.linked.contains_key(guid));

        restart.then_some(unclaimed)
    }
}

/// A fresh player root with every tag loaded.
///
/// On error the root is despawned.
fn load_player(
    world: &mut World,
    registry: &PersistRegistry,
    uid: Uid,
    scopes: &'static [PersistScope],
    envelope: &SaveEnvelope,
    gone: HashSet<Guid>,
) -> Result<(Entity, Pass), PersistError> {
    let player = spawn_player(world, uid)?;
    match load_pass(world, registry, player, Some(uid), scopes, envelope, gone) {
        Ok(pass) => Ok((player, pass)),
        Err(error) => {
            world.despawn(player);
            Err(error)
        }
    }
}

/// Loads every tag of `scopes` onto `root`.
///
/// On error despawns the objects it spawned.
fn load_pass(
    world: &mut World,
    registry: &PersistRegistry,
    root: Entity,
    uid: Option<Uid>,
    scopes: &'static [PersistScope],
    envelope: &SaveEnvelope,
    gone: HashSet<Guid>,
) -> Result<Pass, PersistError> {
    let mut cx = LoadCx {
        world,
        root,
        uid,
        tag: "",
        objects: HashMap::new(),
        claimed: HashSet::new(),
        linked: HashMap::new(),
        gone,
        dropped: BTreeSet::new(),
    };

    let mut cache = BTreeMap::new();
    let loaded = load_tags(&mut cx, registry, scopes, envelope, &mut cache);
    let LoadCx { world, objects, claimed, linked, dropped, .. } = cx;
    if let Err(error) = loaded {
        for (entity, _) in objects.values() {
            world.despawn(*entity);
        }
        return Err(error);
    }

    Ok(Pass { cache, objects, claimed, linked, dropped })
}

/// Drops or disables unclaimed objects, preserves blobs no entry loaded and inserts the cursor.
fn finish_root(
    world: &mut World,
    registry: &PersistRegistry,
    root: Entity,
    scopes: &'static [PersistScope],
    envelope: &SaveEnvelope,
    pass: Pass,
) {
    let Pass { mut cache, objects, claimed, linked, dropped } = pass;

    // Step 1: Set aside the parts this session does not load.
    let preserved = preserved_components(registry, scopes, envelope);
    // A part this session does not load may own the object, so it and its links survive the save.
    let part_not_loaded = !preserved.is_empty();

    // Step 2: Settle the unclaimed objects.
    // Only the restart's pass gets here with a linked object; there is no second restart.
    let gone: HashMap<Entity, Guid> = objects
        .iter()
        .filter(|(guid, _)| !claimed.contains(guid) && linked.contains_key(guid))
        .map(|(guid, (entity, _))| (*entity, *guid))
        .collect();
    move_nested_to_root(world, root, &gone);
    settle_unclaimed(world, objects, &claimed, &linked, part_not_loaded);

    // Step 3: Settle the links to objects nothing claims.
    let unresolved = settle_dropped_links(dropped, &mut cache, part_not_loaded);

    // Step 4: Insert the save cursor.
    if !preserved.is_empty() {
        world
            .entity_mut(root)
            .insert(PreservedComponents(preserved));
    }

    let members = archetypes_of(world, &collect_objects(world, root));
    let root_archetype = world.entity(root).archetype().id();

    // Everything loaded is stamped at most `last`, so a fresh restore is `Clean`.
    let last = world.increment_change_tick();

    world.entity_mut(root).insert(SaveCursor {
        scopes,
        last,
        cache,
        unresolved,
        gone,
        root_archetype,
        members,
        outside: HashMap::new(),
    });
}

/// The envelope's blobs whose entries are not in `scopes`.
fn preserved_components(
    registry: &PersistRegistry,
    scopes: &'static [PersistScope],
    envelope: &SaveEnvelope,
) -> BTreeMap<String, StoredBlob> {
    envelope
        .components
        .iter()
        .filter(|(tag, _)| {
            registry
                .get(tag)
                .is_none_or(|entry| !scopes.contains(&entry.scope))
        })
        .map(|(tag, blob)| (tag.clone(), blob.clone()))
        .collect()
}

/// Despawns each unclaimed object, or disables it while a part not loaded may own it.
fn settle_unclaimed(
    world: &mut World,
    objects: HashMap<Guid, (Entity, &'static str)>,
    claimed: &HashSet<Guid>,
    linked: &HashMap<Guid, &'static str>,
    part_not_loaded: bool,
) {
    for (guid, (entity, tag)) in objects {
        if claimed.contains(&guid) {
            continue;
        }

        match linked.get(&guid) {
            Some(linker) => warn!(
                "{linker} links object {guid}, unclaimed after the restart, breaking the claim \
                 rule; treating it as gone"
            ),
            None if part_not_loaded => {
                if let Ok(mut object) = world.get_entity_mut(entity) {
                    warn!("{tag} mentions object {guid}, which no loaded tag claims; disabling it");
                    object.insert(Disabled);
                }
                continue;
            }
            None => warn!("{tag} mentions object {guid}, which no tag claims; despawning it"),
        }

        world.despawn(entity);
    }
}

/// Keeps the guid of each dropped link while a part not loaded may own the object, else drops it.
fn settle_dropped_links(
    dropped: BTreeSet<(&'static str, LinkSlot, Guid)>,
    cache: &mut BTreeMap<&'static str, StoredBlob>,
    part_not_loaded: bool,
) -> BTreeMap<&'static str, Vec<(LinkSlot, Guid)>> {
    let mut unresolved: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for (tag, at, guid) in dropped {
        if part_not_loaded {
            warn!("{tag} links object {guid}, which no loaded tag claims; keeping the guid");
            unresolved.entry(tag).or_default().push((at, guid));
        } else {
            warn!("{tag} links object {guid}, which no tag claims; dropping the link");
            cache.remove(tag);
        }
    }

    unresolved
}

/// Objects a `load` parented under a gone one, at any depth, go back under the root.
fn move_nested_to_root(world: &mut World, root: Entity, gone: &HashMap<Entity, Guid>) {
    let mut nested = Vec::new();
    let mut walk: Vec<Entity> = gone.keys().copied().collect();
    while let Some(parent) = walk.pop() {
        let Some(children) = world.get::<Children>(parent) else {
            continue;
        };

        for &child in children.iter() {
            if gone.contains_key(&child) {
                continue;
            }

            if world.get::<ObjectGuid>(child).is_some() {
                nested.push(child);
            } else {
                walk.push(child);
            }
        }
    }

    for child in nested {
        world.entity_mut(child).insert(ChildOf(root));
    }
}

/// Caches the blobs that loaded without migration.
///
/// The rest are re-encoded next save.
fn load_tags(
    cx: &mut LoadCx,
    registry: &PersistRegistry,
    scopes: &[PersistScope],
    envelope: &SaveEnvelope,
    cache: &mut BTreeMap<&'static str, StoredBlob>,
) -> Result<(), PersistError> {
    for entry in registry.in_scopes(scopes) {
        if let Some(blob) = load_tag(cx, entry, envelope)? {
            cache.insert(entry.tag, blob);
        }
    }
    Ok(())
}

/// The stored blob, when `load` saw it unmigrated.
fn load_tag(
    cx: &mut LoadCx,
    entry: &PersistEntry,
    envelope: &SaveEnvelope,
) -> Result<Option<StoredBlob>, PersistError> {
    cx.tag = entry.tag;
    let part = |source| PersistError::Part { tag: entry.tag, source };
    let Some(blob) = envelope.components.get(entry.tag) else {
        (entry.load)(cx, &[]).map_err(part)?;
        return Ok(None);
    };

    let bytes = migrate(entry, blob.schema, &blob.data)?;
    (entry.load)(cx, &bytes).map_err(part)?;

    Ok(matches!(bytes, Cow::Borrowed(_)).then(|| blob.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::persist::test_entries::*;
    use crate::persist::{
        MigrateError, PreservedComponents, SaveNeed, SchemaVersion, mark_dirty, needs_save,
        snapshot, test_entries,
    };

    fn restore(
        world: &mut World,
        registry: &PersistRegistry,
        envelope: &SaveEnvelope,
    ) -> Result<Entity, PersistError> {
        restore_player(world, registry, UID, envelope, WorldRole::Owner)
    }

    #[test]
    fn entity_references_are_remapped_whichever_tag_loads_first() {
        for links in [LINKS, LINKS_FIRST] {
            let mut world = world();
            let registry = registry(&[LEVEL, BAG, links]);
            let saved = envelope(&[
                ("test/bag", 1, bag_bytes(&[(1, 10), (2, 20)])),
                (links.tag, 1, links_bytes(&[2, 1])),
            ]);
            let player = restore(&mut world, &registry, &saved).unwrap();

            let linked = &world.get::<Links>(player).unwrap().0;
            let guids: Vec<_> = linked
                .iter()
                .map(|entity| world.get::<ObjectGuid>(*entity).unwrap().0)
                .collect();
            assert_eq!(guids, [guid(2), guid(1)], "{}", links.tag);
            let counts: Vec<_> = linked
                .iter()
                .map(|entity| world.get::<Item>(*entity).unwrap().0)
                .collect();
            assert_eq!(counts, [20, 10], "{}", links.tag);
            assert_eq!(world.get::<ChildOf>(linked[0]).unwrap().parent(), player);
        }
    }

    #[test]
    fn objects_nobody_claims_are_despawned() {
        let mut world = world();
        let registry = registry(&[BAG, LINKS]);
        let saved = envelope(&[
            ("test/bag", 1, bag_bytes(&[(1, 10)])),
            ("test/links", 1, links_bytes(&[1, 7])),
        ]);
        restore(&mut world, &registry, &saved).unwrap();
        assert!(world.resource::<GuidIndex>().get(guid(7)).is_none());
        assert!(world.resource::<GuidIndex>().get(guid(1)).is_some());
        let guids = world.query::<&ObjectGuid>().iter(&world).count();
        assert_eq!(guids, 1);
    }

    #[test]
    fn a_link_to_an_object_nobody_claims_is_cleared_at_load() {
        for links in [LINKS, LINKS_FIRST] {
            let mut world = world();
            let registry = registry(&[BAG, links]);
            let saved = envelope(&[
                ("test/bag", 1, bag_bytes(&[(1, 10), (2, 20)])),
                (links.tag, 1, links_bytes(&[2, 7, 1])),
            ]);
            let player = restore(&mut world, &registry, &saved).unwrap();
            let index = world.resource::<GuidIndex>();
            let expected = vec![index.get(guid(2)).unwrap(), index.get(guid(1)).unwrap()];
            assert_eq!(
                world.get::<Links>(player),
                Some(&Links(expected)),
                "{}",
                links.tag
            );
            assert_eq!(needs_save(&world, &registry, player), SaveNeed::Dirty);

            let outcome = snapshot(&mut world, &registry, player).unwrap();
            assert_eq!((outcome.encoded, outcome.reused), (1, 1), "{}", links.tag);
            assert_eq!(
                &*outcome.envelope.components[links.tag].data,
                links_bytes(&[2, 1])
            );
        }
    }

    #[test]
    fn a_dangling_link_restarts_the_restore_on_a_fresh_root() {
        let mut world = world();
        let registry = registry(&[LEVEL, BAG, FAVOURITE]);
        let before = entity_count(&mut world);
        let saved = envelope(&[
            ("test/level", 1, level_bytes(5)),
            ("test/bag", 1, bag_bytes(&[(1, 10)])),
            ("test/favourite", 1, links_bytes(&[7])),
        ]);
        let player = restore(&mut world, &registry, &saved).unwrap();
        assert!(world.get::<Favourite>(player).is_none());
        assert_eq!(world.get::<Level>(player), Some(&Counter(5)));
        assert_eq!(world.resource::<PlayerIndex>().get(UID), Some(player));
        assert!(world.resource::<GuidIndex>().get(guid(7)).is_none());
        assert_eq!(entity_count(&mut world), before + 2);

        let outcome = snapshot(&mut world, &registry, player).unwrap();
        assert_eq!((outcome.encoded, outcome.reused), (1, 2));
        assert!(
            outcome.envelope.components["test/favourite"]
                .data
                .is_empty()
        );
    }

    /// Bag holds 1 and 2, links go to 2, 7 and 1, and nothing loaded this session claims 7.
    fn with_an_unloaded_part(extra: (&str, u16, Vec<u8>)) -> SaveEnvelope {
        envelope(&[
            ("test/bag", 1, bag_bytes(&[(1, 10), (2, 20)])),
            ("test/links", 1, links_bytes(&[2, 7, 1])),
            ("test/realm", 1, level_bytes(8)),
            extra,
        ])
    }

    #[test]
    fn a_link_a_part_not_loaded_may_own_is_written_back_by_save() {
        let registry = registry(&[BAG, LINKS, REALM]);
        for (role, extra) in [
            (
                WorldRole::Owner,
                ("newer-crate/unknown", 3, b"opaque".to_vec()),
            ),
            (WorldRole::Guest, ("test/realm", 1, level_bytes(8))),
        ] {
            let mut world = world();
            let saved = with_an_unloaded_part(extra);
            let player = restore_player(&mut world, &registry, UID, &saved, role).unwrap();
            let index = world.resource::<GuidIndex>();
            let expected = vec![index.get(guid(2)).unwrap(), index.get(guid(1)).unwrap()];
            assert!(index.get(guid(7)).is_none());
            assert_eq!(
                world.get::<Links>(player),
                Some(&Links(expected)),
                "{role:?}"
            );
            assert_eq!(needs_save(&world, &registry, player), SaveNeed::Clean);

            mark_dirty(&mut world, player);
            let outcome = snapshot(&mut world, &registry, player).unwrap();
            assert_eq!(outcome.envelope, saved, "{role:?}");
        }
    }

    #[test]
    fn a_link_loaded_twice_from_one_slot_is_written_back_once() {
        let mut world = world();
        let registry = registry(&[BAG, LINKS_TWICE]);
        let saved = envelope(&[
            ("test/bag", 1, bag_bytes(&[(1, 10), (2, 20)])),
            ("test/links", 1, links_bytes(&[2, 7, 1])),
            ("newer-crate/unknown", 3, b"opaque".to_vec()),
        ]);
        let player = restore(&mut world, &registry, &saved).unwrap();
        mark_dirty(&mut world, player);
        let outcome = snapshot(&mut world, &registry, player).unwrap();
        assert_eq!(outcome.envelope, saved);
    }

    #[test]
    fn an_object_only_attached_to_leaves_no_guid_for_a_stale_reference() {
        let mut world = world();
        let registry = registry(&[BAG, TINT]);
        let saved = envelope(&[
            ("test/bag", 1, bag_bytes(&[(1, 10)])),
            ("test/tint", 1, bag_bytes(&[(1, 3), (7, 4)])),
        ]);
        let player = restore(&mut world, &registry, &saved).unwrap();
        assert!(world.resource::<GuidIndex>().get(guid(7)).is_none());
        assert!(world.get::<SaveCursor>(player).unwrap().gone.is_empty());
    }

    #[test]
    fn an_object_a_part_not_loaded_may_claim_stays_disabled_and_keeps_its_data() {
        let registry = registry(&[REALM_BAG, TINT]);
        let tint = ("test/tint", 1, bag_bytes(&[(7, 4)]));
        for (role, saved) in [
            (
                WorldRole::Guest,
                envelope(&[("test/realm-bag", 1, bag_bytes(&[(7, 70)])), tint.clone()]),
            ),
            (
                WorldRole::Owner,
                envelope(&[
                    ("newer-crate/unknown", 1, bag_bytes(&[(7, 70)])),
                    ("test/realm-bag", 1, Vec::new()),
                    tint.clone(),
                ]),
            ),
        ] {
            let mut world = world();
            let player = restore_player(&mut world, &registry, UID, &saved, role).unwrap();
            let kept = world.resource::<GuidIndex>().get(guid(7)).unwrap();
            assert!(world.get::<Disabled>(kept).is_some(), "{role:?}");
            assert_eq!(world.get::<Tint>(kept), Some(&Tint(4)), "{role:?}");
            assert_eq!(world.get::<ChildOf>(kept).unwrap().parent(), player);
            assert_eq!(needs_save(&world, &registry, player), SaveNeed::Clean);

            mark_dirty(&mut world, player);
            let outcome = snapshot(&mut world, &registry, player).unwrap();
            assert_eq!(outcome.envelope, saved, "{role:?}");
        }
    }

    #[test]
    fn a_guest_disabled_object_is_whole_again_once_its_owner_part_loads() {
        let registry = registry(&[REALM_BAG, TINT]);
        let saved = envelope(&[
            ("test/realm-bag", 1, bag_bytes(&[(7, 70)])),
            ("test/tint", 1, bag_bytes(&[(7, 4)])),
        ]);
        let mut world = world();
        let guest = restore_player(&mut world, &registry, UID, &saved, WorldRole::Guest).unwrap();
        mark_dirty(&mut world, guest);
        let moved = snapshot(&mut world, &registry, guest).unwrap().envelope;

        let mut home = test_entries::world();
        restore_player(&mut home, &registry, UID, &moved, WorldRole::Owner).unwrap();
        let object = home.resource::<GuidIndex>().get(guid(7)).unwrap();
        assert!(home.get::<Disabled>(object).is_none());
        assert_eq!(home.get::<Item>(object), Some(&Item(70)));
        assert_eq!(home.get::<Tint>(object), Some(&Tint(4)));
    }

    #[test]
    fn a_guest_with_an_unresolved_link_still_saves_its_changes() {
        let mut world = world();
        let registry = registry(&[BAG, LINKS, REALM]);
        let saved = with_an_unloaded_part(("test/realm", 1, level_bytes(8)));
        let guest = restore_player(&mut world, &registry, UID, &saved, WorldRole::Guest).unwrap();

        world.get_mut::<Links>(guest).unwrap().0.pop();
        let obtained = spawn_object(&mut world, guest, guid(3)).unwrap();
        world.entity_mut(obtained).insert(Item(30));
        assert_eq!(needs_save(&world, &registry, guest), SaveNeed::Dirty);

        let outcome = snapshot(&mut world, &registry, guest).unwrap();
        let components = &outcome.envelope.components;
        assert_eq!(&*components["test/links"].data, links_bytes(&[2, 7]));
        assert_eq!(
            &*components["test/bag"].data,
            bag_bytes(&[(1, 10), (2, 20), (3, 30)])
        );
        assert_eq!(&*components["test/realm"].data, level_bytes(8));
    }

    #[test]
    fn a_link_that_dangles_again_after_the_restart_is_treated_as_gone() {
        let mut world = world();
        let registry = registry(&[GIFT, LINKS]);
        let before = entity_count(&mut world);
        let mut gift = links_bytes(&[7]);
        gift.extend(links_bytes(&[3]));
        let saved = envelope(&[("test/gift", 1, gift), ("test/links", 1, links_bytes(&[3]))]);
        let player = restore(&mut world, &registry, &saved).unwrap();
        assert_eq!(entity_count(&mut world), before + 1);
        assert!(world.resource::<GuidIndex>().get(guid(3)).is_none());
        assert_eq!(world.get::<Links>(player).unwrap().0.len(), 1);

        let outcome = snapshot(&mut world, &registry, player).unwrap();
        assert_eq!(
            &*outcome.envelope.components["test/links"].data,
            links_bytes(&[3])
        );
    }

    #[test]
    fn a_link_that_dangles_again_is_gone_even_while_a_part_is_not_loaded() {
        let mut world = world();
        let registry = registry(&[GIFT, LINKS]);
        let mut gift = links_bytes(&[7]);
        gift.extend(links_bytes(&[3]));
        let saved = envelope(&[
            ("test/gift", 1, gift),
            ("test/links", 1, links_bytes(&[3])),
            ("newer-crate/unknown", 1, b"opaque".to_vec()),
        ]);
        let player = restore(&mut world, &registry, &saved).unwrap();
        assert!(world.resource::<GuidIndex>().get(guid(3)).is_none());

        let outcome = snapshot(&mut world, &registry, player).unwrap();
        assert_eq!(
            &*outcome.envelope.components["test/links"].data,
            links_bytes(&[3])
        );
    }

    #[test]
    fn an_object_nested_under_a_gone_one_moves_back_under_the_root_and_saves() {
        let mut world = world();
        let registry = registry(&[BAG, GIFT, LINKS, NEST]);
        let mut gift = links_bytes(&[7]);
        gift.extend(links_bytes(&[3]));
        let saved = envelope(&[
            ("test/bag", 1, bag_bytes(&[(10, 100)])),
            ("test/gift", 1, gift),
            ("test/links", 1, links_bytes(&[3])),
            ("test/nest", 1, links_bytes(&[10, 3])),
        ]);
        let player = restore(&mut world, &registry, &saved).unwrap();
        let index = world.resource::<GuidIndex>();
        assert!(index.get(guid(3)).is_none());
        let nested = index.get(guid(10)).unwrap();
        assert_eq!(world.get::<ChildOf>(nested).unwrap().parent(), player);
        assert!(world.get::<Disabled>(nested).is_none());
        assert_eq!(world.get::<Item>(nested), Some(&Item(100)));

        mark_dirty(&mut world, player);
        let outcome = snapshot(&mut world, &registry, player).unwrap();
        assert_eq!(
            &*outcome.envelope.components["test/bag"].data,
            bag_bytes(&[(10, 100)])
        );
    }

    #[test]
    fn an_object_nested_under_a_gone_one_stays_disabled_under_the_root_while_a_part_is_not_loaded()
    {
        let mut world = world();
        let registry = registry(&[GIFT, LINKS, NEST, TINT]);
        let mut gift = links_bytes(&[7]);
        gift.extend(links_bytes(&[3]));
        // Thirty children, so a random finish order almost always reaches one after 3.
        let nest: Vec<u8> = (10..40).flat_map(|seq| links_bytes(&[seq, 3])).collect();
        let saved = envelope(&[
            ("test/gift", 1, gift),
            ("test/links", 1, links_bytes(&[3])),
            ("test/nest", 1, nest),
            ("test/tint", 1, bag_bytes(&[(10, 4)])),
            ("newer-crate/unknown", 1, b"opaque".to_vec()),
        ]);
        let player = restore(&mut world, &registry, &saved).unwrap();
        let index = world.resource::<GuidIndex>();
        assert!(index.get(guid(3)).is_none());
        let nested: Vec<_> = (10..40).map(|seq| index.get(guid(seq)).unwrap()).collect();
        for entity in &nested {
            assert_eq!(world.get::<ChildOf>(*entity).unwrap().parent(), player);
            assert!(world.get::<Disabled>(*entity).is_some());
        }

        mark_dirty(&mut world, player);
        let outcome = snapshot(&mut world, &registry, player).unwrap();
        assert_eq!(
            &*outcome.envelope.components["test/tint"].data,
            bag_bytes(&[(10, 4)])
        );
    }

    #[test]
    fn an_object_under_a_gone_ones_non_object_child_moves_back_under_the_root() {
        let mut world = world();
        let registry = registry(&[BAG, DEEP_NEST, GIFT, LINKS]);
        let mut gift = links_bytes(&[7]);
        gift.extend(links_bytes(&[3]));
        let saved = envelope(&[
            ("test/bag", 1, bag_bytes(&[(10, 100)])),
            ("test/deep-nest", 1, links_bytes(&[10, 3])),
            ("test/gift", 1, gift),
            ("test/links", 1, links_bytes(&[3])),
        ]);
        let player = restore(&mut world, &registry, &saved).unwrap();
        let index = world.resource::<GuidIndex>();
        assert!(index.get(guid(3)).is_none());
        let nested = index.get(guid(10)).unwrap();
        assert_eq!(world.get::<ChildOf>(nested).unwrap().parent(), player);
        assert_eq!(world.get::<Item>(nested), Some(&Item(100)));

        mark_dirty(&mut world, player);
        let outcome = snapshot(&mut world, &registry, player).unwrap();
        assert_eq!(
            &*outcome.envelope.components["test/bag"].data,
            bag_bytes(&[(10, 100)])
        );
    }

    #[test]
    fn a_migrated_tag_writes_its_unresolved_links_at_its_current_schema() {
        let mut world = world();
        let registry = registry(&[BAG, LINKS_V2]);
        let saved = envelope(&[
            ("test/bag", 1, bag_bytes(&[(1, 10), (2, 20)])),
            ("test/links", 1, links_bytes(&[2, 7, 1])),
            ("newer-crate/unknown", 3, b"opaque".to_vec()),
        ]);
        let player = restore(&mut world, &registry, &saved).unwrap();
        assert_eq!(needs_save(&world, &registry, player), SaveNeed::Dirty);

        let outcome = snapshot(&mut world, &registry, player).unwrap();
        let links = &outcome.envelope.components["test/links"];
        assert_eq!(links.schema, SchemaVersion(2));
        assert_eq!(&*links.data, links_bytes(&[2, 7, 1]));
    }

    #[test]
    fn a_failed_load_leaves_no_entities_behind() {
        let mut world = world();
        let registry = registry(&[LEVEL, BAG, LINKS]);
        let before = entity_count(&mut world);
        let broken = envelope(&[
            ("test/bag", 1, bag_bytes(&[(1, 10), (2, 20)])),
            ("test/level", 1, vec![1, 2, 3]),
        ]);
        assert!(matches!(
            restore(&mut world, &registry, &broken),
            Err(PersistError::Part { tag: "test/level", source: PartError::Invalid(_) })
        ));
        assert_eq!(entity_count(&mut world), before);
        assert!(world.resource::<PlayerIndex>().is_empty());
        assert!(world.resource::<GuidIndex>().get(guid(1)).is_none());
        assert!(restore(&mut world, &registry, &full_envelope()).is_ok());
    }

    #[test]
    fn a_guid_of_another_player_is_refused() {
        let mut world = world();
        let registry = registry(&[BAG]);
        let theirs = Guid::new(Uid(20002), 1);
        let stolen = [theirs.0.to_le_bytes().as_slice(), &10u32.to_le_bytes()].concat();
        assert!(matches!(
            restore(&mut world, &registry, &envelope(&[("test/bag", 1, stolen)])),
            Err(PersistError::Part { tag: "test/bag", source: PartError::ForeignObject(g) })
                if g == theirs
        ));
        assert!(world.resource::<GuidIndex>().get(theirs).is_none());
    }

    #[test]
    fn a_failed_restore_into_keeps_the_root() {
        let mut world = world();
        let registry = registry(&[SUITE]);
        let group = world.spawn_empty().id();
        let broken = envelope(&[("test/suite", 1, vec![9])]);
        assert!(restore_into(&mut world, &registry, group, PersistScope::Group, &broken).is_err());
        assert!(world.get_entity(group).is_ok());
    }

    #[test]
    fn restore_into_refuses_player_scopes() {
        let mut world = world();
        let registry = registry(&[LEVEL, REALM]);
        let root = world.spawn_empty().id();
        for scope in [PersistScope::Player, PersistScope::WorldOwner] {
            assert!(matches!(
                restore_into(&mut world, &registry, root, scope, &full_envelope()),
                Err(PersistError::PlayerScope(refused)) if refused == scope
            ));
        }

        assert!(world.get::<SaveCursor>(root).is_none());
        assert!(world.get::<Level>(root).is_none());
    }

    #[test]
    fn restore_into_refuses_a_root_restored_before() {
        let mut world = world();
        let registry = registry(&[SUITE]);
        let group = world.spawn_empty().id();
        let first = envelope(&[("test/suite", 1, level_bytes(4))]);
        restore_into(&mut world, &registry, group, PersistScope::Group, &first).unwrap();
        let second = envelope(&[("test/suite", 1, level_bytes(9))]);
        assert!(matches!(
            restore_into(&mut world, &registry, group, PersistScope::Group, &second),
            Err(PersistError::AlreadyRestored(root)) if root == group
        ));
        assert_eq!(world.get::<Suite>(group), Some(&Counter(4)));
    }

    #[test]
    fn restoring_a_uid_already_online_fails() {
        let mut world = world();
        let registry = registry(&[LEVEL]);
        let first = restore(&mut world, &registry, &SaveEnvelope::default()).unwrap();
        assert!(matches!(
            restore(&mut world, &registry, &SaveEnvelope::default()),
            Err(PersistError::AlreadyOnline(UID))
        ));
        assert_eq!(world.resource::<PlayerIndex>().get(UID), Some(first));
    }

    #[test]
    fn a_migrated_tag_is_reencoded_at_the_first_save() {
        let mut world = world();
        let registry = registry(&[LEVEL_V2, BAG]);
        let saved = envelope(&[
            ("test/level", 1, vec![7]),
            ("test/bag", 1, bag_bytes(&[(1, 10)])),
        ]);
        let player = restore(&mut world, &registry, &saved).unwrap();
        assert_eq!(world.get::<Level>(player), Some(&Counter(7)));
        assert_eq!(needs_save(&world, &registry, player), SaveNeed::Dirty);

        let outcome = snapshot(&mut world, &registry, player).unwrap();
        assert_eq!((outcome.encoded, outcome.reused), (1, 1));
        let level = &outcome.envelope.components["test/level"];
        assert_eq!(level.schema, SchemaVersion(2));
        assert_eq!(&*level.data, level_bytes(7));
    }

    #[test]
    fn a_newer_stored_schema_refuses_the_load() {
        let mut world = world();
        let registry = registry(&[LEVEL]);
        let newer = envelope(&[("test/level", 2, level_bytes(1))]);
        assert!(matches!(
            restore(&mut world, &registry, &newer),
            Err(PersistError::Migrate(MigrateError::Newer {
                tag: "test/level",
                ..
            }))
        ));
        assert!(world.resource::<PlayerIndex>().is_empty());
    }

    #[test]
    fn an_empty_envelope_loads_every_tag_as_its_default() {
        let mut world = world();
        let registry = registry(&[LEVEL, BAG, LINKS]);
        let player = restore(&mut world, &registry, &SaveEnvelope::default()).unwrap();
        assert_eq!(world.get::<Level>(player), Some(&Counter(0)));
        assert_eq!(world.get::<Links>(player), Some(&Links(Vec::new())));
        assert!(world.get::<Children>(player).is_none());
        assert_eq!(needs_save(&world, &registry, player), SaveNeed::Dirty);
    }

    #[test]
    fn a_guest_leaves_world_owner_tags_undecoded() {
        let mut world = world();
        let registry = registry(&[LEVEL, REALM]);
        let saved = envelope(&[
            ("test/level", 1, level_bytes(3)),
            ("test/realm", 1, level_bytes(8)),
        ]);
        let guest = restore_player(&mut world, &registry, UID, &saved, WorldRole::Guest).unwrap();
        assert!(world.get::<Realm>(guest).is_none());
        let preserved = &world.get::<PreservedComponents>(guest).unwrap().0;
        assert_eq!(preserved.keys().collect::<Vec<_>>(), ["test/realm"]);
        assert_eq!(needs_save(&world, &registry, guest), SaveNeed::Clean);

        let mut owner_world = test_entries::world();
        let owner =
            restore_player(&mut owner_world, &registry, UID, &saved, WorldRole::Owner).unwrap();
        assert_eq!(owner_world.get::<Realm>(owner), Some(&Counter(8)));
    }
}
