# Human - World Scene AOI

"World / player / features"

"ECS everywhere. Write your own Open Shen-specific ECS or use Bevy. If you choose to use Bevy,
ensure you are pulling the latest documentation from crates.io or the internet. Do not trust your
own memory."

"One task per world"

"Packets + timers + slow tick"

"Drain to fixpoint after each handler"

"Pure logic, outbox + events"

"Own resource pack repo"

"Use 7.1-era Lua for 7.2"

"Publish built packs"

"Seed server overlay from fan-made data"

- Appear notify split: "Whatever the official server does"

---

# Agent - World Scene AOI

## Scope

The area-of-interest half of `crates/open-shen-world-scene` (`src/aoi/`): vision levels and the
vision table, the per-scene sight index (a grid per vision level for big world, dungeon and home
world scenes; rooms for room scenes), visibility rules (range, always visible, owner only,
hidden, sight groups), the per-player view set, eye points and group vision types, the pure diff
that turns two views
into appear and disappear lists, the appear and disappear notifies with the background avatars and
last motions the official appear path adds, the 10 Hz `update_sight` system and its cost
model, viewer queries other code needs (forwarding, authority), and the load anchor the group
crate uses to load and unload blocks and groups.

Left to other plans: spawn and despawn, ids, authority choice, scene kinds (039); when a view
activates and resets during scene entry, and the own-avatar appear on entry (041); which blocks
and groups load for an anchor, the group spatial index, tagging group members with their group's
vision type and the regions that add vision types (046); the script calls that set and clear an
eye point and a player's vision types (053); client gadgets that join their owner's sight group
(048).

## Depends on

- 039_WORLD_SCENE_CORE: `SceneRoot`, `SceneKind::sight`, `SceneLayouts`, `InScene`,
  `EntityIndex`, `Transform`, `PlayerOwned`, `VisionContext`, `spawn_entities`,
  `despawn_entities`, `refresh_authority`, `players_in_scene`.
- 041_WORLD_SCENE_ENTER: `ScenePresence`, `CurrentAvatar`, `activate_view`, `reset_view` callers.
- 020_ECS_CORE: prelude, `Outbox`, `Recipient`, `GameData`, `Phase`, `PlayerUid`.
- 003_TYPES: `Uid`, `EntityId`, `Vec2`, `Vec3`, `SceneId`, `QuestId`, `ConfigId`, `GroupId`.
- 032_GAME_SEAM: a fact writer fills `ActiveParentQuests` (below) from player-quest's
  `QuestStateChanged` and rebuilds it on `PlayerPhase::Spawned` (mechanism 6).
- 007 and 008: `SceneEntityAppearNotify`, `SceneEntityDisappearNotify`, `EntityMoveRoomNotify`,
  `PlayerEyePointStateNotify` (with its `region_size` oneof), `VisionType`, `SceneEntityInfo`.
- 018_RESOURCE_PACK and 017_RESOURCES_TABLES (assumed name): a `Server/VisionLevel.json` overlay
  read into `ResourcePack::scene().vision: VisionRows`, seeded from fan-made data.
- 046_WORLD_GROUP (assumed): reads `LoadAnchor` with `Changed<LoadAnchor>` in a tick system
  ordered after `update_sight`, and `VisionTable` ranges for its group load ranges; registers a
  `ViewHooks` entry (below) to track which players view each group; inserts `GroupVisionType` on
  members of a group with a vision type before they are placed, and calls the region vision type
  functions for regions with a `vision_type_list`.
- 053_SCRIPT_LIB: the eye point and group vision type bindings, which call the functions below
  with `EyePointSpec` built from 046's regions: the small region spawned in the frame's group, the
  big region by config id in the same group.
- 046_WORLD_GROUP: clears an eye point whose current avatar leaves its big region (below).
- 041_WORLD_SCENE_ENTER: `OnField` for a player's background avatars.
- 030_GAME_RUNTIME: the `/metrics` endpoint `AoiStats` is exported on.

## Design

### Module layout

```
src/aoi/mod.rs       register, re-exports
src/aoi/vision.rs    VisionLevel, VisionSpec, VisionTable, Visibility, ActiveParentQuests
src/aoi/cell.rs      Cell, CellRect, cell_of
src/aoi/sight.rs     SightMode, SceneSight, Eye, Slot, Placement, place, remove, relocate
src/aoi/view.rs      PlayerView, ViewDiff, diff_views, Viewer, can_see
src/aoi/batch.rs     push_appear, push_disappear, appear_extras
src/aoi/eye.rs       PlayerEyePoint, EyePointSpec, set_eye_point, clear_eye_point
src/aoi/group_vision.rs  GroupVisionType, GroupVisionTypes, set/add/del/reset, region sets
src/aoi/system.rs    update_sight, recompute_view, viewers_of, set_visibility, AoiStats
src/aoi/anchor.rs    LoadAnchor
```

### Vision levels (`vision.rs`)

The official server keeps one grid per `VisionLevelType` with a grid width and a sight range per
level, from its server-side design config (hk4e-sources `HK4EDesignConfig::findGridWidth`,
`findVisionRange`, a six-entry array). The client never ships those numbers.

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum VisionLevel { Normal = 0, LittleRemote = 1, Remote = 2, Super = 3, Nearby = 4,
                       SuperNearby = 5, HalfRemote = 6 }

impl VisionLevel {
    pub const ALL: [Self; 7];
    /// Script and config names, `VISION_LEVEL_NORMAL` and so on.
    pub fn from_name(name: &str) -> Option<Self>;
    pub const fn from_code(code: u32) -> Option<Self>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VisionSpec { pub grid_width_m: u32, pub range_m: u32 }

impl VisionSpec {
    /// Cells on each side of the eye cell; never below 1 (official isInSightRange).
    pub const fn radius_cells(self) -> i32;
}

#[derive(Resource, Clone, Copy, Debug)]
pub struct VisionTable([VisionSpec; 6]);

impl VisionTable {
    /// Rejects a missing level or a zero width; the official server refuses to start then too.
    pub fn from_rows(rows: &VisionRows) -> Result<Self, AoiError>;
    pub fn get(&self, level: VisionLevel) -> VisionSpec;
}
```

Seed values for the overlay (fan-made, as Grasscutter and AstaPS ship them in
`ConfigContainer.visionOptions`; range then width):

| Level | Range | Width | Radius cells |
|---|---|---|---|
| Normal | 80 | 20 | 4 |
| LittleRemote | 160 | 40 | 4 |
| Remote | 1000 | 250 | 4 |
| Super | 4000 | 1000 | 4 |
| Nearby | 40 | 20 | 2 |
| SuperNearby | 20 | 20 | 1 |

`LittleRemote` is an agent pick (the fan-made row says range 16, one cell, too short for quest
390's light seals; 079 vision entry), and the live pack's `Server/VisionLevel.json` carries the
same pick; the official value is unrecovered. The pack's other rows are recovered, not official,
`Super` included (range 4400, width 400), plus `HalfRemote` (range 400, width 100).

The game builds `VisionTable::from_rows` from the overlay and inserts it through the world preset.
A pack without `Server/VisionLevel.json` starts with the seed values above compiled into the
game, whole, and a seed `warn!` (the pack's optional-table warning comes first) (human). A present
file that is empty (`[]`) or whose rows are bad (an unknown level name, a missing level, a zero
width) refuses the start with `GameError::Vision` (human answer 2026-11-26). A malformed file (bad
JSON, a duplicate level, an unknown field) fails the pack load in `open-shen-resources`, so the
game does not start either (human answer 040#vision-malformed: only a missing file falls back to
the seed). A world
without a table (tests only) logs a warning at creation and never shows a ranged entity, while
`Always` entities still work.

```rust
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visibility {
    /// Seen by players whose eye is within the level's range.
    Range(VisionLevel),
    /// Seen by every entered player of the scene: players' current avatars.
    Always,
    /// As `Range`, but only by one player (official only_vision_uid).
    OwnerOnly { uid: Uid, level: VisionLevel },
    /// In the scene, never in a view: team entities, the mp level entity, regions.
    Hidden,
    /// As `Range`, but only by players whose `ActiveParentQuests` holds `quest` (049's NPCs).
    Quest { quest: QuestId, level: VisionLevel },
    /// In its owner's sight group: seen exactly while the owner is (official `EntitySightGroup`).
    WithOwner(Entity),
}

/// Cached fact on the player entity, written only by the seam's fact writer.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct ActiveParentQuests(pub BTreeSet<QuestId>);
```

`Range(Normal)` is the default a kind crate gets unless its data names a level (group scripts'
`vision_level`, 019). `Always` for players' current avatars (agent): co-op partners stay visible
across the scene, at the cost of at most four always-placed entities. `WithOwner` is unplaced; an
entity holding it appears and disappears in the same notify as its owner, after it.

### Cells (`cell.rs`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Cell { pub x: i32, pub z: i32 }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellRect { pub min: Cell, pub max: Cell }    // inclusive

/// floor((pos - origin) / width) on x and z; y is ignored, as the official posToCoordinate.
pub fn cell_of(pos: Vec3, origin: Vec2, width: u32) -> Cell;

impl CellRect {
    pub fn around(center: Cell, radius: i32) -> Self;
    pub fn contains(&self, cell: Cell) -> bool;
    pub fn cells(&self) -> impl Iterator<Item = Cell>;    // row-major, x inner
}
```

No `rect_diff`: an eye that changes cell recomputes the whole view (below), so nothing would call
it.

The sight square is Chebyshev (official `isInSightRange` compares both axis differences with the
radius), not a circle. Origin is the scene layout's `begin`; a scene without a layout uses 0,0, and
negative cells are fine because cells are hash keys.

### Sight index (`sight.rs`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SightMode { Grid, Room }

/// On every scene entity, inserted at scene spawn from `SceneKind::sight`.
#[derive(Component)]
pub struct SceneSight {
    index: SightIndex,
    placed: HashMap<Entity, Placement>,
    always: Vec<Entity>,
    followers: HashMap<Entity, Vec<Entity>>,  // sight group owner -> members
}
enum SightIndex {
    Grid { origin: Vec2, levels: Option<[LevelGrid; 6]> },   // None without a VisionTable
    /// Room 0 holds everything not moved yet; `room_of` covers every entity, avatars included.
    Room { rooms: HashMap<u32, Vec<Entity>>, room_of: HashMap<Entity, u32> },
}
struct LevelGrid { spec: VisionSpec, cells: HashMap<Cell, Vec<Entity>> }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Eye { Grid { cells: [Cell; 6] }, Room(u32) }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement { pub id: EntityId, pub visibility: Visibility, pub at: Slot }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot { Cell(Cell), Room(u32), Unplaced }   // Unplaced: Always and Hidden

impl SceneSight {
    pub fn new(mode: SightMode, origin: Vec2, table: Option<&VisionTable>) -> Self;
    pub fn place(&mut self, entity: Entity, id: EntityId, visibility: Visibility, pos: Vec3);
    pub fn remove(&mut self, entity: Entity) -> Option<Placement>;
    /// New slot when it changed; None while it stays in its cell or room.
    pub fn relocate(&mut self, entity: Entity, pos: Vec3) -> Option<(Slot, Slot)>;
    pub fn move_room(&mut self, entity: Entity, room: u32) -> Option<(Slot, Slot)>;
    pub fn placement(&self, entity: Entity) -> Option<&Placement>;
    /// The eye of a viewer whose eye entity stands at `pos`: its cells, or the entity's room.
    pub fn eye(&self, entity: Entity, pos: Vec3) -> Eye;
    /// Every placed entity a viewer with `eye` could see, before the per-player filter; without
    /// an eye only `Always` entities and their sight groups.
    pub fn candidates(&self, eye: Option<&Eye>) -> Vec<Entity>;
}
```

- An entity sits in exactly one level grid, its own level. A cell's `Vec` keeps insertion order
  and removal is `swap_remove` (agent; cells hold tens of entities, a set buys nothing).
- `Always`, `Hidden` and `WithOwner` entities are `Unplaced`; `candidates` adds every `Always`
  entity of the scene (a separate list, at most four avatars) and the sight group members of every
  candidate (a map from owner to members).
- Room sight: an entity is visible to a player in the same room, and `Always` everywhere. The
  official `SceneRoomSightComp` tracks rooms the same way. An entity starts in the room its
  create names (`SpawnRoom`, taken off the entity when it is placed; official create params'
  `room_id`, 0 the lobby), and moves through `EntityMoveRoomNotify { entity_id, dest_room_id }`,
  which the client sends for its own entities (handled here, authority checked as in 039
  movement), `EntityForceSyncReq`'s `room_id`, and `move_room`. `room_of` (official `getRoomId`)
  is 0 outside a room scene.

### Views (`view.rs`)

```rust
#[derive(Component, Debug, Default)]
pub struct PlayerView {
    pub scene: Option<Entity>,
    pub state: ViewState,
    pub eye: Option<Eye>,
    /// Entities in view and the id the client knows them by, kept after a despawn until sent.
    pub visible: BTreeMap<Entity, EntityId>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ViewState { #[default] Inactive, Active }

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ViewDiff { pub appear: Vec<Entity>, pub disappear: Vec<(Entity, EntityId)> }

/// Pure: entities only in `new` appear in `new` order, entities only in `old` disappear in
/// ascending entity order.
pub fn diff_views(old: &BTreeMap<Entity, EntityId>, new: &[(Entity, EntityId)]) -> ViewDiff;

/// What the per-player filter knows about the viewer; no eye without a current avatar in scene.
pub struct Viewer<'a> { pub uid: Uid, pub eye: Option<Eye>, pub quests: &'a ActiveParentQuests }

/// The per-player filter over one entity placed in `sight`.
pub fn can_see(viewer: &Viewer, sight: &SceneSight, entity: Entity) -> bool;
```

The group vision type filter joins `Viewer` and `can_see` with `group_vision.rs` (M6).

`can_see`: an entity with a non-zero `vision_type` the viewer's final vision type set does not
hold, never (official `Scene::entityEnterPlayerSightRange` and `notifyEntityAppear` with
`PlayerViewMgr::isContainGroupVisionType`); then `Hidden` never; `Always` yes; `OwnerOnly` only for
its uid and then as `Range`; `Quest` only when `quests` holds its quest and then as `Range`;
`WithOwner(owner)` as the owner; `Range(level)` when the slot is a cell inside
`CellRect::around(eye.cells[level], radius)`, or the same room. The player's eye is the cell of
its `PlayerEyePoint` when it has one, else of its current avatar's `Transform`, in each level
grid, or its room.

A spawn or despawn may leave out one player's notify (039's `spawn_entities_except`, official
`VisionContext.exclude_uid`): that viewer still gains or loses the entity in its `PlayerView`, so
it stays in `viewers_of`, but gets no appear or disappear. Official sets it only for a
client-created entity's appear and for the disappear of the creator's own destroy (048).

A view is `Inactive` from scene join (041, `SceneInitFinishReq`) until `EnterSceneDoneReq`; an
inactive view receives nothing and is not a viewer. 041 calls:

```rust
/// Marks the view active; places `first` (the own avatar) and pushes its appear to every active
/// viewer, this player included, with its vision; then pushes the MEET notify for the rest.
pub fn activate_view(world: &mut World, player: Entity, first: Option<(Entity, VisionContext)>);
/// Drops the view with one `VISION_MISS` disappear of all of it, in entity id order, to this
/// player (official `resetPlayerViewMgr` and `disappearAllViewEntities`), then the exit hooks.
pub fn reset_view(world: &mut World, player: Entity);
/// Re-places an entity under a new visibility; each active viewer gets what changed for it.
pub fn set_visibility(world: &mut World, entity: Entity, visibility: Visibility,
    vision: VisionContext);
```

041 spawns the on-field avatars `Hidden` at `SceneInitFinishReq`; `activate_view` places `first`
by turning it `Always` through `set_visibility`, and 041's avatar switch moves `Always` from one
avatar to the other the same way, with `VISION_REPLACE`.

The own avatar goes first because AstaPS's 7.2 `EnterSceneDoneReq` handler sends it before the
MEET notify of everything else (`spawnPlayer`, then `showOtherEntities`).

### Appear and disappear notifies (`batch.rs`)

```rust
pub(crate) fn push_appear(world: &mut World, to: Uid, entities: &[Entity], vision: VisionContext);
pub(crate) fn push_disappear(world: &mut World, to: Uid, ids: &[EntityId], vision: VisionContext);

pub(crate) struct AppearExtras { pub background: Vec<Entity>, pub last_motion: Vec<Entity> }
/// Pure over the facts it is given: what follows one appear notify to `to`.
pub(crate) fn appear_extras(to: Uid, entities: &[AppearFacts], vision: VisionType)
    -> AppearExtras;
pub(crate) struct AppearFacts { pub entity: Entity, pub category: EntityCategory,
    pub owner: Option<Uid>, pub moving: bool, pub field_mates: Vec<Entity> }
```

Official `Scene::sendNotifyEntityAppear` and `sendNotifyEntityDisappear`, per receiver and per call:

- `VISION_REPLACE_NO_NOTIFY` and an empty list send nothing.
- One `SceneEntityAppearNotify { entity_list, appear_type, param }`, or one
  `SceneEntityDisappearNotify { entity_list, disappear_type, param }`, holding every entity of the
  call: no size cap and no chunking, as official. 013's 8 MiB frame cap is the only bound; the
  dense-area in-game check covers the largest real list.
- After an appear with `VISION_MEET`: for each appearing avatar owned by another player, that
  player's other on-field avatars (041's `OnField`, the appearing one left out) go into one
  `ScenePlayerBackgroundAvatarRefreshNotify { entity_list, appear_type, param }`, sent when not
  empty.
- Then, for each appearing avatar or monster whose `Motion.state` is not `MOTION_NONE` and whose
  owner is not the receiver, one `SceneEntityMoveNotify { entity_id, motion_info, scene_time,
  reliable_seq }` from `Transform` and `Motion` (official `Entity::notifyLastMotionInfo`).

Each push is `Recipient::Player` because each viewer's set differs; spawning one entity for several
viewers encodes once per viewer, which is cheap at four players.

```rust
/// Called with the entities that entered or left a player's view, after the notify is pushed.
pub type ViewChangeFn = fn(&mut World, Uid, &[Entity]);
#[derive(Resource, Default)]
pub struct ViewHooks { pub entered: Vec<ViewChangeFn>, pub exited: Vec<ViewChangeFn> }
```

`ViewHooks` run after every appear and disappear push, from the tick, spawn and despawn alike, in
registration order (046 tracks group viewers through them, official `Group::onExitPlayerView`).

### Eye points (`eye.rs`)

```rust
/// A group region as the eye point notify describes it; 053 fills it from 046's region.
#[derive(Clone, Debug, PartialEq)]
pub struct EyeRegion {
    pub entity: Entity, pub id: EntityId, pub config_id: ConfigId, pub group_id: GroupId,
    pub pos: Vec3, pub shape: u32,
    pub size: Option<player_eye_point_state_notify::RegionSize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EyePointSpec {
    pub region: EyeRegion,
    /// Config id of the related big region in `region.group_id`; never spawned (official dummy).
    pub big_region: ConfigId,
    pub stream: EyeStream,
    pub fix_lod_level: i32,     // -1: none
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EyeStream { Stream, NoStream }

/// On the player: the view is computed from this point instead of the current avatar.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct PlayerEyePoint { pub entity: Entity, pub spec: EyePointSpec }

pub fn set_eye_point(world: &mut World, player: Entity, spec: EyePointSpec)
    -> Result<Entity, SceneError>;
/// Clears only an eye point set from `region`; false when there was none to clear.
pub fn clear_eye_point(world: &mut World, player: Entity, region: Entity) -> bool;
pub fn eye_point(world: &World, player: Entity) -> Option<&PlayerEyePoint>;
```

053's bindings map onto these as official `ScriptLib` does: `SetPlayerEyePoint(small, big)` is
`Stream` with `fix_lod_level` -1, `SetPlayerEyePointStream(small, big, is_stream)` passes the flag,
`SetPlayerEyePointLOD(small, big, lod)` is `Stream` with that level (all three through official
`SetPlayerEyePointImpl`), and `ClearPlayerEyePoint(region)` clears by the region's entity.

- Both regions reach `set_eye_point` (official `SetPlayerEyePointImpl` passes the spawned small
  region and a dummy built from the big region's config, `Group::createDummyRegion`). The eye sits
  at the small region and the notify describes only it (official `createPlayerEyePoint`,
  `notifyEyePointState`); the big region is the area the current avatar must stay in.
- `set_eye_point` (official `PlayerViewMgr::setEyePoint`): an eye point from the same region
  already set changes nothing. Otherwise the earlier one is cleared, an `EyePoint` entity
  (`Visibility::Hidden`, `AuthorityRule::Owner`) spawns at the region's position, the player gets
  `PlayerEyePoint`, and `PlayerEyePointStateNotify { eye_point_pos, region_config_id,
  region_shape, is_use_eye_point: true, is_filter_stream_pos, region_entity_id, region_group_id,
  fix_lod_level, region_size }` goes to the player (official `notifyEyePointState`). Then the view
  is recomputed and `LoadAnchor` moves to the point (official `onPlayerEyePosChange` on the
  block group component).
- `clear_eye_point` (official `clearEyePoint`): only when the current eye point's region is
  `region`; despawns the eye entity, sends the notify with `is_use_eye_point: false`, and returns
  eye and anchor to the current avatar. A view reset (scene change or same-scene goto) drops it
  with the `is_use_eye_point: false` notify before the view's miss (official
  `resetPlayerViewMgr`).
- The eye point is cleared, with the notify, once the player has no current avatar, the current
  avatar is not in the scene, or the avatar stands outside the big region (official
  `PlayerViewMgr::onTimer`, from `Scene::onTimer`). `update_sight` checks the first two for each
  player with `PlayerEyePoint`; the big region test is 046's, since region shapes live there.
- Official keeps a feature switch (`FeatureSwitchMgr::isEyePointAsEyeClosed`) that leaves the view
  on the avatar while the notify still goes out; Open Shen has the eye point always act as the
  eye, the switch's default.
- While an official eye change is guarded (`PlayerChangeEyePropGuard`), entities entering view
  are added without an appear notify and the guard's end sends one disappear, then one appear,
  of the difference. `set_eye_point` and `clear_eye_point` do the same by recomputing the view
  once after the change (`refresh_view`), so no intermediate notify exists to suppress.

### Group vision types (`group_vision.rs`)

A group's block entry may carry a `vision_type` (019's `BlockGroupEntry.vision_type`); its members
are then seen only by players whose vision type set holds it. The official `PlayerViewMgr` keeps
the set per player:

```rust
/// On a group member: its group's vision type; absent means none (046 inserts it).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupVisionType(pub u32);

/// A scene's official `mutex_table`: each source vision type and the region types it hides.
pub type VisionTypeMutex = BTreeMap<u32, BTreeSet<u32>>;

/// On the player: its own set, the sets of the regions it stands in, and their union.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct GroupVisionTypes {
    own: BTreeSet<u32>,                        // default {1}
    regions: BTreeMap<Entity, BTreeSet<u32>>,
    active: BTreeSet<u32>,                     // region types the mutex table leaves standing
    final_set: BTreeSet<u32>,
}

impl GroupVisionTypes {
    pub fn own(&self) -> &BTreeSet<u32>;
    pub fn final_set(&self) -> &BTreeSet<u32>;
    pub fn contains(&self, vision_type: u32) -> bool;   // the final set
    pub fn regions(&self) -> impl Iterator<Item = Entity> + '_;
}

pub fn set_group_vision_types(world: &mut World, player: Entity, types: BTreeSet<u32>);
pub fn add_group_vision_types(world: &mut World, player: Entity, types: &BTreeSet<u32>);
pub fn del_group_vision_types(world: &mut World, player: Entity, types: &BTreeSet<u32>);
pub fn reset_group_vision_types(world: &mut World, player: Entity);
/// 046's regions, while an avatar of the player is inside one; `mutex` is the scene's table.
pub fn add_region_group_vision_types(world: &mut World, player: Entity, region: Entity,
    types: BTreeSet<u32>, mutex: &VisionTypeMutex);
pub fn del_region_group_vision_types(world: &mut World, player: Entity, region: Entity,
    mutex: &VisionTypeMutex);
```

- Official `setGroupVisionTypeSet`, `addGroupVisionTypeSet` (own set union `types`),
  `delGroupVisionTypeSet` (own set minus `types`) and `resetGroupVisionTypeSet` (back to `{1}`);
  053 binds them as `SetPlayerGroupVisionType`, `AddPlayerGroupVisionType`,
  `DelPlayerGroupVisionType`, and `GetPlayerGroupVisionType` reads the final set (official
  `getGroupVisionTypeSet`, `GroupVisionTypes::final_set`).
- Official `fillActiveRegionGroupVisionTypeSet` drops, from the union of the region sets, every
  target a held region type excludes through the scene's vision type mutex table
  (`SceneScriptConfig::loadVisionTypeMutex` and `getRegionVisonTypeExcludeSet`). The table is
  client-held script data: the global `mutex_table` of `Scene/<id>/scene<id>_vision_type_mutex.lua`,
  entries `{ source = N, target = { .. } }`; the 7.2 pack ships it for scenes 3 and 5. A repeated
  source, a target listed twice under one source, or a cycle fails the load (official), and a
  missing file is no table. 019's `Vm::load_vision_type_mutex` reads it, 046's `SceneGroups`
  holds it per scene and passes it to the region calls; the own set is never filtered.
  `set_region_group_vision` (official `setRegionGroupVisionActive`) is the region switch, bound
  by 053's `ForbidPlayerRegionVision` (off) and `RevertPlayerRegionVision` (on); it starts on.
- The final set is the own set united with the active region types while the switch is on, and
  the own set alone while it is off (official `calcFinalGroupVisionTypeSet`). A change to it
  recomputes that player's view in the next `update_sight`, as a changed `ActiveParentQuests`
  does; an unchanged final set does nothing.
- The set is runtime state on the player. A goto resets the sets and clears the region sets but
  keeps the switch (official `resetPlayerViewMgr`); a new scene drops `GroupVisionTypes`, so the
  switch is on again (official builds a new `PlayerViewMgr` in `setCurScene`).
- Official has a feature switch that ignores these calls
  (`FeatureSwitchMgr::isGroupVisionTypeClosed`); Open Shen applies them, the switch's default.

### The tick system (`system.rs`)

```rust
/// Tick schedule, Phase::World, first world-scene system.
pub fn update_sight(world: &mut World, moved: &mut QueryState<..>, quests: &mut QueryState<..>);
/// Active viewers whose view holds the entity, in peer order.
pub fn viewers_of(world: &World, entity: Entity) -> Vec<Uid>;
pub(crate) fn recompute_view(world: &World, player: Entity) -> Vec<(Entity, EntityId)>;
```

Per tick, per scene with at least one active view:

1. Relocate: every entity with `Changed<Transform>` and `InScene` in this scene gets
   `relocate`; those whose slot changed are collected as `moved`.
2. For each active player view in peer order: compute the new eye from its current avatar.
   - Eye changed (any level cell or the room), or the player's `ActiveParentQuests` or final
     vision type set changed:
     `recompute_view` (candidates plus `can_see`) and `diff_views` against `visible`.
   - Eye unchanged: for each `moved` entity, `can_see` before and after decides a single appear
     or disappear.
3. Push per player: the disappear notify first (`VISION_MISS`), then the appear notify
   (`VISION_MEET`) with its extras; update `visible`; run `ViewHooks`.
4. Hand the union of view changes to 039's authority refresh, then update `LoadAnchor` for
   every player whose eye position moved this tick, whether or not a cell changed (046).

Disappear before appear is (agent): when a slot change moves an entity out of one player's view
and another enters, the client frees the old ones before loading new ones. Spawn and despawn
(039) do not wait for the tick: they place or remove and push to the current viewers at once,
with the caller's vision type (`VISION_BORN`, `VISION_DIE`, `VISION_REMOVE`, `VISION_REPLACE`).

Cost model at 10 Hz (agent; numbers are estimates for planning, checked by `AoiStats`):

- A world has at most 4 players; a loaded big-world area holds a few hundred to a few thousand
  placed entities, most in the `Normal` grid.
- Step 1 touches only entities whose `Transform` changed this tick: the avatars and the monsters
  the authority clients report, tens per tick. One hash lookup each.
- Step 2 with an unchanged eye: `moved` times players, a few hundred `can_see` checks.
- An eye change needs a 20 m `Normal` cell crossing, so at walking or gliding speed at most a few
  per player per second. A recompute visits 81 `Normal` cells, 81 `Remote` cells, 81 `Super`
  cells, 25 `Nearby`, 9 `LittleRemote` and 9 `SuperNearby` cells: about 290 cell lookups plus the
  entities in them, a few thousand comparisons, well under a millisecond.
- No view work for idle scenes: a scene whose players' views are all inactive is skipped. Step 1
  still runs there, since only changed transforms cost anything and a stale slot would be wrong
  once a view activates.

```rust
#[derive(Resource, Debug, Default)]
pub struct AoiStats { pub recomputes: u64, pub relocations: u64, pub appears: u64,
                      pub disappears: u64, pub slow_ticks: u64 }
```

A tick whose `update_sight` takes over 5 ms is counted and logged with the throttled `warn!`
(agent), so the model is checked against real play rather than trusted. The counters are exported
on the game server's `/metrics` endpoint (030) as `aoi_recomputes_total`, `aoi_relocations_total`,
`aoi_appears_total`, `aoi_disappears_total` and `aoi_slow_ticks_total`.

### Load anchor (`anchor.rs`)

```rust
/// Where a player needs blocks and groups loaded; follows every move of the player's eye.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct LoadAnchor { pub scene: Entity, pub scene_id: SceneId, pub pos: Vec3 }

pub fn set_anchor(world: &mut World, player: Entity, scene: Entity, pos: Vec3);
```

041 sets it at `SceneInitFinishReq` from the destination, before the view activates, so 046 loads
the groups around the arrival point while the client is still loading (official
`PlayerWorldScene::initLoadGroup` at scene entry, `notifyGroupSuiteToClient` at
`EnterSceneDoneReq`). After that `update_sight` rewrites it on every eye move, as official
`onPlayerEyePosChange` runs on every eye position change (046, human): `pos` is the eye position,
the current avatar's `Transform` or the eye point while one is set. The
write goes through `set_if_neq`, so `Changed<LoadAnchor>` fires once per tick for a player whose
eye moved and never for one standing still. 046 compares the coordinates of its own load mesh,
whose cells start at an anchor-snapped origin rather than at the scene layout's `begin`, so a sight
cell change cannot stand in for it, and the anchor carries no sight cells. Groups 046 spawns use 039's `spawn_entities` and appear
at once for active viewers; for the arriving player they arrive in the MEET notify of
`activate_view`. Removing the component (041, on leaving a scene) tells 046 the player no longer
holds anything there. Same-side ordering: 046's system runs `.after(update_sight)`.

### Errors

```rust
#[derive(Debug, thiserror::Error)]
pub enum AoiError {
    #[error("vision table has no row for {0:?}")]
    MissingVision(VisionLevel),
    #[error("vision level {0:?} has grid width 0")]
    ZeroWidth(VisionLevel),
}
```

## Persistence

None. Sight indexes, views, anchors, eye points and vision type sets are rebuilt on scene entry.

## Events and intents

None emitted. `LoadAnchor` is a same-side component read by 046 with change detection; view
changes go to 039's authority code by direct call.

## Packets

Handled: `EntityMoveRoomNotify` (notify; room scenes only, sender must control the entity).

Sent: `SceneEntityAppearNotify { entity_list, appear_type, param }` and
`SceneEntityDisappearNotify { entity_list, disappear_type, param }`, one per call and receiver;
after an appear, `ScenePlayerBackgroundAvatarRefreshNotify` (on `VISION_MEET`, when not empty)
and one `SceneEntityMoveNotify` per moving avatar or monster; `PlayerEyePointStateNotify` to the
player on every eye point set and clear.

Orderings, per receiver: within one tick, the disappear notify before the appear notify; an
appear notify, then its background refresh, then its last motions; an
entity's appear precedes any packet about it in the same input (039); an activated view's MEET
notify follows the own-avatar appear (041).

## Data

- `Server/VisionLevel.json` overlay (new, 018 format): six rows `{ level, gridWidth, range }`.
  No official source exists locally; seeded from the fan-made numbers above, which the human
  allowed for the overlay, then adjusted per level from in-game observation (the pop-in check is
  the test).
- Per-entity vision levels come from group script fields (`vision_level`, 019) through 046 and
  048; group vision types from block entries' `vision_type` and regions' `vision_type_list`
  (019) through 046; scene layouts from 039.

## Tests

Unit tests:

- `vision.rs`: `radius_cells_is_range_over_width_and_at_least_one`,
  `a_vision_table_missing_a_level_is_refused`, `vision_level_names_parse_from_script_strings`.
- `cell.rs`: `cell_of_floors_negative_coordinates`, `rect_around_spans_twice_the_radius_plus_one`.
- `sight.rs`: `an_entity_lives_only_in_its_own_level_grid`,
  `relocate_inside_a_cell_reports_nothing`, `relocate_across_a_cell_reports_both_slots`,
  `removing_an_entity_clears_its_cell`, `room_sight_sees_only_the_same_room`,
  `sight_group_members_follow_their_owner_into_the_candidates`,
  `without_a_vision_table_ranged_entities_are_never_candidates`.
- `view.rs`: `diff_views_lists_new_entities_as_appear_in_input_order`,
  `diff_views_lists_missing_entities_as_disappear_with_their_old_ids`,
  `diff_views_of_equal_sets_is_empty`, `hidden_entities_are_never_visible`,
  `owner_only_entities_are_visible_only_to_their_owner`,
  `always_visible_entities_ignore_distance`, `range_visibility_uses_a_square_not_a_circle`,
  `a_sight_group_member_is_seen_exactly_with_its_owner`,
  `a_quest_visibility_entity_is_seen_only_with_its_quest`.
- `batch.rs`: `appear_extras_lists_another_players_field_mates_on_meet_only`,
  `appear_extras_leaves_still_entities_and_own_avatars_out_of_last_motion`.
- `eye.rs`: `an_eye_point_moves_the_view_and_the_anchor`,
  `clearing_the_eye_point_returns_to_the_avatar`,
  `setting_the_same_region_again_changes_nothing`,
  `clearing_with_another_region_keeps_the_eye_point`,
  `set_and_clear_send_the_eye_point_state_notify`, `a_scene_change_clears_the_eye_point`,
  `a_player_without_a_current_avatar_loses_the_eye_point_with_a_notify`.
- `group_vision.rs`: `the_default_set_holds_one`, `add_and_del_change_only_the_own_set`,
  `the_final_set_unites_own_and_region_sets`, `leaving_a_region_drops_its_types`,
  `a_member_with_a_vision_type_is_seen_only_with_it`,
  `a_member_without_a_vision_type_ignores_the_set`,
  `a_changed_final_set_recomputes_that_players_view`.
- `system.rs` (small worlds built in the test):
  `walking_across_a_cell_sends_disappear_before_appear`,
  `a_monster_moving_out_of_range_disappears_for_that_player_only`,
  `inactive_views_receive_nothing`, `a_scene_without_active_views_is_skipped`,
  `the_anchor_follows_an_eye_move_inside_one_cell`, `a_still_eye_leaves_the_anchor_unchanged`,
  `viewers_of_lists_active_viewers_in_peer_order`,
  `a_changed_quest_fact_recomputes_that_players_view`,
  `view_hooks_see_the_entities_that_left_a_view`, `vision_replace_no_notify_sends_nothing`,
  `another_players_avatar_stays_visible_across_the_scene`,
  `activating_a_view_shows_the_own_avatar_before_the_rest`,
  `a_moving_monster_appears_with_its_last_motion`,
  `a_room_move_from_a_player_without_control_is_ignored`.

In-game checks live in `docs/CATALOGUE.md` (2.7 and 2.8, the sight sub-areas) under the feature
each proves:

- `system.rs`: WLD-55 (walk and glide), WLD-56 (co-op 300 m apart).
- `batch.rs`: WLD-58 (dense area), WLD-59 (background avatars, last motion).
- `eye.rs`: WLD-66, with the ScriptLib side under WLD-184.
- `group_vision.rs`: WLD-67.
- `sight.rs`: WLD-64 (room scenes).

## References

- hk4e-sources: `gameserver/src/scene/scene_grid_comp.cpp` (`getGridWidth`, `getSightRange`,
  `isInSightRange`, `createGridMgr`, `posToCoordinate`, `visitDiffGrids`),
  `gameserver/src/scene/grid_mgr.cpp` and `gameserver/src/scene/grid.cpp` (per-level grids),
  `gameserver/src/scene/scene_room_sight_comp.cpp` (`entityMoveTo`, rooms),
  `gameserver/src/scene/scene_sight_comp.cpp`, `gameserver/src/scene/player_view_mgr.cpp`
  (`addEntityInView`, `delEntityInView`, `resetPlayerViewMgr`),
  `gameserver/src/scene/scene.cpp` (`notifyEntityAppear`, `sendNotifyEntityAppear` with its
  background avatars and movable list, `sendNotifyEntityDisappear`,
  `entitiesEnterPlayerSightRange`, `getViewingPlayers`), `gameserver/src/entity/entity.cpp`
  (`Entity::notifyLastMotionInfo`), `gameserver/src/entity/entity_sight_group.cpp`,
  `gameserver/src/scene/player_view_mgr.cpp` (`setEyePoint`, `clearEyePoint`,
  `notifyEyePointState`, `onTimer`, the eye-prop guard, `setGroupVisionTypeSet`, `addGroupVisionTypeSet`,
  `delGroupVisionTypeSet`, `resetGroupVisionTypeSet`, `calcFinalGroupVisionTypeSet`,
  `isContainGroupVisionType`), `gameserver/src/script/script_lib.cpp` (`SetPlayerEyePointImpl`
  and its three callers, `ClearPlayerEyePoint`, the four group vision type functions),
  `gameserver/src/entity/entity_mgr.cpp` (`createPlayerEyePoint`), `gameserver/src/group/group.cpp`
  (`createDummyRegion`),
  `gameserver/src/scene/visitor.cpp`,
  `hk4e_data/src/hk4e_design_config.cpp` (`findGridWidth`, `findVisionRange`, six levels),
  `gameserver/src/scene/player_world_scene.cpp` (`initLoadGroup`).
- Grasscutter: `src/main/java/emu/grasscutter/config/ConfigContainer.java` (`visionOptions`),
  `src/main/java/emu/grasscutter/scripts/SceneScriptManager.java` (`addGridPositionToMap`),
  `src/main/java/emu/grasscutter/data/server/Grid.java`,
  `src/main/java/emu/grasscutter/game/world/GridPosition.java`,
  `src/main/java/emu/grasscutter/game/world/Scene.java` (`checkGroups`,
  `getPlayerActiveGroups`).
- AstaPS: `src/main/java/emu/grasscutter/game/world/Scene.java` (`showOtherEntities`),
  `src/main/java/emu/grasscutter/scripts/constants/VisionLevelType.java`.
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_scene.proto` (`SceneEntityAppearNotify`,
  `SceneEntityDisappearNotify`, `EntityMoveRoomNotify`, `PlayerEyePointStateNotify`,
  `VisionType`).

## Tasks

- [x] Overlay row type and loader in `open-shen-resources` (`VisionRows`) with a fixture; seed
  file noted for 018. Built: `crates/open-shen-resources/src/server/vision.rs`; 018 records the
  `VisionLevel` seed (11-18).
- [x] `vision.rs`: tests, then levels, specs, `VisionTable`, `Visibility`.
- [x] `cell.rs`: tests, then `Cell`, `CellRect`, `cell_of`.
- [x] `sight.rs`: tests, then `SceneSight` grid and room variants; wire into 039's scene spawn.
- [x] `view.rs`: `diff_views` and `can_see` tests, then implementation.
- [x] `batch.rs`: `appear_extras` tests, then the push helpers and `ViewHooks`; switch 039's
  spawn and despawn to them.
- [x] `eye.rs`: tests, then eye points, `PlayerEyePointStateNotify` and the `onTimer` clears;
  copy the eye-prop guard from `player_view_mgr.cpp`. Hand 053 the `EyePointSpec` shape and 046
  the big region check (M6).
- [x] `group_vision.rs`: tests, then the sets, the `can_see` filter and the recompute trigger;
  tell 046 about `GroupVisionType` and the region functions, and 053 about the four bindings (M6).
- [x] `system.rs`: world-level tests, then `update_sight`, `recompute_view`, `viewers_of`,
  `activate_view`, `reset_view`, `AoiStats` and its metrics. All but the metrics export (030).
- [x] `anchor.rs` with its two tests in `system.rs`; tell 046 the component and ordering.
- [x] `EntityMoveRoomNotify` handler with its authority test.
- [x] Record the in-game items in `INDEX.md`; full gate.
- [x] Rooms at spawn (`SpawnRoom`, `room_of`) for group members (046), client, ability and on-kill
  gadgets and drops (048); force syncs bounded by the layout and open to movable non-avatars,
  with `[game.world] strict_force_sync`.

## Open questions

1. Answered (human answer 2026-11-26): refuse. A present but empty vision file and rows that
   parse but are bad (an unknown level name, a missing level, a zero width) fail the start with
   `GameError::Vision`, so the seed covers only a missing file; see Progress.

## Progress

- [11-17-2026] (22:01:52) 046 knock-on: `LoadAnchor` now follows every eye move, not only cell
  changes, so 046's reload check runs on every eye move as official `onPlayerEyePosChange` does
  (046's human answer on the reload check); the anchor test names changed with it.
- [11-18-2026] (03:40:14) M1 slice built on `feat/world-scene-enter`: vision levels and
  `VisionTable`, cells, `SceneSight` (grid per level and rooms) on every scene, views with
  `diff_views` and `can_see`, per-player appear and disappear pushes with background avatars and
  last motions, `ViewHooks`, `update_sight` before `refresh_authority`, `activate_view`,
  `reset_view`, `set_visibility`, `LoadAnchor`, the `EntityMoveRoomNotify` handler. 039's stub
  `viewers_of` is replaced: a viewer is an active view holding the entity; players' current
  avatars are `Always`, so co-op partners stay visible across a scene (039's rule). 039's spawn
  and despawn now place and remove in sight and push per player; a viewer-ruled entity picks its
  first authority after placement. Not built: the `VisionRows` overlay (another crate; until 017
  and 018 add it the game has no table to preset and ranged entities are never seen, logged at
  world creation), eye points and group vision types (M6, no caller before 046 and 053),
  `rect_diff` (no caller), the `/metrics` export of `AoiStats` (030). Deviations: `LoadAnchor`
  drops `cells`, which nothing reads; a view with no current avatar in its scene sees only
  `Always` entities; relocation runs in idle scenes too.
- [11-18-2026] (04:11:55) 017 agent: `VisionRows` is in `open-shen-resources`
  (`ResourcePack::scene().vision`), looked up by the level name (`get("VISION_LEVEL_NORMAL")`)
  since `VisionLevel` is this plan's; each `VisionRow` has `grid_width_m` and `range_m`. The file is
  optional, so a pack without it loads it empty and `VisionTable::from_rows` refuses the world. The
  pack tool seeds the six rows above into `Server/VisionLevel.json`, keyed by `level`.
- [11-18-2026] (11:57:58) 017 agent: `VisionRows::iter` walks every row in level-name order, so
  the game seam can map each `level` through `VisionLevel::from_name` into
  `VisionTable::from_rows` and refuse a name it does not know (a misspelt overlay row) instead of
  only missing the real one later. The `VisionRows` task above is left for this plan's owner to
  tick once `VisionTable` reads it.
- [11-18-2026] (12:13:57) Review fixes on `feat/world-scene-enter`: a sight group's members are
  re-checked when their owner's visibility changes or it spawns or despawns; an entity leaving its
  scene forgets its room; a switch in a room scene puts the new avatar in the old one's room; the
  eye comes from the placed `CurrentAvatar`, not `ActiveTeam.current`.
- [11-18-2026] (13:11:45) From 032 phase 2: the game presets `VisionTable` from `ResourcePack::scene().vision`
  (`preset::vision_table`), refusing an unknown level name, and refuses to start on a bad or
  missing overlay. The `VisionRows` task above can be ticked by this plan's owner.
- [11-18-2026] (18:10:26) Human answer built: a missing or bad vision overlay no longer refuses
  the start. `preset::vision_table` returns the overlay's table, or the six seed rows above
  (compiled into the game, used whole) with one `warn!`; `GameError::Vision` is gone. A malformed
  file (bad JSON, a duplicate level, an unknown field) still fails the pack load in
  `open-shen-resources`, which this change does not touch.
- [11-18-2026] (18:27:14) Review fixes: the empty overlay warning now reads true for a missing and
  an empty file, and the malformed file gap is a Tasks item, not yet built.
- [11-18-2026] (18:31:18) Review fixes: a missing overlay logs two warnings (the pack's
  optional-table one, then the seed one), so the design text and `vision_table` no longer say one.
- [11-18-2026] (19:02:51) Human answer 040#vision-malformed written in: a malformed
  `Server/VisionLevel.json` fails the pack load and only a missing file falls back to the seed. The
  Tasks item that asked for a seed on a malformed file is dropped, since the pack load already
  refuses it. Open question 1 asks whether rows that parse but are bad should refuse the start too.
- [11-18-2026] (19:34:41) From 030: `AoiStats` is exported on `/metrics`. After each wake the
  world task adds each field's growth since its last-seen copy to `aoi_recomputes_total`,
  `aoi_relocations_total`, `aoi_appears_total`, `aoi_disappears_total` and
  `aoi_slow_ticks_total`, with no world or uid label. Nothing further is needed in this plan.
- [11-19-2026] (00:58:24) From 046's sweep: the 7.2 client's vision level enum has
  `VISION_LEVEL_HALF_REMOTE = 6` (`VISION_LEVEL_NUM = 7`). Its per level distance table holds five
  entries and returns a default past them, and the client carries no server grid width or range,
  so `VisionLevel` gains no variant yet and 046's `half_remote_level` stays.
- [11-19-2026] (21:59:49) Server-side-only data this plan meets is recorded in 079 entry
  `079#vision-level-grid-widths-and-ranges`.
- [11-19-2026] (22:20:02) From 048's client gadget review: `Visibility::AllBut { uid, level }`, a
  ranged visibility that skips one player, so a client gadget reaches every viewer but its creator.
- [11-19-2026] (22:55:01) 048's second client gadget review: `Visibility::AllBut` is gone, since
  official keeps the creator a viewer and skips only its appear notify. 039's
  `spawn_entities_except` and `despawn_entities_except` leave one player's notify out while its
  view still changes.
- [11-20-2026] (16:50:10) On `fix/world-scene-stale-entities-and-server-card`: `reset_view` sent
  nothing, so after a same-scene goto (a revive or a waypoint about 1300 m away) the 7.2 client
  kept the old view's entities; once the group unloaded and loaded again on the way back, the
  client showed an investigate point twice and `GadgetInteractReq` on the old id got
  `ENTITY_NOT_EXIST`. It now pushes one `VISION_MISS` disappear of the whole view to the player,
  in entity id order, as official `resetPlayerViewMgr` does through `disappearAllViewEntities`
  (both from `disappearInCurScene` and `leaveCurScene`), and the exit hooks run from that push.
  Test `a_view_reset_misses_the_whole_view_then_runs_the_exit_hooks` (was
  `a_view_reset_runs_the_exit_hooks_without_a_disappear`), seen failing first. Not run in-game.
- [11-20-2026] (22:55:56) M6 eye points and group vision types built on
  `feat/world-scene-aoi-eye-vision`. `eye.rs`: `set_eye_point` spawns a hidden `EyePoint` entity at
  the small region, sends `PlayerEyePointStateNotify` (size oneof by shape, region fields left out
  once the region is despawned), moves `LoadAnchor` and recomputes the view once; the same region
  again changes nothing; `clear_eye_point` matches the region; `update_sight` clears it once the
  current avatar is gone from the scene; `reset_view` drops it with a notify (official, corrected
  from "without a notify"). `group_vision.rs`: own, region and final sets, written only on change,
  so `Changed<GroupVisionTypes>` re-filters the view in the next `update_sight`; `can_see` skips a
  member whose `GroupVisionType` the final set lacks (also its sight group followers); `reset_view`
  restores `{1}` and drops region sets. `GetPlayerGroupVisionType` reads the final set (official).
  Not built: the vision type mutex exclusion and `ForbidPlayerRegionVision` (above); official
  `setGroupVisionTypeSet` ignores a player without an eye entity, which these functions do not
  check. Tagging group members with `GroupVisionType` is the member builders' (046 `spawn_member` or
  048/049), not done here, so the filter has no tagged entity in game yet. Tests seen failing first.
  Not run in-game.
- [11-20-2026] (23:40:00) First review fixes on `feat/world-scene-aoi-eye-vision`. The vision type
  mutex table is built (the earlier skip said its Lua key was unrecovered; it is `mutex_table`,
  client-held): region types a held source excludes leave the final set, the own set stays
  whole (official `fillActiveRegionGroupVisionTypeSet`). 046 re-grants a region's types to an
  avatar still inside after a same-scene goto, and keeps a copy of the big eye region, so an
  unloaded group no longer strands an eye point. Tests seen failing first; one new unticked
  in-game check on `group_vision.rs`. Not run in-game.
- [11-21-2026] (22:40:03) On `feat/script-player-vision-gadget-bindings`: `set_region_group_vision` (official
  `setRegionGroupVisionActive`), for 053's `ForbidPlayerRegionVision` and
  `RevertPlayerRegionVision`: off, region sets are still tracked but join no final set; on puts
  them back. `reset_view` keeps the switch (official `resetPlayerViewMgr`), `leave_scene` drops
  `GroupVisionTypes` so a new scene starts with it on (official's new `PlayerViewMgr` in
  `setCurScene`). Tests seen failing first. Not run in-game.
- [11-22-2026] (11:05:53) Task boxes synced with main: the `VisionRows` overlay task ticked
  (`crates/open-shen-resources/src/server/vision.rs`, seeded as `Server/VisionLevel.json` per 018).
  Docs only.
- [11-22-2026] (20:25:09) Design and build, `fix/world-scene-quest-entity-miss` (the human's live
  finding: a `QuestCreateEntityReq` gadget in room scene 1009 room 1 appeared, then got
  `SceneEntityDisappearNotify` `MISS` in the same tick, and quest 379's lyre repair page never
  advanced; the same happened in scene 1004 room 100402). Root cause: room sight kept unmoved
  entities, the avatars included, in room 0, and the server never learnt the client's room, so a
  quest entity moved into the request's room left the creator's view. After official 3.4:
  - `LOBBY_ROOM = 1` (official `SceneRoomSightComp::placeEntity` forces room 0 to the lobby room):
    an unmoved entity is listed in, and an unmoved eye looks from, the lobby; `move_room` to 0 is
    the lobby too. An NPC's appear in a room scene now carries room 1, as official.
  - `EntityMoveRoomNotify` with `dest_room_id` 0 is ignored (official `onEntityMoveRoomNotify`).
  - `EntityForceSyncReq` (official `onEntityForceSyncReq`, which the 7.2 client sends with its room
    on room scene entry and moves): for the current avatar, a room scene with room 0 fails;
    otherwise the motion (position, rotation, speed, state, scene time) is set, the player's
    location follows, and in a room scene the avatar moves to the request's room. The response
    carries retcode 0, the entity id, the set motion as `fail_motion` and the scene time; any
    failure answers `FAIL` alone. Agent pick: an invalid rotation answers `FAIL` where official
    sends no response. (Corrected below: official also checks the position against the scene's
    bounds, `checkPosition`, and accepts movable non-avatars.)
  - Not built: official's dead-avatar refusal (life sits in world-combat, above this crate) and
    force syncs of other movable entities (official `Entity::isMovable`'s list is in
    hk4e-sources and was only deferred here; built below); both answer as above, the second with
    `FAIL`. The 7.2 client sent only avatars in every force sync.
  - Tests (seen failing first): room 0 and 1 are both the lobby; a gadget moved into room 1 stays
    in sight of a never-moved player; a room move to 0 is ignored; a force sync moves the current
    avatar into the client's room, fails without a room in a room scene or for another entity,
    and needs no room outside a room scene. In-game checks on `movement.rs` and the seam's
    `quest_entity.rs`; not run.
- [11-22-2026] (21:15:45) `fix/world-scene-group-member-room`, after the review of the force sync and the room
  finding (group members never got their script room, so every group entity of scene 1004's rooms
  was MISSed once a force sync moved the avatar out of the lobby). After official 3.4:
  - `SpawnRoom(u32)`: a component a spawner puts on the entity; spawn placement takes it off and
    lists the entity in that room before placing it (official `placeEntity` reads the room set at
    create), so no lobby viewer sees an appear then a MISS. Ignored in a grid scene.
    `SceneSight::room` and `room_of` are official `getRoomId`: 0 in a grid scene, the lobby for an
    entity never moved. Users: 046's group members, 048's client, ability, on-kill and drop
    gadgets.
  - `EntityForceSyncReq` (finding 1): the position goes through `check_move` with the scene's
    layout, as official `forceSetMotionInfo` -> `entityMoveTo` -> `checkPosition`; out of bounds
    fails with `FAIL` and nothing moves, and for the avatar `AvatarOutOfBounds` goes out so
    world-combat kills the team with `PLAYER_DIE_ABYSS` (official `Avatar::checkPosition`).
    Deviations: official has already written the rotation, speed and scene time when the move
    fails, and answers retcode -1 with the entity's motion; here nothing changes and the answer is
    `FAIL` alone, as for the other failures. For a monster `MonsterOutOfBounds` goes out, which
    world-combat answers as official `Monster::checkPosition` (039, movement step 4).
  - Non-avatar force syncs (finding 2, official `onEntityForceSyncReq`): the request may name any
    entity of the scene but another avatar; one for which an `InfoHooks::movable` hook says no
    fails (world-gadget registers official `Entity::isMovable`: gadget types 26, 28, 30, 35, 41,
    44, 45 and 47 never move). Official asks no control, and neither does the default here.
    Agent pick: `[game.world] strict_force_sync` (off by default, as every stricter-than-official
    switch) also requires the sender to control the entity (039's `controls`, as every other move
    here). The motion and the room update apply as for the avatar; `PlayerLocation` follows only
    the avatar.
  - Tests: `an_entity_spawned_into_a_room_is_seen_only_from_that_room`,
    `a_spawn_room_outside_a_room_scene_changes_nothing`,
    `a_force_sync_moves_a_controlled_monster_into_the_clients_room`,
    `a_force_sync_of_another_avatar_or_an_immovable_entity_fails`,
    `an_uncontrolled_entity_force_syncs_unless_strict_force_sync_is_on`,
    `an_own_avatar_force_sync_out_of_bounds_reports_it_and_stays_put`, and the split
    `a_force_sync_without_a_room_in_a_room_scene_fails`. Every new test was seen failing against
    stubbed implementations before the gate. Gate: fmt and clippy clean; the workspace tests pass
    but `the_real_pack_vision_rows_match_the_seed` (the pack's `VISION_LEVEL_LITTLE_REMOTE` range
    reads 160 against the seed's 16; resources, untouched here).
- [11-22-2026] (21:11:33) Investigation, `fix/world-gadget-lightlock-bullets` (quest 390 light
  seals, lights only sometimes around the avatar). The server's packets match official: group
  Lua flips seal logic gadget 70950007 to `ChestTrap` (103) and back, one `GadgetStateNotify`
  per change to viewers only, and the 7.2 client then creates bullet 70950005 or, with one
  already following the avatar, adds an orb effect to it (no `CREATE_GADGET` is expected then).
  The pickups that made no bullet were group 133007229's: its seal logic is
  `VISION_LEVEL_LITTLE_REMOTE`, the seed gives that level one 40 m cell, and the light points
  sit 2 to 3 cells away, so the seal had gone out of sight (MISS) and the 103 reached nobody.
  The team's `_LIGHTLOCK_BULLET_AVATAR_COUNT` then stayed at 3 with no bullet to reset it, so
  the next seal's second orb used the three-orb effect. Fix waits on the `LittleRemote` value
  (079 vision entry, dated line); nothing changed in code. Recommended: seed `LittleRemote` at
  range 160, width 40 (4 cells, as every other non-nearby row), here and in the pack overlay.
- [11-22-2026] (21:40:00) Agent pick on `fix/world-gadget-lightlock-bullets` (orchestrator
  assumption, banked for the human): seed `LittleRemote` is range 160, width 40 (4 cells), in
  `preset.rs`'s `SEED_VISION`, the world-scene and preset test seeds and the real-pack test; the
  live pack's overlay already carries it. The official value stays unrecovered (079). Tests: the
  seed radii now read 4 for `LittleRemote`, a 16/40 spec still floors to one cell; the preset seed
  test pins the new row. In-game check on `src/open-shen-game` `preset.rs` (group 133007229's
  light point 971 spawns the orb); not run.
- [11-26-2026] (15:20:03) on `fix/game-coop-worker-load` (ACC-42, 030's progress): `entity_diff`
  deduplicated its list through `Vec::contains` on both sides, quadratic in a group load's or a
  tick's relocated entities; it keeps a seen set now, same order and output.
- [11-26-2026] (19:25:03) On `feat/world-apply-human-answers-20261126` (Open questions 1, human
  answer 2026-11-26: refuse): `preset::vision_table` takes the overlay only when
  `Server/VisionLevel.json` exists (`open-shen-resources` exports `VISION_OVERLAY` for the
  check) and answers the seed for a missing file alone; an empty file or bad rows return
  `VisionError`, which `load_pack` turns into `GameError::Vision`. Tests
  `a_pack_without_a_vision_overlay_starts_with_the_seed_table`,
  `an_empty_vision_overlay_refuses_the_start`, `a_bad_vision_overlay_refuses_the_start`, seen
  failing on `todo!()` first.
- [11-28-2026 (09:16:42)] Coverage sweep of the 9 open items against main
  (`docs/plan-sweep-015-045-040-029-005-051-036`). No GAP, so no code changed.
  - STALE, 8 of the 9 `**In-game:**` items of the Tests list: copies of the checks
    `docs/CATALOGUE.md` holds under WLD-55, WLD-56, WLD-58, WLD-59, WLD-64 and WLD-66, where their
    state lives (the glide, co-op, dense area, background avatar and room checks are ticked there;
    none was run in this task).
  - The `SetPlayerGroupVisionType` quest step check had no catalogue copy; it moved there,
    unticked, under WLD-67, and `docs/CHECKLIST.md` counts it under WLD 2.8. The list now names
    the catalogue features per file.
- [11-29-2026] (01:25:00) `docs/proto-v72-recovery-batch-11-29` (WLD-360): the 7.2 client keeps
  `PlayerEyePointStateNotify`'s 13 and 14 with no reader and a field layout that does not follow
  3.4's order, so no static read orders `region_config_id` and `region_group_id` (009, 11-29
  entry). Which is which needs an official notify (`079#eye-point-region-ids`); the 7.2 notify
  keeps leaving both out.
- [11-30-2026] (03:40:00) `VisionLevel::HalfRemote` (code 6, the 7.2 client's
  `VISION_LEVEL_HALF_REMOTE`) on `feat/world-gather-drops-misc`. Its range 400 and grid width 100
  are inferred server-only data (`079#vision-level-grid-widths-and-ranges`).
  `VisionTable::from_rows` still requires the six 3.4 levels; a half remote row the overlay lacks
  takes the inferred spec, so the 7.2.0 pack starts unchanged. Tests
  `half_remote_takes_the_recorded_spec_unless_a_row_names_it`, the radius and code tests extended.
- [11-30-2026] `feat/proto-v72-gaps` (WLD-360): the eye point notify's region config and group ids
  reach the 7.2 client at 13 and 14, an agent guess (009, same date, 079 "Eye point region ids").
  No in-game check: the 7.2 client reads neither.
- [12-03-2026] (02:08:57) `docs/stale-plan-and-blocker-lines`, docs only: the live pack's
  `Server/VisionLevel.json` holds `VISION_LEVEL_LITTLE_REMOTE` at range 160, width 40, the
  seed's `LittleRemote` value, so it is no longer an open agent pick (079 vision entry, WLD-62).
- [12-30-2026] (12:31:00) A changed vision type set re-filters the view in the tick of the change: `refilter_vision_types`
  runs after 046's `update_regions` and takes over from the next `update_sight` ("Group vision types" above). A region
  gives its types and raises `ENTER_REGION` in one pass, so its triggers used to run while nobody saw the group, and a
  packet to the group's viewers went to nobody: the alert that wakes the sleeping machine of group 133301093 after a
  teleport or a login beside it (WLD-207). `a_region_shows_the_group_of_its_vision_type_before_its_triggers_run` seen
  failing first. Not run in the game.
