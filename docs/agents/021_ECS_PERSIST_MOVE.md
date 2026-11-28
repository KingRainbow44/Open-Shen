# Human - ECS Persistence and Moves

"Own schema, modelled on official"

"Blob per player. Support SQLite, Postgres, MySQL, MongoDB. The other databases can be later. At
the very least SQLite and Postgres. Make sure that it supports all kinds of databases in the future
(unless NoSQL comes with too many problems)."

"Official transfer"

"One entity, components from both sides"

"bevy_ecs, pinned subset"

---

# Agent - ECS Persistence and Moves

## Scope

Builds the registry half of `crates/open-shen-ecs/src/persist/`: the `PersistEntry` a crate
registers for each tag it owns (save, load and change functions over a root entity and the
objects it owns), the in-memory envelope, dirty tracking from change detection with a per-tag byte
cache, restoring a root from an envelope with entity reference fix-up, and moving a player tree
(player entity, avatars, items, everything it owns) out of one `World` and into another.

This plan also defines the in-memory persistence vocabulary every crate uses: `PersistScope`, the
tag check (`tag.rs`), and `SchemaVersion`, `MigrationStep`, `migrate`, `MigrateError`
(`migrate.rs`). 015_SAVE_FORMAT owns the bytes on disk, the tag grammar and `RETIRED_TAGS` (in the
game binary). Also left to other plans: the envelope `.proto` and the sealed blob (015, 010, 014);
save cadence, save-wait cache, logout (031_GAME_LOGIN_SAVE); the transfer flow that calls the move
functions (033_GAME_COOP_TRANSFER); when block and home roots are saved (046_WORLD_GROUP,
052_WORLD_HOME); each tag's own payload (the plan of the crate that owns it).

## Depends on

- 015_SAVE_FORMAT: the tag grammar `<crate>/<component>` and the rules: unknown tags are kept in
  `PreservedComponents` and written back; a known tag with no part loads as its default; stored
  newer than current refuses the load; migrated data is written only by the next ordinary save;
  `WorldOwner` components stay raw while the player is a guest.
- 020_ECS_CORE: `PlayerUid`, `ObjectGuid`, `PlayerIndex`, `GuidIndex`, `ids::spawn_player`,
  `ids::spawn_object`, `Registrar::persist`, `Registry`, `PlayerPhase`.
- 003_TYPES: `Uid`, `Guid`.
- 006_PROTOBUF_RUNTIME: `open_shen_protobuf::DecodeError`, for the payloads 015 makes protobuf.
- `bevy_ecs` 0.20.1: `EntityRef::get_change_ticks`, `ComponentTicks::is_changed`,
  `World::change_tick`, `World::read_change_tick`, `World::increment_change_tick`, recursive
  `EntityWorldMut::despawn` over `Children`, `EntityRef::archetype`, `Archetypes::get`,
  `Archetype::contains`, `World::component_id` (verified in the 0.20.1 source).

## Design

### Module layout

```
crates/open-shen-ecs/src/persist/
  mod.rs        PersistEntry, PersistRegistry, PersistRegistryError, PersistError, PartError
  tag.rs        PersistScope, check_tag (015's grammar)
  migrate.rs    SchemaVersion, MigrationStep, migrate, MigrateError
  envelope.rs   SaveEnvelope, StoredBlob, PreservedComponents
  save.rs       SaveCx, DirtyCx, SaveCursor, changed_on_root, changed_on_objects,
                changed_on_entities, needs_save, snapshot, mark_dirty
  load.rs       LoadCx, WorldRole, restore_player, restore_into
  moving.rs     extract_player
```

### Entries

015 stores one blob per tag, and collections (avatars, weapons, relics) as one blob per owning crate
keyed by guid. So an entry is not one bevy component: it saves and loads whatever its crate keeps
under that tag, on the root and on the objects the root owns. It is a plain value, like `Plugin`
(agent; no trait needed, every entry is a `const`).

```rust
#[derive(Clone, Copy)]
pub struct PersistEntry {
    /// 015's grammar, `"<crate>/<component>"`; never changes once released.
    pub tag: &'static str,
    pub scope: PersistScope,
    pub schema: SchemaVersion,
    pub steps: &'static [MigrationStep],
    /// True when anything this entry writes changed since the last snapshot.
    pub changed: fn(&DirtyCx) -> bool,
    pub save: fn(&SaveCx, &mut Vec<u8>) -> Result<(), PartError>,
    /// Empty bytes without a blob; reruns on a fresh root when a link dangles (step 5).
    pub load: fn(&mut LoadCx, &[u8]) -> Result<(), PartError>,
}

// in player-core, for example
pub const AVATAR_ROSTER: PersistEntry = PersistEntry {
    tag: "player-core/avatars",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_objects::<AvatarCore>(cx) || changed_on_objects::<AvatarEquip>(cx),
    save: save_roster,
    load: load_roster,
};

#[derive(Debug, thiserror::Error)]
pub enum PartError {
    #[error("decode: {0}")]
    Decode(#[from] open_shen_protobuf::DecodeError),
    #[error("guid {0} is not owned by this root")]
    ForeignObject(Guid),
    #[error("{0} has no saved identity")]
    Unsaved(Entity),
    #[error("invalid: {0}")]
    Invalid(&'static str),
}
```

```rust
/// Which root a tag is saved under.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PersistScope {
    Player,       // every player, owner or guest
    WorldOwner,   // decoded only while the player owns the world it is in
    Group,        // a group root of a block (046)
    Home,         // a home root (052)
}

/// A part's payload version; the first is 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SchemaVersion(pub u16);

/// Upgrades a payload from `from` to `from + 1`.
#[derive(Clone, Copy)]
pub struct MigrationStep {
    pub from: SchemaVersion,
    pub run: fn(&[u8]) -> Result<Vec<u8>, PartError>,
}

/// Runs `entry.steps` from `stored` up to `entry.schema`; borrows when nothing ran.
pub fn migrate<'a>(entry: &PersistEntry, stored: SchemaVersion, bytes: &'a [u8])
    -> Result<Cow<'a, [u8]>, MigrateError>;

#[derive(Debug, thiserror::Error)]
pub enum MigrateError {
    #[error("{tag}: stored schema {stored:?} is newer than {current:?}")]
    Newer { tag: &'static str, stored: SchemaVersion, current: SchemaVersion },
    #[error("{tag}: schema {current:?} needs {expected} steps, has {found}")]
    StepCount { tag: &'static str, current: SchemaVersion, expected: usize, found: usize },
    #[error("{tag}: step {expected:?} upgrades from {found:?}")]
    StepOrder { tag: &'static str, expected: SchemaVersion, found: SchemaVersion },
    #[error("{tag}: schema version 0 is reserved")]
    ZeroVersion { tag: &'static str },
    #[error("{tag}: step from {from:?}: {source}")]
    Step { tag: &'static str, from: SchemaVersion, source: PartError },
}
```

`steps` holds exactly `schema.0 - 1` entries, `from` = 1, 2, ... in order; `finish` checks it
(`StepCount`, `StepOrder`, `ZeroVersion`). `check_tag` validates 015's grammar.

`Registrar::persist(entry)` (020) adds it. Rules (agent):

- One entry per tag; a crate registers only tags whose `scope` is a scope it owns state in.
- `load` writes only its own crate's components. Anything derived from several tags (the shared
  seam components of 020) is built in a `PlayerPhase::Spawned` hook, after every tag is loaded.
- `save` never writes an `Entity`; it writes guids through `SaveCx::guid_of`.
- `load` stores a reference to another object only through `LoadCx::link`, never through
  `object` or `claim`, so a reference to an object no tag claims is dropped (step 5). `object`
  stays for a tag that only attaches components to an object another tag claims (042).
- Every `link` caller names the `LinkSlot` the reference sits in (the guid of the object holding
  it, `None` on the root, and an index of the tag's own, such as an equip slot), and its `save`
  writes each guid `SaveCx::unresolved` gives back into that slot: links that gave `None` while a
  part not loaded this session may own the object (step 7, human). A save that fills the slot
  with a live reference, or no longer has its owner, leaves the guid out (agent).
- Every `load` may run twice: when a link dangles, step 5 restarts the whole restore on a fresh
  root (human). A `load` therefore writes nothing outside the root and its objects, since the
  restart throws away only the first root's tree, and must claim the same objects whatever
  `link` returns. A link that still dangles after the one restart breaks this rule: it is
  treated as gone, the `warn!` names the linking tag, and the plugin author fixes that `load`
  (step 5, human).
- `PersistEntry` and the `SaveCx`, `DirtyCx` and `LoadCx` methods are part of the plugin contract
  that 020 versions as `PLUGIN_API`. The number stays 1 (human): 022's first plugin API entry, at
  the facade's first commit, describes the contract as it stands then, `link`, the step 5
  restart, `SaveCx::unresolved` and `changed_on_entities` included. Breaking changes after that
  entry bump it. `PersistError` and `Registry` are not in 020's list, so `LeaveAborted` is outside
  the contract.

```rust
pub struct PersistRegistry { entries: Vec<PersistEntry>, by_tag: HashMap<&'static str, usize> }

impl PersistRegistry {
    pub fn get(&self, tag: &str) -> Option<&PersistEntry>;
    /// Entries of `scope` in byte order of the tag string.
    pub fn in_scope(&self, scope: PersistScope) -> impl Iterator<Item = &PersistEntry>;
}

#[derive(Debug, thiserror::Error)]
pub enum PersistRegistryError {
    #[error("{0} is registered twice")]
    DuplicateTag(&'static str),
    #[error("{0} is not <crate>/<component> (015)")]
    BadTag(&'static str),
    #[error(transparent)]
    Migrations(#[from] MigrateError),   // StepCount, StepOrder, ZeroVersion; checked at finish
}
```

`finish` checks every tag's grammar and uniqueness and every entry's steps, so a bad tag or a
step-count mismatch stops the server before it accepts a login.

### The save envelope

```rust
/// One root's parts, keyed by tag string; 015 maps it to `PlayerData` and back.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SaveEnvelope { pub components: BTreeMap<String, StoredBlob> }

#[derive(Clone, Debug, PartialEq)]
pub struct StoredBlob { pub schema: SchemaVersion, pub data: Arc<[u8]> }

/// Blobs this server does not decode: unknown tags, and `WorldOwner` tags while a guest.
#[derive(Component, Clone, Debug, Default)]
pub struct PreservedComponents(pub BTreeMap<String, StoredBlob>);
```

Keys are the tag strings, so an unknown tag from a newer binary survives in
`PreservedComponents`. "Tag order" everywhere means byte order of the string. The envelope
`format` field and its steps are 015's and run before this plan sees a `SaveEnvelope`.

### The tree

A root is a player entity (`Player` and `WorldOwner` scopes), a group entity (`Group`) or a home
root (`Home`). Its objects are every descendant over `Children` carrying `ObjectGuid`; a child
without one (a weapon gadget) is skipped with its subtree. Direct `Children` access ignores query
filters, so `Disabled` objects are included. Objects are visited in ascending guid order.

### Saving and dirty tracking (`save.rs`)

```rust
pub struct SaveCx<'w> {
    world: &'w World,
    root: Entity,
    objects: &'w [(Guid, Entity)],
    unresolved: &'w [(LinkSlot, Guid)],   // this tag's, from cursor.unresolved
    gone: &'w HashMap<Entity, Guid>,      // cursor.gone
}
impl<'w> SaveCx<'w> {
    pub fn world(&self) -> &'w World;
    pub fn root(&self) -> EntityRef<'w>;
    pub fn objects(&self) -> impl Iterator<Item = (Guid, EntityRef<'w>)> + '_;
    /// Also the guid of a link that dangled again after the restart, so its save does not fail.
    pub fn guid_of(&self, entity: Entity) -> Result<Guid, PartError>;
    /// By slot: guids this tag's `link` gave `None` while a part not loaded may own them.
    pub fn unresolved(&self) -> &'w [(LinkSlot, Guid)];
}

pub struct DirtyCx<'w> {
    save: SaveCx<'w>,
    last: Tick,
    now: Tick,
    membership_changed: bool,
    root_archetype: ArchetypeId,          // cursor.root_archetype
    members: &'w [(Guid, ArchetypeId)],   // cursor.members
    outside: &'w OutsideLists,            // cursor.outside
    tag: Cell<&'static str>,              // the entry whose `changed` runs
    asked: RefCell<HashMap<(&'static str, TypeId), Vec<Entity>>>,
}
impl<'w> DirtyCx<'w> {
    pub fn save_cx(&self) -> &SaveCx<'w>;
    pub fn last(&self) -> Tick;
    pub fn now(&self) -> Tick;
    /// An object joined or left the tree since the last snapshot.
    pub fn membership_changed(&self) -> bool;
}

/// `C` on the root was added, changed or removed.
pub fn changed_on_root<C: Component>(cx: &DirtyCx) -> bool;
/// `C` on any object was added, changed or removed, or an object joined or left.
pub fn changed_on_objects<C: Component>(cx: &DirtyCx) -> bool;
/// `C` on `entities` (outside the tree) changed, or the list did; whole list, never skipped.
pub fn changed_on_entities<C: Component>(cx: &DirtyCx, entities: &[Entity]) -> bool;

/// Per tag and component, each entity asked about and its archetype at the last snapshot.
type OutsideLists = HashMap<(&'static str, TypeId), Vec<(Entity, Option<ArchetypeId>)>>;

/// Runtime only: scopes, last snapshot tick, blobs, and the root's and each object's archetype.
#[derive(Component)]
pub struct SaveCursor {
    scopes: &'static [PersistScope],
    last: Tick,
    cache: BTreeMap<&'static str, StoredBlob>,
    /// Restore step 7: per tag, each slot whose `link` gave `None` while a part was not loaded.
    unresolved: BTreeMap<&'static str, Vec<(LinkSlot, Guid)>>,
    /// Restore step 5: each linked object despawned after the restart, with its guid.
    gone: HashMap<Entity, Guid>,
    root_archetype: ArchetypeId,
    members: Vec<(Guid, ArchetypeId)>,
    outside: OutsideLists,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveNeed { Clean, Dirty }

#[derive(Debug)]
pub struct SaveOutcome { pub envelope: SaveEnvelope, pub encoded: u32, pub reused: u32 }

pub fn needs_save(world: &World, registry: &PersistRegistry, root: Entity) -> SaveNeed;
pub fn snapshot(world: &mut World, registry: &PersistRegistry, root: Entity)
    -> Result<SaveOutcome, PersistError>;
/// After a save dbgate never acknowledged: drops the cache so the next `needs_save` is `Dirty`.
pub fn mark_dirty(world: &mut World, root: Entity);
```

`scopes` is set when the root is restored: a player owner `[Player, WorldOwner]`, a guest
`[Player]`, a group root `[Group]`, a home root `[Home]`. `snapshot` on a root without a cursor is
`PersistError::NoCursor`; `needs_save` calls such a root `Dirty`, so the bug surfaces in
`snapshot`.

`snapshot`:

1. `now = world.change_tick()`. Collect objects; `membership_changed` is true when their guids
   differ from the guids in `cursor.members`.
2. For each entry of `cursor.scopes`, in tag order: run `changed` (always, so
   `changed_on_entities` records its lists), reuse the cached blob if present and `changed` is
   false, else `save` into a new buffer at `entry.schema`, with `SaveCx::unresolved` set to the
   tag's slots and guids.
3. Add every `PreservedComponents` blob unchanged.
4. Replace `cursor.cache` with the registered blobs just written, `cursor.members` with each
   object's guid and current archetype and `cursor.root_archetype` with the root's. Each list
   `changed_on_entities` was asked this snapshot replaces its old one in `cursor.outside`, with
   every entity's archetype re-read; a list not asked keeps its old record untouched (agent), so
   a `changed` that returned `false` without asking loses no pending removal, and one skipped by
   a true `||` term costs at most one extra encode next time. Then
   `world.increment_change_tick()` and `cursor.last = now`.

Step 4 is what keeps the tick comparison exact. Verified against `Tick::is_newer_than` in 0.20.1:
a stamp counts as changed only when strictly newer than `last`. A change before the snapshot is
stamped at most `now` and is inside it; a change after it is stamped `now + 1` or later (systems
take a fresh tick when they run), so the next snapshot sees it.

`needs_save` does steps 1 and 2 without encoding: `Dirty` as soon as any entry's `changed` is
true or a cached tag is missing. 031 calls it on its save timer, and `mark_dirty`
after a failed save, which empties the cache so every tag counts as missing. A stamp
older than bevy's `MAX_CHANGE_AGE` is clamped, and so is `SaveCursor.last`, by
`clamp_save_cursors` in the tick schedule (bevy clamps only its own ticks), so a very long idle
player is at worst encoded once more than needed; the comparison only ever errs towards saving.

A removed component leaves no tick, yet removing a saved component marks its tag dirty (human).
The cursor keeps the `ArchetypeId` of the root and of each object at the last snapshot or restore;
bevy never frees an archetype, so `changed_on_*::<C>` also reports `C` when that old archetype
holds it and the entity now lacks it (agent). A component removed and added back between two
snapshots carries a fresh added tick and is seen as changed. `DirtyCx` exposes no archetypes, so
a hand-written `changed` over entities outside the root's tree (048's member gadgets, through
046's `GroupMembers`) calls `changed_on_entities` (human): it records the entities it is asked
about under the running tag and `C`, and snapshot step 4 keeps their archetypes in
`cursor.outside`. No `PersistEntry` function lists them and `PLUGIN_API` is unchanged (human). A
list with no record yet (the first ask after a restore) counts as changed, and an entity that
left the list is seen only because the caller passes the whole list in one call; a listed entity
despawned since the snapshot counts as changed. A `changed` asks every list on every call, never
behind `||`, `&&` or an early return: a skipped ask keeps the old record, so it is safe, but the
next ask compares against an older snapshot and may encode once more than needed.

Membership changes make every `changed_on_objects` entry dirty (agent): a despawned object leaves
no tick behind, and obtaining or losing a weapon is rare enough that re-encoding the collection
blobs is cheap.

A collection tag (all avatars, all weapons) is one blob and is re-encoded whole when one element
changes (human). The cursor cache already skips every unchanged tag, and splitting a large
collection later is a schema step in its owning crate (new tags plus a migration step), not a
change to the envelope format. The encode cost is measured once 055 holds real inventories (task
below).

### Restoring (`load.rs`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorldRole { Owner, Guest }

pub struct LoadCx<'w> {
    world: &'w mut World,
    root: Entity,
    uid: Option<Uid>,
    objects: HashMap<Guid, (Entity, &'static str)>,  // with the tag that mentioned it first
    claimed: HashSet<Guid>,
    linked: HashMap<Guid, &'static str>,             // with the tag that linked it first
    gone: HashSet<Guid>,                             // left unclaimed by the first pass
    dropped: BTreeSet<(&'static str, LinkSlot, Guid)>, // each link that gave `None`, deduplicated
}
impl LoadCx<'_> {
    pub fn uid(&self) -> Option<Uid>;
    pub fn root(&self) -> Entity;
    pub fn world(&mut self) -> &mut World;
    /// The entity for `guid` under this root, spawned on first mention by any tag.
    pub fn object(&mut self, guid: Guid) -> Result<Entity, PartError>;
    /// Same, and records that this tag defines the object; unclaimed ones are dropped or disabled.
    pub fn claim(&mut self, guid: Guid) -> Result<Entity, PartError>;
    /// A stored reference: `object`, or `None` after a restart for a guid no tag claimed.
    pub fn link(&mut self, at: LinkSlot, guid: Guid) -> Result<Option<Entity>, PartError>;
}

/// Where a stored reference sits: the object holding it (`None` for the root), then a slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LinkSlot { pub owner: Option<Guid>, pub index: u32 }

pub fn restore_player(
    world: &mut World,
    registry: &PersistRegistry,
    uid: Uid,
    envelope: &SaveEnvelope,
    role: WorldRole,
) -> Result<Entity, PersistError>;

/// Group and home roots: the root already exists, there is no uid and no role; inserts the cursor.
pub fn restore_into(world: &mut World, registry: &PersistRegistry, root: Entity,
    scope: PersistScope, envelope: &SaveEnvelope) -> Result<(), PersistError>;

#[derive(Debug, thiserror::Error)]
pub enum PersistError {
    #[error("uid {0} is already in this world")]
    AlreadyOnline(Uid),
    #[error("no player {0} in this world")]
    NoSuchPlayer(Uid),
    #[error(transparent)]
    Migrate(#[from] MigrateError),
    #[error("{tag}: {source}")]
    Part { tag: &'static str, source: PartError },
    #[error("{0:?} has no SaveCursor; it was never restored")]
    NoCursor(Entity),
    #[error("{0:?} roots are restored with restore_player")]
    PlayerScope(PersistScope),
    #[error("{0:?} already has a SaveCursor")]
    AlreadyRestored(Entity),
    #[error(transparent)]
    Id(#[from] IdError),
    #[error("{player:?} stays in the world after its Leaving hooks: {source}")]
    LeaveAborted { player: Entity, source: Box<PersistError> },
}
```

`restore_player` is atomic: it returns the player entity with every tag loaded, or leaves the world
as it was.

1. The uid must not be in `PlayerIndex` (`AlreadyOnline`). `ids::spawn_player(uid)`.
2. For each registered entry of scope `Player`, and of `WorldOwner` when `role` is `Owner`, in
   tag order: with a blob, run `migrate` from its schema to `entry.schema` (`Newer` refuses the
   load), then `load` the result; without one, `load` empty bytes.
3. Every other blob (unregistered tag, or `WorldOwner` as a guest) goes into
   `PreservedComponents` on the root unchanged.
4. Objects are spawned on first mention by `object`, `claim` or `link` with
   `ids::spawn_object(root, guid)`, so they are `ChildOf(root)` and the order of tags never
   matters. This is the entity reference fix-up: a tag that refers to another object (an
   avatar's equipped weapon) links its guid and gets the entity, whichever tag created it.
5. After the last tag, if any tag linked an object no tag claimed, the restore restarts once
   (human): the root is despawned with its tree, a fresh root is spawned, and every tag loads
   again from the same bytes, with `link` giving `None` for each guid the first pass left
   unclaimed. No `load` ever sees what an earlier run wrote. Then objects nobody claims (only
   `object` mentioned them) are despawned with a `warn!` naming tag and guid (a world-combat state
   entry for an avatar the roster no longer has), and each dropped link gets a `warn!` naming the
   tag that linked it. Claims count only from the tags loaded for these scopes. While a part of
   the envelope is not loaded this session (any preserved blob, as in step 7), that part may claim
   such an object: it stays spawned under the root but `Disabled`, with a `warn!` naming tag and
   guid, so the tag that attached to it saves it as usual and nothing is lost (human). Once the
   claiming part loads (the player back in its own world), the object loads whole and enabled.
   There is one restart only (human). A link that dangles again after it (a `load` that claims
   only when a link resolves) breaks the claim rule above: the object is despawned with a `warn!`
   naming the linking tag, even while a part is not loaded, and the plugin author fixes that
   `load`. Objects a `load` parented under it, directly or through non-object entities, are
   moved back under the root (`ChildOf(root)`) before it is despawned, and then follow the rules
   above as any other object: kept when claimed, `Disabled` while their part is not loaded, and
   saved as usual (human). Each such linked object goes into `cursor.gone`, so
   `SaveCx::guid_of` still gives
   the guid the stale link holds and the save does not fail; the stale `Entity` stays in the
   linking tag's component, and every later login restarts and warns the same way until the
   `load` is fixed. An object only `object` mentioned is not in `gone`, so a reference to one
   that was despawned still fails its save with `Unsaved` (agent). Only player roots hold
   objects, so `restore_into` never restarts.
6. On any error, despawn the root (its objects go with it) and return the error with its tag.
7. Insert `SaveCursor { scopes, members, cache, unresolved, gone, root_archetype, outside }`
   (scopes from `role`, `outside` empty). A tag whose `link` gave `None` stays out of the cache,
   so the next save re-encodes it without the reference, unless a part of the envelope is not
   loaded this session (a `WorldOwner` blob while a guest, a tag this build does not register):
   that part may own the object, so each `(LinkSlot, guid)` goes into `unresolved` under the
   tag, once however often `link` asked, ordered by slot; every save of the tag writes them back
   into their slots through `SaveCx::unresolved` (human). Nothing is pinned: the tag saves this
   session's changes like any other, roster claims included. Any preserved blob counts, since
   which part owns a guid is unknown until that part loads (agent). The cache holds the blobs
   that loaded without migration, byte for byte; then `increment_change_tick` and set `last`. An
   unchanged fresh load is `Clean`, unless an entry calls `changed_on_entities`: its lists have
   no record until the first snapshot, so that entry counts as changed once. A migrated tag is
   re-encoded by the next save, as 015 requires.

First login is `restore_player` with an empty envelope: every entry loads its defaults, then 031
runs the `FirstLogin` hooks.

`restore_into` runs steps 2 to 7 for the entries of `scope` on the existing root, with
`scopes = [scope]`, and on error despawns only the objects it spawned. It refuses `Player` and
`WorldOwner` (`PlayerScope`) and a root that already has a `SaveCursor` (`AlreadyRestored`)
before loading anything (human). It builds no objects: `ids::spawn_object` takes only player
roots and stays that way (human), since 046 keeps members off `ChildOf`, 048 saves gadgets by
config id and 052 furniture by its own guid, so `LoadCx::object` on a group or home root is
`PartError::Invalid`.

### Moving a player (`moving.rs`)

```rust
pub fn extract_player(world: &mut World, registry: &PersistRegistry, uid: Uid)
    -> Result<SaveEnvelope, PersistError>;
```

`snapshot` of the player, then a recursive despawn. The index hooks drop the `PlayerIndex` and
`GuidIndex` entries; timers owned by the tree stop because their owners are gone (020). A guest's
`WorldOwner` blobs come back out of `PreservedComponents` untouched.

The same call serves logout and transfer. The human's transfer saves the guest and loads it again,
so a move is: extract on the source, the envelope through 031's save path (and its save-wait cache
when both world tasks are in one process), `restore_player` on the target with `WorldRole::Guest`
or `Owner`. There is no in-memory shortcut that skips the save, so in-process and cross-server
moves are one code path.

`Registry` (020) wraps the calls with lifecycle hooks; the runtime uses only these:

```rust
impl Registry {
    /// Then `PlayerPhase::Spawned` hooks.
    pub fn restore_player(&self, world: &mut World, uid: Uid, envelope: &SaveEnvelope,
        role: WorldRole) -> Result<Entity, PersistError>;
    pub fn snapshot_player(&self, world: &mut World, player: Entity)
        -> Result<SaveOutcome, PersistError>;
    /// `PlayerPhase::Leaving` hooks first; a failure is `LeaveAborted` if the player still exists.
    pub fn extract_player(&self, world: &mut World, uid: Uid) -> Result<SaveEnvelope, PersistError>;
}
```

A snapshot that fails after the `Leaving` hooks ran aborts the move: the player stays in the
world and `Registry::extract_player` returns `PersistError::LeaveAborted { player, source }`
(human). That variant is the hook point: the caller (031's `leave_world`, under 030's runtime)
re-enters `player` through the runtime's normal scene entry path (041), never by running the
`Spawned` hooks again, which would schedule 020's saved timers twice and push 054's daily reset
outside 031's silent stage. A `Leaving` hook that despawned the player leaves nothing to
re-enter, so that failure comes back unwrapped (agent). `persist::extract_player` runs no hooks
and returns the snapshot error unwrapped.

What a move carries and what it rebuilds:

- Registered tags move as blobs and come back through `load`.
- `Entity` values inside saved state move as guids and come back through `LoadCx::link`.
- Shared seam components (020) do not move; the writer's `Spawned` hook rebuilds them.
- World-side runtime state (abilities, scene presence, weapon gadget) does not move; world crates'
  `Spawned` hooks and scene entry (041) rebuild it.
- Timers do not move; the owner's `Spawned` hook schedules them again from end times in its blob.
- Pending signals and the outbox do not move; the runtime settles and flushes before extracting
  (030).
- A guest's own-world state moves as preserved `WorldOwner` blobs and is decoded again only in a
  world the player owns.

## Persistence

This plan is the mechanism. Saved per player: one `StoredBlob` per registered tag of the player's
scopes, plus preserved blobs. Not saved: `SaveCursor`, shared seam components, components no
entry writes. The wire format and the tag grammar are 015_SAVE_FORMAT's; scopes, schema versions
and migration steps are defined here.

## Events and intents

None.

## Packets

None.

## Data

None.

## Tests

Unit tests use small test entries defined in the test module: a root tag (`Level`), a collection
tag that claims objects (`Bag`), a tag that refers to objects by guid (`Links`), and a group
tag over entities outside the tree (`Crowd`):

- `mod.rs`: `registering_a_tag_twice_fails_finish`, `finish_reports_a_step_count_mismatch`,
  `finish_rejects_a_tag_outside_the_grammar`, `entries_in_scope_come_in_tag_byte_order`.
- `migrate.rs`: `migrate_runs_every_step_from_the_stored_version`,
  `migrate_borrows_when_the_stored_version_is_current`, `a_newer_stored_version_is_refused`.
- `save.rs`: `a_restored_player_snapshots_to_an_equal_envelope`,
  `a_freshly_restored_player_needs_no_save`, `changing_a_saved_component_makes_the_player_dirty`,
  `a_second_snapshot_without_changes_reuses_every_blob`,
  `despawning_an_owned_object_makes_collection_tags_dirty`,
  `a_change_right_after_a_snapshot_is_seen_by_the_next_one`,
  `a_change_made_by_a_schedule_system_is_seen`, `disabled_owned_objects_are_still_saved`,
  `children_without_a_guid_are_skipped`, `objects_are_saved_in_ascending_guid_order`,
  `a_root_marked_dirty_after_a_failed_save_needs_save`,
  `a_group_root_restored_with_restore_into_snapshots_only_group_tags`,
  `a_home_root_needs_no_save_right_after_restore`, `snapshot_of_a_root_without_a_cursor_fails`,
  `removing_a_saved_root_component_makes_the_player_dirty`,
  `removing_a_saved_object_component_makes_collection_tags_dirty`,
  `removing_a_component_from_an_outside_entity_makes_its_tag_dirty`,
  `an_outside_entity_leaving_the_list_makes_its_tag_dirty`,
  `a_list_not_asked_keeps_its_pending_removal`.
- `load.rs`: `entity_references_are_remapped_whichever_tag_loads_first`,
  `objects_nobody_claims_are_despawned`, `a_link_to_an_object_nobody_claims_is_cleared_at_load`,
  `a_dangling_link_restarts_the_restore_on_a_fresh_root`,
  `a_link_a_part_not_loaded_may_own_is_written_back_by_save`,
  `a_link_loaded_twice_from_one_slot_is_written_back_once`,
  `an_object_only_attached_to_leaves_no_guid_for_a_stale_reference`,
  `an_object_a_part_not_loaded_may_claim_stays_disabled_and_keeps_its_data`,
  `a_guest_disabled_object_is_whole_again_once_its_owner_part_loads`,
  `a_guest_with_an_unresolved_link_still_saves_its_changes`,
  `a_link_that_dangles_again_after_the_restart_is_treated_as_gone`,
  `a_link_that_dangles_again_is_gone_even_while_a_part_is_not_loaded`,
  `an_object_nested_under_a_gone_one_moves_back_under_the_root_and_saves`,
  `an_object_nested_under_a_gone_one_stays_disabled_under_the_root_while_a_part_is_not_loaded`,
  `an_object_under_a_gone_ones_non_object_child_moves_back_under_the_root`,
  `a_migrated_tag_writes_its_unresolved_links_at_its_current_schema`,
  `a_failed_load_leaves_no_entities_behind`, `restore_into_refuses_player_scopes`,
  `restore_into_refuses_a_root_restored_before`,
  `restoring_a_uid_already_online_fails`, `a_migrated_tag_is_reencoded_at_the_first_save`,
  `an_empty_envelope_loads_every_tag_as_its_default`.
- `moving.rs`: `extract_removes_the_whole_tree_and_its_index_entries`,
  `a_player_moved_between_two_worlds_keeps_its_links`,
  `a_guest_keeps_its_world_owner_blobs_byte_for_byte_across_a_move`,
  `timers_owned_by_an_extracted_player_never_fire`.
- 020's `plugin.rs` wrappers: `spawned_hooks_run_after_every_tag_is_loaded`,
  `changes_made_by_spawned_hooks_are_saved`, `leaving_hooks_run_before_the_extract_snapshot`,
  `a_failed_extract_snapshot_keeps_the_player`,
  `a_leaving_hook_that_despawns_the_player_is_not_leave_aborted`.

In-game checks live in `docs/CATALOGUE.md` (14.14 Game engine core: ECS, signals, timers and
persistence) under the feature each proves: PLT-151 (an equip change across a relog), PLT-153
(a guest's weapon across a co-op visit).

## References

- hk4e-sources: `gameserver/src/player/player.cpp` (`Player::fromBin`, `toBin`, one sub-message per
  component), `gameserver/src/player/player_mgr.cpp` (`SavePlayerQueue`, `PlayerSaveWaitData`),
  `gameserver/src/player/avatar/avatar.cpp` (one avatar bin read and written by several
  components), `gameserver/src/misc/comp_base.h` (`fromBin` and `toBin` per component base),
  `gameserver/src/player/block_data.cpp` (only dirty blocks are saved).
- Grasscutter: `src/main/java/emu/grasscutter/game/player/Player.java` and
  `src/main/java/emu/grasscutter/database/DatabaseHelper.java` (whole-document saves; the
  per-collection split is what not to copy).
- Starlight: `Source/Starlight.DbGate/Models/Player.cs` (model to wire conversion per type).
- `bevy_ecs` 0.20.1 source: `change_detection/tick.rs` (`Tick::is_newer_than`, `ComponentTicks`),
  `change_detection/mod.rs` (`MAX_CHANGE_AGE`), `world/mod.rs` (`increment_change_tick`),
  `world/entity_access/entity_ref.rs` (`get_change_ticks`), `hierarchy.rs` (`ChildOf`,
  `Children` with `linked_spawn`).

## Tasks

- [x] `tag.rs` and `migrate.rs`: tests first, then `PersistScope`, `check_tag`, `SchemaVersion`,
  `MigrationStep`, `migrate`, `MigrateError`.
- [x] `mod.rs`: registry tests, then `PersistEntry`, `PersistRegistry`, `Registrar::persist`.
- [x] `envelope.rs`: `SaveEnvelope`, `StoredBlob`, `PreservedComponents`.
- [x] Test entries (`Level`, `Bag`, `Links`) in a shared `#[cfg(test)]` module.
- [x] `save.rs`: snapshot and dirty tests, then `SaveCx`, `DirtyCx`, the `changed_on_*` helpers,
  `SaveCursor`, `snapshot`, `needs_save`, `mark_dirty`.
- [x] `load.rs`: fix-up, claim, atomicity and migration tests, then `LoadCx`, `restore_player`,
  `restore_into`.
- [x] `moving.rs`: tests, then `extract_player`.
- [x] `Registry` wrappers with the hook-order tests (020's `plugin.rs`).
- [x] Add the in-game items to `crates/open-shen-ecs/src/persist/INDEX.md`; run the full gate.
- [x] Human answers, tests first: `restore_into` refuses `Player` and `WorldOwner` scopes and a
  restored root (`PlayerScope`, `AlreadyRestored`).
- [x] Human answers, tests first: removing a saved component marks its tag dirty (cursor
  archetypes).
- [x] Human answers, tests first: `LoadCx::link`, which drops a reference to an object no tag
  claims (step 5).
- [x] Human answers, tests first: a failed extract snapshot keeps the player.
- [x] Human answers, tests first: a dangling link restarts the restore once on a fresh root.
- [x] Human answers, tests first: a tag that linked an object a part not loaded this session may
  own keeps its stored blob in `SaveCursor.pinned` (since replaced: no pinning, below).
- [x] Human answers, tests first: a failed extract snapshot after the `Leaving` hooks is
  `PersistError::LeaveAborted`, the hook point for 030's re-entry through 041's scene entry.
- [x] Human answers: 056's design resolves equip references with `LoadCx::link`.
- [x] Human answers, tests first: `changed_on_entities`, the removal helper for a hand-written
  `changed` outside the root's tree, recording the entities it is asked about.
- [x] Human answers, tests first: no pinning; `SaveCx::unresolved` writes a link a part not
  loaded may own back, and the tag saves its changes.
- [x] Human answers, tests first: a link dangling again after the restart is treated as gone.
- [x] Review fixes, tests first: `LinkSlot` on `link` and `SaveCx::unresolved`, one entry per
  slot and guid; `cursor.gone` only for links; an unasked outside list keeps its record.
- [x] Human answers, tests first: an object a part not loaded may claim stays spawned but
  `Disabled`; a link still dangling after the one restart breaks the claim rule and is warned.
- [x] Human answers, tests first: objects a `load` parented under a link that dangles again move
  back under the root instead of being despawned with it.
- [x] The open questions below, once answered. The last was answered as built (11-26-2026).
- [x] Once 055 holds real inventories, time `snapshot` of a full bag and roster (every weapon and
  relic tag dirty) and record the numbers in this plan's progress notes; a split of a collection
  tag is planned in the owning crate only if a save stalls its world task.

## Open questions

- A guest cannot clear an unresolved reference: the save writes the guid back whenever it leaves
  the slot empty, and it cannot tell a slot the guest emptied from one that never resolved. A
  slot refilled with a live reference, or whose owner is gone, drops the guid (agent). Is that
  enough, or should clearing an unresolved slot be expressible (a `SaveCx` method to drop one)?
  Answered (human, 11-26-2026): enough, as built.

## Progress

- [11-16-2026] (11:13:45) M1 slice built: every task above except the snapshot timing, which waits
  on 055. Choices the design left open: a tag word is lowercase ASCII letters and digits;
  `finish` checks the step count, not that each step's `from` counts 1, 2, ...; `migrate` runs
  steps by position and names `from` only in `MigrateError::Step`; a stored schema 0 is
  `ZeroVersion`; `LoadCx::object` maps a guid already in the world to `ForeignObject` and a
  non-player root to `PartError::Invalid`, since `ids::spawn_object` takes only player owners;
  `SaveCx::guid_of` is `Unsaved` for an entity without `ObjectGuid` and `ForeignObject` for one
  outside the root's tree; `PreservedComponents` is inserted only when it has blobs; the persist
  names go in the prelude. Open: group and home roots cannot own objects until `spawn_object`
  accepts them (046, 052); removing a saved component from the root or an object leaves no tick,
  so it is not seen as a change.
- [11-16-2026] (11:32:08) Review fixes. `finish` now checks that steps upgrade from 1, 2, ... in
  order (`MigrateError::StepOrder`, a variant the design text lacked). `LoadCx::object` refuses a
  guid whose owner is not the root's uid (`ForeignObject`). `SaveCursor.last` is clamped by
  `clamp_save_cursors`, a `Phase::World` system `Registry::build_tick` adds; an observer on
  `CheckChangeTicks` would be simpler but 020 bans observers. Still open, raised with the human:
  references a load stored to an object step 5 then despawns (the tag's cached blob keeps the
  guid and its next encode fails with `Unsaved`); removing a saved component is not seen as a
  change; `restore_into` builds no objects (`spawn_object` takes only player roots), accepts any
  scope and does not refuse a root restored before; a failed extract snapshot after `Leaving`
  hooks have run.
- [11-16-2026] (12:05:30) Critique verdicts. `PartError::Decode` names `DecodeError` through
  `open_shen_proto`'s re-export, so `open-shen-ecs` depends only on what 001's crate table lists.
  Kept `restore_into` as designed: 046 keeps members off `ChildOf`, 048 saves gadgets by config id
  and 052 furniture by its own guid, so no planned group or home tag asks `LoadCx` for objects;
  refusing `Player` and `WorldOwner` scopes or a second restore needs an error variant the design
  lacks, so both stay open with the human.
- [11-16-2026] (12:46:56) Human answers built. `restore_into` refuses `Player` and `WorldOwner` with
  `PersistError::PlayerScope` and a root that has a `SaveCursor` with `AlreadyRestored`.
  `SaveCursor` keeps the archetype of the root and of each object, so `changed_on_*` sees a
  removed saved component. `LoadCx::link` is the one way to store a reference: a tag that linked
  a guid nobody claimed is loaded a second time with `link` giving `None`, and is left out of the
  cache. `Registry::extract_player` runs the `Spawned` hooks again and keeps the player when the
  snapshot fails; "re-enters the entity" was read as running `Spawned` again, since that is the
  phase that rebuilds what `Leaving` tore down. `spawn_object` is unchanged.
- [11-16-2026] (12:58:15) Review fixes. The `Spawned` rerun after a failed extract snapshot is
  removed: it was a reading of "re-enters" the plans do not define, it ran on a player a
  `Leaving` hook had despawned, and it double-schedules saved timers; the player is kept and the
  error returned, and re-entry is an open question. Design text now matches the archetype cursor
  and `link` (snapshot steps 1 and 4, `DirtyCx`, restore step 4, what a move carries).
  `PLUGIN_API` stays 1: the reload reaches only `link` callers. Open with the human: links whose
  claimer is not loaded, removals seen by a hand-written `changed`; 056 resolves `AvatarEquip`
  references with `LoadCx::object` and needs `link` (reported, not edited).
- [11-16-2026] (13:18:13) Cross-branch critique. The step 5 reload runs over what the first run
  wrote, so a `link` caller that inserts only on `Some` kept a reference to an entity step 5
  despawns; the `load` contract now says the rerun removes what it skips, and enforcing that
  in step 5 is an open question. `PLUGIN_API` stays 1: no `link` caller exists yet. The
  `crates/INDEX.md` bootstrap entry is reworded so it stays true once 022's metrics and `main`
  merge.
- [11-16-2026] (13:52:59) Edge answers built. A restore whose link dangles restarts
  once on a fresh player root, `link` giving `None` for every guid the first pass left
  unclaimed, so no `load` sees an earlier run's writes. A tag whose `link` gave `None` is
  re-encoded without the reference, unless the envelope holds a part this session does not load
  (any preserved blob): then its stored blob goes into `SaveCursor.pinned`, which every save writes
  unchanged and `mark_dirty` keeps. `Registry::extract_player` wraps a failure after the
  `Leaving` hooks in `PersistError::LeaveAborted { player, source }`; 031's `leave_world` must
  match it and re-enter `player` through 041's scene entry (not built: 030, 031, 041). 056 now
  names `LoadCx::link` for equip references. Not built: the explicit removal helper for a
  hand-written `changed`, since how it records outside entities is still open.
- [11-16-2026] (14:28:45) Review fixes. A pinned blob is the one `load` saw, migrated to the
  current schema, not the stored bytes. A link that dangles again after the restart fails the
  restore, and `load` must claim the same objects whatever `link` returns (agent; see Open
  questions). Each dropped link gets one `warn!` naming the tag that linked it. A `Leaving` hook
  that despawned the player is not `LeaveAborted`. 031 must match `LeaveAborted` and re-enter
  `player` through 041's scene entry path (not built: 030, 031, 041).
- [11-16-2026] (14:37:48) Final critique verdicts. 030, 031, 033 and 041 do not name
  `LeaveAborted` yet; this plan's scope is the ecs crate, so 031's missing error branch in
  `leave_world` (keep the session, skip save-wait, re-enter through 041) is reported, not edited.
  Guest pinning drops roster claims as well as changes; the open question now says so, and the
  rule is unchanged until it is answered. `PLUGIN_API` staying 1 is now an open question.
- [11-17-2026] (20:19:39) Human answers built. No pinning: a tag whose `link` gave `None`
  while a part is not loaded keeps the guids in `SaveCursor.unresolved`, and its `save` writes
  them back through the new `SaveCx::unresolved`, so a guest's roster changes and claims still
  save. A link that dangles again after the restart is treated as gone and logged, one restart
  only; its object goes into `SaveCursor.gone`, so `SaveCx::guid_of` still names it and the save
  does not fail. `changed_on_entities` reports removals on entities outside the root's tree,
  keyed by tag and component in `SaveCursor.outside`; snapshot now runs every `changed`.
  `PLUGIN_API` stays 1; 022's first plugin API entry describes the contract as it stands. 056,
  048 and 022 got progress lines; the snapshot timing still waits on 055.
- [11-17-2026] (21:21:32) Review fixes built. `link` takes a `LinkSlot` (owning object's guid
  and an index), so `SaveCx::unresolved` gives slot and guid pairs, one per pair, and a save puts
  each guid back where it was. `SaveCursor.gone` now holds only links that dangle again, so a
  stale `object` reference fails with `Unsaved` again. An outside list `changed` did not ask
  keeps its record, so a skipped ask loses no pending removal. Three open questions added: a
  link dangling again still leaves a dead `Entity` (a fix needs a third load), data attached
  with `object` to an object a part not loaded claims is lost, and a guest cannot clear an
  unresolved slot. 022, 048 and 056's progress lines updated; gate passed.
- [11-18-2026] (01:38:15) Noted for 031: `persist::mark_dirty` exists in `open-shen-ecs` with its tests; 031's save
  events call it to re-dirty a player whose save dbgate refused.
- [11-18-2026] (16:56:43) Human answers built. An object only `object` mentioned, while a part of
  the envelope is not loaded, stays spawned under the root but `Disabled`, so the tag that
  attached to it saves it as usual and it loads whole once its claiming part loads. One restart
  only: a link still dangling after it breaks the claim rule, its `warn!` names the linking tag
  and the plugin author fixes the load; no behaviour change, the existing test pins it. Both
  open questions removed.
- [11-18-2026] (17:14:02) Review fixes. Disabling an unclaimed object skips one a gone sibling's
  despawn already took with its `Children`, so the restore no longer panics on `HashMap` order.
  A test pins that a link dangling again is despawned, not kept `Disabled`, while a part is not
  loaded.
- [11-18-2026] (17:12:47) Review fixes. Despawning the objects a `load` parented under a link that
  dangles again is marked as an agent pick, and whether to move them back under the root instead
  is an open question; no behaviour change.
- [11-18-2026] (18:10:26) Human answer built. Objects a `load` parented under a link that dangles
  again are moved back under the root (`ChildOf(root)`) before the gone object is despawned, so a
  claimed child stays and a mentioned-only one is `Disabled` while a part is not loaded, both
  saved as usual. A child that is itself gone is still despawned. Open question removed; two
  tests replace the one that pinned the despawn.
- [11-18-2026] (18:26:33) Review fixes, test first. Objects a `load` parented under a gone
  object through non-object entities are found too and moved back under the root, and the
  disabling warning is only logged for an object still spawned.
- [11-18-2026] (21:16:22) Checked for 041's saved position fix: the `WorldOwner` save root is the
  owner's player entity, which holds `PlayerLocation`, and `changed_on_root` fires on its moves. No
  change here; the stale spawn was 041's `Resume`.
- [11-20-2026] (16:35:59) Snapshot timed on `feat/player-core-level-reward-and-charge-back`, with
  a throwaway player-core test (not committed) over the 7.2.0 pack: a first-login player filled
  to 2,135 weapons (2,000 granted plus each avatar's initial weapon), 2,700 artifacts (the soft
  limit), 2,600 material stacks and 135 avatars, then `Registry::snapshot_player` three times,
  every `Weapon` and `Reliquary` marked changed before the second and third. Debug build (the
  workspace's dev profile, unoptimised), on a machine shared with other builds: 15 ms for the
  first snapshot, 22 to 24 ms with every weapon and artifact dirty, 21 ms with nothing changed;
  189 KB in 5 parts. A snapshot with nothing changed costs about as much as a full one, so the
  `changed` checks (or the encode they guard) dominate, not the dirty set. No world task stall at
  this size, so no collection tag is split.
- [11-28-2026] (09:57:37) Coverage sweep of the 3 open items against main
  (`docs/plan-sweep-small-plans`). No GAP, so no code changed.
  - STALE, the 2 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under PLT-151 and PLT-153, where their state lives (both unticked; none was run in
    this task). The list now names the catalogue features.
  - DONE, "The open questions below, once answered": the one left (clearing an unresolved slot)
    was answered "enough, as built" (human, 11-26-2026), so nothing was left to build; the
    behaviour is `SaveCx::unresolved` in `crates/open-shen-ecs/src/persist/save.rs`, tested by
    `a_guest_with_an_unresolved_link_still_saves_its_changes` in `persist/load.rs`.
