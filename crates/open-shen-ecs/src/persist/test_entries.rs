//! Small entries the persist tests share: root counters, an object bag and guid links.

use std::sync::Arc;

use open_shen_types::{Guid, Uid};

use super::*;

/// One `u32` on the root, 4 bytes little-endian; `N` keeps each scope's counter apart.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counter<const N: u8>(pub u32);

pub type Level = Counter<0>;
pub type Realm = Counter<1>;
pub type Suite = Counter<2>;
pub type Furnish = Counter<3>;

/// Count on an object the bag claims.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Item(pub u32);

/// Root component holding entity references, saved as guids.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Links(pub Vec<Entity>);

/// Root reference to one object, inserted only when its link resolves and never removed by load.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Favourite(pub Entity);

/// Entities kept outside the root's tree, as a group keeps its members.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Members(pub Vec<Entity>);

/// Attached to an object another tag claims.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tint(pub u32);

pub const LEVEL: PersistEntry = counter::<0>("test/level", PersistScope::Player);
pub const REALM: PersistEntry = counter::<1>("test/realm", PersistScope::WorldOwner);
pub const SUITE: PersistEntry = counter::<2>("test/suite", PersistScope::Group);
pub const FURNISH: PersistEntry = counter::<3>("test/furnish", PersistScope::Home);

/// `LEVEL` at schema 2; version 1 stored the level in one byte.
pub const LEVEL_V2: PersistEntry = PersistEntry {
    schema: SchemaVersion(2),
    steps: &[MigrationStep {
        from: SchemaVersion(1),
        run: widen_level,
    }],
    ..LEVEL
};

/// Per object in guid order: guid `u64`, then count `u32`, little-endian.
pub const BAG: PersistEntry = PersistEntry {
    tag: "test/bag",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: changed_on_objects::<Item>,
    save: save_bag,
    load: load_bag,
};

/// `BAG` under `WorldOwner`, so a guest leaves its claims undecoded.
pub const REALM_BAG: PersistEntry = PersistEntry {
    tag: "test/realm-bag",
    scope: PersistScope::WorldOwner,
    ..BAG
};

/// One guid `u64` little-endian, or nothing.
pub const FAVOURITE: PersistEntry = PersistEntry {
    tag: "test/favourite",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: changed_on_root::<Favourite>,
    save: save_favourite,
    load: load_favourite,
};

/// `BAG`'s layout with a tint for the count; attaches with `object`, claims nothing.
pub const TINT: PersistEntry = PersistEntry {
    tag: "test/tint",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: changed_on_objects::<Tint>,
    save: save_tint,
    load: load_tint,
};

/// A guid it links, then a guid it claims only when that link resolves; saves nothing.
pub const GIFT: PersistEntry = PersistEntry {
    tag: "test/gift",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: changed_never,
    save: save_nothing,
    load: load_gift,
};

/// Guid pairs, child then parent: mentions both with `object` and parents the child.
pub const NEST: PersistEntry = PersistEntry {
    tag: "test/nest",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: changed_never,
    save: save_nothing,
    load: load_nest,
};

/// Like `NEST`, with a non-object entity between each child and its parent.
pub const DEEP_NEST: PersistEntry = PersistEntry {
    tag: "test/deep-nest",
    load: load_deep_nest,
    ..NEST
};

/// How many `Members` hold an `Item`, 4 bytes little-endian; loads nothing.
pub const CROWD: PersistEntry = PersistEntry {
    tag: "test/crowd",
    scope: PersistScope::Group,
    schema: SchemaVersion(1),
    steps: &[],
    changed: changed_on_members,
    save: save_crowd,
    load: load_nothing,
};

/// `CROWD` that skips asking about its members while the root has no `Members`.
pub const SHY_CROWD: PersistEntry = PersistEntry {
    changed: changed_on_members_if_any,
    ..CROWD
};

pub const LINKS: PersistEntry = links("test/links");
/// Sorts before `test/bag`, so its guids are mentioned before the bag claims them.
pub const LINKS_FIRST: PersistEntry = links("test/a-links");
/// `LINKS` whose load runs twice, linking every guid twice from the same slot.
pub const LINKS_TWICE: PersistEntry = PersistEntry {
    load: load_links_twice,
    ..LINKS
};
/// `LINKS` at schema 2, same bytes as version 1.
pub const LINKS_V2: PersistEntry = PersistEntry {
    schema: SchemaVersion(2),
    steps: &[MigrationStep {
        from: SchemaVersion(1),
        run: same_links,
    }],
    ..LINKS
};

const fn counter<const N: u8>(tag: &'static str, scope: PersistScope) -> PersistEntry {
    PersistEntry {
        tag,
        scope,
        schema: SchemaVersion(1),
        steps: &[],
        changed: changed_on_root::<Counter<N>>,
        save: save_counter::<N>,
        load: load_counter::<N>,
    }
}

const fn links(tag: &'static str) -> PersistEntry {
    PersistEntry {
        tag,
        scope: PersistScope::Player,
        schema: SchemaVersion(1),
        steps: &[],
        changed: changed_on_root::<Links>,
        save: save_links,
        load: load_links,
    }
}

fn save_counter<const N: u8>(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let value = cx.root().get::<Counter<N>>().copied().unwrap_or_default();
    out.extend_from_slice(&value.0.to_le_bytes());
    Ok(())
}

fn load_counter<const N: u8>(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let value = match bytes {
        [] => 0,
        _ => u32::from_le_bytes(
            bytes
                .try_into()
                .map_err(|_| PartError::Invalid("not 4 bytes"))?,
        ),
    };
    let root = cx.root();
    cx.world().entity_mut(root).insert(Counter::<N>(value));
    Ok(())
}

fn widen_level(bytes: &[u8]) -> Result<Vec<u8>, PartError> {
    let [level] = bytes else {
        return Err(PartError::Invalid("v1 level is one byte"));
    };
    Ok(u32::from(*level).to_le_bytes().to_vec())
}

fn save_bag(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    for (guid, object) in cx.objects() {
        if let Some(item) = object.get::<Item>() {
            out.extend_from_slice(&guid.0.to_le_bytes());
            out.extend_from_slice(&item.0.to_le_bytes());
        }
    }
    Ok(())
}

fn load_bag(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let (records, rest) = bytes.as_chunks::<12>();
    if !rest.is_empty() {
        return Err(PartError::Invalid("bag records are 12 bytes"));
    }
    for record in records {
        let (guid, count) = record.split_at(8);
        let guid = Guid(u64::from_le_bytes(guid.try_into().expect("split at 8")));
        let count = u32::from_le_bytes(count.try_into().expect("12 - 8 is 4"));
        let object = cx.claim(guid)?;
        cx.world().entity_mut(object).insert(Item(count));
    }
    Ok(())
}

fn save_tint(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    for (guid, object) in cx.objects() {
        if let Some(tint) = object.get::<Tint>() {
            out.extend_from_slice(&guid.0.to_le_bytes());
            out.extend_from_slice(&tint.0.to_le_bytes());
        }
    }
    Ok(())
}

fn load_tint(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let (records, rest) = bytes.as_chunks::<12>();
    if !rest.is_empty() {
        return Err(PartError::Invalid("tint records are 12 bytes"));
    }
    for record in records {
        let (guid, tint) = record.split_at(8);
        let guid = Guid(u64::from_le_bytes(guid.try_into().expect("split at 8")));
        let tint = u32::from_le_bytes(tint.try_into().expect("12 - 8 is 4"));
        let object = cx.object(guid)?;
        cx.world().entity_mut(object).insert(Tint(tint));
    }
    Ok(())
}

fn same_links(bytes: &[u8]) -> Result<Vec<u8>, PartError> {
    Ok(bytes.to_vec())
}

fn save_links(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let Some(links) = cx.root().get::<Links>() else {
        return Ok(());
    };
    let mut guids = Vec::with_capacity(links.0.len());
    for entity in &links.0 {
        guids.push(cx.guid_of(*entity)?);
    }
    // Ascending slots, so each guid goes back to the position it was stored at.
    for (at, guid) in cx.unresolved() {
        let index = usize::try_from(at.index).map_or(guids.len(), |i| i.min(guids.len()));
        guids.insert(index, *guid);
    }
    for guid in guids {
        out.extend_from_slice(&guid.0.to_le_bytes());
    }
    Ok(())
}

fn load_links(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let (guids, rest) = bytes.as_chunks::<8>();
    if !rest.is_empty() {
        return Err(PartError::Invalid("links are 8 bytes each"));
    }
    let mut links = Vec::new();
    for (index, guid) in (0..).zip(guids) {
        let at = LinkSlot { owner: None, index };
        if let Some(linked) = cx.link(at, Guid(u64::from_le_bytes(*guid)))? {
            links.push(linked);
        }
    }
    let root = cx.root();
    cx.world().entity_mut(root).insert(Links(links));
    Ok(())
}

fn load_links_twice(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    load_links(cx, bytes)?;
    load_links(cx, bytes)
}

fn save_favourite(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    if let Some(favourite) = cx.root().get::<Favourite>() {
        out.extend_from_slice(&cx.guid_of(favourite.0)?.0.to_le_bytes());
    } else if let Some((_, guid)) = cx.unresolved().first() {
        out.extend_from_slice(&guid.0.to_le_bytes());
    }
    Ok(())
}

fn load_favourite(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    if bytes.is_empty() {
        return Ok(());
    }
    let guid = bytes
        .try_into()
        .map_err(|_| PartError::Invalid("a favourite is 8 bytes"))?;
    if let Some(object) = cx.link(ROOT_SLOT, Guid(u64::from_le_bytes(guid)))? {
        let root = cx.root();
        cx.world().entity_mut(root).insert(Favourite(object));
    }
    Ok(())
}

const ROOT_SLOT: LinkSlot = LinkSlot {
    owner: None,
    index: 0,
};

fn changed_on_members_if_any(cx: &DirtyCx) -> bool {
    cx.save_cx().root().contains::<Members>() && changed_on_members(cx)
}

fn changed_on_members(cx: &DirtyCx) -> bool {
    let members = cx.save_cx().root().get::<Members>();
    changed_on_entities::<Item>(cx, members.map_or(&[], |members| &members.0))
}

fn save_crowd(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let members = cx
        .root()
        .get::<Members>()
        .map_or(&[][..], |members| &members.0);
    let holding = members
        .iter()
        .filter(|member| cx.world().get::<Item>(**member).is_some())
        .count();
    let holding = u32::try_from(holding).map_err(|_| PartError::Invalid("too many members"))?;
    out.extend_from_slice(&holding.to_le_bytes());
    Ok(())
}

fn load_nothing(_: &mut LoadCx, _: &[u8]) -> Result<(), PartError> {
    Ok(())
}

fn changed_never(_: &DirtyCx) -> bool {
    false
}

fn save_nothing(_: &SaveCx, _: &mut Vec<u8>) -> Result<(), PartError> {
    Ok(())
}

fn load_gift(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let ([link, gift], []) = bytes.as_chunks::<8>() else {
        return Err(PartError::Invalid("a gift is two guids"));
    };
    if cx
        .link(ROOT_SLOT, Guid(u64::from_le_bytes(*link)))?
        .is_some()
    {
        cx.claim(Guid(u64::from_le_bytes(*gift)))?;
    }
    Ok(())
}

fn load_nest(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let (guids, []) = bytes.as_chunks::<8>() else {
        return Err(PartError::Invalid("guids are 8 bytes each"));
    };
    let (pairs, []) = guids.as_chunks::<2>() else {
        return Err(PartError::Invalid("a nest is guid pairs"));
    };
    for [child, parent] in pairs {
        let child = cx.object(Guid(u64::from_le_bytes(*child)))?;
        let parent = cx.object(Guid(u64::from_le_bytes(*parent)))?;
        cx.world().entity_mut(child).insert(ChildOf(parent));
    }
    Ok(())
}

fn load_deep_nest(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let (guids, []) = bytes.as_chunks::<8>() else {
        return Err(PartError::Invalid("guids are 8 bytes each"));
    };
    let (pairs, []) = guids.as_chunks::<2>() else {
        return Err(PartError::Invalid("a nest is guid pairs"));
    };
    for [child, parent] in pairs {
        let child = cx.object(Guid(u64::from_le_bytes(*child)))?;
        let parent = cx.object(Guid(u64::from_le_bytes(*parent)))?;
        let helper = cx.world().spawn(ChildOf(parent)).id();
        cx.world().entity_mut(child).insert(ChildOf(helper));
    }
    Ok(())
}

pub const UID: Uid = Uid(10001);

pub fn guid(seq: u32) -> Guid {
    Guid::new(UID, seq)
}

pub fn world() -> World {
    let mut world = World::new();
    world.init_resource::<PlayerIndex>();
    world.init_resource::<GuidIndex>();
    world
}

pub fn registry(entries: &[PersistEntry]) -> PersistRegistry {
    PersistRegistry::new(entries.to_vec()).expect("test entries are valid")
}

pub fn level_bytes(level: u32) -> Vec<u8> {
    level.to_le_bytes().to_vec()
}

pub fn bag_bytes(items: &[(u32, u32)]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for (seq, count) in items {
        bytes.extend_from_slice(&guid(*seq).0.to_le_bytes());
        bytes.extend_from_slice(&count.to_le_bytes());
    }
    bytes
}

pub fn links_bytes(seqs: &[u32]) -> Vec<u8> {
    seqs.iter()
        .flat_map(|seq| guid(*seq).0.to_le_bytes())
        .collect()
}

pub fn envelope(parts: &[(&str, u16, Vec<u8>)]) -> SaveEnvelope {
    let mut envelope = SaveEnvelope::default();
    for (tag, schema, data) in parts {
        envelope.components.insert(
            (*tag).to_owned(),
            StoredBlob {
                schema: SchemaVersion(*schema),
                data: Arc::from(data.as_slice()),
            },
        );
    }
    envelope
}

/// Level 5, items 1 and 2 in the bag, links to 2 then 1, and a tag nothing registers.
pub fn full_envelope() -> SaveEnvelope {
    envelope(&[
        ("test/level", 1, level_bytes(5)),
        ("test/bag", 1, bag_bytes(&[(1, 10), (2, 20)])),
        ("test/links", 1, links_bytes(&[2, 1])),
        ("newer-crate/unknown", 3, b"opaque".to_vec()),
    ])
}

pub fn entity_count(world: &mut World) -> usize {
    world.query::<Entity>().iter(world).count()
}
