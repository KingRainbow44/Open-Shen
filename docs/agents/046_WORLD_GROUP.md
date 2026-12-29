# Human - World Group

"mlua, official split"

"One task per world"

"Drain to fixpoint after each handler"

"Own schema, modelled on official"

"World / player / features"

"World first"

---

# Agent - World Group

> **Decision (human answer 2026-11-26): `[game.groups] unlisted_npc_born` is on by default.**
> Superseded 2026-12-14 (human): off by default.
> The `SceneNpcBorn` groups no block lists (75 in scene 3, Madame Ping's 301001007 among them)
> are named at a guessed suite 1 on every scene enter unless an operator switches the key off.
> Their real init suite lives in server-only Lua (079 "Server group, block and scene Lua"), so
> some of these NPCs may stand where the official server would only place them under a quest or
> activity, or at another suite. Expect more NPCs than official, some maybe wrong; a
> `GroupSuiteNotify` per group is what settles each suite. Set the key to `false` to
> get only the groups a block lists.

> **Decision (human answer 2026-12-14): `[game.groups] unlisted_npc_born` is off by default.**
> With it on, the scene enter names 34 `SceneNpcBorn` groups no block lists at suite 1. The 12
> numbered after an activity are now gated by that activity; the other 22 (Lantern Rite NPCs in
> Liyue Harbour such as 133107259-133107263, 133220799, 133209117 and 133209120, 133004094 and
> 133004108, Reina's groups in scenes 47301-47306, some in scenes 10 and 100) stay guesses, and
> none was ever seen notified on live. A server that wants the guess sets the key to `true`.

## Scope

Builds the group half of `crates/open-shen-world-group`: block save units, group load and unload
by player position, dynamic, pattern and replaced groups, suites, the trigger registry and its
evaluation, the full `EventType` list and the group event queue, the Lua call convention on the
world task's `Vm`, variables, script timers and time axes, monster tides, group regions, and group
persistence (dead entities, one-off records, trigger counts, variables, suite index) saved per
dirty block.

Left to other plans: challenges and group-level dungeon conditions, which live in this crate's
`challenge/` module (`047_WORLD_GROUP_CHALLENGE`); what a monster, gadget or NPC is once spawned,
gadget state and its persisted parts (`048_WORLD_GADGET`, `049_WORLD_MONSTER_NPC`); every
`ScriptLib` binding (`053_SCRIPT_LIB`, which calls the API in `api.rs` below); Lua flavour, sandbox,
cache and table extraction (`019_LUA`); positions, AOI cells and entity appear (`039`, `040`); the
block row I/O and save cadence (`029_DBGATE`, `031_GAME_LOGIN_SAVE`); quest-side intents and their
executors (`032_GAME_SEAM`, `058_QUEST_CORE`).

## Depends on

- `019_LUA`: `Vm`, `VmLimits`, `ChunkKey::Group`, `SandboxSpec`, `ConstTable`, `UNKNOWN_CONSTANT`,
  `ContextFields`, `ScriptEvent`, `LuaError`, `GroupScript`, `SuiteScript`, `TriggerScript`,
  `VariableScript`, `RegionScript`, `SceneScript`, `BlockScript`, `BlockGroupEntry`,
  `Replaceable`, `ScriptCache` (`get(path)` takes no `&Lua`), `TableReader`, `ENVS_REGISTRY`
  (`"open_shen.envs"`, mirrored for every kept chunk), `Vm::load_replacements`. `ContextFields`
  and `ScriptEvent` carry ids as `Option<Uid>` and `Option<EntityId>`, which Lua sees as 0 when
  `None`. Field additions requested from 019 (agent): on
  `BlockGroupEntry`, `load_strategy`, `life_cycle`, `weathers`, `activity_id` (from
  `rely_start_world_level_limit_activity_id`), `force_unload_nodelay`, `unload_when_disconnect`,
  `is_ignore_world_level_revise`; on `RegionScript`, `vision_type_list: Vec<u32>` and
  `is_trigger_reload_group: bool`; on `MonsterScript`, `vision_level: Option<u32>` (the script
  override official `MonsterScriptConfig::getVisionLevel` reads first); the Lua key
  is `is_replaceable`, not `replaceable`; the
  monster key is `isOneoff`. Replacement table `Scene/groups_replacement.lua` extracted by
  `Vm::load_replacements` as `Vec<(GroupId, Vec<GroupId>)>`.
- `017_RESOURCES_TABLES`: `ResourcePack`, `GadgetRow.vision_level` (048) and
  `MonsterRow.vision_level` (this plan adds it under 017's rule; 7.2 `visionLevel` as a name
  string, absent meaning Normal, mapped with 040's `VisionLevel::from_name`), for the load mesh;
  `WorldSpawnRow` (049) for overlay groups.
- `020_ECS_CORE`: `Plugin`, `Registrar`, `Phase`, `Event`, `emit`, `SignalQueue`, `Outbox`,
  `Recipient`, `Timers`, `TimerSpec`, `Clock::Game`, `Fired`, `WorldRng`, `WallClock`,
  `GameData`, `WorldOwner`, `PlayerIndex`, and 020's `RegistryRef(pub Arc<Registry>)` (requested
  of 020, F48 of its review) so world code can reach the `PersistRegistry`.
- `021_ECS_PERSIST_MOVE`: `PersistEntry`, `PersistScope::Group`, `PersistScope::WorldOwner`,
  `SaveEnvelope`, `restore_into`, `snapshot`, `needs_save`, `changed_on_root`, `SaveCx`, `LoadCx`.
- `015_SAVE_FORMAT`: `BlockData { format, groups: [GroupData { group_id, parts }] }`: each group
  root of a block is one `SaveEnvelope`, and the game binary maps a block's `(GroupId,
  SaveEnvelope)` pairs to `BlockData` with `encode_block` (`decode_block` on load); 1 tag string
  per part.
- `003_TYPES`: `SceneId`, `BlockId`, `GroupId`, `ConfigId`, `Uid`, `EntityId`, `Vec2`, `Vec3`,
  `UnixMillis`, `Retcode`.
- `039_WORLD_SCENE_CORE`: `SceneRoot { id, kind, owner }` on a scene entity, `InScene { scene,
  id }` and `Transform` on scene entities, `WorldState.owner`, `players_in_scene(&World, Entity)
  -> Vec<Uid>`, `spawn_entities` and `despawn_entities` with 039's `SpawnSpec`, `SpawnId`,
  `VisionContext`, `AuthorityRule`, `EntityKind`; events `EnteredScene`, `LevelTagChanged`.
- `040_WORLD_SCENE_AOI`: `VisionLevel` (with `VisionLevel::ALL`), `VisionTable`, `VisionSpec`,
  `Cell`, `Visibility`, `viewers_of(&World, Entity) -> Vec<Uid>`, `LoadAnchor`, `update_sight`,
  `PlayerView`, `ViewHooks`, `GroupVisionType`, `GroupVisionTypes`, `add_region_group_vision_types`,
  `del_region_group_vision_types`, `PlayerEyePoint`, `eye_point`, `clear_eye_point`.
- `030_GAME_RUNTIME`: inserts `ScriptInputs` (below) from the shared `ScriptCache` and the
  `[game.lua]` `VmLimits` into every world before any `init_world` (its `WorldPreset`).
- `041_WORLD_SCENE_ENTER`: `ScenePresence { scene, .. }` on players, `in_own_main_world`, event
  `SceneEnterDone`.
- `042_WORLD_COMBAT_PROPS`: nothing at load; `049` uses its level formula.
- `047_WORLD_GROUP_CHALLENGE`: `challenge::on_trigger_fired`, `challenge::can_unload`,
  `challenge::on_group_exit_player_view`, `ChallengeRecords` (same crate).
- Crates: `mlua` through `open_shen_lua::mlua`, `bevy_ecs` (workspace), `thiserror`, `tracing`.

## Design

### Module layout

```
crates/open-shen-world-group/src/
  lib.rs          PLUGIN, init_world (VmInstallers, constants, resources)
  consts.rs       EventType, RegionShape, GroupKillPolicy, constant tables for the sandbox
  event.rs        GroupEvent, GroupTarget, raise, dispatch, GroupDispatch (private signal),
                  PlayerEnteredRegion, RegionMove
  vm.rs           ScriptInputs, ScriptVm, CurrentCall, VmInstallers, ensure_vm, call_condition,
                  call_action, run_lua_call, context building, error throttle
  ability.rs      the ServerLuaTriggerEvent executor (045's table)
  scripts.rs      SceneScripts: per scene block list, group entries, load mesh, replacements
  group.rs        Group, GroupKey, GroupIndex, GroupLife, Handling, FromGroup, GroupMembers
  load.rs         GroupReload, reload on eye coordinate change, validity, vision type gate,
                  load_group, unload_group, residual timers
  suite.rs        SuiteState, RefreshRequest, refresh, set_suite, extra suites, go_to_suite
  spawn.rs        SpawnSpec, MemberBuilders, spawn_member, spawn_member_with_values,
                  remove_member, kill_member
  trigger.rs      TriggerTable, TriggerSlot, matches_source, evaluate
  variable.rs     Variables, get, set, change
  timer.rs        ScriptTimers, TimeAxes, create_timer, cancel_timer, time axis calls
  tide.rs         MonsterTides, MonsterTide, start_tide, on_tide_member_died
  region.rs       ScriptRegion, RegionMembers, update_regions (tick system)
  dynamic.rs      DynamicGroups, register, unregister, daily task groups, pattern groups,
                  replacement
  records.rs      GroupRecords (dead, one-off, gather refresh, trigger counts), DeathKind,
                  group_cleared
  persist.rs      GROUP_STATE, SCENE_GROUPS, BlockStore, BlockState, collect_dirty_blocks,
                  GroupSeeds, snapshot_groups, load_instance_groups
  api.rs          the functions 053 and 032 call, re-exported at crate root
  error.rs        GroupError
  challenge/      047
```

### Constants and `EventType`

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u32)]
pub enum EventType { None = 0, AnyMonsterDie = 1, /* ... one variant per row below ... */ }
impl EventType {
    pub const fn code(self) -> u32;
    pub fn from_code(code: i64) -> Option<Self>;
    pub const fn lua_name(self) -> &'static str;   // "EVENT_ANY_MONSTER_DIE"
}
pub const EVENT_TYPE: ConstTable;      // built from EventType::ALL
pub const REGION_SHAPE: ConstTable;    // NONE 0, SPHERE 1, CUBIC 2, CYLINDER 3, POLYGON 4
pub const GROUP_KILL_POLICY: ConstTable;
pub const ENTITY_TYPE: ConstTable;     // NONE 0, AVATAR 1, MONSTER 2, NPC 3, GADGET 4, REGION 5, ..
/// Built from 040's `VisionLevel::ALL` and `VisionLevel::from_name`; no second enum here.
pub const VISION_LEVEL_TYPE: ConstTable;
pub const QUEST_STATE: ConstTable;     // NONE 0, UNSTARTED 1, UNFINISHED 2, FINISHED 3, FAILED 4
pub const ELEMENT_TYPE: ConstTable;    // None 0 .. Ice 5, Wind 7, Rock 8; official binds no 6
pub const SEAL_BATTLE_TYPE: ConstTable;                // KEEP_ALIVE 0, KILL_MONSTER 1, ..
pub const MULTISTAGE_PLAY_TYPE: ConstTable;            // seven of proto's eleven, ..
pub const MULTISTAGE: ConstTable;                      // data::MultistageStageType, 13 names
pub const GALLERY_PROGRESS_SCORE_UI_TYPE: ConstTable;  // NONE 0 .. TREASURE 5
pub const GALLERY_PROGRESS_SCORE_TYPE: ConstTable;     // NONE and NO_DEGRADE both 1, as official
pub const EXHIBITION_PLAY_TYPE: ConstTable;            // Challenge 0, Gallery 1
pub const SANDBOX_TABLES: &[ConstTable];   // this crate's tables; 048 adds GadgetState etc.
```

Every global constant table a 7.2 pack script reads is installed: these from official 3.4
`ScriptLibBase::registerLib`, values from the `data::` name maps
(`CommonScriptConfig.gen.cpp`, `ConfigQuestType.cpp`) and the 3.4 protos, as plain literals
(world-group does not depend on player-quest). Without `QuestState` every
`GetQuestState(...) == QuestState.UNFINISHED` condition raised on a nil global, so prologue
group 133003901's `ENTER_REGION_84` (TriggerExcel 1053) never fired and 35100 never finished.
`ElementType` 5 is an unnamed string pointer in the 3.4 decompile; it is bound as `Ice`, the
name 017's `ElementType` and the 7.2 scripts give code 5. `KeepRotType` is 053's
(`fns/client.rs`), `GadgetState`, `GadgetBornType`, `RouteType` and `RouteRecordMode` are
048's. Official binds more tables no 7.2 script reads (`StrikeType`, `GadgetType`,
`ClimateType`, ...); they are not installed. Tests: the pinned values in `consts.rs`, 053's
`QuestState` against player-quest's codes, and two pack tests in
`src/open-shen-game/tests/pack.rs`: `walking_up_to_paimon_finishes_35100` (region 84 entered
with 35100 accepted past the gate) and `every_global_table_the_pack_scripts_read_is_installed`
(a token sweep of every script; the tables `Common/` modules read from their including group,
and `DFAGConfig`, which its one module comments out, are listed as script-side). 35101 starting
after 35100 is not asserted: its accept honours the gate, and main 351 is blocked on the
`LockPoint` exec player-quest does not build yet.

Values are the official 3.4 `data::EventType` map. Every one of the 81 names used by the 7.1-era
scripts in AstaPS-Resource is in it (checked), so no 7.x value is guessed. A trigger whose
`event` is not a known code is kept, logged once at `warn!`, and never matches.

Every event, its code and who raises it (a crate raises through `raise`; the seam row comes in
through 032 intents executed by `api.rs`):

- world-group, this plan: `GROUP_LOAD` 29, `GROUP_WILL_UNLOAD` 30, `GROUP_WILL_REFRESH` 31,
  `GROUP_REFRESH` 32, `VARIABLE_CHANGE` 3, `TIMER_EVENT` 15, `TIME_AXIS_PASS` 72,
  `MONSTER_TIDE_OVER` 35, `MONSTER_TIDE_CREATE` 36, `MONSTER_TIDE_DIE` 37, `POOL_MONSTER_TIDE_OVER`
  66, `POOL_MONSTER_TIDE_CREATE` 67, `POOL_MONSTER_TIDE_DIE` 68, `ENTER_REGION` 4, `LEAVE_REGION` 5,
  `CLIENT_EXECUTE` 10, `LUA_NOTIFY` 106, `DEATH_ZONE_OBSERVE` 118 (`DeathZoneObserveNotify`: param1 the
  lens's config id, param2 that of the member it saw, param3 their group's id).
- world-group, 047: `CHALLENGE_SUCCESS` 16, `CHALLENGE_FAIL` 17, `CHALLENGE_PAUSE` 95.
- world-gadget, 048: `ANY_GADGET_DIE` 2, `GADGET_CREATE` 6, `GADGET_STATE_CHANGE` 7, `SELECT_OPTION`
  9, `GATHER` 20, `AVATAR_NEAR_PLATFORM` 25, `PLATFORM_REACH_POINT` 26, `SPECIFIC_GADGET_HP_CHANGE`
  34, `BLOSSOM_CHEST_DIE` 40, `GADGET_LUA_NOTIFY` 44, `GENERAL_REWARD_DIE` 53,
  `GENERAL_REWARD_TAKEN` 61, `PLATFORM_REACH_ARRAYPOINT` 62, `GADGETTALK_DONE` 74,
  `ACTIVITY_INTERACT_GADGET` 94, `MICHIAE_INTERACT` 104, `SELECT_UIINTERACT` 105,
  `ECHO_SHELL_INTERACT` 116, `PLATFORM_ARRIVAL` 2701.
- world-gadget, 049: `ANY_MONSTER_DIE` 1, `ANY_MONSTER_LIVE` 11, `SPECIFIC_MONSTER_HP_CHANGE` 12,
  `MONSTER_BATTLE` 22, `MONSTER_DIE_BEFORE_LEAVE_SCENE` 55, `ANY_MONSTER_CAPTURE` 93,
  `ANY_MONSTER_CAPTURE_AND_DISAPPEAR` 103.
- world-scene, 039 to 041: `CUTSCENE_END` 24, `UNLOCK_TRANS_POINT` 27, `SET_GAME_TIME` 75,
  `LEVEL_TAG_CHANGE` 96, `OBSERVATION_POINT_NOTIFY` 114,
  `DEATH_ZONE_STATUS_CHANGE` 119.
- world-combat, 043: `AVATAR_DIE` 77.
- world-dungeon, 050: `DUNGEON_SETTLE` 8, `DUNGEON_BROADCAST_ONTIMER` 14, `DUNGEON_REWARD_GET` 33,
  `DUNGEON_REVIVE` 58, `DUNGEON_ALL_AVATAR_DIE` 60, `DUNGEON_AVATAR_SLIP_DIE` 69,
  `FLEUR_FAIR_DUNGEON_ALL_PLAYER_ENTER` 73, `CUSTOM_DUNGEON_START` 97 to
  `CUSTOM_DUNGEON_OFFICIAL_RESTART` 102, `CHAR_AMUSEMENT_DUNGEON_ALL_PLAYER_ENTER` 3201.
- world-play, 051: `SEAL_BATTLE_BEGIN` 18, `SEAL_BATTLE_END` 19, `SEALAMP_PHASE_CHANGE` 38,
  `BLOSSOM_PROGRESS_FINISH` 39, `GADGET_PLAY_START` 41, `GADGET_PLAY_START_CD` 42,
  `GADGET_PLAY_STOP` 43, `MP_PLAY_PREPARE` 45, `MP_PLAY_BATTLE` 46, `MP_PLAY_PREPARE_INTERRUPT` 47,
  `SELECT_DIFFICULTY` 48, `SCENE_MP_PLAY_BATTLE_STATE` 49, `SCENE_MP_PLAY_BATTLE_STAGE_CHANGE` 50,
  `SCENE_MP_PLAY_BATTLE_RESULT` 51, `SEAL_BATTLE_PROGRESS_DECREASE` 52,
  `SCENE_MP_PLAY_BATTLE_INTERRUPT` 54, `SCENE_MP_PLAY_OPEN` 56, `SCENE_MP_PLAY_ALL_AVATAR_DIE` 59,
  `SCENE_MULTISTAGE_PLAY_STAGE_END` 63, `SCENE_MULTISTAGE_PLAY_END_STAGE_REQ` 64,
  `MECHANICUS_PICKED_CARD` 65, `GALLERY_START` 70, `GALLERY_STOP` 71, `HIDE_AND_SEEK_PLAYER_QUIT`
  76, `SCENE_MULTISTAGE_PLAY_STAGE_START` 78, `GALLERY_PROGRESS_PASS` 79, `GALLERY_PROGRESS_EMPTY`
  80, `GALLERY_PROGRESS_FULL` 81, `HUNTING_FINISH_FINAL` 82, `LUNA_RITE_SACRIFICE` 84,
  `SUMO_SWITCH_TEAM_EVENT` 85, `FISHING_START` 86 to `FISHING_TIMEOUT_FLEE` 89,
  `ROGUE_CELL_STATE_CHANGE` 90 to `ROGUE_CELL_FINISH_SELECT_CARD` 92, `PHOTO_FINISH` 107,
  `IRODORI_MASTER_READY` 108, `ROGUE_START_FIGHT` 109 to `ROGUE_OPEN_ACCESS` 112,
  `GALLERY_PLAYER_LEAVE_SCENE` 120, `PLAYER_BACK_GALLERY_REVIVE_POINT` 2800,
  `GALLERY_CANNOT_START_AFTER_COUNTDOWN` 2801, `TRAINING_FUNGUS_SELECT_DONE` 3202,
  `GALLERY_PRE_START` 3300.
- player and feature side through the seam (032 `NotifyGroupLua`):
  `CITY_LEVELUP_UNLOCK_DUNGEON_ENTRY` 13, `QUEST_FINISH` 21, `CITY_LEVELUP` 23, `QUEST_START` 28,
  `OFFERING_LEVELUP` 57, `USE_WIDGET_TOY_FOX_CAMERA` 83, `GADGET_GIVING_FINISHED` 113,
  `GADGET_GIVING_TAKEBACK` 115, `ARANARA_COLLECTION_COLLECTED` 117, `CUSTOM_GADGET_SLOT_MAP_CHANGED`
  3000, `GRAVEN_PHOTO_REFRESH_GROUP` 3001, `GADGET_CHAIN_LEVEL_CHANGE` 3101,
  `GCG_TAVERN_SCENE_REFRESH` 3200.
- nobody: `NONE` 0.

M2 needs only the world-group, 048 and 049 rows plus `ENTER_REGION` and `QUEST_*`; a row whose
raiser is not built yet simply never fires.

### Groups as entities

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GroupKey { pub scene: Entity, pub group: GroupId }

#[derive(Component)]
pub struct Group {
    pub key: GroupKey,
    pub scene_id: SceneId,
    pub scene_kind: SceneKind,   // outlives SceneRoot, so an orphan still knows its store
    pub block: BlockId,
    pub script: Arc<GroupScript>,
    pub entry: BlockGroupEntry,
    pub life: GroupLife,
    pub handling: Handling,
    pub origin: GroupOrigin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupLife { Active, Unloading }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handling { Running, Muted }   // Muted drops events raised during a suite clean

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Overlay is 049's `WorldSpawns` group; Pattern is official `createPatternGroup`'s.
pub enum GroupOrigin { Block, Dynamic, Overlay, Pattern { pattern_id: u32, parent_quest: u32 } }

#[derive(Resource, Default)]
pub struct GroupIndex(HashMap<GroupKey, Entity>);   // kept by on_insert/on_discard hooks
/// Pattern groups by scene and generated id: a namespace of their own, as official
/// `pattern_group_map_`; the same hooks keep it, with each scene's last generated id.
pub struct PatternGroupIndex { groups: HashMap<GroupKey, Entity>, last_id: HashMap<Entity, u32> }

/// Players viewing at least one member (official `Group::getViewingPlayerUids`).
#[derive(Component, Default)]
pub struct GroupViewers(BTreeMap<Uid, u32>);   // uid -> members in that player's view

/// On every monster, gadget, NPC and region a group spawned.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
#[component(immutable)]
pub struct FromGroup { pub group: Entity, pub group_id: GroupId, pub config_id: ConfigId,
                      pub kind: MemberKind }   // kind: a death reported after despawn records

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum MemberKind { Monster, Gadget, Npc, Region }

#[derive(Component, Default)]
pub struct GroupMembers(BTreeMap<(MemberKind, ConfigId), Entity>);
impl GroupMembers {
    pub fn get(&self, kind: MemberKind, config: ConfigId) -> Option<Entity>;
    pub fn of_kind(&self, kind: MemberKind) -> impl Iterator<Item = (ConfigId, Entity)> + '_;
}
```

A group entity carries `Group`, `SuiteState`, `TriggerTable`, `Variables`, `GroupRecords`,
`GroupMembers`, `GroupViewers`, `MonsterTides` and `ChallengeSlots` (047); its scene is
`Group.key.scene` (it is not a scene entity, so it carries no `InScene`). `init_world` registers 040
`ViewHooks` that count, per player, the members with `FromGroup` entering and leaving that player's
view; when a count drops to zero the uid leaves `GroupViewers` and
`challenge::on_group_exit_player_view(world, group, uid, remaining)` runs (official
`Group::onExitPlayerView`). It is a persistence root of scope `Group` (021). Members are not
`ChildOf` the group: scene membership is world-scene's, and members are despawned explicitly by
`remove_member` (agent: `ChildOf` would also pull members into 021's object walk). Its 039
`InfoHooks::leaving` hook takes any member leaving its scene off `GroupMembers` and records it
dead through `record_deleted` (official `Scene::delEntity` calls `Group::delEntity` for every
leaving entity, which runs `addDeletedEntityRecord`), so a member that leaves with something else,
such as a summon without HP going with its summoner (049), is not left listed and stays dead until
a refresh. An unload, a suite change and the other `remove_member` paths take the entry off first,
so the hook records nothing for them; official's unload saves the group before its members leave,
so their records die with it.

### Block and scene scripts

```rust
#[derive(Resource)]
pub struct SceneScripts(pub Arc<HashMap<SceneId, Arc<SceneGroups>>>);   // from load_scene_scripts

pub struct SceneGroups {
    pub scene: SceneScript,
    pub entries: HashMap<GroupId, (BlockId, BlockGroupEntry)>,
    pub load_mesh: GroupLoadMesh,
    pub replaces: HashMap<GroupId, Vec<GroupId>>,      // from groups_replacement.lua
    pub missing_blocks: Vec<BlockId>,                   // listed, but no script in the pack
}
// A reload walks `replaces` from the active replacers to find what they hide.

/// Official `static_group_load_mesh_vec`: levels Normal to Super, each cell lists the groups
/// to load while a player's eye is in it.
pub struct GroupLoadMesh {
    origin: Vec2,                                   // official `grid_map_begin_pos`
    size: Vec2,                                     // official `grid_map_size`
    widths: [u32; 4],
    cells: [HashMap<Cell, Vec<GroupId>>; 4],
}

impl GroupLoadMesh {
    /// Official `rewriteGridMapBeginPosAndSize`, `initStaticGroupLoadMesh`, `calGroupLoadGrid`.
    /// Row levels come as `MemberLevels` (agent: the mesh needs only them, not the whole pack);
    /// Overlay groups take no input here: 049 builds their own mesh with this function.
    pub fn build(scene: &SceneScript, groups: &[(BlockGroupEntry, Arc<GroupScript>)],
                 levels: &MemberLevels, table: &VisionTable, config: &GroupLoadConfig) -> Self;
    /// Official `getCoordinate`: (pos - origin) / width, truncated toward zero; `mesh` is the
    /// index into the four meshes (agent: Nearby and SuperNearby have no mesh to name).
    pub fn coordinate(&self, mesh: usize, pos: Vec2) -> Cell;
    /// Official `getLoadGroupIdVecFromPos`; may repeat an id across levels.
    pub fn groups_at(&self, pos: Vec2) -> Vec<GroupId>;
    /// Official `isCoordinateChanged`: Normal and LittleRemote coordinates only.
    pub fn coordinate_changed(&self, last: Vec2, new: Vec2) -> bool;
}
```

```rust
/// The game builds these from the pack's `MonsterExcelConfigData` and `GadgetExcelConfigData`.
#[derive(Clone, Debug, Default)]
pub struct MemberLevels { pub monsters: HashMap<MonsterId, RowLevel>,
                          pub gadgets: HashMap<GadgetId, RowLevel> }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowLevel { Level(VisionLevel), HalfRemote }
/// 030 calls it with the startup `Vm` and inserts the result into the world preset.
pub fn load_scene_scripts(vm: &mut Vm, scenes: &[SceneId], levels: &MemberLevels,
    table: &VisionTable, config: &GroupLoadConfig) -> SceneScripts;
```

The startup `Vm` (019) loads every scene and block script once per process into an
`Arc<SceneGroups>` cache in the game server; `init_world` clones the handle map into the world.
A listed block the pack has no script for is kept in `missing_blocks`: the load logs it at debug,
then one `WARN` per boot with the count and the first scenes (the 7.2 pack lacks many, 079 "Server
group, block and scene Lua"), and `load_around_anchors` warns once when a player enters such a
scene. A block that fails to compile or extract still logs its `ERROR`.
The load mesh is built once with it, as the official server builds it at config load:

- Origin and size (official `rewriteGridMapBeginPosAndSize`, unit 1000 m): on each axis the
  origin is `vision_anchor + trunc((begin_pos - vision_anchor) / 1000) * 1000`, minus 1000 when
  that lands above `begin_pos`; the size is the scene's `size` plus `begin_pos - origin`. A level
  has `ceil(size / width)` cells per axis (official `createMesh`); cells outside it are skipped,
  as `Mesh::getGrid` and `findGrid` return nothing there.
- Levels: only the first four, Normal, LittleRemote, Remote and Super, get a mesh; each takes its
  cell width from 040's `VisionTable` (official `findGridWidth`). Nearby and SuperNearby have none.
- A group goes into the mesh of its `max_vision_range_level`, which official starts at Normal and
  raises only for a pool monster whose level sees farther (`GroupScriptConfig::rewriteGroup`). 019
  reads scene 3's pool file (`Vm::load_monster_pools`) but not a group's own `monster_pools`
  list, which `rewriteGroup` walks, so no group is raised for its pool monsters yet.
- Cells a group fills, each a square reaching `r` cells either side of a coordinate in its
  mesh, the id appended once per cell (official `fillGroupToLoadMesh`), in this order:
  - the group's own `pos`, `r = 1`;
  - each monster, `r = load_range(member level) + 1`;
  - each NPC, `r = load_range(Normal) + 1`;
  - each gadget, `r = load_range(member level) + 1`;
  - each region, the cells from `pos - half extent - 1 m` to `pos + half extent + 1 m`, `r = 1`;
    the half extent is half the cubic size, the sphere or cylinder radius, or half the polygon's
    bounding box.
- Overlay groups (018's `Server/WorldSpawns` entries of blocks whose script is missing, as 017's
  `WorldSpawnRow`) fill a mesh of their own the same way, built by 049's `overlay_groups` with
  this function over each entry's built script: the entry's `pos`, then each monster or gadget
  spawn at its row's level (agent: the row's level picks the mesh, as for any member, where this
  text first named the Normal mesh alone).
- A member level is the script's `vision_level` when set, else the `MonsterRow` or `GadgetRow`
  `vision_level` (official `getVisionLevel`; a 7.2 row without `visionLevel` is Normal). A gadget
  row naming `VISION_LEVEL_HALF_REMOTE` (64 rows in 7.2), a level 040's `VisionLevel` lacks, takes
  `GroupLoadConfig::half_remote_level` until the level is recovered (Tasks), and the first one
  logs once at `warn!`. Its default is Normal (agent), the level a row without `visionLevel` reads
  as, so the unknown level behaves as unset rather than as a guessed range. A monster
  or gadget whose row is missing ends the fill there, so the members after it add no cells, as
  official. The game fills the monster rows from `MonsterExcelConfigData` (049).
- `load_range(level)` is that level's `range_m` over the width of the group's mesh, in integer
  division (official `getGridLoadRange` applies `ceil` after the division, so it rounds down),
  never below 1.
- `groups_at(pos)` looks up one cell in each of the four meshes and concatenates their lists.

### Loading and unloading (`load.rs`)

```rust
#[derive(Resource, Clone, Copy, Debug)]
pub struct GroupLoadConfig {
    pub unload_delay: Duration,        // default 10 s (agent)
    pub max_unloads_per_pass: u32,     // default 50 (agent)
    pub pass_every: Duration,          // default 1 s (agent)
    /// Stands in for `VISION_LEVEL_HALF_REMOTE` until recovered; default Normal (agent).
    pub half_remote_level: VisionLevel,
    /// Unlisted `SceneNpcBorn` groups at a guessed suite 1 on scene enter; default off (human).
    pub unlisted_npc_born: bool,
}

pub fn load_group(world: &mut World, scene: Entity, group: GroupId, origin: GroupOrigin)
    -> Result<Entity, GroupError>;
pub fn unload_group(world: &mut World, group: Entity, reason: UnloadReason) -> bool;
/// Tick system, Phase::World, `.after(update_sight)`.
pub fn load_around_anchors(world: &mut World);
/// Tick system, Phase::World; the periodic unload pass.
pub fn update_group_loading(world: &mut World);

/// Official `last_reload_pos_map_` and `is_need_reload_group_`, per scene entity.
#[derive(Resource, Default)]
pub struct GroupReload(HashMap<Entity, SceneReload>);
#[derive(Default)]
pub struct SceneReload { pub last_pos: BTreeMap<Uid, Vec2>, pub requested: bool,
                         pub wanted: BTreeSet<GroupId>,
                         pub unload_at: BTreeMap<GroupId, UnixMillis> }   // deadlines

/// No `SceneClosed`: a despawned scene's groups are dropped without an unload (below).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnloadReason { OutOfRange, Replaced, Unregistered, Dead, Reloaded, Gm }
```

Loading follows 040's `LoadAnchor`, which 041 sets at `SceneInitFinishReq`, so groups load before
the MEET batch of `EnterSceneDoneReq`. The reload check runs on every eye move, as official
`onPlayerEyePosChange` does (human). For that 040 must rewrite `LoadAnchor.pos` on every eye
position change (each tick the current avatar's `Transform` or the eye point moved), not only when
one of its own sight cells changes (reported to 040's owner); the load mesh's cells start at the
anchor-snapped origin, not at 040's `begin_pos`, so 040's cell changes cannot stand in for it.

1. `load_around_anchors` runs on `Changed<LoadAnchor>` (official `onPlayerEyePosChange`), so once
   per moved eye per tick: the scene reloads when the player has no `last_pos` yet, when
   `load_mesh.coordinate_changed(last, new)` holds, or when the scene's `requested` flag is set
   (official `getIsNeedReloadGroup`). A reload stores the new position as the player's
   `last_pos`, otherwise nothing happens: one comparison of two coordinates per move.
   `RemovedComponents<LoadAnchor>` drops the player's `last_pos` and reloads its scene.
2. A reload (official `GroupsReplacementMgr::doReload`) clears `requested` and computes wanted =
   the union over every `last_pos` of the scene of `load_mesh.groups_at(pos)`, filtered by
   `is_valid` (official `getLoadGroupsWithinSight`), and stores it as the scene's `wanted`. Wanted
   groups not in `GroupIndex` load, in ascending group id.
3. `update_group_loading` runs every `pass_every`: any loaded group not in the scene's `wanted`,
   dynamic ones included (official `unloadInvalidGroups` exempts only groups in its
   `find_group_count_map_`, and an out-of-range registered group is not in `wanted`), gets an
   unload deadline `now + unload_delay` (`force_unload_nodelay` means now); wanted again clears
   it. Due groups unload while `can_unload` holds, at most
   `max_unloads_per_pass` per pass; the rest wait for the next pass. `can_unload` is official
   `Group::canUnload`: always for a group the world's mode shuts out, else never while one of the
   group's script timers runs (time axes do not count) or a `GroupLoadHooks::unload_holds` hook
   says so.

`requested` is set when an avatar enters a region whose script sets `is_trigger_reload_group`
(official `Region::tryReloadGroupOnNextPlayerMove`, called from `Region::addEntity`), so the scene
reloads on that player's next eye move even inside the same cells. A change to a player's
vision type set reloads nothing by itself (official `setGroupVisionTypeSet` refreshes entity sight
only): a vision-gated group loads or goes at the next reload. The two official server switches
that turn these off, `is_forbid_special_vision_type_control_group_load` and
`is_forbid_special_region_trigger_group_load`, default to false and are not ported.

`is_valid(group)` (official `SceneBlockGroupComp::isGroupValid`), first failure wins:

1. An entry exists in `SceneGroups.entries`, and the scene owner's player exists (official
   `Scene::getOwnPlayer`: its entity is in `PlayerIndex`; a held, disconnected owner still is).
2. Not in the scene's dead set (`SetGroupDead`, kept by `SCENE_GROUPS`).
3. `load_strategy` (official `isGroupLoadStrategyValid`, also checked by `findGroup`):
   `GROUP_LOAD_SINGLE` (1) fails while `WorldState.mode` is `Multi`, `GROUP_LOAD_MULTI` (2)
   while it is `Single`; no strategy or 0 always passes.
4. A `dynamic_load` group is valid exactly while `DynamicGroups` holds it, and the rules below are
   skipped (official `isGroupValid` returns there).
5. A `life_cycle` window contains the scene's game hour, `from <= hour < to` with no wrap
   (official).
6. `weathers`, when set, contains the climate at the group's `pos` (official
   `Scene::findWeatherByPosition`: the climate of the weather area there, 0 with none), from
   039's `climate_at` with the Normal load mesh cell holding `pos`
   (`GroupLoadMesh::normal_cell`, none outside the mesh, which is climate 0). Re-checked at each
   reload like the other rules: official reloads nothing on a weather change.
7. Vision type gate (official `isGroupVisionTypeValid`): a group with `is_load_by_vision_type`
   loads only when `vision_type` is 0 or some player in the scene holds it in 040's final
   `GroupVisionTypes` set (official `Scene::isGroupVisionTypeValidInScene`). Other groups pass.
   A scene without players passes nothing, type 0 included.
8. Activity conds (official `cond_mmap`, filled by `NewActivityExcelConfigMgr::rewriteGroupAction`
   from each cond's meet exec only): a group a `FORBID_GROUP` meet exec names fails while one of
   those conds is met for the scene owner (official `isActivityCondMeet`: some activity holding
   the cond is opening and has it met). Official checks the forbid entries before the
   `ACTIVE_GROUP` ones and falls back to `activity_id == 0`, and 3.4 loads every block group with
   `activity_id` 0 (`loadAllSceneScript` passes 0), so `ACTIVE_GROUP` never changes the verdict
   and is not read. Official keeps one check set per cond across both kinds, so a group named
   again in the same cond's meet execs is a config error and only its first mention counts.
   `rely_start_world_level_limit_activity_id` (`BlockGroupEntry::activity_id`) is not a load
   rule: official reads it only for the monsters' world level limit (049). Dropping it matters
   only for a group without `dynamic_load`, as rule 4 returns before this one; the 7.2 pack's
   carriers all have `dynamic_load`. Built: `ActivityGroupGate { forbidding: HashMap<GroupId,
   Vec<u32>>, cond_met: fn(&World, Entity, u32) -> bool }` in `load.rs`, filled by
   `forbidding_conds(rows)` and inserted by the game seam when 062 is on; absent, nothing is
   forbidden. Like every rule here it is read at the next reload: official reloads nothing when a
   cond changes.

Replacement is not a validity rule (official `isGroupValid` never reads it): the reload drops a
valid group from `wanted` while an active replacer anywhere in the scene replaces it: a registered
group, or one unregistered and left loaded until out of range, that no other such group replaces
in turn (official `refreshGroupsReplacement`'s `all_replaced_groups_set_` after `adjustByKahns`).
A replacing group still loaded with no registration replaces nothing (`dynamic.rs`). Outside
dungeons every loaded group in that set unloads at the reload, as official `doReload`'s
`forceUnloadGroupBatch`; inside one it stays until out of range.

With 049's `[game.world] world_spawns` switch on, a block whose script is missing from the pack
takes its groups from 018's `Server/WorldSpawns` instead: each entry is a script-less group
(`GroupOrigin::Overlay`), filled from its spawns into the overlay's own load mesh beside the
scene's (built the same way as a scripted group's from its members) and loaded and unloaded by
the same reload rules, whose members are the entry's spawns and which has no triggers or
variables. Off (the default), such a block
stays empty. Built: `OverlayGroups(Arc<HashMap<SceneId, OverlayScene>>)` in `load.rs`, each
`OverlayScene { groups: HashMap<GroupId, OverlayGroup>, load_mesh }` and `OverlayGroup { block,
entry, script }`. The reload adds the overlay mesh's groups to its candidates; validity, the block
save and `load_group` read an overlay entry when the scene has no scripted one of that id, and the
load takes the built script, never the `Vm`. The built script holds every spawn in one suite 1
(agent: so the dead records and suite pick work as for a scripted group). The resource is present
only with the switch on, built and inserted by the game (`preset.rs`, `lib.rs`), which asks for
`Area::WorldSpawns` only then. `find_or_load_group` finds an overlay group as a scripted one. An
entry's `refresh_id` is its row's optional `refreshId` (049); without it a killed overlay
monster never comes back, since only a refresh clears the dead records.

`load_group` order (agent, from official `Group::init`):

1. Spawn the group entity with its components; insert into `GroupIndex`.
2. Restore the saved envelope with `restore_into(.., PersistScope::Group, ..)`: from the scene's
   `InstanceSeeds` in a dungeon or home scene, else from `BlockStore` (Persistence).
3. Suite pick (official `findInitSuiteIndex`): one-off records older than the entry's
   replaceable version expire, then `GroupLoadHooks::restored` runs; a dynamic group takes its
   registered suite as `target`; when the stored suite is 0, pick by `refresh_suite_index` and
   clear `dead` (a target waits for the next pick: official keeps a stored suite with a target
   until its `refresh_id` expires, and leaves `last_refresh` alone); a stored suite the script no longer has becomes 0
   (official `getSuiteIsBanRefresh` fails, so the pick returns 0); else keep the stored suite.
   When the pick changes the stored suite, run official `cleanBin(this, 0)`: variables back to
   their script values except `no_refresh` ones, the dead and opened-chest records and the saved
   trigger counts cleared, then `GroupLoadHooks::cleaned` (048's gadget parts). Not ported from
   `cleanBin`: the logic-state `sgv_map_` reset and the boss-death records, which have no store
   here, and dropping saved variables the script no longer declares. The `refresh_id` policy
   (official `findInitSuiteIndex` with `isTimeToRefresh`): a stored suite with no target that the
   script lacks or marks `ban_refresh` never expires; otherwise the group is expired when the entry's
   `RefreshPolicyRow` gives a next refresh time after `last_refresh` that is not in the future.
   An expired group picks again as if nothing were stored, sets `last_refresh` to now, and runs
   `cleanBin` even when the pick lands on the same suite (official `Group::init`). A
   `refresh_id` without a row, an empty `time`, and the 7.2-only or unknown types never expire
   (agent). Daily and weekly points count days in `RefreshZone { timezone }` (official
   `TimeUtils::gmtoff`), read as UTC while the resource is absent (agent).
4. Initialise variables missing from the store with their script values.
5. Create the suite (`suite::create`, below), which spawns members and raises their create events.
6. `raise(GROUP_LOAD)` with `param1` 1 when step 3 found the policy expired, else 0 (official
   `is_load_refresh_expire_`; a fresh load of a group with a policy row is expired, its
   `last_refresh` being 0); for a group with NPCs (its script's, or a `SceneNpcBorn` entry of its
   scene naming it, as the 7.1-era Lua lacks some rows), send `GroupSuiteNotify { group_map:
   {id: suite} }` to the scene's players whose `PlayerView` is active (official
   `notifyClientSuite` returns early on an empty `npc_config_map`). A player still entering gets
   every loaded NPC group at once on 041's `SceneEnterDone`: one `GroupSuiteNotify`, sent even
   when its map is empty (official `notifyGroupSuiteToClient` in `Player::enterSceneDone` skips
   groups without NPCs the same way).

`unload_group`:

1. If `life` is already `Unloading`, return false. Set `Unloading`; handle `GROUP_WILL_UNLOAD`
   synchronously (below); stop the group's timers and time axes.
2. Push the private signal `FinishUnload(group)`, so events already queued for the group run
   first. Its subscriber snapshots the group (Persistence), removes every member without die
   events, sends `GroupUnloadNotify { group_list }` to the scene's players when the script has
   NPCs (official `forceUnloadGroup` checks `npc_config_map`), despawns the group, and unloads its
   chunk only when no other scene holds that group id (agent: `ChunkKey::Group` is keyed by the
   id alone, so a retried dungeon shares the chunk with the old scene's copy).
3. Then it reloads the scene when the group is still registered dynamic, replaces other groups, or
   is in `wanted` (agent: every check made while it was `Unloading` counted it as loaded, and
   nothing else reruns the reload while the players stand still). `register_dynamic_group` treats
   an `Unloading` group as not loaded.

A scene's groups are dropped from 039's `InfoHooks::despawning`, which world-scene's
`despawn_scene` runs before it despawns the members (after the last player leaves a dungeon or
room): timers cancelled, entity despawned, no will-unload Lua and no notify, and the scene's
`GroupReload` record goes (agent: its members go with the scene). A group of a room scene is
saved into `BlockStore` first, from its `Group.scene_kind`, while its members still exist, as
official saves block scene groups before they go; a dungeon or home group stores nothing, its
seeds go with the scene. A group already `Unloading` is dropped the same way and its queued
`FinishUnload` finds nothing. The unload pass still drops any group whose scene root is gone
without `despawn_scene`, as a backstop.

### The event queue (`event.rs`)

```rust
#[derive(Clone, Debug)]
pub struct GroupEvent { pub kind: EventType, pub target: GroupTarget, pub evt: ScriptEvent }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupTarget {
    Group(Entity),
    /// Every active group of the scene with a trigger for the event, in ascending group id.
    Scene(Entity),
}

pub fn raise(world: &mut World, event: GroupEvent);
/// Runs now unless Lua is running (048's platform reach events).
pub fn raise_now(world: &mut World, event: GroupEvent);
```

The official server keeps a cached event queue per group and processes it at once unless that
group is already running a trigger. Lua cannot nest here (the `Vm` is taken out of the world for
the length of a call), so (agent):

- `raise` drops the event at `trace!` when the target group is `Unloading` or `Muted` (the
  official `stopHandleEvent` window), else pushes the private event `GroupDispatch(event)` onto
  the world's `SignalQueue`. Its subscriber runs `dispatch`. The 020 FIFO gives the official
  "events raised by an action run after it" order. `GroupDispatch` does not count toward 020's
  800-signal settle cap; instead each group handles at most 501 events it has a trigger for per
  settle round and drops the rest with a `warn!` (official `processCachedEvent`: 500 counted after
  each handled event, then the cached queue is cleared). The round stands in for the official loop,
  since a runaway loop never lets the queue drain (agent).
- `GROUP_WILL_UNLOAD` and `GROUP_WILL_REFRESH` run before the step that removes the entities
  their scripts read, as official, when no Lua call is running. A refresh requested from inside
  Lua (a `RefreshGroup` call) runs at once, as official `setSuite`, and only its will-refresh
  event is queued, since Lua calls cannot nest; no 7.2 group script has a `GROUP_WILL_REFRESH`
  trigger (`set_suite` below).
- `evt.event_type` is always `kind.code()`.

### Triggers (`trigger.rs`)

```rust
#[derive(Component, Default)]
pub struct TriggerTable {
    by_event: BTreeMap<EventType, BTreeSet<String>>,   // names in byte order, as official
    slots: HashMap<String, TriggerSlot>,
}

pub struct TriggerSlot {
    pub script: Arc<TriggerScript>,
    pub suites: BTreeSet<u32>,     // suites that hold it; empty means removed
    pub count: u32,                // the live count; saved through GroupRecords
}
// The count lives in the slot; `GroupRecords.trigger_counts` is only the save bridge, read when
// a trigger is added and written when the group is snapshotted.

pub(crate) fn matches_source(kind: EventType, source: &str, evt: &ScriptEvent) -> bool;
pub fn evaluate(world: &mut World, group: Entity, event: &GroupEvent) -> Result<u32, GroupError>;
```

`matches_source` (official `isTriggerEventMatch`, `isRegionEventMatch`):

- `ENTER_REGION` and `LEAVE_REGION`: `""` matches `param2 == 1` (avatar), `"0"` matches any, a
  number matches `param2 ==` that entity type, anything else never matches.
- Every other event: `""` matches; otherwise `source == evt.source_name`.

`evaluate` runs in two phases, like official `internalHandleEvent`:

1. Collect: for each name in `by_event[kind]` in order, skip when the slot is gone, when
   `trigger_count > 0 && count >= trigger_count`, when `forbid_guest` and `evt.uid` is a player not
   in their own world, or when the source does not match. Then run `condition` when present (a
   Lua error is false, logged throttled; the result is Lua truthiness, so `0` is true, as 019's
   `Vm::condition` and the official luabind call both read it). Matching names go into a list.
2. Fire: for each collected name, skip if the slot was removed by an earlier action. Run `action`
   when present. On success (or no action, agent): `count += 1`, call
   `challenge::on_trigger_fired(world, group, &slot, kind)` (047), emit `GroupTriggerFired`. A Lua
   error in the action logs at `warn!` with group and function, does not count, fires nothing. A
   non-zero action result is logged at `debug!` and otherwise ignored.

A `LuaError::Budget` (019's per-call instruction budget ran out, likely an infinite loop) aborts
only the call that ran out: a condition reads as false, an action as failed, as for any Lua error
above. It is logged at `error!` with the power-of-two throttle from `rust.md`, keyed by chunk and
function. The trigger stays enabled, and its next event runs it with a fresh budget.

Return value: number of actions fired (tests).

### The Lua call convention (`vm.rs`)

```rust
/// The game's script inputs: the shared cache and the `[game.lua]` limits (030 inserts it).
#[derive(Resource, Clone)]
pub struct ScriptInputs { pub cache: Arc<ScriptCache>, pub limits: VmLimits }

#[derive(Resource)]
pub struct ScriptVm(pub Vm);

/// The running trigger call; 053's bindings read it instead of the Lua `context` table.
#[derive(Resource, Clone, Debug)]
pub struct CurrentCall {
    pub scene: Entity, pub group: Entity, pub group_id: GroupId, pub uid: Option<Uid>,
    pub owner_uid: Uid, pub source_eid: Option<EntityId>, pub target_eid: Option<EntityId>,
    pub function: Arc<str>,
    /// The trigger whose condition or action runs, official `ScriptContext::trigger_wtr`.
    pub trigger: Arc<str>,
}

/// One installer per script crate, run in registration order on every new `Vm`.
#[derive(Resource, Default)]
pub struct VmInstallers(pub Vec<fn(&mut Vm) -> Result<(), LuaError>>);

/// Builds `ScriptVm` on first use; nested use while a call holds it is `LuaRunning`.
pub(crate) fn ensure_vm(world: &mut World) -> Result<(), GroupError>;

/// One trigger's condition or action: the trigger it belongs to and the Lua function.
#[derive(Clone, Copy)]
pub(crate) struct TriggerCall<'a> { pub trigger: &'a str, pub function: &'a str }

/// Both return `GroupError` (agent: a call also fails on `NoScriptInputs` or `NotAGroup`).
pub(crate) fn call_condition(world: &mut World, group: Entity, target: TriggerCall,
    evt: &ScriptEvent) -> Result<bool, GroupError>;
pub(crate) fn call_action(world: &mut World, group: Entity, target: TriggerCall,
    evt: &ScriptEvent) -> Result<i64, GroupError>;
pub fn lua_running(world: &World) -> bool;   // RunningLua present: a trigger call or run_lua_call
/// A call that is no trigger's (053's gadget controllers): holds `ScriptVm`, marks Lua running.
pub fn run_lua_call<T>(world: &mut World, body: impl FnOnce(&mut Vm, &mut World) -> T)
    -> Result<T, GroupError>;
```

`init_world` inserts an empty `VmInstallers` and no `ScriptVm`. Every script crate's
`init_world`, all registered after this one, pushes its one installer into `VmInstallers` and
runs nothing. The first chunk load or call goes through `ensure_vm`, so every installer has run
before the first chunk loads: it builds `Vm::new(inputs.cache.clone(), &SandboxSpec { constants },
inputs.limits)` from the `ScriptInputs` resource (the `[game.lua]` `VmLimits` of the game config,
019's `Default` when the section is absent), with this crate's tables and 048's, then runs every
`VmInstallers` entry in order (each binds through `Vm::install_global`), reloads the chunks of
every `Active` group, and inserts `ScriptVm`. An installer error (a wiring bug, such as two
crates binding one name) is logged at `error!` and the other installers still run; 053's
double-binding test catches it before a release. Each call inserts `CurrentCall` from the event
and the group, then is
`world.resource_scope::<ScriptVm, _>(|world, mut vm| vm.0.action(&key, f, world, &ctx, evt))`
(`World::resource_scope` checked in the 0.20.1 source), with `key = ChunkKey::Group(group_id)`
and:

```rust
ContextFields {
    uid: evt.uid, owner_uid: Some(world.resource::<WorldOwner>().uid),
    source_entity_id: evt.source_eid, target_entity_id: evt.target_eid, group_id,
}
```

`CurrentCall` is removed after the call on every return path, a panic included: the call body
runs under `catch_unwind`, `CurrentCall` goes, then the panic resumes. An event raised by a
binding during the call is queued (`GroupDispatch` on the `SignalQueue`) and runs after the call
returns.

No VM rebuild after a panic: bevy 0.20.1's `resource_scope` reinserts `ScriptVm` while unwinding
(its `ReinsertGuard`), so the VM is never lost and a panic costs one trigger (030's panic limit
still stops the world after three). `ensure_vm` builds only on first use. A VM use nested in a
running call (`ScriptVm` out on the scope, `CurrentCall` present), such as a binding loading a
group, fails with `GroupError::LuaRunning` instead of building a second VM. A reload asked for
during a call is deferred to the `ReloadScene` signal, whose subscriber reloads directly.

The group's chunk is loaded by `load_group` through `Vm::load_group` and unloaded by the despawn
in `FinishUnload`. 032's `TriggerMatched` intent is not used: trigger bodies run here, and the
script crate only installs functions and executes 045's Lua intents (agent; 032 dropped its
`TriggerMatched` route).

### Suites (`suite.rs`)

```rust
#[derive(Component, Clone, Debug, Default)]
pub struct SuiteState {
    pub main: u32,                    // 1-based, 0 = none
    pub target: u32,                  // consumed once by refresh_suite_index
    pub extra: BTreeSet<u32>,         // AddExtraGroupSuite
}

/// `RandomOf` is 059's `QuestSuite::Random(list)`; it is why neither type is `Copy`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SuiteRef { Next, Index(u32), Random, RandomOf(Vec<u32>) }

#[derive(Clone, Debug)]
pub struct RefreshRequest { pub suite: SuiteRef, pub exclude_current: bool,
                            pub chest_records: ChestRecords }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChestRecords { Keep, Clear }

pub fn refresh(world: &mut World, group: Entity, request: RefreshRequest)
    -> Result<u32, GroupError>;
pub fn set_suite(world: &mut World, group: Entity, suite: u32, chest: ChestRecords)
    -> Result<(), GroupError>;
pub fn add_extra_suite(world: &mut World, group: Entity, suite: u32) -> Result<(), GroupError>;
pub fn remove_extra_suite(world: &mut World, group: Entity, suite: u32) -> Result<(), GroupError>;
pub fn kill_extra_suite(world: &mut World, group: Entity, suite: u32) -> Result<(), GroupError>;
pub fn go_to_suite(world: &mut World, group: Entity, suite: u32) -> Result<(), GroupError>;
pub(crate) fn refresh_suite_index(script: &GroupScript, state: &mut SuiteState,
    exclude: u32, rng: &mut WorldRng) -> u32;   // pure, tested
```

`refresh_suite_index` (official): a non-zero `target` is returned and cleared; `rand_suite` picks
by `rand_weight` among suites other than `exclude` (all of them if that leaves none);
otherwise the current suite when it equals `end_suite`, else `init_config.suite`. `refresh`
takes `Index(n)` as is, and `RandomOf(list)` picks among the listed suites by their
`rand_weight` (agent; an empty or unknown list is `GroupError::NoSuchSuite`).

`refresh` on a non-flow group then applies official `checkBanSuiteLogic`, for every suite ref but
`Random` (official `forceRandomRefresh`, which skips it): leaving a current suite with
`ban_refresh` for a picked suite without it does not happen now. The picked suite becomes
`target`, `last_refresh` moves to now (official stamps it on every `Group::refresh`), and
`refresh` returns the current index with nothing else changed. A later refresh to that same
suite applies it at once; the next load keeps the current suite until the refresh policy
expires, then takes the target (an entry with no `refresh_id` never expires). Any other refresh
clears `target` and runs `set_suite`. `fn defers(script, from, to, target) -> bool` is the pure
check (tested). Inside a Lua call an earlier refresh of the same call has already switched the
suite, as official `setSuite` switches at once. `Random` picks among all
suites, the current one included, as `forceRandomRefresh` passes no exclusion whatever
`exclude_prev` says. Quest 38202's `REFRESH_GROUP_SUITE` back to suite 1 of group 133001249 is the case:
official keeps the opened quest chest's suite 2 and the group's own `GROUP_LOAD` trigger refreshes
to suite 1 on a later load.

`set_suite(group, n)`:

1. `n` must index `script.suites` (`GroupError::NoSuchSuite`).
2. Handle `GROUP_WILL_REFRESH` (queued when called from Lua, below); `handling = Muted`.
3. Clean: records clean per `chest` first (dead lists and gadget parts cleared, one-off records
   kept; chest records kept with `Keep`), so a kept chest's revert reads the cleaned
   `opened_chests`; then every gadget whose config id is in suite `n` stays and is reset to its
   script state by 048's builder hook `revert`, unless the hook refuses (official
   `revertInitState` accepts only `GearComp` and the common `ChestComp`, so any other comp
   refuses: a nonzero interact id, a platform, a script `point_type`, a crucible play, a boss or
   blossom chest, a worktop, seal or coin collector, and every other type with its own comp, while
   a gadget with no comp reverts; or a gadget killed but not yet gone, which official has already
   removed), when it is removed and step 5 builds it again with its `GADGET_CREATE`; every other
   member is removed without die events; every removal here is `RemoveMode::Refresh`, so
   monsters, gadgets and NPCs leave with `VISION_REFRESH` as official `cleanSuite`; triggers of
   the old main and extra suites go; `extra` is emptied; monster tides are cleared (agent: their
   members were just removed); last the `GroupLoadHooks::cleaned` hooks run, as official
   `cleanSuite` ends in `cleanBin` (048's saved parts and pending boss deaths).
4. Variables reset to their script values, except `no_refresh` ones.
5. `handling = Running`; `main = n`; create suite `n`; `last_refresh = now`.
6. `raise(GROUP_REFRESH)`; `GroupSuiteNotify` to viewers.

Called while a Lua call runs, `set_suite` (and `refresh` through it) queues `GROUP_WILL_REFRESH`
and runs steps 3 to 6 at once, as official, so whatever the same call adds after its
`RefreshGroup` (an `AutoMonsterTide`, an extra suite, a variable) outlives the refresh. Spiral
Abyss floor 5's start device refreshes the chamber group to suite 2, then starts its monster tide
in the same action. The will-refresh triggers then run after the refresh (agent: Lua calls
cannot nest).

`create(group, n)` adds, in this order (official `createSuiteInitConfigEntity`): triggers,
monsters, gadgets, regions, NPCs. A member is skipped when its config id is in
`records.oneoff_dead`, or in `records.dead` (killed since the last refresh), or already present.
Entities created by `ScriptLib.CreateMonster` or `CreateGadget` outside any suite and saved as
`persistent` are re-created after the suite (official "create dynamic monster"). For monsters
that is every live monster at save but a pool tide's (official `GroupBin.monster_map`, save
field 12 `persistent_extra`): at load, one outside the main suite and not a dead one-off spawns again after
the suites; `cleanBin` forgets the list. A change to `GroupMembers` dirties the group state, so a
monster created or removed after a periodic save is saved again. A monster's `dropped_hp_percent` is not saved (049).

Extra suites: `add_extra_suite` creates the suite's members and triggers without removing
anything, and forgets that suite's `GroupRecords::dead` first, so a script brings
back what it killed (one-offs stay away); `remove_extra_suite` removes every member and trigger the suite lists, silently,
those another active suite or the main one lists too, and a current-suite member it takes is recorded as dead. The
triggers and regions the main suite lists stay, unless it is the one removed: official takes them, but the waves of
older packs list them and would leave the group deaf. `kill_extra_suite` does the same with `RemoveMode::KillIfAlive` (die events raised, no
drops), which kills monsters and gadgets, those without HP too. Regions and NPCs leave silently in
both, as official gives them a bare vision die. `go_to_suite` is no refresh: it drops
the triggers suite `n` lacks, forgets the deaths of what `n` lists, creates what is missing and moves the index. Members,
variables, challenges and tides stay, and no event is raised. It refuses random groups and the current suite, as official
`goToGroupSuite`. Official refuses groups without an `end_suite` too, but in play the few such groups that call it
(133313079, 133314271) swap all their members, and some 570 groups of older packs do so. They get `set_suite(n, Keep)`
without `GROUP_WILL_REFRESH`, as before.

### Spawning members (`spawn.rs`)

Monster, gadget and NPC kinds live in world-gadget, which depends on this crate, so suites reach
them through builders it registers (agent: the dependency points up and suite order must stay
synchronous, because `GROUP_REFRESH` scripts set states on gadgets the refresh just created).

```rust
/// `entity` is pre-spawned with `FromGroup` so a builder spawns onto it and the
/// `ViewHooks` see `FromGroup` on the first appear.
pub struct SpawnSpec<'a> {
    pub entity: Entity,
    pub scene: Entity, pub group: Entity, pub group_id: GroupId, pub config_id: ConfigId,
    pub level: u32, pub source: SpawnSource<'a>,
    /// The block entry's `vision_type`; 0 when absent.
    pub vision_type: u32,
}
pub enum SpawnSource<'a> {
    Monster(&'a MonsterScript), Gadget(&'a GadgetScript), Npc(&'a NpcScript),
    TideMonster { script: &'a MonsterScript, tide: u32 },
    Region(&'a RegionScript),   // built here, never passed to a builder
}

#[derive(Resource, Clone, Copy)]
pub struct MemberBuilders {
    pub spawn: fn(&mut World, &SpawnSpec) -> Result<Entity, SpawnError>,
    pub revert: fn(&mut World, Entity, &GadgetScript) -> bool,
    pub remove: fn(&mut World, Entity, RemoveMode),
    /// Does `KillIfAlive` kill it? It does a gadget without HP, but never an NPC.
    pub killable: fn(&World, Entity) -> bool,
    pub state: fn(&World, Entity) -> Option<u32>,
    pub set_state: fn(&mut World, Entity, u32),
    /// A monster route's point array and point id at a reach event index (049's route).
    pub arrival_point: fn(&World, Entity, i64) -> Option<(u32, u32)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoveMode { Silent, Refresh, Kill, KillIfAlive }

/// Takes the parts, not a `SpawnSpec`, since it allocates the entity the spec names.
pub fn spawn_member(world: &mut World, scene: Entity, group: Entity, group_id: GroupId,
    level: u32, vision_type: u32, source: SpawnSource) -> Result<Entity, GroupError>;
/// Reads the scene and vision type off the group, seeding `values` before the builder runs.
pub fn spawn_member_with_values(world: &mut World, group: Entity, level: u32,
    source: SpawnSource, values: &BTreeMap<String, f32>) -> Result<Entity, GroupError>;
pub fn remove_member(world: &mut World, member: Entity, mode: RemoveMode);
```

`init_world` inserts no `MemberBuilders`; 048's `init_world` does. Without it (a server built with
no gadget plugin) groups load with triggers and regions only, and one `warn!` is logged. Regions
are built here. `spawn_member` inserts `FromGroup`, records the entity in `GroupMembers`, and the
builder emits the kind's create event (`GADGET_CREATE`, `ANY_MONSTER_LIVE`).
`spawn_member_with_values` (053's global value creates) first puts 044's
`seed_server_global_values` on that entity, so the appear carries the values, as official's create
param `server_global_value_map`. `level` is the script
level; world-level adjustment is the builder's (049). A non-zero `vision_type` is inserted on a
monster's or gadget's placeholder as 040's `GroupVisionType` before the builder places it, so only
players whose vision type set holds it ever see the member (official `Group::createMonster`,
`createGadget` and `createGatherGadget` pass the group's `vision_type` as the create param's
`group_vision_type`; `createNpc` and `createRegion` do not). `RemoveMode::KillIfAlive` (`kill_extra_suite`, 053's
`KillGroupEntity` policy path and monster list, `KillEntityByConfigId`) is a death for a member the
builders' `killable` accepts, a gadget without HP included, and does nothing to any other, which
stays in `GroupMembers`; a region never lives. `Kill` (053's `KillGroupEntity` gadget list) kills
a monster or a gadget with HP; any other leaves with the builder's vision and no death, so no die
event and no dead or one-off record, as official lambda 6 gives a `LIFE_NONE` gadget only
`VISION_DIE`. Official `Group::delEntity` also adds an init-suite monster or gadget to
`deleted_entity_record_map_` on any removal; here 048's `gadget::record_left` records the
member in `GroupRecords::dead`, called by 049's `env_animal::capture` and by 048's `env_animal.rs`
catch, far-away death and escape, and every other removal keeps no record yet.

### Deaths and records (`records.rs`)

```rust
#[derive(Component, Clone, Debug, Default)]
pub struct GroupRecords {
    pub dead: BTreeSet<(MemberKind, ConfigId)>,
    pub oneoff_dead: BTreeMap<(MemberKind, ConfigId), u32>,   // value: replaceable version
    pub opened_chests: BTreeSet<ConfigId>,
    pub gather_refresh: BTreeMap<ConfigId, UnixMillis>,
    pub gather_save_refresh: BTreeMap<GatherSaveType, UnixMillis>, // `group_refresh_time_map_`
    pub trigger_counts: BTreeMap<ConfigId, u32>,
    pub last_refresh: UnixMillis,
    pub revise_level: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeathKind { Killed, Removed }

/// Called after a member died; updates records, tides and challenges. `from` is taken by value
/// (agent): 049's pipeline calls it after the despawn, and `remove_member` has already dropped
/// the member from `GroupMembers` when a `Kill` reaches the builder.
pub fn on_member_died(world: &mut World, member: Entity, from: FromGroup, kind: DeathKind);
```

Rules (agent unless marked official):

- A killed monster or gadget goes into `dead`; with `isOneoff` also into `oneoff_dead` with the
  entry's `is_replaceable.version` (official `del_monster_list` and `GroupProductBin`). A gadget
  017's `ViewpointOneoffs` lists counts as `isOneoff` too, a deviation from official the human
  chose so every viewpoint stays one-off (048 "Viewpoints").
- `dead` and gadget parts clear on a suite refresh; `oneoff_dead` clears only when the block
  entry's replaceable version is newer than the recorded one.
- `Removed` (suite clean, `RemoveEntityByConfigId`) records nothing.
- `record_oneoff_death(world, from)` writes only the one-off record, for 048's script kill of a
  gadget with HP, whose death settles after the action. `spawn_by_config` refuses a config in
  `oneoff_dead` with `GroupError::OneoffDead` (official `createMonster` and `createGadget`).
- After the last monster of the group dies, emit `GroupMonstersCleared` (quest content
  `CLEAR_GROUP_MONSTER`).

### Variables, timers, time axes, tides

```rust
#[derive(Component, Clone, Debug, Default)]
pub struct Variables(BTreeMap<String, i64>);

pub fn variable(world: &World, group: Entity, name: &str) -> Option<i64>;
pub fn set_variable(world: &mut World, group: Entity, name: &str, value: i64)
    -> Result<(), GroupError>;
pub fn change_variable(world: &mut World, group: Entity, name: &str, delta: i64)
    -> Result<i64, GroupError>;
```

Only names declared in `variables` exist (`GroupError::NoSuchVariable`); every write raises
`VARIABLE_CHANGE { source_name: name, param1: new, param2: old }` to the same group, an unchanged
value included, as official `setVariableValue` and `changeVariableValue` (the pack's conditions
guard with `evt.param1 == evt.param2`).
`ScriptLib.CreateGroupVariable` (one use in the pack, post-3.4, recovered from its call site's
comment) declares a name at runtime with `create_variable(world, group, name, value)`: an
existing name is `GroupError::VariableExists`, no event is raised, and the name then lives in
`Variables` like a declared one (saved, never reset by a refresh).

```rust
/// Official `temp_variable_map_`: not saved, gone with the group entity on unload.
#[derive(Component, Debug, Default)]
pub struct TempValues(BTreeMap<String, i32>);

pub fn temp_value(world: &World, group: Entity, name: &str) -> Option<i32>;
pub fn set_temp_value(world: &mut World, group: Entity, name: &str, value: i32)
    -> Result<(), GroupError>;
pub fn change_temp_value(world: &mut World, group: Entity, name: &str, delta: i32)
    -> Result<(), GroupError>;
```

Official `Group::setTempVariableValue` refuses a name declared in `variables`
(`GroupError::TempShadowsVariable`) and creates any other; `changeTempVariableValue` refuses a
name never set (`NoSuchTempValue`) and adds with `SAFE_ADD` on `i32` (saturating). Both raise
`VARIABLE_CHANGE { source_name, param1: new, param2: old }` on every write, an unchanged value
included, and `param2` is 0 for a new name. A refresh keeps them; unloading drops them.

```rust
#[derive(Resource, Default)]
pub struct ScriptTimers { next: u64, slots: HashMap<u64, ScriptTimerSlot> }
/// The slot keeps its 020 `TimerId` to cancel it; an axis carries its points and run state.
pub enum ScriptTimerSlot { Timer { group: Entity, name: String, timer: TimerId },
                           Axis(TimeAxis) }

pub fn create_timer(world: &mut World, group: Entity, name: &str, delay: Duration)
    -> Result<(), GroupError>;
pub fn cancel_timer(world: &mut World, group: Entity, name: &str) -> bool;
pub fn init_time_axis(world: &mut World, group: Entity, name: &str, points_ms: &[u32],
    repeat: AxisRepeat) -> Result<(), GroupError>;
pub fn end_time_axis(world: &mut World, group: Entity, name: &str) -> bool;
pub fn end_all_time_axes(world: &mut World, group: Entity);
pub fn pause_time_axis(world: &mut World, group: Entity, name: &str) -> bool;
pub fn continue_time_axis(world: &mut World, group: Entity, name: &str) -> bool;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AxisRepeat { Once, Loop }
```

- Timers use 020's `Timers` on `Clock::Game(scene)` (the scene's pausable clock), owner = the
  group entity, payload = slot id; a callback resolves the slot and raises `TIMER_EVENT` with
  `source_name = name`. A second timer of the same name replaces the first (agent).
- A time axis's points are cumulative milliseconds (official `InitTimeAxis` stores
  `(int)(1000 * t)`), the first above 0 and none below the one before (official
  `std::is_sorted`); anything else is `GroupError::AxisPoints`. Cue `i` raises `TIME_AXIS_PASS {
  source_name: name, param1: i, param2: loops, uid: owner }`, 1-based, `loops` counting finished
  rounds (official `loop_count`, raised after the round's last cue counts); `Loop` restarts after
  the last cue, `Once` ends. A cue followed by an equal point raises nothing and the axis stalls
  there until ended (official `TimeAxis::onTimerCue` returns -1 before the event). Pause and
  continue keep the remaining delay; neither works on a stalled axis. `end_all_time_axes` ends
  every axis of the group (official `endAllTimeAxis`, which always returns 0).
- Neither is persisted (official keeps neither in `GroupBin`); unloading cancels them.

```rust
#[derive(Component, Default)]
pub struct MonsterTides(BTreeMap<u32, MonsterTide>);   // by tide index

pub struct MonsterTide {
    pub configs: Vec<ConfigId>, pub total: u32, pub min_alive: u32, pub max_alive: u32,
    pub created: u32, pub killed: u32, pub alive: BTreeMap<ConfigId, Entity>, pub next: usize,
    pub state: TideState,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TideState { Running, Paused, Finished }

pub fn start_tide(world: &mut World, group: Entity, index: u32, configs: Vec<ConfigId>,
    total: u32, min_alive: u32, max_alive: u32) -> Result<(), GroupError>;
/// The plan also returns the advanced round-robin cursor (agent: skipped ids move it too).
pub(crate) struct TidePlan { pub configs: Vec<ConfigId>, pub next: usize, pub finish: bool }
pub(crate) fn tide_spawn_plan(tide: &MonsterTide, taken: &BTreeSet<ConfigId>) -> TidePlan;
```

`tide_spawn_plan` (official `checkAndAddTideMonster`): when running and `alive < min_alive`, take
config ids round-robin from `next`, skipping ids any live monster member holds (`taken`, official
`findEntityByConfigId<Monster>`, so a suite's monster is not spawned twice), until `alive ==
max_alive`, at most 100 per call; reaching `created == total` (total not 0) below `max_alive` sets `finish`
instead of spawning. Each spawn raises `MONSTER_TIDE_CREATE { source_name: index, param1: config
id }`. A tide member's death raises `MONSTER_TIDE_DIE { source_name: index, param1: killed }`, and
a running tide refills. A fill whose plan says `finish` (after its spawns) calls `finish_tide`
with `end_type` 0, as official: so `MONSTER_TIDE_OVER` comes once the last of the total has
spawned and the live count drops below `min_alive`, possibly with members still alive (human,
2026-11-19: official timing). Pool tides are their own component, below.

A tide is "held" until it is finished with no member alive (official deletes it then, through
`delMonsterTide`). For 053's `EndMonsterTide` and `KillMonsterTide`:

```rust
/// Official `finishMonsterTide`: false for no held tide or one already finished.
pub fn finish_tide(world: &mut World, group: Entity, index: u32, end_type: i32) -> bool;
/// Official `delMonsterTide`: false for no held tide; live members leave with `VISION_MISS`.
pub fn kill_tide(world: &mut World, group: Entity, index: u32) -> bool;
```

`finish_tide` marks the tide finished and raises `MONSTER_TIDE_OVER { source_name: index,
param1: end_type, param2: created - alive }`; its members stay, die as usual (`MONSTER_TIDE_DIE`)
and refill nothing. A finished tide never finishes again, so no second `MONSTER_TIDE_OVER` comes
from its last kills. `kill_tide` drops the tide, then removes each live member with
`RemoveMode::Silent` (official's `VISION_MISS` virtual call): no death, no die events.

Pool tides (`pool_tide.rs`, official `PoolMonsterTideComp`; human, 2026-11-19: build now, M3)
spawn monsters from a monster pool onto the group's points. Pools come from
`Scene/3/scene3_monster.pool.lua` only (official `findMonsterPoolByPoolId` reads the main world
scene's), loaded once at startup into the `MonsterPools` resource.

```rust
pub struct PoolTideSpec {
    pub pool: u32,
    pub affix: Vec<u32>,        // replaces the pool monsters' affixes when not empty
    pub filter: PointFilter,    // Tag(tag), BitMatch, Any
    pub ordered: bool,          // points by config id, else script order
    pub total: u32,
    pub min_alive: u32,
    pub max_alive: u32,
    pub values: BTreeMap<String, f32>,
    pub fill: PoolFill,         // OnDeath, or OnTimer { every_s, count } from fill_time
}
pub fn start_pool_tide(world: &mut World, group: Entity, index: u32, spec: PoolTideSpec)
    -> Result<(), GroupError>;
pub fn finish_pool_tide(world: &mut World, group: Entity, index: u32);
pub fn clear_pool_tide(world: &mut World, group: Entity, index: u32);
pub fn pause_pool_tide(world: &mut World, group: Entity, index: u32) -> bool;
pub fn resume_pool_tide(world: &mut World, group: Entity, index: u32) -> bool;
```

`pool_candidates` binds each pool monster, in pool order, to the first free point it admits
(free: no live pool monster holds it, and no earlier monster took it in this call); the copy takes
the point's config id, position and rotation, and no drop. A start is refused for an unknown
pool, an index held in any state, or fewer candidates than `max_alive`. `pool_fill_plan` stops at
`max_alive`, finishes once `created` reaches `total` (so a total of 0 finishes at once) and goes
round robin from `next` past config ids any live monster member holds. Official
`PoolMonsterTideFillType` picks when it runs (`fill_time` 0 or not): `OnDeath` runs at the start,
on a running tide's death and on a resume, only below `min_alive`, at most 32 spawns; `OnTimer`
runs at the start and then whenever `fill_time` seconds passed since the last fill, whatever is
alive, at most `fill_count` spawns, and a death never refills it. The group's 1 s check
(`PoolFillTimer`, official `PoolMonsterTideComp`'s scene timer, on the scene clock) runs while it
holds a timer tide; the fill times are wall clock, official `getNowMs`. A pause stores its time,
a resume adds the paused span to the last fill and refills only once due (official
`resumeMonsterTide`). `fill_time` with a `fill_count` of 0 is refused in the binding, as official
`addMonsterTide`. Events, all with `source_name` the index:
`POOL_MONSTER_TIDE_CREATE { source_eid, param1: created, param2: fills }`,
`POOL_MONSTER_TIDE_DIE { source_eid, param1: created - alive }` (even while paused), and
`POOL_MONSTER_TIDE_OVER { param1: created - alive }`. A finished tide goes once it has no monster
alive. A clear removes its monsters silently with no event; a suite clean drops every pool tide.
Pool monsters carry `SpawnSource::PoolMonster` (official sets no `is_from_script`) and the
`FromMonsterPool` marker; as official `toBin`, neither `persistent_extra` nor 049's monster part
saves a monster with it. Not built: `point_array_id` routes (no 7.2 script sets one; the binding
refuses it with -1) and official's GM press mode, which forces `fill_time` to 1.

### Regions (`region.rs`)

```rust
#[derive(Component, Clone, Debug)]
pub struct ScriptRegion { pub shape: RegionShape, pub center: Vec3, pub radius: f32,
                          pub size: Vec3, pub height: f32, pub points: Vec<Vec2>,
                          pub reload_groups: bool }   // the script's is_trigger_reload_group
#[derive(Component, Default)]
pub struct RegionMembers(BTreeSet<Entity>);
impl RegionMembers { pub fn iter(&self) -> impl Iterator<Item = Entity>; }   // 053's counts
/// A non-avatar entity a player drives; it enters regions as itself, with the player's uid.
#[derive(Component, Clone, Copy)]
pub struct PlayerControlled(pub Uid);

impl ScriptRegion { pub fn contains(&self, pos: Vec3) -> bool; }   // pure, tested per shape
pub fn update_regions(world: &mut World);   // tick system, Phase::World
```

`update_regions` tests each player's current avatar (world-scene's `CurrentAvatar`) and every
`PlayerControlled` entity whose `Transform` changed against the regions of its scene; the hidden
off-field avatars of a team never enter. Official 3.4 lets only avatars enter (`Entity::canEnterRegion`
is false except in `Avatar`); post-3.4 players can also drive non-avatar entities (possession,
transform), and those enter too (human, 2026-11-19: "Avatars + player-controlled only"). Plain
monsters, NPCs and gadgets never enter, whatever a trigger's source names, so a source `"2"`
trigger fires only for a monster a player controls. Nothing inserts `PlayerControlled` yet: it is
the hook for the transform and possession state no plan builds so far. A `PlayerControlled`
entity enters as its own entity type (`param2` is its category, so a source `""` trigger skips
it), carries the controlling player's uid and never requests a group reload; a member that loses
its `PlayerControlled` while still in the region's scene raises `LEAVE_REGION` with the former
controller's uid (human, 2026-11-19: "Follow official. If not applicable there, raise
LEAVE_REGION"; official 3.4 lets no non-avatar into a region), which a component remove hook
records; one that also despawned or left the scene leaves silently. An avatar
switch hands the old avatar's regions to the new current avatar with no LEAVE or ENTER, as official
`VISION_REPLACE` (`Region::isTriggerEnterLeaveEvtByVisionType`), also when a team change takes the
old avatar off the field (and out of the scene) in the same step, so one player counts once in
`GetRegionEntityCount`. Enter raises `ENTER_REGION { param1: region config id, param2: entity
type, source_eid: region entity, target_eid: entity, uid }`, leave raises `LEAVE_REGION` the same
way, with the avatar's owner or the `PlayerControlled` uid, and for both it also emits this
crate's `PlayerEnteredRegion` (quest facts).

A region whose script has a `vision_type_list` (019) adds it to the vision type set of the player
whose avatar enters, through 040's `add_region_group_vision_types(world, player, region,
types, mutex)`, and the leave, the region's despawn or the player's scene change removes it with
`del_region_group_vision_types` (official `Region::addRegionGroupVisionType` and
`PlayerViewMgr::addRegionGroupVisionTypeSet`). `mutex` is the scene's vision type mutex table,
which `SceneGroups.vision_mutex` holds from 019's `load_vision_type_mutex` (a broken file is
logged and read as none). A same-scene goto hides the avatar, which leaves its regions at once
(official `entityDisappear`'s `checkRegion` LEAVE) before the view reset clears the player's
region sets; it enters them again when it shows at `EnterSceneDone`, and that entry grants the
types back. An avatar entering a region whose script sets
`is_trigger_reload_group` sets its scene's `GroupReload` `requested` flag (`load.rs`).

053's eye point bindings set the point through `hold_eye_point(world, player, spec, big)`: the
big region's `ScriptRegion`, built from its `RegionScript` without spawning it (official
`Group::createDummyRegion`, `dummy_region`), is kept on the player as `EyeBigRegion { small,
shape }` for a newly set point, as official keeps the dummy on the eye point. For each player
with 040's `PlayerEyePoint` whose current avatar's `Transform` changed, `update_regions` tests the
avatar against that copy and calls `clear_eye_point(world, player, spec.region.entity)` when it is
outside (official `PlayerViewMgr::onTimer`, "avatar_ptr is not in big region"); the group may be
unloaded by then.

A region entity is spawned through 039's `spawn_entities` with `SpawnSpec { category: Region,
visibility: Visibility::Hidden, authority: AuthorityRule::Host, id: SpawnId::Allocate, .. }`
and removed with `despawn_entities`.

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionMove { Enter, Leave }
#[derive(Clone, Debug)]
pub struct PlayerEnteredRegion { pub uid: Uid, pub scene_id: SceneId, pub group_id: GroupId,
                                 pub region_config_id: ConfigId, pub movement: RegionMove }
```

### Dynamic, pattern and replaced groups (`dynamic.rs`)

```rust
#[derive(Resource, Default)]
pub struct DynamicGroups(BTreeMap<(SceneId, GroupId), DynamicEntry>);
pub struct DynamicEntry { pub suite: Option<u32>, pub owners: BTreeSet<Uid>,
    pub revise_level: u32 }

pub fn register_dynamic_group(world: &mut World, uid: Uid, scene: SceneId, group: GroupId,
    suite: Option<u32>) -> Result<(), GroupError>;
pub fn unregister_dynamic_group(world: &mut World, uid: Uid, scene: SceneId, group: GroupId);
```

- Registering marks the group loadable (validity rule 4) and loads it at once when its scene is
  running and a player is in range; `suite` becomes the target suite. Unregistering drops the
  owner; when no owner remains the group's save goes and the group unloads, as official
  `GroupsReplacementMgr::unregisterGroups` (`clearGroupBin` on the block, or a dungeon's seeds,
  then the group "marked unregister cleared" so its unload stores nothing), so the next
  registration loads it fresh. A `dynamic_load` group nobody holds is cleared the same way, as
  official clears every dynamic group it is asked to unregister (a login's daily reset finds no
  registration). No save stores a group marked unregister cleared (official `saveGroupToBin`).
  Runtime only, as official: 058's login rollback re-registers a quest's groups through the begin
  exec of each main's last live rewind step.
- Daily task groups (060's `RegisterDailyTaskGroups`, `UnregisterDailyTaskGroups`) are dynamic
  groups owned by the uid: `register_daily_task_groups(world, uid, scene, groups: &[GroupId],
  revise_level)` and `unregister_daily_task_groups(world, uid, scene, groups)` call the two
  functions above per group. As official `GroupsReplacementMgr::registerGroups`, the first
  registration's revise level stays on the entry, and a load that restores no save sets
  `GroupRecords::revise_level` from it (official `setReviseLevel` when not `from_bin`). 060's
  random tasks create pattern groups (Progress, 11-26-2026).
- Replacement: while a group that replaces others is an active replacer (registered, or left
  loaded until out of range, and not itself replaced; see the reload above), groups it replaces
  unload with `UnloadReason::Replaced` and stay out of `wanted`, but only a replaceable
  one (official `isGroupReplaceable`: the loaded group's flag, else its saved `is_replaceable`
  unless the block entry's version caught up and it is not `new_bin_only`, else the entry's
  `value`). `GroupRecords` keeps the flag and its version (save fields 13 and 14, official
  `GroupBin`); a load that takes the entry's `value` stores its version + 1, as official
  `loadGroupFromContext`, so a flag set later survives the next load. `set_group_replaceable`
  changes the flag and reloads the scene, which also unloads a loaded group made replaceable while
  its replacer is active. Chains are resolved once per scene at startup by topological order; a
  cycle is logged and both groups load (agent). Emits `GroupsReplaced { scene_id, new: GroupId, old:
  Vec<GroupId> }` once per active replacer at each reload that unloads groups, `new` the lowest one
  replacing them. A replaced group comes back at the first reload after its replacer stops being
  active: at once for a forced unregister (official `unregisterGroups` reloads; daily tasks always
  force), once the replacer unloads for one left for range, at the next reload for an unforced
  unregister of an unloaded replacer (official only refreshes the set), at the next anchor move
  when the registration leaves with its player, and never on its own while the replacer stays
  registered (official reloads nothing when a suite ends).
- Pattern groups (quest exec `CREATE_PATTERN_GROUP`, M5; official
  `SceneBlockGroupComp::createPatternGroup(pattern_id, position, revise_level, parent_quest_id)`):
  `create_pattern_group(world, scene, pattern_id, parent_quest) -> Result<GroupId, GroupError>`
  loads the group script the pattern id names (official `LuaConfigMgr::findPatternGroupInfoConfig`;
  none is `GroupError::NoPatternScript`) with `GroupOrigin::Pattern { pattern_id, parent_quest }`
  under an id allocated at runtime from the scene's own counter (official `genPatternGroupId`,
  dropped with the scene): it
  increments from 1 to 9999, wraps to 1 and skips ids of live pattern groups of the scene; all
  9999 live is `GroupError::PatternIdsExhausted` (official logs and hands out a live id). Pattern
  groups live in `PatternGroupIndex`, not `GroupIndex`, and `find_group` looks there second. A
  parent quest that already owns a live group of the same pattern in the scene is refused and
  logged (official `findPatternGroupByParentQuest(parent_quest_id, pattern_id)`, so one group per
  quest and pattern); a parent quest of 0 is never refused. `remove_pattern_group(world, scene,
  group)` unloads it with `Unregistered`, which frees the id. Official saves no pattern group: the
  load restores nothing, the unload stores nothing, the unload pass leaves it loaded out of range,
  and its unload touches no block group's chunk or reload record. Built on fixtures: the scripts
  come from `PatternScripts(Arc<HashMap<u32, PatternScript { entry, script }>>)`, keyed by pattern
  id and empty in the game, since official reads them from a server-only script folder no pack
  carries (079#random-tasks-and-encounter-quests). Still open: where a pack holds them and how
  019 loads their chunks (until then a pattern group's trigger functions have no chunk to run
  in), and official's `position` and `revise_level` arguments (`setPositionRevise`,
  `setReviseLevel`), which this signature leaves out.

### Home scene groups (`home.rs`)

Official `SceneHomeBlockGroupComp`: a home exterior or room loads no block group around its
players (`onPlayerEyePosChange` and `getLoadGroupsWithinSight` do nothing), registers no dynamic
group (`registerGroups` refused) and finds only loaded groups (`findGroup`). It loads the set
052 hands it, each group with official `overrideGroupParam` poses, and the layout's own groups:

```rust
/// Official `GroupOverrideParam` from a home arrangement.
pub struct GroupOverride {
    /// The group piece's pose; nonzero moves every unlisted member by `center - entry.pos`.
    pub center: Vec3,
    /// Member config id to its pose (position, rotation).
    pub members: BTreeMap<ConfigId, (Vec3, Vec3)>,
}
/// On the scene entity: official `group_override_param_map_`, the groups the arrangement names.
#[derive(Component)]
pub struct HomeGroups(pub BTreeMap<GroupId, GroupOverride>);
/// Official `reloadGroups`: stores the set, unloads all but the layout's own, loads the set.
pub fn reload_home_groups(world: &mut World, scene: Entity, set: BTreeMap<GroupId, GroupOverride>);
/// The script a home group loads from: listed members posed, the rest moved by the centre.
pub(crate) fn overridden(script: &GroupScript, entry_pos: Vec3, over: &GroupOverride) -> GroupScript;
/// Is the number one kept for a furniture piece, placed or not?
pub fn is_piece_group(id: GroupId) -> bool;
```

The layout's own groups are those of the scene's blocks whose number in the scene (`id % 10,000`)
is above 10 and which are not `dynamic_load`. Numbers 1 to 10 belong to furniture pieces: every
group a `sceneGroupMap` names has one of 1 to 8, and official 3.4's layouts hold no other. The
layouts newer than 3.4 number theirs from 5000: 420075000 to 420075002 in scene 2007, 420085000 in
2008. They load with the scene, with no arrangement needed (a layout never opened has none), and
stay loaded as an arrangement changes, since a player may stand on or ride one of their gadgets.

A home scene's reload takes these and `HomeGroups`' keys as its wanted groups instead of the load mesh
(official home `isGroupValid` passes every group, and nothing replaces one); a group loading
there with an entry in `HomeGroups` loads from `overridden`. A listed member takes both pose
parts; an unlisted monster, NPC, gadget or region keeps its rotation. Points, garbage gadgets and
suite disks are left as the script has them, as official. `find_or_load_group` loads nothing in
a home scene. Official `pos_follow_config_id_map` (`GroupScript::pos_follow`) then puts each
follower on its leader's override position (052 "Home block groups").

### Ability executor (`ability.rs`)

`init_world` registers `ServerLuaTriggerEvent` in 045's `Executors`: the executor calls `raise`
with the configured event on the group 045's `ServerLuaTriggerEvent` row resolves (no group:
logs and does nothing).

Built from official `Scene::handleAbilityLuaTriggerEvent` and `getLuaCallScriptAndCtxVec`:
`EVENT_LUA_NOTIFY` with the action's `sourceName`, run at once (`raise_now`, as official
`handleEvent`), with `param1..3` the evaluated params cast to `int` when `paramNum` is nonzero
(else 0), `source_eid` the ability entity, `target_eid` its target and `uid` the invoking player.
`isTarget` takes the target as the source. `Gadget` and `OwnerGadget` need a gadget whose
`GadgetController` row names a controller (official `Gadget::getScript`); `FromGroup` and
`OwnerFromGroup` take the source's group (owner types first swap to 045's `gadget_owner`);
`SpecificGroup` finds or loads each listed group in the ability entity's scene. The gallery,
challenge and scene play types reach no group until those features exist. `PLUGIN`'s build adds
world-ability's plugin first, so its `Executors` exist when the executor registers.

### Persistence (`persist.rs`)

See the Persistence section for the saved shapes. Runtime types:

```rust
#[derive(Resource, Default)]
pub struct BlockStore(BTreeMap<BlockId, BlockState>);

pub struct BlockState { pub groups: BTreeMap<GroupId, SaveEnvelope>, pub dirty: bool }

pub fn insert_loaded_blocks(world: &mut World,
    blocks: Vec<(BlockId, BTreeMap<GroupId, SaveEnvelope>)>);
/// Snapshots dirty loaded groups into the store, then takes every dirty block.
pub fn collect_dirty_blocks(world: &mut World) -> Result<Vec<DirtyBlock>, GroupError>;
pub fn mark_block_dirty(world: &mut World, block: BlockId);   // after a failed save
pub struct DirtyBlock { pub block: BlockId, pub groups: BTreeMap<GroupId, SaveEnvelope> }
```

- Blocks are the host's: 031 loads all of the world owner's block rows with the player and calls
  `insert_loaded_blocks` before the first scene starts; guests' blocks are never loaded.
- `collect_dirty_blocks` runs `needs_save` (021) on every loaded group root of a block scene,
  snapshots dirty ones into the store and marks their block dirty; unload snapshots too. 031
  encodes each `DirtyBlock` with 015's `encode_block` and saves it with its own `data_version`.
- Load and store share one rule, read from `Group.scene_kind` (official `saveGroupToBin`: only
  `DungeonScene` keeps its own group bins, the base `Scene` writes the player's block data, and
  `HomeWorldScene` and `HomeRoomScene` save nothing): a dungeon or home scene's groups never
  enter `BlockStore`. A dungeon's live in the scene's `InstanceSeeds`, created on the first
  store when no seeds were attached, so a plain dungeon keeps a group's state across its
  unloads for the scene's lifetime. A home group is runtime only, as official, unless 052
  attached seeds (052's own deviation, `ModuleState.groups`). Big world and room scenes use
  `BlockStore`. A group of a despawned seeds scene stores nothing; a despawned room's groups
  are saved on the drop (Loading and unloading). Their owners keep them as seeds:

```rust
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GroupSeeds(pub BTreeMap<GroupId, SaveEnvelope>);
/// Runs `snapshot` on every group root of the scene.
pub fn snapshot_groups(world: &mut World, scene: Entity) -> Result<GroupSeeds, GroupError>;
/// Attaches the seeds as the scene's `InstanceSeeds` for `load_group` step 2; loads nothing
/// (agent: the reload loads the groups as players come in range).
#[derive(Component, Clone, Debug, Default)]
pub struct InstanceSeeds(pub GroupSeeds);
pub fn load_instance_groups(world: &mut World, scene: Entity, seeds: &GroupSeeds);
/// Empty seeds, every group unloaded unsaved to reload fresh, the scene's `DeadGroups` dropped.
pub fn reset_instance_groups(world: &mut World, scene: Entity);
```

  050 calls them for persistent dungeons (a plain dungeon only gets `reset_instance_groups`, so
  its groups are runtime only, as official); 052 keeps one `GroupSeeds` per home scene in its
  module state.

### Errors

```rust
#[derive(Debug, thiserror::Error)]
pub enum GroupError {
    #[error("group {0} has no script in scene {1}")]
    NoScript(GroupId, SceneId),
    #[error("group {0}: {1}")]
    Lua(GroupId, #[source] LuaError),
    #[error("group {group}: suite {suite} does not exist")]
    NoSuchSuite { group: GroupId, suite: u32 },
    #[error("group {group}: variable {name} is not declared")]
    NoSuchVariable { group: GroupId, name: String },
    #[error("group {0}: time axis points must start above 0 and never decrease")]
    AxisPoints(GroupId),
    #[error("group {0} is not loaded")]
    NotLoaded(GroupId),
    #[error("group {group} config {config}: {source}")]
    Spawn { group: GroupId, config: ConfigId, #[source] source: SpawnError },
    #[error("{0:?} is not a group entity")]
    NotAGroup(Entity),
    // M2 also has `Vm(LuaError)`, `NoScriptInputs`, `LuaRunning` (VM use nested in a call),
    // `NoSuchConfig { group, config }` and `Timer(#[from] TimerError)`; 053's group class
    // adds `VariableExists`, `TempShadowsVariable`, `NoSuchTempValue`, `NoSuchTrigger` and
    // `TriggerExists`.
    #[error("no pattern group script {0}")]
    NoPatternScript(u32),
    #[error("{0:?} has 9999 live pattern groups")]
    PatternIdsExhausted(Entity),
    #[error("parent quest {parent_quest} already owns a pattern {pattern_id} group here")]
    PatternGroupExists { parent_quest: u32, pattern_id: u32 },
    #[error(transparent)]
    Persist(#[from] PersistError),
}
```

`api.rs` functions return `Result<_, GroupError>`; 053 maps an error to the Lua return value `-1`
and logs it with the throttle from `rust.md`.

### Script support for 053's group and region classes

Official `Scene::findGroup` loads a registered group that is not loaded yet; the by-group
bindings need it while Lua runs, when `ScriptVm` is out of the world.

```rust
/// Loaded, else loaded now: an entry (or 049's overlay entry), not dead, registered when
/// `dynamic_load`, not replaced.
pub fn find_or_load_group(world: &mut World, scene: Entity, group: GroupId) -> Option<Entity>;
pub fn set_group_dead(world: &mut World, scene: Entity, group: GroupId) -> bool;
pub fn is_group_dead(world: &World, scene: Entity, group: GroupId) -> bool;
pub fn recover_dead_group(world: &mut World, scene: Entity, group: GroupId) -> bool;
/// Official `GroupsReplacementMgr::isRegisted`: held by `DynamicGroups`.
pub fn is_group_registered(world: &World, scene: Entity, group: GroupId) -> bool;
/// Official `canRegisterGroups`: no mutual replacement, nothing a registered group replaces.
pub fn can_register_groups(world: &World, scene: Entity, groups: &[GroupId]) -> bool;
/// Official `Group::addDefaultTrigger`: a script trigger by name, in no suite, count 0.
pub fn add_default_trigger(world: &mut World, group: Entity, name: &str) -> Result<(), GroupError>;
```

- `find_or_load_group` follows official `SceneBlockGroupComp::findGroup`: no validity rule
  beyond the entry, the dead set, a `dynamic_load` group's registration and replacement (an
  active replacer, the reload's set); out of range, it unloads on the next passes like any
  unwanted group. The load strategy and the scene-wide dead flag are not modelled.
- `load_group` works while Lua runs: the script comes from `ScriptInputs.cache` (the startup
  load cached every group), and the chunk load waits on the private signal `LoadChunk(group)`,
  emitted before the group's first event, so its triggers run after the chunk exists. Inside a
  Lua call the chunk also loads at once through 019's `load_group_chunk` (the call's `Lua` is the
  `RunningLua` resource), so 053's `ExecuteGroupLua` runs a group loaded by the same call, as
  official; `LoadChunk` then lets the `Vm` adopt that environment.
- `set_group_dead` (official `SceneBlockGroupComp::setGroupDead`) is false for a group without an
  entry or already dead; a `dynamic_load` group is set dead too, with the official warning.
  `recover_dead_group` is false for a group that is not dead and only drops it from the set, as
  official; the next reload loads it if valid. Official `is_scene_group_all_dead_` is not
  modelled.
- A default trigger is held by suite 0, which no suite change names. Dropping an extra suite that
  lists its name removes it, as official `removeExtraGroupSuite` and `killExtraGroupSuite` call
  `Group::delTrigger` by name.

Flow groups (`init_config.io_type = 1`, 377 groups in the 7.2 pack), as official `group.cpp`, in
`suite.rs`. Their suites are 019's `suite_disk[i]`; `suites` is unused.

- `enter_flow_suite` (official `goToFlowSuite` with `is_init`) clears the dead records of the
  disk's monsters and gadgets and writes its variables with no `VARIABLE_CHANGE` (official only
  pushes logic state to entities, M3). Triggers, monsters and gadgets become the disk's: the
  others go (`delTrigger`, a silent removal), the missing ones are added (triggers as default
  triggers). A present gadget takes the disk state through `MemberBuilders::set_state`; a missing
  one spawns in it. Only a `platform_info` with `move_type` `MOVING_PLATFORM_USE_CONFIG` (1) is
  read, as official `createFlowGagdets`: its nonzero `route_id` replaces the script's (official
  `createGadget` keeps the script's on 0), `route_index` is where the platform spawns and starts,
  and `is_started` runs it; the script's `start_route` stays apart, as official `is_start_route`.
  Regions and NPCs are only added. Then `main` is set and the suite notified.
- Load (official `initFlowGroup`): with a target or no saved suite, `refresh_suite_index` picks;
  else the saved suite stays, and one the disk lacks stays unentered (suite 0), as official
  `goToFlowSuite` fails there. `cleanBin` itself never runs, but the `cleaned` hooks do at every
  flow load: `flowToBin` saves no gadgets, so 048's parts must not restore states over the disk's.
  A refresh refreshes into `refresh_suite_index`'s suite (the init suite for flow, 0 for any other
  nonzero `io_type`) and its `create` enters the disk. Its clean keeps a kept gadget's state
  (official `revertInitState(gadget, false)`), so only gadgets off their disk state change.
  `GROUP_REFRESH` carries the new suite in `param1` for every group, as official `setSuite`.
- Save (official `flowToBin`): `suite`, `last_refresh_ms` and `revise_level` only.
- `go_to_flow_suite` refuses the current suite; `set_flow_suite` sets `main` only, for the next
  load (official `setSuiteIndex`).
- `add_extra_flow_suite`, `remove_extra_flow_suite` and `kill_extra_flow_suite` take
  `FlowSuitePolicy` (sandbox table `FlowSuiteOperatePolicy`: `DEFAULT` 0, `COMPLETE` 1). Add
  removes nothing: `DEFAULT` spawns gadgets in their script state, `COMPLETE` in the disk state.
  Remove and kill go by config id: monsters, regions and NPCs of the disk, and its gadgets, which
  `COMPLETE` spares once their state left the disk's. Kill drops the triggers first and kills
  monsters and gadgets if alive; regions and NPCs leave silently in both.
- Every flow call is `GroupError::NotFlow` on a group whose `io_type` is not flow, and
  `NoSuchSuite` for a suite the disk lacks.
- Official's loader refuses `no_refresh` on a flow variable, but 195 7.2 flow groups use it; not
  replicated (agent: the check is static and its order in the loader is not recovered).

`go_back_suite` is official `Group::rollback` (`GoBackGroupSuite`), not a suite history: refused
for a `rand_suite` group or `end_suite = 0`, else `set_suite(init, Clear)`. `is_logic_state` reads
019's `variable_type` (1 is `VARIABLE_TYPE_LOGIC_STATE`) for 053's logic state calls.

### Public API for 053 and 032 (`api.rs`)

`refresh`, `set_suite`, `add_extra_suite`, `remove_extra_suite`, `kill_extra_suite`, `go_to_suite`,
`variable`, `set_variable`, `change_variable`, `create_timer`, `cancel_timer`, the four time axis
calls, `start_tide`, `pause_tide`, `resume_tide`, `finish_tide`, `kill_tide`,
`register_dynamic_group`, `unregister_dynamic_group`, `register_daily_task_groups`,
`unregister_daily_task_groups`, `create_pattern_group`, `remove_pattern_group`,
`set_group_dead(world, scene, group) -> bool`,
`is_group_dead`, `recover_dead_group`, `is_group_registered`, `can_register_groups`,
`find_or_load_group`, `add_default_trigger`, `create_variable`, the temp value calls,
`end_all_time_axes`,
`find_group(world, scene, GroupId) -> Option<Entity>`, `member(world, group, MemberKind,
ConfigId) -> Option<Entity>`, `spawn_by_config(world, group, MemberKind, ConfigId) ->
Result<Entity, GroupError>`, `remove_by_config(world, group, MemberKind, ConfigId, RemoveMode) ->
bool`, `notify_lua(world, GroupTarget, ScriptEvent)` (032 `NotifyGroupLua` and
`EVENT_LUA_NOTIFY`; no scene argument, since `GroupTarget` already names it; the event type is
`evt.event_type`), `group_cleared(world, group) -> bool` (no living monster and no running
tide; 047 and 050), `GroupSeeds`, `snapshot_groups`, `load_instance_groups`,
`reset_instance_groups` (050's create and restart), and for 053 the
`CurrentCall` and `VmInstallers` resources. For 030: `ScriptInputs`, `load_scene_scripts` with
`MemberLevels` and `RowLevel`, `SceneScripts` and `GroupLoadConfig`. For 031:
`insert_loaded_blocks`, `collect_dirty_blocks`, `mark_block_dirty`, `DirtyBlock`. For 050 and
052: `InstanceSeeds`. `DeadGroups` (the `SCENE_GROUPS` component on the world owner) is public
for 053's `SetGroupDead` reads.

## Persistence

Two tags, both `Persist` entries of this crate (021), schema version 1 each:

- `world-group/group`, scope `Group`, on every group root. Payload `GroupStateCompBin` in
  `crates/open-shen-world-group/proto/save.proto`:

```proto
message GroupStateCompBin {
  uint32 suite = 1;
  uint32 target_suite = 2;
  repeated uint32 extra_suites = 3;
  map<string, int64> variables = 4;          // only names whose value differs from the script
  repeated MemberRef dead = 5;
  repeated OneoffRecord oneoff_dead = 6;
  repeated uint32 opened_chests = 7;
  map<uint32, fixed64> gather_refresh_ms = 8;
  map<uint32, uint32> trigger_counts = 9;    // trigger config id -> count
  fixed64 last_refresh_ms = 10;
  uint32 revise_level = 11;
  repeated uint32 persistent_extra = 12;     // live non-pool monsters, official `monster_map`
  map<uint32, fixed64> gather_save_refresh_ms = 15;  // official `GatherSaveType` value -> time
}
message MemberRef { uint32 kind = 1; uint32 config_id = 2; }   // kind: 1 monster 2 gadget 3 npc
message OneoffRecord { MemberRef member = 1; uint32 version = 2; }
```

  Challenge records (047) and gadget parts (048) are separate tags on the same root.
- `world-group/scene-groups`, scope `WorldOwner`, on the host player: dead groups per scene
  (`SetGroupDead`), the official `SceneBlockGroupCompBin.dead_group_list`:
  `message SceneGroupsCompBin { map<uint32, GroupIdList> dead_groups = 1; }`.

Blocks are 015's `BlockData` rows, one per dirty block, written by 031 from `collect_dirty_blocks`.
Runtime only: timers, time axes, tides, region membership, dynamic registrations, `Handling`.

## Events and intents

Published (mechanism 1 unless stated):

- `GroupTriggerFired { owner: Uid, uid: Option<Uid>, scene_id, group_id, trigger_config_id,
  trigger_name: Arc<str> }`: quest content `TRIGGER_FIRE` (032 route).
- `GroupMonstersCleared { scene_id, group_id, uid: Option<Uid> }`: quest `CLEAR_GROUP_MONSTER`.
- `GroupsReplaced { scene_id, new, old }`: quest and watcher.
- `PlayerEnteredRegion { uid, scene_id, group_id, region_config_id, movement: RegionMove }`, this
  crate's type, for group regions (032 routes it to quest facts).
- Private signals `GroupDispatch` and `FinishUnload`, subscribed only by this crate.

Consumed:

- Intents from 032 executors, which call `api.rs`: `RefreshGroupSuite`, `RegisterDynamicGroup`,
  `UnregisterDynamicGroup`, `NotifyGroupLua`, `CreatePatternGroup`, `RemovePatternGroup` (059),
  `RegisterDailyTaskGroups`, `UnregisterDailyTaskGroups` (060); 060's random tasks call
  `create_pattern_group` from the seam.
- `LoadAnchor` changes (040, same side): group loading.
- `SceneEnterDone` (041): the entering player's `GroupSuiteNotify`.
- `EnteredScene` (039): seed regions for that player.
- `QuestStateChanged` (032 route) becomes `notify_lua` with `QUEST_START` or `QUEST_FINISH`,
  `param1 = quest id`, broadcast to the scene (official `PlayerQuestComp` notifies every group).

Script (mechanism 7): 053 calls `api.rs` directly.

## Packets

- Sent, for groups whose script has NPCs only (official `npc_config_map` checks):
  `GroupSuiteNotify { group_map }` to every player of the scene after a load or a suite
  change, after the members' `SceneEntityAppearNotify` (040) in the same batch (agent; official
  `notifyClientSuite` runs after `createSuite`). `GroupUnloadNotify { group_list }` after the
  members' disappear notifies.
- Handled: `ExecuteGroupTriggerReq { source_name, source_entity_id, target_entity_id, param1..3 }`,
  registered with `on_request` and answered with `ExecuteGroupTriggerRsp { retcode }` (7.2 cmd id
  1665, retcode at 12), as official `onExecuteGroupTriggerReq`: no scene is `FAIL`, a
  `source_entity_id` not found in the sender's scene (logged at `debug!`; whether the sender
  can see it is not checked, as official) is `ENTITY_NOT_EXIST`, a member without `FromGroup` is `GROUP_NOT_EXIST`, and a member that ran a
  trigger 5 s or less ago (official `getLastExecuteTriggerTime`, in whole seconds, a runtime
  `LastExecuteTrigger` component here) is `FREQUENT`; otherwise it raises `CLIENT_EXECUTE` with
  those fields and `uid`, records the time and answers `SUCC`.
- Handled: `ClientScriptEventNotify { event_type, source_entity_id, target_entity_id, param_list }`
  (official `onClientScriptEventNotify`, rules in 048's platforms section): a group member of the
  sender's scene raises `CLIENT_EXECUTE` or `AVATAR_NEAR_PLATFORM` (`param1` the member's config
  id) on its group; `PLATFORM_ARRIVAL` needs a monster on a point array route and is dropped until
  one exists; nothing is forwarded to 048.

## Data

- `Scripts/Scene/<s>/scene<s>.lua`, block and group scripts, `Scripts/Scene/groups_replacement.lua`,
  `Scripts/Common/*`: 7.1-era set from AstaPS-Resource, the human's choice for 7.2. 189 of 395
  common modules are stubs (019), so some groups load with fewer triggers; those groups are
  blocked on data.
- `Scripts/Scene/3/scene3_monster.pool.lua` (7.2 pack: 1113 pools, the only pool file): pool
  monsters for pool tides, read by 019's `Vm::load_monster_pools`.
- `RefreshPolicyExcelConfigData` (7.2: 20 rows, `type` `REFRESH_INTERVAL` and others, `time` as a
  string): the refresh period of `refresh_id`. New `Scene` area table in 017, built as
  `RefreshPolicyRow` with `next_refresh` (7.2 spells the weekly type `REFRESH_WEEKlY`).
- `WorldLevelExcelConfigData`: not read here (049).
- Group load mesh: cell widths and ranges of 040's `VisionTable` (`Server/VisionLevel.json`,
  fan-made seed values) for Normal, LittleRemote, Remote and Super; the scene script's
  `begin_pos`, `size` and `vision_anchor` (019); member vision levels from the script
  `vision_level` or `MonsterExcelConfigData` and `GadgetExcelConfigData` `visionLevel` (7.2: set
  on 768 monster and 6,770 gadget rows, absent meaning Normal). The six `VisionLevelType` names
  are the ones the 7.1-era scripts use.
- In the 7.1-era scripts `is_load_by_vision_type` is set in 2 block files (019), and
  `is_trigger_reload_group` by no region: its one assignment,
  `Scripts/Common/V3_0/Test_ServerVisionType.lua`, is required by no script and indexes
  `regions[63001]` on the positional `regions` list, so the reload path never fires on 7.1-era data.

## Tests

Unit tests, in the file they cover (hand-written chunks and structs in the real shape):

- `consts.rs`: `event_type_codes_match_the_official_table`,
  `every_event_name_used_by_the_pack_scripts_has_a_code` (fixture list of 81 names),
  `an_unknown_event_code_never_matches_a_trigger`, `quest_state_values_match_the_official_table`,
  `the_added_tables_hold_the_official_values_and_are_installed`.
- `home.rs`: `a_listed_member_takes_its_override_pose`,
  `a_nonzero_centre_moves_unlisted_members_by_their_offset_from_the_entry`,
  `a_zero_centre_leaves_unlisted_members_as_the_script_has_them`,
  `a_home_scene_loads_no_block_group_around_its_players`,
  `reloading_home_groups_loads_the_set_with_its_poses`,
  `a_reload_moves_a_kept_group_and_drops_one_left_out`.
- `trigger.rs`: `an_empty_region_source_matches_only_avatars`,
  `a_zero_region_source_matches_any_entity_type`,
  `a_numeric_region_source_matches_that_entity_type`,
  `a_non_region_source_must_equal_the_event_source_name`,
  `triggers_are_evaluated_in_name_order`,
  `every_condition_runs_before_the_first_action`,
  `a_trigger_removed_by_an_earlier_action_does_not_fire`,
  `a_trigger_stops_after_its_trigger_count`, `a_trigger_count_of_zero_is_unlimited`,
  `a_failing_action_does_not_increment_the_count`,
  `a_forbid_guest_trigger_ignores_a_guest_uid`,
  `a_condition_error_reads_as_false`,
  `a_default_trigger_joins_the_table_once_and_only_from_the_script`.
- `event.rs`: `events_raised_by_an_action_run_after_it`,
  `events_for_a_muted_group_are_dropped`, `a_scene_target_reaches_groups_in_id_order`,
  `will_unload_is_handled_before_members_are_removed`,
  `a_refresh_requested_from_lua_runs_will_refresh_against_the_old_members`,
  `a_pending_refresh_is_replaced_by_a_later_one`.
- `suite.rs`: `refresh_suite_index_returns_the_target_once`,
  `refresh_suite_index_stays_on_the_end_suite`,
  `refresh_suite_index_falls_back_to_the_init_suite`,
  `random_suites_never_pick_the_excluded_suite_when_another_exists`,
  `random_of_picks_only_listed_suites`,
  `set_suite_keeps_gadgets_shared_with_the_new_suite`,
  `set_suite_resets_variables_except_no_refresh_ones`,
  `leaving_a_ban_refresh_suite_waits_as_the_target`,
  `a_second_refresh_to_the_waiting_target_applies_at_once`,
  `a_forced_random_refresh_leaves_a_ban_refresh_suite_at_once`,
  `a_forced_random_refresh_can_pick_the_current_suite`,
  `a_lua_refresh_reads_the_suite_queued_earlier_in_the_same_call`,
  `only_leaving_a_ban_refresh_suite_for_an_unbanned_one_defers`,
  `group_refresh_is_raised_after_the_new_members_exist`,
  `remove_extra_suite_keeps_members_another_suite_holds`,
  `one_off_dead_monsters_are_not_respawned_by_a_refresh`.
- `variable.rs`: `an_equal_set_or_a_zero_change_still_raises_variable_change`,
  `variable_change_carries_new_and_old_values`, `an_undeclared_variable_is_an_error`,
  `a_created_variable_is_written_like_a_declared_one_and_only_once`,
  `a_temp_value_cannot_take_a_declared_variable_name`,
  `every_temp_write_raises_variable_change_even_when_equal`,
  `changing_a_temp_value_saturates_and_needs_a_set_first`.
- `timer.rs`: `a_group_timer_raises_timer_event_with_its_name` (paused time),
  `a_second_timer_with_the_same_name_replaces_the_first`,
  `time_axis_points_must_start_above_zero_and_never_decrease`,
  `a_time_axis_cue_fires_after_its_milliseconds`,
  `a_looping_time_axis_restarts_after_its_last_cue`,
  `equal_points_stall_the_axis_at_the_cue_before_them`,
  `a_paused_time_axis_keeps_its_remaining_delay`,
  `end_all_time_axes_ends_every_axis_and_leaves_the_timers`,
  `unloading_a_group_cancels_its_timers`.
- `spawn.rs`: `values_spawn_on_the_member_and_reach_its_appear_without_a_change_notify`,
  `a_failed_build_despawns_the_seeded_placeholder`.
- `tide.rs`: `tide_spawn_plan_fills_up_to_max_alive_when_below_min`,
  `tide_spawn_plan_skips_config_ids_already_alive`,
  `tide_spawn_plan_skips_config_ids_another_live_monster_holds`,
  `tide_spawn_plan_stops_at_the_total`,
  `tide_spawn_plan_finishes_once_the_total_spawned_and_the_live_count_is_below_min`,
  `a_tide_finishes_when_every_monster_is_killed`,
  `a_tide_finishes_once_its_total_spawned_and_the_live_count_drops_below_min`.
- `pool_tide.rs`: `pool_candidates_bind_each_monster_to_the_first_free_point_it_admits`,
  `pool_fill_plan_fills_to_max_past_taken_ids_and_finishes_at_the_total`,
  `a_pool_tide_refills_on_death_finishes_at_its_total_and_goes_with_its_last_monster`,
  `a_pool_tide_refuses_a_held_index_and_more_alive_than_it_has_points`,
  `a_paused_pool_tide_raises_die_but_refills_only_once_resumed`,
  `clearing_a_pool_tide_removes_its_monsters_with_no_event`,
  `pool_fill_plan_on_a_timer_skips_the_min_gate_and_caps_at_the_fill_count`,
  `a_resumed_timer_tide_does_not_count_its_pause_towards_the_next_fill`,
  `a_timer_pool_tide_fills_on_its_timer_only_and_drops_the_timer_once_gone`; 049's
  `a_pool_monster_is_not_saved` covers the save.
- `region.rs`: `sphere_cubic_cylinder_and_polygon_contain_their_points`,
  `entering_and_leaving_a_region_raise_one_event_each`,
  `a_monster_entering_a_source_2_region_raises_no_enter`,
  `an_avatar_entering_a_source_2_region_raises_enter`,
  `a_player_controlled_monster_released_in_a_region_raises_leave_region`,
  `a_player_controlled_monster_despawned_in_a_region_leaves_silently`,
  `a_source_0_region_ignores_monsters_gadgets_weapons_and_team_entities`,
  `switching_avatars_inside_a_region_moves_membership_without_an_event`,
  `a_team_change_dropping_the_current_avatar_moves_membership_without_an_event`,
  `a_region_vision_type_list_applies_only_while_inside`,
  `standing_in_a_mutex_source_region_hides_the_target_regions_type`,
  `a_same_scene_goto_inside_a_vision_region_keeps_its_types`,
  `an_avatar_leaving_the_big_region_clears_the_eye_point`,
  `leaving_the_big_region_clears_the_eye_point_after_its_group_unloads`.
- `vm.rs`: `current_call_is_removed_after_a_failing_action`,
  `a_panic_inside_a_call_leaves_no_current_call_behind`,
  `vm_use_nested_in_a_call_fails_instead_of_building_a_second_vm`,
  `every_installer_runs_before_the_first_chunk_loads`,
  `the_vm_takes_the_configured_limits`,
  `a_budget_error_fails_only_that_call_and_the_trigger_stays_enabled`.
- `scripts.rs`: `the_mesh_origin_snaps_to_the_vision_anchor_in_1000_m_steps`,
  `a_coordinate_truncates_toward_zero`, `load_range_rounds_down_and_is_never_below_one`,
  `a_monster_fills_its_load_range_plus_one_cells`,
  `a_script_vision_level_on_a_monster_wins_over_its_row`,
  `a_region_fills_its_bounding_cells_plus_one`,
  `a_missing_monster_row_ends_the_fill`, `cells_outside_the_map_are_skipped`,
  `groups_at_reads_one_cell_of_each_of_the_four_meshes`,
  `only_normal_and_little_remote_cells_count_as_a_coordinate_change`,
  `a_half_remote_gadget_fills_with_the_configured_level`.
- `load.rs`: `a_moved_anchor_loads_the_groups_near_it`, `a_removed_anchor_lets_its_groups_unload`,
  `an_anchor_move_inside_the_same_load_cells_does_not_reload`,
  `an_anchor_move_across_a_load_cell_inside_one_sight_cell_reloads`,
  `a_reload_region_reloads_on_the_next_anchor_move`,
  `a_vision_type_group_loads_only_while_a_scene_player_holds_its_type`,
  `a_vision_type_change_alone_does_not_reload`,
  `scene_enter_done_sends_one_suite_notify_with_every_npc_group`,
  `scene_enter_done_sends_an_empty_suite_notify_without_npc_groups`,
  `only_a_group_with_npcs_sends_a_suite_notify_on_load`,
  `a_dynamic_group_loads_only_while_registered`,
  `a_dynamic_group_unregistered_and_registered_at_once_stays_loaded`,
  `unregistering_a_replacing_group_brings_the_replaced_one_back`,
  `a_registered_dynamic_group_unloads_out_of_range_after_the_delay`,
  `a_despawned_scene_drops_its_groups_without_touching_a_live_copy`,
  `a_despawned_scene_drops_its_groups_at_once`,
  `the_unload_pass_drops_groups_of_a_scene_root_despawned_directly`,
  `a_single_load_group_loads_only_out_of_coop`,
  `a_multi_load_group_loads_only_in_coop`,
  `a_replaced_group_unloads_when_its_replacement_loads`,
  `groups_out_of_range_unload_after_the_delay`,
  `a_group_with_a_world_level_limit_activity_still_loads`,
  `a_group_a_met_cond_of_the_owner_forbids_does_not_load`,
  `a_met_cond_of_a_guest_does_not_forbid`,
  `only_a_forbid_group_meet_exec_holds_a_group_back`,
  `a_group_named_again_in_one_cond_keeps_its_first_mention`,
  `unload_passes_respect_the_per_pass_cap`,
  `a_load_that_picks_another_suite_cleans_the_saved_state`,
  `a_target_inside_the_refresh_period_keeps_the_saved_suite_and_its_last_refresh`,
  `a_saved_suite_the_script_lacks_loads_no_suite_and_cleans_the_saved_state`,
  `a_saved_suite_past_its_refresh_period_is_picked_again_and_cleaned`,
  `a_saved_suite_inside_its_refresh_period_is_kept`,
  `a_ban_refresh_suite_outlives_its_refresh_period`,
  `a_refresh_id_without_a_policy_row_never_expires`,
  `a_load_past_the_refresh_period_raises_group_load_with_param1_set`,
  `a_load_inside_the_refresh_period_raises_group_load_with_param1_clear`,
  `a_load_that_keeps_the_saved_suite_keeps_the_saved_state`.
- `ability.rs`: `the_group_plugin_alone_installs_the_trigger_event_executor`,
  `a_from_group_trigger_event_notifies_the_source_group_with_truncated_params`,
  `a_trigger_event_without_a_param_num_passes_zeros`,
  `a_specific_group_trigger_event_notifies_each_listed_group`,
  `a_gadget_trigger_event_on_a_member_without_a_controller_notifies_nothing`,
  `a_call_type_whose_feature_is_not_built_notifies_nothing`,
  `a_trigger_event_aimed_by_is_target_takes_the_target_group`.
- `persist.rs`: `a_group_round_trips_through_the_block_store`,
  `unloading_a_changed_group_marks_its_block_dirty`,
  `collect_dirty_blocks_returns_each_dirty_block_once`,
  `an_elapsed_refresh_policy_resets_the_suite_at_load`,
  `instance_groups_round_trip_through_group_seeds`,
  `a_dungeon_group_without_seeds_never_dirties_a_block`,
  `a_dungeon_group_keeps_its_state_while_the_dungeon_lives`,
  `a_room_group_keeps_its_state_through_the_block_store`,
  `a_room_group_keeps_its_state_after_the_room_despawns`,
  `a_room_group_unloading_when_the_room_despawns_still_saves`,
  `a_home_group_without_seeds_resets_after_an_unload`,
  `a_home_group_with_attached_seeds_keeps_its_state`.
- `records.rs`: `group_cleared_is_false_while_a_tide_runs`,
  `a_monster_killed_by_kill_extra_suite_is_recorded_and_clears_the_group`.
- `api.rs`: `set_group_dead_is_false_without_an_entry_or_when_already_dead`,
  `a_recovered_dead_group_is_no_longer_dead`,
  `find_or_load_loads_an_entry_once_and_never_a_dead_or_unregistered_one`,
  `find_or_load_skips_a_group_whose_replacement_is_loaded`,
  `find_or_load_refuses_a_group_of_the_other_mode`,
  `find_or_load_inside_a_lua_call_loads_the_chunk_in_the_call`.
- `suite.rs` (flow): `a_flow_group_loads_into_its_init_suite_disk`,
  `go_to_flow_suite_swaps_monsters_gadgets_and_triggers_and_keeps_regions`,
  `go_to_flow_suite_refuses_the_current_suite_a_missing_disk_and_a_plain_group`,
  `set_flow_suite_only_sets_the_suite_the_next_load_enters`,
  `add_extra_flow_suite_complete_spawns_disk_states_and_default_script_states`,
  `remove_extra_flow_suite_complete_spares_a_gadget_whose_state_moved_on`,
  `kill_extra_flow_suite_kills_its_members_and_drops_its_triggers`,
  `a_refresh_of_a_flow_group_enters_its_disk_and_raises_group_refresh`,
  `a_flow_group_refreshed_to_next_goes_back_to_its_init_suite`,
  `go_back_suite_returns_to_the_init_suite_and_refuses_random_or_endless_groups`.
- `persist.rs`: `a_flow_group_saves_only_its_suite`,
  `a_monster_made_outside_the_suites_comes_back_at_load_unless_it_died`,
  `a_load_onto_another_suite_forgets_the_monsters_made_outside_it`.
- `dynamic.rs`: `a_removed_pattern_group_unloads_and_frees_its_id`,
  `pattern_ids_wrap_after_9999_and_skip_live_ones`,
  `a_second_pattern_group_for_one_parent_quest_is_refused`,
  `find_group_looks_in_the_pattern_groups_second`.
- `group.rs`: `a_player_leaves_group_viewers_when_its_last_member_leaves_view`.

Integration, `src/open-shen-game/tests/groups.rs`, against a hand-written pack with one camp group:
`a_chest_group_unlocks_after_its_monsters_die`, `a_group_reloaded_after_logout_keeps_its_state`,
`a_room_group_keeps_its_chest_state_after_the_room_despawns`,
`a_room_group_unloading_when_the_room_despawns_keeps_its_chest_state`.

In-game checks live in `docs/CATALOGUE.md` under the feature each proves:

- `load.rs`: WLD-106, WLD-108, WLD-119.
- `suite.rs`: WLD-227, WLD-125.
- `persist.rs`: WLD-146.
- `region.rs`: WLD-136.
- `timer.rs`: WLD-135.
- `trigger.rs`: WLD-131.

## References

- hk4e-sources: `gameserver/src/group/group.cpp` (`init`, `findInitSuiteIndex`, `refresh`,
  `refreshSuiteIndex`, `setSuite`, `cleanSuite`, `goToGroupSuite`, `addExtraGroupSuite`,
  `killExtraGroupSuite`, `isTriggerEventMatch`, `isRegionEventMatch`, `handleEvent`,
  `processCachedEvent`, `addScriptTimer`, `initTimeAxis`, `TimeAxis::onTimerCue`,
  `onGroupMonsterDieEvent`, `fromBin`, `toBin`, `createDummyRegion`),
  `gameserver/src/scene/player_view_mgr.cpp` (`onTimer`), `gameserver/src/group/group.script.hpp`
  (`internalHandleEvent`: two-phase evaluation, counts, `ChallengeComp::onTriggerFired`),
  `gameserver/src/group/monster_tide_comp.cpp`, `gameserver/src/group/pool_monster_tide_comp.cpp`,
  `gameserver/src/scene/scene_block_group_comp.cpp` (`isGroupValid`, `isGroupVisionTypeValid`,
  `onPlayerEyePosChange`, `getLoadGroupsWithinSight`, `unloadInvalidGroups`, `unloadGroup`,
  `registerGroups`, `createPatternGroup`, `genPatternGroupId`, `findPatternGroupByParentQuest`),
  `hk4e_data/src/scene_script_config.cpp` (`rewriteGridMapBeginPosAndSize`,
  `initStaticGroupLoadMesh`, `getGridLoadRange`, `getCoordinate`, `isCoordinateChanged`,
  `fillGroupToLoadMesh`, `calGroupLoadGrid`, `getLoadGroupIdVecFromPos`),
  `hk4e_data/src/group_script_config.cpp` (`rewriteGroup`, `getVisionLevel`),
  `gameserver/src/scene/scene.cpp` (`isGroupVisionTypeValidInScene`),
  `gameserver/src/scene/region.cpp` (`tryReloadGroupOnNextPlayerMove`),
  `Group::onExitPlayerView` in `group.cpp`, `gameserver/src/scene/groups_replacement_mgr.cpp`
  (`doReload`),
  `gameserver/src/player/block_data.cpp`, `hk4e_data/src/script_lib_base.cpp` (constant tables,
  `Event` fields), `hk4e_data/src/txt_data_auto/ComponentDefines/CommonScriptConfig.gen.cpp`
  (`EventType` values), `hk4e_proto/src/server_only/bin.block.pb.cc` (`GroupBin`, `BlockBin`).
- Grasscutter: `src/main/java/emu/grasscutter/scripts/SceneScriptManager.java`,
  `scripts/SceneTimeAxis.java`, `scripts/service/ScriptMonsterTideService.java`,
  `scripts/constants/EventType.java`, `game/world/SceneGroupInstance.java`.
- AstaPS: `src/main/java/emu/grasscutter/scripts/SceneScriptManager.java`,
  `scripts/RegionMembershipTick.java`, `scripts/SceneTimeAxis.java`.
- AstaPS-Resource: `Scripts/Scene/groups_replacement.lua`, `Scripts/Scene/3/scene3_block3001.lua`.
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_scene.proto` (`GroupSuiteNotify`,
  `GroupUnloadNotify`, `ExecuteGroupTriggerReq`, `ClientScriptEventNotify`).

## Tasks

- [x] Crate skeleton `crates/open-shen-world-group` (Cargo.toml, `src/lib.rs`, `PLUGIN`), added
  to the workspace and `crates/INDEX.md`; `error.rs`.
- [x] `consts.rs`: code-table tests red, then `EventType` and the constant tables.
- [x] `group.rs`: `Group`, `GroupIndex` hook, `FromGroup`, `GroupMembers`, `GroupViewers`
  through 040's `ViewHooks`.
- [x] `PatternGroupIndex` and its hooks, with the pattern groups (M5), on fixtures.
- [x] A pack path for the pattern group scripts (079#random-tasks-and-encounter-quests) and their
  chunk loader in 019, filling `PatternScripts` in the game. Built: `load_pattern_scripts` in
  `dynamic.rs` reads `Scripts/RandTask/pattern_<id>.lua` through 019's `load_group_at`, and
  `src/open-shen-game/src/preset.rs` fills `PatternScripts`; the scripts stay server data. The
  path is the human's (11-28-2026).
- [x] `trigger.rs`: matching and two-phase tests with a recorder host, then `evaluate`.
- [x] `vm.rs` and `event.rs`: queue, `CurrentCall`, first-build, budget, panic and nested-use
  tests, then `ScriptInputs`, `ensure_vm`, `ScriptVm`, `CurrentCall`, `VmInstallers`, `raise`,
  `dispatch`.
- [x] `spawn.rs` and `records.rs` with a test builder.
- [x] `suite.rs`: pure `refresh_suite_index` tests, then `set_suite`, `create`, extra suites.
- [x] `variable.rs`, `timer.rs` (paused-time tests), `tide.rs`, `region.rs`.
- [x] `pool_tide.rs`: pool monster tides, their scene 3 pools and `SpawnSource::PoolMonster`.
- [x] `scripts.rs` and `load.rs`: load mesh, coordinate, reload and validity tests, then
  `GroupLoadMesh`, `GroupReload`, `load_around_anchors`, `update_group_loading` and the
  `SceneEnterDone` subscriber.
- [x] Ask 019 for `RegionScript.is_trigger_reload_group` and `MonsterScript.vision_level`, and
  040 to rewrite `LoadAnchor.pos` on every eye position change (Loading and unloading): 019
  reads `vision_level` and tasks the reload flag, 040 moves the anchor on every eye move.
- [x] `MonsterRow.vision_level` in 017 under its rule, tests first; `WorldSpawnRow` is 049's.
- [x] `VISION_LEVEL_HALF_REMOTE` (64 7.2 gadget rows): 040 carries the level at its inferred
  range and width (079#vision-level-grid-widths-and-ranges). `half_remote_level` stays for a level
  name 040 lacks (`RowLevel::Unknown`, none in 7.2), since dropping the key would refuse configs
  that set it (agent).
- [x] `persist.rs` and `proto/save.proto`: round-trip and dirty tests, then the two entries and
  `GroupSeeds`.
- [x] `dynamic.rs`: dynamic, daily task and replacement tests.
- [x] Pattern groups and their id counter (M5): `create_pattern_group`, `remove_pattern_group`,
  `GroupOrigin::Pattern`, the three `GroupError` variants; tests first.
- [x] Official `createPatternGroup`'s `position` and `revise_level` arguments. Built:
  `PatternPlace { pos, revise_level }` on `create_pattern_group` (`dynamic.rs`).
- [x] `ability.rs`: the `ServerLuaTriggerEvent` executor.
- [x] Tell 032 that `PlayerEnteredRegion` is world-group's and that executors call
  `snapshot_groups` and `load_instance_groups`; tell 053 about `CurrentCall` and `VmInstallers`
  (push one installer, run nothing); tell 030 to insert `ScriptInputs`. Done: 032 names
  `PlayerEnteredRegion`, 053 `CurrentCall` and `VmInstallers`, `src/open-shen-game/src/preset.rs`
  holds `ScriptInputs`; the group snapshot calls sit in
  `crates/open-shen-world-dungeon/src/persistent.rs` (050).
- [x] Packet handler `ExecuteGroupTriggerReq`.
- [x] Packet handler `ClientScriptEventNotify`; `PLATFORM_ARRIVAL` waits on monster routes.
- [x] `INDEX.md` with the in-game items; full gate.
- [x] Integration tests against a hand-written pack, in `src/open-shen-game/tests/groups.rs`
  (world-group cannot dev-depend on world-gadget, which depends on it).
- [x] `RefreshPolicyExcelConfigData` in 017, then the `refresh_id` step of `load_group`.
- [x] The game inserts `RefreshZone` from its day zone (`[game.daily] timezone`), so
  daily and weekly policies count days there and not in UTC.
- [x] `GroupOrigin::Overlay` and `OverlayGroups` in `load.rs`, the load side of 049's
  `WorldSpawns` overlay (tests in world-gadget's `world_spawns.rs`).
- [x] The game builds `OverlayGroups` with 049's `overlay_groups` and inserts it when
  `[game.world] world_spawns` is on, asking for `Area::WorldSpawns` only then.
- [x] `find_or_load_group` finds an overlay group.
- [x] `persistent_extra` members (proto field 12), with 053's persistent `CreateMonster`.
- [x] `GroupLoadMesh::fill` reads `MonsterScript.vision_level` before the row level, tests first.
- [x] Region enter of `is_trigger_reload_group` sets `GroupReload.requested`, with
  `a_reload_region_reloads_on_the_next_anchor_move`.
- [x] Region `vision_type_list`: add and remove the player's types through 040's
  `add_region_group_vision_types` and `del_region_group_vision_types` (waits on 040).
- [x] The big region eye point: `clear_eye_point` when the avatar leaves (waits on 040's
  `PlayerEyePoint`).
- [x] Vision type load gate against 040's `GroupVisionTypes` (waits on 040); until then a
  non-zero `vision_type` with `is_load_by_vision_type` never loads.
- [x] Insert 040's `GroupVisionType` on a member of a group with a non-zero `vision_type` before
  it is placed (in `spawn_member` or the member builders). Built: `spawn.rs`'s `placeholder`,
  monsters and gadgets only.
- [x] `weathers` load gate against the climate at the group's `pos`, through 039's `climate_at`,
  with `a_weathers_group_loads_only_where_the_climate_is_listed`.
- [x] Region sources other than avatars, for regions whose triggers name one.
- [x] Script support for 053's group and region classes: `find_or_load_group` with the deferred
  chunk, dead group calls, `is_group_registered`, `add_default_trigger`, temp values,
  `create_variable`, millisecond time axes and `end_all_time_axes`, `CurrentCall.trigger`.
- [x] Tests `group_cleared_is_false_while_a_tide_runs` and
  `an_anchor_move_across_a_load_cell_inside_one_sight_cell_reloads`.
- [x] Flow groups (`io_type`, `suite_disk`) and their suite calls, tests first.
- [x] A synchronous chunk load from `&Lua` in 019, so `ExecuteGroupLua` runs a group loaded by
  the same call, as official.
- [x] `go_back_suite` (official `rollback`) and `is_logic_state`, tests first.
- [x] `life_cycle` on a game hour change: checked, nothing to build. Official 3.4
  `SceneBlockGroupComp::onGameHourChange` only logs; the window is read by `isGroupValid` on the
  next load pass, as `is_valid` already does.
- [x] `load_strategy` (`GROUP_LOAD_SINGLE`, `GROUP_LOAD_MULTI`): official
  `isGroupLoadStrategyValid` in `isGroupValid` and `findGroup`, against `WorldState.mode`.
- [x] Recover the 7.2 cmd id of `ExecuteGroupTriggerRsp`, then answer `ExecuteGroupTriggerReq`
  with a retcode through `on_request`, as official.
- [x] 039's `InfoHooks::despawning`, so a despawned scene's groups are saved while their members
  exist and drop at once instead of on the next unload pass.
- [x] Suite `clean` runs `clean_for_refresh` before its member loop, tested by 048's
  `a_clear_refresh_after_a_kept_one_closes_the_opened_chest_again`.
- [x] `RemoveMode::KillIfAlive` with `MemberBuilders::alive`, tests first.
- [x] `run_lua_call` for 053's gadget controller calls; `lua_running` reads `RunningLua`, which
  trigger calls and `run_lua_call` both insert.
- [x] Install 045's `LuaCallHooks::group_member` at init (`group::lua_member`, from `FromGroup`),
  so an ability Lua call keeps its source's group and config id after the source despawns.
- [x] The one-off check (`records.rs`) also takes a gadget 017's `ViewpointOneoffs` lists (048
  "Viewpoints"), tested by 048's viewpoint tests.
- [x] [12-02-2026] Check that a started play stops once its owner logs out: the idle Big world
  stays loaded (`idle_unload_ms`) and co-op's `left` only turns it single, so the play stops only
  if its group unloads (world-gadget `play::on_leaving`); official destroys the world, so the
  owner's relog must not re-join that battle (FEA-386's halfway join).
- [x] Leaving hook order: `group::on_member_leaving` runs before world-gadget's leaving hooks,
  where official runs `Group::delEntity` after the disappear and `checkRegion`; move it last if
  another leaving hook comes to read `GroupMembers`.

## Open questions

1. Answered 2026-11-19, see Progress: avatars and player-controlled entities only.
2. Answered (human, 11-26-2026): keep as built. A `PlayerControlled` entity: does it send `param2` as its own category or as an avatar, and
   does it request the reload of a `reload_groups` region? It depends on post-3.4 behaviour not
   recovered from the 7.2 client. Built: its own category, no reload (agent). Its release
   raising `LEAVE_REGION` is answered (human, 2026-11-19), see Progress.
3. Answered (human answer 2026-11-26): `[game.groups] unlisted_npc_born` is on by default (see
   the decision at the top of this plan). Superseded 2026-12-14 (human): off by default. The init suite of a `SceneNpcBorn` group no block lists
   (75 in scene 3, 301001007 with Madame Ping among them) still lives in Lua only official holds
   (079); suite 1 when the group's born entries list it stays a guess until a `GroupSuiteNotify`
   per group settles its suite.

## Progress

- [11-17-2026] (19:35:45) Human answers applied: the official group load mesh and vision type gate
  are ported, and the reload check runs on every eye move as official `onPlayerEyePosChange` does
  (046#Q1); 040 is asked to rewrite `LoadAnchor.pos` on every eye position change. Review fixes:
  overlay groups get their own `GroupLoadMesh::build` input; `VISION_LEVEL_HALF_REMOTE` takes the
  configurable `half_remote_level` (default Normal) until recovered, a task, not an open question.
- [11-17-2026] (22:14:11) Review fix: the data note says 7.1-era data never sets
  `is_trigger_reload_group` (its one assignment is required by no script and indexes a
  positional list).
- [11-17-2026] (22:14:11) Review fix: `MonsterRow.vision_level` is this plan's to add under 017's
  rule and `WorldSpawnRow` is 049's; the asks to 019 and 040 are answered and ticked.
- [11-18-2026] (14:33:51) M2 built in `crates/open-shen-world-group`: groups, suites, triggers, the event queue and Lua call convention, variables, timers, tides, regions, loading and persistence. Left for other stages: `ability.rs` (045 executors), challenges (047), `ClientScriptEventNotify` (048), pattern and overlay groups, the refresh policy, region vision types and the eye point (040), and the integration tests.
- [11-18-2026] (16:47:38) Review fixes: a despawned scene's groups drop on the next unload pass
  and a group's chunk unloads only when no scene holds its id; load and store share one seeds
  rule (dungeon and home scenes seeds, world and room scenes blocks); `FromGroup` carries the
  member kind so `on_member_died` works after the despawn; `CurrentCall` is cleared on a panic
  and nested VM use fails with `LuaRunning`; a scene reloads after an unload it still needs;
  dynamic groups unload out of range; suite and unload notifies only for groups with NPCs, as
  official; Design signatures and new public API brought in line with the code.
- [11-18-2026] (16:59:56) Review fixes: a despawned room's groups are saved into `BlockStore`
  on the drop (`Group.scene_kind` records the store at load); home groups are runtime only
  unless 052 attached seeds, as official home `saveGroupToBin` saves nothing; the `ensure_vm`
  signature and vm tasks wording match the code.
- [11-18-2026] (18:21:04) Follow-ups from 048 and 053: suite `clean` cleans the records before
  its reverts, so a kept chest under `ChestRecords::Clear` closes again instead of staying opened;
  `RemoveMode::KillIfAlive` kills a member only when the builders' new `alive` hook says it lives
  (053's `KillGroupEntity` policy path), and leaves anything else, regions included, in its group.
- [11-18-2026] (18:47:36) Review fixes: `kill_extra_suite` removes with `RemoveMode::KillIfAlive`,
  as official `Group::killExtraGroupSuite`, so an HP-less gadget survives `KillExtraGroupSuite`;
  the fill's missing-row rule is unchanged, and the empty monster rows it stops on are 030's Task.
- [11-18-2026] (19:00:25) Second review fixes: `kill_extra_suite` removes an extra suite's NPCs
  silently instead of passing them `KillIfAlive`; `RemoveMode::Kill` gives a member `alive`
  rejects no death, and the missing `deleted_entity_record_map_` is recorded.
- [11-18-2026] (19:27:56) 049 build: world-gadget's `MemberBuilders` now build monsters (`ANY_MONSTER_LIVE` on
  spawn, tide monsters the same way) and NPCs; `alive` answers true for a monster until it is
  killed and false for gadgets and NPCs, so `KillIfAlive` and `Kill` run 049's death pipeline
  for monsters, which calls `on_member_died` after the `VISION_DIE` despawn. The game fills
  `MemberLevels.monsters`, closing the monster fill gap. `GroupOrigin::Overlay` is still not built
  (049's `WorldSpawns` overlay, skipped below in 049).
- [11-18-2026] (19:47:04) 049 review fix: the fill's monster loop takes the script's
  `vision_level` before the `MonsterRow` level, as the member level rule above and the gadget
  loop already did.
- [11-18-2026] (21:08:21) Startup fix: the 7.2.0 pack's group script load outlasted the
  all-in-one's world ready wait. The fill pushed every member's square through a `BTreeSet`;
  it now clips each square to the map and pushes the per-row union once per group, as official
  `fillGroupToLoadMesh` checks `back()` (same cells, same order). `load_scene_scripts` keeps its
  signature: scene and block scripts on the startup `Vm`, group loads on it and its `Vm::fork`s
  (019), one mesh per scene per thread, results in listing order. The pack's script compile runs
  one compiler state per thread too.
- [11-18-2026] (21:16:55) Startup fix review: the parallel group load, mesh build and
  script compile spawn with `thread::Builder` and run the first worker on the calling thread, so
  a refused spawn logs a warning and the work runs on fewer threads instead of panicking.
- [11-18-2026] (22:03:19) 049's `env_animal::capture` writes `GroupRecords::dead` for a caught
  env animal, the one removal that stands in for official `Group::delEntity`'s record.
- [11-18-2026] (23:07:11) `insert_loaded_blocks` keeps a block the store already holds, so a login
  into a world still running never puts older rows over newer state
  (`a_loaded_block_never_replaces_one_the_store_holds`). The block store now reaches dbgate
  through 031's block saves; before that every group record was lost with its world task.
- [11-18-2026] (23:48:31) `BlockStore::blocks` lists every held block for 031's save-wait entry.
  031 now starts a fresh world for a login loaded from dbgate, so `insert_loaded_blocks` keeps a
  held block only on a save-wait login into a world still running, where the store is current.
- [11-19-2026] (00:17:33) 048's `gadget::record_left` now writes that record, for 049's monster
  capture and for a gadget env animal's catch, far-away death and escape.
- [11-18-2026] (23:42:47) Script support for 053 slice B: `find_or_load_group` (official
  `Scene::findGroup`) loads while Lua runs from the cached script and loads the chunk on a
  private `LoadChunk` signal after the call; `set_group_dead` returns whether it set, with
  `is_group_dead`, `recover_dead_group` and `is_group_registered`; `add_default_trigger`;
  unsaved `TempValues`; `create_variable`; time axes take milliseconds, allow equal points (the
  axis stalls, as official) and carry the loop count and owner uid; `end_all_time_axes`;
  `CurrentCall.trigger`. Regions track the entity types their triggers name, and an
  `is_trigger_reload_group` enter requests a reload. Flow groups wait on 019.
- [11-19-2026] (00:13:58) Slice B review fixes: regions track only avatars, monsters, NPCs and
  gadgets, so a source `"0"` region skips weapons and team entities; a default trigger goes by
  name with a dropped suite that lists it, and with a go to the main suite that does not; the
  sight-cell reload test moves the avatar's eye; the call signatures take `TriggerCall`.
- [11-19-2026] (00:26:02) Review fixes: a go to the current main suite keeps default triggers, as
  official `goToGroupSuite` changes nothing there; non-avatar region entry is marked as a
  post-3.4 extension under open question 1; the sight-cell reload test keeps every sight cell.
- [11-18-2026] (23:59:33) `ClientScriptEventNotify` handled in `packet.rs` as official 3.4: event
  types 10, 25 and 2701 only, the source any group member of the sender's scene (no visibility
  check, official has none), the first three `param_list` entries as `param1` to `param3`, and
  `AVATAR_NEAR_PLATFORM`'s `param1` the source's config id. `PLATFORM_ARRIVAL` is dropped: official
  raises it only for a monster on a point array route. 4 tests, seen failing on a `todo!()` stub.
- [11-19-2026] (00:49:52) Design for the M2 sweep gaps (branch `feat/world-group-sweep-gaps`):
  - Scene despawn hook: 039's `despawn_scene` emits `SceneDespawned { scene, scene_id }` after the
    scene entity is gone; `load::on_scene_despawned` runs the orphan drop the unload pass ran, and
    the pass stops sweeping. Test `a_despawned_scene_drops_its_groups_at_once` (settle, no time).
  - `load_strategy`, official `isGroupLoadStrategyValid` (in `isGroupValid` after the dead check
    and in `findGroup`): `GROUP_LOAD_SINGLE` (1) never loads while `WorldState.mode` is `Multi`,
    `GROUP_LOAD_MULTI` (2) never while `Single`, anything else always. 159 7.2 groups set 1.
    Tests `a_single_load_group_loads_only_out_of_coop`,
    `a_multi_load_group_loads_only_in_coop`, `find_or_load_refuses_a_group_of_the_other_mode`.
    An already loaded group of the other mode unloads on the next reload, as official.
  - Integration tests in `src/open-shen-game/tests/groups.rs` (world-group cannot dev-depend on
    world-gadget, which depends on it): `a_chest_group_unlocks_after_its_monsters_die` (real
    scene, group, gadget and script plugins; `GetGroupMonsterCount` and
    `SetGadgetStateByConfigId`) and `a_group_reloaded_after_logout_keeps_its_state` (dirty blocks
    through `seal_block` and `open_block` into a fresh world's `insert_loaded_blocks`).
  - `ExecuteGroupTriggerRsp`, `VISION_LEVEL_HALF_REMOTE` and the `weathers` gate: findings below,
    nothing built that needs a value not recovered.
- [11-19-2026] (00:58:24) M2 sweep gaps built: 039's `SceneDespawned` drops a despawned scene's
  groups at once (the unload pass no longer sweeps), `load_strategy` gates `is_valid` and
  `find_or_load_group` on the world mode, and the two integration tests run in
  `src/open-shen-game/tests/groups.rs` (both already green against the built code; each was seen
  failing with its rule broken: the camp's count condition, the block insert after the logout).
  Not built, findings:
  - `ExecuteGroupTriggerRsp`: not recoverable statically. The 7.2 client sends
    `ExecuteGroupTriggerReq` (28215) fire and forget from its one caller and handles responses by
    cmd id, not by type, so nothing in the binary names the Rsp class; 314 unmapped 7.2 commands
    carry only `retcode`, and the dump and AstaPS have no id. The handler stays on `on_notify`
    and answers nothing, which the client never waits on.
  - `VISION_LEVEL_HALF_REMOTE`: the 7.2 client's level enum gives it code 6 (`VISION_LEVEL_NUM`
    7), but its per level distance table has five entries (Normal to Nearby) and returns a
    default past them, and no server grid width or range is in the client. `half_remote_level`
    stays until a width and range are recovered from another source.
  - `weathers`: official checks the climate of the weather area holding the group's `pos`
    (`Scene::findWeatherByPosition`, 0 with no area). Each area's default climate is already in
    039 (`WeatherExcelConfigData.default_climate`, as `set_weather_area` maps it), which is what
    official `WeatherArea::refreshWeatherArea` takes on the first refresh. The gate waits only on
    the weather area by position: a table for the pack's
    `Scripts/Scene/<s>/scene<s>_weather_areas.json` (`area_id` plus an xz polygon, 348 areas in
    scene 3) and official `findWeatherAreaByPosition` (weather grid, height areas). The later
    `randWeather` refresh over `WeatherTemplateExcelConfigData` is a refinement, not a blocker.
    The 7.1-era scripts set `weathers = { 0 }` on 5 groups only, so the gate stays closed.
- [11-19-2026] (01:19:01) Review fixes: the `SceneDespawned` event is replaced by 039's
  `InfoHooks::despawning`, run by `despawn_scene` before its member loop, so a room group's
  gadget parts are saved while the gadgets still exist (an opened chest stays opened after the
  room despawns, also when the group was already unloading); tests
  `a_room_group_keeps_its_chest_state_after_the_room_despawns`,
  `a_room_group_unloading_when_the_room_despawns_keeps_its_chest_state` and
  `despawning_hooks_run_while_the_scene_members_exist`. The unload pass sweeps orphans again as a
  backstop (`the_unload_pass_drops_groups_of_a_scene_root_despawned_directly`). The `weathers`
  findings now say each area's default climate is already in 039; only the weather area by
  position is missing.
- [11-19-2026] (01:30:09) The design test lists now name the four tests the review fixes
  added, in 046 (`load.rs`, the game integration line) and 039 (`info.rs`).
- [11-19-2026] (01:12:37) Open question 1 answered by the human: "Avatars + player-controlled
  only" (post-3.4 players can become non-avatars, such as possession or transform entities, and
  those enter regions; plain monsters and gadgets do not). `update_regions` now takes avatars and
  entities carrying the new `PlayerControlled(Uid)` hook, and drops the per-trigger source
  tracking (`RegionSources`), so a monster in a source `"2"` region raises no `ENTER_REGION`.
  Missing for the non-avatar part: no transform or possession state exists in world-scene or any
  plan, so nothing inserts `PlayerControlled` yet; the plan that builds that state inserts it on
  the driven entity and removes it on release. `Authority` is not it: it names the simulating
  client of every monster too.
- [11-19-2026] (01:36:40) Review fixes: regions take each player's current avatar
  (`CurrentAvatar`), not every avatar entity, so a team's hidden avatars never enter and a switch
  hands the old avatar's regions to the new one silently, as official `VISION_REPLACE`; test
  `switching_avatars_inside_a_region_moves_membership_without_an_event`, seen failing first. The
  `PlayerControlled` text now says what the code does (its own `param2`, no reload, silent
  release), and those three choices are open question 2.
- [11-19-2026] (01:36:40) "Catalogue wins" (002): `persistent_extra` is now in this plan's M2
  slice, for 053's persistent `CreateMonster`.
- [11-19-2026] (01:43:15) Review fix: the switch hand-off no longer needs the old avatar in the
  scene, so a team change that drops the current avatar (`take_off` strips its `InScene`) moves
  membership silently instead of raising a second ENTER; test
  `a_team_change_dropping_the_current_avatar_moves_membership_without_an_event`, seen failing first.
- [11-19-2026] (01:19:03) 048 agent (`feat/world-gadget-sweep-gaps`): `load.rs` has
  `GroupLoadHooks`, two lists of `fn(&mut World, Entity)` that `load_group` calls with the group
  root, `restored` between the save restore and the suite pick (step 2 to 3; official
  `refreshDeletedGatherInfo`) and `created` after the suites spawn, before `GROUP_LOAD` (step 5
  to 6; official `initEntity`'s saved gadgets). 048 pushes its due gather refresh and its spawn of
  saved gadgets no suite holds. Wiring only, so no test here; 048's tests cover both.
- [11-19-2026] (01:42:53) 048 agent review fixes: `load_group` expires one-off records right
  after the save restore, before the `restored` hooks, so 048's gather refresh sees only live
  records. `GroupLoadHooks` gained `cleaned`, run by the load's suite pick only when it changes
  the saved suite (official `Group::init` calls `cleanBin` then); 048 pushes its drop of the
  saved parts. 048's tests cover both.
- [11-19-2026] (01:53:54) 048 agent second review fixes: a load whose suite pick changes the
  saved suite runs the rest of official `cleanBin(this, 0)` before the `cleaned` hooks, so
  variables reset except `no_refresh` ones and the chest records and saved trigger counts clear;
  a saved suite the script no longer has loads as suite 0 and is cleaned the same way, as official
  `findInitSuiteIndex` returns 0 there. Step 3 lists what of `cleanBin` is not ported. 3 tests,
  2 seen failing before the fix (the third is a guard).
- [11-19-2026] (03:20:49) M2 re-sweep (`feat/world-group-flow-suites`): flow groups as official
  `goToFlowSuite`, `initFlowGroup`, `flowToBin` and the three extra flow suite calls, with
  `MemberBuilders::state` and `set_state`; `GROUP_REFRESH` now carries the new suite in `param1`;
  the chunk of a group loaded during a Lua call loads in that call; `go_back_suite`;
  `is_logic_state`; save field 12 holds the live monsters, respawned outside the suite at load.
  `life_cycle` needs no hour-change reload: official only logs it.
- [11-19-2026] (03:47:51) Review fixes (`feat/world-group-flow-suites`): a `GroupMembers` change
  dirties the group state; a flow refresh keeps kept gadgets' states; flow platforms start at
  `route_index`; every flow load runs the `cleaned` hooks; the flow pick text matches the code.
- [11-19-2026] (03:55:05) Second review fixes (`feat/world-group-flow-suites`): a flow disk's
  `route_id` of 0 keeps the script's route; the 144004005 route point check names a reload.
- [11-19-2026] (03:01:09) `weathers` gate built on `feat/world-group-weather-gate`: `is_valid`
  rule 6 asks 039's `climate_at` with `GroupLoadMesh::normal_cell` of the group's `pos`. Tests
  `a_weathers_group_loads_only_where_the_climate_is_listed` and
  `the_normal_cell_of_a_position_is_its_mesh_square_and_none_off_the_map`, seen failing first. In
  the 7.2 pack the five `weathers = { 0 }` groups land as: 111101113, 111101140 and 111101142
  (scene 1) have no weather area and now load; 133217118 sits in open area 3118 (sunny above
  205 m) and stays out; 133212197 is `dynamic_load`, which skips the rule. Official reloads
  nothing on a weather change, so the gate is re-checked at each reload only.
- [11-19-2026] (03:19:52) `weathers` review fixes: 039's `climate_at` closes an area with any
  row not `isDefaultValid`, as official `initWeatherArea` does (no 7.2 area mixes the two, so the
  five groups land as before). The in-game check for 111101113 now expects an empty suite 1, and
  a scene 3 check for 133217118 staying out is added.
- [11-19-2026] (03:27:32) `weathers` second review fix: `is_valid` logs each gated group's
  climate and verdict at debug (`passes` or `held back`), so both in-game checks quote a line
  the server really writes.
- [11-19-2026] (03:05:11) 049 and 053 (`feat/world-gadget-gear-state-time`): `SpawnSource::ScriptMonster {
  script, born }` for the `ScriptLib` monster creates, official `GroupEntityParam.is_from_script`
  with its born type; world-gadget's builder raises `ANY_MONSTER_LIVE.param2` 1 for it and for
  `TideMonster`. The two test spawners match it with `Monster`.
- [11-19-2026] (03:50:00) `ExecuteGroupTriggerRsp` recovered from the 7.2 client, correcting the
  00:58:24 finding: one client message class has exactly a string, a repeated int32 and an int32,
  the shape AstaPS gives the Rsp; its cmd id getter returns 1665, its string carries the
  obfuscated name of the Req's `source_name`, and its reader stores retcode from tag 0x60 (field
  12). Base gives it command 1724; the protocol maps it (`fix(proto-v72)`). The handler moved to
  `on_request` and answers official's retcodes, with official's 5 s per-member gap (`FREQUENT`).
  Tests `an_execute_group_trigger_req_raises_client_execute_and_answers_succ`,
  `a_members_second_request_within_five_seconds_is_frequent` and
  `a_request_for_an_unknown_entity_is_entity_not_exist`, seen failing on a `todo!()` stub. The
  visibility check stays, though official only looks the entity up in the scene.
- [11-19-2026] (04:03:46) `ExecuteGroupTriggerReq` drops the check that the sender can see the
  source entity: official only looks it up in the sender's scene, so an entity that just left
  the sender's view still runs its trigger. The first handler test, renamed
  `an_execute_group_trigger_req_on_a_member_the_sender_never_saw_answers_succ`, sends for a
  member the sender never saw; seen failing with `ENTITY_NOT_EXIST` before the fix.
- [11-19-2026] (05:04:39) 049 knock-on: monsters now hold point array routes (world-gadget's
  `MonsterRoute`, with a point id per route point), so `PLATFORM_ARRIVAL` from
  `ClientScriptEventNotify` is buildable once 049's open question 2 settles where it lives; the
  `packet.rs` comment now says the route is held above this crate.
- [11-19-2026] (05:25:24) `run_lua_call(world, body)` added for 053's gadget controller calls
  (`feat/script-gadget-lua-call`): it builds `ScriptVm` if needed, marks Lua running and lends
  the `Vm` to `body`. `lua_running` now reads the `RunningLua` marker that trigger calls and
  `run_lua_call` insert, not `CurrentCall`, so a controller call counts as running too.
- [11-19-2026] (05:18:50) From `fix/m2-resweep2-gaps`: flow disks read `platform_info` only for
  `MOVING_PLATFORM_USE_CONFIG`; replacement reads `is_replaceable` as above, with tests seen
  failing first. Official's Kahn ordering of replaceable groups (`ReplaceInfoMgr`) is not ported;
  the startup chain order stays.
- [11-19-2026] (11:11:54) `ScriptLib.AutoMonsterTide` is bound in script-world-gadget over
  `start_tide`, as official `ScriptLib::AutoMonsterTide` (`Scene::findGroup` on the group id, -1
  for an empty list or a `max_monster_count` above its length). `start_tide` now refuses an index
  that is running or paused (official `addMonsterTide` returns -1 for one it holds; it deletes a
  finished tide once its last monster is gone, so only such an index starts afresh). Tests
  `a_tide_index_still_running_or_paused_cannot_start_again`, `a_finished_tide_index_starts_afresh`,
  `auto_monster_tide_starts_a_tide_in_the_named_group`.
- [11-19-2026] (11:28:41) Review fixes on `fix/m3-followups`: a tide with `total_monster_count`
  0 is official's infinite tide (`is_infinite`): it refills with no cap and never finishes on
  kills. `start_tide` also refuses a finished index that still has a member alive (official
  calls `delMonsterTide` only once `cur_monster_config_id_map` is empty). Tests
  `tide_spawn_plan_has_no_cap_when_the_total_is_zero`, `a_tide_with_a_zero_total_refills_forever`,
  `a_finished_tide_index_with_monsters_alive_cannot_start_again`, each seen failing first.
- [11-19-2026] (12:35:12) 039 knock-on from `feat/world-scene-weather-areas`: world-scene's
  `set_weather_area` is removed; weather areas are per scene (`open_weather_area`,
  `close_weather_area`). `load::weather_cell` is installed as 039's `WeatherCells` hook by
  `PLUGIN`'s init, which every player's position weather needs, and the `weathers` gate passes
  `scene_weather_areas` to `climate_at`.
- [11-19-2026] (12:31:29) `finish_tide` (official `finishMonsterTide`: finished, then
  `MONSTER_TIDE_OVER` with `end_type` as `param1` and `created - alive` as `param2`) and
  `kill_tide` (official `delMonsterTide`: live members removed with `RemoveMode::Silent`, no
  death) for 053's `EndMonsterTide` and `KillMonsterTide`. A finished tide no longer finishes a
  second time when its last members die. Tests
  `a_finished_tide_raises_its_end_type_and_never_finishes_again` and
  `a_killed_tide_removes_its_members_without_a_death`, each seen failing on a `todo!()` stub.
- [11-19-2026] (16:22:15) On `feat/world-group-daily-revise`, the 060 follow-up: `DynamicEntry` keeps the first
  registration's revise level, `register_daily_task_groups` takes it, and `load_group` writes it
  to `GroupRecords::revise_level` when no save was restored; the game seam forwards
  `RegisterDailyTaskGroups.revise_level`, and 049's `group_spawn_level` adds the record to the
  spawn level. Tests `a_daily_task_group_loads_at_the_revise_level_of_its_first_registration` and
  `a_saved_group_keeps_its_saved_revise_level_over_the_registered_one`, seen failing on a
  `todo!()` stub first. The unregister gap found here is fixed in the next entry.
- [11-19-2026] (16:42:42) Review fix on `feat/world-group-daily-revise`: unregistering the last
  owner of a dynamic group clears its save (`clear_group_bin`: the block store row, or a dungeon's
  seed; official `clearGroupBin`) and marks a loaded group `UnregisterCleared`, whose unload
  clears instead of storing, so a daily group registered again loads fresh at the new revise
  level with its dead monsters back. Tests
  `a_daily_task_group_registered_again_loads_fresh_at_the_new_revise_level` and
  `unregistering_a_group_that_is_not_loaded_drops_its_save`, seen failing first. In-game check
  recorded unticked on `dynamic.rs`; not run.
- [11-19-2026] (17:03:44) Second review fix on `feat/world-group-daily-revise`: the clear above
  missed two daily reset paths. Unregistering a `dynamic_load` group with no `DynamicGroups`
  entry (a login's reset, the entry being runtime only) now clears its save too, as official;
  `store_group` skips an `UnregisterCleared` group, so a block save before its unload
  (`collect_dirty_blocks`, a despawning scene) keeps it out; and 031's leave settles what the
  `Leaving` hooks queued before the owner's last block save, so 060's logout unregister lands
  first. Tests `unregistering_a_dynamic_group_nobody_registered_still_drops_its_save`,
  `a_save_before_an_unregistered_group_unloads_leaves_it_out` and the game's
  `a_logout_saves_the_blocks_its_leaving_hooks_queued_changes_to`, each seen failing first.
- [11-19-2026] (21:59:49) Server-side-only data this plan meets is recorded in 079 entries
  `079#server-group-block-and-scene-lua`, `079#common-lua-module-bodies`,
  `079#vision-level-grid-widths-and-ranges`, `079#post-34-scriptlib-and-region-behaviour`,
  `079#activity-schedules-and-conditions`.
- [11-19-2026] (22:20:52) On `feat/world-dungeon-core`, for 050: `reset_instance_groups(world,
  scene)` in `persist.rs` starts a dungeon instance over: empty `InstanceSeeds`, every group
  unloaded as `Replaced` without a save (`UnregisterCleared`), and the world owner's `DeadGroups`
  entry for the scene dropped (official keeps the dead set on the scene); quest-held
  `DynamicGroups` registrations stay. Tests
  `a_reset_reloads_a_wanted_instance_group_without_its_state` and
  `a_reset_recovers_only_the_groups_dead_in_its_scene`.
- [11-20-2026] (00:41:10) On `fix/world-group-official-batch`, human answer (2026-11-19) "official
  timing" for the tide finish: `tide_spawn_plan` sets `finish` where official
  `checkAndAddTideMonster` calls `finishMonsterTide(index, 0)` (total spawned, live count below
  `min_alive` and `max_alive`), and the fill calls `finish_tide`; a death no longer finishes on
  `killed == total`. Tests
  `tide_spawn_plan_finishes_once_the_total_spawned_and_the_live_count_is_below_min` and
  `a_tide_finishes_once_its_total_spawned_and_the_live_count_drops_below_min`, seen failing first.
  Found, not changed: official `MONSTER_TIDE_CREATE` carries `param1` the created count and
  `param2` the fill count, not the config id.
- [11-20-2026] (00:42:25) Open question 2, release part, answered by the human: "Follow official.
  If not applicable there, raise LEAVE_REGION." Official 3.4 has no non-avatar region member
  (`canEnterRegion`), so a `PlayerControlled` entity released while still in the region's scene
  now raises `LEAVE_REGION` with the former controller's uid (and `PlayerEnteredRegion`'s leave);
  `PlayerControlled`'s `on_remove` hook records the uid in `ReleasedControls`, which
  `update_regions` drains. A despawn or a scene change stays silent. Test
  `a_player_controlled_monster_released_in_a_region_raises_leave_region`, seen failing first;
  `a_player_controlled_monster_despawned_in_a_region_leaves_silently` guards the silent case.
- [11-20-2026] (00:49:48) 049 open question 2 answered by the human: `PLATFORM_ARRIVAL` for a
  route monster hooks from world-gadget into this crate's handler. `MemberBuilders` gained
  `arrival_point`; `on_client_script_event` takes `PLATFORM_ARRIVAL` when it names the source's
  point array and point id (official `onClientScriptEventNotify`), and overwrites `param1` to
  `param3` with the config id, array id and point id. Tests
  `platform_arrival_takes_the_route_point_the_member_builders_name` (seen failing first) and
  `platform_arrival_off_a_reach_event_point_is_dropped`.
- [11-20-2026] (00:49:48) Human answer (2026-11-19) on flow gadget routes, "follow official":
  already as built (a disk `route_id` of 0 keeps the script's, `is_started` apart from
  `start_route`, `platform_info` read only for `MOVING_PLATFORM_USE_CONFIG`); nothing changed.
- [11-20-2026] (00:58:10) For 048's platform reach order: `event::raise_now`, `raise` run at once
  (official `Group::handleEvent`) unless Lua is running, when it queues as `handle_now` does.
- [11-20-2026] (01:20:22) Human answer (2026-11-19): pool tides built now, per official, under the
  catalogue's M3. New `pool_tide.rs` (design under "Variables, timers, time axes, tides"):
  `MonsterPools` loaded from scene 3 at startup through `GroupScripts::pools`, `PoolMonsterTides`
  on every group, the point binding and fill plan as official `AutoPoolMonsterTide` and
  `checkAndAddTideMonster`, the `POOL_MONSTER_TIDE_*` events, deaths through `on_member_died`,
  and a suite clean dropping them; `SpawnSource::PoolMonster` for their spawns. Six tests, each
  seen failing on a `todo!()` stub. Agent picks: unordered points keep script order (official
  hash order); a death no tide holds raises nothing (official falls back to tide 0); point array
  routes and `fill_time` timer fills are not built (no 7.2 script uses them).
- [11-20-2026] (02:03:32) Review fixes on the pool tides. `fill_time` is used by the 7.2 pack
  (`Activity_BattleMushroomMonster_BattleGroup.lua` passes it; pool 36002's wave sets 60 s, 3 at
  a time), so official `FILL_ON_TIMER` is built: `PoolFill`, the 1 s `PoolFillTimer` check, the
  pause and resume shift; the earlier "no 7.2 script uses `fill_time`" was wrong. Both tide kinds
  now skip config ids a live monster member holds (official `findEntityByConfigId<Monster>`; the
  plain tide skipped only its own). Pool monsters carry `FromMonsterPool` and are left out of
  both save parts, as official `toBin`, replacing the agent pick that saved them. The load mesh
  note now says 019 reads scene 3's pools but no group's `monster_pools`. Four tests, each seen
  failing first.
- [11-20-2026] (02:23:48) Human in-game bug: walking up to Paimon after the opening rescue
  cutscene did nothing. The sandbox had no `QuestState` table, so every
  `ScriptLib.GetQuestState(...) == QuestState.UNFINISHED` condition raised on a nil global and
  group 133003901's `ENTER_REGION_84` (TriggerExcel 1053) never fired. `consts.rs` now installs
  `QuestState` and every other official 3.4 table the 7.2 scripts read and lacked:
  `ElementType`, `SealBattleType`, `MultistagePlayType`, `Multistage`,
  `GalleryProgressScoreUIType`, `GalleryProgressScoreType`, `ExhibitionPlayType` (Constants
  above). No table the scripts read is unrecovered. Tests seen failing first; in-game check
  recorded unticked on `consts.rs`, not run.
- [11-20-2026] (02:49:23) Review fixes on the script tables: `GALLERY_PROGRESS_SCORE_NONE` is 1,
  as official `registerLib` binds it to `GALLERY_PROGRESS_SCORE_NO_DEGRADE`;
  `ChallengeEventMarkType` gains official `CHALLENGE_EVENT_NONE` 0 and the boat marks
  `SUMMER_TIME_SPRINT_BOAT_TIME` 3 and `SUMMER_TIME_SPRINT_BOAT_GATHER_POINT` 4; the pack sweep
  takes only the declared name list after `local`, `for` and `function`, so a later read is no
  longer masked. Each test seen failing first. `GadgetState.chestOpened` stays unbound: a
  script typo official does not bind either.
- [11-20-2026] (03:34:45) `refresh_all_monsters` design on
  `feat/player-quest-interact-and-refresh`, for 059's `REFRESH_GROUP_MONSTER`, each official 3.4
  `Group::refreshAllMonsterInGroup`: `api::refresh_all_monsters(world, group) -> Result<(),
  GroupError>` refuses a group with no current suite (`NoSuchSuite`), then (1) sets every living
  monster member to full HP through world-combat's `set_hp_ratio` (`setCurHpFull`, notified);
  (2) `refreshDeletedMonster`: walks the dead monster records by config id, skips one-off deaths
  and respawns only the first other one, dropping its record when it spawns (official leaves
  the loop after one); (3) spawns each script monster outside the current suite that has no live
  member, through `spawn_by_config` (a dead one-off is refused and logged, as `createMonster`).
  Nothing is killed or removed. Official also marks each spawned monster for removal when its
  owner disconnects (`addDisconnectDestroyEntity`); nothing here has that list, so it is not
  built. Tests: `refresh_all_monsters_spawns_the_monsters_outside_the_suite`,
  `refresh_all_monsters_respawns_only_the_first_dead_monster`,
  `refresh_all_monsters_fills_the_living_monsters_hp`.
- [11-20-2026] (03:47:34) `refresh_all_monsters` built as designed above; its three tests seen
  failing on a `todo!()` stub first. The owner disconnect removal stays unbuilt.
- [11-20-2026] (05:48:12) `refresh_all_monsters` review fixes: step (2) takes the first dead
  record among the current suite's monsters only (official `addDeletedEntityRecord` records only
  `isInitConfigId` deaths, ours record every death), and every monster the refresh spawns drops
  its dead record (official `createMonster` calls `removeDeletedEntityRecord`). Tests
  `refresh_all_monsters_respawns_a_dead_suite_monster_over_a_dead_outside_one` and
  `refresh_all_monsters_clears_the_dead_record_of_a_monster_it_brings_back`, each seen failing
  first. Not changed here: `on_member_died` and `record_left` still record deaths outside the
  current suite (plan 049's recorded choice), and `spawn_by_config` still keeps the record for
  `ScriptLib.CreateMonster` and `CreateGadget`.
- [11-20-2026] (06:35:46) Dead record design on `fix/world-group-dead-record-gate`, each official
  3.4 `Group`: `records::record_deleted(world, from)` (official `addDeletedEntityRecord`) puts a
  monster or gadget in `GroupRecords::dead` only when `isInitConfigId` holds: the script has a
  non-zero `init_config.suite` and the group's current suite (`SuiteState::main`, a flow group's
  disk number indexing `script.suites` as official) lists the config. `on_member_died` (kills)
  and 048's `gadget::record_left` (removals) both go through it. One-off records stay ungated,
  as official `onGroupMonsterDieEvent` and `onGroupGadgetDieEvent` record any script one-off.
  The group clear still reads the living monsters, not the records (official
  `getMonsterCount`), so a `kill_extra_suite` death clears the group unrecorded. Every
  successful spawn in `spawn.rs`'s shared `build` drops the member's dead record (official
  `createMonster` and `createGadget` call `removeDeletedEntityRecord`), which covers
  `spawn_by_config` and `spawn_member_with_values`, and `refresh_all_monsters` loses its own
  helper and its current-suite filter on the dead records (official `refreshDeletedMonster` has
  none). Tests: `a_monster_killed_by_kill_extra_suite_is_not_recorded_and_still_clears_the_group`
  (was `..._is_recorded_and_clears_the_group`),
  `a_oneoff_killed_outside_the_current_suite_keeps_only_its_oneoff_record`,
  `a_spawn_drops_the_members_dead_record` (both spawn paths),
  `a_gadget_leaving_outside_the_current_suite_is_not_recorded` (world-gadget).
- [11-20-2026] (06:45:52) Dead record gate built as designed above; the four tests seen failing
  first. This supersedes the 05:48:12 entry's "not changed here" list and the recording rule
  under "Deaths and records": a death or removal outside the current suite leaves no dead record,
  so re-adding an extra suite brings its killed monsters back, and `ScriptLib.CreateMonster`,
  `CreateGadget` and tide spawns drop the record of what they recreate. In-game checks on
  `records.rs` and `spawn.rs` in the crate index, unticked.
- [11-20-2026] (06:59:42) Review fixes on `fix/world-group-dead-record-gate`. An extra suite
  restored at load now brings back only its triggers, regions and NPCs (`suite::restore_extra`); its
  monsters come from `persistent_extra` and its gadgets from 048's saved parts, as official
  `initEntity` creates only the main suite plus the saved live members. Without this, an extra-suite
  monster killed before an unload, now unrecorded, came back at the next load. A live non-persistent
  extra-suite gadget is gone after a reload, as official. Tests
  `an_extra_suite_monster_killed_before_an_unload_stays_dead_at_load`, 048's
  `an_extra_suite_comes_back_at_load_with_its_saved_gadgets_only` and
  `refresh_all_monsters_passes_over_a_dead_one_off_to_the_next_dead_monster` (the `MONSTERS`
  fixture's one-off key corrected to `isOneoff`), each seen failing first. Open divergence: official
  `Group::delEntity` records every disappearance of a current-suite member, so
  `RemoveEntityByConfigId` and the other `DeathKind::Removed` paths leave a dead record there; here
  only kills and 048's `record_left` record.
- [11-20-2026] (07:13:04) Review fixes on `fix/world-group-dead-record-gate`: load step 3's
  `cleanBin` also clears `SuiteState::extra`, as official `cleanBin` drops `trigger_map_`.
  Without it, a load that switched suite restored a saved extra suite's triggers, regions and
  NPCs while its monsters and gadgets, whose saves `cleanBin` had just dropped, never came back.
  Test `a_load_onto_another_suite_drops_the_extra_suites`, seen failing first.
- [11-20-2026] (06:58:14) For 059's slice B dynamic group and flow suite execs, each test seen failing
  first:
  - `register_dynamic_group` takes the revise level instead of a suite, skips a group that is not
    `dynamic_load`, and a duplicate only adds the owner (official `registerGroups`). A loaded
    group marked unregister cleared is unloaded first, then the scene reloads it fresh.
  - `unregister_dynamic_group` takes `Unload`: `WhenOutOfRange` (official `is_force_unload`
    false) keeps a loaded group valid until it leaves range, saving nothing (`load.rs`).
  - `refresh_world_quest_flow_suite` (official `Group::refreshWorldQuestFlowSuite`) moves a
    loaded world quest flow group to a suite, `force` refreshing the current one too; any other
    group is `GroupError::NotWorldQuestFlow`. The Lua `InitConfig` gained `sub_flow_type` (053).
  - The quest seam refreshes a freshly registered loaded group to its init suite with chests
    cleared (official `Group::refresh` from `REGISTER_DYNAMIC_GROUP`).
  - Contract changes against the dynamic group API block above, for this plan's owner to fold
    in: `DynamicEntry` has no `suite`; `register_dynamic_group(world, uid, scene, group,
    revise_level: u32)`; `unregister_dynamic_group(.., unload: Unload)` with
    `pub enum Unload { Now, WhenOutOfRange }`. Registrations stay runtime only, but the 058
    `Spawned` re-push the rules name is not built: official `GroupsReplacementMgr` keeps
    `reg_groups_map_` in memory only, so only the login hooks register again: quest rollbacks
    and starts, and daily scene tasks.
- [11-20-2026] (07:38:23) Review fixes for 059's slice B, each test seen failing first:
  - `find_active_group` (official `getActiveGroup`): `find_group` without a group already
    unloading. The quest seam's `REGISTER_DYNAMIC_GROUP` refresh and flow suite refresh use it, so
    a registration that unloads a group left for range never refreshes the unloading copy; the
    fresh copy loads at its init suite.
  - `clear_unregistered_dynamic_saves` (official `GroupsReplacementMgr::afterPlayerLogin`) drops
    the block save of every `dynamic_load` group no registration holds, matched by group id as
    official `getSceneIdByGroupId`. The game seam queues it at the owner's login, not a relogin
    (official `is_after_player_login_`), behind the registrations the quest rollbacks pushed.
    Official runs it per scene of the player world; this runs once over every scene's saves.
- [11-20-2026] (07:55:34) `drop_registrations` on `PlayerPhase::Leaving` takes the leaving player
  off every `DynamicGroups` entry and drops the empty ones, saves kept, so a world the login
  driver or co-op reuses starts the next login with no registrations, as official's per-login
  `reg_groups_map_`; that login's `clear_unregistered_dynamic_saves` then clears what nobody
  registered again.
- [11-20-2026] (13:24:34) Human answer (2026-11-19) on the hand-edited `reserved 12` of
  `GroupStateCompBin`'s lock, "accept; add a sanctioned unreserve command to the schema compiler":
  the lock stays as edited, and the next such change runs
  `OPEN_SHEN_UNRESERVE_LOCK=open_shen.world_group.<Message>.<number> OPEN_SHEN_BLESS_LOCK=1 cargo
  test -p open-shen-world-group` (007's Schema lock files).
- [11-20-2026] (19:29:00) 045 knock-on from `feat/world-ability-actions-rest`: init installs
  `LuaCallHooks::group_member`, which reads `FromGroup`; no entity carries world-scene's
  `ConfigRef`, so this hook is how world-ability learns a member's group.
- [11-20-2026] (21:11:13) On `feat/world-group-followups`: the `refresh_id` step (017's
  `RefreshPolicyRow`, `RefreshZone`; four `load.rs` tests from
  `a_saved_suite_past_its_refresh_period_is_picked_again_and_cleaned` to
  `a_refresh_id_without_a_policy_row_never_expires`), `ability.rs` (six tests) and the overlay
  load side (`GroupOrigin::Overlay`, `OverlayGroups`), each test seen failing on a `todo!()`
  first. Pattern groups skipped: their scripts are server-only (079). The game wiring of
  `RefreshZone` and `OverlayGroups` is open. In-game checks recorded on `load.rs` and
  `ability.rs`; not run.
- [11-20-2026] (21:50:21) Review fixes on `feat/world-group-followups`: `GROUP_LOAD` carries the refresh
  expiry in `param1` (official `is_load_refresh_expire_`); a stored suite with a target is kept
  until its policy expires, as official `findInitSuiteIndex` (the two `persist.rs` tests that
  used a target to change suites now expire a policy first); world-group's build adds
  world-ability's plugin, so the executor always finds `Executors`; pattern groups built on
  fixtures (`PatternScripts`, `PatternGroupIndex`, `GroupOrigin::Pattern`, one live group per
  parent quest and pattern as official); `find_or_load_group` finds overlay groups; the game
  inserts `RefreshZone` and, with `world_spawns` on, `OverlayGroups`. Tests seen failing first.
  Not run in-game.
- [11-20-2026] (22:15:12) Second review fixes on `feat/world-group-followups`: a despawned
  scene's pattern id counter goes with its groups. Test
  `a_despawned_scene_takes_its_pattern_id_counter_with_it`, seen failing first.
- [11-20-2026] (22:55:56) On `feat/world-scene-aoi-eye-vision`: `ScriptRegion.vision_types` from the
  script's `vision_type_list`; an avatar's enter or leave adds or drops it for the avatar's player
  (official `Region::addRegionGroupVisionType`, avatars only), and a despawned region's set is
  dropped on the next `update_regions`. `dummy_region` builds the big region from the group script
  (official `createDummyRegion`); `update_regions` clears the eye point when a moved current avatar
  is outside it, while the group is loaded. The load gate is official
  `isGroupVisionTypeValidInScene`: some scene player's final set holds the type, 0 needs a player.
  Tests `a_region_vision_type_list_applies_only_while_inside`,
  `an_avatar_leaving_the_big_region_clears_the_eye_point`,
  `a_vision_type_group_loads_only_while_a_scene_player_holds_its_type`,
  `a_vision_type_change_alone_does_not_reload`, seen failing first. Not run in-game.
- [11-20-2026] (23:40:00) Review fixes on `feat/world-scene-aoi-eye-vision`: region vision types
  are re-granted to an avatar still inside after a same-scene goto; the scene's vision type mutex
  table (`SceneGroups.vision_mutex`) filters the region types; `hold_eye_point` keeps a copy of
  the big region (`EyeBigRegion`), so leaving it clears the eye point after the group unloads.
  Tests `a_same_scene_goto_inside_a_vision_region_keeps_its_types`,
  `standing_in_a_mutex_source_region_hides_the_target_regions_type`,
  `leaving_the_big_region_clears_the_eye_point_after_its_group_unloads`, seen failing first. Not
  run in-game.
- [11-21-2026] (08:05:42) `can_register_groups` (official `canRegisterGroups`) added for 069's
  blossom camps, which the seam asks before registering a camp group.
- [11-21-2026] (22:40:03) On `feat/script-player-vision-gadget-bindings`: `origin.rs` (`OriginOwner`, `origin_owner`,
  `inherit_origin_owner`, `del_sub_entities`, official `delSubEntityIdByOriginOwnerConfigId`)
  for 053's `DelAllSubEntityByOriginOwnerConfigId`: a member of a `force_clean_sub_entity` group
  is its own origin, a groupless spawn takes its owner's, and the delete despawns that origin's
  live sub-entities scanned by component instead of official's per-group set.
  `block_group_script` looks a block group script up by id alone (official `LuaConfigMgr`) for
  `ActiveGadgetItemGiving`. Tests seen failing first.
- [11-21-2026] (23:20:59) `inherit_origin_owner` clears an origin already holding more than 100
  live sub-entities before adding one (official `addSubEntityIdToOriginOwnerMap`). Test
  `a_sub_entity_past_an_origins_hundred_clears_the_earlier_ones_first`, seen failing first.
- [11-22-2026] (04:35:02) Design on `feat/game-quest-npc-spawn`, for NPCs whose group Lua only
  official holds (scene 3's 301001007, with Madame Ping 2093, among 75 scene 3 groups
  no block lists). Official sends a loaded NPC group's suite in `GroupSuiteNotify` and the client
  spawns the NPCs its own `SceneNpcBorn` data places in that group and suite (hk4e-sources
  `notifyGroupSuiteToClient`; AstaPS sends the suite of a group it lacks the Lua for and the client
  shows the NPC). 017 reads `BinOutput/Scene/SceneNpcBorn/scene<N>_npcborn.json` into
  `SceneTables::npc_born: HashMap<SceneId, NpcBornGroups>` (`suites: BTreeMap<GroupId,
  BTreeSet<u32>>`, the suites each group's born entries list; entries with no `_groupId` skipped;
  empty when the pack has no folder). `on_scene_enter_done` adds, for every born group of the
  scene that no block of `SceneScripts` lists and whose entries list suite 1, `(group, 1)` to the
  one notify, never over a loaded group's own suite. Suite 1 is a guess: the init suite lives in
  the missing Lua (079). Groups whose born NPCs only show in a later suite stay hidden, and a
  quest exec refreshing such a group's suite reaches nothing. Unit tests:
  `a_scene_npc_born_file_keeps_each_groups_suites` (017) and
  `scene_enter_done_adds_unlisted_npc_born_groups_at_suite_one` (load.rs, an unlisted group with
  suite 1 in, one with only suite 2 out, a listed unloaded group out). In-game: on
  `crates/open-shen-world-group/INDEX.md`'s `load.rs` entry, needs a pack with the folder.
- [11-22-2026] (04:43:07) Built as designed on `feat/game-quest-npc-spawn`
  (`unlisted_npc_born_groups` in `load.rs`);
  `scene_enter_done_adds_unlisted_npc_born_groups_at_suite_one` seen failing on `todo!()` first. Not
  run in-game: the 7.2.0-next pack has no `BinOutput/Scene/SceneNpcBorn`.
- [11-22-2026] (05:08:32) Review fixes on `feat/game-quest-npc-spawn`: the unlisted born groups
  sit behind `[game.groups] unlisted_npc_born`, off by default (Open questions 3); a loaded group
  a `SceneNpcBorn` entry names counts as an NPC group for the load, scene enter and unload
  notifies (`has_npcs`); the Ping of quest 11008's 1100811 comes from the quest's own
  `QuestCreateEntityReq`, so its in-game check moved to the seam's `quest_entity.rs` entry, seen
  working on main 916a042f. Tests `scene_enter_done_leaves_unlisted_npc_born_groups_out_by_default`
  and `a_listed_npc_born_group_without_lua_npcs_is_notified_like_an_npc_group`, seen failing
  first.
- [11-22-2026] (05:13:48) On `fix/world-group-dungeon-group-load`: a group loaded while a Lua call
  holds the `Vm` takes its script from 019's `load_group_chunk` on the running state instead of
  the startup cache copy, which the idle eviction drops five minutes after startup; official
  `Scene::findGroup` loads the script on demand. Before this, char amusement group 251008007's
  `GROUP_LOAD` found no 251008011 once the server had run five minutes. Test
  `find_or_load_inside_a_lua_call_loads_a_group_whose_script_the_cache_dropped`.
- [11-22-2026] (06:00:12) Review fix on `fix/world-group-dungeon-group-load`, designed: the two
  readers left on the evictable cache copy go through one path. `group_script(world, scene,
  group)` in `load.rs` returns the cached struct, else runs the chunk into a fresh, unkept
  environment and caches the extract: 019's `group_script_in_call` on the running state inside a
  call, `Vm::group_script` outside one. `block_group_script` (053's `ActiveGadgetItemGiving`) and
  the seam's investigation monsters (069) call it, so neither misses a group five minutes after
  its last use. Tests `a_block_group_script_inside_a_lua_call_survives_an_eviction` (world-group)
  and `an_enemy_in_an_unloaded_group_stays_listed_after_an_eviction` (seam), failing first.
- [11-22-2026] (06:06:03) Built as designed: `group_script` replaces the cache-only
  `cached_script`, and `block_group_script` takes `&mut World`. Both tests and 019's
  `a_group_script_read_after_an_eviction_is_extracted_again_and_left_unkept` seen failing first.
- [11-22-2026] (11:09:08) Task boxes synced with main: the "Tell 032/053/030" task ticked (032 and
  053 name the types, `src/open-shen-game/src/preset.rs` holds `ScriptInputs`, and
  `crates/open-shen-world-dungeon/src/persistent.rs` calls `snapshot_groups` and
  `load_instance_groups`). Docs only.
- [11-22-2026] (12:50:39) `find_or_load_group` no longer hands back a copy still unloading.
  Official `forceUnloadGroup` fires will-unload, stops handling, removes the entities and the group
  in one call, so a later `SceneBlockGroupComp::findGroup` never sees it and loads a fresh copy.
  Here the removal waits for `FinishUnload`, so outside a Lua call the find now finishes that
  unload first and loads afresh; inside one (the group's own will-unload) it still returns the
  unloading copy, as official's map still holds it then. Test:
  `find_or_load_swaps_a_copy_still_unloading_for_a_fresh_one`. Plan 059 has the quest execs that
  now load through it.
- [11-22-2026] (16:12:57) Review fixes to the unloading copy and the find load. A will-unload
  raised inside a Lua call is no longer a queued event a find can outrun: `unload_group` marks
  the group `WillUnloadPending` and `on_finish_unload` runs it before the save, so whoever
  finishes the unload (the `FinishUnload` signal or `find_or_load_group`) fires it, as official
  `forceUnloadGroup` always does first. `find_or_load_group` now keeps the unloading copy only
  for the group's own Lua call (`CurrentCall.group`), or inside a Lua call while its will-unload
  is still pending (it cannot run nested); another group's Lua gets the copy finished and a fresh
  one loaded, as official `findGroup` does. A group the find loads runs `GROUP_LOAD` before the
  find returns (`load_group_now`, official `findGroup` starting what it loads); `load_group`
  still queues it. Not covered: a copy the finish reloads through `wanted_again` still queues its
  `GROUP_LOAD`. Tests: `find_or_load_runs_the_will_unload_a_lua_call_deferred_before_the_fresh_copy`,
  `find_or_load_runs_group_load_before_it_returns`,
  `another_groups_lua_finds_a_fresh_copy_of_a_group_still_unloading` and the guard
  `a_groups_own_will_unload_finds_the_copy_still_unloading`.
- [11-22-2026] (20:39:14) Quest 38202's finish refresh of group 133001249 back to suite 1 spawned
  the world chest 2884 at once beside the opened quest chest 2883. Official `Group::refresh` runs
  `checkBanSuiteLogic` for every refresh but `forceRandomRefresh`: leaving the `ban_refresh`
  suite 2 for suite 1 only stores suite 1 as the target. `refresh` now does the same for every
  suite ref but `Random`, where it used to refuse only a `Next` refresh. Tests:
  `leaving_a_ban_refresh_suite_waits_as_the_target`,
  `a_second_refresh_to_the_waiting_target_applies_at_once`,
  `a_forced_random_refresh_leaves_a_ban_refresh_suite_at_once`,
  `only_leaving_a_ban_refresh_suite_for_an_unbanned_one_defers`; the old
  `a_ban_refresh_suite_refuses_a_next_refresh` is reworked into the first.
- [11-22-2026] (21:15:45) `fix/world-scene-group-member-room`: official `Group::createMonster`, `createNpc` and
  `createGadget` copy the config's `room_id`; `spawn_member` now puts 040's `SpawnRoom` with the
  script's `room` on the placeholder, so a room scene's member is placed in its room (scene 1004:
  rooms 100401 and 100402) instead of the lobby, where a force-synced avatar MISSed it. Regions get
  room 0: official files them by room (`room_region_wtr_map_`) and `findPossibleRegionSet` looks
  up the avatar's room and room 0, which the region checks here do not model yet (follow-up).
  Test `a_group_gadget_in_room_2_is_seen_only_by_an_avatar_in_room_2`; in-game check on
  `spawn.rs`, not run. Found on the way, not touched: `SpawnSpec::vision_type` is read by no
  builder, so 040's `GroupVisionType` is never put on a member.
- [11-22-2026] (21:31:58) Review fixes to the deferred refresh. A refresh inside a Lua call now
  treats a suite queued earlier in the same call as current, so leaving a `ban_refresh` suite
  just queued defers as official, where `setSuite` has already switched. `Random` no longer
  excludes the current suite (official `forceRandomRefresh` passes 0), and `RefreshGroup` logs
  the stored target. Load-time wording fixed: the next load applies the target only once the
  refresh policy expires; for group 133001249 the group's own `GROUP_LOAD` refresh to suite 1
  applies it, recorded as a second unticked in-game check. Tests:
  `a_lua_refresh_reads_the_suite_queued_earlier_in_the_same_call`,
  `a_forced_random_refresh_can_pick_the_current_suite`.
- [11-23-2026] (17:41:45) On `feat/world-scene-death-zones-and-climate`:
  `SceneGroups::death_zone_listeners` lists the groups holding an `EVENT_DEATH_ZONE_STATUS_CHANGE`
  trigger, for 069's zone matching. Test:
  `death_zone_listeners_are_the_groups_with_a_zone_switch_trigger`.
- [11-23-2026] (19:20:37) The one-off check in `records.rs` also takes a gadget 017's `ViewpointOneoffs` lists
  (048's every-viewpoint-one-off deviation, human); tested by 048's viewpoint tests.
- [11-23-2026] (22:30:05) on `fix/game-ingame-r12-fails`: group events left 020's 800 signal cap
  (with `GroupTriggerFired`) for the official per group loop cap, `event::LoopCounts` cleared by a
  react system; a 900 event burst reaches every trigger and an endless variable loop stops after
  501 events. Tests written before the code and seen failing.
- [11-24-2026] (02:24:37) Log review on `fix/game-ingame-lead3-fails`: a login into the owner's home
  world replayed the quest, daily task and activity registrations of big world groups (133002369
  of scene 3 and the like) into the home world's `DynamicGroups`. `register_dynamic_group` now
  skips a scene of the other world kind (no spawned scene here and a scene row of the other kind),
  and `clear_unregistered_dynamic_saves` skips those scenes, so the home world's cleanup no
  longer drops the big world saves it holds once nothing there registers them. Official runs
  those execs on `getPersonalScene`, the player's own big world. Tests
  `a_home_world_registers_no_big_world_group` and
  `a_home_world_login_keeps_the_owners_big_world_dynamic_saves` seen failing first. In-game
  check on `dynamic.rs`, not run.
- [11-24-2026] (21:35:29) Design on `fix/script-dump-pack-globals`: the next pack's `Common/`
  scripts read three globals the sandbox lacks. `MechanicusChallenge` is official 3.4
  `registerLib`'s binding of `proto::InBattleMechanicusCardChallengeState` (`None` 0, `OnGoing` 1,
  `Fail` 2, `Success` 3), read by `TowerDefense_Challenge` for `SetMechanicusChallengeState`;
  `consts.rs` gains `MECHANICUS_CHALLENGE` in `SANDBOX_TABLES`, pinned by the added tables test.
  `PlotRoom` (a `local` of each group requiring `V2_2/RogueDungeon_BOSS`) and `Rogue_Cell` (the
  `local` of `V2_7/Rogue_Cell`, inlined just before `V2_7/Rogue_Terrain_2` in every group requiring
  it) are script-side, so the pack sweep lists them in `SCRIPT_TABLES`. No in-game check: the only
  reader passes the value to a stubbed function.
- [11-24-2026] (23:55:52) Home scene groups built on `fix/world-home-furniture-groups` for 052's B-7 (a placed balloon
  gallery never appeared): a home scene's reload loads only `HomeGroups` (official
  `SceneHomeBlockGroupComp`), `reload_home_groups` unloads the scene's groups and loads the set,
  each from `overridden` (official `overrideGroupParam`), and `find_or_load_group` loads nothing
  there. Before this the realm loaded all eight gallery groups of the 2001 block at their script
  spots. `pos_follow_config_id_map` not built (its Lua key is not in the 3.4 sources). Tests
  seen failing on `todo!()` stubs first.
- [11-26-2026] (02:33:08) on `fix/game-world-worker-spin-after-clock-move` (ACC-42): an `unload_at` stamped at a later clock held its
  group loaded until real time passed it, so after `time shift` and `time reset` every group
  left behind stayed loaded for the whole shift. The unload pass now caps a deadline at one
  `unload_delay` from now. Test
  `a_clock_set_back_still_unloads_a_group_out_of_range_after_the_delay`, seen failing first.
- [11-26-2026] (06:12:38) On `feat/world-scene-vision-and-quest-spawn`: `spawn_member` and
  `spawn_member_with_values` put 040's `GroupVisionType` on the placeholder of a monster or gadget
  whose group has a non-zero `vision_type`, so 040's per-member filter hides it from players
  without that type (WLD-361). NPCs and regions stay untagged, as official `createNpc` and
  `createRegion`. Test `a_vision_type_groups_monster_and_gadget_show_once_the_player_holds_its_type`,
  seen failing first. The two WLD-361 in-game checks are recorded, not run.
- [11-26-2026] (10:30:31) On `feat/world-group-rand-task-patterns`: pattern groups (WLD-150) as official 3.4.
  `load_pattern_scripts` (official `loadAllPatternGroupScriptConfig`) reads each pack
  `Scripts/RandTask/pattern_<id>.lua` into `PatternScripts` at startup (none is fine; one with
  NPCs is refused, as official); `create_pattern_group` takes a `PatternPlace { pos,
  revise_level }`: the members sit at their script positions plus `pos` (official
  `setPositionRevise`), the entry at the pattern's plus `pos`, and a load with no save takes the
  revise level. Each pattern group runs its pattern's chunk under its own id in the world's `Vm`
  (019's new `load_group_at` and `load_group_chunk_at`), dropped once no group holds the id. Tests
  `a_pattern_group_sits_at_its_place_with_its_revise_level_and_runs_its_own_chunk`,
  `pattern_scripts_load_from_their_folder_and_a_pattern_with_npcs_is_refused`, seen failing first.
- [11-26-2026] (16:57:50) On `fix/world-group-variable-change-on-set`: `set_variable` and
  `change_variable` raise `VARIABLE_CHANGE` on every write, an unchanged value included, as
  official `setVariableValue` and `changeVariableValue` (WLD-134); 3378 of the 3720 conditioned
  7.2 pack triggers on the event guard with `evt.param1 == evt.param2`. An equal write leaves the
  save clean. Test `an_equal_set_or_a_zero_change_still_raises_variable_change`, seen failing
  first, replaces `setting_an_equal_value_raises_nothing`.
- [11-26-2026] (19:16:55) On `feat/world-apply-human-answers-20261126`: `[game.groups]
  unlisted_npc_born` is on by default (human answer 2026-11-26, Open questions 3, the decision at
  the top of this plan): `GroupLoadConfig` and the game's `GroupsSection` default to true and the
  example config sets it. Tests `scene_enter_done_adds_unlisted_npc_born_groups_at_suite_one_by_default`
  and `scene_enter_done_leaves_unlisted_npc_born_groups_out_when_switched_off` replace the
  off-by-default pair, seen failing first.
- [11-27-2026] (13:00:07) On `fix/world-group-region-enter-on-load`, designed: a hidden entity
  stands in no region (official `Entity::isOnScene`). Official 3.4's same-scene goto runs
  `Player::disappearInCurScene`, so the avatar leaves with `VISION_MISS` (`checkRegion` LEAVE,
  `LEAVE_REGION` raised, as only `VISION_REPLACE` stays silent) and enters again when it appears
  at `EnterSceneDone` (`CHECK_REGION_BORN`, `ENTER_REGION` raised, trigger counts permitting).
  Ours kept the hidden avatar a member through the goto, so a goto inside a region raised
  neither. `update_regions` now also tests an entity whose `Visibility` changed; a `Hidden` one
  is inside nothing, so a member that hides leaves with `LEAVE_REGION` and one that shows enters
  every region it stands in. This replaces the Regions section's re-grant of vision types after
  a goto: the re-entry grants them, and `regrant_vision_types` goes. A region loaded around a
  hidden avatar (the scene entry before `EnterSceneDone`) waits for it to show, as official
  `Region::onAfterEnterScene` skips an avatar not on the scene; one loaded around a shown avatar
  still enters it on the next pass. Unchanged and matching official: a region raises its ENTER
  for avatars already inside when it spawns, a trigger's count is saved with the group and
  cleared only by `cleanBin` (a refresh, a suite change). Group 133212610's
  `ENTER_REGION_610002` (no `trigger_count`, so 1; block entry `refresh_id` 1, a 86400 s
  interval) fired for uid 100000012 at 11-26 18:01:32 and so stays spent until a load past
  11-27 18:01:32, which is why the 11-27 loads raised nothing. Left as built and reported: an
  avatar leaving the scene still leaves its regions silently, where official raises
  `LEAVE_REGION`. Tests (region.rs): `a_same_scene_goto_inside_a_region_leaves_it_and_enters_it_again`,
  `a_region_loaded_around_a_hidden_avatar_waits_for_it_to_show`, and the pin
  `a_region_loaded_around_a_standing_avatar_enters_it_on_the_next_pass`; the two avatar switch
  tests now show the new current avatar, as `switch_current` does. In-game: WLD-173's rerun note.
- [11-27-2026] (13:35:14) Review fixes on `fix/world-group-region-enter-on-load`: a hide at
  `EnterSceneReady` and the show at `EnterSceneDone` could fall between two region passes, so the
  pass saw no change and the region vision types the view reset cleared never came back. The
  avatar now leaves its regions the moment it disappears, as official `entityDisappear` runs
  `checkRegion` LEAVE: `region::leave_on_disappear` on 040's `InfoHooks::avatar_hidden` (a hide
  that keeps it in the scene) and `InfoHooks::avatar_left` (a cross-scene goto or a logout,
  before it loses `InScene`), so leaving the scene now raises `LEAVE_REGION` too and the earlier
  entry's left-as-built gap is closed. An avatar switch drops `CurrentAvatar` before the hide,
  so the hook skips the old avatar and `VISION_REPLACE` still moves membership silently. Tests
  (region.rs): `a_hide_and_show_within_one_region_pass_leaves_and_enters_again`,
  `hiding_the_avatar_leaves_its_regions_before_the_next_pass`,
  `leaving_the_scene_inside_a_region_raises_leave_region`, and the goto test now checks the
  vision types and `PlayerEnteredRegion`; seen failing first. In-game: WLD-136.
- [11-28-2026] (09:02:05) Coverage sweep of the 14 open items against main
  (`docs/plan-sweep-046-042-026-023-058-053-044`). No GAP, so no code changed.
  - STALE, the 11 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under WLD-106, WLD-108, WLD-119, WLD-125, WLD-131, WLD-135, WLD-136, WLD-146 and
    WLD-227, where their state lives (none was run in this task). The list now names the
    catalogue features per file.
  - DONE, the pattern script pack path: `load_pattern_scripts` (`dynamic.rs`), test
    `pattern_scripts_load_from_their_folder_and_a_pattern_with_npcs_is_refused`.
  - DONE, `createPatternGroup`'s `position` and `revise_level`: `PatternPlace` (`dynamic.rs`), test
    `a_pattern_group_sits_at_its_place_with_its_revise_level_and_runs_its_own_chunk`.
  - BLOCKED, kept open: the half remote vision level, on 079 "Vision level grid widths and
    ranges"; the task said client recovery, but official holds the values server-side.
- [11-28-2026] (10:02:26) 049 knock-on on `feat/world-monster-guest-drop-ban`: a pool tide
  candidate clears the pool row's `guest_ban_drop` with its drop, as official's fresh
  `MonsterParam` never copies it (only `Group::createMonster` from a group entry does).
- [11-30-2026] (03:40:00) `VISION_LEVEL_HALF_REMOTE` rows fill at 040's new `HalfRemote` level
  (range 400, width 100, inferred). `RowLevel::HalfRemote` became `RowLevel::Unknown`, a name 040
  lacks, which still takes `half_remote_level` and warns once; the half remote gadget test now
  names an unknown level (`a_gadget_of_an_unknown_level_fills_with_the_configured_level`) and
  `load_range_rounds_down_and_is_never_below_one` covers the new level
  (`feat/world-gather-drops-misc`).
- [11-30-2026] (03:50:00) `GroupRecords.gather_save_refresh` holds official
  `group_refresh_time_map_` for 048's day-begin gather points, saved as `GroupStateCompBin` field 15
  keyed by the official `GatherSaveType` value (`feat/world-gather-drops-misc`).
- [12-02-2026] (08:10:00) Validity rule 8 checked against official 3.4 `isGroupValid` and
  `rewriteGroupAction` (`fix/feature-activity-group-gating`): a group carrying
  `rely_start_world_level_limit_activity_id` and no `dynamic_load` no longer stays unloaded, as
  official loads it (that key only feeds the monsters' world level limit), and a group a met
  cond's `FORBID_GROUP` meet exec names no longer loads for that scene owner (`ActivityGroupGate`,
  filled by the game seam when 062 is on). `ACTIVE_GROUP` cannot change official's verdict and
  stays unread. In-game: WLD-110.
- [12-02-2026] (08:40:00) Review of `fix/feature-activity-group-gating`: a group named again in
  one cond's meet execs counts once, as official's per cond check set; a guest's met cond never
  forbids (owner only); the rely change only reaches groups without `dynamic_load`. WLD-110's
  in-game check now meets cond 500103 through quest 4091101's exec, as its default state is
  false.
- [12-02-2026] (09:00:00) Validity rule 1 gains official `isGroupValid`'s "player not exist"
  branch (`fix/world-group-owner-and-mp-held`): no group is valid while the scene owner has no
  player entity, as official's `getOwnPlayer` weak pointer fails; a held owner keeps its entity,
  as official keeps the held `Player`. World init is untouched (the owner is restored before any
  load anchor) and a host leaving co-op dissolves the guests first. In-game: WLD-110.
- [12-02-2026] On `fix/game-small-followups` (WLD-317): `group::on_member_leaving`, an
  `InfoHooks::leaving` hook, takes a leaving member off `GroupMembers` when the entry still names
  it, as official `Group::delEntity` runs for every entity leaving a scene. A summon without HP
  that left with its summoner stayed listed, since only a death or `remove_member` cleared the
  entry. Test `a_group_member_leaving_with_its_summoner_leaves_the_member_list` (world-gadget),
  seen failing first. No in-game check: the list is server-side, and 045's summon action spawns
  no group member, so only a test can make a summoned member.
- [12-02-2026] (13:28:40) Review of `fix/game-small-followups` (WLD-317): the leaving hook also
  runs `record_deleted`, as official `Group::delEntity` calls `addDeletedEntityRecord` for every
  leave. It records only a member still listed at its leave; unloads, suite changes and
  `remove_member` unlist first, and official `forceUnloadGroup` saves before its members leave.
  Tests `a_group_member_leaving_with_its_summoner_leaves_the_list_and_stays_dead` (world-gadget,
  seen failing first) and `an_unload_keeps_its_suite_monsters_alive_for_the_next_load`.
- [12-02-2026] On `fix/world-group-leave-followups` (WLD-317): `remove_by_config`, which every
  scripted removal by config goes through (`RemoveEntityByConfigId`, `KillEntityByConfigId`'s
  lists, gadget scripts), now runs `record_deleted` after the removal, as official `delEntity`
  records a current-suite member also when a script removes it. A suite change still records
  nothing. Tests `a_suite_change_leaves_its_members_to_come_back_on_reload` and
  `a_script_removal_keeps_a_current_suite_member_dead_but_not_an_extra_one` (world-group).
  Left open: `KillGroupEntity`'s `kill_policy` path removes by entity and still records only a
  kill; official runs the group entry removal after the disappear and region check, while
  `on_member_leaving` runs before world-gadget's leaving hooks, since world-group installs first.
- [12-02-2026] On `fix/world-group-small-followups` (WLD-317): `KillGroupEntity`'s `kill_policy`
  path now removes each member through `remove_by_config` too, so a current-suite member that
  leaves without dying (a living gadget whose kill does not take) stays dead until a refresh.
  Test `a_policy_kill_keeps_a_suites_gadgets_dead_with_or_without_hp` (script-world-gadget).
  The leaving hook order stays open.
- [12-02-2026] (22:22:09) Leaving hook order checked (`fix/world-group-leaving-hook-order`,
  WLD-317): no other `InfoHooks::leaving` hook (`vehicle::exit_all`, `fish_pool::on_leaving`,
  `play::on_leaving`, `seal::on_leaving`, the Theater stage's wave hook) reads `GroupMembers` or
  the deleted record, and the group events they raise are queued, so they see the same state in
  either order. No code change; the item is closed.
- [12-03-2026] (06:40:09) Play stop on owner logout (WLD-202): it did not stop, since the idle world
  stays loaded. world-gadget's `play::on_player_leaving` now loses every started play when the
  world owner leaves (official `PlayerWorld::onLogout` destroys the world), so the relog joins
  no battle. Test `a_guest_leaving_keeps_the_started_play_and_the_owner_leaving_loses_it`,
  seen failing first. In-game check under WLD-202, not run.
- [12-03-2026] (01:53:48) Owner leave with an aborted extract (WLD-202): official has no
  aborted logout and destroys the world inside the logout itself (`PlayerSceneComp::onLogout`
  calls `PlayerWorld::onLogout`), so the plays stay lost in the `Leaving` hooks. An owner whose
  extract fails and who re-enters (`LeaveAborted`) stays in its world without its started plays.
  Docs only; no code changed.
- [12-04-2026] Missing block scripts: listed blocks the pack lacks no longer log one `ERROR` each
  at boot; `SceneGroups::missing_blocks`, one summary `WARN`, a `WARN` on entering such a scene
  ("Block and scene scripts"; `fix/world-scene-missing-block-log`).
- [12-04-2026] On `fix/game-fishing-cast-mid-rod` (A-34): 301001007, the unlisted group WLD-118
  checked Madame Ping with, is activity 1001's (Sea Lamp) group: the 7.2 client's
  `LampPhaseExcelConfigData` notifies its sibling 301001009, and its NPCs stand at the event's
  layout. The 7.2 client builds NPC 2093 there from the `GroupSuiteNotify` but keeps the entity
  inactive, as expected outside the event; her everyday stand is in neither the 7.2
  `SceneNpcBorn` nor any pack group. The server owes nothing more; WLD-118's check now asks for
  the built entity only. What the client tests before it activates such an NPC was not recovered
  (the 7.2 client is obfuscated and no name led to it). Docs only.
- [12-04-2026] On `fix/world-gadget-worktop-refresh-nits`: official 3.4 `Gadget::revertInitState`
  refuses when any comp's own `revertInitState` does, and only `GearComp` and `ChestComp` accept;
  seals and coin collectors carry `WorktopComp` too, so the worktop check already matches them and
  stays. A kept gadget dying at the refresh is refused and rebuilt, as official has removed it
  before `cleanSuite` and `cleanBin` clears its dead record. Not built: official also refuses every
  other comp (platform, gather, interact, ability, boss and blossom chests and the rest).
- [12-05-2026] On `fix/world-group-suite-reload-trigger` (B-18, B-21): a load keeps a saved end
  suite and runs its `GROUP_LOAD` triggers, and a saved extra suite's load trigger runs before an
  init suite trigger that refreshes the group, by name as official's `std::set` order. Tests
  `a_gm_refresh_to_the_end_suite_runs_its_load_trigger_on_the_next_load` and
  `an_extra_end_suite_runs_its_load_trigger_before_the_init_suites_refresh`, with group
  133301038's triggers, pass on main's code: WLD-178's check expected suite 6's trigger on a first
  load, which official never runs, and now sets the suite with `group suite` before `group
  reload`. WLD-182's points 34 and 36 get official `unhidePoint`'s notify; why the 7.2 map draws
  neither is queued as client recovery. No code changed.
- [12-05-2026] (00:04:10) Replacement follows official `refreshGroupsReplacement` (QST-117's C-15
  second half): a reload hides what the active replacers replace, a registered group anywhere in
  the scene or one left loaded until out of range, after `adjustByKahns`. Before, any loaded or
  nearby valid replacer hid it, so a replacer left loaded with no registration kept the camp
  133001034 away. Daily tasks unregister with force, so the camp is back at the next reload;
  133001306 itself showing again after the relog is still open.
- [12-05-2026] (01:50:00) Replacement review fixes (QST-117's C-15): a forced unregister reloads
  even when the replacer is not loaded, and a registration that leaves with its player asks for a
  reload at the next anchor move, so a far replacer stops hiding its group without a cell crossing.
  Every loaded replaced group unloads at the reload outside dungeons (official `doReload`), so a far
  registered replacer no longer leaves it until out of range. `find_or_load_group` reads the same
  set. On C-15: official 3.4 hides 133001034 only while 133001306 is an active replacer
  (registered, or unregistered and left loaded until out of range), and a daily task's unregister
  reloads at once. 133001306 showing after the relog means it is still registered or was never
  unloaded, the open first half; 133001034 returns once that is fixed. QST-117's check unticked.
- [12-05-2026] On `fix/world-gadget-refresh-revert-refusal`: the suite refresh revert now refuses
  every gadget official 3.4 rebuilds. `revert_to_script` mirrors official `addGadgetComp`: a
  nonzero interact id, a platform, a script `point_type` or a crucible play adds a comp beside
  the type's own, and only a gear, a common chest or a type with no comp of its own reverts in
  place. A rebuilt gadget leaves with `REFRESH`, comes back with its `GADGET_CREATE` (official `createGadget` raises
  it) and no `ANY_GADGET_DIE`; a running platform comes back stopped at its script spot and a
  gather point takes its row's interact flag again. Review fixes: every member `clean` removes
  leaves with `VISION_REFRESH` (`RemoveMode::Refresh`), as official `cleanSuite`, where it used
  `MISS`; a gadget whose gather row is found only by its id still reverts in place, to the
  script's interact flag.
- [12-06-2026] (02:55:00) WLD-182's map question is answered by the human's 12-05 run (A18): the
  7.2 map draws the Enkanomiya point icons, 34 and 36 included, only once their map area is lit
  with the Inscribed Map; unlit, it shows none. The server owes nothing more; the client recovery
  line is closed.
- [12-13-2026] (21:46:48) Design on `fix/world-group-past-event-content`: past event NPCs and
  points showed outside their event. Groups numbered 3, a pack activity id in five digits, then
  three (302001004 is activity 2001's) belong to that activity.
  - world-group: `ActivityGroupGate` gains `activities: HashSet<u32>` (the pack's ids) and
    `activity_open: fn(&World, Entity, u32) -> bool`. `forbidden_by_activity` also forbids a
    group of an activity the scene owner has not open, so `unlisted_npc_born_groups` leaves it
    out of the scene entry notify, and a listed one does not load. Unit tests: an unlisted born
    group of a closed activity is left out while an open one's is named; a listed group of a
    closed activity does not load.
  - resources: `ActivityTables::expiring_points() -> BTreeMap<(SceneId, PointId), Vec<u32>>`,
    the points a cond's `expireExec` locks again (`[point]` in the main world or
    `[point, scene]`), with those conds. Unit test over both param shapes, a meet-only lock and
    an unreadable param.
  - player-core: `unlock_all` skips those points; `relock_event_points(world, player, held)`
    relocks the recorded ones none of whose conds `held` reads as met. Unit tests in
    `scene_progress`.
  - game: `relock_event_points` on `PlayerPhase::Login`, `held` being an open activity of the
    cond or a met cond. Wiring only.
  - In-game: no event NPC by the Starfell Valley waypoint; a fresh account's points.
- [12-13-2026] (22:20:00) Built as designed on `fix/world-group-past-event-content`; each new test
  seen failing on `todo!()` first. Of the 34 unlisted born groups the live pack holds, the 12
  numbered after an activity (301001007, 302001001-302001004, 302001041-302001043, 302002901,
  305003001, 305007001, 305012001) are now left out while their activity is closed; the other 22
  are still named at suite 1 under the 2026-11-26 decision. `unlockmap` no longer opens the 75
  points a cond locks again on expiry (41 of them in the 7.2 point files), and a login relocks
  any an earlier `unlockmap` recorded. In-game checks recorded under WLD-118, ACC-195 and
  ACC-392, not run.
- [12-14-2026] (03:40:00) On `fix/world-group-unlisted-born-off`: `[game.groups]
  unlisted_npc_born` is off by default (human answer 2026-12-14, the second decision at the top of
  this plan): `GroupLoadConfig` and the game's `GroupsSection` default to false and the example
  config sets it. Tests `scene_enter_done_leaves_unlisted_npc_born_groups_out_by_default`,
  `scene_enter_done_adds_unlisted_npc_born_groups_at_suite_one_when_switched_on` and the game's
  `unlisted_npc_born_groups_stay_off_unless_switched_on` replace the on-by-default ones, seen
  failing first; the activity gate test switches the key on.
- [12-23-2026] (15:10:00) On `fix/client-7-3-server`: an out-of-range group with a running script
  timer no longer unloads after `unload_delay` and loses it (`can_unload`, step 3 above); quest
  1009's torch groups 201052009 to 201052012, refreshed from another group, wait on such timers.
  `a_group_out_of_range_stays_loaded_until_its_timer_fired` seen failing first; the time axis and
  world mode tests passed before too and guard the limits. In-game: WLD-435, not run.
- [12-26-2026] (17:40:00) On `feat/server-0114` (WLD-126, WLD-211): `RemoveMode::KillIfAlive` kills a
  gadget without HP too, since the builders' `alive` hook, now `killable`, accepts it (053, same date).
- [12-26-2026] (18:20:00) On `feat/server-0114`, review (WLD-126): `add_extra_suite` of the main suite
  brings back its dead monsters and gadgets. Group 220147009's projectors need it: a wrong order kills
  them and adds suite 1 again for the first one, 9001. Groups 220131003 and 250050001 add their main
  suite right after killing it or once it is dead; 133003917, 133003918, 133007903, 133108126,
  133213135, 240017004, 240511006 and 250016027 to 250016031 add theirs while its members stand or as
  a quest starts. Official 3.4 forgets the deaths of any suite it adds; here an extra suite sharing a
  dead member with the main one still leaves it away. Tests seen failing first. Not run in the game.
- [12-26-2026] (21:30:00) On `feat/server-0114` (HOM-112): a home scene loads its layout's own groups
  beside the arrangement's ("Home scene groups"), so the fire balloons of scene 2007 and the magnet
  bridge of 2008 stand. Both new tests seen failing first. Not run in the game.
- [12-27-2026] (00:32:00) On `feat/server-0114` (WLD-470): `DeathZoneObserveNotify` raises
  `DEATH_ZONE_OBSERVE`. The client sends it when a lens has seen a smoke or a hidden Aranara; both have
  to be members of one group. Param3 is the group's id, which the
  pack's `V3_0/DeathZoneObservation` prints. Tests seen passing on the first run, there was no handler to
  see fail. Not run in the game.
- [12-29-2026] (02:50:00) On `fix/s17-bosses` (WLD-126, WLD-471): `go_to_suite` and the suite removals follow official
  `goToGroupSuite`, `removeExtraGroupSuite` and `killExtraGroupSuite`, see "Extra suites". The scripts agree: all but
  eight of some 1,500 calls of `GoToGroupSuite` stand in groups with an `end_suite`, their editor calls it a change of the group's
  progress, 16 groups wake, kill or move a member the new suite doesn't list behind the call (133008048), and 71 calls
  remove the suite their group starts with. Before, `go_to_suite` cleaned the group and reset its variables, and a removal
  spared what the main suite listed. Two things stay as before, for older packs and for what play shows: the refresh of a
  group without an `end_suite`, and the main suite's triggers and regions through a removal. Tests replaced where they pinned that. Not run in the game.
