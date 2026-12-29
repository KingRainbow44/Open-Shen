# Human - World Scene Core

"World / player / features"

"ECS everywhere. Write your own Open Shen-specific ECS or use Bevy. If you choose to use Bevy,
ensure you are pulling the latest documentation from crates.io or the internet. Do not trust your
own memory."

"One entity, components from both sides"

"One task per world"

"In the host's world task"

"Packets + timers + slow tick"

"Official model"

"Pure logic, outbox + events"

"Own schema, modelled on official"

"Own resource pack repo"

"World first"

- Speed enforcement: "Add enforcement. Disable by default."

---

# Agent - World Scene Core

## Scope

The core of `crates/open-shen-world-scene`: the world state resource, scene entities and their
kinds (big world, dungeon, room, home) as marker components, runtime entity id allocation and the
id index, the base components every scene entity carries, spawn and despawn with their appear and
disappear notifies, peers and authority, the `CombatInvocationsNotify` router with entity movement
and its bounds checks, world areas, weather state, scene and game time, scene tags and level tags,
the periodic location notifies, and the two save parts of this crate.

Left to other plans, same crate: the grid and room sight, view sets, appear and disappear diffing,
the appear and disappear notifies, eye points and the group load anchor (040_WORLD_SCENE_AOI); the
enter-scene state machine, transfers, scene team, team and level entities, world player lists and
revive points (041_WORLD_SCENE_ENTER). Other crates: the version-neutral entity id type (003_TYPES)
and its per-version wire layout (the protocol repository, 008); fight properties, life state and
fall damage (042, 043); ability blocks inside appear info (044); groups, regions and dynamic group
loading (046); gadget, monster and npc kinds and their appear info (048, 049); dungeon scenes and
their revive points (050); home scenes (052); area and force unlocks and scene locks (057's scene
progression, read here as a cached fact); scene point hiding and locks (057's `set_point_hidden`
and `lock_point` on the scene owner, which 053's `HideScenePoint`, `UnhideScenePoint` and
`LockCurScenePoint` call, as official `PlayerSceneComp::hidePoint` and `lockPoint`). The
climate meter is here ("Climate meter" below); its props are 054's and its team buffs 042's,
written by 032's seam.

## Depends on

- 020_ECS_CORE: prelude, `PlayerUid`, `PlayerIndex`, `owner_of`, `Outbox`, `Recipient`, `send`,
  `emit`, `Event`, `Timers`, `TimerSpec`, `Clock`, `Repeat`, `PausableClock`, `ClockState`,
  `WallClock`, `WorldRng`, `WorldOwner`, `WorldKind`, `GameData`, `Plugin`, `Registrar`, `Phase`,
  `PlayerPhase`, `HandlerCtx`, seam components `WorldLevel`, `PlayerCard`, `Avatar`.
- 021_ECS_PERSIST_MOVE: `PersistEntry`, `SaveCx`, `LoadCx`, `DirtyCx`, `changed_on_root`,
  `PartError`. Tags are strings `crate/component` (reconciliation ruling).
- 003_TYPES: `Uid`, `PeerId`, `SceneId`, `PointId`, `GroupId`, `ConfigId`, `DungeonId`, `Vec2`,
  `Vec3`, `UnixMillis`, `SceneType`, `EntityId`, `EntityCategory`, `EntityIdError`, `Retcode`.
  Retcode constants this crate adds to 003's list in the same change: `AREA_NOT_IN_SCENE` (559),
  `INVALID_SCENE_ID` (561), `IN_TRANSFER` (170), `ENTER_SCENE_TOKEN_INVALID` (521),
  `CUR_SCENE_IS_NULL` (555), `POINT_TOO_FAR` (502).
- 007 and 008: base messages under `open_shen_proto::game`, `Command`, typed invoke payloads
  (`combat_invoke_entry::CombatData::EntityMove(EntityMoveInfo)`), open enums `CombatTypeArgument`,
  `ForwardType`, `VisionType`, `MotionState`, `ClimateType`. Masked 7.2 fields are written plain;
  the codec applies masks (006, 009).
- 017_RESOURCES_TABLES (rows added by this plan, names assumed): `ResourcePack::scene()` returning
  `SceneTables { scenes: Table<SceneRow>, points: HashMap<SceneId, ScenePoints>, world_areas:
  Table<WorldAreaRow>, scene_tags: Table<SceneTagRow>, level_tags: Table<LevelTagRow>, weathers:
  Table<WeatherRow> }`, and the `CONST_VALUE_MOVE_SPEED_CHECK_PARAM` row of
  `ConstValueExcelConfigData` as `SpeedLimits` (below).
- 008_PROTO_REPO: `open_shen_proto::ENTITY_MAX_INDEX`, the largest index every manifest version
  can carry, enabled or not, kept below the client mark (`0x1F_FFFF` today), which bounds allocated
  indexes. Game crates enable no versions, so it covers the whole manifest.
- 022_SERVER_FACADE: the `[game.world]` and `[game.world.speed_check]` config sections, inserted
  as the `WorldSceneConfig` resource.
- 019_LUA: `SceneScript` fields `begin_pos`, `size`, `born_pos`, `born_rot`, `die_y`. This crate
  does not depend on `open-shen-lua` (001 section 2); the game copies them into `SceneLayouts`.
- 032_GAME_SEAM: routes and executors named below. Reconciliations asked of 032: its single
  `ScenePresence` is split into `ScenePresence`, `PlayerLocation` and 041's `Entering`;
  `PlayerEnteredRegion` belongs to 046, not this crate; a fact writer fills `SceneUnlockFacts`
  (below) from 057's scene and force unlock events (mechanism 6).
- 010_INTERNAL_MESSAGES: `open-shen-common` for `open_shen.common.VecBin` in the save schema.
- 056_PLAYER_AVATAR: writes `AvatarSceneInfo.costume_id`, `trace_effect_id` and
  `weapon_skin_id`; this crate sends the change notifies (below).
- Crates: `bevy_ecs` (workspace, direct, per 020), `thiserror`, `tracing`.

## Design

### Crate layout

```
crates/open-shen-world-scene/
  Cargo.toml          ecs, types, proto, common, resources, bevy_ecs, thiserror, tracing
  proto/save.proto    ScenePresenceCompBin, OwnedWorldCompBin
  proto/schema.lock   the package's schema lock (010)
  src/lib.rs          PLUGIN, build, re-exports
  src/error.rs        SceneError
  src/events.rs       every event this crate emits (039, 040, 041)
  src/kind.rs         SceneKind, kind markers, SceneLifetime
  src/world.rs        WorldState, WorldMode, OwnedWorld, OwnedScene, WorldRoot
  src/scene.rs        SceneRoot, SceneStamp, SceneIndex, SceneLayout(s), SceneDummyPoints,
                      get_or_spawn_scene, players_in_scene
  src/ids.rs          EntityIdAlloc, InScene, EntityIndex, entity_by_id, AreaId, WeatherAreaId,
                      SceneTagId, LevelTagId
  src/entity.rs       Transform, Motion, BornPos, ConfigRef, PlayerOwned, EntityKind, SpawnSpec,
                      spawn, despawn
  src/info.rs         InfoHooks, ServerEntity, build_entity_info, ShownLook, sync_avatar_look
  src/peer.rs         Peer, Peers, assign_peer, release_peer
  src/authority.rs    Authority, AuthorityRule, refresh_authority
  src/invoke.rs       CombatInvokeRoutes, InvokeCtx, InvokeVerdict, on_combat_invocations
  src/movement.rs     on_entity_move, on_sync_transform, on_force_set_pos, place_player, drag-back
  src/location.rs     PlayerLocation, SavedPresence, QuestSceneRanges, location broadcast timer
  src/area.rs         CurrentArea, EnterWorldAreaReq, SceneUnlockFacts, world_scene_info_list
  src/weather.rs      PlayerWeather, WeatherAreas, open and close, weather_area_at, climate_at,
                      lock_weather, weather notify
  src/climate.rs      climate area types and lookup, ClimateMeter, its 1 s timer, ClimateChanged
  src/climate_rates.rs  JsonClimateType, the climate meter's type codes
  src/time.rs         scene clocks, GameClock, ChangeGameTimeReq, game-hour timer
  src/tags.rs         active_scene_tags, set_scene_tag, change_level_tag, terrain reload
  src/cutscene.rs     CutSceneWait, play_cut_scene, CutSceneFinishNotify, the wait timer
  src/persist.rs      PRESENCE and OWNED_WORLD entries
  src/aoi/            040
  src/enter/ src/team/ src/players.rs   041
```

### Plugin

```rust
pub const PLUGIN: Plugin = Plugin { name: "world-scene", api: 1, build };

fn build(r: &mut Registrar) {
    r.init_world(init);                       // WorldState, SceneIndex, EntityIndex, ...
    r.tick(tick_systems);                     // Phase::World, chained, see "Fixed-rate work"
    r.react(react_systems);                   // avatar look notifies, 041 scene team
    r.on_notify::<CombatInvocationsNotify>(invoke::on_combat_invocations);
    r.on_request::<EnterWorldAreaReq, EnterWorldAreaRsp>(area::on_enter_world_area);
    r.on_request::<ChangeGameTimeReq, ChangeGameTimeRsp>(time::on_change_game_time);
    r.on_player(PlayerPhase::Spawned, on_spawned);     // peer, PlayerLocation, PlayerWeather
    r.on_player(PlayerPhase::FirstLogin, on_first_login);
    r.on_player(PlayerPhase::Leaving, on_leaving);     // 041 leave_world, then release_peer
    r.persist(persist::PRESENCE);
    r.persist(persist::OWNED_WORLD);
    aoi::register(r);                         // 040
    enter::register(r);                       // 041
}
```

### Errors

```rust
#[derive(Debug, thiserror::Error)]
pub enum SceneError {
    #[error("scene {0} is not in the resource pack")]
    UnknownScene(SceneId),
    #[error("scene {0} has type {1:?}, which this server does not run")]
    UnsupportedKind(SceneId, SceneType),
    #[error("scene {0} belongs to a {1:?} world, not this one")]
    OtherWorld(SceneId, WorldKind),
    #[error("entity id space exhausted in this scene")]
    IdsExhausted,
    #[error("entity id {0:?} is already taken")]
    IdTaken(EntityId),
    #[error("entity id {0:?} is malformed, of another category or its index is in use")]
    InvalidId(EntityId),            // a FromClient or Reserved id
    #[error("{0} does not exist or is not a scene")]
    UnknownEntity(Entity),          // a spawn target or SpawnSpec.scene
    #[error("world already has four peers")]
    WorldFull,
    #[error("{0} is not a player entity in a scene")]
    NotInScene(Entity),
    #[error("tag {tag:?} does not belong to scene {scene}")]
    ForeignTag { scene: SceneId, tag: SceneTagId },   // no row, or a row of another scene
    #[error("level tag {tag:?} does not belong to scene {scene}")]
    ForeignLevelTag { scene: SceneId, tag: LevelTagId },
    #[error("level tag {0:?} is already active")]
    LevelTagActive(LevelTagId),      // official LEVEL_TAG_ALREADY_EXIST (564), answered FAIL here
    #[error("game time {game_time} plus {extra_days} days is out of range")]
    GameTimeOutOfRange { game_time: u32, extra_days: u32 },
    #[error("{0} does not own the scene it is in")]
    NotSceneOwner(Uid),
}

impl SceneError {
    pub fn retcode(&self) -> Retcode;   // UnknownScene -> INVALID_SCENE_ID, NotInScene ->
                                        // CUR_SCENE_IS_NULL, everything else -> FAIL
}
```

### Scene kinds (`kind.rs`)

A scene is one ECS entity. Its kind is an enum field for matching in packet code, plus one marker
component so systems filter with `With<_>` instead of branching (agent):

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SceneKind { BigWorld, Dungeon, Room, HomeWorld, HomeRoom }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneLifetime { WithWorld, WhileOccupied }

impl SceneKind {
    /// SCENE_HALL_WORLD, SCENE_BEYOND_EDIT and SCENE_ACTIVITY are UnsupportedKind.
    pub fn from_type(scene: SceneId, ty: SceneType) -> Result<Self, SceneError>;
    pub const fn world_kind(self) -> WorldKind;        // Home* -> Home, rest -> Big
    pub const fn lifetime(self) -> SceneLifetime;      // BigWorld, Home* -> WithWorld
    pub const fn sight(self) -> SightMode;             // 040: Room, HomeRoom -> Room; rest -> Grid
}

#[derive(Component)] pub struct SceneBigWorld;
#[derive(Component)] pub struct SceneDungeon;    // 050 adds its own run state next to it
#[derive(Component)] pub struct SceneRoom;
#[derive(Component)] pub struct SceneHome;       // both home kinds; 052 adds the rest
```

The 7.2 data has 2,288 dungeon, 68 room, 35 hall world, 23 world, 8 home world, 7 home room and
2 beyond edit scenes. Official dungeons use grid sight like the big world; only room scenes use room
sight (hk4e-sources `DungeonScene` adds `SceneGridComp`, `RoomScene` adds `SceneRoomSightComp`).

### World state (`world.rs`)

```rust
#[derive(Resource, Debug)]
pub struct WorldState {
    pub owner: Uid,
    pub mode: WorldMode,
    pub main_scene: Option<SceneId>, // 3 for big worlds (agent: official default); None for homes
    pub root: Entity,               // WorldRoot entity, holds the game clock
    pub owner_pause: ClockState,    // counts only in WorldMode::Single (time.rs)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorldMode { Single, Multi }

/// The owner's persisted per-world state; lives on the owner's player entity (WorldOwner scope).
#[derive(Component, Debug, Default)]
pub struct OwnedWorld {
    pub scenes: BTreeMap<SceneId, OwnedScene>,
    pub level_tags: BTreeSet<LevelTagId>,
    pub game_ms: u64,
    pub game_lock: TimeLock,
    pub weather_lock: WeatherLock,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OwnedScene {
    pub owner_location: Option<SceneLocation>,
    pub tag_ops: Vec<SceneTagOp>,             // applied in order over the defaults
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SceneLocation { pub pos: Vec3, pub rot: Vec3, pub last_valid_pos: Vec3,
                           pub last_valid_rot: Vec3 }

#[derive(Component)] pub struct WorldRoot;   // carries the game PausableClock
pub fn owned_world(world: &World) -> Option<&OwnedWorld>;      // via WorldState.owner
pub fn owned_world_mut(world: &mut World) -> Option<Mut<'_, OwnedWorld>>;
pub fn set_mode(world: &mut World, mode: WorldMode);           // 033 calls it
```

`OwnedWorld` is absent while the owner is not in the world (a home world task whose owner is out
visiting): mutating functions then log `debug!` and do nothing. The world level is never copied:
code reads the owner's `WorldLevel` seam component.

### Scenes (`scene.rs`)

```rust
#[derive(Component, Debug)]
#[require(PausableClock)]                  // scene time; 020 clock, started at spawn
pub struct SceneRoot { pub id: SceneId, pub kind: SceneKind, pub owner: Uid }

#[derive(Resource, Default)]
pub struct SceneIndex(HashMap<SceneId, Entity>);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneLayout { pub begin: Vec2, pub size: Vec2, pub born_pos: Vec3, pub born_rot: Vec3,
                         pub die_y: f32 }

/// Inserted by the game plugin's init_world from 019's SceneScript; absent scenes have no bounds.
#[derive(Resource, Clone, Default)]
pub struct SceneLayouts(pub Arc<HashMap<SceneId, SceneLayout>>);

impl SceneLayout {
    /// x and z inside the rectangle, edges included, and y above die_y (official isPosValid).
    pub fn contains(&self, pos: Vec3) -> bool;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DummyPoint { pub pos: Vec3, pub rot: Vec3 }

/// Official `SceneScriptConfig::dummy_point_config_map` of every scene, inserted by the game.
#[derive(Resource, Clone, Default)]
pub struct SceneDummyPoints(pub Arc<HashMap<SceneId, HashMap<Arc<str>, DummyPoint>>>);

pub fn dummy_point(world: &World, scene_id: SceneId, name: &str) -> Option<DummyPoint>;
pub fn scene_entity(world: &World, scene_id: SceneId) -> Option<Entity>;
pub fn get_or_spawn_scene(world: &mut World, scene_id: SceneId) -> Result<Entity, SceneError>;
pub fn despawn_scene(world: &mut World, scene: Entity);
pub fn players_in_scene(world: &World, scene: Entity) -> Vec<Uid>;   // 030's flush
/// Off the index, its transient tag ops kept aside; a `WithWorld` kind is refused.
pub fn retire_scene(world: &mut World, scene: Entity);
pub fn is_retired(world: &World, scene: Entity) -> bool;
/// Back on the index with its tag ops, unless a fresh instance took the id.
pub fn reinstate_scene(world: &mut World, scene: Entity);
```

- One scene entity per `SceneId` per world (agent). A restarted dungeon keeps its scene entity:
  050 resets its state and groups in place (`050_WORLD_DUNGEON`, restart). The exception is 050's
  tower retry (official `enterDungeon` makes a new scene): `retire_scene` takes the old entity off
  the index, the next `get_or_spawn_scene` makes a fresh one, and the two share the id until the
  old one's last player leaves. world-group raises no challenge or group-cleared event from a
  retired scene, since its id finds the fresh one.
- `get_or_spawn_scene` checks the table row, `SceneKind::from_type`, and that `kind.world_kind()`
  equals `WorldOwner::kind` (`OtherWorld` otherwise; 041 turns that into a cross-world transfer). It
  inserts `SceneRoot`, the kind marker, the 040 sight component, the scene's `EntityIdAlloc` and a
  running `PausableClock` at 0, creates the `OwnedScene` entry if missing, then runs
  `InfoHooks::spawned` with `ServerEntity::Scene`.
- `despawn_scene` runs `InfoHooks::despawning` on a copy of the list, then despawns every entity
  whose `InScene.scene` is this scene except avatars (they belong to a player tree and only lose
  `InScene`), then the scene. 046 saves and drops the scene's groups in that hook, while their
  members still exist. `WhileOccupied` scenes are
  despawned by 041 when their last player leaves.
- `players_in_scene` returns uids of players whose `ScenePresence.scene` (041) is the scene,
  sorted by peer id. A world holds at most four players, so it is a linear query.
- `SceneDummyPoints` is official `loadAllDummyPointsScript`: at pack load the game runs
  `Scene/<s>/scene<s>_dummy_points.lua` through 019 for every scene with a meta script and reads
  its `dummy_points` table, point name to `pos` and `rot`. A scene without the file has no points;
  a file that fails to run, or an entry missing `pos` or `rot`, refuses the start (official
  `loadDummyPointScriptConfig` returns -1 and the config load fails). Readers: 041's `DummyPoint`
  destination and 059's named scene ranges (through the game's `WorldReads`). The 7.2 pack holds
  180 files, every one beside a meta script.

### Entity ids (`ids.rs`)

`EntityId` (003) is version-neutral: the category at `EntityId::NEUTRAL_SHIFT` (27) above the
index, never a client layout. Each client version's shift is a constant in the protocol
repository's version manifest (27 for 7.2), and each version's serializer at the gate converts, in
both directions, every field the base schema marks as an entity id (003, 007, 008). World code
never sees a wire id, so players on different client versions share one world. This crate owns
allocation:

```rust
/// On every scene entity: that scene's counter (official `Scene::next_entity_index_`).
#[derive(Component, Debug)]
pub struct EntityIdAlloc { next: u32, max_index: u32 }   // next starts at 1

impl EntityIdAlloc {
    /// `max_index` is `open_shen_proto::ENTITY_MAX_INDEX` outside tests.
    pub fn new(max_index: u32) -> Self;
    /// Next free index for `category` in `scene`; skips indexes still in use after a rewind.
    /// The index stays reserved, skipped by later allocations, until spawned as `Reserved`.
    pub fn allocate(&mut self, category: EntityCategory, scene: Entity, index: &EntityIndex)
        -> Result<EntityId, SceneError>;
}

/// Scene membership and runtime id together; immutable, replaced on every scene change.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
#[component(immutable, on_insert = index_entity, on_discard = unindex_entity)]
pub struct InScene { pub scene: Entity, pub id: EntityId }

/// Keyed by scene and id: the scenes of one world count independently.
#[derive(Resource, Default, Debug)]
pub struct EntityIndex(HashMap<(Entity, EntityId), Entity>);

impl EntityIndex {
    pub fn get(&self, scene: Entity, id: EntityId) -> Option<Entity>;
    pub fn len(&self) -> usize;
}

/// The entity for a client-sent id (already decoded by the gate), only if it is in `scene`.
pub fn entity_by_id(world: &World, scene: Entity, id: EntityId) -> Option<Entity>;
```

Rules (official `Scene::genNewEntityId` unless marked):

- One counter per scene, on the scene entity. A dungeon restarted in place (050) keeps its scene
  entity and so keeps counting; a scene spawned again starts at 1.
- The counter increments and, past `max_index`, rewinds to 1 with a `warn!` naming the scene and
  the owner. 3.4's `max_index` is `0xFFFFFE` (24-bit index); here it is
  `open_shen_proto::ENTITY_MAX_INDEX` (008): the smallest `(1 << entity_index_bits) - 1` of every
  manifest version, enabled or not, lowered below the client mark, so every index fits every
  receiver's layout and a server id never looks client-allocated (003). After a rewind the
  counter skips indexes present in `EntityIndex` for this scene in any category, and a full scan
  finding nothing is `IdsExhausted` (agent: official reuses indexes blindly and can log the owner
  out on a rewind behind its `is_entity_id_circle_kick_out` switch; skipping keeps ids unique).
- Client-created entities (`EvtCreateGadgetNotify`, 048) keep the id the client chose: the caller
  passes `SpawnId::FromClient(id)`, and `spawn_entities` refuses it with `IdTaken` when
  `EntityIndex` holds it in that scene, and with `InvalidId` when its category is unknown or not
  the spec's, its index is 0, or its index is in use in that scene under another category (agent:
  indexes stay unique per scene, as the allocator keeps them). A `FromClient` id's category is
  read past `CLIENT_ID_BIT` (`1 << 31`), which the 7.2 client sets over the category of the ids it
  allocates, through `ids::unmarked`; `holds_index` counts an index held with or without that bit,
  so neither a later client id nor the allocator reuses it. `Reserved` ids are checked the same
  way, without the bit. Which ids a client may choose is 048's official rule.
- Behaviour is never derived from id bits on the server; the kind is a component (`EntityKind`
  below for crates under world-gadget, the kind components of 048 and 049 above it).

### Base components (`entity.rs`)

Every scene entity carries `InScene`, `EntityKind`, `Transform`, `Motion`, `Visibility` (040) and
`Authority`; the rest are optional.

```rust
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct Transform { pub pos: Vec3, pub rot: Vec3 }

#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Motion { pub state: MotionState, pub speed: Vec3, pub last_scene_time_ms: u32,
                    pub last_reliable_seq: u32 }

#[derive(Component, Clone, Copy, Debug)] pub struct BornPos(pub Vec3);
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConfigRef { pub group: GroupId, pub config: ConfigId }   // group entities only (046)
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerOwned(pub Uid);   // team entity, client gadgets, summons; not avatars (ChildOf)
/// Inserted by `spawn_entities` from `SpawnSpec.category`; crates below world-gadget filter by it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntityKind(pub EntityCategory);

pub struct SpawnSpec {
    pub scene: Entity,
    pub category: EntityCategory,
    pub transform: Transform,
    pub visibility: Visibility,          // 040
    pub authority: AuthorityRule,
    pub id: SpawnId,
}
/// `Reserved`: an id this crate allocated earlier (041's weapon ids), spawned in the same settle.
pub enum SpawnId { Allocate, FromClient(EntityId), Reserved(EntityId) }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VisionContext { pub kind: VisionType, pub param: u32 }

/// Spawns the entities (or inserts onto `targets` when Some), places them in sight and sends one
/// appear batch per viewer; returns them in input order.
pub fn spawn_entities(world: &mut World, specs: Vec<(Option<Entity>, SpawnSpec)>,
    vision: VisionContext) -> Result<Vec<Entity>, SceneError>;
/// Sends one disappear batch per viewer, removes sight and `InScene`, despawns unless avatar.
pub fn despawn_entities(world: &mut World, entities: &[Entity], vision: VisionContext);
/// As the two above, but `except` gets no appear or disappear, though its view still changes
/// (official `VisionContext.exclude_uid`; 048's client gadgets skip their creator).
pub fn spawn_entities_except(world: &mut World, specs: Vec<(Option<Entity>, SpawnSpec)>,
    vision: VisionContext, except: Uid) -> Result<Vec<Entity>, SceneError>;
pub fn despawn_entities_except(world: &mut World, entities: &[Entity], vision: VisionContext,
    except: Uid);
```

- `spawn_entities` is all or nothing for id allocation: every target and scene is checked and
  every id allocated first (`UnknownEntity`, `InvalidId`, `IdTaken`, `IdsExhausted`), and an
  error leaves the world unchanged. Monsters, NPCs and gadgets get `BornPos` at their spawn
  position, as official `Monster`, `Npc` and `Gadget` init; avatars and client gadgets
  (`SpawnId::FromClient`) get none, so they appear born at 0 as official.
  Kind crates add their own components on the returned entities, or
  pass `Some(entity)` to attach the base to an entity they spawned already (048 does that so
  its appear info is complete when the notify is built).
- Appear notifies are built and pushed inside the call (resolved recipients,
  `Recipient::Players`), because a spawn often precedes other packets about the same entity in the
  same handler; deferring them to a system would invert that order (020 outbox rule).
- `despawn_entities` reads ids before removal, so the disappear list is right even for entities
  despawned in the same call; an entity listed twice is despawned and listed once. Each entity
  that is not an avatar runs `InfoHooks::leaving` first, while its viewers still hold it (051's
  seal battle ends there, before the disappear).

### Appear info (`info.rs`)

A `SceneEntityInfo` has fields from several crates above this one. They fill it through plain
function pointers registered in their `init_world`, called in registration order (agent; a hook
list, not a trait, since the hooks are free functions with no state):

```rust
pub type EntityInfoFn = fn(&World, Entity, &mut SceneEntityInfo);

#[derive(Resource, Default)]
pub struct InfoHooks {
    pub entity: Vec<EntityInfoFn>,                                    // 042, 044, 048, 049
    pub avatar_enter: Vec<fn(&World, Entity, &mut AvatarEnterSceneInfo)>,   // 041 burst
    pub team_avatar: Vec<fn(&World, Entity, &mut SceneTeamAvatar)>,         // 041; game seam
    pub team_enter: Vec<fn(&World, Entity, &mut TeamEnterSceneInfo)>,       // 044
    pub mp_level_enter: Vec<fn(&World, Entity, &mut MPLevelEntityInfo)>,    // 044
    /// Run on a copy of the list right after a server-owned entity spawns.
    pub spawned: Vec<fn(&mut World, Entity, ServerEntity)>,                  // 044
    /// Run on each avatar right after it gains `InScene`, as official `addAvatarAndWeaponEntity`.
    pub avatar_entered: Vec<fn(&mut World, Entity)>,                         // 044
    /// Run on each avatar right before it loses `InScene`, as official `delAvatarAndWeaponEntity`.
    pub avatar_left: Vec<fn(&mut World, Entity)>,                            // 044, 048
    /// Run on an avatar hidden while it stays in the scene, as official `entityDisappear`.
    pub avatar_hidden: Vec<fn(&mut World, Entity)>,                          // 048
    /// Run on a leaving player after its avatars disappear, while they still hold the field.
    pub player_leaving: Vec<fn(&mut World, Entity)>,                         // 048
    /// Run on each non-avatar before its disappear goes out, as official `onBeforeLeaveScene`.
    pub leaving: Vec<fn(&mut World, Entity)>,                                // 051
    /// Run by `despawn_scene` while the scene and its members still exist.
    pub despawning: Vec<fn(&mut World, Entity)>,                             // 046
    /// Asked by `begin_transfer` for the destination scene; one false refuses with `FAIL`.
    pub may_enter: Vec<fn(&World, Entity, SceneId) -> bool>,                 // game seam
    /// Run on the player at `SceneInitFinishReq` before its field avatars are placed.
    pub joining: Vec<fn(&mut World, Entity, SceneId)>,                       // game seam
    /// Run on the player at `SceneInitFinishReq` after its field avatars are placed.
    pub joined: Vec<fn(&mut World, Entity)>,                                 // 033, 042
    /// Asked for the dungeon of the destination scene of a `PlayerEnterSceneNotify`.
    pub dungeon_id: Vec<fn(&World, Entity) -> Option<DungeonId>>,            // 050
    /// Official `processEntityMoveInfo`: one true drops the current avatar's own move.
    pub dead: Vec<fn(&World, Entity) -> bool>,                               // 043
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerEntity { Scene, Team, MpLevel }

pub fn build_entity_info(world: &World, entity: Entity) -> SceneEntityInfo;
```

`spawned` hooks run from `get_or_spawn_scene` (`Scene`) and from 041's `spawn_team_entity`
(`Team`) and `ensure_mp_level` (`MpLevel`), so 044 builds their abilities before the burst names
them.

`hide_avatar(world, avatar, vision)` sets an avatar `Visibility::Hidden` while it keeps `InScene`,
then runs the `avatar_hidden` hooks: the old current avatar of a switch (`REPLACE`) and the
current avatar at a same-scene `EnterSceneReadyReq` (`MISS`), where official runs `leaveScene` and
so `Scene::entityDisappear` on it.

`build_entity_info` fills `entity_type`, `entity_id`, `motion_info` (pos, rot, speed, state from
`Transform` and `Motion`), `life_state = 1` (alive; 042 overwrites), `last_move_scene_time_ms`,
`last_move_reliable_seq`, official `Entity::toClient`'s base for every kind (`born_pos` from
`BornPos`, 0 without one; `ai_info` with `is_ai_open` and the same born pos; `client_extra_info`
with a zero skill anchor, 042 overwrites; empty `renderer_changed_info` and
`entity_client_data`; one default `animator_para_list` pair, which official adds before its fill
loop), and the `avatar` member from the
`AvatarSceneInfo` seam component when present (with `peer_id` from the owner's `Peer`; its
`costume_id`, `trace_effect_id` and `weapon_skin_id` as 056 wrote them), then runs `entity` hooks.
A hook reading a component that is missing writes nothing.

Look changes of an avatar reach the other clients through two notifies, from one react system:

```rust
/// On every avatar: the costume and trace effect the scene was last told about.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShownLook { pub costume_id: u32, pub trace_effect_id: u32 }

/// React schedule, on `Changed<AvatarSceneInfo>`.
pub(crate) fn sync_avatar_look(world: &mut World);
```

- An avatar without `ShownLook` gets it from its `AvatarSceneInfo` and nothing is sent (the first
  change is the avatar's creation).
- Otherwise, on the field or not (official notifies off-field avatars too): a different
  `costume_id` sends `AvatarChangeCostumeNotify { entity_info: build_entity_info(avatar) }`, a
  different `trace_effect_id` sends `AvatarChangeTraceEffectNotify { entity_info }`, each to
  `Recipient::World` (official `FashionComp::notifyCostumeChange` sends to every world player;
  the trace effect, newer than 3.4, follows it). Either way `ShownLook` takes the new values.

### Peers (`peer.rs`)

```rust
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Peer(pub PeerId);

#[derive(Resource, Default, Debug)]
pub struct Peers([Option<Uid>; 4]);       // index 0 is peer 1

pub fn assign_peer(world: &mut World, player: Entity) -> Result<PeerId, SceneError>;
pub fn release_peer(world: &mut World, player: Entity);
pub fn host_peer(world: &World) -> Option<PeerId>;
pub fn peer_of(world: &World, uid: Uid) -> Option<PeerId>;
```

The owner always gets peer 1; guests the lowest free of 2 to 4 (agent). Peers are per world and
stable across the world's scenes (agent; the official server keeps them per scene, a difference a
client cannot see while every player of a world has one peer). Assigned on `Spawned`, released on
`Leaving`. A player spawned while four peers are held gets none, and the crate emits
`WorldFullKick { uid }`, which 032 turns into a kick.

### Authority (`authority.rs`)

```rust
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Authority(pub PeerId);

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthorityRule { Owner(Uid), Viewer, Host }

/// Picks Authority for entities whose rule needs it; sends EntityAuthorityChangeNotify.
pub fn refresh_authority(world: &mut World);

/// Gives a `Viewer` entity to `peer` at once; false for any other rule (053's authority calls).
pub fn force_authority(world: &mut World, entity: Entity, peer: PeerId) -> bool;

/// Official config `common` flags, inserted by 048 and 049 from the gadget or monster config.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AuthorityPrefs { pub to_scene_owner: bool, pub closest: bool }

/// Official `setAuthorityPeerId` before `enterScene`: a `Viewer` spawn starts on this peer.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct AuthoritySeed(pub PeerId);

/// Official `canChangeAuthority` false: nothing moves the holder (048's seated driver).
#[derive(Component, Clone, Copy, Debug)]
pub struct AuthorityLocked;

/// Lifts `AuthorityLocked` and any forced hold (048's driver getting off).
pub fn unlock_authority(world: &mut World, entity: Entity);
```

- `Owner(uid)`: the owner's peer, never moves (avatars, team entities, client gadgets).
- `Host`: the host peer (mp level entity, scene-wide gadgets that must not migrate).
- `Viewer`: at spawn, the peer of the nearest player whose view contains the entity, else the host
  while the host is in the entity's scene, else nobody; one nobody sees starts held by nobody
  (official peer 0 until a view claims it, below). A sight group member
  (`Visibility::WithOwner(root)`) instead starts on its root's holder when the root has one
  (official `addEntityInSightGroup`, and `summonHandler` and `createGadgetHandler` seeding the
  summoner's peer), so a summon joining a group appears on the group's holder with no notify.
  The tick re-picks a member with its root: once the root has settled, an unforced member takes
  the root's holder (official `EntitySightGroup::refreshAuthority`, the group being the unit),
  so a summoner and its summons never split over their own configs.
  An entity spawned carrying `AuthoritySeed(peer)` starts on that peer before any of the above
  (official `summonHandler`, `createGadgetHandler` and `createMovingPlatformHandler` call
  `setAuthorityPeerId` with the summoner's or owner's peer before `enterScene`), so its first
  appear already names the seed and no notify follows. The spawn takes the seed off again and
  holds the entity as forced (`ForcedAuthority` below) until the seed's player first sees it,
  since official moves it only on that player's `onExitPlayerView`. 048 inserts the seed on
  summons and ability-made gadgets.
  Re-picked only when the current authority player leaves the scene or world, or stops seeing the
  entity while another player sees it; distance alone never moves it (agent: the client running a
  monster's AI must not change every few metres). This is the official model: one client
  simulates each entity, and the server only chooses which.
- When the holder stops seeing a `Viewer` entity (leaving the scene or world included) and no
  other player sees it, it goes to nobody: `Authority` is removed in the tick and announced as
  peer 0 to its viewers, which are none (official `onExitPlayerView` and `refreshAuthority` with
  no candidate). An entity held by nobody stays so in the tick while nobody sees it; the first
  player it comes into view of takes it, with its followers, before that player's appear is
  built and without a notify (official `beforeEnterPlayerView` at peer 0; `aoi::system`'s
  `apply_diff` calls `claim_on_entering`). The pick is the spawn rule above over every player
  that sees it once that appear lands, the same `claim_authority` a spawn's appear runs over its
  viewers and the players it enters (agent: official takes the entering player alone, and the
  nearest viewer is kept for both paths). This holds for the host too: an unseen spawn starts
  held by nobody. Exceptions: a forced holder in the scene keeps it
  (`ForcedAuthority` below), and a `Visibility::Hidden` entity, which never enters a view (a
  dropped monster weapon, which official shows on its own), keeps its holder while that player
  stays in the scene, as before (agent).
- A re-pick (official `refreshAuthority` after the holder's `onExitPlayerView`) ranks the
  remaining viewers by the lowest `PlayerRtt` (none measured counts as official's `-1`, last;
  ties keep peer order), or by distance when the config sets `isRefreshAuthWhenAuthOutSight`
  (`AuthorityPrefs::closest`). Before either, disconnected viewers (the seam's `Disconnected`,
  official `isConnected`) are skipped, and a viewer whose `LastPing` is more than 2 whole seconds
  old ranks after every fresh one (official `getIsValidForAuthority`, which `Scene::onTimer`
  sets); one that never pinged counts as fresh. The game crate writes both seam components.
  `LastPing` is official `last_recv_ping_time_`: the game stamps it at login and on a rebind
  (031) and its dispatch on every client packet in a world (030), so a client that is still
  talking stays fresh between its pings.
- In co-op (`WorldMode::Multi`, official `Scene::isInMpMode`), a 1 s wall timer (official
  `Scene::onTimer`, the scene's 1 s `UnixTimer`) finds each player in a scene whose `LastPing` is
  over 2 whole seconds old and re-picks every unlocked `Viewer` entity it holds there, followers
  along, with the ranking above (official `refreshAuthorityByPeerId`). An entity in a sight group
  (`Visibility::WithOwner`, official `EntitySightGroup`) is re-picked with its whole group: the
  root and every unlocked `Viewer` member take one holder, the lowest RTT among the root's
  viewers with the same connected and fresh-ping filters, ignoring each member's
  `AuthorityPrefs` (official `EntitySightGroup::refreshAuthority`). Each player is re-picked
  at most once per scene in any 3 s (more than 3000 ms since its last, official
  `last_force_refresh_authority_time_map_`, kept as `ForcedRefreshes` on the scene; a stamp left
  ahead by a wall clock rewind counts as due, as official's unsigned subtraction). A move drops
  any forced hold. An entity nobody sees goes to nobody, followers along, announced as peer 0
  (official `refreshAuthority` with no candidate), and so does a sight group whose root nobody
  sees. One seen only by disconnected viewers, with no host in its scene, stays with the stale
  holder (agent: official sets peer 0, which this crate's tick would claim straight back).
  Official also skips a player under the GM force authority switch; Open Shen has no such switch.
  A player's stamp is dropped when it leaves the scene (agent: official keeps it for the scene's
  life).
- A config setting `isForceRefreshAuthotiryToHost` (`AuthorityPrefs::to_scene_owner`, official
  `beforeEnterPlayerView`): when the scene owner comes into view of such an entity held by another
  peer, the owner takes it; one the owner sees at spawn starts on the owner. The change goes only
  to the players already viewing the entity (official `validateAndGetViewingPlayers`), one notify
  each; the owner reads the new holder from its own appear, which follows.
- `AuthorityLocked` (official `Gadget::canChangeAuthority` through `GadgetVehicleComp`): while
  set, no refresh, view change or `force_authority` moves the holder. `unlock_authority` lifts it
  together with any `ForcedAuthority`, so the next refresh treats the entity as any `Viewer`'s.
- `refresh_authority` runs in the tick after AOI (040 passes the view changes) and in 041's leave
  path. Each change goes only to the entity's viewers (a follower's to its leader's), each viewer
  getting the changes of one call in one `EntityAuthorityChangeNotify { authority_change_list }`
  (official `notifyAuthorityChanged` over `validateAndGetViewingPlayers`, batched per player);
  `entity_authority_info` is filled through `InfoHooks::entity`.
  When no peer may hold an entity any more (its owner left, no viewer and no host in its scene),
  `Authority` is removed and announced as peer 0 (official `refreshAuthority` with no candidate),
  so a later holder of the departed player's peer does not inherit it.
- `force_authority` is official `batchRefreshAuthority` to one player, for script calls: a
  `Viewer` entity in a scene takes `peer`, announced like a refresh when it changes. Official
  re-picks only on view events, so the forced player keeps it while standing in the entity's
  scene even unseen (a hide-and-seek hunter far from the prison): a `ForcedAuthority` marker
  holds it until that player first sees the entity, from then the `Viewer` rule applies.
- `on_refresh_entity_auth` is official `onRefreshEntityAuthNotify` for `RefreshEntityAuthNotify`
  (7.2 21859): the client names entities whose holder it wants re-picked. A list of over 20 ids,
  or one from a player outside a scene, is dropped whole. The ids are read in order in the
  sender's scene; the first unknown one, or one without `AuthorityPrefs::closest`
  (`isRefreshAuthWhenAuthOutSight`), ends the list, and the ones before it keep their move. Each
  listed entity gets official `refreshAuthority` with no player given: an unlocked `Viewer`
  entity outside any sight group (`Visibility::WithOwner`, as member or root) goes to
  `successor`'s pick with its followers, dropping a forced hold; any other is skipped (official
  `canChangeAuthority` false, or the sight group's own job). An entity with no connected viewer
  keeps its holder, unannounced: official sets peer 0, which the next viewer's appear claims back.
  The sight group map and the player read are built only once an id qualifies. The moves are
  announced together, one notify per viewer, like `force_authority`'s. Tests: the closest viewer takes a flagged entity, the
  first unknown or unflagged id ends the list, the 20-id cap, a locked or sight-grouped entity is
  skipped while the list goes on, followers move along, a forced hold is kept on the same holder
  and dropped on a move, a fresh ping beats a nearer stale one, an unseen entity stays unheld
  with no notify, a sender outside a scene is ignored.
- The authority picked at spawn or on coming into view at peer 0 is not announced: official
  `beforeEnterPlayerView` sends no notify for a first assignment. Kind crates put `authority_peer_id` in their own appear info from
  `Authority` (official `SceneMonsterInfo` and `SceneGadgetInfo`).

### Combat invocations (`invoke.rs`)

`CombatInvocationsNotify` mixes movement (this crate), hits (043), animator and AI sync (048,
049). Only one crate can register the packet, and it must be the lowest, so this crate owns the
handler and higher crates register per-argument handlers (agent):

```rust
pub struct InvokeCtx { pub uid: Uid, pub player: Entity, pub scene: Entity, pub peer: PeerId }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvokeVerdict {
    /// Forward per the entry's forward type; recipients are the viewers of `about`, or every
    /// entered player of the scene when None.
    Forward { about: Option<Entity> },
    Drop,
}

pub type InvokeHandler = fn(&mut World, &InvokeCtx, &mut CombatInvokeEntry) -> InvokeVerdict;

#[derive(Resource, Default)]
pub struct CombatInvokeRoutes(HashMap<CombatTypeArgument, Vec<InvokeHandler>>);
impl CombatInvokeRoutes { pub fn add(&mut self, arg: CombatTypeArgument, h: InvokeHandler); }

pub(crate) fn on_combat_invocations(world: &mut World, ctx: &HandlerCtx,
    msg: CombatInvocationsNotify);
/// The recipient rule of step 3, shared with 043's `Evt*Notify` and 044's ability forwards.
pub fn recipients(world: &World, sender: Uid, about: Option<Entity>, forward: ForwardType,
    peers: &[PeerId]) -> Vec<Uid>;
pub fn plan_forwards(entries: &[ForwardItem], sender: Uid)
    -> Vec<(Vec<Uid>, Vec<usize>)>;   // pure; recipients and the entry indexes they get
/// Pure: step 3's rule over a base set, `peer_holders` for the peer types.
pub fn forward_rule(forward: ForwardType, sender: Uid, viewers: &[Uid], peer_holders: &[Uid])
    -> Vec<Uid>;
pub struct ForwardItem { pub forward: ForwardType, pub viewers: Vec<Uid> }
```

1. No `ScenePresence` (041): drop the packet at `trace!`.
2. For each entry in order, run its handlers in registration order; the first `Drop` drops the
   entry and skips the handlers after it (agent: a rejected move must not reach stamina or fall
   damage), otherwise the last `about` that is `Some` wins. Then official
   `onCombatInvocationsNotify`'s table (`official_forward`): `EVT_BEING_HIT` forwards from anyone
   (`should_be_authority` off; 043 routes hits later); `ANIMATOR_STATE_CHANGED`, `FACE_TO_DIR`,
   `SET_ATTACK_TARGET`, `RUSH_MOVE`, `ANIMATOR_PARAMETER_CHANGED`, `SYNC_ENTITY_POSITION`,
   `STEER_MOTION_INFO`, `FORCE_SET_POS_INFO`, `COMPENSATE_POS_DIFF`, `MONSTER_DO_BLINK`,
   `FIXED_RUSH_MOVE`, `SYNC_TRANSFORM`, `LIGHT_CORE_MOVE` and `GRAPPLING_HOOK_MOVE` forward only
   from the entity's authority, the entity read from the payload's `entity_id` when no handler
   named one (an id not in the scene stands for the sender's current avatar, as official swaps a
   missing creature, so it reaches that avatar's viewers; a `Raw` payload has no id and is
   dropped); every other argument is dropped unless a
   handler routes it (official `default`). Of these payloads official moves entities only on
   `FORCE_SET_POS_INFO` (a monster moves to `target_pos`) and `SYNC_TRANSFORM` (position and
   rotation, kept when `isValidRot` fails), and caches `SET_ATTACK_TARGET` and
   `ANIMATOR_PARAMETER_CHANGED`; steer and blink only forward. Our forced position also needs
   the sender's authority and an in-bounds target, stricter than official on purpose so a guest
   cannot teleport the host's monster. Post-3.4, the 7.2 client reads 19 to 21 and 24 to 27 from
   a peer (its received invoke switch), so they forward from the authority the same way; 22
   (`DEBUG_SYNC_MOTION`) has no reader there and is dropped. Known gap: 24
   (`ENTITY_INTERPOLATE_MOVE`), 20 and 26 (the sender's own avatar) forward without a server
   position update, so the server's position can go stale until the next `ENTITY_MOVE`; no
   official rule exists for them. An entry about an entity the sender holds no
   authority over (its `Authority` is another peer; an avatar counts as held by its owner)
   reaches nobody (official `getCreatureNotifyPlayerUid`).
3. Recipients per `ForwardType` (official `FightHandler::getForwardSendPlayerUidVec`, whose base
   set is the players viewing the entity): `TO_ALL` viewers including the sender;
   `TO_ALL_EXCEPT_CUR` viewers minus the sender; `TO_PEER` and `TO_PEERS` the players holding the
   peers in `peers`; every other type (`TO_HOST`, `TO_ALL_GUEST`, `TO_ALL_EXIST_EXCEPT_CUR`,
   `LOCAL`, `ONLY_SERVER`) nobody, as official. The combat entry carries no peer list, so the
   handler passes `&[]` and peer entries reach nobody, logged at `debug!`. The handler computes
   this through `recipients`; the co-op in-game checks confirm the 7.2 client expects it.
4. `plan_forwards` groups recipients that receive the same entry list; each group gets one
   `CombatInvocationsNotify` with its entries in original order, pushed as `Recipient::Players`
   after the whole packet was processed. Entries are re-encoded per receiver version by the gate;
   an entry whose argument has no mapping in a receiver's client version is not delivered to that
   receiver, while same-version receivers get it raw (007).

### Movement (`movement.rs`)

`init` registers `on_entity_move` for `COMBAT_TYPE_ARGUMENT_ENTITY_MOVE`; `on_sync_transform` for
`COMBAT_TYPE_ARGUMENT_SYNC_TRANSFORM` (14): the same steps on the position the typed payload
carries (platforms), minus step 4's out-of-bounds events and step 7's motion state, forwarded
about the entity, so the AOI follows those entities too; and `on_force_set_pos` for
`COMBAT_TYPE_ARGUMENT_FORCE_SET_POS_INFO` (10), forwarded about the entity but moving only a
monster inside the bounds, reporting one outside them (official `FightHandler`; avatars and other
entities stay put). None of the three is speed checked, as official. `on_entity_move`:

1. Payload not `CombatData::EntityMove`, or no `motion_info`, or no `pos`: `Drop` (official reads
   a missing `motion_info` as `MOTION_NONE`, which moves nothing). A rotation outside official
   `Vector3::isValidRot` (an axis not finite or outside -1 to 361): `Drop`. A `MOTION_FIGHT`,
   `MOTION_NONE` or `MOTION_LAND_SPEED` entry from the controller (steps 2 and 3) answers
   `Withhold` before reading a position, wherever it points: official `Entity::setMotionInfo`
   stores no position and runs no speed check, `entityMoveTo` or broadcast for them. A fight
   keeps its state, scene time and seq (`setMotionState` keeps no none or landing state), a
   landing stores neither seq nor scene time because the 7.2 landing carries neither, and the
   current avatar's last valid timer clears (official `Avatar::setMotionInfo`).
2. `entity_by_id(scene, entity_id)`; missing: `Drop` at `trace!` (a client keeps sending for an
   entity it has not unloaded yet).
3. Sender must control it: an avatar must be owned by the sender (`owner_of`); anything else
   must have `Authority` equal to the sender's peer. Otherwise `Drop`, throttled `debug!`.
   A move of the sender's current avatar while it is dead: `Drop`, before step 1's fight, none
   or landing answer (official `processEntityMoveInfo`, "avatar is not alive"; other entities'
   moves still pass). 043 answers through `InfoHooks::dead`.
4. An avatar's `MOTION_FALL_ON_GROUND` with x and z both below `f32::EPSILON` takes the
   avatar's current x and z first (official `Entity::setMotionInfo`, `landing_pos`), so the
   checks below, step 5's speed check included, and step 6 see that position. Position finite
   and `SceneLayout::contains` (official `SceneScriptConfig::isPosValid`, so a
   fall to `die_y` or below fails too); otherwise `MoveRejection::OutOfBounds` and `Drop`, the
   move not applied. For the sender's own avatar emit `AvatarOutOfBounds { uid }` first: official
   `Scene::entityMoveTo` calls `Avatar::checkPosition`, which runs
   `allAvatarDie(PLAYER_DIE_ABYSS)` for the avatar's player. 043's `all_avatar_die` answers the
   event (world-scene cannot call world-combat); the existing death pipeline then revives a
   no-hurt team at its last valid position (041) or at the newest way or slip point in a dungeon
   (050). Nothing is dragged back. No event while the player is transferring (`is_entering`, as
   050's `DungeonPlayerDieReq` refuses then): a stale move from the void would kill a team a
   dungeon revive already set alive. A monster's failed move emits `MonsterOutOfBounds { monster
   }`, during a transfer too: official `Monster::checkPosition` kills a living monster under
   `SubAbyss` (`subCurHpToZero`) and only logs a `MONSTER_BOSS` (`logAbnormalDie`). 043 answers
   it in `kill.rs` (`kill`, `KillHooks::monster_is_boss`). A fight, none or landing move never
   gets here (step 1), so neither `checkPosition` runs for it. `EntityForceSyncReq` and
   `FORCE_SET_POS_INFO` emit `MonsterOutOfBounds` the same way for a monster (official
   `forceSetMotionInfo` and the force set pos branch both reach `entityMoveTo`), and a force
   sync to a non-finite position emits it as one out of bounds, `AvatarOutOfBounds` included
   (official `isPosValid` checks `Vector3::isValid` first).
   Official `onEntityForceSyncReq` asks no control for a movable non-avatar, so any player in
   the scene can force-sync a monster out of the bounds and kill it; the default here does the
   same, and `[game.world] strict_force_sync` limits it to the monster's controller (040).
5. Speed, for the sender's current avatar (official `PlayerAvatarComp::checkMoveSpeed` and
   `checkSceneTimeMoveSpeed`, below): an over-limit move is always logged with the power-of-two
   throttle. With enforcement on it is `MoveRejection::TooFast`, not applied, and answered as
   official `Avatar::checkMoveSpeed`: `ForceDragAvatarNotify { entity_id, motion_info: the
   client's with the server position, scene_time: the move's, last_move_time_ms, delta_time_ms,
   is_first_valid: false }`; the next accepted move sends a bare `ForceDragAvatarNotify {
   is_first_valid: true }`. `SpeedDrag { pending, last_move_ms, back_pos }` on the player holds
   that state; `last_move_ms` is the wall time of every checked move and `back_pos` the server
   position of the last refused one (official `setDragBackPos`). The notify moves nothing on the
   client: the 7.2 client sums `delta_time_ms` (each capped at 500) over drags whose position is
   more than `CONST_VALUE_FORCE_DRAG_BACK_PARAM` value 1 (20 m) from its avatar, and past value 0
   (10 s) answers `ForceDragBackTransferNotify`; `is_first_valid` clears the sum. Official
   `onForceDragBackTransferNotify`, with enforcement on and a `back_pos`, transfers the player in
   place to `back_pos` with the current avatar's rotation (`ENTER_GOTO`, `VISION_MEET`,
   `TransferReason::ForceDragBack`).
6. Apply `Transform`, `Motion`; for the player's current avatar also `PlayerLocation`, and its
   `last_valid_*` by the official rule (`Avatar::setMotionInfo`): a ground state (`STANDBY`,
   `STANDBY_MOVE`, `WALK`, `RUN`, `DASH`, `SKIFF_NORMAL`, `SKIFF_DASH`) arms a wall timer 500 ms
   ahead, a ground move more than 500 ms past it becomes the last valid position and re-arms it,
   so the first one comes more than a second after arming (official, confirmed against
   `Avatar::setMotionInfo`); any other state clears it (`LastValidTimer` on the player, runtime
   only); then check the player's `QuestSceneRanges` (below).
7. `MOTION_NOTIFY` returns `Withhold` after applying: it updates the server copy but is not
   forwarded (official `setMotionInfo`, and AstaPS's 7.2 handler); everything else forwards about
   the entity.

`carry_rider(world, scene, rider, info)` is official `SceneHandler::processVehicleExtraMove`'s
per-rider step, which 048 runs for each seated rider once a vehicle's move is applied: the
rider's current avatar in `scene` takes the vehicle's motion through step 4's kept x and z
(`landing_pos`: a `FALL_ON_GROUND` at x and z below `f32::EPSILON` keeps the avatar's own) and
steps 5 and 6 as the rider's own current avatar move (the speed check under the rider's samples,
then `Transform`, `Motion`, `PlayerLocation`, last valid and quest ranges), as official calls
`setMotionInfo` on the avatar with the vehicle's `MotionInfo`. No bounds check (the vehicle's move passed step 4)
and nothing forwarded. A fight, none or landing motion is step 1's for the rider's avatar, and
any other motion with no position moves nothing. The sight centre is the current avatar's
position, so the rider's view and load anchor follow the vehicle; the 7.2 client sends no move
for a seated avatar, so without this the rider's view stays at the boarding point and misses its
own vehicle (L16-4). Tests: `movement.rs`
`a_carried_riders_avatar_location_and_sight_follow_its_vehicle`,
`a_vehicle_landing_without_a_position_leaves_its_rider_in_place`,
`a_vehicle_fight_move_leaves_its_rider_in_place`,
`a_vehicle_landing_at_zero_keeps_its_riders_x_and_z`.

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveRejection { NotFound, NotController, NotFinite, OutOfBounds, TooFast }

pub(crate) fn check_move(layout: Option<&SceneLayout>, pos: Vec3) -> Result<(), MoveRejection>;
```

### Speed check (`movement.rs`)

The official rule, built with enforcement off by default (human ruling); logging always runs.

```rust
/// Official move types: the limit a motion state is checked against.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MoveType { Normal = 0, Dash = 1, Swim = 2, Fly = 3, PoweredFly = 4, SkiffDash = 5,
                    SkiffPoweredDash = 6 }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeedStep { Check(MoveType), Reset }

/// Pure: `MOTION_FORCE_SET_POS` and `MOTION_QUEST_FORCE_DRAG` reset the samples.
pub fn speed_step(state: MotionState) -> SpeedStep;

/// 017's `open_shen_resources::SpeedLimits`, read at world init; absent: nothing is checked.
#[derive(Resource, Clone, Copy, Debug)]
pub struct MoveSpeedLimits(pub SpeedLimits);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sample { pub last_ms: u64, pub last_pos: Vec3, pub fastest: MoveType }

/// On the player entity, runtime only: one sample per clock, as official.
#[derive(Component, Debug, Default)]
pub struct SpeedSamples { pub wall: Sample, pub scene: Sample, pub taken_in: Option<Entity> }

/// Pure: the planar speed when it is over the fastest move type's limit.
pub(crate) fn over_limit(limits: &SpeedLimits, sample: &Sample, now_ms: u64, pos: Vec3)
    -> Option<f32>;

/// `[game.world]`, inserted by 022 as `WorldSceneConfig { area_polygon_check, speed_check }`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpeedCheckConfig { pub enforce: bool, pub kick: bool }
```

- `speed_step` (official): `MOTION_DASH` and `MOTION_DANGER_DASH` are `Dash`; `MOTION_SWIM_MOVE`,
  `SWIM_IDLE`, `SWIM_DASH`, `SWIM_JUMP` `Swim`; `MOTION_FLY` `Fly`, and so are the 7.2 client's
  glide states `FLY_IDLE`, `FLY_SLOW` and `FLY_FAST` (ecs's `is_gliding`); `MOTION_POWERED_FLY`
  `PoweredFly`; `MOTION_SKIFF_DASH` `SkiffDash`; `MOTION_SKIFF_POWERED_DASH` `SkiffPoweredDash`;
  every other state `Normal`.
- Between two checks a sample keeps the fastest move type seen. `over_limit` divides the planar
  distance from `last_pos` by `max(now - last_ms, 1000)` (official, confirmed) and compares it
  with the limit of that type; a type past the five-entry table uses entry 0 (official
  `getMoveSpeedLimit`). Past `min_window_ms` the sample rolls over to the move's time, type and
  position (the server position when the move was refused). An unseeded sample (`last_ms` 0,
  official) only seeds. The wall sample uses `WallClock`; the scene sample uses the move's
  `scene_time` and always the `Normal` limit (official `checkSceneTimeMoveSpeed`), and skips a
  `scene_time` of 0 (official), one older than the last check, and one more than 5 s ahead of the
  scene's clock (agent: a forged time would blind the check). A sample's `fastest` starts at
  `MoveType::Normal`, as official.
- Transfers: official skips the check while `isInTransfer` and resets both samples in
  `Scene::playerEnter`. Here moves are dropped without `ScenePresence`, so nothing is checked
  between 041's leave and the next `SceneInitFinishReq`; `SpeedSamples.taken_in` restarts the
  samples on the first move in another scene, and `place_player` (below) restarts them on every
  entry and transfer, a same-scene one included.
- `SpeedLimits` comes from `CONST_VALUE_MOVE_SPEED_CHECK_PARAM` (7.2: `1000, 40, 40, 40, 40, 40`),
  read as value 0 the window in ms and values 1 to 5 the limits of move types 0 to 4, checked
  against the 3.4 reader (Progress, 11-26 05:50).
- Over the limit: log uid, speed, limit, move type and motion state. With
  `[game.world.speed_check] enforce = true` (official `is_move_speed_check_drag_player`) the move
  is not applied and the avatar is dragged to its server position as in step 5; with
  `kick = true` (official `is_move_speed_check_kick_player`, which kicks with or without the drag)
  the crate emits `SpeedKick { uid }` once per player, which 032 turns into a kick. Both default
  to false.

Higher crates add `ENTITY_MOVE` handlers after this one (stamina, fall damage in 042 and 043);
they see the entry after it was applied.

### Locations (`location.rs`)

```rust
/// Mirror of the player's current avatar position, kept by movement and transfers.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayerLocation { pub pos: Vec3, pub rot: Vec3, pub last_valid_pos: Vec3,
                            pub last_valid_rot: Vec3,
                            /// The scene `last_valid_*` belongs to; None until `place_player`.
                            pub last_valid_scene: Option<Entity> }

/// 041 calls this on every scene entry and transfer: `PlayerLocation` at `pos` (last valid
/// too, in `scene`), `LastValidTimer` cleared, `SpeedSamples` removed.
pub fn place_player(world: &mut World, player: Entity, scene: Entity, pos: Vec3, rot: Vec3);

/// Player-scope saved state (official PlayerSceneCompBin fields 3 to 6).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct SavedPresence { pub cur_scene: Option<SceneId>, pub prev_scene: Option<SceneId>,
                           pub prev_pos: Vec3, pub prev_rot: Vec3,
                           /// Set by 041's `set_return_location`: the next `Resume` goes to prev.
                           pub resume_at_prev: bool }
```

A wall timer every 5 s (agent) pushes `WorldPlayerLocationNotify` to every world player and
`ScenePlayerLocationNotify` to each scene's players, only when the world has more than one player
(agent; single-player clients do not need it). 041 writes `SavedPresence` on scene changes.

```rust
/// Ranges a quest registered for this player (quest exec through 032); runtime only.
#[derive(Component, Clone, Debug, Default)]
pub struct QuestSceneRanges(pub Vec<QuestSceneRange>);
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QuestSceneRange { pub quest: QuestId, pub scene_id: SceneId, pub center: Vec3,
                             pub radius_m: f32 }

pub fn register_quest_scene_range(world: &mut World, uid: Uid, range: QuestSceneRange);
pub fn unregister_quest_scene_range(world: &mut World, uid: Uid, quest: QuestId);
```

When the current avatar is outside a registered range (another scene included), the movement
check drops the range and emits `LeftQuestSceneRange { uid, quest }` once. The quest side
registers again on `PlayerPhase::Spawned`, as with dynamic groups.

### Areas (`area.rs`)

```rust
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CurrentArea { pub scene: SceneId, pub level1: AreaId, pub level2: AreaId }

pub(crate) fn on_enter_world_area(world: &mut World, ctx: &HandlerCtx, req: EnterWorldAreaReq)
    -> EnterWorldAreaRsp;

/// Cached fact on the owner's player entity, written only by 032 from 057's unlock events.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct SceneUnlockFacts { pub unlocked_scenes: BTreeSet<SceneId>,
                              pub forces: BTreeMap<SceneId, BTreeSet<u32>> }
```

The client reports area entry; the answer follows official `PlayerSceneComp::enterArea`. No
`ScenePresence`: `FAIL`. `area_type` 1 takes `area_id` as the level 1 area; `area_type` 2 looks
`area_id` up among the `LEVEL_2` rows' `areaID2` (none: `FAIL`) and takes that row's `areaID1` as
level 1; any other `area_type` answers success and records nothing. Then, as official,
`CurrentArea` is cleared before the level 1 lookup, so a failed lookup leaves the player with no
area. The level 1 area must be a `LEVEL_1` row's `areaID1` (none: `FAIL`) and listed in a
city's `areaIdVec` (official `findAreaCityId` over `CityConfigData`, 017's `CityRow`; none:
`FAIL`, the area already cleared).
Then `CurrentArea` is recorded, `WorldAreaEntered` emitted and the request echoed. Official never
checks the row's scene. With `[game.world] area_polygon_check = true` (off by default; stricter
than official) the row must be of the player's current scene, and the current avatar's
`PlayerLocation.pos` inside the level 1 area's polygon (017's `WorldAreaShapes` from
`BinOutput/Scene/WorldArea`, tested with official `isInSimplePolygon` on x and z, which agrees
with `checkPointInLevel1Area`'s 0.001-tolerant strip test away from edges), else
`AREA_NOT_IN_SCENE`. As in official `checkPointInLevel1Area`, an area without a polygon fails the
check: with the switch on, the 18 scene 3 `LEVEL_1` areas the 7.2 pack has no shape for are
refused.
`login_area(tables, scene, pos, held)` gives 041's login entry its area, as the 7.2 client mostly
reports none after a relog: the first level 1 polygon of `scene` holding `pos` whose area a report
could enter (a `LEVEL_1` row of that scene, in a city), keeping `held`'s level 2 area when its
level 1 matches; with no such polygon, `held` when it is of `scene` and its level 1 has no polygon
there (a scene without shapes keeps it). No `WorldAreaEntered`; the next report replaces it.
Official 3.4 clears the area on leaving a scene and waits for the report (agent pick, V9-1).
Area and force unlocks and scene locks
are 057's records (`scene_progress`, which sends `SceneAreaUnlockNotify`). This crate reads
`SceneUnlockFacts` for `is_locked` in `PlayerWorldSceneInfoListNotify` and for
`SceneForceUnlockNotify`, both sent in 041's burst and again by a react system on
`Changed<SceneUnlockFacts>` of the owner, wherever the owner is (an owner between scenes is left
out of the list and gets both from its burst): the scene list to every world player in a big
world, only when
`unlocked_scenes` moved since the last change and never on the first write, which 032 makes on
spawn (official `broadcastPlayerWorldSceneInfoListNotify`
runs after `unlockPlayerWorldScene` and `lockPlayerWorldScene`, never after a force change), then,
through `WorldSceneListSent` and 032's seam, to every player in the owner's home when it is loaded
(the same broadcast's `getMyHomeWorld` step; a tag change in a big world takes the same path), and,
for every force added or removed, one `SceneForceUnlockNotify` with `is_add` or one
`SceneForceLockNotify` to every player of that scene (official `Scene::unlockForce` and
`lockForce` through `notifyAllPlayer`; an unlock without `is_add` is the full list sent on entry,
so removals never use it). A scene not spawned has no players, so its changes send nothing,
and the first write sends no forces either (the entering owner's burst carries them).
`ShownUnlocks`, runtime only, on the owner, holds the last state. A scene no save keeps (a dungeon,
a home) holds its forces in `InstanceForces` on the scene entity instead, moved by
`unlock_instance_force` and `lock_instance_force` and cleared by `reset_instance_forces`
([053's Forces](053_SCRIPT_LIB.md#forces-fnsforcers)).

`GetScenePointReq` and `GetSceneAreaReq` (official `SceneHandler`) are answered in 032's
`src/open-shen-game/src/seam/scene.rs`, since 057 owns the records: `belong_uid` must be the sender
or a player in this world (official: any online player), and for `GetSceneAreaReq` 0 means the
sender; otherwise `FAIL`. Official `getAllUnlockedPoint` and `getAllUnlockedArea` fill the lists
from the records of `belong_uid`: both answers echo `scene_id` and are filled by 057's
`fill_scene_point_rsp` and `fill_scene_area_rsp`
(`crates/open-shen-player-core/src/scene_progress/`); official `GetScenePointRsp` never sets `belong_uid` or `is_relogin`.

Ids passed side by side in this crate are newtypes in `ids.rs`: `AreaId(pub u32)`,
`WeatherAreaId(pub u32)`, `SceneTagId(pub u32)`, `LevelTagId(pub u32)`. Intent payloads from 059
carry plain `u32`; 032's executors wrap them. `WeatherAreaId` holds a weather row's `areaID`, not
its `weatherAreaId`: official `findWeatherExcelConfig` and `SetWeatherAreaState` key by `areaID`.

### Weather (`weather.rs`)

```rust
/// The open height area the player stands in (official `weather_area_wtr_`), its climate, and
/// `prev`, the last `weatherAreaId` entered (`prev_weather_area_id_`); area 0 is none.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlayerWeather { pub area: WeatherAreaId, pub climate: ClimateType, pub prev: u32 }
/// Official `check_climate_position_`.
#[derive(Component)] pub struct ClimateCheck(pub Vec3);

/// Official `ClimateType` codes, 0 to 7 (`CLIMATE_NONE` to `CLIMATE_DESERT`); not in the base schema.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClimateType(pub u32);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WeatherLock { #[default] Free, Locked }

/// The owner's `IS_WEATHER_LOCKED` mirror, which official reads only in the forecast refresh.
pub fn lock_weather(world: &mut World, lock: WeatherLock);
pub(crate) fn weather_notify(world: &World, player: Entity) -> SceneAreaWeatherNotify;
```

`SetClimateArea { uid, scene_id, area_id, climate_type }` (059) runs `modify_climate_area` on
the exec's scene with a meter inherit ratio of 0, as official `MODIFY_CLIMATE_AREA` does, in the
player's own world only (official `findScene` reaches the player's own scenes).

A player's `PlayerWeather` comes from position (human pick, 11-19-2026: official, banked):
official `updateCurrentWeatherArea` with the area `weather_area_at` finds at the player's
`PlayerLocation`, which replaces a different area, moves `prev` to a non-empty one's
`weatherAreaId` and sends `SceneAreaWeatherNotify` while the player has a `ScenePresence`. It
runs on `join_scene` with no `prev` (official `playerEnter`), with no area on `leave_scene`
(`playerLeave`), on a 1 s wall timer for each player in a scene and not `Entering` that has
moved past 0.5 m on the plane or 10 m up or down from its `ClimateCheck` (official
`updateClimateMeter` and `check_climate_position_`, with `prev`), for every player of the scene
after `open_weather_area` with no `prev` (`onAddWeather`), and for the players standing in the
area after `close_weather_area` with their `prev` (`WeatherArea::removeAllPlayers`), and from
053's `EnterWeatherArea` through `enter_weather_area`, which gives a player an open height area
of the scene wherever it stands (`WeatherAreaNotOpen` otherwise). There is no
per-player set: official `SetWeatherAreaState` opens and closes the scene's area (053). The
climate is the row's `defaultClimate` (7.2's `CLIMATE_VOLCANO_OUTSIDE` is the 7.2 client's
code 8; an unknown name stays `CLIMATE_NONE`), or the forecast's rolled one (below). The weather
lock is the owner's; official reads it only to hold the forecast refresh. 045's `ChangeEnviroWeather` opens no
area: official `changeEnviroWeatherHander` sets `abilityClimateType` and `transDuration` on the
action's area (else the player's current one) and notifies, which needs a climate setter on the
weather area, not built yet. The notify follows official `WeatherArea::toClient`:
`weather_area_id` is the row's `areaID`, `climate_type` the climate, and no
`weather_gadget_id`, which official never sets. A row of another scene than the player's is sent
as the empty notify, as official sends a player with no weather area in its scene. Also sent at
`EnterSceneDoneReq` (041, official `notifyCurrentWeather`).

Weather by position (human, 11-19-2026: "Build in M2"), for 046's `weathers` load gate:

```rust
/// The Normal load mesh cell holding a position, corners on x and z.
pub struct MeshCell { pub low: Vec2, pub high: Vec2 }
/// Official `weather_area_map_` (height areas, a row's `areaID`) and `closed_weather_area_set_`
/// (a row's `weatherAreaId`) of one scene.
pub struct WeatherAreas { pub open: BTreeSet<WeatherAreaId>, pub closed: BTreeSet<u32> }
impl WeatherAreas { pub fn init(self, tables: &SceneTables, scene: SceneId) -> Self; }
pub fn scene_weather_areas(world: &World, scene: SceneId) -> WeatherAreas;
/// Official `Scene::addWeatherArea` and `removeWeatherArea` on `scene`.
pub fn open_weather_area(world: &mut World, scene: SceneId, area: WeatherAreaId)
    -> Result<(), SceneError>;
pub fn close_weather_area(world: &mut World, scene: SceneId, area: WeatherAreaId)
    -> Result<(), SceneError>;
/// Official `ScriptLib::EnterWeatherArea`: `player` takes `area` if it is open in `scene`.
pub fn enter_weather_area(world: &mut World, scene: SceneId, player: Entity, area: WeatherAreaId)
    -> Result<(), SceneError>;
/// Official `findWeatherAreaByPosition`: the open height area's row at `pos`.
pub fn weather_area_at<'t>(tables: &'t SceneTables, scene: SceneId, pos: Vec3, cell: MeshCell,
                           areas: &WeatherAreas, prev: Option<u32>) -> Option<&'t WeatherRow>;
/// Official `Scene::findWeatherByPosition`: `weather_area_at` with no `prev`, `NONE` with none;
/// the row's `forced` climate (034's `weather` command) over its default.
pub fn climate_at(tables: &SceneTables, scene: SceneId, pos: Vec3, cell: MeshCell,
                  areas: &WeatherAreas, forced: Option<&ForcedClimates>) -> ClimateType;
/// The scene script's Normal mesh cell of a position; world-group installs it.
#[derive(Resource, Default)]
pub struct WeatherCells(pub Option<fn(&World, SceneId, Vec2) -> Option<MeshCell>>);
```

The shapes are 017's `weather_areas` (`Scripts/Scene/<s>/scene<s>_weather_areas.json`, keyed by
`area_id`, which is a row's `weatherAreaId`). Official `rewriteWeatherAreaConfig` files every
area into the cells of the Normal static group mesh it covers: a border cell is one an edge
touches (`calcCoveredCoordinateByPolygon`, `isGridIntersectLineSegment`), an inner cell one no
edge touches whose centre is inside. 046 passes the cell holding `pos` (none outside its mesh,
where official has no grid and the climate is `NONE`), and installs the same lookup as
`WeatherCells` for players, so the cell list is computed per call instead of stored. Official
`findWeatherAreaByPosition`:

1. Candidates are the areas whose border or inner cells hold the cell, highest priority first
   (the priority of the area's rows), ties to the higher `area_id`.
2. An area in the scene's closed set is skipped (official `isWeatherAreaClosed`).
3. In a border cell an `isAccurateBorder` area needs `pos` inside its polygon; any other area
   matches there only as `prev`: skip it otherwise.
4. With `isUseHeightBorder`, `pos.y` must lie from `bottom` to `top`: skip it otherwise.
5. The first area left picks its height area (official `findHeightAreaIdByWeatherAreaIdAndHeight`):
   its rows by `maxHeightStr` (unset is no ceiling), the first whose ceiling is at or above
   `pos.y`, else the highest. Its climate is the row's `defaultClimate`; a `weatherAreaId` with
   no rows, or a height area not in the scene's open set, is `NONE` (official `findWeatherArea`
   returns null) with no next candidate.

The scene's open and closed areas are `scene_weather_areas`: for a World or Room scene (official
`isPlayerScene`) the owned world's `OwnedScene.weather_areas`, absent until an open or close and
saved as official `PlayerWorldScene` does; for any other scene `SceneWeather` on its root while
spawned, never saved. A read returns the stored state as is, else `init` over an empty state.
`init` runs over the stored state once, when `get_or_spawn_scene_of_kind` spawns the scene, as
official `Scene::init` calls `initWeatherArea` after `fromBin`; running it per read would close
again a weather area whose other height area is shut after one of them was opened.
Official `RoomScene::initWeatherArea` is a no-op, so a Room scene inits nothing and has no open
area unless one is opened in it. Official `RoomScene::findWeatherAreaByPosition` looks the area
up in the main world scene at the room's position in the world
(`JsonConfigMgr::findRoomPositionInWorld`); no room position table exists, so that is not built
and a player in a room has no weather area (7.2 ships no room weather shapes either).
`init` is official `initWeatherArea` over the loaded state: each row of the scene whose height
area is not open and whose weather area is not closed opens its height area when
`isDefaultValid`, else closes its weather area, in ascending `areaID` (official walks a hash
map; no 7.2 weather area mixes valid and invalid rows). `open_weather_area` refuses a missing
row (`UnknownWeatherArea`) or an open height area (`WeatherAreaOpen`), else opens it and takes
its weather area out of the closed set; `close_weather_area` refuses a height area not open
(`WeatherAreaNotOpen`), else closes it and puts its whole weather area in the closed set; then
the players move as above. With the owner away, or another scene not spawned, the state is not
kept. 059's weather execs pass the row's scene (official `getPersonalScene`), 053's
`SetWeatherAreaState` the frame's scene. The polygon test is `AreaPolygon::contains`, not official's 0.001-slack
strip test (`InteriorCheckablePolygon`); they differ on the edge only.

### Forecast refresh (`forecast.rs`)

Official `WeatherArea::refreshWeatherArea`, `randWeather`, `randNextWeather` and
`PlayerWorldScene::refreshWeatherOnTime`, each 3.4:

```rust
/// Official `WeatherArea`'s rolled state, for a row without `isUseDefault`.
pub struct AreaForecast { pub climate: ClimateType, pub next_climate_time: u64, pub forecast: VecDeque<ClimateType> }
// WeatherAreas gains `forecasts: BTreeMap<WeatherAreaId, AreaForecast>`, open height areas only.
pub(crate) enum Refresh { Hour, Enter, Query, Init }   // official RefreshWeatherType 1, 2, 3, 5
pub(crate) fn roll(state: &mut AreaForecast, row: &WeatherRow, tables: &SceneTables, game_time: u64,
                   interval: u64, rng: &mut WorldRng);
pub(crate) fn rand_next_weather(tables: &SceneTables, row: &WeatherRow, prev: ClimateType,
                                rng: &mut WorldRng) -> ClimateType;
pub(crate) fn refresh_weather_areas(world: &mut World, scene: SceneId, areas: &[WeatherAreaId], refresh: Refresh);
pub(crate) fn refresh_weather_on_time(world: &mut World);
```

- Game time is the world clock in game minutes (`game_minutes`); the interval is
  `CONST_VALUE_WEATHER_INTERVAL` (8 in 7.2) times official `getGameHourSeconds`, 60 game minutes,
  so 480. A zero or missing interval refreshes nothing (official logs `interval_seconds is 0`).
- A refresh skips a row with `isUseDefault` (its climate is always `defaultClimate`), and does
  nothing with the owner away or the owner's weather lock on (official `getOwnPlayer` and
  `getIsWeatherLocked`). The lock is the owner's prop 10007: 032's seam mirrors it into
  `OwnedWorld.weather_lock` on every change and on the owner's spawn, as this crate cannot read
  054's props.
- `roll`: the next change is the first interval boundary after the game time. Past
  `next_climate_time`, forecast entries are popped into the climate, each adding one interval,
  while the time stays before the next change; if it still does, the climate is the default
  (a fresh area, `next_climate_time` 0) or `randWeather` (`randNextWeather` from the default),
  and `next_climate_time` becomes the next change. The forecast is then refilled to
  `FORECAST_COUNT`, each entry rolled after the one before (the climate for an empty list).
  Before `next_climate_time`, a time set back pulls it down to the next change.
- `rand_next_weather`: the row's `templateName` row for `prev`'s name in
  `WeatherTemplateExcelConfigData` (017's `weather_templates`), odds in climate order sunny (1) to
  desert (7); a float in 0 to the total, then the first climate whose odds cover what is left.
  No template row, a zero total or a code past desert gives the row's `defaultClimate`.
- `FORECAST_COUNT` is 12. Official `getWeatherForcastNum` is an inline getter no 3.4 decompile
  holds (`079#weather-forecast-count`); 12 is AGS-GC's (agent pick, whose `RefreshWeatherType`
  values match the official branches). It changes only how long the list is: with one entry or
  more each change follows the one before.
- Callers: `init_scene_weather` at scene spawn and `open_weather_area` (`Init`, official
  `WeatherArea::init` from `addWeatherArea`); `update_current_weather` on the area entered
  (`Enter`, official `enterWeatherArea`), before its climate is read; the hour timer,
  `force_set_game_time` and `skip_game_time` call `refresh_weather_on_time` (official
  `onGameTimer` and `forceSetGameTime`): `Hour` on each area a player of the main scene stands
  in, then `Query` on the scene's other open areas (agent pick: official rolls those on a read,
  `findWeatherByPosition`, but every reader here borrows the world). `close_weather_area` drops
  the area's forecast, as official deletes the `WeatherArea`.
- After a refresh, an area whose rolled climate moved updates `PlayerWeather.climate` of the
  players standing in it; only `Hour` sends them `SceneAreaWeatherNotify` (official
  `notifyWeatherToPlayers`). `Hour` and `Enter` in a World scene emit `WeatherChanged { scene }`,
  which world-gadget turns into `on_weather_change` (official `SceneEnvAnimalComp::onWeatherChange`,
  049).
- Reading: an open area's climate is the forced one (034's `weather`), else its forecast's,
  else `defaultClimate`. An area never rolled (locked, or the owner away since it opened) reads
  its default where official reads `CLIMATE_NONE` (agent pick, so a locked prologue world keeps
  the climates it had).
- Tests: `forecast.rs` `the_first_refresh_takes_the_default_and_forecasts_from_the_template`,
  `each_interval_passed_takes_the_next_forecast_climate`,
  `a_forecast_run_dry_rolls_the_change_from_the_default`,
  `a_clock_set_back_pulls_the_next_change_back`,
  `a_climate_without_template_odds_is_followed_by_the_default`,
  `a_roll_picks_only_climates_with_odds`, `the_weather_interval_is_its_hours_in_game_minutes`,
  `the_game_hour_past_a_change_moves_the_area_and_notifies_who_stands_in_it`,
  `a_locked_weather_holds_the_area_on_its_default`,
  `entering_an_area_past_its_change_takes_the_next_climate`,
  `closing_an_area_drops_its_forecast_and_opening_starts_it_again`,
  `a_forecast_query_answers_the_climate_then_the_forecast_and_the_next_change`,
  `a_forecast_query_past_a_change_rolls_the_area_without_a_notify`,
  `a_forecast_query_for_an_area_not_open_fails`, `a_locked_weather_answers_the_default_alone`,
  `the_gm_forecast_count_overwrites_the_first_forecasts_after_the_forced_climate`,
  `a_gm_forecast_count_stops_at_the_end_of_the_forecast`,
  `an_area_never_rolled_has_no_forecast_to_overwrite`; `persist.rs` round trip with a
  forecast. In-game: WLD-394, WLD-80 and WLD-288 in `docs/CATALOGUE.md`.
- `SceneWeatherForcastReq` (official `SceneHandler::onSceneWeatherForcastReq`, 3.4):

  ```rust
  pub(crate) fn on_scene_weather_forcast(world: &mut World, ctx: &HandlerCtx,
                                         req: SceneWeatherForcastReq) -> SceneWeatherForcastRsp;
  pub fn force_forecast(world: &mut World, player: Entity, climate: ClimateType, count: usize) -> usize;
  ```

  The area is a height area of the world's main scene (official `findMainWorldScene`, then
  `findWeatherArea`); a world with no main scene or an area not open answers `RET_FAIL` (-1) and
  nothing else. Otherwise a `Query` refresh on that area (official `REFRESH_WEATHER_FORCAST`: no
  notify, no `WeatherChanged`, a moved climate still updates `PlayerWeather.climate`), then
  `RET_SUCC` with `next_climate_time` (0 for an area never rolled) and `forcast_climate_list`,
  the area's climate first (forced, else rolled, else default: official `getClimateType`, which
  the ability climate does not touch), then its forecast. Agent pick: official reads the asker's
  own world (`my_player_world_ptr_`), which a guest's host world task does not hold, so a guest
  gets the host's main scene.
- `force_forecast` is the count of official GM `WEATHER <climate> [count]`
  (`WeatherArea::setCurrentWeatherTypeByGm`): the first `count` forecast entries of the player's
  height area become `climate`, returning how many it found; an area with no forecast (never
  rolled, `isUseDefault`) has none. 034's `weather` calls it after `force_climate`.

### Climate meter (`climate.rs`, `climate_rates.rs`)

Official `PlayerBasicComp`'s climate half: `updateClimateMeter`, `onClimateAreaChange`,
`updateClimateMeterByCurAreaClimate`, `changeCurJsonClimateType` and
`calcCurrentClimateServerBuffs`. It runs only with `[game.world] climate_meter` (022), on by
default since 045's `ResistClimateMixin` resists it through `ClimateResistHook`.

```rust
/// Official `PlayerBasicComp`'s climate fields; a player without one reads as fresh.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct ClimateMeter {
    pub climate_type: u32,   // official cur_json_climate_type_
    pub meter: f32,
    pub area_id: u32,
    pub area_type: u32,      // official cur_area_climate_type_
    damping: Damping,        // official rest_climate_damping_time_ms_, -1 is Unset
    check: Option<Vec3>,     // official check_climate_position_
}
pub enum ClimateCause { Tick, AreaChanged { meter_inherit_ratio: f32 } }
pub struct ClimateBuffs { pub add: BTreeSet<u32>, pub del: BTreeSet<u32> }
/// Emitted whenever a player's meter, type, area or area type moved; 032 writes the props
/// and refreshes the team buffs.
pub struct ClimateChanged { pub player: Entity }

impl ClimateMeter {
    pub fn restored(climate_type: u32, meter_prop: i64, area_id: u32, area_type: u32) -> Self;
    pub fn meter_prop(&self) -> i64;
    pub(crate) fn update_by_area(&mut self, rates: &ClimateConfig, inherit: f32) -> bool;
    pub fn server_buffs(&self, rates: &ClimateConfig) -> ClimateBuffs;
}
pub fn climate_area_at(world: &World, scene: SceneId, pos: Vec3, prev_type: u32) -> u32;
pub(crate) fn update_climate(world: &mut World, player: Entity, cause: ClimateCause);

/// 017's `SceneTables::climate` (open-shen-resources): official `ConfigClimate`'s server half.
pub struct ClimateConfig {
    pub length: f32, pub threshold_ratio: f32, pub damping_ms: u64, pub fade_speed: f32,
    pub speeds: BTreeMap<u32, f32>,          // per type with a template; absent is no rise
    pub debuffs: BTreeMap<u32, Vec<u32>>,    // team buff ids, [level 1, level 2]
    pub area_buffs: BTreeMap<u32, Vec<u32>>,
}
pub fn rates(world: &World) -> &ClimateConfig;
```

- The rates are the 7.2 client's `ConfigClimate`, which the pack carries as
  `Server/ConfigClimate.json` (`common.length` 100, `thresholdRatio` 1, `miscs` damping 1 s and
  fade 5 per tick, `debuffs`, `areaBuffs`, and each template's `climateType` with
  `temperatureOptions.speed`). 017 reads it into `SceneTables::climate`: the damping in whole
  milliseconds (official `damping_time * 1000 + 0.5`), and a type two templates name or an
  unknown type name fails the load (official `loadClimateConfig`'s "same climate_type not
  supported yet"). A template without `climateType` reads as `Normal`, as official
  `ConfigClimateInfo`'s default. An absent file loads empty, as the other optional `Server/`
  files do, so no meter rises and a trans meter never fills (official fails the load instead).
  As official `updateClimateMeter`, a meter is checked for full only on a tick that changed it.
  Not ported: official `checkClimateConfig`'s check that each debuff id is in the buff table
  (needs 017's buff table here; a bad id shows only as the team buff warning), and its keeping
  only templates whose `$type` is `ConfigClimateInfo` (every 7.2 template is one). That file is
  client data, not 079.
- The shapes are 017's climate areas: an xz polygon (the file's `y` is world z) with `bottom`
  and `top`. `climate_area_at` is official `getClimateAreaIdByPos`: first an open area whose
  type is `prev_type`, then any open area of another type, each needing `pos.y` from `bottom` to
  `top` and `pos` inside the polygon (`AreaPolygon::contains`); 0 for none. Official walks the
  areas its climate grid files in the cell; the areas here go in id order, which differs only
  where two areas overlap.
- A player in a scene and not `Entering` gets a 1 s timer on its own game clock when it spawns
  (official `climate_meter_timer_`, a `PlayerTimer`), so a paused player's meter waits.
  `update_climate` with `Tick`, or with `AreaChanged` from `modify_climate_area` for each player
  of the scene (official `onClimateAreaChange`; 053's `CloseClimateArea` passes 0,
  `ModifyClimatePolygonParamTable` its `meter_inherit_ratio`):
  1. On an area change, or when the player moved past `next_check` (the weather's rule), the
     area and its type are looked up again; an area type change counts as a change, and so does
     an area id change.
  2. On a tick, or when the area type changed, unless the player's client lock is on (official
     skips `updateClimateMeterByCurAreaClimate` under `is_game_time_locked_by_client_`, though
     the area is still looked up), `update_by_area` runs with the ratio (0 on a
     tick, official `value_or(0)`). In an area of the meter's own type the meter rises by the
     type's speed up to `length` (official `total_ratio` is 1 with no resist mixin; a type
     without a speed holds). In an area of another type the meter is scaled by the ratio and
     the type taken. Outside every area (type 0) an empty meter falls back to type 0; otherwise
     the damping arms at `damping_ms`, counts down a second per tick, and once spent the meter
     fades by `fade_speed`.
  3. Any change emits `ClimateChanged`. 032 then writes `CUR_CLIMATE_METER` (10035, official
     `buildHundredIntProp`, `(int)(100 * meter)`), `CUR_CLIMATE_TYPE` (10036),
     `CUR_CLIMATE_AREA_ID` (10037) and `CUR_CLIMATE_AREA_CLIMATE_TYPE` (10038) through 054's
     `set_prop`, whose round notify leaves the unchanged ones out, and refreshes the team buffs
     (official `refreshCurrentClimateServerBuffs`): `server_buffs` deletes every listed buff
     but the type's first debuff, its second once the meter reaches `length * threshold_ratio`,
     and the area type's area buffs; 042's `del_team_buff_id` drops a held deleted one and
     `add_team_buff` adds a missing added one (`ServerBuffChangeNotify`).
- 032 also refreshes the buffs on `EnteredScene` (official `onPostEnterSceneEvent`) and, at
  login, restores the component from the saved props (official saves the type and the meter
  in `PlayerBasicCompBin`; the props here keep hundredths).
- A full meter whose type and area type are both trans climates (official `isTransClimate`:
  `TransClimate`, `TsurumiMist`, `TsurumiRegionalMist`) resets (official
  `resetCurClimateMeter`: meter 0, type `Normal`) and emits `ClimateMeterFull` (official
  `ClimateMeterFullEvent`). 032 then runs official `checkTransferPlayerOnTransClimateFull`: the
  area's `transPoints` (017) with a point config, the unlocked one nearest on the plane, else the
  first, through `begin_transfer` with `ENTER_REASON_TRANS_CLIMATE` (73),
  `TSURUMI_MIST_CLIMATE` (75) or `TSURUMI_REGIONAL_MIST_CLIMATE` (76) by the area type.
- Built since: the watcher's `triggerEnterClimateAreaEvent` listener (`EnterClimateArea` in
  `crates/open-shen-player-watcher/src/table/world.rs`), the `ChangeClimateAreaEvent` quest
  trigger (`crates/open-shen-player-quest/src/trigger.rs`), 045's `AddClimateMeter` and
  `ResetClimateMeter` (official `changeCurClimateMeter`, `resetCurClimateMeter`;
  `crates/open-shen-world-ability/src/exec/actions/climate.rs`) and the resist ratio (045's
  `ResistClimateMixin` through `ClimateResistHook`), and the area play type below.
- The area play type (`area_play.rs`) is official `PlayerSceneComp`'s `last_area_play_type_`:
  an `AreaPlay` component (`None`, `Climate`, `RegionalPlay`, official `AreaPlayType`) saved as
  `ScenePresenceCompBin.last_area_play_type` (7), as official `PlayerSceneCompBin` saves it.
  `ClimateAreaChanged` now carries the area type and a meter type change emits
  `ClimateTypeChanged { uid, climate_type }` (official `ChangeClimateTypeEvent` from
  `changeCurJsonClimateType`), after the area's events and before `ClimateMeterFull`, so the
  area play notifies precede the trans move as in official `updateClimateMeter`; the queued
  `PlayerPropNotify` goes at the settle's end, after them too. 032 routes both: `on_climate_area_changed` (official `onChangeClimateArea`) sets `Climate`
  for any nonzero area type; `on_climate_type_changed` (official `onChangeClimateType`) sets
  `Climate` for a nonzero type, and type 0 sets `None` only from a held `Climate`. Each set, a
  repeated one included, sends `AreaPlayInfoNotify` (official `notifyAreaPlayData`) to the player,
  and the login burst sends it at `RANK_SCENE` (official `notifyAllData`). With `climate_meter`
  off no climate event can clear a saved `Climate`, so a spawn drops it to `None` first
  (`drop_saved_climate`).
- Official `onRegionalPlayStatusChange` (`on_regional_play_status`): 069's plays report each
  enable, disable and region change through its `RegionalPlayHooks`, which 032 points here with a
  `RegionalPlayStatus { enabled, in_region, is_last }`. An enabled play sets `RegionalPlay` when
  in its region, or over `None` when outside it; a disabled play clears `RegionalPlay` to `None`
  only when it is the player's last play; each set sends the notify. `notify_area_play` fills
  `detail_play_type` under `RegionalPlay` from a `LastRegionalPlayType(fn(&World, Entity) ->
  u32)` resource, 069's `last_play_type` (official `getLastPlayType`: the last play's type, 2500,
  2600 or 3000 in 3.4, even once it ended; 0 without the resource). The 3.4 order puts the area
  notify before the play's own `RegionalPlayInfoNotify`; the hook keeps it.

Tests (`climate.rs`): `a_meter_rises_by_its_type_speed_and_stops_at_the_length`,
`entering_another_type_scales_the_meter_and_takes_the_type`,
`a_type_without_a_speed_holds_its_meter`,
`outside_every_area_the_meter_waits_out_the_damping_then_fades`,
`an_empty_meter_outside_every_area_falls_back_to_normal`,
`the_first_debuff_follows_the_type_and_the_second_the_threshold`,
`the_area_buffs_follow_the_area_type_and_every_other_listed_buff_goes`,
`the_meter_prop_is_hundredths_truncated`,
`the_area_at_a_position_prefers_the_previous_type_then_any_other`,
`a_closed_area_or_one_out_of_its_heights_is_not_found`,
`walking_into_an_area_takes_its_id_and_type_and_emits_a_change`,
`closing_an_area_rechecks_the_players_of_its_scene`,
`only_a_move_of_the_meters_type_emits_a_type_change`,
`draining_the_meter_emits_a_type_change_to_normal`,
`an_ability_filling_a_new_trans_type_emits_that_type_then_normal`,
`an_ability_filling_a_trans_meter_emits_its_type_moves_before_the_full_meter`,
`walking_into_a_trans_area_emits_the_area_then_the_type_then_the_full_meter`; `area_play.rs`:
`a_climate_area_sets_the_climate_play_even_when_held`,
`a_climate_type_sets_the_climate_play_and_normal_clears_only_a_held_one`,
`the_codes_follow_the_clients_area_play_types`,
`a_climate_type_change_stores_the_play_and_notifies_the_player`,
`a_climate_area_of_no_type_leaves_the_play_unsent`,
`with_the_meter_off_a_spawn_drops_only_a_saved_climate_play`,
`with_the_meter_on_a_spawn_keeps_a_saved_climate_play`,
`an_enabled_regional_play_takes_the_panel_in_region_or_over_none`,
`only_the_last_regional_play_ending_clears_its_panel`,
`the_regional_play_panel_carries_the_last_play_type`; `persist.rs`:
`presence_round_trips_the_area_play`. The props, the buffs, the timer and the area play notify
are in-game checks (`docs/CATALOGUE.md`).

### Time (`time.rs`)

Scene time is the scene's `PausableClock` (020). Game time, the in-game clock of day, its lock and
`ChangeGameTimeReq` belong to this crate, since 001 section 2 gives time to world-scene; 054 keeps
only the player's pause. Game time is a `PausableClock` on the `WorldRoot` entity, one game
minute per real second (AstaPS's `World.getTotalGameTimeMinutes`):

```rust
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TimeLock { #[default] Running, Locked }

pub const MINUTES_PER_DAY: u32 = 1440;
pub fn game_minutes(world: &World) -> u64;                       // total; % 1440 for the day
pub fn set_game_time(world: &mut World, minute_of_day: u32, extra_days: u32);   // no-op if locked
pub fn force_set_game_time(world: &mut World, minute_of_day: u32, extra_days: u32);
pub fn lock_game_time(world: &mut World, lock: TimeLock);        // 054's prop mirrored by 032
pub fn set_paused(world: &mut World, uid: Uid, state: ClockState);   // 054 PauseChanged via 032
pub fn set_client_lock(world: &mut World, player: Entity, lock: TimeLock); // 054 via 032
pub(crate) fn on_change_game_time(world: &mut World, ctx: &HandlerCtx, req: ChangeGameTimeReq)
    -> ChangeGameTimeRsp;
```

- The game clock runs only when the lock is `Running` and the world is not paused. A pause counts
  only in `WorldMode::Single` and only from the owner (official and AstaPS); it also pauses every
  scene clock, so `SceneTimeNotify.is_paused` follows.
- The owner's pause intent is kept in every mode (`WorldState.owner_pause`) and applied only in
  single mode, so a pause or resume sent in multi mode counts once the world is single again
  (official `PlayerBasicComp::isPaused` masks the stored flag in multiplayer).
- The client's lock (official `setIsGameTimeLockedByClient`): 054 takes `ClientLockGameTimeNotify`
  (4743; the 7.2 client sends `is_lock` true only as a talk with `lockGameTime` opens, and an
  empty notify at every talk end) and 032 routes its `ClientTimeLockChanged` to
  `set_client_lock`. It is per player and runtime only (`ClientTimeLocked`), cleared at each
  login (official `onLogin`). The owner's stops the game clock beside the quest lock, in every
  mode (official `isGameTimeRunnable` has no co-op mask), and a resume it releases sends
  `PlayerGameTimeNotify` (official `notifyGameTimeChange`); a guest's leaves the world clock
  alone. It refuses no `set_game_time` (official `setGameTime` reads only the quest lock), and
  each player's own lock holds its climate meter (Climate meter, step 2).
- 054 keeps the combine for the prop: `IS_GAME_TIME_LOCKED` (10008) as the client sees it is the
  quest lock or the client's (official `getIsGameTimeLocked`). `set_game_time_locked` (the quest
  exec, official `setIsGameTimeLocked`) and the client notify each send it at once, only when
  that combined value changes (official `setGameTimeRunnable`); the saved prop stays the quest
  lock. The world's quest lock is a mirror of the owner's prop, as official reads only the prop:
  032's seam (`game_time_lock.rs`) runs `lock_game_time` from it on every `PropChanged` and on the
  owner's spawn (a save can hold a lock its prop dropped), so `prop IS_GAME_TIME_LOCKED 0` unlocks
  the clock; a guest's prop is ignored, and `lock_game_time` does nothing when the lock is
  unchanged (official acts only on a change), so the quest exec's `LockGameTime` intent, now
  redundant, sends no second notify. Tests: world-scene
  `the_owners_client_lock_stops_the_game_clock_until_released`,
  `a_client_lock_refuses_no_time_change`,
  `a_guests_client_lock_leaves_the_world_clock_running`,
  `a_client_lock_holds_the_climate_meter_but_still_tracks_the_area`; player-core
  `the_client_lock_sends_the_prop_only_when_the_combined_lock_changes`,
  `the_quest_lock_under_a_client_lock_sends_nothing_and_keeps_the_saved_prop`,
  `a_login_clears_the_client_lock_without_a_prop_notify`; game
  `writing_the_lock_prop_locks_and_unlocks_the_world_clock_at_once`,
  `the_owners_spawn_drops_a_saved_clock_lock_its_prop_no_longer_holds`,
  `the_owners_client_lock_stops_the_world_clock`.
- `force_set_game_time` follows official `forceSetGameTime`: a requested minute below the current
  total moves forward to that minute of day, one at or above it is taken as is, then `extra_days`
  days are added, saturating; the clock never moves back, not even inside the current minute. It
  writes `OwnedWorld.game_ms`, pushes `PlayerGameTimeNotify` to every world player and emits
  `GameTimeChanged`. `set_game_time` (official `setGameTime`) does the same unless the time is
  locked, when it changes nothing; a locked time is not an error.
- `ChangeGameTimeReq` (official `PlayerHandler::onChangeGameTimeReq`): `game_time` above 1440 or
  `extra_days` above 2 is `GameTimeOutOfRange`; the sender must own the scene of its
  `ScenePresence` (`SceneRoot.owner`), else `NotSceneOwner`; both are `FAIL` and the response
  carries only the retcode. Otherwise `is_force_set` calls `force_set_game_time`, which ignores the
  lock, and anything else `set_game_time`; the answer is success either way, and
  `ChangeGameTimeRsp.cur_game_time` and `extra_days` echo the request, as official. Official's
  one-second cooldown per player (`checkAndUpdateSetGameTimeCd`) only logs, and so does this one.
- A game-clock timer at each in-game hour boundary emits `GameHourPassed { hour }` (official
  `World::onGameHourChange`) and writes the clock into `OwnedWorld.game_ms`, so the save is marked
  changed; a time jump emits `GameTimeChanged` and no `GameHourPassed`, as official
  `forceSetGameTime` calls no world hour change. A wall timer every 10 s pushes
  `PlayerGameTimeNotify` (agent, AstaPS cadence). Every `PlayerGameTimeNotify` carries the world
  owner's uid, whoever receives it (official `notifyGameTime` and `notifyGameTimeChange`).
- `skip_game_time(world, player, scene, minutes, sim_speed) -> Result<(), SceneError>` is
  `SkipTeyvatTime`'s clock half (053): `minutes` of 0 or above 1440 is `GameTimeOutOfRange`, a
  player who does not own `scene` is `NotSceneOwner` (official `forceSetGameTime`'s check on the
  current scene). Then the clock moves `minutes` past the current total minute, lock or not, with
  `GameTimeChanged` and no `PlayerGameTimeNotify` (official `is_notify_others` false), and every
  player present in `scene` gets `PlayerGameTimeByLuaNotify { uid, game_time, sim_speed }` with
  the skipper's uid. Tests: `skip_game_time_moves_on_and_tells_the_scene_by_lua`,
  `skip_game_time_refuses_zero_a_day_and_more_and_a_guest`.

### Scene and level tags (`tags.rs`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagOp { Add, Remove, Reload }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SceneTagOp { pub tag: SceneTagId, pub op: TagOp }

/// isDefaultValid rows, cond unread (official isSceneTagValid), with the ops applied, ascending.
pub fn active_scene_tags(world: &World, scene_id: SceneId) -> Vec<SceneTagId>;
pub(crate) fn apply_tag_ops(defaults: &[SceneTagId], ops: &[SceneTagOp]) -> Vec<SceneTagId>;
pub fn set_scene_tag(world: &mut World, scene_id: SceneId, op: SceneTagOp)
    -> Result<(), SceneError>;
pub fn current_level_tags(world: &World) -> Vec<LevelTagId>;
pub fn change_level_tag(world: &mut World, scene_id: SceneId, tag: LevelTagId)
    -> Result<(), SceneError>;
```

- `scene_tags_reachable` is official `PlayerSceneComp::addSceneTag`'s scene lookup: a world or
  room scene, a persistent dungeon the owner has created (official
  `getCreatedPersistentDungeonScenePtr`; here one with an `OwnedWorld.scenes` record, which its
  first spawn adds), or a transient dungeon (017's `is_transient_dungeon`) only while it is the
  owner's current scene. `set_scene_tag` refuses anything else
  (`UnreachableTags`). A transient dungeon's ops are dropped by `despawn_scene` and never saved,
  as official keeps them on the `DungeonScene` instance.
- `set_scene_tag` checks the row's `sceneId`, appends the op (dropping an earlier op on the same
  tag, so the list stays one entry per tag; `Reload` only drops it, so the default applies
  again), pushes `SceneDataNotify` to that scene's players and
  `PlayerWorldSceneInfoListNotify` to world players, and emits `SceneTagChanged`.
- Tags with a `cond` (activity open and the like) are never on by default; the condition's owner
  turns them on through the same intent.
- A tag op from a level tag list goes to the scene of that tag's own row (official keys the lists
  by scene); a tag with no row is skipped. Each scene whose tags changed gets one
  `SceneDataNotify`, and the world one `PlayerWorldSceneInfoListNotify` (big worlds only, and
  only when a touched scene is `SCENE_WORLD`, as official `processSceneTag`), handed on to the
  owner's loaded home as above.
- `current_level_tags` is official `getCurLevelTagIdVec`: `OwnedWorld.level_tags` ascending,
  then, ascending, each `initial_level_tag_id_list` tag of 017's `LevelTagGroupsRow`s whose
  subgroup (017's `level_tag_subgroup`, official `getLevelTagSeriesGroupPair`) none of those
  holds. So a series that never changed shows its initial tag.
- `change_level_tag` is official `changeToTargetLevelTag` without the cooldown (053 adds it for
  scripts): a tag in `current_level_tags` is refused (`LevelTagActive`). Of the current tags,
  only those in the target's subgroup are removed (official erases each one sharing the target's
  series-group pair; an initial tag has nothing to erase), and only the new tag's
  `addSceneTagIdList` and `removeSceneTagIdList` are applied as scene tag ops (official has no
  undo of the removed tag's lists). A tag in no series is applied and stored too, removing no
  other level tag (agent pick, see Open questions); only 053's script binding keeps official's
  -1 for it. `LevelTagDataNotify` with `current_level_tags` goes to world players
  (official `broadcastLevelTagData` through `fillLevelTagDataNotify`), and `LevelTagChanged {
  scene_id, removed, added, load_groups }` carries `loadDynamicGroupList` to 046. Every official
  caller (quest exec, scripts, GM, offline ops) goes through the same function, so 059's
  `ChangeLevelTag` and 053's binding share this rule.
- Terrain reload (official `processSceneTag`, then `notifyClientReloadTerrain`): a scene whose ops
  in one call name a tag whose row has `isSkipLoading` false reloads
  after the ops are recorded and before its `SceneDataNotify`. Every player in that scene starts
  041's `begin_transfer` to `TransferDest::Pos` at its own `PlayerLocation` `pos` and `rot`, with
  `TransferReason::ReloadTerrain` (same scene, so `ENTER_GOTO`); a refusal (already entering) is
  logged, as official ignores `jumpToScene`'s result. Official applies an op whether or not it
  changes the tag, so adding an active loading tag reloads too. Official's `SceneTagOpParam`
  positions (activity callers only) are not built; no caller here passes one.

### Cutscenes (`cutscene.rs`)

```rust
/// Official `SceneMiscComp`'s waiting cutscene, on the scene entity while it plays.
#[derive(Component, Clone, Debug)]
pub struct CutSceneWait { pub cutscene_id: u32, pub group_id: GroupId, pub waiting: BTreeSet<Uid>,
                          pub wait: Duration, timer: TimerId }
pub struct CutScene { pub group_id: GroupId, pub cutscene_id: u32, pub wait: Duration,
                      pub extra_param_list: Vec<CutSceneExtraParam> }
pub fn play_cut_scene(world: &mut World, scene: Entity, cutscene: CutScene)
    -> Result<(), SceneError>;
```

- `play_cut_scene` (official `SceneMiscComp::playCutScene`, 053's `PlayCutScene*`) refuses while
  the scene has a `CutSceneWait` (`CutSceneWaiting`), whatever the new cutscene's wait. Else it
  sends `CutSceneBeginNotify { cutscene_id, is_wait_others, extra_param_list }` to the scene,
  `is_wait_others` when `wait` is non-zero. With no wait nothing is kept. With a wait the scene
  gets a `CutSceneWait` holding every uid in it, and a once timer of `wait` on the scene clock.
- `CutSceneFinishNotify` (official `onCutSceneFinishNotify`) from a player whose current scene
  waits on that cutscene drops the player from `waiting`; another cutscene id or a player not
  waited on is ignored with a debug line (official -1, nothing sent). A player leaving the scene
  counts as finished (official `onPlayerLeave`), from `leave_scene`.
- The last finish ends the wait as `CutSceneOutcome::Finished`, the timer as `TimedOut` (official
  `playCutSceneEnd`): the wait and its timer go, `CutSceneEndNotify { cutscene_id, retcode }`
  (0, or -1 on the timer) goes to the scene's players, and `CutSceneEnded { scene, group_id,
  cutscene_id, outcome }` is emitted. 053's core script crate raises `EVENT_CUTSCENE_END` on
  that group, loading it if registered (official `Scene::findGroup`): `param1` the cutscene id,
  `param2` 1 when finished and 0 on the timer, `source_name` the cutscene id (the 7.2 scripts
  filter `source = "790271301"` and test `evt.param2 == 1`).
- Every `SceneInitFinishReq`, a same-scene jump included (a terrain reload, a waypoint in the same
  map), runs `player_entered` after the burst (official `Scene::playerEnter` calling
  `SceneMiscComp::onPlayerEnter`). A player the wait still holds counts as finished, unless it is
  the only one left: then the wait and its timer go and `play_cut_scene` runs again with the same
  group, cutscene and wait and no extra params, so the scene gets a new `CutSceneBeginNotify` and
  a fresh timer.

### Statues, the safe point and the main scene (`spring.rs`, `unexpected_pos.rs`, `plugin.rs`)

- **Main scene.** `default_main_scene(data)` is official `getDefaultWorldMainSceneId`:
  `CONST_VALUE_DEFAULT_WORLD_ID` (1 in 7.2), then that `WorldExcelConfigData` row's
  `mainSceneId`; `BIG_WORLD_MAIN_SCENE` (3) stands in when either is missing. A big world's
  `WorldState::main_scene` takes it at world init; `set_room_locked` compares against it, and the
  game seam's dungeon entrance explore states and daily domain list read it. Other crates still
  hold their own scene 3 constant (feature-activity, player-core `scene_progress`, player-quest,
  player-watcher, world-dungeon); see Progress. `subSceneIdVec` has no 3.4 reader past the row.
- **Spring pool** (official `PlayerWorldScene`'s spring, `SceneBin.cur_spring_volume`): each
  big world scene of the owner's world keeps a `SpringPool { cur, last_recover_ms }` on its
  `OwnedScene`, saved in `OwnedSceneBin` fields 9 and 10. Its max is the sum of
  `maxSpringVolume` over the owner's unlocked `TOWER` points of the scene (official
  `updateMaxSpringVolume`), computed when needed. `SpringRules` reads
  `CONST_VALUE_SPRING_RECOVER_TIME` (slot 0 the full refill, 1500 s; slot 1 the tick, 15 s),
  `CONST_VALUE_SPRING_RECOVER_PARAM` (slot 0 HP per volume, 1; slot 1 a manual use's percent of
  max HP, 10) and `CONST_VALUE_SPRING_AUTO_RECOVER_DELAY` (2 s). Agent pick: the slots, as the
  3.4 getters are inlined away (079#spring-const-slots). `change_pool` (official
  `changeCurSpringVolume`) keeps the pool within 0 and the max; `recover` (official `onTimer`)
  adds whole ticks of `max * tick / full`; `spring_heal` (official `Avatar::useSpring`) gives the
  HP to add (an auto use up to the owner's `SPRING_AUTO_USE_PERCENT` and nothing at or above it;
  a manual use the percent of max HP; capped at the missing HP and at the pool) and the volume it
  costs.
- **Spring wiring** (game seam `spring.rs`): a 1 s world timer refills every big world scene's
  pool, then runs official `checkAvatarState`'s statue half for each player inside a statue's
  region; `PlayerPropNotify` carries `MAX_SPRING_VOLUME` and `CUR_SPRING_VOLUME` in hundredths
  (official `buildHundredIntProp`), to the entering player on a big world entry (official
  `playerEnter`) and to the owner on each change. An owner unlocking a `TOWER` point adds its
  volume to the pool and hears the pool, then the max, in two notifies. The pool lives in the
  owner's `OwnedWorld`, marked changed only when the pool or its clock moves; the max is cached
  per scene and dropped on the owner's statue unlock and on each big world entry. Each heal's
  `EntityFightPropChangeReasonNotify` carries reason `STATUE_RECOVER` and the statue point in
  `param_list` (0 for a manual use), as official `useSpring`.
- **`SpringUseReq`** (official `onSpringUseReq`, in order): the guid's avatar of the requester
  (`CAN_NOT_FIND_AVATAR`), a big world scene (`FAIL`), a current avatar (`FAIL`), the player's
  level 1 area row (`FAIL`), its `towerPointId` (`NO_SPRING_IN_AREA` when 0), that trans point
  of the scene (`FAIL`), a `TOWER` without `isForbidAvatarAutoUseSpring` (`FAIL`), the current
  avatar within `CONST_VALUE_DISTANCE_CHECK` slot 0 (50 m, 079#distance-check-const-slot-order)
  of the point (`DISTANCE_LONG`), then a manual `useSpring` on the guid's avatar. `SpringUseRsp`
  echoes the guid. The 7.2 client's `SpringUseReq` id is not recovered (009), so the handler
  waits on it.
- **Region revive and auto heal** (official `onEnterTransPointRegionNotify`,
  `onExitTransPointRegionNotify`, `checkAvatarState`): entering a `TOWER` point's region revives
  the dead field avatars but the current one at `CONST_VALUE_HURT_REVIVE_HP_PERCENT` (unless
  `isForbidAvatarRevive`), each with `ShowMessageNotify` `AVATAR_REVIVE_BY_STATUE` in the main
  scene only, and records the point and time; leaving the region or the scene forgets them.
  The 7.2 client shows that message as its `MsgAvatarReviveByStatue` text, naming the avatar
  whose id `int_param` carries (client recovery: the message handler and its text key).
  Each second a player whose
  current avatar stands within 30 m on the plane of that point, unlocked by the player, is
  revived again, and once `CONST_VALUE_SPRING_AUTO_RECOVER_DELAY` has passed and the owner's
  `IS_SPRING_AUTO_USE` is on (player-core born sets it, as official), each field avatar auto
  uses the spring while the pool lasts (unless `isForbidAvatarAutoUseSpring`). A co-op player
  downed there is still reborn after the wait while its current avatar stays dead.
- **Unexpected positions** (official `checkUnexpectedPos`, every 15 s, behind
  `[game.world] check_unexpected_pos`, off as official's `is_check_unexpected_pos`): a player in a
  big world scene, not mid-transfer, whose current avatar stands outside the scene's open area
  (`Scripts/Scene/<s>/scene<s>_open_area.json`, an xz polygon; no file holds everything) jumps
  with reason `Gm` to the scene row's `safePoint` trans point, at its `tranPos` and `tranRot`, or
  its own pose when `tranPos` is zero. The 7.2 pack's scene 3 outline predates the regions
  added since 3.x, so with the switch on players in those regions are moved; it stays off by
  default until a current outline lands (079#scene-open-areas).
- **Terrain type.** 017's `SceneTables::terrain_type(level2_area)` is official
  `SceneAreaComp::getTerrainType`; its only 3.4 reader is `PlayerBoredComp::isEnabled` (the bored
  play runs only on `AREA_TERRAIN_OUTDOOR`), which is not built.

### Fixed-rate work

Tick schedule, `Phase::World`, chained: `aoi::update_sight` (040), then
`authority::refresh_authority_system`. Timers instead of tick systems wherever the cadence is
seconds: location broadcast (5 s, wall), stale authority re-pick (1 s, wall), game time sync
(10 s, wall), game hour (game clock).
React schedule: `info::sync_avatar_look`, then `team::sync_scene_team` (041). Nothing else runs
per tick; movement is applied in the packet handler.

## Persistence

Two parts, payloads in `crates/open-shen-world-scene/proto/save.proto`, schema version 1:

```proto
import "open_shen/common.proto";

// tag "world-scene/presence", scope Player
message ScenePresenceCompBin {
  uint32 cur_scene_id = 1;      // own world only; unchanged while a guest
  uint32 prev_scene_id = 2;     // big world scene to return to from a dungeon
  open_shen.common.VecBin prev_pos = 3;
  open_shen.common.VecBin prev_rot = 4;
  bool resume_at_prev = 5;      // 041 set_return_location, cleared on a big-world entry
  map<uint32, bool> pending_room_locks = 6;
  uint32 last_area_play_type = 7;  // official `PlayerSceneCompBin.last_area_play_type`
}
// tag "world-scene/world", scope WorldOwner
message OwnedWorldCompBin {
  repeated OwnedSceneBin scenes = 1;   // ascending scene_id
  repeated uint32 level_tags = 2;      // ascending
  uint64 game_ms = 3;
  bool game_time_locked = 4;
  bool weather_locked = 5;
}
message OwnedSceneBin {
  uint32 scene_id = 1;
  LocationBin owner_location = 2;      // absent: never entered
  repeated SceneTagOpBin tag_ops = 3;  // in application order
  reserved 4, 5, 6;                    // area, force and lock records moved to 057
  SceneWeatherAreasBin weather_areas = 7;  // absent until an open or close
}
// Official `SceneAllWeatherInfoBin`'s open height areas and closed weather areas, ascending.
message SceneWeatherAreasBin { repeated uint32 open_areas = 1; repeated uint32 closed_weather_areas = 2;
  /* climate areas 3, 4 */ repeated WeatherForecastBin forecasts = 5; }
// Official `SceneWeatherInfoBin`: game minutes, the next climate first.
message WeatherForecastBin { uint32 height_area_id = 1; uint32 climate_type = 2;
  uint64 next_climate_time = 3; repeated uint32 forecast_climates = 4; }
message SceneTagOpBin { uint32 tag = 1; bool remove = 2; }
message LocationBin {
  open_shen.common.VecBin pos = 1;
  open_shen.common.VecBin rot = 2;
  open_shen.common.VecBin last_valid_pos = 3;
  open_shen.common.VecBin last_valid_rot = 4;
}
```

`proto/schema.lock` sits next to `save.proto` and is checked by the package's lock test (010).

- `PRESENCE` saves `SavedPresence`, `PendingRoomLocks` and `AreaPlay`; `changed` is any of them
  changed on the root.
- `OWNED_WORLD` saves `OwnedWorld`, with the owner's current-scene location taken live from
  `PlayerLocation` and the game time from the clock, so movement never writes `OwnedWorld`;
  `changed` is `OwnedWorld` or `PlayerLocation` changed on the root (agent). Unlocked trans
  points stay player-side (`SceneProgress`, 032 and 057), unlike the official `SceneBin`.
- Runtime only, rebuilt on spawn or scene entry: ids, `InScene`, `Transform`, `Authority`, `Peer`,
  `SpeedSamples`, `ShownLook`,
  `PlayerWeather`, `ClimateCheck`, `SceneWeather`, `CurrentArea`, `QuestSceneRanges`,
  `SceneUnlockFacts`, scene clocks.

## Events and intents

Events emitted (defined in `events.rs`, mechanism 1; 032 routes the ones that cross):

- `WorldAreaEntered { uid, scene_id, area_type, area_id: AreaId }`.
- `SceneTagChanged { scene_id, tag: SceneTagId, op }`, `LevelTagChanged { scene_id, removed:
  Vec<LevelTagId>, added: LevelTagId, load_groups: Vec<GroupId> }` (046 subscribes, same side).
- `WorldSceneListSent { owner, list: PlayerWorldSceneInfoListNotify }`: every big-world scene list
  broadcast (unlock, lock, world scene tag change); 032 sends it into the owner's loaded home.
- `GameTimeChanged { owner, minutes: u64 }`, `GameHourPassed { owner, hour: u32 }`.
- `WeatherChanged { scene: Entity }`: a forecast refresh on the hour or an entry moved a World
  scene area's climate; world-gadget runs `on_weather_change` (049).
- `LeftQuestSceneRange { uid, quest: QuestId }` (059 through 032).
- `AvatarOutOfBounds { uid }`: an own avatar's move (not a fight, none or landing move) failed
  `contains` outside a transfer; 043 kills the uid's team with `PLAYER_DIE_ABYSS`, every such move again
  (a dead team is left as it is).
- `MonsterOutOfBounds { monster: Entity }`: a monster's move (not a fight, none or landing
  move), force sync or forced position failed `check_move`; 043 kills it under `SubAbyss` unless it is dead,
  a boss or without an excel row.
- `SpeedKick { uid }`: 032 kicks the player (only with `kick` enabled, once per player).
- `WorldFullKick { uid }`: 032 kicks a player spawned into a world with no free peer.
- `CutSceneEnded { scene: Entity, group_id, cutscene_id, outcome: CutSceneOutcome }`: 053's
  core script crate raises `EVENT_CUTSCENE_END` on the group.
- 041 adds `EnteredScene`, `LeftScene`, `SceneInitFinished`, `SceneEnterDone`,
  `TransferFinished`, `CrossWorldTransfer`, `TransPointUnlocked`, `AvatarSwitched`,
  `SceneTeamChanged`.

Functions executed for intents owned elsewhere (mechanism 2, executors in 032): `SetSceneTag` to
`set_scene_tag` (059's `Add`, `Del`, `Reload` map to `TagOp`), `ChangeLevelTag` to
`change_level_tag`, `SetWeatherArea` to `open_weather_area` or `close_weather_area` (a row of a
world or room scene only, official `getPersonalScene`), `LockWeather` to `lock_weather`,
`SetClimateArea` to `modify_climate_area` (above), `LockGameTime` to `lock_game_time`, and
`RegisterQuestSceneRange`, `UnregisterQuestSceneRange` to the quest range functions. Consumed
through a 032 route: 054's `PauseChanged` to `set_paused`, and 054's `PropChanged` on
`IS_WEATHER_LOCKED` (and the owner's spawn) to `lock_weather`. Cached fact (mechanism 6):
through a 032 route: 054's `PauseChanged` to `set_paused`, its `ClientTimeLockChanged` to
`set_client_lock`, and its `PropChanged` on `IS_GAME_TIME_LOCKED` (and the owner's spawn) to
`lock_game_time`. Cached fact (mechanism 6):
`SceneUnlockFacts`. Shared components read (mechanism 3): `WorldLevel`, `PlayerCard`, `Avatar`,
`AvatarSceneInfo`.

## Packets

Handled: `CombatInvocationsNotify` (notify, forwards rebuilt per recipient group),
`EnterWorldAreaReq` to `EnterWorldAreaRsp`, `ChangeGameTimeReq` to `ChangeGameTimeRsp`,
`SceneWeatherForcastReq` to `SceneWeatherForcastRsp` (7.2 ids 23101 and 2833),
`GetScenePointReq` to `GetScenePointRsp`, `GetSceneAreaReq` to `GetSceneAreaRsp`,
`CutSceneFinishNotify` (notify), `RefreshEntityAuthNotify` (notify). Not handled:
`SceneEntitiesMovesReq` and `SceneEntityMoveReq`, which official 3.4 defines but never handles.

Sent: `SceneEntityAppearNotify`, `SceneEntityDisappearNotify` (from spawn and despawn, one per call
and viewer, 040), `EntityAuthorityChangeNotify`, `ForceDragAvatarNotify`,
`WorldPlayerLocationNotify`, `ScenePlayerLocationNotify`, `SceneAreaWeatherNotify`,
`PlayerGameTimeNotify`, `SceneTimeNotify`, `SceneDataNotify`, `PlayerWorldSceneInfoListNotify`,
`SceneForceUnlockNotify`, `SceneForceLockNotify`, `LevelTagDataNotify`, `AreaPlayInfoNotify`,
`AvatarChangeCostumeNotify`, `AvatarChangeTraceEffectNotify`, `CutSceneBeginNotify`,
`CutSceneEndNotify`, and 041's `PlayerEnterSceneNotify` for a terrain reload.

Orderings: an entity's appear notify precedes any later packet about it pushed in the same input,
and its disappear notify follows every earlier one. Forwarded invocations go out after every
notify the invocation packet caused (they are pushed last).

## Data

- `SceneExcelConfigData` (present in 7.2): `id`, `type`, `subtype`. `SCENE_HALL_WORLD` and
  `SCENE_BEYOND_EDIT` have no numeric code yet (003); those 37 scenes are unsupported.
- Scene meta Lua `Scripts/Scene/<s>/scene<s>.lua`: `begin_pos`, `size`, `born_pos`, `born_rot`,
  `die_y`, through 019. Only the 7.1-era set exists; scenes new in 7.2 have no layout and run
  without bounds checks.
- Scene dummy points `Scripts/Scene/<s>/scene<s>_dummy_points.lua` (present, 180 scenes, the same
  7.1-era set): `dummy_points`, a table of point name to `pos` and `rot`, through 019. Every
  one of the 237 named `LEAVE_SCENE_RANGE` centres of the 7.2 quests is found in it.
- `BinOutput/Scene/Point` (present; hashed file names in 7.2, normalised by 018): `$type`, `pos`,
  `rot`, `tranPos`, `tranRot`, `tranSceneId`, used by 041.
- `WorldAreaConfigData` (present): `id`, `sceneID`, `areaType`, `areaID1`, `areaID2`,
  `towerPointId` (117 7.2 rows), `terrainType`.
- `WorldExcelConfigData` (present, 4 rows): `id`, `mainSceneId`, `subSceneIdVec`, `type`.
- `SceneExcelConfigData.safePoint` (present on 12 7.2 rows); scene point `maxSpringVolume`,
  `isForbidAvatarRevive`, `isForbidAvatarAutoUseSpring` (present on the `TOWER` points).
- `Scripts/Scene/<s>/scene<s>_open_area.json` (present for scenes 3 to 7, 9 and 2001 to 2005;
  scene 3's predates the 7.2 map): official's scene open area polygon, read by `in_open_area`
  (079#scene-open-areas).
- `SceneTagConfigData` (present): `id`, `sceneId`, `isDefaultValid`, `cond`, `isSkipLoading`
  (absent on 331 of the 1,236 7.2 rows, which reload the terrain).
- `LevelTagExcelConfigData` (present): `id`, `sceneId`, `addSceneTagIdList`,
  `removeSceneTagIdList`, `loadDynamicGroupList`. `LevelTagGroupsExcelConfigData` (present, keys
  obfuscated): 017 loads it as `LevelTagGroupsRow`, located by shape.
- `ConstValueExcelConfigData` (present): `CONST_VALUE_MOVE_SPEED_CHECK_PARAM`, six values;
  `CONST_VALUE_WEATHER_INTERVAL`, the forecast interval in game hours.
- `BinOutput/Scene/WorldArea` (present): the 7.2 client's `scene<N>_worldArea.json`, which the
  pack keeps as they are; 017's `WorldAreaShapes` reads their level 1 area polygons with the
  `Scene` area for `area_polygon_check` and `login_area`. An absent folder loads none: the check
  then refuses every entry and `login_area` keeps the held area. Level 2 polygons are not loaded.
- `WeatherExcelConfigData` (present): `areaID` (the lookup key), `weatherAreaId`, `sceneID`,
  `gadgetID`, `defaultClimate`, `isDefaultValid`, `isUseDefault`, `priority`, `maxHeightStr`,
  `templateName`.
- `WeatherTemplateExcelConfigData` (present, 155 7.2 rows): `templateName`, `weatherType` (the
  climate rolled from) and the seven `*Prob` odds; client data, read by 017.
- `Scripts/Scene/<s>/scene<s>_weather_areas.json` (present, 85 scenes): `area_id`, an xz
  `points` polygon (`y` is world z), `isAccurateBorder`, `isUseHeightBorder`, `top`, `bottom`.

## Tests

Unit tests:

- `kind.rs`: `scene_types_map_to_kinds_and_unknown_types_are_unsupported`,
  `room_scenes_use_room_sight_and_dungeons_use_the_grid`.
- `scene.rs`: `get_or_spawn_scene_returns_the_same_entity_for_one_scene_id`,
  `a_home_scene_cannot_spawn_in_a_big_world`,
  `despawning_a_scene_keeps_avatars_but_removes_monsters`, `spawned_entities_carry_their_kind`,
  `layout_contains_its_edges_and_ignores_height`, `players_in_scene_lists_only_that_scene_by_peer`,
  `a_dummy_point_is_found_only_in_its_own_scene`.
- `ids.rs`: `allocated_ids_carry_their_category`, `the_counter_wraps_to_one_after_the_max_index`,
  `two_scenes_count_their_ids_independently`,
  `a_wrapped_counter_skips_indexes_still_in_use`, `replacing_in_scene_moves_the_index_entry`,
  `a_client_id_already_in_use_is_refused`, `entity_by_id_ignores_entities_of_another_scene`,
  `a_reserved_index_is_skipped_until_released`.
- `entity.rs`: `spawning_sends_one_appear_batch_per_viewer`,
  `a_failed_spawn_allocates_nothing`, `despawn_reports_ids_of_entities_removed_in_the_same_call`,
  `a_malformed_or_colliding_client_id_is_refused`,
  `a_missing_target_or_scene_fails_before_anything_is_spawned`,
  `an_entity_listed_twice_disappears_once`,
  `monsters_npcs_and_gadgets_are_born_where_they_spawn_and_client_gadgets_are_not`.
- `info.rs`: `entity_info_hooks_run_in_registration_order`,
  `every_appear_carries_the_official_entity_base_with_its_ai_open_at_the_born_pos`,
  `an_avatar_appears_born_at_the_origin_with_its_ai_open`,
  `avatar_info_carries_the_owner_peer`, `spawned_hooks_run_after_a_scene_spawns`,
  `despawning_hooks_run_while_the_scene_members_exist`,
  `avatar_info_carries_the_trace_effect_and_weapon_skin`,
  `a_trace_effect_change_on_a_field_avatar_sends_one_notify`,
  `a_costume_change_on_a_field_avatar_sends_one_notify`,
  `an_unrelated_avatar_info_change_sends_nothing`, `an_off_field_look_change_sends_nothing`.
- `peer.rs`: `the_owner_gets_peer_one_and_guests_the_lowest_free`,
  `a_fifth_player_is_refused`, `a_released_peer_is_reused`,
  `a_fifth_player_spawned_into_the_world_is_kicked`.
- `authority.rs`: `owner_rule_follows_the_owner_peer`,
  `viewer_rule_picks_the_nearest_viewer_at_spawn`,
  `authority_moves_only_when_the_holder_stops_seeing_the_entity`,
  `authority_changes_of_one_call_go_out_as_one_notify`,
  `a_departed_owners_entity_loses_authority_instead_of_passing_to_the_next_peer`,
  `a_viewer_entity_never_falls_back_to_a_host_in_another_scene`,
  `a_force_to_host_entity_goes_to_the_owner_in_view_and_only_prior_viewers_hear_it`,
  `a_force_to_host_entity_spawned_in_the_owners_view_starts_on_the_owner`,
  `a_holder_leaving_passes_to_the_lowest_rtt_viewer_or_the_closest_when_flagged`,
  `a_viewer_with_no_rtt_yet_ranks_after_a_measured_one_and_ties_keep_peer_order`,
  `a_locked_entity_keeps_its_holder_against_every_move_until_unlocked`,
  `unlocking_drops_a_forced_holder_that_no_longer_sees_the_entity`,
  `a_re_pick_skips_a_disconnected_viewer_however_close_or_quick`,
  `a_re_pick_ranks_a_viewer_whose_last_ping_is_over_seven_seconds_old_last`,
  `a_holder_whose_ping_goes_stale_hands_its_entities_on_within_a_second`,
  `a_stale_holder_is_re_picked_only_in_co_op_and_at_most_every_three_seconds`,
  `an_authority_change_reaches_only_the_entitys_viewers`,
  `a_holder_pinging_every_five_seconds_keeps_its_entities_until_it_falls_silent`,
  `a_stale_holders_sight_group_moves_whole_to_the_lowest_rtt_viewer`,
  `leaving_a_scene_drops_the_players_re_pick_stamp_there`,
  `the_stale_timer_leaves_a_locked_entity_with_its_holder`,
  `a_stale_sole_viewer_keeps_its_entity_and_nobody_hears_of_it`,
  `the_stale_timer_moves_a_follower_with_its_leader`,
  `a_followers_change_reaches_its_leaders_viewers_not_its_own`,
  `a_holder_walking_away_unseen_frees_the_entity_for_the_next_viewers_appear`,
  `a_sight_group_member_spawns_on_its_groups_holder_unannounced`,
  `an_unheld_entity_coming_into_view_goes_to_the_nearest_of_all_its_viewers`,
  `an_entity_spawned_where_nobody_sees_it_starts_unheld`,
  `the_stale_timer_leaves_an_entity_nobody_sees_unheld`,
  `a_sight_group_member_is_re_picked_with_its_root`,
  `a_holder_leaving_the_scene_with_no_other_viewer_leaves_the_entity_unheld`.
- `invoke.rs`: `plan_forwards_excludes_the_sender_for_all_except_cur`,
  `plan_forwards_groups_receivers_with_identical_entries`,
  `local_and_only_server_entries_reach_nobody`, `to_host_and_to_all_guest_entries_reach_nobody`,
  `a_non_authority_senders_entry_reaches_nobody`, `a_dropped_entry_is_not_forwarded`,
  `entries_keep_their_order_inside_one_forward`, `recipients_matches_the_handler_rules`,
  `to_peer_reaches_only_that_peer`, `official_forward_follows_the_should_be_authority_table`,
  `an_unrouted_entry_reaches_others_only_from_the_entitys_authority`,
  `a_hit_about_an_entity_reaches_others_from_any_sender`.
- `movement.rs`: `check_move_rejects_nan_and_out_of_bounds_positions`,
  `a_move_for_an_entity_the_sender_does_not_control_is_dropped`,
  `an_own_avatar_move_out_of_bounds_or_into_the_void_reports_it_and_stays_put`,
  `an_own_avatar_falling_into_the_void_during_a_transfer_reports_nothing`,
  `motion_notify_moves_are_applied_but_not_forwarded`,
  `fight_and_none_moves_move_nothing_and_reach_only_the_later_handlers`,
  `a_dead_current_avatars_moves_are_dropped`,
  `an_avatar_landing_at_zero_x_and_z_keeps_its_current_x_and_z`,
  `a_current_avatar_move_updates_player_location`,
  `a_sync_transform_moves_an_entity_the_sender_controls`,
  `leaving_a_quest_scene_range_emits_once_and_drops_it`,
  `speed_step_maps_the_official_motion_states`,
  `over_limit_uses_the_fastest_move_type_since_the_last_check`,
  `an_over_limit_move_is_applied_and_logged_with_enforcement_off`,
  `an_over_limit_move_drags_back_with_enforcement_on`, `a_forced_position_resets_the_speed_samples`,
  `last_valid_follows_only_half_a_second_of_ground_motion`,
  `a_move_without_motion_or_position_is_dropped`,
  `a_move_with_a_rotation_outside_the_official_range_is_dropped`,
  `an_out_of_bounds_move_reports_a_monster_and_an_avatar_apart`,
  `a_monster_fight_or_none_move_out_of_bounds_reports_nothing`,
  `a_monster_moved_forced_or_force_synced_in_bounds_reports_nothing`,
  `a_gadget_out_of_bounds_reports_nothing`,
  `a_force_sync_to_a_nan_position_reports_like_one_out_of_bounds`,
  `a_forced_position_out_of_bounds_reports_a_monster_and_moves_nothing`,
  `a_monster_force_sync_out_of_bounds_reports_it_and_stays_put`,
  `placing_the_player_restarts_location_last_valid_and_samples`,
  `a_move_in_another_scene_starts_fresh_samples`, `speed_kick_is_emitted_once_per_player`,
  `a_scene_time_ahead_of_the_scene_clock_cannot_blind_the_scene_check`,
  `over_limit_divides_by_at_least_one_second_whatever_the_window`,
  `the_scene_clock_check_always_uses_the_normal_limit`, `the_first_move_only_seeds_the_samples`,
  `a_forced_position_moves_only_monsters_but_is_always_forwarded`.
- `area.rs`: `a_level_two_area_records_its_level_one_parent`,
  `unknown_areas_fail_and_other_area_types_are_echoed`,
  `an_unknown_level_one_area_clears_the_current_area`,
  `an_area_of_another_scene_is_refused_only_with_the_check_on`,
  `an_avatar_outside_the_area_polygon_is_refused_only_with_the_check_on`,
  `an_area_without_a_polygon_is_refused_with_the_check_on`,
  `scene_info_list_reads_is_locked_from_the_unlock_facts`,
  `an_unlock_fact_change_resends_the_scene_list_and_the_force_changes`,
  `unlock_facts_before_the_scene_entry_send_nothing`,
  `scene_point_and_area_answers_echo_the_scene_and_list_nothing`,
  `a_belong_uid_outside_the_world_fails`.
- `weather.rs`: `climate_names_map_to_the_official_codes`,
  `opening_and_closing_moves_the_players_standing_in_the_area`,
  `moving_rechecks_past_half_a_metre_or_ten_metres_up`,
  `entering_and_leaving_a_scene_take_and_drop_the_weather_area`,
  `a_dungeon_keeps_its_weather_areas_on_the_scene`,
  `a_border_cell_matches_a_plain_area_only_as_the_previous_one`,
  `no_weather_area_at_a_position_is_climate_none`,
  `the_higher_priority_area_wins_and_ties_go_to_the_higher_id`,
  `a_border_cell_matches_only_an_accurate_area_with_the_position_inside`,
  `a_closed_area_or_one_out_of_its_heights_gives_way_to_the_next`,
  `the_height_area_is_the_first_row_whose_ceiling_holds_the_position`,
  `init_opens_valid_height_areas_and_closes_the_rest`,
  `climate_at_skips_a_closed_weather_area_and_reads_an_opened_one`,
  `a_height_area_not_open_is_climate_none`,
  `opening_and_closing_moves_the_owner_scene_weather_areas`,
  `opening_one_height_area_of_a_shut_weather_area_keeps_it_open`,
  `entering_a_weather_area_needs_it_open_and_ignores_position`,
  `a_saved_world_scene_takes_init_once_when_it_spawns`, `a_room_scene_inits_no_weather_areas`.
- `time.rs`: `game_time_advances_one_minute_per_second`, `a_locked_game_time_does_not_advance`,
  `a_guest_pause_does_not_pause_the_world`, `set_game_time_never_moves_backwards`,
  `the_hour_timer_fires_at_each_game_hour`,
  `an_owner_pause_sent_in_multi_mode_counts_back_in_single_mode`,
  `setting_the_current_minute_keeps_the_seconds_already_run`,
  `each_game_hour_writes_the_clock_into_the_owned_world`,
  `only_the_scene_owner_may_change_the_time_within_two_extra_days`,
  `a_locked_time_answers_success_without_change_unless_forced`,
  `the_response_echoes_the_requested_minute`,
  `the_owners_spawn_restores_the_saved_game_clock_and_lock`.
- `tags.rs`: `apply_tag_ops_applies_ops_in_order_over_defaults`,
  `a_tag_of_another_scene_is_refused`, `a_reload_op_restores_the_default`,
  `setting_a_scene_tag_notifies_the_scene_and_the_world`,
  `changing_the_level_tag_applies_only_the_new_tags_scene_tags`,
  `an_active_level_tag_is_refused`, `a_level_tag_change_leaves_the_other_series_alone`,
  `an_initial_level_tag_is_current_until_its_subgroup_changes`,
  `a_level_tag_in_no_series_applies_and_leaves_the_others_alone`, `a_loading_tag_jumps_each_scene_player_in_place`,
  `a_skip_loading_tag_reloads_nothing`, `a_player_already_entering_is_not_reloaded`.
- `cutscene.rs`: `a_cutscene_without_a_wait_is_sent_and_keeps_nothing`,
  `a_waiting_cutscene_ends_when_every_player_finishes`,
  `the_timer_ends_a_waiting_cutscene_as_failed`,
  `another_cutscene_is_refused_while_one_waits`,
  `a_finish_for_another_cutscene_or_player_is_ignored`,
  `a_player_leaving_the_scene_counts_as_finished`,
  `a_waited_player_jumping_in_the_scene_counts_as_finished`,
  `the_last_waited_player_jumping_in_the_scene_replays_the_cutscene`.
- `persist.rs`: `owned_world_round_trips_through_its_part`,
  `moving_does_not_dirty_owned_world_but_is_saved`, `presence_round_trips_the_resume_flag`,
  `schema_matches_the_lock_file`.

In-game checks live in `docs/CATALOGUE.md` (2, the WLD scene, sight and movement features) under
the feature each proves:

- `movement.rs`: WLD-47 (walking and a co-op partner's moves), WLD-52 (`enforce` with the stock
  limits), WLD-357 and WLD-53 (the drag-back on limits of 1).
- `info.rs`: WLD-36 (a costume change), WLD-38 (a trace effect change).
- `authority.rs`: WLD-69.
- `time.rs`: WLD-91.
- `tags.rs`: WLD-96 (the loading tag op), WLD-98 (the level tag change, `leveltag`).
- `cutscene.rs`: WLD-100.
- `area.rs`: WLD-74, WLD-75 (`area_polygon_check`).

## References

- hk4e-sources: `gameserver/src/scene/scene.cpp` (`Scene::genNewEntityId`, `entityAppear`,
  `entityDisappear`, `processSceneTag`, `notifySceneAndHostData`, `isPaused`, `notifySceneTime`,
  `batchRefreshAuthority`, `notifyAllPlayerLocation`), `gameserver/src/entity/entity_mgr.h`
  (`EntityUtils::getEntityId`, `getEntityType`), `gameserver/src/entity/entity.cpp`
  (`Entity::checkPosition`), `gameserver/src/player/avatar/avatar.cpp` (`Avatar::checkMoveSpeed`,
  `ForceDragAvatarNotify`), `gameserver/src/player/avatar/player_avatar_comp.cpp`
  (`PlayerAvatarComp::checkMoveSpeed`, `checkSceneTimeMoveSpeed`, the motion state to move type
  map), `hk4e_data/src/txt_data_manual/ConstValueExcelConfig.cpp` (`getMoveSpeedLimit`),
  `gameserver/src/handler/scene_handler.cpp` (`processEntityMoveInfo`, `onEnterWorldAreaReq`),
  `gameserver/src/handler/fight_handler.cpp` (`onCombatInvocationsNotify`,
  `getForwardSendPlayerUidVec`), `gameserver/src/scene/world.cpp` (`World::onGameHourChange`),
  `gameserver/src/scene/scene_area_comp.cpp`, `gameserver/src/scene/weather_area.cpp`,
  `gameserver/src/scene/room_scene.cpp`, `gameserver/src/scene/player_world_scene.cpp`,
  `gameserver/src/misc/game_timer.cpp`, `gameserver/src/player/avatar/fashion/fashion_comp.cpp`
  (`FashionComp::notifyCostumeChange`), `hk4e_proto/src/server_only/bin.server.pb.h`
  (`PlayerSceneCompBin`, `WorldBin`), `hk4e_proto/src/server_only/bin_common.server.pb.h`
  (`SceneBin`, `SceneTagOp`).
- AstaPS: `src/main/java/emu/grasscutter/game/world/World.java` (`getNextEntityId`, world time,
  pause), `src/main/java/emu/grasscutter/GameConstants.java` (`ENTITY_ID_BIT_SHIFT`),
  `src/main/java/emu/grasscutter/server/packet/recv/HandlerCombatInvocationsNotify.java`,
  `src/main/java/emu/grasscutter/server/packet/send/PacketSceneAreaWeatherNotify.java`,
  `src/main/java/emu/grasscutter/game/world/Scene.java` (`addEntities`).
- Grasscutter: `src/main/java/emu/grasscutter/game/world/Scene.java`,
  `src/main/java/emu/grasscutter/game/entity/GameEntity.java`,
  `src/main/java/emu/grasscutter/game/props/EntityIdType.java`.
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_fight.proto` (`ForwardType`,
  `CombatTypeArgument`, `EntityAuthorityChangeNotify`), `cmd_scene.proto`, `define.proto`
  (`SceneEntityInfo`, `EntityMoveInfo`, `ProtEntityType`), `retcode.proto`.
- animegamedata2: `ExcelBinOutput/SceneExcelConfigData.json`, `WorldAreaConfigData.json`,
  `SceneTagConfigData.json`, `LevelTagExcelConfigData.json`, `WeatherExcelConfigData.json`,
  `BinOutput/Scene/Point`, `BinOutput/Scene/WorldArea`.

## Tasks

- [x] Crate skeleton (`Cargo.toml`, `src/lib.rs`, empty `PLUGIN`), workspace member in sorted
  position, `INDEX.md` from the agent-index template.
- [x] 017 rows in `open-shen-resources`: `SceneRow`, `WorldAreaRow`, `SceneTagRow`,
  `LevelTagRow`, `WeatherRow`, with fixtures. Built:
  `crates/open-shen-resources/src/excel/scene.rs`.
- [x] `error.rs`, `kind.rs` with tests.
- [x] `ids.rs`: tests first (wrap, skip, index move), then `EntityIdAlloc`, `InScene` hooks,
  `EntityIndex`.
- [x] `scene.rs` and `world.rs`: tests, then scenes, `SceneLayouts`, `WorldState`, `OwnedWorld`.
- [x] Follow-up for 050: world-dungeon's `enter.rs` still spawns its scene through
  `get_or_spawn_scene_of_kind` with `SceneKind::Dungeon` picked there; switch it to
  `get_or_spawn_scene`, which reads the kind from the scene row (041's enter path already does).
- [x] `peer.rs` tests and implementation.
- [x] `entity.rs` and `info.rs`: spawn, despawn and look notify tests against a stub sight (040
  lands next), then implementation and `sync_avatar_look`. Built:
  `crates/open-shen-world-scene/src/{entity,info}.rs`.
- [x] `authority.rs`: tests, then rules and `refresh_authority`.
- [x] `invoke.rs`: `plan_forwards` tests, then routes and the handler.
- [x] `movement.rs`: `check_move`, `speed_step`, `over_limit` and handler tests, then
  implementation and `SpeedCheckConfig`.
- [x] Confirm the `CONST_VALUE_MOVE_SPEED_CHECK_PARAM` value-to-limit reading against the 3.4
  `ConstValueExcelConfigMgr` (`move_speed_limits_`), else against the enforcement in-game check.
- [x] `location.rs`, `area.rs`, `weather.rs`, `time.rs`, `tags.rs`: tests, then each.
- [x] The polygon half of `area_polygon_check`, once 017 loads `BinOutput/Scene/WorldArea`.
- [x] Official's city check on area entry (`findAreaCityId`), once 017 reads `CityConfigData`.
- [x] `persist.rs` with `proto/save.proto` importing `open_shen/common.proto`, and
  `proto/schema.lock`: lock, round-trip and dirty tests, then the entries.
- [x] Report to 032 (the `SceneUnlockFacts` writer from 057's events, the tag op, weather lock and
  quest range executors, the `SpeedKick` route) and to 057 (scene locks and forces are read here,
  so 057 stops sending `PlayerWorldSceneInfoListNotify`).
- [x] Record the in-game items in `INDEX.md`; full gate from `rust.md`.
- [x] Terrain reload after a loading scene tag op: tests, then `loads_terrain` and
  `reload_terrain` in `tags.rs`.
- [x] `SceneDummyPoints` and `dummy_point` in `scene.rs`, the game's load through 019, and 041's
  `DummyPoint` destination.
- [x] `cutscene.rs`: tests, then `play_cut_scene`, the finish handler, the leave hook and the
  timer end; 053's binding and `EVENT_CUTSCENE_END` route.
- [x] Climate meter as designed under "Climate meter": 017's climate area shapes, the tests
  first against `todo!()` stubs, then `ClimateMeter`, `climate_area_at`, the timer and
  `ClimateChanged`, 022's `climate_meter` switch, 032's props, buffs and login restore.
- [x] Client recovery: the pack carries the client's `ConfigClimate` as
  `Server/ConfigClimate.json` (7.2.0-wave46 and wave52), 017 reads its `common` and each
  template's type and speed, and `climate_rates()` is removed.
- [x] A full `TransClimate` meter moves the player to the area's nearest `transPoints` entry
  (official `checkTransferPlayerOnTransClimateFull`); 017 reads `transPoints` first.
- [x] 059's `SetClimateArea` carries the exec's scene id so its executor can call
  `modify_climate_area` with a ratio of 0, as official `MODIFY_CLIMATE_AREA` does.
- [x] The area play type as designed under "Climate meter": `ClimateTypeChanged`, the area type
  on `ClimateAreaChanged`, `area_play.rs` with its save field, 032's routes and login notify.
- [x] Official `onRegionalPlayStatusChange`: the `RegionalPlay` area play type and its
  `detail_play_type`, from 069's status hook and last play type (Progress 12-03-2026).

## Open questions

- Settled (11-27-2026, 009 client recovery): the 6.7 and 7.0 clients hard-code the scene entity
  as 0x0270_0001, which is `SCENE_ENTITY_ID` (the 7.2 0x9810_0001) at shift 21, so the gate's
  shift conversion gives those clients their own id. 6.5 and 6.6 share the 21-bit layout; no
  binary of either was checked (WLD-356).
- Answered (human, 11-26-2026): keep the pick until server-only data shows a `LevelTagDataNotify`
  dropping a tag. How official 7.2 treats a level tag in no `LevelTagGroupsExcelConfigData`
  series is not recovered. The 7.2 pack has 31 series covering 238 of 352 level tags, and 38 of the 58
  `QUEST_EXEC_CHANGE_SCENE_LEVEL_TAG` execs in its quests name a tag in none (137
  `5_2_TKC_02`, 190 `7_2_ZEBY_AF` and others). Official 3.4 answers -1 for such a tag, but its
  data predates them. Either the 7.2 server holds a series table the client lacks
  (`079#level-tag-series-beyond-the-client-table`) or its code changed after 3.4. Agent pick:
  `change_level_tag` applies such a tag's lists and stores it, removing no other level tag, so
  successive tags of one quest line (127, 128 and 129, `Mihai_P1` to `P3`) all stay in
  `OwnedWorld.level_tags`.
- Answered (human, 11-26-2026): add the margin once the in-game check shows the lag. With
  `area_polygon_check` on, the polygon test reads `PlayerLocation.pos`, which only the
  batched avatar moves update, while the client sends `EnterWorldAreaReq` as soon as its own
  position crosses. An honest player sprinting or gliding over a border can still be a few metres
  back on the old side and be refused, left with no `CurrentArea`. Official makes no polygon check
  on area entry. The margin would pass a point within a fixed distance of the polygon
  (`AreaPolygon::distance_xz`, about 10 m).
  - Built on this assumed answer (11-30, WLD-76) ahead of the in-game check: 10 m.
  - No human decision rides on WLD-76's check (12-01-2026): this answer is the rule it applies.

## Progress

- [11-18-2026] (02:34:37) M1 slice built on `feat/world-scene-core` as `open-shen-world-scene`,
  with the six retcodes in `open-shen-types`. Built: errors, kinds, ids, scenes and world state,
  peers, spawn and despawn, appear info and the costume notify, authority, the invocation router,
  movement with the official speed check (off by default, always logged), quest scene ranges,
  location broadcasts, game time, `apply_tag_ops` and `record_tag_op`, `lock_weather`, both save
  parts with `proto/schema.lock`. Answers checked against this text: one entity id counter per
  scene, official forwarding and speed check off by default were already written; other players'
  avatars always visible in a scene is 040's rule, and until 040 lands `aoi::viewers_of` is every
  player in the entity's scene, which keeps it. Not built, outside this run's crate: the 017 rows
  (`SceneRow` `type` and `subtype`, `WorldAreaRow`, `SceneTagRow`, `LevelTagRow`, `WeatherRow`),
  so `get_or_spawn_scene` is `get_or_spawn_scene_of_kind` (kind from the caller, the row's
  existence still checked), and `on_enter_world_area`, `active_scene_tags`, `set_scene_tag`,
  `change_level_tag`, `set_weather_area`, `PlayerWeather`, the weather notify and the
  `SceneUnlockFacts` react system wait for them; `AvatarChangeTraceEffectNotify` is not in the
  base schema, so a trace effect change is remembered in `ShownLook` and not sent; `ClimateType`
  is not in the base schema either; the polygon check needs `BinOutput/Scene/WorldArea` in the
  pack. Seams for 040 and 041 in this crate: `enter::ScenePresence` (the struct only),
  `aoi::viewers_of` (stub), `SpawnSpec` without `visibility`, `SceneKind` without `sight()`.
  Choices the design left open: `WorldState.main_scene` is `Option` (None for homes) and carries
  `owner_pause`; `SceneError::GameTimeLocked` is the locked `set_game_time`; no `FirstLogin` hook is
  registered, since the design gives it no work; the game clock is restored from
  `OwnedWorld.game_ms` on the owner's `Spawned` and the hour timer is rescheduled whenever the
  clock is replaced, so a restore or a time change emits `GameTimeChanged` but no
  `GameHourPassed`; lock and pause changes send `PlayerGameTimeNotify` and `SceneTimeNotify`
  (AstaPS `updateTime`); `ChangeGameTimeReq` is accepted from any player in the world.
- [11-18-2026] (02:58:35) 017's rows for this plan are in `open-shen-resources`; that change builds
  none of this plan's code. `weathers` is keyed by `areaID`, not the `weatherAreaId` the Data
  section lists: scripts' `SetWeatherAreaState` passes an `areaID` (all 61 ids in the 7.2 scripts,
  five of them no `weatherAreaId`), 107 `weatherAreaId`s name 224 rows and 126 rows' two ids differ,
  so a weather area is looked up by `areaID`. `WeatherRow.is_use_default` is read: official keeps
  such a row on `defaultClimate` and forecasts the rest from `templateName`, which is not read. 7.2
  scene tag 102 has `isDefaultValid` and a cond; official `isSceneTagValid` turns it on by default
  without checking the cond, unlike the rule in `tags.rs` above.
- [11-18-2026] (03:08:16) Review fixes on `feat/world-scene-core`, official 3.4 checked for each
  rule it names. Plan text changed to match: errors (`InvalidId`, `UnknownEntity`,
  `GameTimeOutOfRange`, `NotSceneOwner` added; `DuplicateRoute` dropped, since routes are a list
  per argument and nothing is refused; `ForeignTag` lands with `set_scene_tag`), ids (reserved
  indexes), spawn (targets and scenes checked first, client ids validated), despawn (deduped),
  peers (`WorldFullKick`), authority (no host fallback outside the scene, cleared authority
  announced as peer 0, no notify at spawn as official), the invocation table (official
  `should_be_authority`, unlisted arguments dropped), movement (missing motion or position and
  official-invalid rotations dropped, `FORCE_SET_POS_INFO` moves only monsters, bounds drag-back
  moves the server copy and needs a last valid position in this scene, official speed drag-back
  shape), the speed check (divisor `max(elapsed, 1000)` confirmed, scene sample on the normal
  limit, scene time bounded by the scene clock, samples per scene, kick once), `place_player`,
  time (owner-only `ChangeGameTimeReq` within 1440 minutes and two extra days, log-only
  cooldown, official `forceSetGameTime` arithmetic, pause intent kept through multi mode, owned
  world written each game hour), weather rows keyed by `areaID`. Checked and left as built: the
  last valid rule (official arms 500 ms ahead and waits 500 ms more, so the first update is past
  a second), no `GameHourPassed` on a time jump (official `forceSetGameTime`), no speed check on
  `SYNC_TRANSFORM` or `FORCE_SET_POS_INFO` (official has none).
  Deviations kept, with follow-ups: out of bounds drags back where official kills with
  `PLAYER_DIE_ABYSS` (switch when 042 and 049 bring death); `SceneLayout::contains` is inclusive
  and ignores height, official `isPosValid` is strict, needs `y > die_y` and refuses the origin in
  scene 3; `SYNC_TRANSFORM` still drops out-of-bounds or non-finite positions, official applies
  any; a non-finite `MotionInfo.speed` is stored as official does. Open against official, not
  changed: a locked time answers `FAIL` where official answers success and changes nothing unless
  `is_force_set`, which ignores the lock; `ChangeGameTimeRsp.cur_game_time` is the resulting
  minute, official echoes the requested one. The `CONST_VALUE_MOVE_SPEED_CHECK_PARAM` task stays
  open: the 3.4 loader and `getMoveSpeedCheckIntervalTimeMs` have no body in the decompiled code.
  Report to 032: insert `SceneLayouts` from the scene scripts at world init (without it no bounds
  check runs) and `WorldSceneConfig` from `[game.world]`; `set_game_time` returns
  `Result<(), SceneError>`; scenes spawn through `get_or_spawn_scene_of_kind` until the 017 scene
  type lands; route `SpeedKick` and `WorldFullKick` to a kick; executors `lock_game_time`,
  `lock_weather`, `register_quest_scene_range`, `unregister_quest_scene_range`, `record_tag_op`
  with `apply_tag_ops`, and 054's `PauseChanged` to `set_paused`; the `SceneUnlockFacts` writer
  from 057's events waits for the 017 rows. Report to 041: call `place_player` on every scene
  entry and transfer, instead of writing `PlayerLocation` and removing `SpeedSamples` itself.
  Report to 057: stop sending `PlayerWorldSceneInfoListNotify`; this crate sends it once the 017
  rows exist. Blocked on the 017 rows (`SceneRow` type and subtype, `WorldAreaRow`,
  `SceneTagRow`, `LevelTagRow`, `WeatherRow`, being added on `feat/resources-player-rows`):
  `active_scene_tags`, `set_scene_tag`, `change_level_tag`, `set_weather_area`, the weather
  notify, `PlayerWorldSceneInfoListNotify` and the `SceneUnlockFacts` react system, so 041's
  scene burst rows for tags and weather and 057's scene info wait for them too.
- [11-18-2026] (03:40:14) 040 landed on `feat/world-scene-enter`: the seams above are filled.
  `SpawnSpec` carries `visibility`, scenes get `SceneSight` from `SceneKind::sight`, spawn and
  despawn push per player through the views, `update_sight` runs before `refresh_authority`, and
  `aoi::viewers_of` lists active views holding the entity, players' current avatars being
  `Always` (the answer that other players' avatars are always visible in a scene). The 039 tests
  now give players avatars where they must see a ranged entity.
- [11-18-2026] (04:02:51) Game time follows official 3.4 on `feat/world-scene-enter`: a locked time
  answers `ChangeGameTimeReq` with success and no change unless `is_force_set`, which ignores the
  lock, and `ChangeGameTimeRsp.cur_game_time` echoes the requested `game_time`.
  `SceneError::GameTimeLocked` is gone. Report to 032: `set_game_time` now returns `()` and does
  nothing while locked, and the new `force_set_game_time` ignores the lock.
- [11-18-2026] (04:09:03) From 032 phase 1: `SceneLayouts` is filled from the scene meta scripts
  and `WorldSceneConfig` from `[game.world]` by the game's world preset; `SpeedKick`,
  `WorldFullKick` and `PauseChanged` are routed. The quest executors wait for 059's intents.
- [11-18-2026] (12:13:57) Built on `feat/world-scene-enter` for 041's burst: `active_scene_tags`
  (plain defaults plus the owner's ops) and `world_scene_info_list` (official
  `fillPlayerWorldSceneInfoListNotify`: every `SCENE_WORLD` row, locked unless the main scene or in
  `SceneUnlockFacts.unlocked_scenes`), and `SceneStamp` on every scene (official begin time and
  transaction, one per instance). Still 039's and not built: `set_scene_tag`, `change_level_tag`,
  `PlayerWeather` and `set_weather_area` (041 sends an empty `SceneAreaWeatherNotify` at done
  until then), and the react system that resends the scene list on `Changed<SceneUnlockFacts>`.
- [11-18-2026] (12:31:40) `active_scene_tags` on `feat/world-scene-enter` now keeps every
  `isDefaultValid` row, cond or not, as official `isSceneTagValid` and `getActiveSceneTagList`
  do, so 7.2 tag 102 is on by default; the Interfaces line above says so.
- [11-18-2026] (12:44:30) On `fix/world-scene-time-owner-uid`: every `PlayerGameTimeNotify`, the
  10 s sync and the change and lock pushes, now carries the world owner's uid instead of the
  receiver's, as official; the Time section says so. `SceneTimeNotify` has no uid and weather sends
  nothing yet, so neither had the same mistake.
- [11-18-2026] (15:55:00) Built on `feat/world-scene-area-weather`, each rule checked against
  official 3.4 and written into the sections above: `EnterWorldAreaReq` (official `enterArea`:
  level 2 ids resolve to their level 1 parent, unknown areas `FAIL`, other area types echoed; the
  scene check runs only with `area_polygon_check`, since official has none), `WorldAreaEntered`,
  `PlayerWeather`, `ClimateType`, `set_weather_area` and `weather_notify` (official `toClient`, so
  no `weather_gadget_id`, unlike the AstaPS rule this plan named), 041's done notify now filled,
  `set_scene_tag` and `change_level_tag` with `SceneDataNotify`, `LevelTagDataNotify`,
  `SceneTagChanged` and `LevelTagChanged`, `SceneError::ForeignLevelTag` and `LevelTagActive`
  (official refuses an active level tag), the react system resending the scene list and the force
  changes on the owner's `Changed<SceneUnlockFacts>`, and `GetScenePointReq` and
  `GetSceneAreaReq` answered empty (057's records are not built; filled since by
  `crates/open-shen-player-core/src/scene_progress/`). Not built: the polygon half of
  `area_polygon_check` (no 017 loader for `BinOutput/Scene/WorldArea`) and official's city check on
  area entry (no `CityConfigData` row); `SceneEntitiesMovesReq` and `SceneEntityMoveReq`, which
  official 3.4 defines but never handles; a code for 7.2's `CLIMATE_VOLCANO_OUTSIDE`. Report to
  032: executors `set_scene_tag`, `change_level_tag`, `set_weather_area` (wrapping 059's plain
  ids), and the `SceneUnlockFacts` writer, whose changes are now resent. Report to 041:
  `LevelTagDataNotify` is not in the scene burst, so a relog shows default level tags until the
  next change.
- [11-18-2026] (18:30:00) Review fixes on `feat/world-scene-area-weather`: removed forces go out
  as `SceneForceLockNotify` and each scene's force changes as their own notifies; `set_weather_area`
  takes official's open flag instead of a climate, closing clears only the current area, and a
  row of another scene sends the empty notify; a failed level 1 lookup on area entry clears
  `CurrentArea` as official does; `SceneDataNotify` from tag changes goes to the scene's players
  by uid, since the game drops `Recipient::Scene`; 041's burst now carries `LevelTagDataNotify`.
  Corrected: the earlier entry's "each rule checked against official" did not hold for
  `change_level_tag`, which clears every level tag of the scene where official clears one series
  (now under Open questions); the polygon check waits for a 017 loader, not for the files.
- [11-18-2026] (19:30:00) Weather text names 045's `ChangeEnviroWeather` as the caller that
  needs a climate setter (official `changeEnviroWeatherHander` sets the area's ability climate and
  transition time); the setter is not built, and 045 is told not to map the action to
  `set_weather_area`.
- [11-18-2026] (20:36:09) The polygon half of `area_polygon_check` is built on
  `feat/resources-name-lookup-area-polygon`: with the switch on, `EnterWorldAreaReq` also needs the
  current avatar's `PlayerLocation.pos` inside the level 1 area's polygon from 017's
  `WorldAreaShapes`, else `AREA_NOT_IN_SCENE` with a debug line. As official
  `checkPointInLevel1Area`, an area with no polygon fails, so with the switch on the 18 scene 3
  `LEVEL_1` areas the 7.2 pack has no shape for (51, 52, 54 to 61, 70 to 77) are refused. Tests
  `an_avatar_outside_the_area_polygon_is_refused_only_with_the_check_on` and
  `an_area_without_a_polygon_is_refused_with_the_check_on` were seen failing first. Still not
  built: official's city check on area entry, since no 017 row carries `CityConfigData`.
- [11-18-2026] (20:51:58) Review fixes on `feat/resources-name-lookup-area-polygon`. Corrected:
  the polygon test is official `isInSimplePolygon`, not `checkPointInLevel1Area`, whose
  `InteriorCheckablePolygon` strip test has a 0.001 tolerance; only the missing-polygon refusal is
  taken from it. The testing pack shapes `LOCKED_WORLD_AREA` around the born point, so
  `an_area_of_another_scene_is_refused_only_with_the_check_on` refuses only on the scene (seen
  failing with the scene half removed). The refusal of a player whose synced position lags the
  border is under Open questions, with a new in-game check for sprinting and gliding over it.
- [11-18-2026] (21:16:17) From 041's saved position fix: the minute saves did carry the live
  position (the `OWNED_WORLD` part reads `PlayerLocation` on the owner, whose `Changed` dirties it,
  and `SavedPresence.cur_scene` is set on every own-world join). The stale spawn came from 041's
  `Resume`, which now reads `last_valid_pos` live (official `getPlayerLocation`). New test: a walked
  owner saved and restored resumes at its last valid position.
- [11-19-2026] (00:58:24) From 046's sweep: `despawn_scene` runs the new
  `InfoHooks::despawning` before its member loop, so world-group saves and drops the scene's groups
  at once, while their members still exist. The weather note above is out of date on data: the
  7.2 pack holds `Scripts/Scene/<s>/scene<s>_weather_areas.json` (`area_id` plus an xz polygon;
  348 areas in scene 3). Each area's default climate is already here
  (`WeatherExcelConfigData.default_climate`, as `set_weather_area` maps it), which official
  `WeatherArea::refreshWeatherArea` uses on the first refresh. Weather by position still needs a
  table for the areas file and official `findWeatherAreaByPosition` (weather grid, height
  areas); 046's `weathers` gate waits only on that. The later `randWeather` refresh over
  `WeatherTemplateExcelConfigData` is a refinement, not a blocker.
- [11-19-2026] (02:29:11) From 044's follow-up (human answer "Give it an id, as official"):
  `ids.rs` adds `SCENE_ENTITY_ID` (`0x13800001`, official `EntityMgr::createSceneEntity`), and
  `entity_by_id` answers it with the scene root as official `Scene::findEntity` does; test
  `the_scene_entity_id_finds_the_scene_itself`, plus `no_allocated_id_can_be_the_scene_entity_id`
  pinning `ENTITY_MAX_INDEX` below its index.
- [11-19-2026] (03:01:09) Weather by position built on `feat/world-group-weather-gate` (human:
  "Build in M2"): `climate_at` and `MeshCell` in `weather.rs`, over 017's new `weather_areas`
  and `WeatherRow.max_height`, as the Weather section now describes (official
  `findWeatherAreaByPosition` with no previous area, border and inner cells, priority then id,
  closed areas, height border, height area, open areas as at scene init). Five tests, seen failing
  on a `todo!()` first. Not built: a script's `SetWeatherAreaState` moving the scene's areas (new
  open question) and the forecast refresh of rows without `isUseDefault`.
- [11-19-2026] (11:27:13) Scene weather areas design on `feat/world-scene-weather-areas`, each
  official 3.4 (`Scene::addWeatherArea`, `removeWeatherArea`, `initWeatherArea`,
  `findWeatherAreaByPosition`, `PlayerWorldScene` saving `SceneAllWeatherInfoBin`), for 059's
  weather execs:
  - `WeatherAreas { open: BTreeSet<WeatherAreaId>, closed: BTreeSet<u32> }`: open height areas (a
    row's `areaID`) and closed weather areas (a row's `weatherAreaId`), official
    `weather_area_map_` and `closed_weather_area_set_`. `OwnedScene.weather_areas:
    Option<WeatherAreas>` holds a scene's state once an open or close touched it.
  - `WeatherAreas::init(self, tables, scene)` is official `initWeatherArea` over the stored state:
    each row of the scene whose height area is not open and whose weather area is not closed
    opens its height area when `isDefaultValid`, else closes its weather area. Rows go in
    ascending `areaID` where official walks a hash map; no 7.2 weather area mixes valid and
    invalid rows, so the order changes nothing. `scene_weather_areas(world, scene)` is the
    owner's stored state with `init` over it, the defaults with the owner away.
  - `open_weather_area(world, area)`: `UnknownWeatherArea` with no row, `WeatherAreaOpen` when
    open; else the height area opens and its weather area leaves the closed set.
    `close_weather_area(world, area)`: `UnknownWeatherArea`, `WeatherAreaNotOpen` when not open;
    else the height area closes and its weather area joins the closed set. Both act on the row's
    scene of the owned world; the owner away is ignored, as for scene tags.
  - `climate_at` takes the scene's `&WeatherAreas`: a closed weather area is skipped, and a
    picked height area that is not open is `NONE` with no next candidate (official
    `findWeatherArea` returns null there).
  - Saved as `OwnedSceneBin.weather_areas = 7`, `SceneWeatherAreasBin { repeated uint32
    open_areas = 1; repeated uint32 closed_weather_areas = 2; }`, both ascending.
  - Not built: the notifies. Official `onAddWeather` and `WeatherArea::removeAllPlayers` re-run
    `findWeatherAreaByPosition` for the scene's players, and `updateCurrentWeatherArea` sends
    `SceneAreaWeatherNotify` on a change; that is the player's weather taken from position, still
    under Open questions. `SetWeatherAreaState`, whose official body is the same open and close,
    stays unbound for the same open question (`set_weather_area` is what this plan names for it).
  - Tests: `weather.rs` `init_opens_valid_height_areas_and_closes_the_rest`,
    `climate_at_skips_a_closed_weather_area_and_reads_an_opened_one`,
    `a_height_area_not_open_is_climate_none`,
    `opening_and_closing_moves_the_owner_scene_weather_areas`; `persist.rs`
    `owned_world_round_trips_through_its_part` with weather areas. In-game: a quest exec opening
    a weather area, waiting on the notify.
- [11-19-2026] (11:35:16) Scene weather areas built on `feat/world-scene-weather-areas` as the
  design above, the Weather, Persistence and Events and intents sections now saying so; the
  four `weather.rs` tests and the extended round trip seen failing on `todo!()` stubs first. 046's
  `weathers` gate passes the scene's `scene_weather_areas` to `climate_at`. Not built, both
  under Open questions: the open and close notifies, and binding `SetWeatherAreaState`.
- [11-19-2026] (11:46:42) Answer to the position weather open question, pick: official, banked
  (the scene keeps its open and closed areas, players take their weather from position). Design,
  each official 3.4:
  - `PlayerWeather { area, climate, prev }` is the open height area the player stands in
    (official `weather_area_wtr_`), its climate, and `prev`, the `weatherAreaId` last entered
    and kept after leaving it (`prev_weather_area_id_`). `update_current_weather` is official
    `updateCurrentWeatherArea`: a different area replaces it, `prev` follows a non-empty one, and
    `SceneAreaWeatherNotify` goes out to a player with a `ScenePresence`.
  - `weather_area_at(tables, scene, pos, cell, areas, prev)` is official
    `findWeatherAreaByPosition`: as `climate_at`, plus a plain area in a border cell matches
    when it is `prev`. `climate_at` is it with no `prev`. The cell comes from the `WeatherCells`
    hook world-group installs (the scene script's Normal mesh, official `getWeatherGridVec`);
    without it no position has an area, as official without a grid.
  - Callers: `join_scene` with no `prev` (official `playerEnter`), `leave_scene` with none
    (`playerLeave`), a 1 s wall timer per world for each player in a scene and not entering,
    rechecking only past 0.5 m on the plane or 10 m up or down from the last checked position
    (`updateClimateMeter`, `check_climate_position_`, kept in `ClimateCheck`), `open_weather_area`
    for every player of the scene with no `prev` (`onAddWeather`), `close_weather_area` for the
    players standing in the closed area with their `prev` (`WeatherArea::removeAllPlayers`).
  - `open_weather_area` and `close_weather_area` take the scene, as official acts on a scene
    object: the quest exec passes the row's scene (`getPersonalScene`), Lua the frame's scene.
    A World or Room scene keeps its state on the owned world (saved, as official
    `PlayerWorldScene`); any other scene keeps it on its root as `SceneWeather` while spawned
    (official saves no other scene).
  - `set_weather_area` (the per-player set) is removed: official has none. The weather lock stays
    the owner's state; official reads it only to hold the forecast refresh
    (`refreshWeatherArea`), not built, so it gates nothing here.
  - 053: `SetWeatherAreaState(height_area_id, open)` on the frame's scene: 0, or -1 when the area
    is already in that state or has no row (official checks `findWeatherArea` first).
  - Tests: `weather.rs` `a_border_cell_matches_a_plain_area_only_as_the_previous_one`,
    `opening_and_closing_moves_the_players_standing_in_the_area`,
    `moving_rechecks_past_half_a_metre_or_ten_metres_up`,
    `entering_and_leaving_a_scene_take_and_drop_the_weather_area`,
    `a_dungeon_keeps_its_weather_areas_on_the_scene`; 053 `fns/scene.rs`
    `set_weather_area_state_fails_when_the_area_is_already_in_that_state`.
- [11-19-2026] (11:56:26) Position weather built as the design above (pick: official, banked);
  the open question is removed and the Weather section says what is built. Five new
  `weather.rs` tests, seen failing on stubs first; the five tests of the per-player
  `set_weather_area` went with it. 053 binds `SetWeatherAreaState`. Not built: the forecast
  refresh (`refreshWeatherArea`, the only reader of the weather lock) and 045's climate setter.
- [11-19-2026] (12:35:12) Review fixes on `feat/world-scene-weather-areas`: `init` runs once at
  scene spawn over the stored state and reads return it as is, so opening one height area of a
  weather area whose rows all start shut no longer closes it again; a Room scene inits none and
  room weather at the room's world position is not built (no room position table). Added
  `enter_weather_area` for 053's `EnterWeatherArea`. Four new `weather.rs` tests, seen failing
  first; the test pack's `RAINY` gained a second, shut height area.
- [11-19-2026] (15:31:01) On `feat/script-m5-scene-calls`, review fixes for 053's scene tag calls:
  `scene_tags_reachable` (official `addSceneTag`'s lookup) gates `set_scene_tag` with the new
  `SceneError::UnreachableTags`, so a transient dungeon takes tag ops only while the owner is in
  it; `despawn_scene` drops them and `OWNED_WORLD` never saves them. 059's quest `SetSceneTag`
  intent goes through the same gate. Tests
  `a_transient_dungeons_tags_need_the_owner_inside_and_end_with_the_instance` and
  `owned_world_round_trips_without_a_transient_dungeons_tag_ops`, seen failing first. The
  missing terrain reload is under Open questions.
- [11-19-2026] (21:59:49) Server-side-only data this plan meets is recorded in 079 entry
  `079#server-group-block-and-scene-lua`.
- [11-19-2026] (22:18:21) Client recovery, kept out of 079 (the 7.2 client holds it): the scene meta
  file `scene<id>.lua` (`begin_pos`, `size`, `born_pos`, `born_rot`, `die_y` and the block list) for
  scenes new in 7.2. Older clients treat every `Scene/<id>/` Lua file as server-only except that
  file and its dummy points; recovered by extracting `scene<id>.lua` from the 7.2 client's Lua
  assets.
- [11-19-2026] (22:27:48) From 048's client gadgets (`fix/world-gadget-client-gadgets`): a
  `FromClient` id's category is read past the 7.2 client's `CLIENT_ID_BIT` (bit 31), and
  `EntityIndex::holds_index` counts an index a marked id holds, so an unmarked client id or a
  server id never reuses it.
- [11-19-2026] (22:36:17) Client recovery, kept out of 079: the room position in the world is not
  a missing table. Official `JsonConfigMgr::rewriteScenePointConfig` fills it from the world's main
  scene points: each `PersonalSceneJumpPoint`'s `tranSceneId` (the room) maps to its `pos`, which
  `findRoomPositionInWorld` reads. The 7.2 scene point binouts carry those points (scene 3 has 71
  with `tranSceneId` set, point 1035 to room 1087), so room weather can be built from them.
- [11-20-2026] (01:58:03) On `feat/world-scene-terrain-reload`, from the human's answers of
  2026-11-19: terrain reload "Now" (removed from Open questions), dummy points built, and the
  `PlayCutScene` wait designed here. Built: `set_scene_tag` and `change_level_tag` jump each
  player of a scene whose ops name a loading tag to its own `PlayerLocation` with
  `TransferReason::ReloadTerrain`, before the `SceneDataNotify` (official `processSceneTag`;
  test fixtures now mark every tag `isSkipLoading` but `LOADING_TAG`). `SceneDummyPoints`, filled
  by the game from `scene<s>_dummy_points.lua` (019's new `load_dummy_points`; a broken file
  refuses the start), resolves 041's `DummyPoint` and 059's named scene ranges. `cutscene.rs`
  holds the wait (official `SceneMiscComp`). Agent picks: a `Reload` undo op counts as an op
  for the reload (official's level tag path has no undo, see the level tag question); official
  `onPlayerEnter` replay not built (Cutscenes). Tests, each seen failing on a `todo!()` stub
  first: `a_loading_tag_jumps_each_scene_player_in_place`, `a_skip_loading_tag_reloads_nothing`,
  `a_player_already_entering_is_not_reloaded`, `a_dummy_point_is_found_only_in_its_own_scene`,
  041's `a_dummy_point_resolves_to_its_pos_and_rot_and_a_missing_one_is_not_found_config`, and
  the six `cutscene.rs` tests. Item 2 of the answers (`SetWeatherAreaState` per scene) was
  already on main from `feat/world-scene-weather-areas`; nothing changed for it.
- [11-20-2026] (01:34:26) First review fixes on `feat/world-scene-terrain-reload`: official
  `onPlayerEnter` is built as `player_entered`, run on every `SceneInitFinishReq`, so a same-scene
  jump (this branch's terrain reload among them) counts a waited player finished or, for the last
  one, replays the cutscene (Cutscenes). Tests
  `a_waited_player_jumping_in_the_scene_counts_as_finished` and
  `the_last_waited_player_jumping_in_the_scene_replays_the_cutscene`, seen failing on an empty
  stub first. 059's `isNotInSceneRange` now logs a range with no centre, as its text said.
- [11-20-2026] (01:41:06) Second review fix on `feat/world-scene-terrain-reload`: the cutscene
  replay in-game check now uses a same-scene `tp`, since no console command changes a scene tag.
- [11-20-2026] (02:21:49) The `tags.rs` in-game check no longer changes the scene 5 level tag "by an
  admin command": no stock command does. It now names the level tag admin command it waits on,
  official's GM `LEVEL_TAG CHANGE`, and stays unticked.
- [11-20-2026] (01:37:55) `time.rs` starts a new owner's game clock at `CONST_VALUE_INIT_GAME_TIME` hours on the
  first login (official `PlayerBasicComp::onFirstLogin`), so a fresh account opens at 07:18
  instead of midnight.
- [11-20-2026] (02:31:16) `time.rs`'s first login also locks the new owner's game time and weather
  (official `PlayerBasicComp::onFirstLogin` sets both locks), so the opening holds 07:18 and its
  weather until the Prologue's quest execs unlock them.
- [11-20-2026] (06:58:34) 059's slice B: the scene seam's `GetMapAreaReq` answers with the world
  owner's map areas (057's `MapAreas` over the rows), as official reads the host's
  `PlayerSceneComp`. The dynamic group and flow suite execs cross through the quest seam into
  046 only; nothing in the scene core changed.
- [11-20-2026] (11:11:25) `SCENE_ENTITY_ID` is now `0x98100001`, the id the 7.2 client names the
  scene by in its ability invokes (`target_id`, `attacker_id`); 3.4's `0x13800001` reads as a
  monster at shift 27. `no_allocated_id_can_be_the_scene_entity_id` now asserts its category
  (19) is none the server allocates, and a second test pins the 7.2 value.
- [11-20-2026] (15:51:50) On `feat/script-level-tag-and-reminders`, the level tag removal question
  answered by the orchestrator (official 3.4 wins): `change_level_tag` removes only the current tag
  of the target's series subgroup, counts each untouched subgroup's initial tag as current (new
  `current_level_tags`, official `getCurLevelTagIdVec`, also the `LevelTagDataNotify` list) and
  refuses a tag in no series (`SerieslessLevelTag`), on 017's `LevelTagGroupsRow`. The undo stays
  open. Not changed: 041's burst and the game's quest reads still list `OwnedWorld.level_tags`
  alone, without the initial tags (the burst changed in the next entry). Tests `a_level_tag_change_leaves_the_other_series_alone`,
  `an_initial_level_tag_is_current_until_its_subgroup_changes` and
  `a_level_tag_in_no_series_is_refused`, each seen failing first.
- [11-20-2026] (16:07:45) Second review fixes on `feat/script-level-tag-and-reminders`, each test
  seen failing first. `change_level_tag` no longer undoes a removed tag's `removeSceneTagIdList`
  (orchestrator, official 3.4 has no undo: series 29's 71 to 72 brought scene tag 1190 back),
  test `changing_the_level_tag_applies_only_the_new_tags_scene_tags`. A tag in no series is
  applied and stored instead of refused, as most 7.2 quest targets are in none
  (`SerieslessLevelTag` dropped; agent pick and open question), test
  `a_level_tag_in_no_series_applies_and_leaves_the_others_alone`. 041's burst lists
  `current_level_tags`, initial tags included, as official `getCurLevelTagIdVec`, test
  `level_tag_data_carries_the_current_level_tags`.
- [11-20-2026] (18:28:07) `fix/gate-combat-invoke-sequence`: co-op movement sync on 7.2. Static
  analysis of the 7.2 client: its scene handler turns each received `CombatInvocationsNotify`
  entry into a combat or move sync task keyed by a sequence and the entry's index, orders a remote
  entity's tasks by that pair, and drops a task whose sequence is 0. Under its default flag the
  client takes that sequence for `CombatInvocationsNotify` (5791) from body field 4
  (`client_sequence_id`), and for the standalone `Evt*Notify` packets from
  `PacketHead.client_sequence_id`. The gate sent both as 0, so no remote avatar ever moved.
  Design, in the gate's `Outbound` (026): a frame answering a request echoes its seq as before;
  every other frame takes the session's next pushed seq, from 1, as its head seq, and a pushed
  `CombatInvocationsNotify` also gets that value as its body `client_sequence_id`, encoded with
  the session version's own numbering and appended to the encoded body (the last value wins, so
  fan-out keeps one shared encode). Tests seen failing on `todo!()` stubs first:
  `pushed_frames_take_increasing_head_seqs_and_responses_echo_theirs`,
  `a_pushed_combat_notify_carries_its_head_seq_in_the_body_too` and
  `a_response_or_another_kind_keeps_its_body`. The protocol names base field 5000
  `client_sequence_id` (v70's 1, now paired) and maps it to 4 on v72 from AstaPS and the dump's
  uint32 there. A first in-game run with only the head stamped still showed no remote movement.
  The co-op walk check is the unticked item on `outbound.rs` in `src/open-shen-gate/INDEX.md`.
- [11-20-2026] (19:53:13) `fix/gate-combat-invoke-sequence` review fixes: `Outbound`'s debug
  lines log the head seq each frame went out with, as a pushed body is logged before its stamp.
  The v72 generator, rerun on the maintainer-supplied 7.2 version dump with AstaPS, emits
  `client_sequence_id = 4` on its own from AstaPS's tree, so it needs no `overrides.json` entry.
  026 records the pushed seq rule and how it departs from official 3.4.
- [11-20-2026] (22:55:56) On `feat/world-scene-aoi-eye-vision`: `get_or_spawn_scene(world,
  scene_id)` takes the kind from the `SceneRow` type through `SceneKind::from_type` (official
  `SceneMgr::createScene`'s switch; an unsupported type is `UnsupportedKind`);
  `get_or_spawn_scene_of_kind` stays for callers and fixtures that pick the kind. 017's `CityRow`
  (`ExcelBinOutput/CityConfigData.json`, `cityId` and `areaIdVec`; the 7.2 pack's four obfuscated
  columns are ignored) and the city check on area entry are built. Official refuses a duplicate area
  across cities at load; not ported. Tests `get_or_spawn_scene_takes_the_kind_from_the_scene_row`,
  `a_level_one_area_in_no_city_fails_and_leaves_no_area`, seen failing first. Not run in-game.
- [11-20-2026] (23:40:00) Review fix on `feat/world-scene-aoi-eye-vision`: 041's `join_scene` and
  transfer start now spawn through `get_or_spawn_scene`, so the new function has its callers;
  world-dungeon's dungeon entry is left for 050 (open task above).
- [11-21-2026] (19:38:25) On `fix/game-scene-unlock-facts`, where 032's `SceneUnlockFacts`
  writer made `resend_unlock_facts` live: the scene list now goes out only when `unlocked_scenes`
  moved, and each added or removed force is its own `SceneForceUnlockNotify` or
  `SceneForceLockNotify` to that scene's players (official `Scene::unlockForce` and `lockForce`),
  no longer a batch to the owner. `ShownForces` became `ShownUnlocks`. Tests
  `a_force_only_change_sends_no_scene_list`, `a_force_change_of_an_unspawned_scene_sends_nothing`
  and the reworked `an_unlock_fact_change_resends_the_scene_list_and_the_force_changes`, seen
  failing first. Not run in-game.
- [11-21-2026] (19:50:02) The resend no longer waits for the owner's `ScenePresence`: guests still in a scene get
  the force notifies while the owner loads elsewhere, and the list skips only that owner. Test
  `a_force_change_reaches_the_scene_while_the_owner_is_between_scenes`, seen failing first.
- [11-21-2026] (20:04:31) On `fix/world-scene-home-scene-list`: official
  `broadcastPlayerWorldSceneInfoListNotify` sends the owner's list to its `PlayerWorld` and then to
  every player in the owner's `HomeWorld` (`getMyHomeWorld`, skipped when null); a big world's
  broadcast now emits `WorldSceneListSent`, which 032's seam runs in the owner's loaded home
  (`in_home`, skipped quietly when unloaded). Not built: the list inside a home, on an unlock there
  or in the home entry burst (official `HomeWorld::notifyWorldData` and `playerEnter` send each
  entering player its own list). A player in a home is a `Guest`, so its `OwnedWorld` tag ops stay
  dormant there and a list built in the home would carry only default tags; it needs those tag ops
  carried into the home (a `Player` scope copy, or the owner's part decoded in its own home). Tests
  `a_scene_list_resend_is_handed_on_for_the_owners_home` and the extended
  `setting_a_scene_tag_notifies_the_scene_and_the_world`, seen failing first, and
  `a_home_world_builds_no_scene_list_on_an_unlock`. Not run in-game (no home entry until 033).
- [11-21-2026] (20:34:06) Review fixes on `fix/world-scene-home-scene-list`: a scene tag op sends
  the list only when a touched scene is `SCENE_WORLD` (official `processSceneTag`), so a dungeon
  tag sends none in either world; the owner's first `SceneUnlockFacts` write (032 writes it on
  spawn, empty without `SceneProgress`) sends no list, as official broadcasts only after an unlock
  or lock; the home drops a list older than the last it sent (032). The burst comment names the
  owner's tag ops as what a home list waits on. Tests `a_dungeon_scene_tag_sends_no_scene_list` and
  `the_first_unlock_facts_write_sends_nothing`, seen failing first. Not run in-game.
- [11-21-2026] (20:51:30) The owner's first `SceneUnlockFacts` write sends no force notifies either, as official
  sends forces only from `unlockForce` and `lockForce`. The home and force tests now prime the
  facts first, so each covers its own rule (the home test fails with the big-world check removed).
- [11-21-2026] (20:58:10) For 034's `weather` command: `force_climate(world, player,
  Option<ClimateType>) -> Option<WeatherAreaId>`, official
  `PlayerSceneComp::setCurrentWeatherTypeByGm` and `WeatherArea::setCurrentWeatherTypeByGm`, sets (or with `None` removes) a `ForcedClimates`
  entry for the player's height area and gives every player standing in that area the climate
  with a `SceneAreaWeatherNotify`; `None` back, and nothing changed, outside every area.
  `update_current_weather` takes the forced climate over the row's `defaultClimate`, so it holds
  when a player walks out and back. Runtime only, keyed by `areaID`: official saves its climate
  in `SceneWeatherInfoBin`, but its forecast refresh overwrites a GM climate anyway, and no
  forecast runs here. `ClimateType::name` added for the reply. Tests seen failing on a `todo!()`
  stub first: `a_forced_climate_holds_through_leaving_the_area_until_cleared` and
  `forcing_a_climate_outside_every_weather_area_changes_nothing`.
- [11-21-2026] (21:17:39) On `fix/game-home-follow-ups`: the scene list inside a home is still
  not built. The home world can see the owner's `SceneUnlockFacts` (032 writes them on the
  owner's spawn in any world), but not the owner's scene tag ops: the owner enters its home as a
  `Guest` (20:04:31 above), so its `OwnedWorld` stays dormant there and `active_scene_tags` reads
  only the defaults. Blocked on carrying the tag ops into the home (a `Player` scope copy, or the
  owner's big world part decoded in its home), and on 033's home entry for any player to be in a
  home at all.
- [11-21-2026] (21:22:24) Review fixes on `feat/game-weather-command`: `climate_at` takes
  `Option<&ForcedClimates>` and returns the found row's forced climate over its default, as
  official `findWeatherByPosition` returns `WeatherArea::getCurClimateType`; 046's `weathers` load
  gate and ScriptLib `GetCurrentGroupWeather` pass the resource. `close_weather_area` drops the
  closed height area's forced climate, as official `removeWeatherArea` erases its `WeatherArea`,
  so a reopened area starts on its default. Tests
  `a_forced_climate_replaces_the_default_of_its_height_area_only` and the extended
  `opening_and_closing_moves_the_players_standing_in_the_area`, seen failing first; the forced
  climate test now checks the walk out and back and the re-entry notify.
- [11-21-2026] (22:27:21) Climate area state (`feat/script-scene-tips-level-tags`, for 053's
  `CloseClimateArea` and `ModifyClimatePolygonParamTable`): `climate.rs` with
  `climate_area_type` (official `getClimateTypeByClimateAreaId`: 0 for area 0 or a closed area,
  else the changed type, else 017's config type, 0 without a config) and `modify_climate_area`
  (official `modifyClimateAreaType`: `UnknownClimateArea` without a config, type 0 drops the
  change and closes the area, any other sets it and reopens). The state is official
  `climate_area_map_` and `closed_climate_area_set_`, kept in `WeatherAreas` beside the weather
  areas and saved with them (`SceneWeatherAreasBin` fields 3 and 4, as official
  `SceneAllWeatherInfoBin`), on the owned world for a world or room scene and on the scene
  otherwise. Not built: official then runs `PlayerBasicComp::onClimateAreaChange` with
  `meter_inherit_ratio` for each scene player; no climate meter exists. Tests
  `an_area_reads_its_config_type_until_changed_or_closed`, `an_area_with_no_config_is_refused`,
  `a_dungeons_climate_lives_on_its_scene` and the save round trip, seen failing first.
- [11-21-2026] (22:27:34) `change_level_tag_jumping(world, scene, tag, Option<&TerrainJump>)` for
  053's `ChangeToTargetLevelTagWithParamTable`; `change_level_tag` passes none. Official
  `changeToTargetLevelTag` hands its `LevelTagChangeParam` to `processSceneTag` of the level
  tag's own scene only, which then reloads the terrain whatever `isSkipLoading` says, and
  `notifyClientReloadTerrain` sends the n-th scene player (the last spot past the end) to that
  spot with the jump's rotation, as reason `ReloadTerrain`. Test
  `a_level_tag_jump_puts_each_scene_player_on_its_spot_with_the_rot` (three players, two spots,
  a skip-loading tag), seen failing first.
- [11-21-2026] (23:13:00) The climate area state now exists (`climate.rs`, above); only the climate
  meter is missing. 059's `MODIFY_CLIMATE_AREA` exec and this plan's `SetClimateArea` executor
  can now call `modify_climate_area`, as official's quest exec calls
  `Scene::modifyClimateAreaType` with a ratio of 0, which no meter reads yet. The climate area
  files are server data (`079#scene-climate-areas`).
- [11-21-2026] (23:31:17) On `feat/script-world-records-bindings`: `skip_game_time` (`time.rs`) for 053's
  `SkipTeyvatTime`; `force_set_game_time` shares its clock move. Two tests seen failing on
  `todo!()` first.
- [11-22-2026] (11:05:53) Task boxes synced with main: the 017 scene rows
  (`crates/open-shen-resources/src/excel/scene.rs`) and `entity.rs` and `info.rs`
  (`crates/open-shen-world-scene/src/`) ticked. Left open: the 050 follow-up, since
  `crates/open-shen-world-dungeon/src/enter.rs` still calls `get_or_spawn_scene_of_kind` with
  `SceneKind::Dungeon`; the `CONST_VALUE_MOVE_SPEED_CHECK_PARAM` confirmation, which is research.
  Docs only.
- [11-22-2026] (16:17:54) The `InfoHooks` block synced with `info.rs` on main: `mp_level_enter`,
  `avatar_entered`, `avatar_left`, `may_enter`, `joining`, `joined` and `dungeon_id` added
  with their users. Docs only.
- [11-22-2026] (17:29:47) `InfoHooks::leaving` (051's M8 sweep fixes): run on each non-avatar
  `despawn_entities` takes before its disappear, for the seal battle end. Test
  `leaving_hooks_run_on_non_avatars_while_their_viewers_still_hold_them`.
- [11-22-2026] (19:22:53) The 7.2 clock menu's wait-until sends `ClientSetGameTimeReq` (792) with an
  absolute game minute, which nothing handled, so the clock never moved. `time.rs` now answers it
  with `ClientSetGameTimeRsp` (3517) through the same owner check and lock as `ChangeGameTimeReq`.
- [11-22-2026] (20:31:51) Void-out (the 7.2 client's endless fall in dungeon 10): the bounds deviation is
  switched to official. `SceneLayout::contains` now needs `y > die_y` (official `isPosValid`);
  an own avatar's move that fails it emits `AvatarOutOfBounds`, which 043's `all_avatar_die`
  answers with `PLAYER_DIE_ABYSS` (official `Avatar::checkPosition`); the drag back to the last
  valid position is gone. Tests: `contains` at and below `die_y`, the event for an own avatar
  out of the rectangle or into the void and none for a monster or another player's avatar.
  Still deviating: inclusive edges, and a monster falling out is dropped, not killed (official
  `Monster::checkPosition`). In-game check added on `movement.rs`, not run.
- [11-22-2026] (22:04:30) Void-out review fixes: no `AvatarOutOfBounds` while the player is
  transferring (`is_entering`), so a stale move from the void cannot kill a team a dungeon
  revive set alive before its transfer (test
  `an_own_avatar_falling_into_the_void_during_a_transfer_reports_nothing`, seen failing first);
  the owner check is `controls` alone, which already passes only one's own avatar. Plan text
  and test names synced with the removed drag-back.
- [11-23-2026] (17:41:45) On `feat/world-scene-death-zones-and-climate`: the climate meter is built
  as designed above (`climate.rs`, `climate_rates.rs`), off by default behind `[game.world]
  climate_meter` until 045's `ResistClimateMixin`; the rates are the 7.2 client's `ConfigClimate`
  values, copied in one place until the pack carries `BinOutput/Climate`.
- [11-23-2026] (18:04:50) Climate meter task ticked: tests seen failing on `todo!()` stubs of
  `update_by_area`, `server_buffs` and `climate_area_at` first; fmt, workspace clippy with
  `-D warnings` and workspace tests pass. Its in-game checks stay unticked.
- [11-23-2026] (22:26:48) 045 knock-on on `feat/world-ability-climate-and-lua-calls`, design
  against official 3.4 `PlayerBasicComp` and `WeatherArea`. `climate.rs`: `ResistQuery {
  climate_type, source, trend }`, `ClimateResistHook(Option<fn(&World, Entity, ResistQuery) ->
  f32>)` (045 installs `climate_resist_ratio`; unset reads 1). `update_by_area` takes the ratio:
  entering another type under a zero `Climate`/`Rise` ratio keeps the held type and meter, a rise
  is `ratio * speed`, a fade `ratio * fade_speed`, as official `updateClimateMeterByCurAreaClimate`.
  `ClimateMeter::change(type, delta, ratio)`, official `changeCurClimateMeter`: a zero ratio does
  nothing, another type starts empty, the meter clamps to `0..length`, an empty meter turns
  `Normal`. `change_climate_meter(world, player, type, delta)` (source `Other`, trend by the sign)
  and `reset_climate_meter` (type `Normal`, minus the meter), with `climate_meter` on; a change
  emits `ClimateChanged`, and a full trans meter resets and emits `ClimateMeterFull`, as official
  `ClimateMeterFullEvent`. `weather.rs`: `AbilityClimates` (runtime, official
  `ability_climate_type_` and `trans_duration_`), `set_ability_climate(world, scene, area,
  AbilityClimate)` on an open height area (else `WeatherAreaNotOpen`), its players told with the
  area's `trans_duration`; the ability climate wins over a GM forced one and the default, 0 shows
  the area's own (official `getCurClimateType`); closing the area drops it.
  `weather_area_by_position(world, scene, pos)`, official `findWeatherAreaByPosition` with no
  previous area. 022's `climate_meter` defaults on. Tests:
  `a_resist_ratio_scales_the_rise_and_the_fade`,
  `a_zero_rise_ratio_keeps_the_held_type_and_meter`,
  `an_ability_change_of_another_type_starts_it_empty`,
  `an_ability_change_under_a_zero_ratio_does_nothing`,
  `draining_the_meter_by_ability_falls_back_to_normal`,
  `reset_climate_meter_drains_the_meter_and_emits_a_change`,
  `an_ability_change_reads_the_resist_hook_as_another_source`,
  `an_ability_change_filling_a_trans_meter_asks_for_the_transfer`,
  `with_the_meter_off_an_ability_change_does_nothing`,
  `an_ability_climate_wins_over_the_default_and_keeps_its_transition`,
  `an_ability_climate_needs_an_open_area_and_closing_drops_it`,
  `the_area_by_position_is_the_open_height_area_there`.
- [11-24-2026] (01:04:13) `JsonClimateType::ColdHideAndSeek` (14) from the 7.0 client; it has no `ConfigClimate`
  template, so its meter neither rises nor buffs. Snezhnaya's frigid is not this meter (045
  "Snezhnaya cold"; `feat/world-ability-snezhnaya-cold`).
- [11-24-2026] (15:06:30) Co-op fix: a spawned entity's appear carried `authority_peer_id` 0. Spawn
  placed and pushed the appears first and only then set `Authority`, silently, so neither client
  learned the holder: the host's client moved monsters the guest held (dropped as not its own),
  the guest's client waited for them. Official `Creature::beforeEnterPlayerView` gives an unheld
  creature to the entering player's peer, unannounced, before the appear is built. Design:
  `authority::claim_authority(world, entity, viewers: &[Uid])` takes the rule's peer (`Viewer`:
  the nearest of `viewers`, else the host in its scene) when the entity holds none;
  `aoi::system::refresh_entities` calls it for each unheld entity about to enter a view, with
  its current viewers plus every player it is about to appear to, before any push. Nearest
  viewer at spawn stays (agent pick above). Unit test: two viewers, the appear to each carries
  the nearer one's peer and no `EntityAuthorityChangeNotify` follows. In-game: the co-op monster
  check on `authority.rs`.
- [11-24-2026] (22:45:00) Glide states on `fix/world-glide-and-detector`: the 7.2 client glides
  in `FLY_IDLE`, `FLY_SLOW` and `FLY_FAST` and never sends `FLY` (seen in-game). Official 3.4 tests
  only `MOTION_FLY` in `setIsInFly`, `procStaminaInTimer` and `checkMoveSpeed`, so the three 7.2
  states count as `FLY` through one classifier, `open_shen_ecs::motion::is_gliding`, used by
  player-watcher's `MotionTimes`, world-combat's `tick_kind` and world-scene's `speed_step`. Unit
  tests on the classifier and each caller, written failing first; in-game: a 10 s glide raises
  81020/81021 and drains stamina (player-watcher's `stats.rs`, world-combat's `stamina.rs`), not
  run.
- [11-24-2026] (23:55:00) L6-10 on `fix/world-combat-fall-and-aura`: fall damage never ran. The
  7.2 client's `LAND_SPEED` entry carries only `speed` and `params` (no `pos`, `scene_time` or
  `reliable_seq`, in every landing logged), so `movement::on_entity_move` dropped it as a
  position-less move, and a `Drop` skips the handlers after it, world-combat's fall and stamina
  among them. Official `Entity::setMotionInfo` runs `setMotionState` first, then for
  `MOTION_LAND_SPEED` (and `MOTION_FIGHT`) moves nothing and broadcasts nothing; `MOTION_NOTIFY`
  is not broadcast either. Design: a third verdict `InvokeVerdict::Withhold` (handled, later
  handlers still run, the entry is never forwarded); `route_entry` drops a withheld entry only
  after every handler ran. `on_entity_move` answers a `LAND_SPEED` entry from the controller
  with `Withhold` before reading a position, touching neither `Transform` nor `Motion` (official
  `setMotionState` keeps no `LAND_SPEED` state); `NOTIFY` and `FIGHT` keep their move and answer
  `Withhold` instead of `Drop`, so stamina sees them as official `Avatar::setMotionState` does.
  Unit tests (invoke and movement), written failing first; in-game: the fall checks on
  world-combat's `fall.rs`, unticked.
- [11-25-2026] (14:13:04) On `feat/player-avatar-glider-and-buffs`: 059's `SetClimateArea` names the
  exec's scene, and the game seam's executor calls `modify_climate_area` with a ratio of 0 in the
  player's own world. In-game check on WLD-88, unticked.
- [11-25-2026] (21:12:44) Forecast refresh on `feat/world-weather-forecast-refresh`, official 3.4
  `WeatherArea::refreshWeatherArea`, `randWeather`, `randNextWeather` and
  `PlayerWorldScene::refreshWeatherOnTime`, as the new "Forecast refresh" section says:
  `forecast.rs` rolls each open height area without `isUseDefault` from 017's
  `weather_templates` every `CONST_VALUE_WEATHER_INTERVAL` game hours, on scene init, an open,
  an entry and the hour (plus a `Query` catch-up of the main scene's unoccupied areas, agent
  pick), saved in `SceneWeatherAreasBin.forecasts`; an hour change notifies who stands in the
  area, and an hour or entry change in a World scene emits `WeatherChanged` for world-gadget's
  `on_weather_change` (049). Agent picks: `FORECAST_COUNT` 12 (AGS-GC;
  `079#weather-forecast-count`), and an area never rolled reads its default rather than
  official's `CLIMATE_NONE`. Not built: `SceneWeatherForcastReq`. Eleven `forecast.rs` tests and
  the extended round trip, seen failing on `todo!()` stubs first; three `weather.rs` tests now
  compare the open and closed sets alone. In-game checks under WLD-394 and WLD-288, not run.
- [11-25-2026] (21:59:11) Forecast query on `feat/world-scene-weather-forecast-req`, official 3.4
  `onSceneWeatherForcastReq` and `WeatherArea::setCurrentWeatherTypeByGm`, as the "Forecast
  refresh" section now says: `on_scene_weather_forcast` answers an open height area of the main
  scene after a `Query` refresh with its climate then its forecast and `next_climate_time`, and
  `RET_FAIL` otherwise; `force_forecast` overwrites the first forecast entries for 034's
  `weather` count. Agent pick: a guest gets the host's main scene. Seven `forecast.rs` tests,
  seen failing on `todo!()` stubs first. In-game checks under WLD-394 and WLD-80, not run.
- [11-26-2026] (00:57:05) Design for `feat/world-gadget-weapon-spawn-props` (049's WLD-270 and
  048's WLD-269): `AuthorityRule::Follow(Entity)`, held wherever the named entity is held
  (official `Monster::onAuthorityChangedToPeerID` moving its weapons): `starting_authority` and
  `wanted_authority` read the leader's `Authority`, `refresh_authority` settles followers after
  every other rule so one notify carries both, and `force_authority` on a leader moves its
  followers in the same notify. `team::renew_weapon_id` gives a field avatar a new weapon id
  (official `createAndSetWeaponGadget`'s `genNewEntityId`), freeing the old reservation.
- [11-26-2026] (04:30:00) R04-2 follow-up checked against official 3.4: a same-scene teleport
  sends no `PlayerEnterSceneInfoNotify`. `Player::enterSceneReady` keeps the current scene on a
  same-scene entry (`disappearInCurScene`, no leave), so `Scene::playerEnter` at
  `SceneInitFinishReq` sees the old scene equal to the new one and skips
  `notifySceneAndHostData` and `notifyPlayerEnterSceneInfo`; they go out only on a scene change,
  a relogin or `ENTER_GOTO_RECREATE` (which nothing here sends). `scene_init_burst` already does
  this for every enter type (self, jump, goto, other), so nothing changed; WLD-5's text says so
  and gains an unticked same-scene check, not run.
- [11-26-2026] (05:39:30) For 048's client gadgets on `feat/world-gadget-owner-rules`:
  `InfoHooks::avatar_hidden` and `hide_avatar`, used by a switch's old avatar and by the current
  avatar at a same-scene `EnterSceneReadyReq`, so 048 can send the owner-left notify official
  `entityDisappear` sends there. Tests `switching_runs_the_avatar_hidden_hooks_on_the_old_avatar`
  and `a_same_scene_transfer_runs_the_avatar_hidden_hooks_on_the_current_avatar`, seen failing
  first.
- [11-26-2026] (04:58:26) `fix/proto-v72-scene-entity-motion-field`, in-game failures L3-4 and
  L10-5: `build_entity_info` fills the 7.2 int motion `interpolate_move_info` (009 Progress) after
  the entity hooks, on avatar, monster and NPC appears and on gadgets whose content is a vehicle or
  a trifle item, as AstaPS does; other gadgets and an entity without a scene id go without. It
  carries the entity id, the transform's position and rotation times 1000 rounded, and the motion
  state; `scene_time` stays 0 as AstaPS leaves it. Three `info.rs` tests, seen failing on
  `todo!()` stubs first. In-game checks under WLD-291 and FEA-348, not run.
- [11-26-2026] (05:54:38) `fix/world-scene-int-motion-scale`: the 7.2 client was read for the
  int motion fill (009 Progress). Thousandths and Euler degrees match its reader, so the fill
  stays as built. Its avatar, monster and gadget appear paths place the entity from `motion_info`
  and never read 25, so `scene_time` 0 is harmless and the fill is a hint only; the NPC appear
  branch has no native body to check. No code change.
- [11-26-2026] (05:45:00) On `feat/world-scene-open-leftovers`: the 050 follow-up is done.
  World-dungeon's `enter` spawns its scene with `get_or_spawn_scene`, the kind read from the
  scene row. No behaviour changes: `check_enter` already refuses a row that is not
  `SCENE_DUNGEON`, so the existing enter tests cover it (WLD-44).
- [11-26-2026] (05:50:00) On `feat/world-scene-open-leftovers`: the
  `CONST_VALUE_MOVE_SPEED_CHECK_PARAM` reading is confirmed (WLD-53). The 3.4
  `ConstValueExcelConfigMgr::loadConfig` body is not in the decompiled code, but its readers are:
  `getMoveSpeedLimit` indexes `move_speed_limits_`, a `std::array<float, 5>`, by move type and
  falls back to entry 0 past it; `getMoveSpeedCheckIntervalTimeMs` is a separate value in ms.
  The row holds `1000, 40, 40, 40, 40, 40` in 7.2 and in AstaPS-Resource alike. Six slots for one
  window and five limits leave slot 0 as the window: the other order would give walking a limit
  of 1000 and every faster type 40. Pinned with
  `speed_limits_take_the_window_first_then_one_limit_per_move_type` (resources) and
  `each_move_type_reads_its_own_limit_and_the_skiff_types_read_the_first` (world-scene), both
  passing on the existing reader, which already matched. In-game check under WLD-53 in
  `docs/CATALOGUE.md`, not run.

- [11-26-2026] (06:26:30] on `fix/world-scene-m6-leftovers` (WLD-38): `sync_avatar_look` now sends
  `AvatarChangeTraceEffectNotify` (in the base schema since 009) for a changed `trace_effect_id`,
  beside the costume notify, each once; the design bullet now says off-field avatars are told
  too, as the code already did for costumes. Tests
  `a_trace_effect_change_sends_one_trace_effect_notify_and_no_costume_notify` and
  `a_costume_and_trace_effect_change_together_sends_each_notify_once`, seen failing first. WLD-38's
  co-op check stays unticked, not run.
- [11-26-2026] (06:53:09) On `fix/resources-post-34-enum-codes`, from static analysis of the 7.2 client: `ClimateType`
  reads `CLIMATE_VOLCANO_OUTSIDE` as 8, the client's code, so weather areas 6151, 6170 and 10548
  send it instead of `CLIMATE_NONE` (WLD-398). Test seen failing first; in-game check under
  WLD-398, not run.
- [11-26-2026] (09:33:49) On `fix/world-scene-force-drag-v72` (L16-3, WLD-53, WLD-357): the 7.2
  client moves nothing on `ForceDragAvatarNotify`; it sums the drags' `delta_time_ms` while more
  than 20 m off and then asks with `ForceDragBackTransferNotify` (009, 11-26 entry). With the
  timing fields mapped, `SpeedDrag` keeps `back_pos` (official `setDragBackPos`) and the new
  handler answers the request as official `onForceDragBackTransferNotify`: with enforcement on
  and a `back_pos`, an in-place transfer there with the current avatar's rotation;
  `TransferReason::ForceDragBack` now arrives with `VISION_MEET`. Tests
  `a_drag_back_request_moves_the_avatar_to_its_server_position_in_place` and
  `a_drag_back_request_needs_enforcement_and_an_earlier_drag`, seen failing first. WLD-53's and
  WLD-357's checks now walk 20 s past the 20 m; both stay unticked, not run.
- [11-26-2026] (09:32:38) `fix/world-scene-entity-appear-official-fields`: official 3.4
  `Entity::toClient` (and `Creature`, `Avatar`, `Monster`, `Npc`, `Gadget` above it) read in
  full against `build_entity_info` and its hooks. Missing on our appears and now filled in the
  shared builder for every kind: `ai_info` (`is_ai_open` true, born pos), `born_pos` (0 without
  `BornPos`), `client_extra_info` (zero skill anchor until 042's anchor hook overwrites it),
  `entity_client_data`, `renderer_changed_info` and official's single animator pair.
  `spawn_entities` inserts `BornPos` for monsters, NPCs and gadgets, not client gadgets; the
  monster hook only adds its route to that `ai_info`. All of these are mapped in 7.2 (the moved
  `SceneEntityInfo` family plus the shared `define.proto` messages). Not filled: `name` (official
  names per kind and per gadget type, a debug string), the AI skill CDs, threat map and tactic,
  and stored client data (nothing handles `SetEntityClientDataNotify` or the AI sync notifies
  yet), and cached animator and renderer state. Tests seen failing on `todo!()` first. In-game
  checks under WLD-401, not run.
- [11-26-2026] (10:30:00) On `fix/world-scene-vehicle-rider-sight` (L16-4, WLD-400): `carry_rider`
  (official `processVehicleExtraMove`'s avatar step) moves a seated rider's current avatar, its
  player location and so its sight centre with the vehicle; `on_entity_move`'s motion insert
  moved into `apply_move`, shared by both. Tests seen failing first; in-game check under
  WLD-400, not run.
- [11-26-2026] (21:57:17) L18-12 on `fix/world-scene-weather-force-forecast` (ACC-231): `weather
  snow 3` in area 2000 forced the climate with no forecast count because the account's weather
  was still locked (prop 10007 at 1, Act I's 360 not finished past 36005); official 3.4
  `refreshWeatherArea` rolls nothing while `getIsWeatherLocked`, and `setCurrentWeatherTypeByGm`
  only overwrites forecast entries that exist, so ours matches. Area 2000's 7.2 row has no
  `isUseDefault` and `Weather_Standard` has odds after its default, so it rolls once unlocked;
  `weather_area_2000_of_the_7_2_pack_rolls_a_forecast_from_its_template` pins that against the
  pack (passed on first run, as no code changed). No 7.2 client run has sent
  `SceneWeatherForcastReq`, so ACC-231's check now unlocks the weather first and reads the
  forecast through a clock skip; unticked, not run.
- [11-26-2026] (22:15:17) `fix/world-scene-weather-lock-from-prop` (WLD-394, ACC-231): the weather
  lock lived twice, as the owner's prop 10007 and as `OwnedWorld.weather_lock`, and
  `prop IS_WEATHER_LOCKED 0` changed only the prop, so the forecast refresh stayed held. Official
  3.4 reads only the prop (`refreshWeatherArea`'s `getIsWeatherLocked`; GM `PLAYER WEATHERLOCK` and
  the quest exec both go through `setIsWeatherLocked`). This crate cannot read 054's props, so
  the world flag is now strictly derived: the seam's `weather_lock.rs` runs `lock_weather` from
  the owner's prop on every `PropChanged` of it and on the owner's spawn (a save from before this
  fix can hold a lock its prop dropped); a guest's prop is ignored. The quest exec's `LockWeather`
  intent still sets the same value and is now redundant. Tests
  `writing_the_lock_prop_locks_and_unlocks_the_world_weather_at_once` and
  `the_owners_spawn_drops_a_saved_world_lock_its_prop_no_longer_holds`, seen failing on
  `todo!()` stubs first. WLD-394's checks now name the exact unlock (step 36005, or the prop) and
  check the lock itself instead of a map forecast panel, as no 7.2 run has sent
  `SceneWeatherForcastReq`; ACC-231's unlock is the prop. Unticked, not run.
- [11-26-2026] (22:40:56) `feat/world-scene-client-game-time-lock` (WLD-402, PRO-42): the client's
  game time lock, as official 3.4 `onClientLockGameTimeNotify` and `setIsGameTimeLockedByClient`.
  054 handles `ClientLockGameTimeNotify` (4743) into a runtime per-player lock, cleared at login,
  and sends `IS_GAME_TIME_LOCKED` (10008) as quest lock or client lock, only when that combined
  value changes; the quest exec goes through the same setter. Through 032 the owner's lock stops
  the world game clock (resume sends `PlayerGameTimeNotify`), a guest's does not, and each
  player's lock holds its climate meter (the skip listed as not built). On the coordinator's
  request the world's quest lock now mirrors the owner's prop like the weather lock does
  (`game_time_lock.rs`), so a prop write unlocks the clock. Tests seen failing on `todo!()` stubs
  first. WLD-402's check is unticked, not run.
- [11-27-2026] (07:27:53) Three official 3.4 authority rules (Authority): force-to-host configs go
  to the scene owner on coming into view (`AuthorityPrefs::to_scene_owner`, also preferred at
  spawn), a holder leaving view passes to the lowest-RTT viewer or the closest when the config
  asks (`AuthorityPrefs::closest`), and `AuthorityLocked` freezes a seated vehicle's holder (048).
  Tests seen failing on stubs first. WLD-403 to WLD-405 added with unticked checks; WLD-69's check
  unticked since the re-pick changed. The stale-ping and disconnected filters are not built.
- [11-27-2026] (08:00:28) Review fixes on the authority rules: the owner taking a force-to-host
  entity in view is told only to players already viewing it; a re-pick skips disconnected viewers
  and ranks a ping older than 2 s last (the seam now carries `LastPing` and `Disconnected`);
  `unlock_authority` drops the forced hold with the lock. Tests seen failing first. WLD-403 and
  WLD-404 reworded, WLD-405 gained a check; all unticked, not run. `RefreshEntityAuthNotify`
  (official `onRefreshEntityAuthNotify`) not built: the 7.2 client's command id is not mapped.
- [11-27-2026] (13:00:25) 009 mapped `RefreshEntityAuthNotify` to 21859 (`entity_id_list` 8) from
  the 7.2 client; its handler is still not built.
- [11-27-2026] (12:40:52) `feat/world-scene-authority-timer-and-viewers`, the authority follow-ups
  the 08:00:28 entry left: the stale-ping re-pick timer (official `Scene::onTimer` and
  `refreshAuthorityByPeerId`, 1 s, 2 s ping age, 3 s per player and scene, co-op only) and
  `EntityAuthorityChangeNotify` sent only to the entity's viewers, one per viewer, as official
  `notifyAuthorityChanged` (it went to every player in the scene). Tests seen failing first.
  WLD-404 gained a check for the timer; WLD-69's check and WLD-405's second check are unticked,
  since who hears the change moved. All unticked, not run. `RefreshEntityAuthNotify` stays
  unbuilt: its 7.2 command id has no evidence in the inputs 009 allows (009's entry of this date).
- [11-27-2026] (13:12:15) `feat/world-scene-authority-timer-and-viewers`, review fixes. The
  co-op server log showed the 7.2 client sending `PingReq` only about every 5 s (gaps of 5 and
  6 s), so with official's 2 s nearly every co-op player read as stale and the timer moved their
  entities every 3 s. Official's `last_recv_ping_time_` is refreshed by `PingReq`, login and every
  reliable client packet (`defaultProcessPacketFunc`); its own ping timeout is 120 s, and the
  server holds no client ping interval. Deviation: the allowed `LastPing` age is 7 whole seconds
  (the 7.2 ping interval plus official's 2 s), since `LastPing` counts pings only. A stale
  holder's sight group now moves together (official `EntitySightGroup::refreshAuthority`), a
  player's re-pick stamp is dropped on leaving the scene, and the stale comments on
  `AuthorityRule::Viewer`, `ForcedAuthority` and the no-candidate case are reworded. Tests seen
  failing first for the threshold, the sight group and the stamp; the lock, sole viewer, follower
  and follower routing tests were added over the existing code. WLD-404's timer check reworded
  for the new delay, with an idle co-op check and a sight group check added; all unticked, not run.
- [11-27-2026] (13:31:33) `fix/game-ping-stamp-on-every-packet`: the game's dispatch now stamps
  `LastPing` on every client packet in a world, as official `defaultProcessPacketFunc` refreshes
  `last_recv_ping_time_` (030 and 031 entries of this date), so the allowed `LastPing` age is back
  to official's 2 whole seconds and the 7 s deviation is gone. The steady-client test now models
  movement every 100 ms and goes stale after 3 s of silence. WLD-404's stale-host check reworded
  for the new delay; unticked, not run.
- [11-27-2026] (13:30:20) `feat/quest-coop-dialog-save-and-auth-refresh`, WLD-406:
  `on_refresh_entity_auth` handles `RefreshEntityAuthNotify` as designed under Authority (official
  `onRefreshEntityAuthNotify` and `refreshAuthority` with no player given). Four tests, seen failing
  on a `todo!()` stub first. Agent picks: a re-pick finding no one keeps the holder, as official's
  peer 0 would be claimed back; a move drops a forced hold. One in-game check added on WLD-406, not
  run.
- [11-27-2026] (14:30:22) `feat/quest-coop-dialog-save-and-auth-refresh`, WLD-406 review fixes:
  a client refresh of an entity with no connected viewer keeps its holder and sends nothing,
  instead of falling back to a host who cannot see it either (the stale timer's fallback is
  unchanged). The sight group map and the player read are built only once a listed id qualifies.
  Five tests added: the unseen entity (seen failing first), followers, forced holds, ping ranking
  and a sender outside a scene (over existing behaviour). Not run in-game.
- [11-27-2026] (18:54:45) `fix/world-authority-relog-notify-all-viewers`, V8-1 on WLD-404: no
  server change. Both moves in the failed run followed a console teleport of the other player,
  which misses that player's whole view (`reset_view`): at the host's relog the guest was being
  teleported, so the host was the camp's only viewer and took it, and 45 s later the host was
  teleported away, so the guest took it. Each `EntityAuthorityChangeNotify` reached every viewer
  at the time, as official `notifyAuthorityChanged` sends to `validateAndGetViewingPlayers`; the
  player out of view got the new holder in its re-appear's `authority_peer_id`, and the guest
  sent no holder-only invoke for the camp afterwards. Official `onExitPlayerView` re-picks the
  same way (peer 0 when nobody is left, claimed by the first player to come into view); our
  relog path re-picks nothing of its own. One test over the existing behaviour pins the
  sequence, seen failing when the notify went to every scene player. Rerun WLD-404's stale-host
  check with no teleport of either player from the stop until the check ends. Not run in-game.
  L22-4, same branch: no server change either. In the 23:44:54 run summoner 268437627 had been
  on peer 2 since its re-pick at 23:44:23, and Cicins 268437643-645 since 23:44:28-30, each told
  to every viewer then, so the host's stall had nothing of theirs to re-pick. A session closing
  only marks the player `Disconnected`, which takes it out of the re-pick's candidates and moves
  nothing by itself; official has no disconnect re-pick either, only `Scene::onTimer`'s stale
  one, which goes through the same viewer notify.
- [11-27-2026] (19:14:26) `fix/world-scene-authority-official-claim`, two official 3.4 authority
  rules. (a) A holder no longer keeps an entity nobody sees: when it stops seeing a `Viewer`
  entity and no other player does, the tick removes `Authority` (peer 0, told to no viewer), and
  the first player it comes into view of takes it with its followers in `apply_diff`'s
  `claim_on_entering`, before that appear, unannounced (official `onExitPlayerView`,
  `refreshAuthority` and `beforeEnterPlayerView`). Before, the old holder showed in the next
  viewer's appear and a notify moved it a tick later. (b) A `Viewer` sight group member starts on
  its root's holder (official `addEntityInSightGroup`, `summonHandler`), so a Cicin Mage's Cicins
  appear on the mage's holder instead of the nearest viewer and need no notify. Agent pick: a
  `Visibility::Hidden` entity (a dropped monster weapon) keeps the old rule, since it never
  enters a view. `authority_moves_only_when_the_holder_stops_seeing_the_entity` now puts the host
  in view (its host fallback with no viewer is peer 0 now), and the unseen client refresh test
  expects no holder. Tests seen failing first; WLD-70 gained two in-game checks, unticked, not run.
- [11-27-2026] (20:31:48) `fix/world-scene-authority-official-claim`, review fixes. A view entry
  claim reads the players and the `Follow` index once per batch instead of once per entity
  (`claim_authority` takes the whole batch; a teleport into a full area used to scan every ruled
  entity per entity). Both claim paths pick by one rule: the entity's viewers plus the players it
  is entering. An unseen `Viewer` entity starts held by nobody at spawn, and the co-op stale
  timer leaves one (or a sight group with an unseen root) to nobody, peer 0, instead of the
  host. The tick re-picks a sight group member with its root (official
  `EntitySightGroup::refreshAuthority`), also covering a member found unheld while seen. The
  unseen client refresh test is renamed for its unheld result, and a test pins a holder leaving
  the scene with no other viewer (over the existing behaviour). The merged relog test, now
  `a_holder_out_of_view_leaves_the_entity_to_whoever_returns_first_unannounced`, expects peer 0
  while both views are reset and the returning host's unannounced claim. New tests seen failing
  first; one in-game check added on WLD-404, blocked on a third client, not run.
- [11-27-2026] (20:41:44) `fix/world-gadget-owner-authority-at-spawn`: a `Viewer` spawn carrying
  `AuthoritySeed(peer)` starts on that peer in both claim paths, so its first appear names the
  seed and no notify follows (official `summonHandler`, `createGadgetHandler` and
  `createMovingPlatformHandler` call `setAuthorityPeerId` before `enterScene`). The spawn takes
  the seed off and holds the entity as forced until the seed's player first sees it. 048's
  summons and ability-made gadgets seed instead of calling `force_authority` after the spawn,
  which used to show the nearest viewer's peer and move it with a notify a tick later. `hand_over`
  and `release` read the `Follow` index once per batch, as the claim path does. Tests seen failing
  first; WLD-70 gained two in-game checks, unticked, not run.
- [11-28-2026] (09:05:00) Coverage sweep of the open items against main
  (`docs/plan-sweep-049-047-039-027-024-059`). No code changed.
  - STALE, the 16 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under WLD-36, WLD-38, WLD-47, WLD-52, WLD-53, WLD-69, WLD-74, WLD-75, WLD-91, WLD-96,
    WLD-98, WLD-100 and WLD-357, where their state lives (several are ticked there; none was run
    here). The list now names the catalogue features per file; the two level tag items were one
    check, WLD-98's `leveltag` run.
  - DONE in part, kept open: the climate config's client recovery. The 7.2.0-wave46 and wave52
    packs carry the client's `ConfigClimate` as `Server/ConfigClimate.json` (extracted), with
    the values `climate_rates()` copies (the copy leaves out `HeroCourse` and `SeaMist`, whose
    speed 0 holds the meter as an absent type does).
  - GAP, not built: 017 reading that file into `SceneTables` and the meter reading it in place of
    `climate_rates()`. Small (a reader beside `climate_area.rs`, `rates()` taking the world, the
    harness config), but it changes the code behind WLD-83's, WLD-85's, WLD-362's and WLD-363's
    ticked in-game checks for the same numbers, which would untick all four; best built when a
    client run can tick them again in the same change.
- [11-28-2026] (11:03:28) On `feat/world-scene-climate-from-pack`: the climate config's client
  recovery is built. 017's `climate_config.rs` reads `Server/ConfigClimate.json` into
  `SceneTables::climate` (`ClimateConfig`, the former `ClimateRates`; absent loads empty), and
  `rates(world)` reads it, so `climate_rates()` is gone. The pack adds `HeroCourse` and `SeaMist`
  at speed 0, which hold the meter as an absent type did. An empty meter is never full, so a pack
  without the file cannot move a player out of a trans area every tick. Tests seen failing first;
  WLD-83's, WLD-85's, WLD-362's and WLD-363's in-game checks are unticked for a rerun (checklist
  WLD 2.15), not run.
- [11-28-2026] (12:33:52) Review fixes on `feat/world-scene-climate-from-pack`: a meter
  restored above 0 on a pack without the config no longer counts as full, since
  `take_trans_full` needs a non-zero `length` and `update_climate` checks for full only on a
  tick that changed the meter, as official `updateClimateMeter`. A template without
  `climateType` reads as `Normal`. The absent file loading empty, the missing buff id check and
  the unapplied `$type` filter stay, noted under "Climate meter". QST-175's Sheer Cold check,
  which rides on the same rates, is unticked and joins the rerun, now checklist WLD 2.15. Tests
  seen failing first; in-game checks not run.
- [11-29-2026] (09:30:00) `feat/world-scene-combat-raw-payloads`: the 7.2 movement payloads were
  `Raw` (no v72 numbering) and dropped for want of an entity id; 009 now types them from the 7.2
  client's writers, so arguments 8, 9, 11, 12, 13 and 18 forward from the authority and 10 and 14
  reach `on_force_set_pos` and `on_sync_transform` again. `official_forward` adds the 7.2-only
  arguments the client reads from a peer (19 to 21, 24 to 27), checked by their entity id like the
  rest; 22 stays dropped. Official 3.4 updates no monster motion on steer or blink, so neither does
  this. No raw forwarding was added. Tests on logged 7.2 bodies:
  `logged_monster_motion_reaches_the_peer_only_from_the_monsters_authority` and the table test
  seen failing first; `a_logged_forced_position_moves_the_monster_to_its_target`, written after
  the v72 typing, passed on its first run. WLD-72's two co-op in-game checks not run.
- [11-29-2026] (14:10:00) Review fixes on `feat/world-scene-combat-raw-payloads`: a sync transform
  whose rotation fails `valid_rot` now forwards and keeps the entity's transform, as official
  `isValidRot` does (the 7.2 path had made it reachable); test
  `a_sync_transform_with_an_invalid_rotation_is_forwarded_but_moves_nothing` seen failing first.
  Step 2 above now names official's attack target and animator caches, the forced position's
  stricter check, and the arguments that forward without a server position update. An unknown
  entity id now stands for the sender's current avatar (its viewers, not the whole scene), as
  official swaps a missing creature; `an_unknown_entity_id_is_about_the_senders_avatar` seen
  failing first.
- [11-29-2026] (21:30:00) L31-3 (WLD-83, the cold meter held after a team wipe and revive until a
  relog): the meter and its timer were fine; a warmth modifier the 7.2 client dropped at its
  revival re-init stayed on the server with its -999 resist, so `update_by_area` saw a zero rise
  ratio. Fixed in 044's client init (11-29 L31-3 entry); nothing changed here.
- [11-30-2026] (02:29:35) Review fixes for the tower retry's retired scenes on
  `fix/tower-retry-restart-floor` (050 has the tower half): `retire_scene` refuses a `WithWorld`
  kind (big world, home), which `despawn_if_unused` never drops, with a warning; it keeps a
  transient dungeon's tag ops on the retired entity, and `reinstate_scene` puts them back with
  the index entry. The scene section names the retry exception to one entity per id and lists
  the three functions. Tests: `a_reinstated_scene_takes_its_id_and_its_tags_back` (was
  `a_reinstated_scene_takes_its_id_back`) and `a_scene_that_lives_with_the_world_is_never_retired`,
  both seen failing first.
- [11-30-2026] (03:40:00) WLD-76 built on the assumed answer of the 11-26 open question: with
  `area_polygon_check` on, a position within `POLYGON_MARGIN_M` (10 m) of the level 1 polygon
  passes (resources' `AreaPolygon::distance_xz`, the plane distance to the nearest edge), so a
  sprint or glide whose synced position trails the client's crossing is not refused. The in-game
  check keeps a human decision blocker: keep or drop the margin once it has run. Tests
  `distance_xz_is_the_nearest_edge_on_the_plane_inside_or_out` and
  `an_avatar_lagging_a_few_metres_outside_the_polygon_is_let_in`, seen failing first
  (`feat/world-gather-drops-misc`).
- [12-01-2026] (21:01:09) On `feat/world-scene-spring-safe-point`, the 3.4 world-scene columns main
  dropped, as designed under "Statues, the safe point and the main scene": `WorldExcelConfigData`
  sets a big world's main scene (WLD-414), `safePoint` and the open area files drive the
  off-by-default unexpected position jump (WLD-415), and `towerPointId`, the scene points' spring
  fields and the spring consts build the statue pool, `SpringUseReq` and the region revive and
  auto heal (CMB-170 to CMB-172, game seam `spring.rs`). No statue heal existed under another
  trigger. Agent picks: the spring const slots (079#spring-const-slots), and the region and
  timer checks run on the requesting player's own unlocks as official `isPointUnlocked` reads
  them. `terrainType` is loaded with official `getTerrainType`; the bored play reading it is not
  built. Not done here: the scene 3 constants of feature-activity, player-core scene progress,
  player-quest, player-watcher and world-dungeon (their own crates); the 7.2 `SpringUseReq` id
  (client recovery, 009). Tests seen failing first, then passing.
- [12-01-2026] (22:31:36) Review fixes on `feat/world-scene-spring-safe-point`: the spring pool
  reads and writes the owner's `OwnedWorld` (it read the world root, so it never moved) and
  marks it changed only when the pool or its clock moves; a new player's `IS_SPRING_AUTO_USE`
  starts at 1 (player-core born, as official); each heal's notify carries `STATUE_RECOVER` and
  the point (world-combat `PropChangeParam`); a statue unlock sends `CUR_SPRING_VOLUME`, then
  `MAX_SPRING_VOLUME`; the max is cached per scene; leaving a scene forgets the statue region;
  a co-op player downed by a statue is reborn unless its current avatar stands (MP-24). The
  7.2 pack's scene 3 open area predates its map, so `check_unexpected_pos` stays off
  (079#scene-open-areas). Tests seen failing first, then passing.
- [12-02-2026] (18:23:52) `despawn_entities` skips an entity a leaving hook already took out in a
  nested despawn: its remaining hooks, its disappear and its despawn are left to the nested call
  (051's seal end runs Lua there). Test seen failing first.
- [12-02-2026] `feat/world-scene-boss-move`, the monster half of official `checkPosition`
  (movement step 4, CMB-176): a monster's move, `EntityForceSyncReq` or `FORCE_SET_POS_INFO` that
  fails `check_move` is still not applied, and now emits `MonsterOutOfBounds`; world-combat kills
  a living non-boss under `SubAbyss` and only logs a boss, as official `Monster::checkPosition`.
  `SYNC_TRANSFORM` stays without it (official sets that position without `entityMoveTo`). Tests
  seen failing first. In-game check under CMB-176, not run.
- [12-03-2026] `feat/world-scene-boss-move`, review fixes to movement step 4: a monster's fight or
  none move out of the bounds emits nothing (official `setMotionInfo`), a force sync to a
  non-finite position reports like one out of the bounds for an avatar and a monster (official
  `isPosValid`), and official `onEntityForceSyncReq` was checked for a control rule: it has none,
  so the default stays open and `strict_force_sync` keeps the stricter one. Tests seen failing
  first, plus guards for in-bounds moves and gadgets. In-game check under CMB-176, not run.
- [12-03-2026] `fix/world-scene-avatar-bounds-motion`, the avatar half of movement step 4 matches
  the monster one: an own avatar's fight or none move out of the bounds emits no
  `AvatarOutOfBounds`, as official `Entity::setMotionInfo` reaches no `Avatar::checkPosition`
  for it. Review fix: a fight, none or landing move, in the bounds or out, is withheld without
  storing a position, a speed check or a forward (step 1), for a rider's carried move too; a
  fight keeps its state and the current avatar's last valid timer clears. Tests seen failing
  first. CMB-40's in-game check unticked, a second one added; neither run. Round 2: a dead
  current avatar's moves drop (step 3) and an avatar landing at x and z below `f32::EPSILON`
  keeps its current x and z (step 4), both as official; tests seen failing first. A co-op
  dash attack check added under WLD-47, not run.
- [12-03-2026] (03:38:25) The area play type (official `PlayerSceneComp`'s `onChangeClimateArea`,
  `onChangeClimateType` and `notifyAreaPlayData`), as designed under "Climate meter": a meter type
  change emits `ClimateTypeChanged` (a full trans meter's reset adds a move to `Normal`),
  `ClimateAreaChanged` carries the area type, `AreaPlay` is saved in the presence part and sent as
  `AreaPlayInfoNotify` on each change and in the login burst. Not built: official
  `onRegionalPlayStatusChange` (Tasks). The area polygon loader the 11-18 entry names as missing
  is 017's `WorldAreaShapes` since then; the Data section now says where its files come from and
  what an absent folder does. Tests seen failing first, then passing.
- [12-03-2026] (06:01:24) Review fixes to the area play type: `ClimateTypeChanged` now precedes
  `ClimateMeterFull`, so the area play notifies go out before a trans move as official; with
  `climate_meter` off a spawn drops a saved `Climate`. Tests seen failing first, then passing.
- [12-03-2026] `feat/feature-exploration-regional-play-timers` (WLD-423): official
  `onRegionalPlayStatusChange` and the `detail_play_type` of `notifyAreaPlayData`, as designed
  under "Climate meter": 069's plays report their status through `RegionalPlayHooks`, 032 routes
  it to `on_regional_play_status`, and `LastRegionalPlayType` reads 069's `last_play_type`. The
  world-scene tests were written against `todo!()` stubs, but the run that showed 069's new tests
  failing stopped before reaching them, so they were not seen failing. In-game check under
  WLD-423, not run.
- [12-03-2026] (08:32:09) Review fix to WLD-423: official logout leaves the scene before the
  save (`PlayerSceneComp::onLogout` runs `leaveCurScene`, whose `onLeaveScene` disables every
  play), so the last play's `onRegionalPlayStatusChange` clears the panel there too. The code
  stays; the in-game check's relog now expects `area_play_type` 0 in the login burst and the
  pair again after `SceneInitFinished`.
- [12-03-2026] (07:08:31) `fix/world-gadget-zero-landing-ride`: step 5's speed check now reads
  step 4's kept x and z (`check_and_drag` takes the position), as official `checkMoveSpeed` gets
  the landing's rewritten vector; before, a landing at zero far from the origin was dragged back
  with enforcement on. `carry_rider` applies the same rule to a rider's avatar (official
  `processVehicleExtraMove` runs the avatar's `setMotionInfo`), and `landing_pos` is public for
  048's ride check. Tests seen failing first. In-game check added under WLD-400, not run.
- [12-03-2026] (12:16:53) `fix/world-heal-tag-vehicle-landing` (WLD-400): `landing_pos` keeps the
  avatar's x and z on 7.2's `MOTION_VEHICLE_FALL_ON_GROUND` (84, `movement::VEHICLE_FALL_ON_GROUND`,
  past the shared enum's 3.4 values) as on `MOTION_FALL_ON_GROUND` (20), so `carry_rider` and
  048's ride check treat both as a landing. Whether a vehicle landing's x and z are 0 stays on a
  runtime read. Test `a_7_2_vehicle_landing_at_zero_keeps_its_riders_x_and_z`, seen failing
  first. In-game check under WLD-400, not run.
- [12-29-2026] (05:40:00) `scene_init_burst` sends `SceneDataNotify` on a same-scene entry too (WLD-96). A restarted
  dungeon reloads its groups between `PlayerEnterSceneNotify` and `EnterSceneReadyReq`: that notify held the old tags,
  the change after it reached a client still loading, and the world rows, which hold the tags, are left out of a
  same-scene entry. Test seen failing first. Not run in the game.
- [12-29-2026] (07:05:00) That was not enough (WLD-96): the client loads the scene by the tags in
  `PlayerEnterSceneNotify` and later ones don't change its look. A restart in place builds that notify before the
  groups load again and their `GROUP_LOAD` sets the first phase's tag, though both happen in one pass, before anything
  is sent. A tag change now also rewrites the entry notifies into that scene still in the outbox
  (`Outbox::packets_mut`), so the order of the restart stays and tags set by quest steps are left alone. Tests
  `an_entry_notify_not_sent_yet_takes_the_tags_its_scene_got_since`, seen failing first, and
  `an_entry_notify_into_another_scene_keeps_that_scenes_tags`. Not run in the game.
