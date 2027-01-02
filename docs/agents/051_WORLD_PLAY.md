# Human - World Play

"World / player / features"

"Pure logic, outbox + events"

"World first"

"Drain to fixpoint after each handler"

---

# Agent - World Play

## Scope

Builds `crates/open-shen-world-play`: scene-bound minigames that run on top of groups, in any
scene of a world (big world, dungeon instance, home).

- Galleries: the shared base lifecycle (prestart, start, stop, settle), progress and score, and
  a table of gallery kinds, each kind one or two modules on top of the base.
- Multistage plays: stage sequencing, stage timers, play values, and a kind registry.
- Seal battles (keep alive, kill monster, energy charge) on seal gadgets.
- The events that carry results to the player side, and the API `ScriptLib` calls (053).
- Listed, not designed (limited-time activities are stub-only): activity gallery kinds, tower
  defense plays and scene play battles. Their `ScriptLib` calls and requests are stubs per 062's
  stub rule: start refused, or the base gallery only.

Left to other plans: activity schedules, progress, rewards and per-activity data
(062_FEATURE_ACTIVITY), home galleries' records (052_WORLD_HOME, which builds its kinds on this
crate's base), challenges (047), dungeon pass conditions that wait on a play (050 consumes
`MultistageEnded`), match-started galleries (071, 037).

## Depends on

- 020_ECS_CORE: `Plugin`, `Registrar`, `Phase`, `Event`, `emit`, `Outbox`, `Recipient`,
  `Timers`, `TimerSpec`, `Clock`, `Repeat`, `Fired`, `schedule`, `cancel`, `PausableClock`,
  `GameData`, `PlayerIndex`, `WorldRng`.
- 003_TYPES: `Uid`, `SceneId`, `GroupId`, `ConfigId`, `GadgetId`, `MonsterId`, `Vec3`,
  `UnixMillis`, `Retcode`, `EntityId`.
- 050_WORLD_DUNGEON: `DungeonScene` (galleries inside a dungeon stop when it settles),
  `PassInput::MultistageEnded`, `apply_input`.
- 039_WORLD_SCENE_CORE: `InScene { scene, id }`, `players_in_scene(&World, Entity) -> Vec<Uid>`,
  `SceneRoot`, events `EnteredScene`, `LeftScene`.
- 041_WORLD_SCENE_ENTER: `begin_transfer` with `TransferDest::Pos` (`BackRebornGalleryReq`),
  `ReviveOverride` and `ReviveSlot::AfterLastValid` on the scene (gallery reborn points).
- 019_LUA: a group script's `points` entries (`config_id`, `pos`, `rot`) for revive points.
- 042 and 043 world-combat: events `AllAvatarsDead`, `AvatarDied`, `CreatureDamaged`.
- 044_WORLD_ABILITY_RUNTIME: `attach_ability_groups(world, player, target: GroupTarget, names)`
  and `detach_ability_groups`, each list followed by one refresh (the caller picks avatars or the
  team entity, as official).
- 046_WORLD_GROUP: `raise(world, GroupEvent { kind: EventType, target: GroupTarget, evt })` with
  `EventType::{GalleryStart, GalleryStop, GalleryPreStart, GalleryProgressPass,
  GalleryPlayerLeaveScene, SceneMultistagePlayStageStart, SceneMultistagePlayStageEnd,
  SealBattleProgressDecrease, ..}`, `find_group(world, scene, GroupId) -> Option<Entity>`,
  `member(world, group, MemberKind, ConfigId) -> Option<Entity>`, `ScriptRegion::contains`.
- 048 and 049 world-gadget: `MonsterDied`, `spawn_gadget(world, GadgetSpawn) -> Result<Entity,
  SpawnError>`, gadget state as `u32` (`GadgetStateComp`).

## Design

### Module layout

```
crates/open-shen-world-play/src/
  lib.rs                 PLUGIN, the kind tables, re-exports
  error.rs               PlayError
  gallery/mod.rs         Gallery, GalleryStage, StopReason, start(), stop(), settle, timers
  gallery/progress.rs    GalleryProgress, stage thresholds, scores per player
  gallery/kinds.rs       GalleryKind (all 7.2 type names), GalleryKindDef, GalleryKinds,
                         register_gallery_kind
  gallery/<kind>.rs      one per implemented stage A to C kind (balloon.rs, fall.rs, ...)
  multistage/mod.rs      MultistagePlay, Stage, stage timers, play values
  multistage/kinds.rs    MultistageKind, MultistageKindDef, MultistageKinds,
                         register_multistage_kind
  seal.rs                SealBattle, SealKind
  handlers.rs            InterruptGalleryReq, GetAllSceneGalleryInfoReq, BackRebornGalleryReq,
                         MultistagePlayFinishStageReq
  events.rs              GalleryStarted, GallerySettled, MultistageEnded, SealBattleEnded
```

### The kind table pattern (agent)

Every family (gallery, multistage) is one base component carrying the shared state, plus an
optional kind component holding the kind's own state, plus a registry resource of kind
definitions. A definition is a struct of function pointers, like 020's `Plugin`, not a trait:
each kind is one `const` in its module and the family needs no boxing. The registry is a
resource, not a `const` slice, because 052 (above this crate) registers the home kinds.

```rust
#[derive(Clone, Copy)]
pub struct GalleryKindDef {
    pub kind: GalleryKind,
    /// Inserts the kind component on the gallery entity; refuse to start with a Retcode.
    pub init: fn(&mut World, gallery: Entity) -> Result<(), Retcode>,
    pub on_start: Option<fn(&mut World, gallery: Entity)>,
    pub on_stop: Option<fn(&mut World, gallery: Entity, reason: StopReason)>,
    /// Writes the kind's oneof into SceneGalleryInfo.info.
    pub fill_info: Option<fn(&World, gallery: Entity, info: &mut SceneGalleryInfo)>,
    /// Per-player detail for GallerySettled; None sends the base result only.
    pub settle_detail: Option<fn(&World, gallery: Entity, uid: Uid) -> SettleDetail>,
}

#[derive(Resource, Default)]
pub struct GalleryKinds(BTreeMap<GalleryKind, GalleryKindDef>);
/// Called from `init_world` by world-play (stages A and B) and by 052 (home kinds).
pub fn register_gallery_kind(world: &mut World, def: GalleryKindDef);
```

A kind's runtime reactions (a balloon hit, a gallery score) are ordinary event subscribers and
handlers registered by the kind's module in its crate's plugin, querying their own kind
component. A gallery type with no entry in `GalleryKinds` runs on the base alone: progress,
scores, timers, stop reasons; its first start logs `warn!` once naming the type. This
covers `GALLERY_TYPE_GENERAL` (126 of 1,649 rows) for free and gives every other type partial
behaviour until its module exists.

### Galleries (`gallery/mod.rs`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GalleryId(pub u32);     // GalleryExcelConfigData.id

#[derive(Component)]
pub struct Gallery {
    pub id: GalleryId,
    pub kind: GalleryKind,
    pub scene: Entity,
    pub owner: Uid,
    pub players: Vec<Uid>,          // owner first; galleries in co-op take every scene player
    pub stage: GalleryStage,
    pub control_groups: Vec<GroupId>,
    pub progress: Option<GalleryProgress>,
    pub revive_point: Option<(GroupId, ConfigId)>,
    pub attached: Vec<(Entity, String)>,   // (player, ability group) to detach on stop
    pub transaction: String,               // "<uid>-<gallery>-<start ms>", for logs and Lua
    timer: Option<TimerId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GalleryStage {
    PreStart { ends: UnixMillis },
    Started { started: UnixMillis, ends: Option<UnixMillis> },
    Stopped(StopReason),
}

/// GalleryStopReason, numbers are the base enum's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopReason {
    TimeUp, ClientInterrupt, LuaSuccess, LuaFail, OwnerLeaveScene, InitFailed,
    OtherPlayerEnter, AvatarDie, Finished, FungusAllDie, LifeCountZero,
}

#[derive(Component, Default)]   // on the scene entity
pub struct SceneGalleries(BTreeMap<GalleryId, Entity>);

pub fn start(world: &mut World, scene: Entity, id: GalleryId, owner: Uid)
    -> Result<Entity, PlayError>;
pub fn stop(world: &mut World, gallery: Entity, reason: StopReason);
pub fn find(world: &World, scene: Entity, id: GalleryId) -> Option<Entity>;
```

`start` checks, in order, each with its retcode (base names):

1. The row exists and its `sceneId` is the scene's id, or 0: `GALLERY_SCENE_NOT_MEET`.
2. No gallery with this id is running in the scene: `GALLERY_REPEAT_START`.
3. The owner is in the scene; if the row has a `limitRegion`, the owner is inside it (039 region
   test).
4. The kind's `init` succeeds; a failure stops with `InitFailed` before anything is sent.

Then: spawn the gallery entity, record it in `SceneGalleries`, and either enter
`PreStart` (when `isEnableSinglePrepare` or `isEnableMpPrepare` for the player count; prepare
time from the row) with `GalleryPreStartNotify`, or start at once.

Entering `Started`: send `GalleryStartNotify { gallery_id, player_count, start_time, end_time,
owner_uid }` to the scene, `raise_now(world, GroupEvent { kind: EventType::GalleryStart, target:
GroupTarget::Group(g), evt })` with `param1` = gallery id on every control group `g` (found with
`find_or_load_group`, official `Scene::findGroup`, so a registered group the players' range has
not loaded yet loads for it; `raise_now`, as official `Group::handleEvent` runs every gallery
event at once, queued only while a Lua call runs), run
`on_start`, schedule the duration timer when `duration` is set, emit `GalleryStarted { scene,
gallery, gallery_id, owner, players }`.

`stop` (idempotent: a stopped gallery ignores it):

1. Cancel timers; `stage = Stopped(reason)`; run `on_stop`.
2. The row's ability group lists come off the players in the scene ("Ability groups" below).
3. Send `GalleryStopNotify { gallery_id, reason }` to the scene.
4. Raise `EventType::GalleryStop` on the control groups, `param1` = gallery id, `param2` = the
   reason's code, heard at once like every gallery event, so before step 6's removal
   force-unloads the gallery's groups ("Gallery groups" below).
5. For each player still in the world, emit `GallerySettled { scene, gallery, gallery_id, uid,
   result }` (032 consumes it for feature-activity).
6. Despawn the gallery entity and drop it from `SceneGalleries`.

```rust
#[derive(Clone, Debug)]
pub struct GalleryResult {
    pub reason: StopReason,
    pub success: bool,          // LuaSuccess or Finished, or the kind's own rule
    pub score: u32,             // the player's score, or the progress value
    pub duration: Duration,
    pub detail: SettleDetail,   // kind payload, SettleDetail::None by default
}
```

Automatic stops (base, agent): the owner leaves the scene (`OwnerLeaveScene`, also raises
`GalleryPlayerLeaveScene`); a second player enters the scene of a single-mode gallery
(`OtherPlayerEnter`); the owner's whole party dies (`AvatarDie`), only for kinds whose `init`
opts in, since many galleries survive a death; the dungeon holding the gallery settles
(`LuaFail` unless already stopped).

`InterruptGalleryReq { gallery_id }`: not found `GALLERY_NOT_START`, not the owner
`GALLERY_INTERRUPT_NOT_OWNER`, more than one player `GALLERY_INTERRUPT_ONLY_ON_SINGLE_MODE`, row
says not interruptible `GALLERY_CANNOT_INTERRUPT`; else `stop(ClientInterrupt)`, then the Rsp.

`BackRebornGalleryReq { gallery_id }` (`handlers.rs`, official `onBackRebornGalleryReq` then
`BaseGallery::backRevivePoint`), in official order: no current scene or no gallery row `FAIL`; no
gallery of that id in the scene, or one not running (a prepare counts), `GALLERY_NOT_START`; a
player mid-transfer, or a revive point that does not resolve, does nothing and succeeds; else
`begin_transfer` to the point (group and config id from the row or Lua `SetGalleryRevivePoint`, a
`points` entry of that group's script, official `findGalleryRevivePoint`) in the current scene,
`TransferReason::GalleryBack`, then `EVENT_PLAYER_BACK_GALLERY_REVIVE_POINT` on the control group
with the requester's uid, the point's group and its config id as params 1 to 3. A refused transfer
is its retcode. Official's earlier branch, an active gallery scene transfer awaiter's own reborn
point, has no counterpart: Open Shen builds no awaiter. `BackRebornGalleryRsp` has no base or 7.2
command, so the request is a notify handler and nothing answers it. Tests: the move and the event,
the refusals, and the two silent cases; the client side is WLD-330's in-game check.

Reborn point: while a gallery with a revive point is `Started`, it sets the scene's 041
`ReviveOverride { pos, rot, slot: ReviveSlot::AfterLastValid }` from that point (on entering
`Started` and on `SetGalleryRevivePoint`) and removes it in `stop`, so a team death revives there
unless a no-hurt death keeps the last valid position (official `findRebornPositionRotation` asks
`SceneGalleryComp::findGalleryRebornPosRot` after the last valid position). A scene play
battle's reborn point is asked first, through 041's `NearestReborn` (under "Scene play battle
team entity, born moves and rewards").

### Progress and score (`gallery/progress.rs`)

```rust
pub struct GalleryProgress {
    pub key: String,
    pub ui_form: u32,
    pub value: u32,
    pub stages: Vec<u32>,            // ascending thresholds
    pub passed: usize,               // thresholds reached so far
    pub per_player: BTreeMap<Uid, u32>,
}
impl GalleryProgress {
    pub fn new(key: String, stages: Vec<u32>, ui_form: u32) -> Self;
    /// Returns the thresholds newly passed, in order.
    pub fn add(&mut self, delta: i64) -> Vec<u32>;
    pub fn set(&mut self, value: u32) -> Vec<u32>;
}
```

Pure; values clamp at 0. Each newly passed threshold raises `GalleryProgressPass` with its index.
Every change sends `SceneGalleryInfoNotify` with the full `SceneGalleryInfo` (base fields,
`progress_info_list`, the kind's `fill_info`), coalesced to one notify per gallery per settle by a
react system on `Changed<Gallery>` (agent: Lua often adds score several times in one trigger).

### Gallery kinds (`gallery/kinds.rs`)

`GalleryKind` has one variant per `GALLERY_TYPE_*` string in the 7.2 table (237) plus
`Unknown(u32)`. The official 3.4 server implements 47 kinds as classes; the plan stages them by
the milestone in which their content first matters.

Each item: stage, milestone, kinds (official class names with `_gallery` dropped).

- **A, M5 quests**: base only for `GENERAL`, `PHOTO`, `TREASURE_SEELIE`, `FALL`, `FLOWER`,
  `BALLOON`, `BULLET`, `BROKEN_FLOOR` (world quests and early event leftovers in open-world
  groups).
- **B, M7 dungeons**: `MIST_TRIAL`, `EFFIGY_CHALLENGE_V2`, `LUMINANCE_STONE_CHALLENGE`;
  `TRIAL_AVATAR_TUTORIAL` and `TOWER_CHALLENGE` on the base.
- **C, M8 home**: `HOME_BALLOON`, `HOME_RACING`, `HOME_SEEK_FURNITURE` (052, on the official
  `BaseHomeGallery` behaviour).
- **D, activities (stub-only, listed, not designed)**: start refused or base only, per 062's stub
  rule: `ARENA_CHALLENGE`, `BOUNCE_CONJURING`, `BRICK_BREAKER`,
  `BUOYANT_COMBAT`, `CHAR_AMUSEMENT` (common), `COIN_COLLECT`, `CRYSTAL_LINK`, `DIG_COMBAT`,
  `DUEL_HEART`, `ELECTROHERCULES_BATTLE`, `FISH`, `FUNGUS_FIGHTER_CAPTURE`,
  `FUNGUS_FIGHTER_TRAINING`, `GRAVEN_INNOCENCE_RACE`, `HANDBALL`, `HIDE_AND_SEEK`,
  `INSTABLE_SPRAY`, `IRODORI_MASTER`, `ISLAND_PARTY_DOWN_HILL`, `ISLAND_PARTY_RAFT`,
  `ISLAND_PARTY_SAIL`, `LANV3_BOAT_GAME_MULTI`, `LANV3_BOAT_GAME_SINGLE`, `LANV3_RACE`,
  `MP_BLOCK`, `MUQADAS_POTION`, `SALVAGE_ESCORT`, `SALVAGE_PREVENT`, `SUMMER_TIME_V2_BOAT_RACE`,
  `SUMO_COMBAT`, `TEAM_CHAIN`, `TRIATHLON`, `VINTAGE_HUNTING`, `WIND_FIELD`.
- **E, after a 7.2 data review**: the remaining 190 post-3.4 types run on the base, under the same
  stub rule as stage D.

Stage A kinds run on the base until a quest needs their score notify; `BALLOON`, `FALL`, `FLOWER`,
`BULLET`, `BROKEN_FLOOR` each add one module with their score notify (`GalleryBalloonShootNotify`,
`GalleryFallCatchNotify`, `GalleryFlowerCatchNotify`, `GalleryBulletHitNotify`,
`GalleryBrokenFloorFallNotify` handlers and their `fill_info`). Which Stage A kinds are reachable
in 7.2 open-world groups is checked by the task that writes Stage A (grep of `StartGallery` ids in
the pack's group scripts against the table).

### Multistage plays (`multistage/mod.rs`)

A multistage play is a numbered play inside one group (`group_id`, `play_index`) that runs a
sequence of stages, each with a type, duration and begin time; Lua starts and ends stages.

```rust
#[derive(Component)]
pub struct MultistagePlay {
    pub group: GroupId,
    pub play_index: u32,
    pub kind: MultistageKind,
    pub scene: Entity,
    pub stage: Option<Stage>,
    pub values: BTreeMap<String, i64>,                 // SetSceneMultiStagePlayValue
    pub uid_values: BTreeMap<(Uid, String), i64>,
    pub players: Vec<Uid>,
}
pub struct Stage { pub index: u32, pub stage_type: u32, pub begins: UnixMillis,
                   pub duration: Option<Duration>, timer: Option<TimerId> }

pub fn init(world: &mut World, scene: Entity, group: GroupId, play_index: u32,
    kind: MultistageKind, players: Vec<Uid>) -> Result<Entity, PlayError>;
pub fn start_stage(world: &mut World, play: Entity, stage_type: u32, duration: Option<Duration>);
pub fn end_stage(world: &mut World, play: Entity, success: bool);
pub fn end(world: &mut World, play: Entity);
```

- `start_stage` sends `MultistagePlayInfoNotify` (kind detail through `MultistageKindDef::fill`),
  raises `MultistageStageStart`, schedules the stage timer.
- Stage timer or `end_stage`: `MultistagePlayStageEndNotify`, raise `MultistageStageEnd {
  success }`.
- `MultistagePlayFinishStageReq { group_id, play_index }` (official
  `SceneMultistagePlay::onFinishStageReq`, which no kind overrides): player not in a scene
  `MULTISTAGE_PLAY_PLAYER_NOT_IN_SCENE` (9501), play not found `MULTISTAGE_PLAY_NOT_FOUND` (9502),
  no group `FAIL`; else `EVENT_SCENE_MULTISTAGE_PLAY_END_STAGE_REQ` on the play's group with
  `param1` the play index, `param2` the raw stage type, `uid` the sender and `source_name` the
  stage's name, handled before the answer as official `Group::handleEvent`. The stage keeps
  running: the group's trigger ends it if it wants to. Official answers `FAIL` when
  `handleEvent` fails, which only a null event does (its `processCachedEvent` always answers 0),
  so here the event never fails.
- `end`: `MultistagePlayEndNotify`, emit `MultistageEnded { scene, group, play_index, kind,
  players }` (050 `PassInput::MultistageEnded`, 062 rewards); the settle detail notify
  (`MultistagePlaySettleNotify`) is composed by 062 for kinds that have one, because its contents
  are activity rewards.

`MultistageKindDef { kind, init, fill: Option<fn(&World, Entity, &mut MultistagePlayInfo)>,
on_end }`, same pattern as galleries, kept in a `MultistageKinds(BTreeMap<MultistageKind,
MultistageKindDef>)` resource filled through `register_multistage_kind(world, def)`. The official
kinds are all limited-time activities, stub-only, listed not designed: bounce conjuring, brick
breaker, char amusement, chess, coin collect, fleur fair, hide and seek, Irodori chess, LanV3
boat, mechanicus (the 3.4 `scene_multistage_play_impl` list), and the tower defense family
(chess, mechanicus and Irodori tower defense). They run on the base lifecycle only. 7.2's
`MultistageExcelConfigData` has 4 rows (LanV3 boat among them).

### Seal battles (`seal.rs`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SealKind { KeepAlive, KillMonster, EnergyCharge }   // SealBattleType 0, 1, 2
#[derive(Component)]
pub struct SealBattle {
    pub kind: SealKind, pub seal: Entity, pub radius: f32, pub progress: u32,
    pub max_progress: u32, pub ends: Option<UnixMillis>, pub players: Vec<Uid>,
}
pub fn start(world: &mut World, seal_gadget: Entity, uid: Uid) -> Result<(), PlayError>;
```

Started by Lua `StartSealBattle(gadget config id, params)` on a gadget with the seal role.
`SealBattleBeginNotify`, then `SealBattleProgressNotify` on progress: kill-monster counts
`MonsterDied` inside the radius, energy-charge counts kills and decays on a timer, keep-alive
counts time while a player stays inside the radius. Win at `max_progress`, loss when time runs out
or every player leaves the radius or dies; `SealBattleEndNotify { is_win }`, raise
`SealBattleEnd`, emit `SealBattleEnded`. Milestone 5 (world quest content, agent).

### Scene play battles (agent, WLD-352, build-first sprint)

Official 3.4 `BaseScenePlayBattle` in `scene_play.rs`, on the owner's main world scene (scene 3,
official `getMainWorldScene`), one `ScenePlayBattle` per play id in the scene's
`ScenePlayBattles`; a cleared battle stays at state `None` with its play and owner, as official
keeps its battle object.

- `enable(scene, play, Direct | Match)`: refused until the play's last battle is cleared (official
  `onBattleInit` needs state `None`). Each enable builds a new battle, as official `enableBattle`
  does, so uid values and the team gadget start empty; before the first enable the calls answer
  official's no-battle failure. Init starts the
  5 s player count: a direct battle with more than one world player is interrupted; in Init the
  battle prepares once its minimum (direct 1, match the `MpPlayMatchExcelConfigData` row's
  `minPlayers`) stands inside the entry's centre and radius. A direct battle with its owner inside
  prepares at once. The prepare lasts `prepareTime`, or a direct battle's non-zero
  `singlePrepareTime`, then Ready.
- Lua's `prestart` (Ready only) reads `duration`, `start_cd`, the stage thresholds and `mode`;
  Prestart, then Start after `start_cd`, then a Lose stop after `duration`.
- `add_progress` only in Start and not while interrupting; a stage change raises
  `EVENT_SCENE_MP_PLAY_BATTLE_STAGE_CHANGE` (old, new, last stage) and the last threshold wins.
  `sub_progress` in any state, floored at 0.
- `stop`: the settle event (`ScenePlayBattleSettled`, every world player with its uid values),
  the score (a win of a play type whose `MpPlayScoreExcelConfigData` row has `isCalcScore` and
  type 1 or 3: `param[0]` minus the cost time, floored at 0), the group result event, the result
  notify to the scene, then the clear. `interrupt` raises its event and notify, then reads the
  state again, as official: stops as Interrupt from Ready, Prestart or Start, else clears, so a
  handler that failed the battle leaves one settle.
- Group events go to the entry's activate, open, born, reborn and reward groups (each found or
  loaded, official `Scene::findGroup`), with the owner as `uid`. Outside Lua they run at once
  (`Group::handleEvent`); under a Lua call they queue, and the clear that follows queues behind
  them, so a result handler of a win from Lua (Aster's `UpdateAsterProgress`) still reads the uid
  values, as official runs it before `onBattleClear`. A stop always queues its clear behind
  `ScenePlayBattleSettled`, Lua or not, so the seam feeds the settle before the clear's exits.
  Every state change also sends `ScenePlayBattleInfoNotify` to the scene.
- `ScenePlayBattleToggled` on each enable and clear lets the seam refresh 071's `MatchFacts`.
- `direct_battle_running` answers 033's listing check 1227.

The game seam (`seam/scene_play.rs`) is official `PlayerScenePlayComp` around it, acting only for
a player in its own world (official `isInMyPlayerWorld`; every play and battle lives on the own
world's scene 3) and reading a play's entry from its record's `entry_id`: the skipped match's
`EnableDirectBattle` (071, an open play only, as `enableBattle`), `onMatchSucc` from
`StartMatchedPlay` (an open play of the host with no battle gets a Match battle; an mp play's
skip is official `jumpMpPlay`, 071's `JumpMpPlay`, and never reaches it), the login reload of an
activated or open play's groups (`loadDynamicGroups` with the entry's `reviseId`; a relogin and a
disabled entry skip it, as official `onLogin`), the logout interrupt, and the GM opener
`sceneplay` (034): `open` runs official GM `CREATE`, `ACTIVATE` and `OPEN` through the seam's
`activate` and `open` (record, both group lists registered, `EVENT_SCENE_MP_PLAY_OPEN` to the
activate groups, `ScenePlayInfoListNotify` after each as official `notifyAllData`), `close` runs
`close` (interrupt and unload); the activity cond execs run the same three (071, FEA-384). An
open before the main world scene exists (official always has it) raises its event on the owner's
next `SceneInitFinished` there, and the GM `open` says so;
`battle <play> <1|2|3|4>` mirrors official's operations (1 needs the play open, as
`enableBattle`; the win and lose stop with no state check, as official `stopBattle`). The
settle reaches 061's `MP_PLAY_*` kinds through `seam/watcher.rs`.

`ScenePlayOutofRegionNotify` for a play with no battle running (official logs and ignores it)
answers the reporter alone with `ScenePlayBattleInterruptNotify` (state Start) then a lost
`ScenePlayBattleResultNotify`, as an interrupt ends a battle. A 7.2 client keeps a battle's limit
region across a relog, so one whose battle the server lost to a restart or logout would otherwise
stay boxed in the play's area. Unit tests cover the reply and its absence during a running battle;
the client dropping the region is an in-game check (WLD-352).

The play team entity, the born and safe point moves, the reborn point a revive uses and the
direct-to-bag reward are under "Scene play battle team entity, born moves and rewards". Not built:
cancelling the owner's match at the clear. Joins, their watchers and ability groups, the immediate
interrupt of a direct battle and the mp-mode and all-avatar-die observers are under "Scene play
battle joins", which also says why the combat statistics are not built. The logout interrupt's
settle reaches no watcher of the leaving owner: the `Leaving` hooks only queue, and the queue
drains after the extract (official feeds it before the save); no owned watcher counts an interrupt
today. Activity cond execs activate, open and close scene plays (071 "Mp play and scene play",
FEA-384).

### As built against official 3.4 (agent)

The galleries and seal battles above were checked against official `BaseGallery`,
`SceneGalleryComp`, `GalleryProgress` and `GadgetSealComp` before the build. Where they disagree,
official wins and this list replaces the text above.

Galleries:

- `start(world, scene, id)` takes every player of the scene, as official `StartGallery`'s
  `getPlayerUidSet`; the owner is the scene's owner (`SceneRoot.owner`), not a caller's uid.
  Refusals in official order, all `FAIL` as official's `-1` (it never sends
  `GALLERY_REPEAT_START` or `GALLERY_SCENE_NOT_MEET`): no row (`UnknownGallery`), a home scene,
  the id already in the scene, a player already in another running gallery of the scene, the
  row's `sceneId` not exactly the scene's (official has no "0 means any"; three of the four 7.2
  rows with no scene are home galleries), the kind's `init`, then the kind's `can_start`
  (official `isCanStart`). No `limitRegion` check: official has none, and the regions are client
  level data.
- `start_home(world, scene, id, players, owner)` is official `initHomeGallery` for 052: a home
  kind (`GalleryKind::is_home`, official's `BaseHomeGallery` cast), a home scene, no running
  gallery in it, the owner among `players` and in the scene, all `FAIL`; no row scene
  check (a home kind's `can_start` checks its furniture scene, as official `isCurSceneValid`),
  then the same `init`, `can_start` and prepare as `start`.
- `any_running(world, scene)` is official `isAnyGalleryStarted` (a prepare counts), for 050's
  candidate team create: `init_world` pushes it onto 050's `CandidateChecks::gallery_started`.
- Prepare: alone in the world with `isEnableSinglePrepare` and a non-zero `singlePrepareTime`.
  The mp prepare switch is scrambled in 7.2 (the field the pack names `isEnableMpPrepare` holds
  3.4's `isPermitInputInPrepare`), so a co-op start never prepares.
- Times on the wire are scene-time seconds (`PausableClock` of the scene), and the timers run on
  that clock. A zero `duration` has no timer and sends `end_time` equal to `start_time`.
- Group events go to the row's `controlGroupId` only (no group, no event): `GALLERY_PRE_START`
  and `GALLERY_START` with `param1` the id and `param_str1` the transaction; `GALLERY_STOP` with
  `param1` the id, `param2` the caller's interrupt flag, `param3` the reason's code. The flag is
  an argument of `stop`, as official `forceStopAndClearGallery`'s `is_interrupt`: off for the
  duration timer, the client interrupt and the luminance stone's `AvatarDie`, on for the owner
  leaving; Lua `StopGallery` passes its `is_fail`, `StopGalleryByReason` `reason != LuaSuccess`.
  `StopReason::None` is code 0, which `StopGalleryByReason` accepts as official.
- Notifies go to the gallery's players standing in its scene. Start: `GalleryInitNotify` before
  the prepare or the start, `GalleryStartNotify`, then `SceneGalleryInfoNotify`. Stop:
  `GalleryStopNotify` with the reason (7.2's message drops it).
- Transaction: `"<owner uid>-<gallery id>-<unix seconds>-<n>"`, `n` counting per world task.
- Automatic stops: a gallery player leaving the scene raises `GALLERY_PLAYER_LEAVE_SCENE` (`uid`,
  `param1` the scene id, `param2` the destination scene id or 0); the owner leaving for another
  scene stops it with `OwnerLeaveScene` unless the scene is a dungeon. No stop on a dungeon
  settle, on another player entering or on a death in the base: those are kind rules
  (`OtherPlayerEnter` is Irodori's, `AvatarDie` the luminance stone's, below). A kind's
  `on_avatar_died` runs during the prepare too (official `isStart` is prepare or start), and its
  `on_player_enter` for any player entering the scene of a running gallery. A scene that despawns
  drops its galleries with no events, as the official scene destructor.
- `GallerySettled` per gallery player still in the world stays our crossing-5 event; official's
  base settles nothing and its kinds settle through their activity.
- `InterruptGalleryReq`: not running (or not started) `GALLERY_NOT_START`, row not interruptible
  `GALLERY_CANNOT_INTERRUPT`, more than one gallery player `GALLERY_INTERRUPT_ONLY_ON_SINGLE_MODE`;
  the owner check is the home scene's and belongs to 052. `GetAllSceneGalleryInfoReq`: the
  running galleries of the requester's scene that hold the requester.
- Reborn point: `gallery/revive.rs` sets the scene's `AfterLastValid` override from the
  first running gallery (by id, a prepare included) whose revive point resolves in its loaded
  group's `points`, and removes it when none does; run on prepare, start, stop and
  `set_revive_point`.
- Not built: the row's
  `groupId` registration (no 7.2 gallery group is `dynamic_load`, so official's call is a no-op
  on this data), the sword way and vintage hunting start checks (activities).
- `on_quit_mp_mode(world, host)` is official `onQuitMpMode`: 033's `quit_now` (official
  `internalQuitMpMode`) calls it after the mode flag notify and before the quit notify, and every
  gallery of the host's current scene, a prepare included, stops with `StopReason::None` and the
  interrupt flag on (official `forceStopAndClearGallery(id, true, GALLERY_STOP_NONE)`).
- `GalleryKind` has an `Unknown` unit variant for a type newer than 7.2, not `Unknown(u32)`: the
  table's types are strings. Every kind without a module runs on the base and warns once per type.

Progress (official `GalleryProgress`; `per_player` dropped, kinds keep their own scores):

- Thresholds must start at 0 and hold at least two entries. The value clamps to the last one;
  `NoDegrade` never drops below the stage reached. The stage is the index of the last threshold
  the value reached, the last threshold counting as full, not as a stage.
- A change raises `GALLERY_PROGRESS_EMPTY` at 0 or `GALLERY_PROGRESS_FULL` at the last threshold
  (`source_name` the key, `uid` the owner), then `GALLERY_PROGRESS_PASS` on any stage change, up
  or down (`param1` the new stage, `param2` 1 when not lower, `param3` the old stage). A progress
  with a UI form other than 0 queues the coalesced `SceneGalleryInfoNotify`.

Stage B kinds: `MIST_TRIAL` and `EFFIGY_CHALLENGE_V2` read the player's activity state and its
excels (062), so they run on the base. `LUMINANCE_STONE_CHALLENGE` reads its row only and is
built: `param[0]` and `param[1]` the normal and special `monsterId:score` lists, `param[2]` the
mud score; `update_score` takes `uid`, `monster_id` and `clean_mud_num`; it stops with
`AvatarDie` once its player's whole team is dead and settles only on `TimeUp` or
`ClientInterrupt`. 7.2 has one row (19001) and its group's Lua module is an empty stub, so it is
unreachable until that module exists.

Seal battles (official `GadgetSealComp`, `SealBattleBase`):

- `seal::start(world, gadget, uid, SealParams)`: a `SealGadget` of a scene, no battle already on
  it, the starter in the world. `SealBattleBeginNotify`, then a one second wall timer.
  `EVENT_SEAL_BATTLE_BEGIN` is never raised, as official.
- Inside means any scene player's current avatar within `radius` on the plane (strictly less).
  Keep alive: in and still in adds `in_add` per second, out and still out takes `out_sub` per
  second (floor 0) and fails `fail_time` seconds after the progress first sits at 0; crossing the
  edge changes nothing; a progress notify every tick, no end time. Kill monster: each
  `MonsterDied` of `monster_group_id` in the scene adds 1, anywhere; a tick with nobody inside,
  or past `kill_time`, loses; a progress notify every tick with the end time.
- End: the battle goes first, then `EVENT_SEAL_BATTLE_END` on the gadget's group (`param1` the
  config id, `param2` 1 on a win, `uid` the starter, source the gadget), `SealBattleEndNotify`,
  then `SealBattleEnded { uid, scene_id, group_id, config_id, win }` for the quest side. A starter
  who leaves the scene, a starter alone in the scene whose team dies, or a starter with no current
  avatar on a tick loses. The seal gadget despawning loses at once, as official
  `onBeforeLeaveScene`, with the end notify sent to the scene; the tick timer is owned by the
  scene, not the gadget. Notifies otherwise go to the gadget's viewers. 039's
  `InfoHooks::leaving` runs on each non-avatar `despawn_entities` takes, before its disappear
  (official `onBeforeLeaveScene`); the seal's hook (`on_leaving`) ends the battle there, so the
  end notify reaches the gadget's viewers first, as official. That end handles
  `EVENT_SEAL_BATTLE_END` at once (`raise_now`, official `Group::handleEvent`), and the hook
  runs ahead of world-group's. On a direct despawn (gadget death, `leave_dead`, `kill_self`, an
  ability kill) a trigger therefore still finds the seal in its group; a removal through
  world-group's `remove_member` (suite removal, `RemoveEntityByConfigId`,
  `KillEntityByConfigId`) unlists it before the despawn, so there it is already gone. On a gadget
  death the end now runs before the queued `GadgetDied` handling and `EVENT_ANY_GADGET_DIE`. Other
  ends keep the queued raise: official handles every end at once, but here the
  `EVENT_ANY_MONSTER_DIE` of a winning kill and the tick's progress decrease are queued, and an
  end run ahead of them would reorder them. A despawn that skips `despawn_entities` (a scene's)
  still loses at once through `SealWatch`, the notify going to the scene.
- Energy charge (official `SealEnergyChargeBattle`, agent, built 11-26): the Lua table needs
  `radius`, `max_energy` (sent as the max progress), `battle_time`, `monster_group_id`,
  `auto_charge`, `auto_decline` and `default_kill_charge`, all present or the start fails. Each
  `MonsterDied` of `monster_group_id` in the seal's scene, anywhere, adds the monster's Lua
  `kill_score` (019's `MonsterScript`, carried on world-gadget's `KillScore` into `MonsterDied`),
  else `default_kill_charge`; a kill worth 0 changes nothing, any other sends a progress notify
  and wins at `max_energy`. The tick: the first one only stamps the time; then past
  `battle_time`, or with the starter's current avatar 50 m or more from the seal on the plane, or
  an `Entering` destination that far, it is lost. Inside counts only living avatars. In and still
  in adds `auto_charge` a second, out and still out takes `auto_decline` (floor 0), and in then
  out raises `EVENT_SEAL_BATTLE_PROGRESS_DECREASE` on the seal's group (`param1` the config id,
  source the seal, `uid` the starter); a progress notify with the end time every tick, then the
  win at `max_energy`. Official's `SealEnergyChargeBattleBeginEvent` and `EndEvent` feed only the
  1.x Aster activity, which 7.2 lacks, so neither is built. No 7.2 group starts one; the gadget
  (70950015) is still a 7.2 `SealGadget`.

Tests: as listed under Tests below.

### Stage D kinds a `ScriptLib` name reads (agent, 053 batch 5)

The every-`ScriptLib` priority (human, 2026-11-21) lifts stage D's stub rule for the kinds whose
state a bound name reads. Each is checked against official 3.4.

- `start_for(world, scene, id, players: Vec<Uid>)`: official `initGallery` and `startGallery`
  for a given uid set (Lua `SetPlayerStartGallery`); `start` is `start_for` with every scene
  player. Same refusals as `start`, a uid already in a running gallery of the scene among them.
  The uids need not stand in the scene (official `player_uid_set_` keeps them all); the notifies
  reach the ones that do. `Gallery::player_count` counts only those standing in the scene at the
  start (official `player_info_map_`, filled by `BaseGallery::init`), and is what the start
  notify, the scene gallery info and the single-player interrupt check read. The cap of four
  uids is the binding's, as official.
- `prepare_for(world, scene, id, players)`: official `initGallery` alone, for 062's
  electrohercules difficulty pick. The same refusals as `start_for`, then the gallery is spawned,
  its groups registered and its kind's `init` run; it waits in `GalleryStage::Init`: no notify,
  no control group event, not running, so it holds none of its players and nothing that walks
  the running galleries (leave, death, entry, interrupt) sees it. `start_for`, and so Lua
  `StartGallery`, on a prepared gallery starts it (the kind's `can_start`, then the prepare or
  the start); one of its players running another gallery refuses that start and leaves it
  prepared. Official `initGallery` also puts the players in the scene's gallery uid set, which
  refuses them another gallery while it waits, and official Lua `StartGallery` runs `initGallery`
  first, which refuses an existing gallery; here a prepared gallery holds no player and a start
  runs it (062's ruling, open question there).
- `gallery/handball.rs`, official `HandballGallery`: `HandballBall(Option<BallPlace>)`, a
  `pos` and `rot`, on the gallery from `init`. `set_ball(world, gallery, pos, rot) -> Result<(), Retcode>`
  for a running handball gallery (a prepare counts, official `isStart`), `FAIL` otherwise; it
  queues the info notify (official `notifyGalleryInfo`). `fill_info` writes `handball_info`
  (`is_have_ball`, `ball_place_info`) once a ball is set, nothing before, as official `toClient`.
- `gallery/coin_collect.rs`, official `CoinCollectGallery`'s `uid_2_choose_skill_no_map_`:
  `CoinCollectSkills(BTreeMap<Uid, u32>)` on the gallery from `init`. Official fills it at start
  and on a gallery player's first entry from each player's opening `CoinCollectActivity` choice
  (`getChooseSkillNoByLevelId`), read here through the `CoinCollectChoice` resource the game sets
  to 062's `coin_collect::chosen_skill`; a player without the activity gets no entry, so
  `GetCoinCollectGalleryPlayerSkillInfo` answers `{}` for it. Official `onPreStart` seeds each
  level's choice with its first `skillNoList` entry (0 for none) and only
  `CoinCollectChooseSkillReq` changes it, which the 7.2 client lacks, so the choice is always the
  level's first skill. Each chosen skill row's `abilityName` groups (a list in 7.2) go on the
  player's avatars with the none filter after the choices at the start and on a first entry,
  and come off at the stop and when the player leaves the scene, as official
  `addCoinCollectAbilityGroupToPlayer` and `delCoinCollectAbilityGroupToPlayer`. Official
  `onPlayerEnter` acts only for a player missing from `player_info_map_`, which a leave never
  clears, so a leaver's return gets nothing back; here a player already in `CoinCollectSkills`
  is skipped. The kind's leave runs before the base's, so an owner whose leave stops the gallery
  is still found; the stop also takes the groups off a player with no scene yet (a leave whose
  `LeftScene` is still queued). A skill without a row changes nothing. Score and settle: "Coin collect result" below.
- `INSTABLE_SPRAY`: `InstableSprayRandomBuffs` rolls through `gallery/instable_spray.rs`
  ("Instable spray buff gacha" below) and `InstableSprayGetSGVByBuffId` reads only its excel; the
  game seam registers the kind's start, stop, score and info (062 "Instable spray kind").

### Ability groups (agent, 053 batch 8)

Official `BaseGallery::addAbilityGroupToAllPlayer`, `delAbilityGroupToAllPlayer`,
`dellAllAbilityGroups` and the four selectable group calls, over 044's `attach_ability_groups`
and `detach_ability_groups`. 017's `GalleryRow` reads `abilityGroupList`,
`teamAbilityGroupList`, `selectableAbilityGroups` and `selectableTeamAbilityGroupList`, all
named in 7.2.

```rust
// gallery/ability.rs
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupChange { Attach, Detach }
/// Official `attachAbilityGroup`, `delAbilityGroup` and their team twins; `uids` empty is all.
pub fn change_selectable_group(world: &mut World, gallery: Entity, target: GroupTarget,
    change: GroupChange, uids: &[Uid], index: u32) -> Result<(), Retcode>;
```

- `change_selectable_group` is `FAIL` while the gallery is not running (official `isStart`, a
  prepare counts) or when `index` is past the row's `selectableAbilityGroups` (`Avatars`) or
  `selectableTeamAbilityGroupList` (`Team`). Otherwise the listed uids that are gallery players
  (every gallery player for an empty list) and stand in the gallery's scene each get the group,
  and the answer is `Ok` even when nobody did, as official.
- Start: in `do_start`, before the kind's `on_start`, every gallery player standing in the
  scene gets each `abilityGroupList` group on its avatars and each `teamAbilityGroupList` group
  on its team entity (official `start` adds them after the progress start, before `onStart`; a
  prepare adds none).
- Stop: in `stop`, after the kind's `on_stop`, every gallery player standing in the scene loses
  all four lists (official `dellAllAbilityGroups` removes the selectable groups too).
- Each list goes to 044 whole, team list then avatar list, so each target refreshes once per
  start or stop, as official's one `tryRefreshAbilityGroup`. Most 7.2 gallery group names have no
  definition in the pack and are skipped with a warning
  (`079#gallery-and-activity-ability-groups`).
- Leave: `on_left_scene` takes all four lists off the leaving player for each running gallery
  that holds it, before the owner's stop (official `onPlayerLeaveScene`).
- Tests (`gallery/ability.rs`): `start_adds_the_rows_groups_and_stop_takes_every_list_away`,
  `a_selectable_group_needs_a_running_gallery_and_an_index_in_the_list`,
  `a_selectable_group_reaches_the_listed_gallery_players_only`,
  `leaving_the_scene_takes_the_galleries_groups_off_the_leaver`.
- In-game, on `gallery/ability.rs`: a mist trial room buff (053's check) and the start lists
  of a balloon gallery, both waiting on their activity.

### Multistage base and the char amusement kind (agent, 053 batch 12)

Built for 053's multistage and char amusement names, read against official 3.4
`SceneMultistagePlayComp`, `SceneMultistagePlay` and `CharAmusementMultistagePlay`. It replaces
the sketch under "Multistage plays" above where they differ: official has no stage index, no
generic play values and no `MultistageEnded` for char amusement (only the mechanicus, chess and
Irodori kinds call the dungeon's `onMultistagePlayEnd`), so neither is built. Two kinds exist
(mechanicus since batch 19, char amusement), so the kind is an enum matched in `mod.rs`, not a
registry.

```rust
// multistage/mod.rs
/// Official `createPlay`'s Lua path builds types 1, 2, 4, 5, 6 and 7; 1 and 7 are built here.
pub enum MultistageKind { Mechanicus, CharAmusement }
impl MultistageKind { pub const fn from_code(code: u32) -> Option<Self>; pub const fn code(self) -> u32; }

#[derive(Component, Default)]            // on the scene
pub struct SceneMultistagePlays(BTreeMap<(GroupId, u32), Entity>);

#[derive(Component)]
pub struct MultistagePlay {
    pub group: GroupId, pub play_index: u32, pub kind: MultistageKind, pub scene: Entity,
    pub players: BTreeSet<Uid>,
    pub stage_type: u32, pub stage_name: String,
    pub begin_s: u32,          // the scene clock's seconds at the stage start
    pub duration_s: u32,       // the last timed stage's, kept by a later untimed one
    stage_ended: bool,
    uid_values: BTreeMap<Uid, BTreeMap<String, i32>>,
    timer: Option<TimerId>,
}

pub fn init(world: &mut World, scene: Entity, group: GroupId, play_index: u32, kind_code: u32,
    players: BTreeSet<Uid>, params: &BTreeMap<String, u32>) -> Result<Entity, PlayError>;
pub fn find(world: &World, scene: Entity, group: GroupId, play_index: u32) -> Option<Entity>;
pub fn start_stage(world: &mut World, play: Entity, duration_s: u32, stage_type: u32,
    name: &str, params: &BTreeMap<String, u32>) -> Result<(), PlayError>;
pub fn end_stage(world: &mut World, play: Entity, success: bool);
pub fn end(world: &mut World, play: Entity, success: bool);
pub fn set_value(world: &World, play: Entity, key: &str) -> Result<(), PlayError>;
pub fn set_values(world: &World, play: Entity, keys: &BTreeMap<String, u32>) -> Result<(), PlayError>;
pub fn set_uid_value(world: &mut World, play: Entity, uid: Uid, key: &str, value: i32);
pub fn uid_value(world: &World, play: Entity, uid: Uid, key: &str) -> i32;
pub fn add_uid_value(world: &mut World, play: Entity, uid: Uid, key: &str, delta: i32)
    -> Result<(), PlayError>;
```

- `init` (official `initPlay` then `createPlay`): refused for an empty uid set, a play already
  keyed `(group, play_index)` in the scene, or a type that is not built; then the kind's init.
- `start_stage` (official `startStage`): sets the type and name, runs the kind's stage init
  (refused if it fails, nothing else changes), starts a scene-clock timer when `duration_s` is
  nonzero (cancelling a running one), clears the stage-ended flag, records `begin_s`, runs the
  kind's stage start, sends `MultistagePlayInfoNotify` to every scene player and raises
  `EVENT_SCENE_MULTISTAGE_PLAY_STAGE_START` on the play's group (`source_name` the stage name,
  `param1` the play index, `param2` the stage type). A start never checks the previous stage.
- `end_stage` (official `endStage`): nothing once the stage ended; else cancels the timer, runs
  the kind's stage end, sends `MultistagePlayStageEndNotify` to the scene and raises
  `EVENT_SCENE_MULTISTAGE_PLAY_STAGE_END` (`param3` 1 or 0). The stage timer firing is
  `end_stage(true)`. The binding's stage name is only logged, as official.
- `end` (official `endPlay`): `end_stage(success)`, `MultistagePlayEndNotify`, then the play is
  despawned and unkeyed (official erases it), so a second end finds no play.
- `set_value` and `set_values`: official sets only keys a kind registered a setter for; char
  amusement registers none, so a key is always refused (an empty table succeeds). Values are
  never stored. `set_uid_value` always succeeds, `uid_value` is 0 for an unknown uid or key,
  `add_uid_value` is refused unless the uid and key were set before.
- The scene's despawning hook takes its plays with no events, as galleries.
- Not built: the GM press mode and every other kind. `MultistagePlayFinishStageReq` is built
  under "Packets". Official `onGroupRemove` is under "M8 sweep fixes".

```rust
// multistage/char_amusement.rs
pub const IDLE: u32 = 3;
pub const GALLERY: u32 = 11;
pub const PREVIEW: u32 = 12;

/// Official `CharAmusementTrialAvatarInfo`.
pub struct TrialSlot { pub trial_ids: Vec<u32>, pub created: bool }

/// Official `CharAmusementDungeonContext`, on the dungeon's scene.
#[derive(Component)]
pub struct CharAmusementContext {
    pub stage_id: u32, pub level_ids: Vec<u32>, pub level_index: usize,
    pub slots: BTreeMap<Uid, TrialSlot>, assigned: bool,
}
impl CharAmusementContext {
    pub fn new(tables: &CharAmusementTables, stage_id: u32, team: &BTreeSet<Uid>) -> Option<Self>;
    pub fn next_level(&mut self) -> bool;
    pub fn assign_trial_avatars(&mut self, tables: &CharAmusementTables, rng: &mut WorldRng) -> bool;
}
/// The team is the scene's `DungeonScene.team`; false without one or a context.
pub fn insert_context(world: &mut World, scene: Entity, stage_id: u32) -> bool;

#[derive(Component)]
pub struct CharAmusementPlay { /* official CharAmusementMultistagePlay's fields */ }
pub fn gallery_ids(world: &World, play: Entity) -> Option<Vec<u32>>;
pub fn add_score(world: &mut World, play: Entity, score: u32) -> bool;
pub fn switch_team(world: &mut World, play: Entity, preview_index: u32) -> Result<(), PlayError>;
```

- `CharAmusementContext::new` is official `init` with no GM list: the stage row's `levelList`;
  `None` without the stage row or with an empty list (a `STAGE_TYPE_RANDOM` stage draws from the
  overall row's level pool, server-only: 079#char-amusement-overall-server-fields). A slot per
  team uid, empty.
- `assign_trial_avatars` is official `randomAssignTrialAvatar`: false once the current level
  assigned or past the list, or for a level without trial avatars; a lone player gets the
  whole list, else each of the first `team size` entries (cycling the list) goes to a uid drawn
  from those still unassigned with `WorldRng`. Each slot is marked not created.
  `next_level` is official `checkAndSetNextLevel`.
- `insert_context` (the seam, at entry): `new`, then `assign_trial_avatars`, onto the scene.
- The play's init (official `initByDungeonContext`) copies the context's level ids, stage id and
  team (the slot uids), maps each level to its row's `galleryId` (a level without a row is
  skipped), and each slot's trial ids to their `TrialAvatarExcelConfigData` avatar ids. Without a
  context it stays empty and still succeeds, as official.
- Stage init: `PREVIEW` adds 1 to the preview index and needs `preview_stage_index` in the table
  (refused without it; a different value is only logged); `GALLERY` the same with
  `gallery_stage_index`; anything else succeeds.
- Stage start: a `PREVIEW` past the first moves the context to the next level, drops slots of
  uids no longer in the team, assigns trial avatars and refreshes the avatar ids; `GALLERY`
  zeroes the score.
- Stage end: a `GALLERY` stage adds `now - begin_s` (scene seconds) to the cost times.
- `fill` writes `char_amusement_info`: the preview index, the total cost time, the level id of
  the preview index (none past the list), each uid's avatar ids, the stage id (the punish time
  needs a match id, never set here).
- A team member finishing a transfer into the play's scene (world-scene's `TransferFinished`, official
  `onPostEnterScene`, a same-scene transfer included) during a `PREVIEW` stage joins the
  preview-entered set; when that set equals the team, `EVENT_CHAR_AMUSEMENT_DUNGEON_ALL_PLAYER_ENTER`
  is raised on the group (`param1` play index, `param2` stage type). The player then gets the
  play's `MultistagePlayInfoNotify`.
- A player leaving the scene leaves the team, the avatar ids and the preview set; during a
  `PREVIEW` the event is tried again when they had not entered, and the scene gets the info.
- `switch_team` is official `switchTeam`: refused unless `preview_index` is the current one, the
  stage is `PREVIEW`, the index is not 1, and the scene holds a context. It then succeeds, as
  official's `createAvatarsAndSetToScene` returns 0 whatever it does (its `-1` paths only end one
  uid's loop). The lending is under "Batch 12 review fixes".
- `add_score` is official `addGalleryScore` (saturating); nothing reads the score here but
  official's logs.
- The end calls each scene player's activity, under "M8 sweep fixes".
- Not built: match punish times, avatar death
  counts, the logs, official `checkJumpToSceneValid` (a team uid's transfer out of the dungeon is
  refused with 529 but for the reasons it lists) and `checkMpSceneEnterable` (only team uids
  enter).

### Batch 12 review fixes (agent)

Read against official 3.4 `CharAmusementCommonGallery`, `scene_gallery_comp.cpp`'s kind switch,
`CharAmusementMultistagePlay::createAvatarsAndSetToScene` and `CharAmusementActivity`'s
`initEnterSceneAvatar`, `setInDungeonAvatarsAndRecallOld` and `recallInDungeonAvatars`.

```rust
// gallery/char_amusement.rs
/// Official `CharAmusementCommonGallery`'s fields, on the gallery from `init`.
#[derive(Component, Default)]
pub struct CharAmusementScore { pub cur_score: u32, pub max_score: u32,
    pub is_last_level: bool, pub is_finish: bool, pub is_success: bool }

// gallery/kinds.rs: the Lua table's whole numbers and booleans, by key
pub struct ScoreUpdate { pub numbers: BTreeMap<String, i64>, pub flags: BTreeMap<String, bool> }

// multistage/char_amusement.rs
pub struct CharAmusementPlay { /* .. */ pub stop_reason: StopReason }
/// `switch_team` past its checks; the seam lends each uid's slot.
pub struct CharAmusementTeamSwitch { pub scene: Entity, pub uids: Vec<Uid> }   // an Event
```

- The char amusement gallery kind covers every 7.2 `GALLERY_TYPE_CHAR_AMUSE_*` type. Official
  3.4 maps seven (`SPIN_BALL`, `PILLAR`, `RUN_ON_WATER`, `BASE_BALL`, `FOOT_BALL`, `BRICK_WALL`,
  `BATTLE`); `ACE_COMBAT`, `BASKETBALL_SHOOT`, `BROKEN_FLOOR` and `CUSTOM` came later and take
  the same kind (agent pick). `on_start` zeroes the score (official `onStart`). `update_score` is
  official `updatePlayerScore`: `add_score` adds (saturating), `max_score` sets, the booleans
  `is_last_level`, `is_finish` and `is_success` set, then the info notify; it answers 0.
  `fill_info` writes `char_amusement_info` (official `toClient`). `on_stop` is official `onStop`:
  the scene's first char amusement play takes the stop reason, and a `GALLERY` stage start puts
  it back to `None`; official reads it only for its logs.
- `UpdatePlayerGalleryScore` passes Lua booleans into `flags`; numbers stay in `numbers`.
- A play whose group is removed goes with it: official `onGroupRemove`, under "M8 sweep fixes"
  (it replaced the stale play check built here).
- `insert_context` inserts nothing and answers false when the first level assigns no trial
  avatar; 062's start refuses such a stage before entry, as official `onDraftProgressFinish`.
- Lending, in the game seam (`seam/char_amusement.rs`, with player-core):
  - One uid's slot of the scene's context, skipped once created. Each trial id reuses a trial
    avatar of its avatar id the player holds, else player-core `grant` with
    `TrialGrant::Activity` (record `(13, 0)`) and `GrantMode::Force`. A missing row or a refused
    grant takes back what this call made and leaves the slot. Else the slot is created,
    player-core's `set_scene_team` fields exactly those guids led by the first, and activity
    trial avatars not among them are removed (official `setInDungeonAvatarsAndRecallOld`).
  - Switch: on `CharAmusementTeamSwitch`, each listed uid in the scene. The Lua answer is 0
    whatever the lending does, as official.
  - Entry: world-scene's `joining` hook, after player-core's `specified::enter_scene`. Into a
    scene with a context, a player holding activity trial avatars fields them again (a
    same-scene transfer runs the hook too); else level 1 is lent (official
    `initEnterSceneAvatar`). Official refuses the entry when that fails; here it is logged.
  - Recall: `LeftScene` removes every activity trial avatar and drops the scene team, so the
    player's own team comes back (official `recallInDungeonAvatars`).
- Tests: `gallery/char_amusement.rs` (the reset, the update and its info, the stop reason),
  `multistage/mod.rs` (a reloaded group's init and timer), `char_amusement.rs` (the empty first
  level, the switch event), the seam's lending, entry and recall, and the binding's booleans.

### Hide and seek kind (agent, 053 batch 14)

Built for 053's hide and seek names, read against official 3.4 `HideAndSeekMultistagePlay`,
`SceneMultistagePlayComp::createPlay` (the param map overload) and the scene half of
`HideAndSeekActivity::initHideAndSeekPlay`. Official's Lua path never builds type 3, so
`InitSceneMultistagePlay` keeps refusing it; only `start` below makes one.

```rust
// multistage/mod.rs
pub enum MultistageKind { Mechanicus, CharAmusement, HideAndSeek }   // codes 1, 7 and 3
impl MultistageKind { pub const fn from_lua_code(code: u32) -> Option<Self>; pub const fn code(self) -> u32; }

// multistage/hide_and_seek.rs
/// Official `proto::HideAndSeekStageType`; a new play sits at `Game` until its first stage.
pub enum HideAndSeekStage { Prepare = 0, Pick = 1, Game = 2, Hide = 3, Seek = 4, Settle = 5 }

/// What official `initHideAndSeekPlay` hands `createPlay`; `is_record_score` is always false.
pub struct HideAndSeekStart {
    pub map_id: u32, pub activity_id: u32, pub owner: Uid, pub hunter: Uid,
    pub players: BTreeSet<Uid>,
}

#[derive(Component)]
pub struct HideAndSeekPlay {
    pub map_id: u32, pub gallery_id: GalleryId, pub activity_id: u32,
    pub hunter: Uid,
    /// Born order: the hunter takes transport point 0, the hiders 1.. in uid order.
    pub hiders: BTreeMap<Uid, u32>,
    /// Official `enter_uid_set_`: players whose transfer into the scene finished.
    pub entered: BTreeSet<Uid>,
    pub stage: HideAndSeekStage,
    durations: [u32; 5],
    owner: Uid,
}
impl HideAndSeekPlay {
    pub fn prey_uids(&self) -> Vec<Uid>;                      // official getPreyUidvec
    pub fn camp(&self, uid: Uid) -> Option<HideAndSeekCamp>;  // official getPlayerCamp
}

pub fn start(world: &mut World, play_index: u32, start: HideAndSeekStart) -> Result<Entity, PlayError>;
/// Official `findPlay<HideAndSeekMultistagePlay>(group, play_index)`.
pub fn find(world: &World, scene: Entity, group: GroupId, play_index: u32) -> Option<Entity>;

// events.rs: official onEnd's HideAndSeekActivity::onHideAndSeekEnd, for the seam.
pub struct HideAndSeekEnded { pub owner: Uid, pub play_index: u32 }
```

- `start`: the map row (017's `HideAndSeekMapRow`) or `MultistageRefused`; its scene must be
  spawned in this world; 2 to 4 players; then 046's `register_dynamic_group` of the map's group
  for the owner at revise level 1 and `find_or_load_group`, refused without the group. Then
  the play (official `initByParamMap`): the hunter must be a player, the row needs five
  `durationList` entries, the gallery is the row's `galleryID`; `start_stage(IDLE, 0, "")`
  follows. Any refusal after the registration unregisters the group again with official's
  forced unload (`Unload::Now`).
- `MultistagePlay`'s shared parts (`init`'s key check, the timer, the notifies) are
  reused; `init` itself takes Lua codes only through `from_lua_code`.
- Stage init (official `initStage`): the own stage steps `Game -> Prepare -> Pick -> Hide ->
  Seek -> Settle`, and the duration becomes that stage's `durationList` entry; past `Settle` it
  is refused. The Lua event's `param2` and the info's stage are the own stage (official's virtual
  `getStageType`); char amusement keeps the stage type.
- Stage start (official `onStageStart`): `Prepare` moves each play player in the world to its
  born point, the map group's `points` entry at `transportPointList[born index]`, with
  world-scene's `begin_transfer` and a new `TransferReason::HideAndSeek` (`ENTER_REASON_HIDE_AND_SEEK`,
  69); a player not in the world or a point not found is skipped and logged. `Hide` starts the
  map's gallery for the play players (`start_for`), refused starts logged.
- Stage end (official `onStageEnd`), only on success: `Prepare` and `Pick` start the next stage;
  `Hide` does so while more than one player entered and the hunter is among them, else the play
  ends as failed (official's exception settle, whose notify has no 7.2 command id); `Seek` stops
  the gallery (`StopReason::None`) and starts `Settle`; `Settle` ends the play as a success. The
  end notify and Lua event of that stage still go out from the copies taken before, as official
  sends them after `onStageEnd`.
- `fill` writes the info the 7.2 client reads, `hide_and_seek_v4_info` (see "Hide and seek v4
  info and the pick page"; an older client gets the 3.4 info, see "Hide and seek skill pick, end
  team and client info"): hunter uid, hider uids, map id, `is_record_score` false and the
  battle info map.
- A play player's finished transfer into the play's scene (`TransferFinished`, official
  `onPostEnterScene`) adds them to `entered` and sends the scene the info, except during `Hide`
  and `Seek`, where official kicks a late player (not built, logged); one already entered sends
  the scene the info again.
- The end (official `onEnd`, after the stage end and before `MultistagePlayEndNotify`): the
  map's gallery stopped if running, the group unregistered with the forced unload
  (`Unload::Now`), then `HideAndSeekEnded { owner, play_index }`.
- A play whose group is removed is dropped at once without this end, as official
  `onGroupRemove` only calls `onClear`, which hide and seek does not override: no gallery stop,
  the group stays registered. Custom: the drop still sends `HideAndSeekEnded` for its
  `play_index`, so the owner's activity never stays in play; the game seam clears the activity
  only while it holds that play index and no play of it runs (the index starts over at login,
  so a new play may carry the dropped one's).
- Not built: the skills' ability groups (079#hide-and-seek-skill-gallery-indexes), settle
  notifies and rewards, exhibition writes, hider chat channels, `NpcTalkStateNotify` bans,
  disappear and quit punishments, leave and disconnect handling, the end transfer's positions
  (079#hide-and-seek-end-transfer-positions; the skill pick and the end's team return are built
  under "Hide and seek skill pick, end team and client info"),
  `HideAndSeekGallery`'s score kind (the gallery runs on the base) and match ids. The single
  avatar scene team and the hider count hunter pick are built under "Hide and seek roles and
  single avatar".
- Tests (`multistage/hide_and_seek.rs`, on the crate harness with a map row on group 9 and four
  transport points, group 9 `dynamic_load` where the unregister is checked): the start
  refusals and the forced unregister on a late refusal; born order; the first stage is
  `Prepare` with its duration and moves the owner; the stage chain on each timer with the Lua
  `param2` of each end; `Hide` refused to continue alone; the gallery started at
  `Hide` and stopped after `Seek`; `Settle`'s end despawning the play with `HideAndSeekEnded`;
  the end when too few entered releasing the group; a removed group's play dropped at once with
  `HideAndSeekEnded` while the group stays registered; a new play on the removed group's map
  left alone;
  `entered`, `prey_uids` and `camp`; a re-entry's scene-wide info; the info.

### Hide and seek roles and single avatar (agent, H26)

The human's 7.2 run of WLD-347 (2026-11-26) reported three gaps: nothing keeps players in the
play area or the hunter penned (H26-1), avatars keep their own abilities and team (H26-2), and
no visible hider and hunter assignment (H26-3). Read against official 3.4
`HideAndSeekMultistagePlay` (`initByParamMap`, `setSceneTeamSingeAvatar`, `onPostEnterScene`,
`addAndLogPlayerIndentity`, `onEnd`), `SceneTeam` (`getAllowAvatarNum`, `resizeAvatarTeam`),
`HideAndSeekActivity` (`startHideAndSeekByGm`, `getPlayerHiderCount`, `hider_count_` in its
schedule bin) and map 1001039's group 133002118 (`V3_3/HideAndSeek_Gallery_V3`).

```rust
// world-scene team/mod.rs
/// Official `SceneTeam::is_in_singe_avatar_mode_`: hide and seek fields one avatar per player.
#[derive(Resource)] pub struct SingleAvatarMode(pub bool);
/// Official member `getAllowAvatarNum`: 1 in `SingleAvatarMode`, else `allowed_avatars`.
pub fn allowed_avatars_now(world: &World, players: u32, host: Host) -> u32;

// world-play events.rs
/// Official `onPostEnterScene`'s first entry: the game seam counts the player's identity.
pub struct HideAndSeekEntered { pub uid: Uid, pub activity_id: u32, pub camp: HideAndSeekCamp }

// 062 hide_and_seek.rs
pub fn hider_count(world: &World, player: Entity) -> u32;            // official getPlayerHiderCount
pub fn count_identity(world: &mut World, player: Entity, activity: ActivityId, camp: Camp);
pub fn choose_hunter(counts: &BTreeMap<Uid, u32>) -> Option<Uid>;
```

- Single avatar (H26-2): the play's start sets `SingleAvatarMode` once its checks pass (official
  sets it in `initByParamMap`). Every field size world-scene reads (the entry's
  `place_field_avatars`, `sync_player_team`, `grow_field`, `resize_field`) and the game seam's
  `ChangeMpTeamAvatarReq` share go through `allowed_avatars_now`, so the prepare's born point
  transfer fields only the current avatar, as official `Scene::playerEnter` resizes the scene
  team (`resizeAvatarTeam` keeps the current avatar). The end (`onEnd`) clears it; custom: each
  world player's field grows back in place (`grow_field`), as official's end transfer that
  re-enters them is not built, and a dropped play clears it too.
- Skills (H26-2): official gives each player its camp's skills only through the group's
  `LF_Init_Player_Skill` (`GetHideAndSeekPlayerSkillList`, then `AttachGalleryAbilityGroup` per
  index), which waits on 079's gallery indexes; the battle info's `skill_list` already carries
  the camp defaults. The avatar pick and the ready flow are built under "Hide and seek v4 info
  and the pick page", the skill pick under "Hide and seek skill pick, end team and client info".
- Roles (H26-3): official picks the hunter as the world player with the highest hider count,
  the lowest uid on a tie (strictly greater replaces, over the uid-ordered set), where the seam
  took the lowest uid. A player's count (062, persisted in the record's detail as official's
  schedule bin) starts over when it first enters a play as the hunter and grows by one as a
  hider (`HideAndSeekEntered`, raised before the stage info goes out, as official). What the
  client is told is unchanged and matches official: `hunter_uid` and `hider_uid_list` in every
  stage info, and at the hide stage the group's `AssignPlayerUidOpNotify` banners 16 and 17.
- Barrier (H26-1): server-side, official holds players only through the group: its load bakes
  suite 3's walls and the bait gadgets, the hide stage puts the hunter's `gadget_prison` (118001)
  to state 0 with the team values `SGV_HideAndSeek_PlayerState_Play` (4 for the hunter, 3 for a
  hider), the seek frees it (state 201, authority to the hunter); gallery 7055's `limitRegion`
  (`BigWorld_HideAndSeekArea_V3_QQZ_01`) is client data from the gallery start. The 7.2 run's
  log shows all of these sent. During prepare and pick official has nothing server-side but the
  client's skill pick page, which the 7.2 client opens only for the v4 info (L18-2, built under
  "Hide and seek v4 info and the pick page"). No other server change for H26-1.
- Tests: world-scene `single_avatar_mode_allows_one_avatar_whatever_the_player_count`;
  world-play `every_player_fields_one_avatar_from_the_start_to_the_end`,
  `each_players_first_entry_reports_its_camp_once`, the refused start and the dropped play
  leaving the mode off; 062
  `the_hunter_has_the_most_plays_as_a_hider_and_the_lowest_uid_breaks_a_tie`,
  `a_hider_entry_counts_up_and_a_hunter_entry_starts_the_count_over`,
  `the_count_reads_0_without_an_opening_activity`; the seam
  `a_start_takes_the_player_with_the_most_plays_as_a_hider_as_hunter`. In-game: one check per
  gap under WLD-347.

### Hide and seek v4 info and the pick page (agent, H26 rerun)

The 7.2 client's hide and seek page and helpers read only the v4 play (009, 11-26 entries):
`MultistagePlayInfo.hide_and_seek_v4_info` (7.2 field 1726) under play type 16 (its
`MULTISTAGE_PLAY_TYPE_HIDE_AND_SEEK_V4`), with the stage in `MultistagePlayInfo.stage_type` as its
`MULTISTAGE_STAGE_HIDE_AND_SEEK_V4_*` codes: 36 prepare, 37 pick, 38 seek, 39 settle. The 3.4
`hide_and_seek_info` under play type 3 is read by none of them, so the pick page never opened,
the roles were never shown and nothing waited at the pick (H26-1/2/3, L18-2). Orchestrator
decision (an assumption banked for the human): base gains the v4 info as a 7.2-only message, as
it gained 7.2-only commands from 1848, and the play sends it, play type 16 and the v4 stage
types to the 7.2 client. The pick page's requests follow official 3.4
`onSelectHideAndSeekAvatar` and `onSetHideAndSeekReady`.

```rust
// open-shen-proto base: 7.2 only, mapped onto CNPAHIHGBIC and NLHDIADDHID in names.toml.
message HideAndSeekV4StageInfo { battle_info_map 1, hider_uid_list 2, is_record_score 3,
    hunter_uid 4, map_id 5 }                      // 7.2: 3, 5, 13, 8, 12
message HideAndSeekV4PlayerBattleInfo { skill_list 1, avatar_id 2, is_ready 3, costume_id 4 }
                                                   // 7.2: 15, 8, 2, 1
MultistagePlayInfo.detail: HideAndSeekV4StageInfo hide_and_seek_v4_info = 18;   // 7.2: 1726
// v72/client_codes.toml: multistage_play_type 16, multistage_stage_type 36 to 39.

// world-play multistage/hide_and_seek.rs
impl HideAndSeekStage { const fn v4_stage_type(self) -> u32; }   // Game and Prepare 36, Pick 37,
                                                                  // Hide and Seek 38, Settle 39
pub struct HideAndSeekPlay { .., pub ready: BTreeSet<Uid> }       // official ready_uid_set_
pub fn play_of(world: &mut World, uid: Uid) -> Option<Entity>;
pub fn picking(world: &World, play: Entity) -> bool;
pub fn set_avatar(world: &mut World, play: Entity, uid: Uid, avatar_id: u32, costume_id: u32);
pub fn set_ready(world: &mut World, play: Entity, uid: Uid) -> Result<(), PlayError>;
// multistage/mod.rs: official rewriteStageTime.
fn rewrite_stage_time(world: &mut World, play: Entity, secs: u32);

// game seam/hide_and_seek.rs: notify handlers, as neither reply has a 7.2 command id.
fn select_avatar(world: &mut World, ctx: &HandlerCtx, req: HideAndSeekSelectAvatarReq);
fn set_ready(world: &mut World, ctx: &HandlerCtx, req: HideAndSeekSetReadyReq);
```

- The info: `fill` sets `play_type` 16, `stage_type` the own stage's v4 code and the v4 detail
  (hunter, hiders, map, `is_record_score` false, the battle info map of official
  `fillInBattleInfo` with `is_ready` from `ready`). `MultistageKind::code` stays 3 and the Lua
  events keep the own stage, so the group script sees official's values.
- Agent pick (assumption): the v4 play has no hide stage, so the own hide shows as 38, the seek;
  the 7.2 client closes the pick page at the hide, as at the v4 seek. `Game` shows as 36, though
  no info goes out before the prepare.
- `play_of` (removed under "Hide and seek skill pick, end team and client info"): the requests
  now route as official, a guest's through the world owner's activity.
- Avatar pick (official `onSelectHideAndSeekAvatar`): refused outside the pick stage, for an
  avatar id the player holds no formal avatar of, or when player-core's `set_mp_team` refuses the
  one-avatar team (official's `checkAvatarTeamCanJoinSceneTeam` and `checkChangeCurAvatar`); else
  that team is set (official `setSceneTeamAndAddToScene`, the field follows) and the scene gets
  `HideAndSeekPlayerSetAvatarNotify` (uid, avatar id, the avatar's costume). A refusal is logged:
  `HideAndSeekSelectAvatarRsp` has no 7.2 command id, and the 7.2 sender waits for no reply.
  The co-op team the first pick replaced comes back at the end (see "Hide and seek skill pick,
  end team and client info").
- Ready (official `onSetHideAndSeekReady`): refused for a uid outside the play; a new ready
  sends the scene `HideAndSeekPlayerReadyNotify` with every ready uid; once all play players are
  ready, the stage runs the seconds elapsed plus 5 when that is shorter than its duration: the
  timer is rewritten to 5 s, `duration` becomes that sum, and the stage info goes out again. A
  repeated ready sends nothing. No stage check, as official. `HideAndSeekSetReadyRsp` has no 7.2
  command id either.
- The two replies stay unmapped (11-28-2026): the select avatar reply is one of
  3599, 4006, 23009 and 26801, the ready reply one of 3978, 7735, 20053 and 27487, and all eight
  only toast a nonzero retcode in the 7.2 multistage dispatcher (0x153A07420). The 7.0 and 7.1
  clients' named copies only toast as well (7.0 0x1521CAF70 and 0x1521C5970), and those clients'
  handler order and patch slots do not carry to 7.2, whose dispatcher handles a different set.
  No client behaviour tells the candidates apart, so the pairing is server data
  (079#hide-and-seek-reply-command-ids).
- Skill pick: the 7.2 page draws its skills from the player's v4 activity (activity type 4603,
  009) and the v4 skill table, whose ids overlap the 3.4 table's with other skills; built under
  "Hide and seek skill pick, end team and client info" on the v4 table (orchestrator assumption
  q207). The skills' ability groups still wait on 079's gallery indexes.
- Not built: the barrier itself. Gallery 7055's `limitRegion` and the group's walls and cage are
  sent as before; whether the 7.2 client holds the area once it runs the v4 page is an in-game
  check.
- Tests (`multistage/hide_and_seek.rs`): `each_own_stage_shows_as_a_7_2_v4_stage_type`,
  `the_v4_codes_match_the_7_2_client_codes`, `a_ready_player_is_told_to_the_scene_once_and_shown_ready`,
  `a_ready_from_outside_the_play_is_refused`, `the_last_ready_cuts_the_stage_to_five_seconds_from_now`,
  `a_ready_cut_never_lengthens_the_stage`, `an_avatar_is_picked_only_in_the_pick_stage`,
  `a_set_avatar_tells_the_scene_the_uid_avatar_and_costume` (`play_of`'s test went with it);
  the start and battle info tests read the v4 info. The seam handlers are wiring, checked in game (WLD-347).

### Hide and seek skill pick, end team and client info (agent, H26 follow-ups)

Read against official 3.4 `HideAndSeekActivity` (`onHideAndSeekSelectSkillReq`,
`getSelectedOrDefault{Hunter,Hider}Skill`, `findCurrentHideAndSeekPlay`, `initHideAndSeekPlay`),
the activity handler's `HideAndSeekSelectAvatarReq` and `HideAndSeekSetReadyReq` routing,
`HideAndSeekMultistagePlay` (`fill{Hunter,Hider}BattleInfo`, `onSelectHideAndSeekAvatar`,
`kickOrTransferPlayerOnEnd`) and `PlayerAvatarComp::setSceneTeamAndAddToScene`. Orchestrator
assumptions banked for the human: q207 (the pick page's skill ids are the 7.2 v4 table's,
`HideAndSeekV4SkillExcelConfigData`) and q208 (the 3.4 info to older clients, the v4 info to 7.2).

```rust
// resources excel/hide_and_seek.rs: the v4 rows read into the same row type (enum aliases).
pub struct HideAndSeekTables { .., pub v4_skills: Table<HideAndSeekSkillRow> }
impl HideAndSeekTables {
    /// The v4 table's first default of that camp and slot, in id order.
    pub fn v4_default_skill(&self, camp: HideAndSeekCamp, slot: HideAndSeekSlot) -> Option<u32>;
}

// world-play multistage/hide_and_seek.rs
/// Official `hunter_slot_skill_map_` and `hider_slot_skill_map_`, in `PERSONAL` slot order.
pub struct PickedSkills { pub hunter: [Option<u32>; 3], pub prey: [Option<u32>; 3] }
pub struct HideAndSeekPlay { .., pub skills: BTreeMap<Uid, PickedSkills> }
/// Official `onHideAndSeekSelectSkillReq`: answers the hunter's three, then the hider's three.
pub fn select_skills(world: &mut World, play: Entity, uid: Uid, skill_ids: &[u32])
    -> Result<Vec<u32>, PlayError>;
/// Which info a client reads; a named version other than 7.2 gets the 3.4 one.
pub(super) enum InfoShape { V4, Classic }

// player-core team: official's scene team leaves the co-op team, so the end puts it back.
pub fn restore_mp_team(world: &mut World, player: Entity, team: Option<MpTeam>);

// game seam/hide_and_seek.rs
/// The co-op team before a player's first avatar pick of a play.
#[derive(Component)] struct TeamBeforePick(Option<MpTeam>);
/// Official handler routing: a guest's request goes through the world owner's activity.
fn activity_holder(world: &World, player: Entity) -> Option<Entity>;
fn select_skill(world: &mut World, ctx: &HandlerCtx, req: HideAndSeekSelectSkillReq)
    -> HideAndSeekSelectSkillRsp;
```

- Skill pick (official `onHideAndSeekSelectSkillReq`, ids per q207): each id must be a v4 skill
  row, else the request is refused with `FAIL` (official's -1); a hunter or prey skill fills its
  camp's slot, a second skill for one slot of a camp is refused, a skill of another camp is
  skipped (official's `if`/`else if`). Accepted slots overwrite the player's held ones, the rest
  stay. The reply (`HideAndSeekSelectSkillRsp`, 7.2 2876) lists the hunter's common, skill 1 and
  skill 2, then the hider's, each the held one or the slot's v4 default (0 without one). Custom:
  official holds the picks in the player's activity (its schedule bin, kept across plays); the
  v4 ids belong to no 3.4 activity row, so here they live in the play and end with it, and the
  scene gets the stage info again so every page sees the new battle info (official sends the
  player its activity info instead, whose 7.2 detail has no skill field). Refused for a uid
  outside the play. No stage check, as official: the brief's "pick stage only" has no 3.4
  source. The official per-activity `skill_set` check is not built: the one v4 basic row lists
  every v4 skill.
- Battle info: the v4 info's `skill_list` is the player's camp's held or default v4 skills; the
  3.4 info keeps the 3.4 table's camp defaults (no 3.4 pick exists), with `is_ready` as official.
- Request routing (official activity handler): a player without an opening hide and seek
  activity is refused; the world owner's request goes to its own activity's running play, a
  guest's to the world owner's when the owner is in the guest's scene. Official
  `initHideAndSeekPlay` marks only the owner's activity in play, so guests' activities stay out
  of play. This replaces `play_of`, which is removed.
- End team (official `kickOrTransferPlayerOnEnd`): official's avatar pick sets only the scene
  team, and the end's re-entry rebuilds it from the player's own team. Here the pick goes
  through the co-op team, so the first pick of a play keeps the team it replaced
  (`TeamBeforePick`), and `HideAndSeekEnded` puts every kept team back (`restore_mp_team`,
  unchecked, nothing once the player left co-op); the field follows `ActiveTeam`. The transfer
  itself is not built: its positions are the activity's server-only `transferList`
  (079#hide-and-seek-end-transfer-positions); `is_record_score` is always false, so official
  kicks no one.
- Client info (q208): `fill` takes the reader's `InfoShape`. `V4` is as above. `Classic` is
  official 3.4 `toClient`: play type 3, the multistage stage type, `hide_and_seek_info` with the
  own stage in `stage_type` and the 3.4 battle info. A session whose `ProtocolVersion` names a
  version other than `v72` reads `Classic`; `v72`, an empty name and no component read `V4`
  (the gate's default manifest is 7.2). Whether the 6.5 to 7.0 clients' pages read the v4 info
  (their dumps carry it) is not recovered, so they get the 3.4 info per q208. A hide and seek
  stage info goes to each scene player on its own shape; the other kinds keep one scene notify.
- Tests: resources `the_v4_skill_rows_read_their_7_2_shapes`,
  `a_v4_default_skill_is_the_tables_first_default_by_camp_and_slot`; world-play
  `a_skill_pick_fills_each_camps_slots_and_answers_held_or_default`,
  `a_skill_pick_keeps_slots_it_does_not_name`,
  `an_unknown_skill_or_a_second_skill_for_a_slot_is_refused`,
  `a_skill_pick_from_outside_the_play_is_refused`,
  `a_skill_pick_shows_in_the_v4_battle_info_and_tells_the_scene`,
  `an_older_client_reads_the_3_4_info_and_a_7_2_client_the_v4_info`; player-core
  `a_restored_co_op_team_replaces_whatever_was_set_since`,
  `restoring_outside_co_op_changes_nothing`; game
  `a_guest_s_request_goes_through_the_world_owner_s_activity`. The handlers, the team kept at the
  first pick and its return at the end are wiring, checked in game (WLD-347).

### Hide and seek gallery and the seek's end (agent, L19)

Read against official 3.4 `HideAndSeekGallery` (`updatePlayerScore`, `toClient`,
`notifyPlayerCaptured`), `HideAndSeekMultistagePlay` (`initStage`'s `stage_duration_vec`,
`recordSettleTime`) and `ScriptLib::AddExhibitionReplaceableData`. The in-game run L19 found the
group's `UpdatePlayerGalleryScore` refused on gallery 7055 (`GALLERY_TYPE_HIDE_AND_SEEK` had no
kind module, so every update was -1) and the seek's 240 s outliving the group's 210 s challenge.

```rust
// world-play gallery/kinds.rs: the score table also carries strings and whole-number lists.
pub struct ScoreUpdate { .., pub texts: BTreeMap<String, String>, pub lists: BTreeMap<String, Vec<i64>> }
impl ScoreUpdate {
    pub fn text(&self, key: &str) -> Option<&str>;
    pub fn list(&self, key: &str) -> Option<&[i64]>;
}

// world-play gallery/hide_and_seek.rs
/// Official `hunter_visible_uid_vec_`, `caught_uid_set_`, `ghost_uid_set_` and `result_opt_`.
#[derive(Component)]
pub struct HideAndSeekRound { pub visible: Vec<Uid>, pub caught: BTreeSet<Uid>, pub ghosts: BTreeSet<Uid>, pub hunter_won: Option<bool> }
pub(crate) const DEF: GalleryKindDef; // init, fill_info, update_score

// world-play multistage/hide_and_seek.rs
/// The scene's hide and seek play running `gallery_id`, official's `multistage_group_id_` lookup.
pub(crate) fn of_gallery(world: &World, scene: Entity, gallery_id: GalleryId) -> Option<Entity>;
```

- `update_type` picks the update, any other or none is -1 (official's `getTableValue` failures
  and its unknown type): `updateVisibleUidList` (`uid_list`, every uid a gallery player, replaces
  the visible list), `updateCaughtUid` (`caught_uid` a gallery player, not caught before),
  `updateGhostUid` (`ghost_uid` a gallery player, not a ghost before) and `updateGalleryResult`
  (`is_hunter_win` a boolean, kept, then the gallery's play ends its stage as a success). The two
  list updates queue the gallery info, whose `hide_and_seek_info` carries the visible and caught
  lists (7.2 at 1 and 2, 009's batch 11).
- The result ends the seek: official's `endStage(1)` from the result is what ends the seek when
  the group's challenge does (`defs.duration`, 210 s on group 133002118); the map's 240 s seek
  (`stage_duration_vec[3]`, official `initStage`) is only its ceiling. So the stage length stays
  the map's, and the play ends 20 s after the group's result (L19-5).
- Not built: official `notifyPlayerCaptured`'s `HideAndSeekPlayerCapturedNotify` (no command id in
  3.4's proto nor a 7.2 message), and `recordCaughtUid` and `recordSettleTime`, which feed only
  official's settle log (no settle notify is built here).
- Exhibitions: the V3 script's 17 keys get their series 10102 ids, the series opening with
  activity 5111 (062 "Exhibitions", `079#exhibition-keys-series-and-displays`). An empty prey
  slot writes for uid 0, which official answers -1 with an error log; so does this binding, so
  nothing changes there.
- Role banner (L19-3), client recovery: the 7.2 handler of `NormalUidOpNotify` (cmd id 8577)
  does nothing for `param_index` 0, else reads it from field 14 (as sent) and looks it up in
  `UidOpNotifyExcelConfigData` (row 16 is the hunter's "Maintain vigilance..." line, 17 the
  rebel's "Look for a good place to hide...", both in the 7.2 text map). The format arguments
  are the nicknames of `param_uid_list` first, then `param_list`. The line goes to the in-level
  tips page the main in-level page holds, as notice type Banner (1); the 2 earlier read as a channel
  is the layer that page is pushed on. `duration` drives the close timer (3 s when 0). A notice
  that arrives while another banner shows or closes only overwrites the pending text, is never
  drawn and is cleared by that close. Nothing on this path writes "Adventure Rank", so the line
  the run drew comes from another writer of the same slot or from the page's own state. The
  sent values are what 7.2 reads, so no server change. The `GalleryStartNotify` at the hide
  carries `end_time` equal to `start_time`: official 3.4 sets `end_time_` to now plus the row's
  duration, and gallery 7055 has none in 3.4 or 7.2, so that is official and not the cause.
- Next for L19-3, a live probe at the hide with both clients, armed before the owner's
  `hideandseek start 1001039` (7.2 obfuscated names, addresses from the 7.2 client):
  - Rule out an IFix patch: the redirect bytes at 0x145825CFB, 0x145825A60, 0x1457DEEB3,
    0x1457DEE89 and 0x145825CDC must read 0; a 1 means a cached patch replaces the method.
  - Trace the handler `BFIFKIIDFKN.HBOMLCALNIE` (0x148A54930): it fires at the hide with the
    notify's `+0x2C` 16 or 17 and `+0x28` 5.
  - Trace `BFIFKIIDFKN.BBLPAGNHALG(string, PGOHJGOHLIF)` (0x148745FF0) from 10 s before to 10 s
    after the hide. A call carrying "Adventure Rank" names the culprit through its caller (the
    other Banner writers are 0x148751540, 0x148A381D0, 0x148A517B0, 0x14863E9D0 and
    0x14B5671F0). If our own text is wrong, read row 16's text hash through
    `OHABDGBGAPO.DIELFCLGHPF(16)` and its `+0x14`.
  - Read the tips page `AFHGCLFGNOM` (the main page's `+0x248`) at the hide: `+0x300` pending,
    `+0x308` text, `+0x310` state (0 idle, 1 shown, 2 closing), `+0x318` type, `+0x1F8` load
    state. A state already 1 or 2 before the hide means the slot was busy; a 0 to 1 move means
    reading the text component at `+0x280` and its hierarchy path.
  - Find the visible "Adventure Rank" text object directly, take its hierarchy path and owning
    page, and hook its text setter for the writer's stack. ACC-3 found a top-centre "Adventure
    Rank N" line to be the 7.2 client's own load tip, so check whether it is that page. Screenshot
    both clients at the hide and record the result under WLD-347's H26-3 check.
- Tests: world-play `the_result_ends_the_seek_and_the_play_settles`,
  `visible_and_caught_uids_fill_the_gallery_info`,
  `an_update_naming_no_gallery_player_or_a_repeat_is_refused`,
  `an_unknown_or_missing_update_type_is_refused`; script-world-play
  `a_score_table_keeps_strings_and_whole_number_lists`; feature-activity
  `the_hide_and_seek_keys_name_series_10102_of_activity_5111`. The banner and the seek's end are
  in-game checks (WLD-347).

### Mechanicus kind (agent, 053 batch 19)

Built for 053's tower defense names, read against official 3.4 `MechanicusMultistagePlay`
(`initByParamTable`, `initPlayerInfo`, `getBuildingPoints`, `checkAddBuildingPoints`,
`addBuildingPoints`, `checkSubBuildingPoints`, `subBuildingPoints`, `setMonsterPoolVec`,
`getMonsterPoolVec`, `initStage`, `setChallengeState`), `ChessMultistagePlay::initByParamTable`
and `TowerDefensePlay`. The kind stays a variant matched in `mod.rs`, as batch 12 set.

```rust
// multistage/mod.rs
pub enum MultistageKind { Mechanicus, CharAmusement }   // types 1 and 7
pub fn init(world: &mut World, scene: Entity, group: GroupId, play_index: u32, kind_code: u32,
    players: BTreeSet<Uid>, params: &BTreeMap<String, u32>) -> Result<Entity, PlayError>;

// multistage/mechanicus.rs
/// Official `data::MultistageStageType` codes the kind runs itself.
pub const BUILD: u32 = 0;
pub const KILL: u32 = 1;
pub const FLIP_CARD: u32 = 2;

#[derive(Component, Clone, Debug, Default)]
pub struct MechanicusPlay {
    pub rounds: u32,
    pub init_building_points: u32,
    /// Official `PlayerInfo::building_points_`; a uid missing is "not in battle".
    pub building_points: BTreeMap<Uid, u32>,
    pub monster_pool: Vec<u32>,
}
pub fn building_points(world: &World, play: Entity, uid: Uid) -> u32;
pub fn add_building_points(world: &mut World, play: Entity, uid: Uid, delta: i32)
    -> Result<(), PlayError>;
pub fn set_monster_pool(world: &mut World, play: Entity, pool: Vec<u32>) -> bool;
pub fn monster_pool(world: &World, play: Entity) -> Option<Vec<u32>>;
```

- `init` takes the init's `param_table` as its string keys with whole number values; only the
  mechanicus kind reads it. Type 1 runs official `initByParamTable` before the play is keyed,
  and a refusal keys nothing (official `createPlay` answers null): the scene must be a dungeon
  (050's `DungeonScene`), the table must hold `rounds` and `init_building_points`, and every uid
  must be a player in the scene. Each uid then starts at `init_building_points`.
- `add_building_points` is official `addBuildingPoints` for a delta of 0 or more and
  `subBuildingPoints` of its magnitude below 0. Refused for a uid not in the play, an add past
  `u32::MAX`, or a subtraction past the uid's points (official's inner 9254 reaches the script as
  -1). Official then sends `InBattleMechanicusBuildingPointsNotify`, which has no 7.2 command id,
  so nothing is sent.
- `building_points` is 0 for a uid outside the play. The pool is replaced and read whole.
- Stage init: `BUILD`, `KILL` and `FLIP_CARD` are refused. Official `startBuildStage`,
  `startKillStage` and `startFlipCardStage` deal stage cards from the mechanicus card excels and
  wait on card picks (`InBattleMechanicusPickCardReq` and `ConfirmCardReq`, no 7.2 command id)
  and gear builds (`FoundationReq` on 048's unbuilt `FoundationComp`). Other types run on the
  base. No `mechanicus_info` detail (v72 field 408): its stage, round and building lists come
  from those stages and the play value setters.
- `end` of a mechanicus play feeds 050's `PassInput::MultistageEnded { group, play_index,
  success }` to its scene's dungeon through `apply_input`, after the stage end and before
  `MultistagePlayEndNotify`, as official `endPlay` runs `MechanicusMultistagePlay::onEnd` (its
  `DungeonScene::onMultistagePlayEnd`). A direct call, not the sketch's `MultistageEnded` event.
  Char amusement feeds nothing.
- Official `setChallengeState` looks among the cards the players picked; nothing picks, so the
  binding's lookup always misses and nothing is stored here.
- Not built: official `regValueSetters` (rounds, monsters, bonus points, stage seconds, so
  `SetSceneMultiStagePlayValue` stays refused), a late player's `onPlayerEnter` (points for a
  uid outside the init set), the dungeon settle callback, foundations,
  and the card, gear, aura and kill point effects.
- Chess (type 5) is built under "Chess kind" below. The pack's `Common/TowerDefense_Challenge`
  inits type 1 and `Common/V2_0/TowerDefense_Challenge_V2.0` type 5
  (079#tower-defense-controller-scripts).
- Stages, value setters and foundations: "Mechanicus stages and values" below replaces the stage
  init, `setChallengeState` and "Not built" points above where they differ.
- Tests (`mechanicus.rs`): `init_needs_a_dungeon_both_params_and_every_uid_in_the_scene`,
  `building_points_add_and_subtract_with_refusals`,
  `the_monster_pool_is_replaced_and_read_whole`, `mechanicus_own_stage_types_are_refused`,
  `ending_the_play_passes_the_dungeons_end_multistage_condition`,
  `a_failed_end_fails_the_dungeon_unless_the_condition_forces_success`. 050's `pass.rs` gains
  `an_end_multistage_play_condition_needs_its_group_and_play_index` and
  `a_pass_row_reads_the_end_multistage_play_params`.

### Chess kind (agent, WLD-388, build-first sprint)

Official 3.4 `ChessMultistagePlay` (`initByParamTable`, `initChessPlayer`, `initStage`,
`regValueSetters` and its setters, `onStageEnd`, `onEnd`, `toClient`, `onDungeonSettle`,
`setChessMystery`, `getMonsterPoolIdVecByRound`) and the points half of its `TowerDefensePlay`
(`initPlayerInfo`, `getBuildingPoints`, `checkAddBuildingPoints`, `addBuildingPoints`,
`checkSubBuildingPoints`, `subBuildingPoints`, `getActivePlayerNum`, `setCurrentRound`). Built on
the assumed controller (079#tower-defense-controller-scripts): nothing inits type 5 until the
module is recovered, so every part below is reachable only from a script that does.

```rust
// multistage/chess.rs
pub const BUILD: u32 = 7; pub const KILL: u32 = 8;   // official MultistageStageType
#[derive(Resource)] pub struct ChessReads { pub level: fn(&World, Uid) -> Option<u32> } // seam
pub struct ChessMystery { pub entrance_points: BTreeMap<u32, u32>, pub exit_point_ids: Vec<u32>,
    pub pools: BTreeMap<u32, Vec<(u32, u32)>> }      // by round: (pool id, entrance point)
pub struct ChessPlayer { pub level: u32, pub building_points: u32, pub cost_points: u32,
    pub obtained_points: u32 }
#[derive(Component)] pub struct ChessPlay { map_id, is_teach, total_round, round, left_monsters,
    escaped_monsters, max_escapable_monsters, stage_bonus_building_points, round_escaped,
    kill_stage_seconds, players: BTreeMap<Uid, ChessPlayer>, mystery }
pub fn building_points(world: &World, play: Entity, uid: Uid) -> u32;
pub fn add_building_points(world: &mut World, play: Entity, uid: Uid, delta: i32)
    -> Result<(), Retcode>;
pub fn set_mystery(world: &mut World, play: Entity, mystery: ChessMystery) -> bool;
pub fn monster_pools(world: &World, play: Entity, round: u32) -> Vec<u32>;
// events.rs
pub struct ChessDungeonSettled { pub uid: Uid, pub dungeon_id: DungeonId, pub success: bool }
```

- Init, refused (nothing keyed) without a `DungeonScene`, without the dungeon's
  `ActivityChessMapExcelConfigData` row (017 `map_of_dungeon`), or with `rounds` missing or 0.
  Each uid of the dungeon's `team` (official `getTeamUidSet`) whose `ChessReads::level` answers
  (the seam reads 062's opening `CHESS` level) and has a level row joins at that row's
  `initialBuild`. The highest joined level (official `valid_chess_level_`) must have a row, else
  refused; its `homeHP` is `max_escapable_monsters`, written to the play group's variable of that
  name (an undeclared variable logs and is skipped, as `setVariableValue` fails). A team uid
  without an opening chess or a level row is left out (official keeps an empty `ChessPlayer`
  that only its card refresh reads). With no team uid joined the init is refused before the
  pools are read. A uid of the play's own list outside the team or offline refuses the init
  (official's "find chess player failed", -1, as official keeps a `ChessPlayer` for every online
  team uid), after the pools and before the level row check.
- 017's `ChessLevelRow` gains `initial_build` (`initialBuild`) and `home_hp` (`homeHP`), and
  `ChessMapRow` gains `entry_point_id` (`entryPointId`), all named in 7.2.
- Points: a uid not standing in the scene changes nothing and answers 0, as official. A uid in
  the scene but not in the play is `FAIL`. A subtraction past the points answers
  `GADGET_FOUNDATION_BILDING_POINT_NOT_ENOUGHT` (9254), which official's `AddChessBuildingPoints`
  hands the script as is; it adds to `cost_points`. A gain with more than one play player in the
  scene is scaled by `chess_mp_building_point_factor_` and truncated. Official 3.4's
  `CONST_VALUE_CHESS_PARAMS` (281) row holds only that factor, which `checkConfig` bounds to
  (0, 1], so its slot 0 (0.6 in 7.2) is read as it, 1 when missing or out of bounds. A gain past `u32::MAX` is `FAIL`. Gains add to `obtained_points`. The
  `ChessPlayerInfoNotify` official sends after each change has no 7.2 command id.
- Stage init accepts every type (official logs types other than 7 and 8 but answers 0). A
  `KILL` stage's end records its seconds under the current round.
- `multistage::set_value` now takes the value; `set_values` looks every key up first and sets
  none when one has no setter (-1), as official `setPlayValues`. Chess registers official's six setters: `round` (only a higher value, as
  `TowerDefensePlay::setCurrentRound`, which runs the card effects' round, "Chess cards"), `rounds`,
  `left_monsters`, `escaped_monsters` (a rise also adds to the current round's escapes),
  `max_escapable_monsters` (official only logs it) and `stage_bonus_building_points`. Every other
  kind keeps refusing every key. The left and escaped monster notifies have no 7.2 command id.
- The info's `chess_info`: what reaches 7.2 is the round, each player's uid and the mystery's
  entrance and exit points. The total round, the monster counts and the points are filled too,
  but the 7.2 schema has no field for them, nor for the entrance details; the card half
  (below) fills the candidate cards, selected cards and banned tags.
- `end` feeds the dungeon's `END_MULTISTAGE_PLAY` as mechanicus does, after keeping the play on
  its scene so the settle that follows still reads it.
- `DungeonSettled` (not a cancel) on a scene with a running or ended chess play: each settled uid
  in the play with an opening chess (`ChessReads::level`; official does nothing for one without)
  gets `MultistagePlaySettleNotify` with `chess_settle_info` (`is_success`,
  `scene_time_ms`) and a `ChessDungeonSettled`, which the seam hands to 062's
  `chess::on_dungeon_settle`. Not built from official's settle: the exhibition writes
  (`CHESS_SETTLE_ROUND`, escapes, card counts, obtained points, last kill stage time), the score
  list and the exp it grants (item 129, capped by `getRemainExp`), which sums the series' settle
  scores and waits on the exhibition score rows (079#exhibition-keys-series-and-displays), and
  the stat log.
- 053's `AddChessBuildingPoints`, `GetChessBuildingPoints`, `GetChessMonsterPoolIdVecByRound`
  and `SetChessMystery` bind these on official's `findPlay<ChessMultistagePlay>`; the mystery
  table needs `entrance_point_map`, `exit_point_id_list` and `entrance_detail_list` (each detail's
  `round` and `pool_info_list` of `pool_id` and `entrance_point_id`), else -1.
- The card half is under "Chess cards" below. Not built: foundations and towers (048's unbuilt
  `FoundationComp`).
- Tests (`chess.rs`): `init_needs_a_dungeon_with_a_map_rounds_and_a_levelled_team_player`,
  `the_highest_team_level_sets_the_escape_limit_and_each_player_starts_at_their_own`,
  `building_points_add_subtract_and_answer_refusal_codes`,
  `a_coop_play_scales_gains_by_the_chess_factor_and_not_costs`,
  `a_scene_player_outside_the_play_is_refused`,
  `init_refuses_a_play_uid_of_the_team_who_is_offline`,
  `value_setters_keep_rounds_and_escapes_and_refuse_other_keys`,
  `the_mystery_names_each_rounds_pools_in_order`, `a_kill_stage_keeps_its_seconds_by_round`,
  `the_stage_info_carries_the_rounds_points_and_mystery`,
  `a_settle_after_the_end_tells_each_chess_player_and_a_cancel_tells_nobody`,
  `a_restart_in_place_settles_without_the_last_runs_chess`; 053's
  `chess_points_start_at_the_level_row_and_answer_refusal_codes`,
  `the_chess_mystery_gives_each_rounds_pools_and_needs_every_key`. In-game: WLD-388.

### Chess cards (agent, WLD-388 card half, build-first sprint)

Official 3.4 `ChessMultistagePlay` (`pickCard`, `manualRefreshCards`, `refreshPlayerCandidateCards`,
`refreshSpecifiedPlayerCandidateCards`, `tryFetchCardFromCardPool`, `tryUpdateStandbyPool`,
`getRefreshCost`, `fillChessPlayerInfo`, `onPlayerEnter`, `onMonsterDie`, the card half of
`initByParamTable`, `initChessPlayer`, `onLeaveScene` and `toClient`), `TowerDefensePlay`'s card
half (`takeCardEffect`, `onSelectCard`, `removeCard`, `onNewRound`, `getCardCost`,
`procRefreshCost`, `modifyCandidateCardsNumByEffect`, `modifyQualityWeightMapByEffect`,
`isTriggerFreeCardOnRefresh`, `isAllCardsCursed`, `modifyKillPointsByCards`,
`fillActiveCardInfoList`, `countUniqueActiveCardsById`, `addAllBuildingPoints`,
`notifyLuaCardEvent`), `CardInfo` and `tower_defense_effect.cpp`'s effects, with
`ActivityChessExcelConfigMgr::rewriteChessCardConfig` and `rewriteChessLevelConfig`'s pools and
`ConstValueExcelConfigMgr::rewriteChessCardParam` (const 425).

```rust
// resources excel/chess.rs: ChessTables gains `cards` (ActivityChessCardExcelConfigData)
pub enum ChessCardType { Curse, Mechanism, Challenge, Strengthen }   // client enum numbers
pub enum ChessCardQuality { Normal, Good, Perfect }
pub struct ChessCardRow { id, card_type, card_quality_type, cost_points, curse_weight,
    need_chess_level, card_count, is_can_attach_curse, is_remove_on_pick, is_show_on_pick, tag,
    effect: ChessCardEffectRow, extra_effect_list: Vec<ChessCardEffectRow> }
impl ChessTables {
    pub fn card_pools(&self, level: u32) -> BTreeMap<ChessCardQuality, Vec<u32>>;
    pub fn curse_weights(&self, level: u32) -> BTreeMap<u32, u32>;
    pub fn quality_weights(&self, level: u32) -> Option<BTreeMap<ChessCardQuality, u32>>;
}
// ChessLevelRow gains card_count, card_cost, fortune_list, free_card_count

// world-play multistage/chess_card.rs: offers, picks and refreshes on a taken-out ChessPlay
pub struct CardConfig { pub curse_discount: f32, pub curse_chance: f32,
    pub teach_offers: Vec<Vec<(u32, u32)>> }                        // const 425
pub struct CandidateCard { pub card_id, pub is_attach_curse, pub is_picked,
    pub curse_card_id, pub is_free }
pub struct SelectedCard { pub card_id, pub round, pub pick_index, pub uid }
pub fn pick_card(world, play, uid, card_id, card_index) -> Result<(), Retcode>;
pub fn manual_refresh_cards(world, play, uid) -> Result<(), Retcode>;
// world-play multistage/chess_effect.rs: TowerDefensePlay's card_info_map_ and effects
pub struct PickedCard { card_id, uid, quality, card_type, is_show_on_pick, pick_round, stack,
    effects: BTreeMap<u32, CardEffect> }
```

- Pools (official `rewrite*`): a level's pool holds `cardCount` copies of every non-curse card
  whose `needChessLevel` is at most it, by quality; curse cards weigh `curseWeight`; the level's
  `fortuneList` weighs normal, good and perfect (three entries, else none). Init (the play's
  highest team level) copies the pools less the Lua `ban_card_tag_list` tags (client tag numbers,
  every entry of the list, gaps included, as official `getTableValueAsSet`)
  into the active pools and is refused when the level has no pool, no curse or no fortunes, as
  official. Each joined player gets its level's `freeCardCount` free refreshes, and each uid of
  the play's list its first offer once the play is keyed.
- Offer (official `refreshPlayerCandidateCards`): the offer count rises, the old offer goes back
  to the standby pools (a picked `isRemoveOnPick` card stays out). On a teach map the offers of
  const 425's third value (`card:curse` pairs, `,` between cards, `;` between offers) come first,
  each card taken out of its active pool. Otherwise the level's `cardCount` (card effects add,
  at least 1) cards are drawn: a quality by the effect-modified fortunes, then a random card of
  it (a good or perfect quality with no card left anywhere draws normal; an empty active pool
  takes the standby one). A card attaches a curse when an effect curses all cards, else when it
  `isCanAttachCurse`, the play has curses and the const's second value (0.2) hits. A manual
  refresh with a free-refresh effect frees one costed card of the offer.
- Pick (official `pickCard`, `FAIL` for no chess player, an index past the offer or another
  card): a free card costs nothing, else its cost (effects modify it), halved by the const's
  first value (0.5) when a curse is attached, must be held (9254). The card joins the selected
  list with the next pick index, takes effect, then a curse (the candidate's own, else drawn by
  weight) follows with its own index. `ChessPickCardNotify` goes to the picker, a new offer is
  drawn, then `ChessPlayerInfoNotify` and the scene's `ChessSelectedCardsNotify`. Each card taken
  raises `EVENT_MECHANICUS_PICKED_CARD` (param1 the pick index, param2 the card, the uid) on the
  play's group.
- Manual refresh (official `manualRefreshCards`): a free refresh while any remain, else the
  level's `cardCost` (effects modify it) must be held (9254); then a new offer and the player
  info. `ChessManualRefreshCardsReq` has no command id in the base schema either, so only the
  function is built; `ChessPickCardReq` answers on its base shape (no 7.2 command id: the 7.2
  client holds the chess play notifies as classes without one, 009 12-01).
- Effects (official `CardInfo::addEffect`, `CardEffectBase`): each non-default effect but
  `SET_HOME_HP` of the card and its extra list, rounds from the pick round (`beginRound`,
  `activeRounds`, 0 for ever), starts at once when due, else on its round; a round rise
  (`round` setter, official `setCurrentRound`) grants `round_end_points` to every player,
  expires and starts effects and refreshes the pick-count stacks. Built: `SET_SGV`,
  `MOD_KILL_POINTS` (kill points of `onMonsterDie`, also built), `GRANT_POINTS` (every player,
  co-op factor), `RANDOM_REMOVE` (not perfect cards of the type, not itself), `POINTS_ON_ROUND_END`,
  `SGV_PICK_CARD_LTE`, `MOD_CARD_COST`, `CARDS_TYPE_COUNT_NO_COST`, `MOD_CANDIDATE_CARDS`,
  `MOD_QUALITY_PROB`, `FREE_CARD_REFRESH`, `MOD_REFRESH_COST`, the three `*_STACK_SGV` and
  `CARD_TYPE_FORCE_CURSE`. Removing a card stops every effect of it, started or not, as official.
  Server global values are kept per tower gadget id (0 every tower), as Irodori's; a tower built
  after them starts with them (foundations below). `KILL_GEARS` (official `randomKillGears`)
  kills that many of the play's towers at random once its card is added, each foundation freed.
- Info: `chess_info` gains each player's offer, free refreshes and refresh cost, the selected
  cards (official `fillActiveCardInfoList`: active shown cards, a challenge card only in its pick
  round, with its stack) and the banned tags. A player entering the scene with no offer yet
  draws one and hears the stage (official `onPlayerEnter`); one leaving an unsettled play puts
  its offer back to standby (official `onLeaveScene`).
- Not built: official GM's play subcommands (`POINTS`, `FORCE_CARD_EFFECT`, `GET_CARD_NUM`),
  and the effects on towers (048).
- Kept apart from official, since the play is taken out of the world for a card step:
  - `EVENT_MECHANICUS_PICKED_CARD`: official raises it inside `takeCardEffect`, before the curse
    is taken; ours raises each taken card's event after the whole pick, with the same params.
  - Notifies: official sends `ChessPlayerInfoNotify` from each points change and
    `ChessSelectedCardsNotify` from each stack refresh; ours sends the pick notify, then one
    player info per changed player and one selected list. The client ends in the same state.
  - Official adds a picked card to `card_info_map_` after its effects init; ours before, so the
    start of its own pick-count effects (or a `RANDOM_REMOVE`'s refresh) counts it a step early.
    The `onSelectCard` refresh that follows counts it in both, so the values and stacks end equal.
  - A manual refresh's free card: official frees by its draw loop index, which is not the offer
    position once a draw finds no card row; ours frees by offer position.
- Tests: resources `a_chess_card_reads_its_7_2_shape`,
  `a_level_pools_its_cards_by_quality_and_weighs_its_curses_and_fortunes`; `chess_card.rs`
  `the_card_config_reads_the_discount_curse_chance_and_teach_offers`,
  `a_quality_out_of_cards_draws_normal_and_an_empty_pool_takes_the_standby_one`; `chess.rs`
  `init_deals_each_play_uid_the_teach_offer_out_of_the_pools`,
  `a_banned_tag_keeps_its_cards_out_of_the_pools_and_the_info_lists_it`,
  `a_pick_pays_the_card_takes_effect_and_deals_a_new_offer`,
  `a_cursed_pick_costs_the_discount_and_takes_its_curse_after_it`,
  `a_pick_of_another_card_past_the_offer_or_beyond_the_points_is_refused`,
  `a_refresh_is_free_until_the_level_allows_no_more_then_costs_its_card_cost`,
  `a_refresh_cost_card_cuts_the_refresh_the_player_info_shows`,
  `each_kill_grants_its_score_to_every_chess_player_in_the_scene`,
  `a_round_rise_reaches_the_cards_and_a_fall_does_not`,
  `a_player_entering_with_no_offer_is_dealt_one`,
  `a_guest_leaving_a_running_play_puts_its_offer_back`,
  `the_pick_request_answers_its_card_and_refusal_code`; `chess_effect.rs`
  `a_set_sgv_card_adds_to_its_towers_and_a_removal_takes_it_back`,
  `the_pick_count_stacks_count_unique_shown_cards_but_curses_and_challenges`,
  `the_points_stack_follows_every_players_points`,
  `the_type_stack_counts_each_pick_of_its_type_after_it`,
  `a_challenge_starts_next_round_shows_in_its_pick_round_and_expires_after_one`,
  `the_offer_and_cost_modifiers_read_the_started_effects`,
  `grant_points_reach_every_player_and_random_remove_spares_itself_and_perfect_cards`,
  `a_refused_param_makes_no_effect`; 053's
  `the_chess_ban_card_tag_list_reaches_the_play_pools`,
  `a_sparse_chess_ban_card_tag_list_keeps_every_tag`. In-game: WLD-388 (blocked on client
  recovery).

### Mechanicus stages and values (agent, WLD-387, build-first sprint)

Official 3.4 `MechanicusMultistagePlay` (`initStage`, `startBuildStage`, `startKillStage`,
`onStageStart`, `onStageEnd`, `regValueSetters` and its twelve setters, `toClient`,
`convertToInBattleStage`) and `TowerDefensePlayBase::createFoundations`, checked against the
pack's `Common/TowerDefense_Challenge` (079#tower-defense-controller-scripts).

```rust
// multistage/mechanicus.rs
pub(super) const VALUE_KEYS: [&str; 12];   // official regValueSetters
pub struct MechanicusPlay { /* + */ round, left_monsters, escaped_monsters,
    max_escapable_monsters, round_escaped, stage_bonus_building_points, card_flip_wait_seconds,
    building_stage_seconds, entrances, exits, can_use_skill, stage_begin_ms }
// 017: ActivityTables::mechanicus_map_points (MechanicusMapPointExcelConfigData, by id)
```

- Stages: official's build and kill starts only log, so both run on the base timer; each stage
  start keeps the scene clock's milliseconds. A kill stage's end adds `stage_bonus_building_points`
  (when not 0) to every play player through `add_building_points`, a refusal logged. The card
  stage runs as official's `startFlipCardStage` with nobody picking: no stage cards are dealt
  (the picks, `InBattleMechanicusPickCardReq` and `InBattleMechanicusConfirmCardReq`, have no 7.2
  command id), a `card_flip_wait_seconds` of 0 becomes official's 5, and the stage's timer ends
  it, so the script's card stage end starts the next round's build.
- Value setters, all keys official registers: `max_escapable_monsters`, `left_monsters`, `rounds`,
  `stage_bonus_building_points`, `card_flip_wait_seconds` and `building_stage_seconds` store the
  value; `round` only rises (a lower value logs); `escaped_monsters` also adds a rise to the
  current round's escapes; `add_entrance_point` and `add_exit_point` need a
  `MechanicusMapPointExcelConfigData` row (else only a log); `clear_all_points` empties both;
  `can_use_skill` stores `value != 0` and, on a change, sends `CanUseSkillNotify` to the scene.
  The escape and left monster notifies have no command in either numbering, so nothing is sent.
  `set_values` checks every key against these first, as chess.
- `mechanicus_info`: the stage (build 1, card 2, kill 3, else 0), the stage start in
  milliseconds, the duration, round, total round, left, escaped and maximum escapable monsters,
  each play player's uid and points, then each dungeon team uid outside the play at the initial
  points, the building stage seconds, the entrances and exits, and in a card stage the wait
  seconds. The 7.2 schema keeps only the stage, round, player list and monster list. Not filled:
  the card lists, each player's gears (048's unbuilt `FoundationComp`) and the monster list,
  which official counts from the main world scene's monster pools.
- `CreateFoundations` (053): official finds `TowerDefensePlayBase`, which only the chess and
  Irodori chess plays carry; for each config id to point pair of the frame's group with both a
  gadget and a point entry, the gadget is spawned (a refused spawn logged), and the call answers
  0. Each spawned gadget gets its foundation under the play, and `CreateFoundation`'s under no
  play ("Foundations and `FoundationReq`" below). `SetMechanicusChallengeState` still finds no
  card.
- Not built: the card half (stage cards, picks, confirms, curses, effects, auras, kill points),
  gears, a late player's `onPlayerEnter`, the dungeon settle and the monster list.
- Tests (`mechanicus.rs`): `the_card_stage_runs_out_on_its_timer_so_the_next_round_builds`
  (replacing `mechanicus_own_stage_types_are_refused`),
  `a_kill_stage_end_grants_the_stage_bonus_to_every_player`,
  `value_setters_keep_monsters_rounds_and_seconds_and_refuse_other_keys`,
  `entrance_and_exit_points_need_a_map_point_row_and_clear_together`,
  `can_use_skill_tells_the_scene_only_on_a_change`,
  `the_stage_info_carries_the_mechanicus_stage_round_and_players`; 053's
  `create_foundations_spawns_each_named_gadget_with_a_point_under_a_chess_play` and
  `create_foundations_skips_a_gadget_without_its_point`. In-game: WLD-387.

### Foundations and `FoundationReq` (agent, WLD-387, build-first sprint)

Official 3.4 `GadgetHandler::onFoundationReq`, `FoundationComp` (`procInteract`, `procBuild`,
`procDemolish`, `procRebuild`, `procRotate`, `procLock`, `createBuildingGadget`,
`demolishBuildingGadget`, `toClient`, `broadcastFoundationInfo`) and the tower hooks of
`TowerDefensePlay` (chess) and `IrodoriTowerDefensePlay` (`checkBuildTower`,
`trySubTowerBuildPoints`, `fillTowerGadgetParam`, `checkDemolishTower`,
`tryAddTowerRefundPoints`, `checkRebuildTower`, `checkRotateTower`, `getTowerCost`,
`getTowerRefund`, `countTowerNum`, `getMaxTowerNum`, `getTowerLimit`, `getAllTowerLimit`).

```rust
// multistage/foundation.rs
pub enum FoundationStatus { Init, Built }               // proto 1 and 3
#[derive(Component)] pub struct Foundation { point_config_id: u32, play: Option<Entity>,
    status, locked_by: Option<Uid>, only_op_uid: Option<Uid>, tower_id: u32,
    gear: Option<Entity> }
pub fn attach(world: &mut World, gadget: Entity, point_config_id: u32, play: Option<Entity>);
pub(crate) fn on_foundation_req(world, ctx, FoundationReq) -> FoundationRsp;   // 7.2 21412/20266
pub(crate) fn foundation_content(world: &World, entity: Entity, info: &mut SceneEntityInfo);
// 017: ChessTables::gears (ActivityChessGearExcelConfigData), ChessMapRow::build_gear_limit;
// IrodoriChessGearRow init_level, is_enable_rotate, build_cost, demolition_refund;
// IrodoriChessMapRow single_gear_limits, all_gear_limits
```

- 053's `CreateFoundations` attaches a foundation under its chess or Irodori chess play to each
  gadget it spawns, `CreateFoundation` one with no play under its mechanicus play (official's
  mechanicus is no `TowerDefensePlayBase`, so its foundations answer 860 to every tower op). A
  foundation with a play is announced with `FoundationNotify` (7.2 27524) to its viewers.
- The request: the player's scene (`FAIL`), the gadget by entity id (504), the current avatar
  (`FAIL`), the avatar within `InteractDistance::reject_m` of the gadget (520, official's
  default check distance), a foundation on the gadget (504); then official's interact check,
  then the same steps for real, then `FoundationNotify` to the gadget's viewers. The response
  echoes the entity id and op.
- Interact check: a uid outside the scene's players, or not the builder once one built, 9251;
  every op but lock needs the foundation locked (9259) by this uid (9258), a lock needs it free
  (9260), a locker no longer in the scene holding no lock (official keeps a weak pointer to the
  player); the gadget's group (513). Lock and unlock set and clear the locker; an op outside
  build, demolish, rebuild, rotate, lock and unlock is 9256.
- Build: status init (9253), a play (860), the gear row (5; chess: a gear its dungeon bans is 5
  too), the gear's own limit (9265: chess `buildLimit` when not 0, Irodori the map's
  `singleGearLimits`, a gear missing there holding none), every foundation's built towers below
  the play's total (9264: chess the map's `buildGearLimit`, Irodori `allGearLimits`), the cost
  within the player's points (9254). Then the gear spawns into the foundation's group with the
  point's config id, position and rotation (else the foundation's own), the gear's gadget and
  initial level and the play's server global values for that gadget, each at least 0 (chess:
  every tower's values plus the gadget's; Irodori: the gadget's), and only once it stands do the
  points go (official spends first, so a failed spawn would lose them); the foundation turns
  built with the tower id and the builder.
- Demolish: status built (9255), a play (860), the current gear row (5); the gear dies
  (`HpReason::SubGear`), the foundation resets to init and the refund goes back without the
  co-op factor. A gear already gone resets the foundation and answers `FAIL`.
- A gear that dies any other way (official `procFoundationOnDie`, every reason but
  `CHANGE_HP_SUB_GEAR`: `DestroyIrodoriChessTower`, a monster's attack, `KILL_GEARS`) frees its
  foundation without a refund and tells its viewers at once, on world-combat's `CreatureDied`,
  whose reason stands in for official's `ChangeHpContext`. A gear gone without a death (a silent
  removal carries no reason) is found at the foundation's next request (reset and told before the
  checks) or appear (shown as init).
- Rebuild: status built (9255), a play (860), both gear rows (5), the new gear's limit unless it
  is the same gadget (9265), the total at most the limit (9264), the cost less the refund within
  the points (9254, nothing when the refund covers it); then a demolish and a build.
- Rotate: status built (9255), a play (860), the gear row (5), rotation enabled (9263), the
  standing gear and its platform (`FAIL`), then one turn at a time: the last turn's scene time
  plus `|angle / speed|` seconds must have passed (9266, on the check pass too; the last turn
  starts at 0, so a scene younger than one turn refuses the first rotate too). The real pass
  turns the gear with 048's `rotate_by_speed_and_angle` (official
  `PlatformComp::rotateBySpeedAndAngle`) and records the scene time; a failed turn is `FAIL`. A
  gear whose row enables rotation spawns as a point array platform (official
  `fillTowerGadgetParam` sets `MOVING_PLATFORM_ROUTE`).
- The turn: a one way, turn mode point array route of one point (array 0, point 1, arrive range
  2) to the gear's rotation with `angle` added to its yaw (`fmod` 360) at `speed` degrees a
  second, set up and started as `SetPlatformPointArray` does (`PlatformStartRouteNotify`); its
  one way end raises `PLATFORM_REACH_POINT` and `PLATFORM_ARRIVAL` to the gear's group.
- Speed and angle are slots 0 and 1 of `CONST_VALUE_MECHANICUS_ROTATION_PARAM` (180 and 90).
  Official reads them through `getMechanicusRotation1Speed` and `getMechanicusRotation1Angle`,
  whose slots the 3.4 sources do not show; built on the guess that speed comes first (a quarter
  turn in half a second, 079#mechanicus-rotation-slots). A missing slot is 0.

```rust
// world-gadget platform.rs (048)
pub fn rotate_by_speed_and_angle(world: &mut World, gadget: Entity, degrees_per_s: f32,
    angle: f32) -> Result<(), GadgetError>;   // NotAPlatform unless a point array platform
// Foundation gains last_rotate_ms: u64, official last_rotate_scene_time_ms_
```
- `foundation_info` (official `toClient`, only while the play runs): the status, the locker, the
  builder alone once one built else every scene player, the tower id.
- Costs and refunds are the rows' own; the chess card effects that scale them or change the tower
  total are not built (chess cards above). Irodori's entry cards (official `initCardsEffect`, the
  effect and its extra list): `ADD_TARGET_GEAR_NUM` (`effectParam1` above 0, target gadgets) adds
  to the limit of each named gadget's gear, `MOD_REFUND_BY_COST` (`effectParam1` 1 to 10000, the
  largest kept) makes the refund the cost times the factor over 10000, never above the cost.
  `ADD_GEAR_NUM`, which raises the total, is not built: no 7.2 card carries it. Official's GM
  switches that skip the distance, limits and costs are not built.
  `GlobalBuildingInfoNotify` has no 7.2 command id, so nothing is sent after a build or demolish.
- Data: 7.2 strips Irodori's gear costs, refunds and total limit; official 3.4's values are
  listed for the next pack. Until it carries them, a missing cost or refund is 0 and a missing
  total is no limit.
- Tests (`foundation.rs`) are listed under WLD-387. In-game: WLD-387.

### Tower defense settles (agent, build-first sprint)

Official 3.4 `MechanicusMultistagePlay::onMonsterDie`, `onPlayerEnter` and `onSettleDungeon` (its
`MechanicusDungeonSettleEvent`), `TreatreMechanicusExcelConfigMgr::rewriteDifficultConfig`,
`findDungeonDifficultLevel` and `checkMechanicusConfig`, and the tower count of
`ChessMultistagePlay::onDungeonSettle`'s `ChessDungeonSettleEvent`, with the watcher classes
`MechanicusKillMonsterWatcher`, `MechanicusDifficultEqWatcher` and
`ChessDungeonTowerCountWatcher`. The pack's `Common/TowerDefense_Challenge` starts the mechanicus
play on its group's load, so these run from the first `dungeon 7001`.

```rust
// world-play multistage/mechanicus.rs
pub struct MechanicusPlay { /* + */ pub kill_monsters: u32 }   // official kill_monsters_
pub(crate) fn on_monster_died(world: &mut World, died: &MonsterDied);
pub(crate) fn on_entered_scene(world: &mut World, entered: &EnteredScene);
pub(crate) fn on_dungeon_settled(world: &mut World, settled: &DungeonSettled);
// world-play events.rs
pub struct MechanicusDungeonSettled { pub uid: Uid, pub dungeon_id: DungeonId,
    pub success: bool, pub kill_monsters: u32 }
pub struct ChessDungeonSettled { /* + */ pub tower_count: u32 }
// resources: ActivityTables::mechanicus_difficulties (MechanicusDifficultyExcelConfigData)
pub struct MechanicusDifficultyRow { pub level: u32, pub dungeon_list: Vec<u32> }
impl ActivityTables { pub fn mechanicus_difficult_level(&self, dungeon_id: u32) -> u32; }
// resources: ActivityTables::mechanicus (MechanicusExcelConfigData)
pub struct MechanicusRow { pub mechanicus_id: u32, pub teach_difficult_level: u32 }
// feature-activity mechanicus.rs
pub fn dungeon_settled(world: &mut World, player: Entity, dungeon_id: DungeonId, success: bool,
    kill_monsters: u32);
// feature-activity chess.rs: on_dungeon_settle gains tower_count
```

- Kills (official `onMonsterDie`): each monster dying in the scene of a running mechanicus play
  adds one to its `kill_monsters` and its `kill_score` to every play player's building points
  through `add_building_points` (a refusal logged). Official's card kill modifiers and gear kill
  count come with the cards, which stay unbuilt.
- Late players (official `onPlayerEnter` and `initPlayerInfo`): a player entering the scene of a
  running mechanicus play who is not in it joins at the play's `init_building_points`, so its
  kills and settle reach them; every entering player then hears the stage
  (`notifyPlayerStage`). Not built: `broadcastAllFoundationsNotify`, as the foundations reach a
  newcomer through their own appear info.
- Settle (official `onSettleDungeon`, through the dungeon's settle callback): a mechanicus play's
  end keeps it on its scene as chess does, and `DungeonSettled` on a scene with a running or
  ended mechanicus play gives each settled uid in the play a `MechanicusDungeonSettled`; a cancel
  gives nobody one. The game seam hands it to 062's `mechanicus::dungeon_settled`. Not built from
  the same settle: `MechanicusBattleEndEvent`, `playerSettle` (tokens, the settle notify and the
  activity's watchers) and the battle's own watchers, all of which read cards, gears or the
  Theatre Mechanicus player state no plan holds.
- Difficulty (official `rewriteDifficultConfig`): each row's `level` keyed by every dungeon of its
  `dungeonList`, 0 for a dungeon no row lists. The teach level is a `MechanicusExcelConfigData`
  row's nonzero `teachDifficultLevel` (official `isTeachDifficultLevel`, whose body is not in the
  3.4 sources; the pack's row names 9999, dungeon 7000). A pack without that file falls back to
  any level of 1000 or more, the floor official `checkMechanicusConfig` holds a teach level to.
- Watchers (062's `dungeon_settled`, official order: no teach level for either):
  `MECHANICUS_KILL_MONSTER` adds the play's kill count; `MECHANICUS_DIFFICULT_EQ` adds 1 on a
  success whose dungeon's level is p0. Both are 061 leaves.
- Chess tower count (official `countTowerNum` over the play's foundations): the settle counts the
  standing towers of a running play, and of an ended one as they stood at its end; 062's
  `on_dungeon_settle` reports `CHESS_DUNGEON_SUCC_WITH_TOWER_COUNT_LESS_OR_EQUAL` before its map
  update, as official raises `ChessDungeonSettleEvent` before `ChessActivity::onDungeonSettle`:
  1 on a success of a map that is not the teach map, whose id is at least p0, with at most p1
  towers.
- Tests: world-play `a_monster_death_counts_the_kill_and_grants_its_score_to_every_player`,
  `a_settle_after_the_end_tells_each_play_player_its_kills_and_a_cancel_tells_nobody`,
  `a_player_entering_after_the_start_joins_with_the_initial_points_and_hears_the_stage`,
  `a_chess_settle_counts_the_towers_standing_at_the_end`; resources
  `a_mechanicus_difficulty_keys_its_level_by_each_dungeon`,
  `a_mechanicus_row_reads_its_upper_case_id_and_teach_level`; feature-activity
  `a_mechanicus_settle_moves_the_kill_and_difficulty_watchers_off_the_teach_level`,
  `the_teach_level_is_the_mechanicus_rows_else_any_level_from_1000`,
  `a_won_chess_dungeon_moves_the_tower_count_watcher_within_its_count`; player-watcher
  `the_mechanicus_settle_and_chess_tower_count_kinds_are_leaves_their_settles_report`.
  In-game: QST-181, WLD-348.

### Fleur fair and Irodori chess kinds (053 batch 20)

Read for 053's fleur fair and Irodori chess names against official 3.4
`FleurFairMultistagePlay` and `IrodoriChessMultistagePlay` with its `IrodoriTowerDefensePlay`.
Both kinds are built: fleur fair under "Fleur fair play" (WLD-349) and Irodori chess under
"Irodori chess play" (WLD-389), below.

- Fleur fair (type 2): official `initByParamTable` takes the scene owner's opening
  `FleurFairActivity` and its `initDungeonParam`, which draws the room galleries
  (`getGalleryIdVec`) and the energy grade ability groups from two server-only columns of
  `FleurFairDungeonExcelConfigData` and refuses without them
  (079#fleur-fair-dungeon-params-and-section-execs). The player energy (`addPlayerEnergy`,
  `subPlayerEnergy` floored at 0, `setPlayerEnergy` capped at the row's `energyLimit`), the GM
  gallery temp values and the preview, gallery and boss stages hang off that init. Its
  controller is the pack's `Common/WindFlora_Main` (same entry). 017 now loads the two columns
  as `FleurFairDungeonRow::gallery_weights` and `ability_groups` when a pack carries them.
- Irodori chess (type 6): official `initByParamTable` adds `IrodoriTowerDefensePlay`, whose
  `init` needs a dungeon scene, the `IrodoriChessMapExcelConfigData` row of its dungeon, a
  one-player team and the scene's `IrodoriChessDungeonContext` (the selected cards).
  `IrodoriActivity` sets that context only on `EnterIrodoriChessDungeonReq` (no 7.2 command: the
  22129 once taken for it is a puzzle fighter request, 009 11-27 third pass). Its controller
  modules are the pack's `Common/V2_6/TowerDefense_*_V3.0` (079#tower-defense-controller-scripts).

### Fleur fair play (WLD-349)

Built from official 3.4 `FleurFairMultistagePlay` and `FleurFairActivity::initDungeonParam`, in
`multistage/fleur_fair.rs`, checked against the pack's `Common/WindFlora_Main`, which dungeon
5310's main group 235800001 requires (079 "Fleur fair dungeon params and section execs").

```rust
// multistage/fleur_fair.rs
pub const GALLERY: u32 = 4;
pub const BOSS: u32 = 5;
pub const PREVIEW: u32 = 6;
/// The seam's read of a uid's opening FLEUR_FAIR activity id and latest open section.
pub struct FleurFairReads { pub section: fn(&World, Uid) -> Option<(u32, u32)> }
pub struct FleurFairPlayer { pub energy: u32, pub min_energy: u32, pub ability_groups: Vec<String> }
pub struct FleurFairPlay { pub activity_id: u32, pub section_id: u32, pub gallery_ids: Vec<u32>,
    pub ability_groups: BTreeMap<u32, u32>, pub initial_energy: u32, pub energy_limit: u32,
    pub players: BTreeMap<Uid, FleurFairPlayer>, pub team: BTreeSet<Uid>,
    pub preview_stage_index: u32, pub preview_display_duration: u32, pub gallery_stage_index: u32,
    pub preview_entered: BTreeSet<Uid>, pub gallery_cost_s: u32, pub boss_cost_s: u32,
    pub gallery_temp_values: BTreeMap<String, i32> }
pub fn energy(world: &World, play: Entity, uid: Uid) -> u32;
pub fn add_energy(world: &mut World, play: Entity, uid: Uid, delta: i32);
pub fn set_energy(world: &mut World, play: Entity, uid: Uid, energy: u32);
pub fn gallery_ids(world: &World, play: Entity) -> Vec<u32>;
pub fn gallery_temp_value(world: &World, play: Entity, key: &str) -> i32;
pub fn finish_gallery_stage(world: &World, play: Entity, uid: Uid) -> Result<(), PlayError>;

// open-shen-resources (017)
pub struct ActivityAbilityGroupRow { pub index: u32, pub activity_id: u32, pub ability_group: String }
// FleurFairDungeonRow gains initial_energy and energy_limit.
```

- Init: the scene owner, or else the first scene player, must have an opening `FLEUR_FAIR`
  (`FleurFairReads`, the game seam over 062's `latest_dungeon_section`); its section's dungeon row
  must carry both server columns; the scene must be a dungeon and every play uid in it. One
  gallery is drawn per room by weight (a room drawing none refuses the init, as official's
  failed `weightSelectOne`) and one ability group index per energy grade, uniformly. Each play
  uid starts at the row's `initialEnergy`, which is also its least energy. The team is the
  dungeon team.
- Stages: a preview needs `preview_stage_index` and `preview_display_duration`, the index kept
  even when the duration is missing; a gallery stage needs `gallery_stage_index` from 1 to the
  room count, set even when refused; both as official. The
  boss stage's init gives each scene player the names of the grades their energy reached, and
  its start attaches them to every avatar (the none filter). Any other type runs as the base.
  A preview with index 0 counts every scene player as entered. In a co-op dungeon
  (`DungeonScene::multi_player`), the whole team entering a preview raises
  `EVENT_FLEUR_FAIR_DUNGEON_ALL_PLAYER_ENTER` with the play index and stage type.
- Ends: a preview's end forgets the entries; a gallery stage adds its scene seconds to the
  gallery cost, a boss stage sets the boss cost. A boss stage running out on its timer fails;
  every other timer passes. The play's end and a player leaving the scene detach the groups; a
  leaving player also drops out of the team. The leave runs as world-scene's `player_leaving`
  hook, as official's synchronous `onLeaveScene`: a last leaver's dungeon despawns before any
  `LeftScene` event is read.
- Energy: an add saturates and a negative delta subtracts, floored at 0. Every write is capped at
  the row's `energyLimit`, lowers the least energy, and sends `FleurFairBuffEnergyNotify` to the
  player while in the scene. It has a base command and no 7.2 one. An entering player gets their
  info at the initial energy if new, the energy notify and the stage info.
- `FinishFleurFairGalleryStageByUid`: -1 outside a gallery stage or for a uid not in the scene,
  else 0. `FleurFairFinishGalleryStageNotify` has no command, so nothing is sent.
- `GetFleurFairMultistagePlayGalleryTempValue` reads official's map, which only the unbuilt GM
  overrides fill, so it answers 0.
- `fleur_fair_info`: the drawn ability group indexes in grade order, the galleries and the three
  stage values. The 7.2 `InBattleFleurFairInfo` (field 1631) has none of these fields in the
  maintainer-supplied 7.2 version dump; the 6.5 one (field 835) names only the three stage values.
- The ability group names are a server column of `ActivityAbilityGroupExcelConfigData`
  (`abilityGroup`), which the 7.2 rows lack. A row without a name gives no group (079 "Fleur fair
  dungeon params and section execs").
- End (official `onEnd`): per scene player, its groups come off, then
  `FleurFairDungeonFinished` (official `FleurFairDungeonFinishEvent`: success, gallery and boss
  cost, least energy, the drawn galleries, the play's uid values of that uid and `buff_num`).
  `buff_num` is official `ability_group_vec`'s size: every reached grade whose index has an
  `ActivityAbilityGroupExcelConfigData` row, named or not, so a 7.2 row without its server name
  still counts while giving no group. The play's success reward id is kept on the scene
  (`EndedFleurFair`) until the dungeon settle takes it, so a restart in place starts clean.
- Dungeon settle (official `onDungeonSettle`): on a won dungeon, each settled player gets
  `FleurFairDungeonWon` with the section's `successRewardId`, read from the running play or the
  one kept at its end; a loss or cancel grants nothing. The game seam hands both events to 062
  (`dungeon_finished`, `dungeon_won`, "Fleur fair kind").
  (`abilityGroup`), which the 7.2 rows lack; the pack carries official 3.4's names on activity
  2003's rows 13 to 26 (079 "Fleur fair dungeon params and section execs"). A row without a name
  gives no group.
- Not built: the gallery and boss settle notifies (`FleurFairStageSettleNotify`, its energy and
  group stats, `reward_token_num`), the monster hurt stats and the GM overrides.
- Tests (`fleur_fair.rs`):
  `init_needs_the_owners_section_a_gallery_per_room_a_dungeon_and_every_uid_in_the_scene`,
  `energy_adds_floors_at_zero_caps_at_the_limit_and_tells_the_player`,
  `the_preview_keeps_its_index_before_its_duration_and_a_gallery_needs_a_room`,
  `the_boss_stage_gives_the_groups_the_energy_reached_and_the_end_takes_them`,
  `a_boss_stage_running_out_fails_and_each_stage_counts_its_seconds`,
  `finishing_a_gallery_stage_needs_that_stage_and_the_player_in_the_scene`,
  `the_info_carries_the_galleries_groups_and_stage_indexes`,
  `the_whole_team_entering_a_co_op_preview_raises_the_all_enter_event`,
  `a_player_leaving_mid_boss_drops_from_the_team_and_loses_its_groups`,
  `the_last_player_leaving_mid_boss_loses_its_groups_before_the_scene_goes`,
  `the_end_tells_each_scene_player_its_costs_energy_galleries_values_and_buffs`,
  `a_player_who_missed_the_boss_stage_finishes_with_no_buffs`,
  `a_won_dungeon_grants_each_settled_player_the_sections_reward_and_a_loss_none`,
  `a_win_while_the_play_runs_grants_the_reward_too`,
  `a_restart_in_place_pays_nothing_from_the_last_runs_play`; 053's
  `the_fleur_fair_calls_read_and_change_the_play`. In-game: WLD-349.

### Irodori chess play (WLD-389)

Built from official 3.4 `IrodoriChessMultistagePlay` and `IrodoriTowerDefensePlay`, in
`multistage/irodori_chess.rs`, checked against the pack's `Common/V2_6/TowerDefense_Challenge_V3.0`
and `TowerDefense_Gear_V3.0`, which dungeons 7500 to 7507's main groups require (079 "Tower
defense controller scripts").

```rust
// multistage/irodori_chess.rs
pub const BUILD: u32 = 9;
pub const KILL: u32 = 10;
/// On the dungeon scene; the console entry sets it.
pub struct IrodoriChessContext { pub card_ids: BTreeSet<u32>, pub level_id: u32, pub is_hard_map: bool }
pub struct IrodoriChessPlay { pub player: Uid, pub building_points: u32, pub map_id: u32,
    pub entrances: Vec<u32>, pub exits: Vec<u32>, pub context: IrodoriChessContext,
    pub left_monsters: u32, pub max_monsters: u32,
    pub tower_values: BTreeMap<u32, BTreeMap<String, f32>> }
pub fn building_points(world: &World, play: Entity) -> u32;
pub fn add_building_points(world: &mut World, play: Entity, delta: i32) -> Result<(), Retcode>;
pub fn selected_cards(world: &World, play: Entity) -> Vec<u32>;
pub fn destroy_tower(world: &mut World, gadget: Entity) -> Result<(), PlayError>;
pub fn add_tower_values(world: &mut World, play: Entity, gadget_id: u32,
    values: BTreeMap<String, f32>) -> Result<(), PlayError>;

// open-shen-resources excel/irodori_chess.rs (017)
pub struct IrodoriChessTables { pub maps, pub levels, pub gears }
impl IrodoriChessTables {
    pub fn map_of_dungeon(&self, dungeon_id: u32) -> Option<&IrodoriChessMapRow>;
    pub fn is_tower_gadget(&self, gadget_id: u32) -> bool;
}
```

- Init: a dungeon scene with an Irodori chess map row, a dungeon team of exactly one uid and the
  scene's `IrodoriChessContext`, else refused. The play takes the map's initial building points
  and its entrance and exit lists (official's mystery info).
- Stages: only build (9) and kill (10) run; any other type is refused. Nothing runs at a stage's
  start or end. The end passes the dungeon's end multistage condition, as mechanicus.
- Value setter: only `left_monsters`, which also keeps the most ever held (official
  `max_monsters_`). Its notify has no 7.2 command.
- Building points: a negative delta subtracts. Too few answers 9254; an add past `u32::MAX`
  answers -1. When the player is out of the scene, nothing changes and the call passes.
- `DestroyIrodoriChessTower` kills the entity with `HpReason::SubScript` only when its gadget id
  is a gear's gadget (official `isIrodoriTowerGadget`).
- `AddIrodoriChessTowerServerGlobalValue` adds each value per tower gadget id, refusing a gadget
  outside the gears; gadget 0 adds to every gear's gadget, as official's empty gadget set (the
  V3.0 script's four calls all pass 0). A key hashing to 0 is refused: official refuses a key
  outside its ability string table, which is not loaded here. Official applies the values to
  the towers through the gadget's foundation part (048's unbuilt `FoundationComp`), so they are
  only kept. `ForceSetIrodoriFoundationTowers` needs that part and still answers -1.
- `irodori_chess_info`: the building points, left monsters, the context's cards in order and the
  mystery's entrance and exit lists. The 7.2 `InBattleIrodoriChessInfo` keeps only the mystery
  info and the cards; the points and monsters reach only a base-schema client. The settle score
  and entrance details are not filled.
- Console entry: `actdungeon irodori <level_id> [--hard] [card_id...]` stands in for
  `EnterIrodoriChessDungeonReq`. 062's `start_irodori_chess` needs the opening Irodori activity
  and the level's normal or hard map; the game seam puts the cards on the scene as
  `IrodoriChessContext`. Official's level open check, equipped card set and card points cap are
  not made: the level scores and card picks have no 7.2 command.
- Kills (official `onMonsterDie`): every `MonsterDied` of the scene adds one to
  `kill_monsters` and its `kill_score` (the script's, a pool monster keeping its pool row's) to
  `settle_score`, both saturating.
- Settle (official `onDungeonSettle`, every result as official checks none): each settled player
  gets `MultistagePlaySettleNotify` with `irodori_chess_settle_info` (7.2 field 489): the kill
  count, the settle score, the scene time, `is_perfect` (kills equal to the most monsters held)
  and the level record. The record is the game seam's `IrodoriChessRecord` over 062's
  `chess_dungeon_settled` (official `IrodoriTowerDefensePlay::onDungeonSettle`): with the
  player's Irodori open, `is_new_record` when the score beats the level's map best; closed,
  `is_activity_end`. The 7.2 message keeps only `is_new_record` and `scene_time_ms`. The play is
  kept on its scene at its end (`EndedIrodoriChess`), as the dungeon pass its end feeds settles
  after the play is gone; the settle takes it, as does the chess settle its `EndedChess`.

```rust
pub struct IrodoriChessRecord {
    pub settle: fn(&mut World, Uid, &IrodoriChessContext, u32) -> Option<bool>,
}
```

- Not built: the cards and their effects, the kill stage time, the player info and left monster
  notifies (no 7.2 command) and the foundation towers. The record's
  `TRIGGER_IRODORI_CHESS_STAGE_REACH_SCORE` report (official
  `triggerIrodoriChessSettleNewRecord`) is 062's `chess_dungeon_settled`.
- Tests (`irodori_chess.rs`): `init_needs_a_dungeon_with_its_map_a_lone_team_player_and_the_entry_context`,
  `building_points_add_subtract_and_answer_refusal_codes`,
  `only_the_build_and_kill_stages_run`,
  `left_monsters_is_its_only_value_and_the_most_held_is_kept`,
  `the_stage_info_carries_the_points_cards_and_map_points`,
  `tower_values_add_up_for_a_tower_gadget_only`,
  `gadget_0_adds_to_every_tower_and_a_key_outside_the_ability_strings_is_refused`,
  `destroying_a_gadget_outside_the_tower_gears_is_refused`,
  `each_kill_counts_and_adds_its_kill_score`,
  `a_settle_after_the_end_tells_the_kills_score_record_and_perfect_run`,
  `a_failed_settle_with_the_irodori_closed_says_the_activity_ended`,
  `a_restart_in_place_settles_without_the_last_runs_play`. In-game: WLD-389.

### M8 sweep fixes (agent)

Three official 3.4 calls the M8 coverage sweep found missing, read against `SceneGalleryComp`,
`PlayerSceneComp::internalQuitMpMode`, `GadgetSealComp`, `SceneMultistagePlayComp`,
`Group::onBeforeRemove` and `CharAmusementMultistagePlay::onEnd`.

```rust
// gallery/mod.rs
/// Official `onQuitMpMode` on the host's scene: every gallery stops with `None`, interrupted.
pub fn on_quit_mp_mode(world: &mut World, host: Uid);

// world-scene info.rs (039)
pub struct InfoHooks { /* .. */ pub leaving: Vec<fn(&mut World, Entity)> }

// seal.rs
pub(crate) fn on_leaving(world: &mut World, gadget: Entity);   // pushed onto `leaving`

// multistage/mod.rs
#[derive(Component)]   // on the group entity, `on_despawn` queues `on_group_removed`
struct PlayGroup { scene: Entity, group: GroupId }
fn on_group_removed(world: &mut World, scene: Entity, group: GroupId);

// events.rs
pub struct CharAmusementEnded { pub uid: Uid, pub stage_id: u32, pub success: bool,
    pub cost_time_s: u32 }   // an Event
```

- Quit to single: as under "As built against official 3.4". The guests are gone by then, so the
  galleries left are the host's; each stop raises `EVENT_GALLERY_STOP` with `param2` 1 and
  `param3` 0 and sends `GalleryStopNotify` with reason 0.
- Seal end before the disappear: `despawn_entities` runs `leaving` on each entity it takes that
  is not an avatar, before `remove_despawned`, so the entity is still in its viewers' sight;
  avatars keep `avatar_left`, which runs after. The seal's hook ends the battle as a loss, a no-op
  without a battle.
- `onGroupRemove`: a play's `spawn` marks the group entity it was keyed under with `PlayGroup`.
  Official `Group::onBeforeRemove` hands the scene its key set and each play gets `onClear`,
  which only official's coin collect, Irodori chess and Lantern Rite boat kinds override (none
  built), then is erased. Here the group's despawn (world-group's unload) queues
  `on_group_removed`, which drops every play keyed under that group id in that scene: timer
  cancelled, unkeyed, despawned, no stage end, end notify or Lua event. Hide and seek keeps its
  custom `HideAndSeekEnded` on the drop. The stale play check is removed: a reloaded group's
  old plays are gone before the new group loads.
- Char amusement end: `end` runs the kind's `on_end` after the stage end (so a running gallery
  stage's cost time counts) and before `MultistagePlayEndNotify`: one `CharAmusementEnded` per
  player in the scene (official `Scene::foreachPlayer`), `stage_id` the play's, `cost_time_s`
  the sum of the cost times on a success and 0 on a failure. Official's receiver,
  `CharAmusementActivity::onMultistagePlayEnd` (the stage's best finish time record,
  `CharAmusementSettleNotify`, `CharAmusementFinishStageEvent`), is 062's and not built; the
  notify has no 7.2 command id.
- Tests, written first against `todo!()`: `gallery/mod.rs`
  `quitting_multiplayer_stops_every_gallery_of_the_host_scene_as_interrupted`; world-scene
  `entity.rs` `leaving_hooks_run_on_non_avatars_while_their_viewers_still_hold_them`; `seal.rs`
  `a_seal_leaving_the_scene_ends_its_battle_for_its_viewers_before_the_disappear`;
  `multistage/mod.rs` `a_removed_group_takes_its_plays_at_once_with_nothing_sent` (replacing
  the stale timer test); `hide_and_seek.rs`
  `a_removed_group_s_play_is_dropped_at_once_leaving_the_group` and
  `a_new_play_on_a_removed_group_s_map_is_left_alone` (the stale tests, renamed);
  `char_amusement.rs` `a_won_play_tells_each_scene_player_the_stage_and_its_summed_cost_time`,
  `a_lost_play_reports_no_cost_time`. The quit's call in 033 is wiring, no test.
- In-game: the quit stop gets an unticked item on `gallery/mod.rs` (it needs a reachable world
  gallery, the Stage A task's). The seal end order and `onGroupRemove` have none: no 7.2 seal
  group removes its seal mid-battle (Progress 11-21-2026 15:43:39), and nothing on the client
  shows a dropped char amusement play. The end event has no receiver yet, so nothing to see.

### Stage A kinds (agent, M8 sweep)

Read against official 3.4 `BalloonGallery`, `FallGallery`, `FlowerGallery`, `BulletGallery`,
`BrokenFloorGallery`, `SceneGalleryComp::createGallery` and `GalleryExcelConfigMgr`. Replaces the
paragraph "Stage A kinds run on the base ..." under "Gallery kinds" where they differ.

- Type names: official builds `FlowerGallery` for `GALLERY_TYPE_CATCH_FLOWER` and `BulletGallery`
  for `GALLERY_TYPE_BULLET_GAME`; there is no `FLOWER` or `BULLET` type. The five kinds are
  `Balloon`, `Fall`, `CatchFlower`, `BulletGame` and `BrokenFloor`.
- Reachability in 7.2: the twelve rows (balloon 1001, 1003 to 1005; fall 2001 to 2004; catch
  flower 6002, 6004; broken floor 6003; bullet 6005) are Windblume content. Their control
  groups on scene 3 are activity groups, and on scene 35800 the Fleur Fair dungeon's; every one
  starts and scores through a `Scripts/Common/` module the pack holds as a stub
  (`FleurFair_BalloonShoot`, `FleurFair_Parachute`, `WindFlora`, `WindFlora_Laser`,
  `WindFlora_RecordFloorBreakable`, `BulletGame`; 079#common-lua-module-bodies). No 7.2 group
  script names a Stage A gallery, so none is reachable; the kinds are built from official and
  their in-game checks wait on those module bodies. In the whole 7.2 Lua set only handball 9001
  and the mist trial rooms start a gallery from a group script.
- `ScoreUpdate` gains `uid: Option<Uid>` and `source_entity: Option<EntityId>`, the calling
  event's player and source (official `context.uid`, `context.source_entity_id`), filled by
  053's `UpdatePlayerGalleryScore` binding from the call frame. All five kinds score for that
  uid; it must be a gallery player standing in the gallery's scene (`FAIL` otherwise), and the
  base already refuses a gallery that is not `Started`.
- `gallery/param.rs`: `split_map(list, separator)` for the row's `"key:value"` lists; blank
  entries skipped, a malformed one fails the list. A row whose `param` does not parse refuses
  the start in the kind's `init` (official fails the whole table at load), as the luminance stone.
- `gallery/balloon.rs`, official `BalloonGallery`. `BalloonParam::from_param`: `param[0]`
  balloon gadget scores (`gadget:score`, signed), `param[1]` the combo window in seconds,
  `param[2]` combo ratios (`combo:ratio`, at least one). `Balloon { param, players: BTreeMap<Uid,
  BalloonPlayer> }`, `BalloonPlayer { score, combo, max_combo, shoot_count, combo_disable_ms }`.
  Table key `trigger_gadget_id` (missing or unknown balloon `FAIL`). A positive balloon after the
  window restarts the combo at 1 with the plain score; inside it the combo rises, `max_combo`
  follows, and the score is `(ratio * score) as i32` with the combo's own ratio or else the
  highest below it (none below `FAIL`s, the combo already raised, as official). Either way the
  shoot count rises and the window restarts from the wall clock. A zero balloon changes nothing
  but the notify, a negative one breaks the combo; the score floors at 0. Sends
  `GalleryBalloonShootNotify` (gallery, added score, combo, window end in ms, score, the source
  entity) to the shooter, then `GalleryBalloonScoreNotify` (every scorer's score) to the gallery
  players. `balloon_info`: each scorer's `BalloonPlayerInfo` and the end time; its 32-bit
  `combo_disable_time` truncates the ms, as official.
- `gallery/fall.rs`, official `FallGallery`. `FallParam::from_param`: `param[0]` ball gadget
  scores, `param[1]` the final ring gadget (parsed, unused, as official), `param[2]` the score
  per remaining second. Keys `trigger_gadget_id` (0 or missing: no catch) and `has_end_game`.
  A catch after landing or of a ball not in the row `FAIL`s; otherwise it adds the ball's score
  and counts it. A landing (`has_end_game`) before the first scene second after the start or
  after the end `FAIL`s, after any catch in the same call stuck; otherwise it records the time
  cost and adds the remaining seconds times the row's score, once; the player is grounded either
  way. Sends `GalleryFallCatchNotify` to the player, then `GalleryFallScoreNotify` (uid, grounded,
  score) to the gallery players, then stops the gallery with `StopReason::None`, no interrupt
  flag, once every gallery player standing in its scene has landed. `fall_info`: each player's
  `FallPlayerInfo` and the end time.
- `gallery/flower.rs`, official `FlowerGallery`. `param[0]` the target, `param[1]` coefficients
  by scene player count (`count:coef;...`, may be empty). `on_start` sets the target to
  `(target as f32 * coef) as u32` for the scene's player count (coef 1 when unlisted) and puts it
  in `GalleryStartNotify.flower_start_param` through a `StartDetail` component that the base's
  start notify copies. Key `catch_flower_score`, signed and required; the score floors at 0.
  Sends `GalleryFlowerCatchNotify` (gallery, score; no added score, as official) to the gallery
  players and stops with `StopReason::None` and the interrupt flag on once the score reaches the
  target. `flower_info`: score, target, end time.
- `gallery/counts.rs`, official `BulletGallery` and `BrokenFloorGallery`: `PlayerCounts` by uid.
  Keys `add_hit_count` and `add_fall_count`, required and unsigned; the player's total goes to
  that player alone in `GalleryBulletHitNotify` or `GalleryBrokenFloorFallNotify`. `bullet_info`
  and `broken_floor_info`: the counts and the end time.
- No kind marks the coalesced info notify on a score, as official sends none.
- Not built: the settle events (`GalleryBalloonSettleEvent`, `GalleryFallSettleEvent`) feed the
  Fleur Fair activity, which 062 does not build, so `settle_detail` stays `None`; the GM score
  and combo adds; the balloon start stat log; the row gadget checks of the config load.
- Client recovery: 7.2 command ids for `GalleryBalloonShootNotify`, `GalleryBalloonScoreNotify`,
  `GalleryFallCatchNotify`, `GalleryFallScoreNotify`, `GalleryFlowerCatchNotify`,
  `GalleryBulletHitNotify` and `GalleryBrokenFloorFallNotify` (base 642, 641, 648, 649, 650, 645,
  644; the 7.0 numbering maps them, v72 does not). Until then a 7.2 client gets only the info
  oneofs and the start notify's target.
- Tests: `param.rs` `a_param_map_skips_blanks_and_fails_on_a_malformed_entry`; `balloon.rs`
  `a_row_needs_scores_a_combo_window_and_a_ratio`,
  `a_hit_inside_the_window_takes_the_ratio_at_or_below_the_combo`,
  `a_negative_balloon_breaks_the_combo_and_the_score_floors_at_zero`,
  `a_combo_with_no_ratio_at_or_below_it_is_refused_after_counting`,
  `a_shot_tells_the_shooter_and_every_player_the_scores`,
  `a_shot_by_a_stranger_or_at_an_unknown_balloon_is_refused`; `fall.rs`
  `a_catch_scores_the_ball_and_a_landing_the_remaining_seconds`,
  `a_catch_after_landing_and_a_landing_outside_the_run_are_refused`,
  `catches_reach_the_catcher_and_scores_every_player`,
  `the_gallery_stops_once_every_player_in_its_scene_has_landed`; `flower.rs`
  `a_row_needs_a_target_and_parses_its_coefficients`,
  `the_target_scales_with_the_scene_player_count_and_rides_the_start_notify`,
  `a_catch_scores_for_everyone_and_floors_at_zero`,
  `reaching_the_target_stops_the_gallery_with_the_interrupt_flag`; `counts.rs`
  `a_bullet_hit_adds_to_the_players_count_and_tells_only_that_player`,
  `a_broken_floor_fall_counts_per_player_in_the_info`, `a_count_without_its_key_is_refused`.
  Notifies and stops are checked on the test world, as the other kinds.
- In-game, unticked on each module's entry: blocked on the common module bodies above.

### Stage A settle scores (agent, M8 sweep)

Read against official 3.4 `BalloonGallery::onStop`, `FallGallery::onStop`, `BaseGallery::start`
(`is_single_`), `GalleryBalloonReachScoreWatcher` and `GalleryFallReachScoreWatcher`. Replaces
the settle events part of the "Not built" line under "Stage A kinds". Official raises
`GalleryBalloonSettleEvent` and `GalleryFallSettleEvent` on the gallery owner alone, at every
stop (its interrupt flag is never set), with each gallery player's final score; the owner's
reach score watcher steps once when the gallery started outside co-op (`is_single`), the
gallery is `param[0]` and the owner's own score is at least `param[1]`. The Fleur Fair activity
those events also feed stays unbuilt (062).

```rust
// gallery/mod.rs
pub enum SettleDetail {
    None,
    LuminanceStone(LuminanceStoneChallengeGallerySettleInfo),
    Balloon(PlayerScores),
    Fall(PlayerScores),
}

/// Official `GalleryBalloonSettleEvent` and `GalleryFallSettleEvent`, for the owner's watchers.
pub struct PlayerScores {
    pub owner: Uid,
    /// Official `is_single_`: the world was single player when the gallery launched.
    pub single: bool,
    /// Every gallery player's final score, 0 for one who never scored.
    pub scores: BTreeMap<Uid, u32>,
}
```

- `Balloon` and `Fall` keep `single` from their `init`, which runs at the launch (the world's
  mode then, as the base's single prepare check reads it); their `settle_detail` fills
  `PlayerScores` from the gallery's owner and `players`. `SettleDetail::score` stays 0 for them,
  as there is no single score.
- The game seam's `seam/watcher.rs` takes a `GallerySettled` whose `uid` is the detail's owner
  (one report, though every online player gets the event) and, when `single`, reports
  `TRIGGER_GALLERY_BALLOON_REACH_SCORE` or `TRIGGER_GALLERY_FALL_REACH_SCORE` to that player
  with the gallery id and the owner's score: one step when `param[0]` is the gallery and the
  score is at least `param[1]` (an empty one reads 0). An owner missing from `scores` reports
  nothing, as official logs and returns. 7.2's watchers 1200311 to 1200334 (activity 2003, the
  Fleur Fair) name each balloon and fall gallery with three scores.
- Tests: `balloon.rs` `the_settle_scores_every_player_for_the_owner`, `fall.rs`
  `the_settle_scores_every_player_for_the_owner`; the seam's `watcher.rs`
  `only_the_single_owner_s_balloon_or_fall_score_reaches_its_watchers` and
  `a_reach_score_watcher_needs_its_gallery_and_at_least_its_score`; each against a `todo!()`
  first.
- In-game, unticked on the seam's index: waits on the Stage A blockers above.

### Coin collect result (M8)

Official 3.4 `CoinCollectGallery::onStart`, `updatePlayerScore`, `toClient` and `onStop`, and
`CoinCollectResultReachWatcher`. Replaces "score and settle ... not built" under the coin collect
kind; the activity's best record stays unbuilt (its abilities: the kind paragraph above).

```rust
/// Official `coin_total_num_`, `coin_collect_num_` and `last_collect_coin_cost_time_`.
#[derive(Component)] pub struct CoinCollect { pub level_id: u32, pub coin_total: u32,
    pub coin_collect: u32, /** seconds, as the script sends it */ pub last_collect_s: f32 }
/// Official `CoinCollectGalleryFinishEvent`, without its skill map (only the best record reads it).
pub struct CoinCollectResult { pub level_id: u32, pub coin_num: u32, pub time_ms: u32,
    pub coin_total: u32 }
pub enum SettleDetail { ..., CoinCollect(CoinCollectResult) }
// gallery/kinds.rs: every Lua number of the table, whole or not, by key.
pub struct ScoreUpdate { ..., pub floats: BTreeMap<String, f64> }
```

- `on_start`: the level is 017's `CoinCollectLevelRow` naming the gallery (official
  `getLevelIdByGalleryId`), 0 for none; `coin_total` its `totalBalloonsNum`.
- `update_score` (base: started galleries only): `coin_collect_num` as a whole number and
  `last_collect_coin_left_time` as any number; both present sets both, else neither; then the
  info notify (`mark_info`) either way, as official.
- `fill_info`: `SceneGalleryCoinCollectInfo { coin_collect_num, coin_total_num }`.
- `settle_detail`: `time_ms` is the row's `duration` in ms, on `LuaSuccess` the smaller of that and
  `1000 * last_collect_s`; level 0 settles `None`, as official raises nothing.
- The game seam reports `COIN_COLLECT_RESULT_REACH` to each settled player standing in the
  gallery's scene (official `Scene::findPlayer`): one step when the level is `param[0]`, the time
  at most `param[1]` and the coins at least `param[2]` (7.2 rows `["1", "120000", "20"]`).
- 053's binding fills `floats` with every number, so the script's `param2/1000` survives.
- Tests (`todo!()` first): the level and total at start, an update with and without both keys, the
  info, the settle time on success and on time up, level 0's `None`; the binding's float; 061's
  leaf; the seam's in-scene report and its step.

### Gallery groups (agent, FEA-280)

Official 3.4 `BaseGallery::init` registers the row's `groupId` list on a world scene before the
kind's init, revise level 1 unless `isDisableGroupDefaultReviseLevel`, and refuses the start when
that fails; `BaseGallery::clear` unregisters them with a forced unload. 7.2's balloon and fall
galleries keep their groups (133003788, 133001591 to 133001598 and the others) `dynamic_load`,
so without this a draft-started gallery runs with its control group never loaded.

- 017: `GalleryRow` gains `group_id` (`groupId`) and `is_disable_group_default_revise_level`.
- `launch` registers each listed group through 058's `register_dynamic_group` for the gallery's
  owner, a `BigWorld` scene only, and refuses with `FAIL` on an error; `remove`, which every stop
  and refused start ends in, unregisters them with `Unload::Now`. The transfer pre-register list
  (3.4's `transfer_pre_register_group_id_list`) has no named 7.2 field and is not built.
- The control group events load it on demand and the stop event runs before the unload, as the
  start and stop paragraphs above say.
- Tests: `a_world_gallery_registers_its_groups_until_it_stops`,
  `a_registered_control_group_beyond_the_owners_range_still_hears_the_start`,
  `the_control_group_hears_the_stop_before_it_unloads`; 017's gallery row test reads the two
  fields. In-game: FEA-280.

### Effigy challenge V2 kind (agent, M8 sweep)

Read against official 3.4 `EffigyChallengeV2Gallery` (`onStart`, `updatePlayerScore`, `toClient`,
`onStop`, `onPlayerEnter`, `onPlayerLeaveScene`, `addHostAbilityGroup`, `delHostAbilityGroup`,
`addTSkillTeamGlobalValue`) and `ActivityEffigyChallengeV2ExcelConfigMgr`. The kind reads 062's
`ActivityDungeon::EffigyV2` on the dungeon scene, so the game seam registers it
(`seam/effigy_v2.rs`), as it does the mist trial kind; this crate only opens `mark_info` and
`recipients` to it. 7.2's `HypostasisChallenge` common module starts it with
`SetPlayerStartGallery` in every V2 room and scores it with the four keys below.

```rust
// seam/effigy_v2.rs
/// Official `EffigyChallengeV2Gallery`'s fields, on the gallery from `init`.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
struct EffigyV2Gallery { difficulty: u32, host: Uid, skill_no: u32, t_use_time_limit: u32,
    t_remain_use_time: u32, killed_monster_cnt: u32, total_target_kill_cnt: u32,
    boss_violent_level: u32 }

/// Official `onStart`'s reads; `None` where official logs and returns.
fn start_values(tables: &EffigyTables, dungeon: DungeonId, context: &ActivityDungeon,
    gallery_id: u32, creator: Uid) -> Option<EffigyV2Gallery>;
impl EffigyV2Gallery {
    /// Official `updatePlayerScore` past its stage check.
    fn update(&mut self, update: &ScoreUpdate, host_in_scene: bool);
    /// Official `toClient`'s oneof.
    fn info(&self, start_s: u32, highest_difficulty: u32) -> SceneGalleryEffigyChallengeV2Info;
}
```

- `init` puts a zeroed `EffigyV2Gallery` on the gallery and accepts.
- `on_start`, official `onStart`: the scene's `DungeonScene` dungeon must be some level's normal
  or challenge dungeon (official `getLevelIdAccordingToDungeonId`) and the scene must hold
  `ActivityDungeon::EffigyV2`. Its difficulty picks the `EffigyChallengeV2DifficultyExcelConfigData`
  row (row 0 is the normal mode's; 017 keeps key 0 for this table), whose `skillUseTimeLimit`
  (7.2's scrambled `MIGOGNBFAFD`) sets both T counters. The host is the dungeon's creator. A
  normal dungeon's skill is the one its level pairs with the gallery id (`normalGalleryIdList`
  and `normalSkillIdList` index by index, official `getNormalSkillNo`), a challenge dungeon's the
  context's `skill_no`. With an `EffigyChallengeV2SkillExcelConfigData` row for that skill, the
  host's team entity in the scene gets the overall row's T skill key (7.2's scrambled
  `BMFGCNKNDGK`, `SGV_HypostasisChallenge_T_MaxTriggerCount`) set to the limit through 044's
  `set_server_global_value`, and the host gets the row's `abilityName` as a team ability group.
  Anything missing leaves the zeroed values and logs, as official.
- `update_score`: `total_kill_cnt` (nonzero) sets the target; `kill_monster_cnt` (nonzero) adds
  one kill whatever its value; `violent_level` sets the boss level, 0 included;
  `t_remain_use_time` is taken only while the host stands in the gallery's scene. Then the info
  notify is queued. A key absent, or not a `u32`, is skipped.
- `fill_info`: the five values; `scene_start_time` is the gallery's start (scene seconds) only on
  the highest difficulty (062's `v2_highest_difficulty`), else 0.
- `on_player_enter`: a uid not yet among the gallery's players joins them and queues the info;
  the host joining gets the T skill value and the team ability group again.
- The host leaving the gallery's scene while it runs loses the team ability group and the
  remaining T uses (0), and the info is queued (world-scene's `LeftScene`). When that leave
  empties the room, 039 despawns it before the queued `LeftScene` runs and world-play's own hook
  drops the galleries with no stop, so a `despawning` hook inserted ahead of world-play's takes
  the group off a host who was in the room or on its way out.
- `on_stop`: the host's team ability group comes off when the host is in the scene. On
  `StopReason::LuaSuccess` (official `GALLERY_STOP_LUA_INTERRUPT_SUCCESS`, 3) each gallery player
  in the scene raises official `GalleryEffigyChallengeV2SettleEvent`: 062's
  `effigy_v2::room_finished` with the scene's dungeon and the context's difficulty.
- Not built: official `onStop`'s best cost time on the highest difficulty and its settle info
  list in the dungeon context, read only by 062's unbuilt `onDungeonSettle`; the stat logs.
- Client recovery: 7.2's `SceneGalleryEffigyChallengeV2Info` (gallery info oneof 1127) maps no
  field, so the 7.2 client gets the oneof empty until 009 maps its five fields
  (`scene_start_time`, `total_target_kill_cnt`, `boss_violent_level`, `t_remain_use_time`,
  `killed_monster_cnt`).
- Tests (`seam/effigy_v2.rs`, pure, on table rows):
  `the_start_reads_the_difficulty_rows_t_limit_and_hosts_the_dungeon_creator`,
  `a_normal_room_takes_its_gallerys_skill_and_a_challenge_room_the_picked_one`,
  `the_start_reads_nothing_off_a_v2_dungeon_or_without_its_context`,
  `scores_set_targets_count_kills_one_by_one_and_take_t_uses_from_the_host_only`,
  `only_the_highest_difficulty_shows_its_start_time`. The ability group, global value, enter,
  leave and settle calls are wiring; their in-game check is on the seam index.

### Bounce conjuring kind (build-first sprint)

Official `BounceConjuringGallery` without its match punish (FEA-281). `BounceConjuring` on the
gallery entity holds each scorer's `BounceConjuringPlayer` (score, destroyed machines, damage,
normal, perfect and fever hits, caught gadget counts).

- `update_score`: the context's uid, else the table's `uid`, must be a gallery player in its
  scene, else `FAIL`. Keys `add_score`, `add_destroyed_machine_count`, `add_damage` (a positive
  float), `add_normal_hit_count`, `add_perfect_hit_count`, `add_fever_count` add to that player;
  `catch_gadget_id` counts one catch of that gadget. The info is marked, and a score, normal or
  perfect hit sends `GalleryBounceConjuringHitNotify` (gallery, added score, perfect) to the
  scorer; 7.2 has no command for it, so it is dropped there.
- Info: `bounce_conjuring_info` with the totals of score and destroyed machines.
- Settle: `SettleDetail::BounceConjuring` with both totals and every gallery player's record, a
  default one for a player who never scored, whatever the stop reason; its score is the total.
  062 keeps the chapter best and the game seam reports `BOUNCE_CONJURING_SCORE`.
- Official `onPlayerLeaveScene`'s `matchPunish` of a co-op leaver (071's match id): built as
  `force_quit_match` here, banned through 071's `punish::force_quit` from the game seam's
  `bounce_conjuring.rs` scene leave hook.

### Gadget plays (agent, WLD-202, build-first sprint)

Official 3.4 `GadgetPlayComp` with its only play, `GadgetCruciblePlay` (play type 1), in
world-gadget's `play.rs` (048 lists the component; it lives with the gadgets, not this crate).

- `open-shen-lua` reads a group gadget's `crucible_config = { duration, start_cd,
  progress_stage, mp_play_id }` as `CrucibleConfig`, only with a non-empty `progress_stage`
  (official `EntityMgr::addGadgetComp`). A malformed one logs a warning and the gadget gets no
  play; the group still loads.
- `GadgetPlay::from_config` is official `initCrucible`: a nonzero duration and two or more stages
  starting at 0, else no play (official fails the gadget's creation; the gadget still spawns
  here, with a warning). The appear carries `play_info` (`GadgetPlayInfo` with the crucible
  info, `prepare_end_time` from the open mp play).
- `start`: refused while started, and without the scene owner's open mp play of the config's
  id (official `checkBattleStart`, through `MpPlayRead`, which the game seam installs over 071's
  mp play records, FEA-380: the world owner's open play, `prepare_end_time` 0 while no mp play
  prepares). Then the
  countdown timer (`start_cd`), the stop timer (`start_cd + duration`), `start_time`, progress
  0, `GadgetPlayStartNotify` to the viewers and `EVENT_GADGET_PLAY_START`.
- The countdown's end raises `EVENT_GADGET_PLAY_START_CD`; the stop timer stops as a loss.
- `add_progress` (started only): up to the last stage, which wins; a negative amount takes
  progress away down to 0, and `AddGadgetPlayProgress` refuses a zero amount first, as official.
  A stage change emits `GadgetPlayStageChanged`, which script-world-gadget runs as the
  controller's `OnPlayStageChange(context, old, cur, final)` after the calling script returns
  (official runs it inline); then `GadgetPlayDataNotify`. On a win the handler so runs after the
  stop has reset the play, where official runs it at the last stage before stopping; running it
  inline needs a nested controller call from the binding, not built.
- Stop (`StopGadgetPlay`, the stop timer, a win, the gadget leaving the scene): cost time since
  the countdown's end (the whole duration inside it), `GadgetPlayStopNotify` with each world
  player's uid, then progress, start time, timers and uid values reset and
  `EVENT_GADGET_PLAY_STOP` with `param3` the win.
- Every play event carries the play type, the gadget's config id as `param2` and
  `source_name`, and the gadget as source.
- Uid values (`Get`/`SetGadgetPlayUidValue`) work on a stopped play too, refused past the int32
  range; `GadgetPlayUidOp` tells the viewers `GadgetPlayUidOpNotify` (an empty uid list is -1).

The start and stop reach the scene owner's mp play through `MpPlayBattleHooks` (official
`GadgetCruciblePlay::onBattleStart` and `onBattleStop`, 071's "Mp play battle", FEA-386): the
start marks its battle started, the stop settles it with the outcome, cost time, team score
and element scores, after `scored` has fed the battle's watchers and named each title (071's
"Mp play battle" has the rules). Halfway joins and leaves and the stop out of multiplayer are
071's too (official `onWorldPlayerChangeEvent` and `onWorldMpModeChangeEvent`, FEA-386). Not
built: its uid infos carry no nickname or picture (world-gadget has no player profile). The
per-gadget configs are server data (079 "Gadget play configs"). `GadgetPlayInfo` and
`GadgetCrucibleInfo` keep their shared numbers in 7.2 (009 12-01), so `play_info` goes out on the
base schema unchanged.

### Instable spray buff gacha (build-first sprint, WLD-343)

Official 3.4 `InstableSprayGallery::doBuffGacha`, `doBuffGachaInternal` and
`ActivityInstableSprayExcelConfigMgr::getGachaStageByGalleryTime`.

```rust
// gallery/instable_spray.rs
#[derive(Component)] pub struct InstableSprayBuffs(pub Vec<u32>);   // official buff_id_vec_
pub fn do_buff_gacha(world: &mut World, gallery: Entity) -> Option<Vec<u32>>;
// 017: ActivityTables::instable_spray_levels (InstableSprayLevelRow, the 7.2 excel) and
// instable_spray_gacha (InstableSprayGachaRow, the pack's Server/InstableSprayGacha.json)
```

- The gacha stage is the first stage from 1 whose `stage_end_time` the gallery's seconds since
  its start have not passed; past the last, or with a gap in the numbering, it is 0 and the roll
  fails. Before the start the start time reads 0, as official's `start_time_`.
- The roll: the stage's `buff_count_weight_list` picks slot `n` for `n + 1` buffs; each buff of
  the last roll that the level lists weighs `(100 - weight_down_percent)` percent, truncated;
  then that many buffs are drawn without repeats (a drawn buff's weight drops to 0). Any failed
  pick (every weight 0, a slot past the buff list) answers `None` and keeps the last roll, as
  official's -1. A success replaces `InstableSprayBuffs`.
- The level is the `InstableSprayLevelExcelConfigData` row whose `galleryId` is the gallery's
  (each 7.2 level has its own gallery). Official reads it from the dungeon context's stage and
  round (`updateCacheParams`), which 062 does not keep; the context's score ratio and the
  gallery's score, ability groups and level notifies are not built here.
- `weight_down_percent` is official 3.4's overall row (50); the 7.2 overall excel has no such
  column (079#instable-spray-buff-gacha).
- Tests (`instable_spray.rs`): `the_stage_is_the_first_whose_end_is_not_past_and_none_after_the_last`,
  `a_roll_draws_the_weighed_count_of_distinct_level_buffs`,
  `a_roll_fails_without_a_count_weight_or_with_more_buffs_than_weights`,
  `the_last_rolls_buffs_weigh_half_as_much_next_time`,
  `a_previous_buff_outside_the_level_is_ignored`. In-game: WLD-343.

### Scene play battle joins (agent, WLD-413, build-first sprint)

Official 3.4 `BaseScenePlayBattle::onBattlePrepare`, `onWorldPlayerChangeEvent`, `onPlayerJoin`,
`onPlayerExit`, `onBattleClear` and `fireSettleResultEvent`, with `MpPlayExcelConfigMgr`'s
`rewriteWatcherConfig`, `rewriteMpPlayGroupConfig`, `getBattleWatcherIdByMpPlayId` and
`findAbilityGroupVecByPlayId`.

```rust
// scene_play.rs
pub struct ScenePlayBattle { /* ... */ pub joined: BTreeSet<Uid> }  // official join_player_map_
#[derive(Resource, Clone, Copy)]
pub struct BattleWatchers {                    // the game seam's, no-ops until installed
    pub join: fn(&mut World, Uid, u32),        // the play's watchers, each held deleted first
    pub exit: fn(&mut World, Uid, u32),        // delWatcher, no notify
}
// stop queues the clear (ClearQueued) behind ScenePlayBattleSettled, so the seam's settle
// handler feeds the settle and reads the finished watchers before the clear's exits.
// 017: DungeonTables::mp_play_ability_groups (MpPlayAbilityGroupRow) and mp_play_watchers
// (MpPlayWatcherRow); MpPlayGroupRow::ability_group_list; mp_play_ability_groups_of(play_id)
// and mp_play_watchers_of(play_id).
pub(crate) fn on_avatar_died(world: &mut World, event: &AvatarDied);  // onWorldAvatarDieEvent
```

- **Join.** The prepare joins every world player after its info broadcast. From the prepare to
  the stop a player entering the world (`PlayerPhase::Spawned`) joins too, except that a direct
  battle is interrupted at once when the world then holds more than one player; before the
  prepare only the 5 s count looks, and a stopped battle whose clear is queued joins nobody. A
  join runs the seam's watcher hook, then the play's ability groups, then records the uid.
- **Exit.** A player leaving the world (`PlayerPhase::Leaving`) exits every battle from the
  prepare until its clear runs, a queued clear included. A direct battle is interrupted first
  when more than one player stays, as official counts the world after the leaver is gone; the
  leaver then exits if the interrupt's clear has not run yet. The clear exits every joined
  player before its reset. An exit drops the uid's values, runs the
  seam's exit hook and takes the groups off.
- **Ability groups.** Every entry row of the play lists `abilityGroupList` indices into
  `MpPlayAbilityGroupExcelConfigData`; a row with no name is skipped, one with an avatar goes on
  that avatar (world-ability's `attach_avatar_ability_groups`), one without on every avatar
  (`attach_ability_groups`, `Avatars`). 7.2 strips the names, a server-only column; the pack
  seeds `abilityGroupName` from official 3.4's rows, which fill all ten (018).
- **Watchers.** The seam's join hook takes the play's `MpPlayWatcherConfigData` rows that are not
  disused (official `findWatcherConfig` skips the disused map), highest `priority` first, ties by
  id: a held one is removed with its change notify and any dormant save dropped, then each is
  added as a `MpPlay` watcher with its notify. The exit hook deletes them without a notify.
- **Settle.** As official `onBattleStop`, the seam's handler of `ScenePlayBattleSettled` first
  feeds the settle to every settled player, which steps `MP_PLAY_GROUP_STATISTIC`, then on a win
  reads each player's finished play watchers (`fireSettleResultEvent`'s set) and feeds the
  result with them to `REACH_MP_PLAY_RECORD`. The clear's exits run after, as it queues behind.
- **Statistics: not built, on purpose.** Official `onBattleInit` turns the play's
  `MpPlayStatisticConfigData` rows into kill and damage targets, `onMonsterHurt` and
  `onMonsterDie` count them per player and `calcPlayerBattleStat` folds them into
  `player_battle_stat_map_` at the stop. Nothing in 3.4 reads that map: it is written there and
  cleared in `onBattleClear`, and `fillPlayerBattleSettleInfo` never sets the settle player
  info's `statistic_id` or `param`. The table changes nothing a client sees, so it is not loaded.
- **Settle player info.** Official fills `settle_player_info_list` only for a play whose
  `MpPlayMatchExcelConfigData` row has a `seriesId` (7.2: winter camp's 10901), from the
  exhibition comp's settle cards (`getSettleCardVec`), and clears the series' replaceable values
  at the join. 062's exhibitions have neither, so neither is built here.
- **Single world.** Official `onWorldMpModeChangeEvent`, observed from the init to the clear:
  the world turning single (033's `quit_now`, after the last guest has gone) interrupts each
  running battle, whatever its kind; a world still multiplayer keeps it. `on_quit_mp_mode` reads
  the world's mode first, as official `isInMpMode`, and `interrupt` refuses a battle in None or
  Stop, as official. It runs before the gallery stop, as official `setIsInMpMode` raises the
  event before `SceneGalleryComp::onQuitMpMode`.
- **All avatars dead.** Official `onWorldAvatarDieEvent`, observed from the init to the clear: a
  world player's avatar dying with the rest of that player's team dead (`AvatarDied::team_wiped`,
  official `Avatar::onDie`'s `isAllAvatarDead`, so a wipe of several avatars raises it once), in
  any scene of the world,
  raises `EVENT_SCENE_MP_PLAY_ALL_AVATAR_DIE` on each battle in Init to Start, to the entry's
  notify groups: `param1` the play type, `param2` the play id, `uid` the dead player (every other
  battle event carries the owner). The battle itself goes on: failing it is the script's
  (Oceanid's `action_any_player_die` fails it once every scene player is dead or off the board).
- The play team entity a halfway join creates is under "Scene play battle team entity, born
  moves and rewards"; its reward goes to every world player at the win, a halfway joiner
  included, and none to a leaver (official `tryGrantReward` walks the world's players).
- Tests (`scene_play.rs`):
  `the_prepare_joins_the_world_s_players_to_the_play_s_watchers_and_named_ability_groups`,
  `a_player_entering_after_the_prepare_joins_and_one_leaving_exits_with_its_uid_values`,
  `a_player_entering_before_the_prepare_is_joined_by_the_prepare_alone`,
  `a_stop_outside_lua_queues_the_clear_behind_the_settle`,
  `a_player_leaving_while_the_clear_is_queued_still_exits`,
  `a_leave_interrupts_a_direct_battle_only_while_two_players_stay`,
  `a_leave_from_a_direct_battle_of_two_exits_without_an_interrupt`,
  `a_direct_battle_is_interrupted_as_a_second_player_enters_the_world`,
  `a_world_turning_single_interrupts_a_running_battle_and_a_multiplayer_one_keeps_it`,
  `a_world_turning_single_leaves_a_cleared_battle_alone`,
  `a_world_turning_single_leaves_a_stopped_battle_to_its_clear`,
  `a_wiped_team_tells_a_battle_s_groups_from_the_init_with_the_dead_player_s_uid`,
  `a_wiped_team_leaves_a_started_battle_running_for_its_groups_to_decide`,
  `a_wiped_team_tells_a_stopped_battle_nothing`,
  `a_death_before_the_team_s_last_tells_a_battle_nothing`; resources
  `an_mp_play_takes_the_ability_groups_every_entry_of_it_lists`,
  `an_mp_play_s_watchers_skip_disused_rows_and_run_highest_priority_first` and the row parse
  tests; game `a_joiner_takes_the_play_s_watchers_afresh_and_its_finished_ones_are_read`,
  `a_gm_win_outside_lua_settles_the_statistic_watcher_before_reading_the_finished_ones`.
  In-game: WLD-413.

### Scene play battle team entity, born moves and rewards (agent, WLD-420, build-first sprint)

Official 3.4 `BaseScenePlayBattle::createPlayTeamEntity`, `onBattlePrestart`, `onPlayerJoin`,
`onBattleClear`, `onBattleInit`'s `transferPlayersToBornPos`, `onPlayerCountTimer`,
`forcePlayerBackBornPos`, `interruptBattle` and `tryGrantReward`, with `Scene::addPlayTeamEntity`,
`notifyPlayTeamEntity`, `notifyAllPlayTeamEntity`, `delPlayTeamEntity` and `PlayTeamEntity`;
the reborn point is `BaseScenePlayBattle::findRebornPosRot` with
`PlayerScenePlayComp::findNearestRebornPosRot`, as `findRebornPositionRotation` asks it.

```rust
// world-scene team/entities.rs
#[derive(Component)] pub struct PlayTeamEntity { pub owner: Uid, pub gadget: GadgetId }
pub fn spawn_play_team_entity(world, scene, owner, gadget) -> Result<Entity, SceneError>;
pub fn play_team_entities(world, scene) -> Vec<Entity>;          // by entity id
pub fn play_team_entity_info(world, entity) -> Option<PlayTeamEntityInfo>;
// world-ability grant.rs
pub fn init_play_team_abilities(world, entity, gadget_id);       // the config's `abilities`
// world-play scene_play.rs
pub struct ScenePlayBattle { /* ... */ pub team_entities: BTreeMap<Uid, Entity> }
#[derive(Resource)] pub struct BattleRewards { pub grant: fn(&mut World, Uid, u32, DropId)
    -> Option<Vec<ItemCount>> }             // the seam's: uid, play id, drop; None by default
// feature-match play.rs, saved as `PlayRecordBin` field 8
pub struct PlayRecord { /* ... */ pub source_schedule: u32 }
pub fn direct_rewards(row: &MpPlayGroupRow, levels: &[(Uid, u32)]) -> Vec<(Uid, DropId)>;
pub fn born_movers(forced: bool, players: &[(Uid, Option<f32>)]) -> Vec<Uid>;
pub fn force_back_to_born(world, scene, play_id, player) -> Result<(), PlayError>;
fn refresh_reborn(world, scene);           // at the prepare, the stop and the clear
// world-scene enter/points.rs, read by revive_destination
#[derive(Component)] pub struct NearestReborn(pub Vec<(Vec3, Vec3)>);   // on the scene
```

- **Team entity.** With a non-zero team gadget (`SetScenePlayBattlePlayTeamEntityGadgetId`) the
  prestart gives each player of the scene its play team entity before the state change, and a
  player entering the world while the battle is in Prestart or Start gets one before its join. A
  player whose entity is alive keeps it. The entity is entity category 12, never in anyone's
  view, its authority the player's peer, and holds its gadget's config `abilities` alone (no
  move list, as `PlayTeamEntity::initAbility`). `SyncScenePlayTeamEntityNotify` (the new
  entities, nothing for none) goes to every player of the scene; the scene entry's burst carries
  every play team entity of the scene to every player of it (official `notifyAllPlayTeamEntity`
  in `playerEnter`). An entity outlives its player's scene changes (it is not `PlayerOwned`); a
  player leaving the world has its own despawned with a `DelScenePlayTeamEntityNotify` to the
  scene (official `onPlayerLeaveWorld`), and the clear despawns the rest, each with its own.
- **Init.** A battle enabled in a world not in co-op mode turns it to co-op (`setIsInMpMode`, the
  world's `WorldDataNotify`) and moves every world player to the born point; in co-op only the
  players whose current avatar is not within 80 m of the centre move (`born_movers`). A player
  offline or already entering a scene stays, as at the pull back. Official fails the init on a
  missing born point; here the battle still runs and nobody moves.
- **Pull back.** Past the init, the 5 s count moves each player outside the area that is not
  entering a scene, is connected and has a current avatar to the born point.
  `ScenePlayOutofRegionNotify` (7539 in 7.2) does the same for its sender from the prepare on
  (`forcePlayerBackBornPos`), routed as official: an open mp play of that id first (its pull back
  is not built), else the world owner's open scene play.
- **Safe point.** Every interrupt, after its stop or clear, puts the owner's location in the
  battle's scene at the entry's safe point when it has one (`Scene::setPlayerLocation`, by uid
  whatever scene the owner is in), so a logout interrupt saves the owner there. An owner in
  another scene has it saved where official's `getMyPrevSceneInfo` reads it: its domain quit
  (`ReturnPoint`) and its relogin (`SavedPresence.prev_*`) go back to the safe point. Any move
  after it overwrites it, as official.
- **Rewards.** A win's result carries, for each world player in uid order, its direct-to-bag
  reward: an entry with `isDirectToBag` rolls the drop of the column at the player's world level
  (none past the columns, as `findMpPlayRewardConfig`), adds it to the bag with
  `ACTION_REASON_MP_PLAY_TAKE_REWARD`, each line cut to its stack limit
  (`addItemBatchWithStackLimit`, whose add never fails), and names the player and the cut lines
  in `settle_reward_info_list`; a refused roll names nobody. The drop limit is the source
  schedule's (`getGeneralRewardItemLimitType`): the schedule of the activity whose exec
  activated the play, saved on its record as `PlayRecord::source_schedule` (official
  `ScenePlaySourceBin.param`), its activity read from the calendar; none for a play the GM
  opened.
- **GM.** `sceneplay battle <id> win` and `lose` need a running battle (Init to Start), so a
  repeat cannot grant the reward again; official GM stops with no state check.
- **Reborn.** Official `findRebornPositionRotation`, past the last valid position, asks the
  scene owner's scene plays before the scene's gallery: each open play's battle in Prepare,
  Ready, Prestart or Start offers its entry's reborn point (`rebornGroupId`'s script point
  `rebornConfigId`) when it runs in the player's scene, and the one nearest the player's
  position wins (a tie keeps the first, play id order here). The battles sit on the owner's main
  world scene, so the scene holds the candidates: `refresh_reborn` writes them to 041's
  `NearestReborn` on that scene after the prepare, the stop and the clear, and removes it when no
  battle offers one. `revive_destination` reads it after the no-hurt last valid position and
  before the `AfterLastValid` override. Every player reviving in the scene takes it, joined or
  not, as official; a player who left the world is no longer in it. The mp play's reborn point,
  asked before the scene play's, is not built.
- Tests: world-play
  `direct_rewards_take_each_player_s_world_level_column_and_skip_one_past_the_columns`,
  `a_win_grants_each_world_player_its_own_column_into_the_result_and_a_loss_grants_nothing`,
  `a_prestart_gives_each_scene_player_a_play_team_entity_that_the_clear_deletes`,
  `a_player_entering_after_the_prestart_gets_its_own_play_team_entity`,
  `a_domain_trip_mid_battle_keeps_the_play_team_entity_and_deletes_nothing`,
  `a_world_leave_deletes_the_leaver_s_play_team_entity_and_the_clear_the_rest`,
  `a_prestart_without_a_team_gadget_creates_no_play_team_entity`,
  `born_movers_are_everyone_when_forced_else_those_eighty_metres_out_or_away`,
  `a_single_player_enable_turns_the_world_to_co_op_and_moves_the_owner_to_the_born_point`,
  `a_forced_born_move_skips_a_disconnected_player`,
  `an_owner_in_a_domain_at_the_interrupt_leaves_it_for_the_safe_point`,
  `a_battle_s_reborn_point_holds_from_the_prepare_until_the_stop`,
  `an_interrupt_in_the_prepare_takes_the_reborn_point_with_the_clear`; world-scene
  `a_scene_play_reborn_point_comes_after_the_last_valid_position_and_before_an_after_one`,
  `of_two_equally_near_scene_play_reborn_points_the_first_listed_wins`; world-ability
  `a_play_team_entity_gets_its_gadget_config_alone_whatever_the_move`; game
  `a_gm_win_needs_a_running_battle_so_a_second_one_is_refused`,
  `a_battle_reward_is_cut_to_the_stack_and_counted_under_the_source_schedule_s_limit`. The pull back,
  the out of region notify and the client side of each are in-game checks (WLD-420).

### Table readers: co-op prepare and multistage unload holds (build-first sprint, WLD-418, WLD-419)

Official 3.4 `BaseGallery::start` and `Group::canUnload`'s `isCanUnloadByMultistage` with
`SceneMultistagePlayComp::isPlayCanUnloadMainGroup`.

```rust
// open-shen-resources: GalleryRow::is_enable_mp_prepare, mp_prepare_secs (`mpPrepareTime`);
// DungeonTables::multistages: Vec<MultistageRow { play_type, is_main_group_can_unload }>
// gallery/mod.rs: begin() picks the single prepare alone, the co-op prepare in co-op
// multistage/mod.rs
impl MultistageKind { pub const fn type_name(self) -> &'static str; }
pub(crate) fn holds_group(world: &World, group: Entity) -> bool;   // into GroupLoadHooks
fn kind_holds(rows: &[MultistageRow], kind: MultistageKind) -> bool;
// open-shen-world-group: GroupLoadHooks::unload_holds: Vec<fn(&World, Entity) -> bool>
```

- A co-op gallery start (`is_single_` false) prepares for the row's `mpPrepareTime` when
  `isEnableMpPrepare` is set, as a lone start does with the single prepare; a zero time refuses
  the start, official `preStart`'s refusal. 7.2's `isEnableMpPrepare` is official 3.4's co-op
  prepare flag: every 7.2 row with it carries an `mpPrepareTime`, and official 3.4's gallery
  sheet sets that flag on the same ids. The earlier reading of it as the input-in-prepare flag
  is dropped.
- A group a live multistage play is keyed under stays loaded when the unload pass finds it out of
  range, unless the play type's `MultistageExcelConfigData` row lets the main group unload. A
  type without a row holds (official answers false for a missing row); a play no longer live lets
  go (official answers true for a missing play). Every official 3.4 row says no, and 7.2 writes
  no key for that column, so every built kind holds. The pass skips a held group without counting
  it against its cap and tries again on the next pass.
- 7.2 scrambles the multistage keys; the type reads under `ICLHINBKGMK` by value shape against
  3.4's `stageType`.
- Not built: official `canUnload`'s other legs (an active group, a registered logic function,
  script timers), as before.
- Tests: world-play `a_co_op_start_prepares_for_the_rows_co_op_time`,
  `a_lone_start_skips_the_co_op_prepare`, `a_co_op_prepare_without_a_time_refuses_the_start`,
  `a_live_play_holds_its_group_until_it_is_dropped`,
  `only_a_row_that_lets_the_main_group_unload_releases_its_type`; world-group
  `a_held_group_stays_loaded_out_of_range_until_the_hold_goes`; resources
  `a_gallery_row_reads_its_co_op_prepare`, `a_7_2_row_reads_its_play_type_under_the_scrambled_key`.
  In-game: WLD-418, WLD-419.

### Errors

```rust
#[derive(Debug, thiserror::Error)]
pub enum PlayError {
    #[error("gallery {0:?} is not in the pack")]
    UnknownGallery(GalleryId),
    #[error("gallery {id:?} refused: {code:?}")]
    GalleryRefused { id: GalleryId, code: Retcode },
    #[error("entity is not a seal gadget")]
    NotASeal,
    #[error("a seal battle is already running on this gadget")]
    SealBusy,
    #[error("player {0:?} is not in this world")]
    NotInWorld(Uid),
    #[error("a multistage play needs at least one uid")]
    NoMultistagePlayers,
    #[error("group {group:?} already runs multistage play {play_index}")]
    MultistageExists { group: GroupId, play_index: u32 },
    #[error("multistage play type {0} is not built")]
    MultistageKind(u32),
    #[error("multistage play refused: {0}")]
    MultistageRefused(&'static str),
    #[error("the multistage play has no setter for {0}")]
    NoPlayValueSetter(String),
}
impl PlayError { pub fn retcode(&self) -> Retcode; }
```

`UnknownGallery` answers `FAIL` (official `-1`), `GalleryRefused` its code, the seal errors and
the five multistage errors `FAIL`.

## Persistence

None. Every play is runtime state of a scene; a world task that stops ends its plays without a
settle, so nothing is granted and the player side sees no `GallerySettled`, as with a disconnect
mid-play on the official server. Home gallery records are 052's.

## Events and intents

Published (mechanism 1): `GalleryStarted { scene, gallery, gallery_id, owner, players }`,
`GallerySettled { scene, gallery, gallery_id, uid, result: GalleryResult }` (032 named
`{ gallery_id, uid, result }`; `scene` added here, and `gallery`, the run's entity, so 053 tells
one run's held exhibition writes from the next; a settle's entity is despawned by then),
`SealBattleEnded { uid, scene_id, group_id, config_id, win }` (one, to the starter, as official
`SealBattleEndEvent`), `CharAmusementEnded { uid, stage_id, success, cost_time_s }` (one per
scene player at a char amusement play's end, for 062's `onMultistagePlayEnd`).
`MultistageEnded` comes with the multistage task. 032 routes them to 062.

Consumed, same side: `EnteredScene` (the kinds' `on_player_enter`), `LeftScene`, `MonsterDied`
(kill-monster seals), `AvatarDied` (the kinds' `on_avatar_died`, a lone starter's seal loss, a
scene play battle's all-avatar-die event).
No `DungeonSettled` stop: official has none.

Through the seam: `StartGallery { uid, gallery_id }` (062 intent) runs `gallery::start` in the
player's current scene.

## Packets

Handled: `InterruptGalleryReq`, `GetAllSceneGalleryInfoReq` (the running galleries of the
player's scene that hold the player); 7.2 sends them on 29535 and 346 (009).
`BackRebornGalleryReq` (base 1878, 7.2 2858) is handled as a notify, its reply having no command. `MultistagePlayFinishStageReq` (7.2 4366, answered on 2817) raises
the group's end stage request event, as designed under the multistage base; the kinds' own
requests come with their tasks.

Sent: `GalleryInitNotify`, `GalleryPreStartNotify`, `GalleryStartNotify`,
`GalleryStopNotify`, `SceneGalleryInfoNotify`, `SealBattleBeginNotify`,
`SealBattleProgressNotify`, `SealBattleEndNotify`. Later tasks add `GalleryWillStartCountdownNotify`, the kinds' notifies and
the multistage notifies.

Orderings: start sends `GalleryStartNotify` before the Lua `GalleryStart` triggers' effects
(group suite changes follow in the same batch); stop sends `GalleryStopNotify` before the Lua
stop triggers' effects and before the seam's activity notifies; a client interrupt's
`InterruptGalleryRsp` comes last.

## Data

- `GalleryExcelConfigData` (rows, type, scene, duration, prepare times, abilities, revive
  point): present, 1,649 rows; 11 fields still obfuscated.
- `MultistageExcelConfigData` (multistage kinds): 4 rows, its type read under its scrambled key
  by value shape; feeds the unload hold (WLD-419).
- `TowerDefense*ExcelConfigData` (tower defense): present, activity-era, not read (stub-only).
- Kind tables (`SalvageChallengeDataExcelConfigData`, `SorushTrial*GalleryExcelConfigData`, ...):
  checked when the kind is written.

Group scripts that drive plays are the 7.1-era Lua set; plays whose common modules are stubs are
blocked on data.

## Tests

Unit tests:

- `gallery/progress.rs`: `thresholds_must_start_at_zero_and_hold_two_entries`,
  `adding_score_reports_the_stage_it_reaches`, `the_last_threshold_is_full_not_another_stage`,
  `score_never_goes_below_zero`, `setting_the_same_value_changes_nothing`,
  `a_no_degrade_score_keeps_the_stage_it_reached`, `a_degrade_score_drops_back_a_stage`.
- `gallery/kinds.rs`: `type_names_map_to_their_kinds_and_a_newer_one_to_unknown`.
- `gallery/mod.rs` (world tests with stub groups):
  `a_gallery_starts_for_every_scene_player_and_tells_its_control_group`,
  `a_gallery_cannot_start_twice_in_one_scene`, `a_player_in_one_gallery_cannot_join_another`,
  `a_gallery_in_the_wrong_scene_is_refused`, `prestart_moves_to_started_when_its_timer_fires`,
  `a_co_op_start_does_not_prepare`, `the_duration_timer_stops_it_as_time_up`,
  `stop_is_idempotent`, `the_stop_event_carries_the_callers_interrupt_flag_whatever_the_reason`,
  `reason_zero_is_none_and_codes_past_the_enum_are_refused`,
  `stopping_emits_one_settled_event_per_player`, `the_owner_leaving_the_scene_stops_the_gallery`,
  `a_guest_leaving_the_scene_only_raises_the_leave_event`,
  `quitting_multiplayer_stops_every_gallery_of_the_host_scene_as_interrupted`,
  `a_type_without_a_kind_module_runs_on_the_base`,
  `a_started_gallery_with_a_revive_point_sets_an_after_last_valid_override`,
  `a_preparing_gallery_already_sets_its_revive_point`, `stop_removes_the_revive_override`,
  `progress_events_reach_the_control_group_and_coalesce_the_info_notify`,
  `a_second_progress_with_the_same_key_is_refused`,
  `a_home_gallery_starts_for_the_given_players_with_the_given_owner`,
  `a_home_gallery_is_refused_outside_a_home_or_beside_a_running_gallery`,
  `a_kind_that_cannot_start_refuses_the_start`,
  `a_player_entering_the_scene_reaches_its_running_galleries_kinds`.
- `gallery/luminance.rs`: `a_row_needs_three_params_to_init`, `kills_and_mud_score_by_the_row`,
  `a_score_update_fills_the_info_and_a_time_up_settles_it`,
  `a_team_wipe_stops_it_as_avatar_die_without_the_interrupt_flag`,
  `a_team_wipe_during_the_prepare_stops_it_too`,
  `a_score_for_a_player_outside_the_gallery_is_refused`.
- `gallery/mod.rs`, uid sets: `a_gallery_started_for_a_uid_set_holds_only_those_players`,
  `a_uid_set_start_is_refused_when_one_uid_plays_another_gallery`.
- `gallery/handball.rs`: `a_ball_set_on_a_running_handball_gallery_fills_its_info`,
  `a_ball_is_refused_on_another_kind`, `a_handball_gallery_sends_no_ball_before_one_is_set`,
  `a_ball_is_refused_on_a_stopped_handball_gallery`.
- `handlers.rs`: `interrupt_stops_a_single_player_gallery_before_answering`,
  `interrupt_is_refused_for_a_gallery_not_running`, `interrupt_is_refused_when_the_row_forbids_it`,
  `interrupt_is_refused_in_co_op`, `interrupt_ignores_a_uid_absent_at_the_start`,
  `all_scene_gallery_info_lists_the_requesters_running_galleries`.
- `seal.rs`: `a_kill_monster_seal_counts_kills_of_its_group_only`,
  `a_seal_battle_is_lost_when_time_runs_out`,
  `a_kill_monster_seal_is_lost_the_first_second_nobody_stands_inside`,
  `keep_alive_gains_only_while_staying_inside`,
  `keep_alive_fails_once_it_sat_at_zero_for_the_fail_time`,
  `the_starter_leaving_the_scene_loses_the_battle`,
  `a_seal_battle_is_lost_at_once_when_its_gadget_despawns`,
  `a_seal_leaving_the_scene_ends_its_battle_for_its_viewers_before_the_disappear`,
  `a_second_battle_on_one_seal_is_refused`, `a_non_seal_entity_is_refused`,
  `an_energy_charge_seal_charges_by_kill_score_else_its_default_from_its_group_only`,
  `a_kill_worth_no_charge_leaves_an_energy_charge_seal_as_it_was`,
  `an_energy_charge_seal_charges_while_someone_stays_inside_and_declines_while_nobody_is`,
  `an_energy_charge_seal_is_won_once_charged_to_its_max_energy`,
  `a_dead_avatar_in_the_ring_leaves_an_energy_charge_seal`,
  `an_energy_charge_seal_is_lost_past_its_battle_time`,
  `an_energy_charge_seal_is_lost_with_its_starter_50_m_away`,
  `a_starter_bound_50_m_away_is_out_of_an_energy_charge_seals_reach`.
- `tests/pack.rs` (gated on `OPEN_SHEN_TEST_PACK`): `every_gallery_type_in_the_pack_maps_to_a_kind`,
  `the_luminance_stone_row_parses_its_scores`.
- The ability group, back-reborn and multistage tests come with their tasks.

In-game checks live in `docs/CATALOGUE.md` (6.1 Galleries and 6.4 Seal battles) under the
feature each proves:

- `gallery/mod.rs`: WLD-325 (a timed minigame), WLD-326 (leaving ends it), WLD-329 and WLD-330
  (the gallery revive point).
- `seal.rs`: WLD-350.
- `handlers.rs`: WLD-327.

## References

- hk4e-sources: `gameserver/src/scene/scene_gallery/base_gallery.cpp` (`preStart`, `doStart`,
  `start`, `onGalleryTimer`, `attachAbilityGroup`, `backRevivePoint`, `findGalleryRevivePoint`,
  `notifyGroupEvent`), `scene_gallery/scene_gallery_comp.cpp` (`startGallery`,
  `checkCanStartGallery`, `forceStopAndClearGallery`, `onLeaveScene`, `onAvatarDie`,
  `findGalleryRebornPosRot`, `initHomeGallery`, `onPlayerEnter`, `onQuitMpMode`,
  `isAnyGalleryStarted`), `scene_gallery/gallery_progress.cpp`,
  `scene_gallery/base_home_gallery.cpp`, the 47 `scene_gallery/*_gallery.cpp` kinds,
  `gameserver/src/scene/scene_multistage_play_comp.cpp`, `scene/scene_multistage_play_impl/`,
  `gameserver/src/play/tower_defense_play_base.cpp`, `play/tower_defense_play.cpp`,
  `play/tower_defense_effect.cpp`, `gameserver/src/gadget/gadget_seal_comp.cpp`,
  `gameserver/src/player/scene_play/base_scene_play_battle.cpp`,
  `player/scene_play/player_scene_play_comp.cpp`, `gameserver/src/script/script_lib.cpp`
  (`StartGallery`, `StopGallery`, `StartSealBattle`, `InitSceneMultistagePlay`).
- Grasscutter: `src/main/java/emu/grasscutter/scripts/ScriptLib.java` (`StartGallery`,
  `StopGallery`, `UpdatePlayerGalleryScore`), `server/packet/send/PacketGalleryStartNotify.java`.
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_gallery.proto`, `cmd_multistage_play.proto`,
  `cmd_scene_play.proto`, `cmd_scene.proto` (`SealBattle*`).
- animegamedata2: `ExcelBinOutput/GalleryExcelConfigData.json`,
  `MultistageExcelConfigData.json`.

## Tasks

- [x] Crate skeleton, `PLUGIN` depending on world-dungeon; add to `crates/INDEX.md`.
- [x] `gallery/progress.rs`: tests, then implementation.
- [x] `gallery/kinds.rs`: `GalleryKind` from the 7.2 type strings, `GalleryKinds` and
  `register_gallery_kind`; tell 052 to register its home kinds through it.
- [x] `gallery/mod.rs`: lifecycle tests against stub groups, then `start`, `stop`, timers,
  automatic stops, `SceneGalleryInfoNotify` coalescing.
- [x] `handlers.rs`: interrupt and info; the gallery `ReviveOverride` in `gallery/revive.rs`.
- [x] `BackRebornGalleryReq` (base 1878, 7.2 2858) with 041's new `GALLERY_BACK` transfer
  reason.
- [x] Ability groups on start and stop, as built under "Ability groups".
- [x] `start_home`, the kinds' `can_start` and `on_player_enter`, and `any_running`, for 052
  and 050.
- [x] Official `onQuitMpMode`'s stop of every gallery of the host's scene, called from 033's
  quit to single (`quit_now`), as designed under "M8 sweep fixes".
- [x] `seal.rs` (milestone 5): keep alive and kill monster; energy charge refused.
- [x] End a seal battle before its gadget's disappear reaches the viewers, through a new
  world-scene `InfoHooks::leaving` hook, as designed under "M8 sweep fixes".
- [x] Stage A kinds `BALLOON`, `FALL`, `CATCH_FLOWER`, `BULLET_GAME` and `BROKEN_FLOOR`, as built
  under "Stage A kinds"; none is reachable from a 7.2 group script; in-game items recorded.
- [x] The Stage A score notifies' 7.2 command ids (client recovery, under "Stage A kinds"): none
  exist. The 7.2 client has no class for `GalleryBalloonScoreNotify`, `GalleryFallScoreNotify` and
  `GalleryBrokenFloorFallNotify` (009 12-03) and lacks the other four as commands (009 12-01), so
  all seven go out on the base schema only; a blocker that cannot be obtained (7.2 behaviour).
- [x] The balloon and fall settle scores and their watcher reports in the game seam, as designed
  under "Stage A settle scores"; tests first.
- [x] Stage B kinds with 050 (milestone 7): `LUMINANCE_STONE_CHALLENGE`.
- [x] Stage B `EFFIGY_CHALLENGE_V2` in the game seam, with 062's dungeon context and excels, as
  designed under "Effigy challenge V2 kind".
- [x] Stage B `MIST_TRIAL` past the seam's floor level: the entry request, the lent team on
  joining, its recall on leaving and the settle of a `GALLERY_TYPE_MIST_TRIAL` gallery, with
  062's `MISTTRIAL` kind as designed there under "Mist trial kind and entry"; the reply is base
  1799, 7.2 26643 (009).
- [x] `multistage/` base and the char amusement kind, for 053 batch 12.
- [x] `MultistageEnded`, with the first kind that calls the dungeon's `onMultistagePlayEnd`
  (mechanicus, chess, Irodori).
- [x] The mechanicus kind's init, building points and monster pool, for 053 batch 19.
- [x] The mechanicus stages, value setters and foundations ("Mechanicus stages and values",
  WLD-387), with the card stage running out on its timer; the cards and the chess kind's card
  half stay unbuilt (no 7.2 command for the picks).
- [x] The fleur fair kind (type 2, "Fleur fair play", WLD-349) and the Irodori chess kind (type
  6, "Irodori chess play", WLD-389), the second entered through `actdungeon irodori` while
  `EnterIrodoriChessDungeonReq` has no 7.2 command.
- [x] Char amusement's lent trial avatars (`switch_team`), its activity end call
  (`CharAmusementEnded`) and official `onGroupRemove`, as designed under "M8 sweep fixes"; 062
  receives the end.
- [x] `ScoreUpdate` carries the caller's uid, as official passes `context.uid` to the kind's
  `updatePlayerScore`, once a kind reads it (the luminance stone reads `uid` from the table).
- [x] M8 coin collect result, as designed under "Coin collect result": the kind's start, score,
  info and settle, 053's float keys, 061's leaf and the seam's report; tests first.
- [x] The row's groups registered at a gallery's start and unregistered at its end, as designed
  under "Gallery groups"; tests first.

- [x] `INDEX.md` with in-game items; full gate.
- [x] The bounce conjuring kind, as designed under "Bounce conjuring kind" (FEA-281), with its
  match punish (`force_quit_match`).
- [x] Scene play battles and the seam's `PlayerScenePlayComp`, as designed under "Scene play
  battles" (WLD-352).
- [x] Joins, their mp play watchers and ability groups, as designed under "Scene play battle
  joins" (WLD-413); the combat statistics stay unbuilt there, as official 3.4 never reads them.
- [x] The scene play battle's team entity, born and safe point moves and per-player rewards, as
  designed under "Scene play battle team entity, born moves and rewards" (WLD-420), the reborn
  point a revive uses included.

## Open questions

None.

## Progress

- [11-19-2026] (21:59:49) Server-side-only data this plan meets is recorded in 079 entries
  `079#common-lua-module-bodies`, `079#activity-schedules-and-conditions`.
- [11-21-2026] (07:11:03) Built `crates/open-shen-world-play` on branch `feat/world-play`: the
  gallery base (start, single prepare, scene-clock timers, stop, leave-scene stop, coalesced info
  notify, revive override), progress, the 7.2 kind table, the luminance stone kind, the interrupt
  and info requests on base messages (7.2 has no ids for them), keep-alive and kill-monster seal
  battles, `GalleryExcelConfigData` in 017's dungeon tables, the `world-play` feature in the game
  and the facade. Corrections against official 3.4 are under "As built against official 3.4".
  Not built: ability groups (044), back-reborn, mp prepare (scrambled switch), energy charge
  seals, Stage A kind modules, mist trial and effigy (062), multistage, the `ScriptLib` bindings.
- [11-21-2026] (07:43:56) Review fixes: seal battles end as a loss the moment their gadget
  despawns, on a scene-owned tick; `stop` takes the caller's interrupt flag; `StopReason::None`;
  avatar death and the revive point count during the prepare; both start refusals answer `FAIL`;
  `start_home`, the kinds' `can_start` and `on_player_enter`, and `any_running` added; the
  quit-mp stop recorded as not built.
- [11-21-2026] (08:31:02) Orchestrator fixes after review round 2: `start_home` refuses a
  non-home kind, a missing row answers `FAIL`, and the seal despawn order is recorded.
- [11-21-2026] (09:15:00) The 7.2 numbering now maps `InterruptGalleryReq` (29535, `gallery_id`
  at 13) and `GetAllSceneGalleryInfoReq` (346), so both handlers answer a 7.2 client (009); the
  request's bool at 9 has no base field.
- [11-21-2026] (10:51:39) 053's `open-shen-script-world-play` binds the gallery start, stops,
  progress, revive point, score update, uid list and transaction calls and `StartSealBattle`,
  each read against official `script_lib.cpp`. `SetPlayerStartGallery` (a start for a given uid
  set) and the gallery ability group calls stay stubs until this crate and 044 provide them.
- [11-21-2026] (19:10:00) 009's 7.2 numbering now carries the seal maximum and radius (Begin 2
  and 6, Progress 3 and 13). The seal `ends` in the sketch above is server-clock unix seconds as
  built (`start + kill_time`), not milliseconds: the 7.2 seal UI subtracts its server time in
  whole seconds.
- [11-21-2026] (15:43:39) Dropped the seal-removed-mid-battle in-game check: no 7.2 seal group
  removes its seal before `EVENT_SEAL_BATTLE_END`; the despawn loss keeps its unit test.
- [11-21-2026] (23:34:53) For 053 batch 5: `start_for` (a uid set), the `HANDBALL` kind
  (`set_ball`, `handball_info`) and the `COIN_COLLECT` kind's skill choices, as designed under
  "Stage D kinds a `ScriptLib` name reads". `INSTABLE_SPRAY` stays on the base.
- [11-22-2026] (00:09:02) `GadgetPlayComp` is not built: official adds it only to a gadget with a
  crucible config in its group script entry, which no 7.2 group carries
  (`079#gadget-play-configs`). The nine gadget play `ScriptLib` calls answer official's failure
  for a gadget without it (053 "M8 gadget play bindings", `feat/script-gadget-play-bindings`).
- [11-22-2026] (01:33:51) For 053 batch 8: `gallery/ability.rs` (`change_selectable_group`), the
  start lists on start and every list off on stop and on a player leaving the scene, as designed
  under "Ability groups". Tests failed first against `todo!()` stubs. The balloon gallery check
  waits on activity-loaded dynamic groups.
- [11-22-2026] (03:46:09) Built `multistage/` (base, `MultistageKind::CharAmusement`, the char
  amusement context and play) on `feat/script-multistage-char-amusement-bindings`, as designed
  under "Multistage base and the char amusement kind"; `insert_context` reads the team from the
  scene's `DungeonScene` instead of taking it. Tests written first and seen failing. In-game
  checks recorded unticked on the crate's index; not run.
- [11-22-2026] (04:36:32) Review fixes on `feat/script-multistage-char-amusement-bindings`, as
  designed under "Batch 12 review fixes": the char amusement gallery kind on all eleven 7.2
  types, `ScoreUpdate` flags, the play's stop reason, stale plays after a group reload, the empty
  first level refused, and `CharAmusementTeamSwitch` with the game seam's lending. Tests seen
  failing first. In-game checks reworded and added unticked; not run.
- [11-22-2026] (10:50:48) Built the hide and seek kind on `feat/script-hide-and-seek-bindings` as designed
  (`multistage/hide_and_seek.rs`, `HideAndSeekEnded`, world-scene's
  `TransferReason::HideAndSeek`); tests seen failing on `todo!()` first. In-game check added
  unticked on the index; not run.
- [11-22-2026] (11:14:13) Review fixes on `feat/script-hide-and-seek`: the group registered at
  revise level 1 and unregistered with the forced unload, the end before the end notify, a
  stale play's drop running the end, a re-entry's info sent to the scene. Tests seen failing
  first. In-game check for `hideandseek end` during the settle added unticked; not run.
- [11-22-2026] (12:29:40) Second review fix on `feat/script-hide-and-seek`, as designed: a stale
  hide and seek drop no longer runs the end (group kept registered and loaded, no gallery stop) and
  sends `HideAndSeekEnded` with its play index. Tests failed first against `todo!()` stubs. Not run
  in-game.
- [11-22-2026] (10:22:44) Built the mechanicus kind (`multistage/mechanicus.rs`) for 053 batch 19:
  init by its param table, building points, the monster pool; `init` takes the init's param
  table. Tests failed first against `todo!()` stubs. Chess stays unbuilt (062).
- [11-22-2026] (11:11:56) Review fixes on `feat/script-tower-defense-bindings`: a mechanicus play's
  end feeds 050's `MultistageEnded` (group, play index, success; the row's force success) to its
  dungeon, as official `onEnd`. Tests failed first against `todo!()` stubs. No in-game check: no
  7.2 script inits type 1.
- [11-22-2026] (12:08:28) Design, on `feat/script-scene-play-battle`: scene play battles stay
  unbuilt. Official keeps a battle on the owner's `PlayerScenePlayComp` play, which only an
  activity action opens, and enables it only when the owner's invite flow or match ends; the
  7.2 protocol has no `ScenePlayOwnerCheckReq` or `ScenePlayOwnerStartInviteReq` (client
  recovery: their command ids, 071), so no battle can start. The thirteen scene play battle
  `ScriptLib` calls answer official's value for a missing battle (053 "M8 scene play battle and
  Aster mid bindings"); `SyncScenePlayTeamEntityNotify` stays empty.
- [11-22-2026] (12:08:41) Designed "Fleur fair and Irodori chess kinds" for 053 batch 20 on
  `feat/script-irodori-fleur-fair`: neither kind is built (server-only dungeon params and an
  unmapped entry request), so their bindings take official's no-play failure.
- [11-22-2026] (17:29:47) Designed the M8 sweep fixes on `fix/world-play-ends` (sweep B items 10
  to 12): official `onQuitMpMode` on 033's quit to single, the seal end before its gadget's
  disappear through a new world-scene `leaving` hook, official `onGroupRemove` replacing the
  stale play check, and the char amusement end's `CharAmusementEnded`. See "M8 sweep fixes".
- [11-22-2026] (19:50:00) On `feat/feature-activity-watcher-triggers`: 032's `seam/watcher.rs`
  routes a `GallerySettled` with reason `TimeUp` to 061's `GalleryTimeUp`
  (`BOUNCE_CONJURING_FINISH_COUNT`), only for a player still in the gallery's scene, as official
  `onGalleryTimer`. No change in this crate; the scene play battle routes wait on 053 batch 18.
- [11-23-2026] (02:43:00) 053 batch 18 built on `feat/script-scene-play-battle`: the scene play
  battle calls answer official's missing-battle value in `open-shen-script-world-play`; this
  crate is unchanged.
- [11-23-2026] (05:21:09) M8 sweep batch B9 built on `feat/world-play-effigy-challenge-v2`: the
  `EFFIGY_CHALLENGE_V2` kind in the game seam (`seam/effigy_v2.rs`) as designed, `mark_info` and
  `recipients` opened to it, and the seam's char amusement end handed to 062's `finish_stage`.
  fmt, workspace clippy and the world-play, feature-activity, player-watcher and game tests pass;
  the in-game checks are recorded unticked, not run.
- [11-23-2026] (06:10:36) M8 plan tick sweep against main: ticked official `onQuitMpMode`'s
  gallery stop (`open_shen_world_play::gallery::on_quit_mp_mode`, called from `quit_now` in
  `src/open-shen-game/src/coop/leave.rs`) and the seal battle end before the disappear
  (`seal::on_leaving` on world-scene's new `InfoHooks::leaving`, registered in
  `crates/open-shen-world-play/src/lib.rs`). Still blocked: `BackRebornGalleryReq`, the Stage A
  score notify ids, `MIST_TRIAL`, the mechanicus and chess stages (079) and the fleur fair and
  Irodori chess kinds.
- [11-23-2026] (06:08:27) Integration I and J review fix on `fix/game-integration-ij-review`:
  the effigy V2 kind takes the host's team ability group off in a 039 `despawning` hook ahead of
  this crate's, since a host leaving a room alone despawns it before `LeftScene` runs and the
  group stayed on into the open world. The finding on official `onStop`'s best cost time is the
  known gap under "Effigy challenge V2 kind". The hook is wiring with no unit test; fmt,
  workspace clippy and the game tests pass. Its in-game check is on the seam index, unticked.
- [11-23-2026] (06:27:23) Client recovery batch 2 on `fix/proto-v72-client-recovered-ids-2`: 7.2's
  `SceneGalleryEffigyChallengeV2Info` (oneof 1127) holds five uint32s at 1 to 5 (official 3.4
  numbers them 15, 6, 9, 10 and 14). The client's gallery handler copies them in field order into
  the dungeon page's state and fires a UI event; which is which was not recovered, so the oneof
  stays unmapped.
- [11-23-2026] (07:40:11) Client recovery batch 3 on `fix/proto-v72-client-recovered-ids-3`: 7.2's
  `SceneGalleryEffigyChallengeV2Info` now maps `scene_start_time` 1, `t_remain_use_time` 2 and
  `boss_violent_level` 5. The dungeon page shows 2 as the challenge skill's remaining uses (with a
  minus one cue when it drops) and 5 as the anger stage when non-zero; the text keys come from
  the 7.1 client, whose page has the same layout. 3 and 4 share their field names with
  `SceneGalleryTeamChainInfo`'s kill counts and fill one "kills" text, so they are
  `killed_monster_cnt` and `total_target_kill_cnt` in some order; neither is mapped until the
  order is known.
- [11-23-2026] (08:50:16) Client recovery batch 4 on `fix/proto-v72-client-recovered-ids-4`: the
  effigy info's 3 and 4 fill the dungeon page's kills text as {0} and {1}, in that order, in both
  the 7.2 and 7.1 clients, and the team chain page does the same; no client code does arithmetic on
  either. The text template for that key is in none of the text maps at hand, so which is
  `killed_monster_cnt` and which is `total_target_kill_cnt` is still open, and neither is mapped.
- [11-23-2026] (11:40:27) The fleur fair dungeon rows load with their two server columns on
  `feat/resources-home-group-and-fleur-fair-overlays` (017's `fleur_fair_dungeons`); type 2 stays
  unbuilt, as `Common/WindFlora_Main` is still empty.
- [11-24-2026] (04:27:41) Stage B `MIST_TRIAL` built in the game seam's `mist_trial.rs` and
  `activity_dungeon.rs` with 062's `MISTTRIAL` kind; `EFFIGY_CHALLENGE_V2` was already built. In-game
  checks unticked (`feat/feature-activity-mist-trial-entry`).
- [11-24-2026] (06:32:20) Design for hide and seek's missing stage UI (activity 5111): the server
  did send `MultistagePlayInfoNotify` (23302) at every stage and entry, but the gate logs a
  forwarded body without a kind name, so the trace showed none. The 7.2 client's multistage module
  routes `play_type` 3 by the detail's `stage_type` to its stage events, and its waiting page lists
  players, avatars and skills, while our `hide_and_seek_info` left out official
  `fillInBattleInfo`'s `battle_info_map`. `fill` now adds one `HideAndSeekPlayerBattleInfo` per
  play player as official: hunter first, then hiders; empty for a player off the play's scene;
  else the current avatar's id and costume, `is_ready` false (no `HideAndSeekSetReadyReq` yet,
  official's `ready_uid_set_` stays empty), and the camp's personal skills (common, skill 1,
  skill 2) as `getPersonal{Hunter,Hider}SkillVec` with nothing selected, the activity's default
  per slot or 0. Unit test: the prepare notify's map for a hunter, a hider and an absent hider.
  Whether the map is what the client was missing needs a runtime trace; the field numbers were
  checked against the 7.2 dump. In-game check stays unticked.
- [11-24-2026] (09:41:00) Balloon and fall galleries settle with `SettleDetail::Balloon` and
  `Fall` (`PlayerScores`: owner, single player at the launch, every player's score), and the game
  seam reports the owner's score to `GALLERY_BALLOON_REACH_SCORE` and `GALLERY_FALL_REACH_SCORE`,
  as designed under "Stage A settle scores" (`feat/feature-activity-play-watchers`). Tests seen
  failing on `todo!()` stubs, then passing. In-game checks unticked, waiting on the Stage A
  common module bodies.
- [11-24-2026] (14:39:22) Coin collect settles its coin count and last pickup time
  (`CoinCollectResult`), the gallery score table passes fractional values as floats, and the game
  seam reports the result to `COIN_COLLECT_RESULT_REACH` (`feat/m8-sweep-e-batch-3`). Tests seen
  failing on `todo!()` stubs, then passing. In-game check unticked, not run.
- [11-25-2026] (17:47:00) on `fix/game-clock-rewind-deadlines`: `seal::on_clock_rewound` moves every running battle's
  `start_s`, `last_tick_s` and `fail_start_s` back by `WallClockRewound::back_secs`, so the
  kill-monster time limit and the keep-alive ticks keep running (agent: keep the time left); the
  next tick's `SealBattleProgressNotify` carries the moved end time. Test seen failing first;
  in-game check under WLD-391, not run.
- [11-25-2026] (22:33:22) For 071's `AutostartGallery` (`feat/feature-match-matched-play-executors`):
  official's autostart and match galleries read four server-only gallery columns, the transfer
  group, its config ids, the transfer timeout and the pre-register groups
  (079#gallery-transfer-points-and-timeout). `GalleryRow` loads none, and no 3.4 or 7.2 draft
  outside the island party reaches them, so no transfer awaiter is built. No change in this crate.
- [11-26-2026] (10:54:02) Energy charge seals built (`feat/world-play-energy-charge-seals`), as
  designed under "As built against official 3.4": `SealParams::EnergyCharge` with its kill
  charges, auto charge and decline, the progress decrease event, the battle time and the 50 m
  reach; `StartSealBattle` reads its table; 019 parses `kill_score` and world-gadget hands it to
  `MonsterDied`. Tests seen failing on `todo!()` stubs, then passing. In-game checks under WLD-351
  (a pack edit, no 7.2 group starts one), not run.
- [11-26-2026] (16:33:54) L4-3 on `fix/world-play-hide-and-seek-countdowns`: hide and seek's stage
  notifies already match official 3.4 (`startStage` sets `begin_time` to the scene second and
  `duration` to the map's seconds before `notifyStage`; the 7.2 field numbers match the
  maintainer-supplied 7.2 version dump).
  Client recovery, from static reading of the 7.2 client: its multistage module routes
  `play_type` 3 by `hide_and_seek_info.stage_type` to five stage events, and the in-level page
  draws from them only short countdowns, each `begin_time + duration` against the scene clock
  `SceneTimeNotify` keeps: prepare opens the skill pick page in its waiting state (no countdown),
  pick fills it and counts down its last 5 seconds (only for a uid in `battle_info_map`), hide
  closes it and counts down its last 3 seconds, seek and settle draw none (the seek's timer is
  the group's 240 s challenge). No server change; WLD-347's check is reworded to that.
- [11-26-2026] (18:08:48) H26 on `feat/world-play-hide-and-seek-roles-and-skills`, as designed under
  "Hide and seek roles and single avatar": world-scene's `SingleAvatarMode` from the play's start
  to its end or drop (fields grow back), the hunter picked by 062's hider counts, each first entry
  counted (`HideAndSeekEntered`). The barrier (H26-1) needs no server change past that: the 7.2
  run's log shows the group's walls, cage states and team values sent as official; the pick page
  (L18-2), the selection requests and the skill ability groups stay client recovery and 079.
  Tests seen failing on `todo!()` stubs, then passing. In-game checks under WLD-347, not run.
- [11-26-2026] (18:42:36) Client recovery for hide and seek (009, same date): the 7.2 client's
  pick page and its notify handlers act only while the play info carries `hide_and_seek_v4_info`
  (7.2 `MultistagePlayInfo` field 1726, a stage info without `stage_type`) under play type 16,
  and its leave prompt keys the v4 play on stage types 36 to 39. This play sends the 3.4
  `hide_and_seek_info` (1117) under play type 3, which the 7.2 page never reads. The pick page's
  commands now have 7.2 ids (`HideAndSeekSelectAvatarReq` 29019, `HideAndSeekSelectSkillReq`
  20612, `HideAndSeekSetReadyReq` 9876, `HideAndSeekPlayerSetAvatarNotify` 8658,
  `HideAndSeekPlayerReadyNotify` 27576); their handlers and the v4 info are not built.
- [11-26-2026] (20:01:02) H26 rerun on `feat/world-play-hide-and-seek-v4-info`, as designed under
  "Hide and seek v4 info and the pick page": the play sends `hide_and_seek_v4_info` under play
  type 16 with the v4 stage types (hide shown as the seek, an agent pick), the battle info's
  ready flags, the avatar pick and the ready flow (the last ready cuts the stage to 5 s). The skill
  pick and the skills' ability groups stay unbuilt (a human decision, and 079). Tests seen failing
  on `todo!()` stubs, then passing. In-game checks under WLD-347, not run.
- [11-26-2026] (20:58:07) H26 follow-ups on `feat/world-play-hide-and-seek-skill-pick`, as designed
  under "Hide and seek skill pick, end team and client info": the skill pick on the 7.2 v4 table
  (q207) held in the play and answered (2876), requests routed through the world owner's
  activity as official (`play_of` removed), the co-op team an avatar pick replaced given back at
  the end, and the 3.4 info for a session named another version than 7.2 (q208). Departures from
  the brief, as official 3.4 has neither: no pick-stage check on the skill pick, and the guests'
  activities are not marked in play (official routes their requests through the owner's
  instead). The end transfer itself waits on 079's positions. Tests seen failing on `todo!()`
  stubs, then passing, but for `the_v4_skill_rows_read_their_7_2_shapes` (its enum aliases came
  with it) and the renamed entry test (the per-player send came first). In-game checks under
  WLD-347, not run.
- [11-26-2026] (23:45:55) L19 fixes on `fix/world-play-hide-and-seek-banner-and-gallery-score`, as
  designed under "Hide and seek gallery and the seek's end": the hide and seek gallery kind takes
  the group's visible, caught, ghost and result updates (`ScoreUpdate` now carries strings and
  number lists), the result ending the seek as official 3.4 does, so the seek closes with the
  group's 210 s challenge and the map's 240 s stays its ceiling (L19-4, L19-5); series 10102's
  exhibition keys added (062). L19-3 stays open: the role banner's notify matches what the 7.2
  handler reads (client recovery above), so it needs a live trace. Tests seen failing on
  `todo!()` stubs (the key and score table tests on the missing rows), then passing. In-game
  checks under WLD-347, not run.
- [11-27-2026] (12:47:47) L19-3 follow-ups on `fix/world-gallery-start-end-time`: the hide's
  `GalleryStartNotify` with `end_time` equal to `start_time` matches official 3.4 (`doStart`
  sets `end_time_` to now plus the row's duration, and gallery 7055 has none), so no code change;
  every gallery shares that start and `prestart_moves_to_started_when_its_timer_fires` already
  pins the zero-duration case. The role banner note now names the Banner notice type, the
  duration's close timer and the probe list for the live trace (CHECKLIST L19-3).
- [11-27-2026] (22:13:07) Hide and seek settle score, read for
  `feat/feature-activity-hide-and-seek-score` (062 Progress 11-27 22:13): official
  `settleHideAndSeek` adds each player's settle score list (`getSettleScoreVec` of the play's
  series) to the hide and seek activity with `addScoreWithLimit` only when the play records
  score, and only `startHideAndSeekByMatch` starts one that does; the draft and GM starts, the
  only ones here, pass false, so "is_record_score is always false" above stays true and nothing
  is built in the play. The settle itself (`HideAndSeekSettleNotify`, winners, cards, scores) is
  not built: 7.2 has no command for that notify, and the score list reads
  `ExhibitionScoreExcelConfig`'s display link, server-only
  (079#exhibition-keys-series-and-displays).
- [11-27-2026] (22:21:02) `fix/proto-v72-field-recovery-batch-445` (009): `SceneGalleryLuminanceStoneChallengeInfo` maps
  `kill_monster_count` 4, `kill_special_monster_count` 3 and `clean_mud_count` 8, so the counts
  the kind already fills reach the HUD; the settle info has a 7.2 type but no 7.2 command carries it.
- [11-28-2026] (00:32:02) `fix/proto-v72-command-id-recovery` (009): `BackRebornGalleryReq` is
  7.2 2858 (`gallery_id` 4), base command 1878; WLD-330 now waits only on 041's `GALLERY_BACK`
  transfer reason. The 7.2 gallery restart 24472 is a post-3.4 request no plan handles.
- [11-28-2026] WLD-330 on `feat/recovered-id-behaviours`: `BackRebornGalleryReq` (2858) as
  official `onBackRebornGalleryReq` and `BaseGallery::backRevivePoint` (Lifecycle), over 041's new
  `TransferReason::GalleryBack` (83). Registered as a notify, since `BackRebornGalleryRsp` has no
  command; official's gallery scene transfer awaiter branch has no counterpart. The harness gained
  `notify` and the control script a recorder for `EVENT_PLAYER_BACK_GALLERY_REVIVE_POINT`. Tests
  seen failing on `todo!()` first. In-game checks under WLD-330, not run.
- [11-28-2026 (09:19:01)] Coverage sweep of the 8 open items against main
  (`docs/plan-sweep-015-045-040-029-005-051-036`). No GAP, so no code changed.
  - STALE, the 5 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under WLD-325, WLD-326, WLD-327, WLD-329, WLD-330 and WLD-350, where their state lives
    (the seal battle is ticked there; the timed minigame ones wait on 079 "Common Lua module
    bodies"; none was run in this task). The list now names the catalogue features per file.
  - BLOCKED, kept open, client recovery: the Stage A score notifies' 7.2 command ids (v72 maps none
    of the seven).
  - BLOCKED, kept open, server data: the mechanicus stages and the chess kind (079 "Tower defense
    controller scripts"); the fleur fair and Irodori chess kinds (079 "Fleur fair dungeon params
    and section execs", and `EnterIrodoriChessDungeonReq` has no 7.2 command).
- [11-30-2026] (05:42:56) WLD-381 on `feat/activity-requests-misc`, against official 3.4
  `CoinCollectGallery` and `CoinCollectActivity`: the skill choice and the kind's abilities, as
  the coin collect paragraph under the kind modules now says. 017 reads `skillNoList` and
  `abilityName`; 062 adds `coin_collect::chosen_skill`; the game seam sets `CoinCollectChoice`.
  Tests seen failing on stubs first. In-game check recorded under WLD-381, not run.
- [11-30-2026] (06:27:28) WLD-381 review fixes on `feat/activity-requests-misc`, against official
  3.4 `CoinCollectGallery::onPlayerEnter` and `onPlayerLeaveScene`: the kind's leave now runs
  before the base's, so an owner whose leave stops the gallery loses the skill groups; the stop
  also takes them off a skill holder with no scene (a leave still queued); a return no longer
  re-attaches them, only a first entry does. Tests seen failing first, bar the first-entry one,
  which pins behaviour already built. New in-game check under WLD-381, not run.
- [11-30-2026] (06:56:23) The bounce conjuring gallery kind on `feat/activity-requests-rest`
  (FEA-281), as designed under "Bounce conjuring kind". Tests
  `each_score_adds_to_its_player_and_the_info_shows_the_totals`,
  `a_hit_tells_its_scorer_and_a_catch_alone_tells_nobody`,
  `a_player_outside_the_gallery_or_its_scene_is_refused` and
  `the_settle_carries_the_total_and_every_players_record`. The base gallery's stop now takes its
  ability groups off a player between scenes too, so a leaver whose `LeftScene` is still queued
  is not left holding them (`a_stop_before_a_leavers_queued_leave_event_still_takes_its_groups`,
  seen failing first).
- [11-30-2026] WLD-388 on `feat/activity-kinds-b`: the chess kind (type 5) as "Chess kind" above,
  built on the assumed controller module (079 "Tower defense controller scripts"). Tests seen
  failing on `todo!()` first. In-game check under WLD-388, not run.
- [11-30-2026] WLD-388 review fixes on `feat/activity-kinds-b`, against official 3.4
  `ChessMultistagePlay` and `SceneMultistagePlay::setPlayValues`: `set_values` sets no key when one
  has no setter, the init refuses a play uid outside the dungeon team, the settle skips a player
  without an opening chess, and the co-op factor and `chess_info` wording match official and the
  7.2 schema. Tests failed first against `todo!()` stubs. In-game check under WLD-388 reworded, not
  run.
- [11-30-2026] (06:53:10) Gallery groups on `feat/activity-kinds-d` (FEA-280), as designed under
  "Gallery groups", official 3.4 `BaseGallery::init` and `clear`: 017's `groupId` and revise level
  flag, registered for the owner on a world scene at the start and unregistered when the gallery
  goes. Test seen failing before the change, then passing; in-game checks under FEA-280, not run.
- [11-30-2026] (10:40:12) Gallery group review fixes on `feat/activity-kinds-d` (FEA-280),
  against official 3.4 `BaseGallery::notifyGroupEvent` and `stop`: the control group events find
  their group with `find_or_load_group` (official `Scene::findGroup`), so a registered group the
  players' range has not loaded still hears `EVENT_GALLERY_START`, and every gallery event runs
  at once (`raise_now`, official `Group::handleEvent`), so the stop runs before `remove`
  force-unloads the gallery's groups and after a leave event raised ahead of it. Tests
  `a_registered_control_group_beyond_the_owners_range_still_hears_the_start` and
  `the_control_group_hears_the_stop_before_it_unloads`, seen failing first; new in-game check
  under FEA-280, not run.
- [11-30-2026] WLD-343 on `feat/world-play-multistage-kinds`: the instable spray buff gacha as
  "Instable spray buff gacha" above, reading the pack's `Server/InstableSprayGacha.json` and the
  level excel. Tests seen failing on `todo!()` first. In-game check under WLD-343, not run.
- [11-30-2026] WLD-387 on `feat/world-play-multistage-kinds`: the mechanicus build and kill
  stages, value setters, `mechanicus_info` and `CreateFoundations` as "Mechanicus stages and
  values" above. The `CreateFoundations` tests were seen failing first; the mechanicus tests
  first ran against the implementation (the stubs did not compile alongside a renamed enum
  constant). In-game check under WLD-387, not run.
- [11-30-2026] WLD-389 on `feat/world-play-multistage-kinds`: the Irodori chess play (type 6),
  its six calls and the `actdungeon irodori` console entry as "Irodori chess play" above. Tests
  seen failing on `todo!()` first, except `destroying_a_gadget_outside_the_tower_gears_is_refused`,
  written after. In-game checks under WLD-389, not run.
- [11-30-2026] WLD-349 on `feat/world-play-multistage-kinds`: the fleur fair play (type 2) and
  its six calls as "Fleur fair play" above; the ability group names wait on a server column.
  Tests seen failing on `todo!()` first. In-game check under WLD-349, not run.
- [11-30-2026] Review fixes of WLD-349, WLD-387 and WLD-389, checked against the pack's
  `Common/TowerDefense_Challenge`, `Common/V2_6/TowerDefense_*_V3.0` and `Common/WindFlora_Main`
  and official 3.4: the mechanicus card stage runs out on its timer so the next round builds,
  Irodori tower values take gadget 0 as every tower and refuse a key hashing to 0, the fleur
  fair leave runs as a `player_leaving` hook so a last leaver's despawning dungeon still takes
  the boss groups, a room drawing no gallery refuses the init, and a preview keeps its index
  before the duration check. The five new or changed world-play tests were seen failing first;
  the guest leave test passed on the old event path too, as it covers the path the hook keeps,
  and 053's gadget 0 call was added after the fix. WLD-349 goes back to unbuilt: its finish
  event and success reward stay open.
- [11-30-2026] (12:18:44) The fleur fair half of the type 2 and type 6 task no longer waits on
  server data: the pack carries the dungeon params, the section execs and `Common/WindFlora_Main`
  (079 "Fleur fair dungeon params and section execs"), so WLD-349 is unbuilt work; the Irodori
  chess half still waits on `EnterIrodoriChessDungeonReq`'s 7.2 command (`docs/wave68-unblocks`).
- [11-30-2026] WLD-352 on `feat/world-play-scene-play-battles`: scene play battles as "Scene play
  battles" above, official 3.4 `BaseScenePlayBattle` and `PlayerScenePlayComp`, with 017's
  `MpPlayGroupExcelConfigData` and `MpPlayScoreExcelConfigData` (both optional), 053's thirteen
  calls answering from the running battle, 071's direct battle and match battle, 061's four
  `MP_PLAY_*` kinds and 033's 1227. Tests seen failing on `todo!()` first. The control group
  fixture's dynamic variant lost its unload trigger when the play triggers joined its suite;
  fixed. In-game checks under WLD-352, not run.
- [11-30-2026] WLD-352 review fixes on `feat/world-play-scene-play-battles`, against official 3.4
  `BaseScenePlayBattle`, `BaseScenePlay` and `PlayerScenePlayComp`: a stop or interrupt under a
  Lua call queues its clear behind the result handlers it queued, so a win from Lua lets the
  handlers read the uid values; `interrupt` reads the state again after its handlers; `enable`
  waits for the clear (`onBattleInit` needs `None`); the prepare stores its ready timer before it
  raises the state; the seam acts only in the own world, enables a direct battle only for an open
  play, reads the record's `entry_id` and skips the login reload on a relogin or a disabled
  entry. Checked and left as official: each enable builds a new battle (`enableBattle`), so uid
  values and the team gadget do not carry over; `addProgress` while interrupting answers -1; the
  GM win and lose stop with no state check. The logout settle still misses the leaver's
  watchers (listed above). Tests
  `a_win_from_lua_lets_the_result_handlers_read_the_uid_values_before_the_clear` and
  `an_interrupt_handler_failing_the_battle_settles_it_once`, seen failing first; two in-game
  checks under WLD-352 reworded and one added, not run.
- [11-30-2026] (17:20:00) WLD-202 built (build-first sprint): world-gadget's `GadgetPlay` and
  the nine calls over it ("Gadget plays" above); a crucible start waits on an mp play battle no
  crate runs yet, and the configs stay on 079.
- [11-30-2026] WLD-349 on `feat/world-play-fleur-fair-finish-irodori-settle`: the fleur fair
  play's end raises `FleurFairDungeonFinished` per scene player and a won dungeon settle
  `FleurFairDungeonWon` with the section's success reward, as "Fleur fair play" above; 062 feeds
  the four `TRIGGER_FLEUR_FAIR_DUNGEON_FINISH_*` kinds and pays the reward. Tests seen failing on
  `todo!()` first. In-game checks under WLD-349, not run.
- [11-30-2026] WLD-389 on `feat/world-play-fleur-fair-finish-irodori-settle`: the Irodori chess
  kills, settle score and dungeon settle notify with 062's level record, as "Irodori chess play"
  above. Tests seen failing on `todo!()` first. In-game check under WLD-389, not run; it is
  entered through `actdungeon irodori` while `EnterIrodoriChessDungeonReq` has no 7.2 command
  (built on the assumed answer: the base schema, the client check kept on client recovery).
- [11-30-2026] Review fixes on `feat/world-play-fleur-fair-finish-irodori-settle`: the dungeon
  settle takes the chess, fleur fair and Irodori chess play kept on the scene at its end, so a
  restart in place never reads the last run's; `FleurFairDungeonWon` carries a `RewardId`. The
  three `a_restart_in_place_*` tests seen failing first. Left: a fleur fair loss settles before
  its end, so that end's kept reward id waits for the next settle.
- [11-30-2026] `prepare_for` and the start of a prepared gallery on
  `feat/feature-activity-stub-kinds-3`, as "Stage D kinds a `ScriptLib` name reads" above: tests
  `a_prepared_gallery_tells_no_one_and_holds_no_player`,
  `a_start_runs_the_prepared_gallery_after_the_events_raised_on_it` and
  `a_prepared_gallery_whose_player_plays_another_stays_prepared`; the test control group records
  `EVENT_SELECT_DIFFICULTY`.
- [12-01-2026] (03:01:17) WLD-388's card half and FEA-345's card picks on
  `feat/world-play-chess-cards`, as designed under "Chess cards", against official 3.4
  `ChessMultistagePlay`, `TowerDefensePlay` and `tower_defense_effect.cpp`: pools, offers, picks,
  manual refreshes, the card effects, kill points, a late player's offer and a leaver's offer
  returned. `ChessPickCardReq` answers on its base schema shape and `ChessManualRefreshCardsReq`
  is a function only (neither has a 7.2 command id, the second none in the base schema either);
  built on the assumed answer of q368. Tests seen failing on `todo!()` first. In-game checks
  under WLD-388, not run.
- [12-01-2026] `MultistagePlayFinishStageReq` on `feat/world-play-multistage-finish-foundation`,
  against official 3.4 `MechanicusHandler::onMultistagePlayFinishStageReq` and
  `SceneMultistagePlay::onFinishStageReq`: the group's `EVENT_SCENE_MULTISTAGE_PLAY_END_STAGE_REQ`
  instead of the design's `end_stage(true)`, which official never calls here. Tests
  `a_finish_stage_request_raises_the_end_stage_req_event_and_keeps_the_stage` and
  `a_finish_stage_request_for_no_play_answers_not_found` seen failing on `todo!()` first. In-game
  check under WLD-345, not run.
- [12-01-2026] Foundations and `FoundationReq` on `feat/world-play-multistage-finish-foundation`,
  as designed under "Foundations and `FoundationReq`": lock, unlock, build, demolish and rebuild
  under the chess and Irodori chess plays with official's checks, the rotate's checks (its turn
  not built), `FoundationNotify` and `foundation_info`; 017 reads the chess gears and the Irodori
  gear and map columns. Tests seen failing on `todo!()` first. In-game checks under WLD-387, not
  run.
- [12-01-2026] Review fixes of the foundations on `feat/world-play-multistage-finish-foundation`,
  against official 3.4 `Gadget::procFoundationOnDie`, `FoundationComp::killGear`,
  `TowerDefensePlay::randomKillGears` and `IrodoriTowerDefensePlay` (`initCardsEffect`,
  `getTowerLimit`, `getTowerRefund`): a gear dying another way frees its foundation, a locker gone
  from the scene holds no lock, the points go only once the gear stands, `foundation_info` stops
  with the play, the chess `KILL_GEARS` card kills towers, Irodori's `ADD_TARGET_GEAR_NUM` and
  `MOD_REFUND_BY_COST` cards apply, and `MultistagePlayFinishStageReq` handles its event before
  answering. Tests failed first against `todo!()` stubs. In-game checks under WLD-387, not run.
- [12-01-2026] Foundations reset at the gear's death on `feat/world-play-foundation-death-reset`,
  against official 3.4 `Gadget::onDie` and `Gadget::procFoundationOnDie`: a gear dying by any
  reason but `HpReason::SubGear` frees its foundation and sends `FoundationNotify` at once, read
  from `CreatureDied`'s reason rather than a new gadget die hook argument; the read-time check
  stays for a gear gone without a death. Tests seen failing on `todo!()` first. In-game check
  under WLD-387, not run.
- [12-01-2026] The foundation rotate on `feat/world-play-foundation-rotate`, as designed under
  "Foundations and `FoundationReq`", against official 3.4 `FoundationComp::procRotate`,
  `rotateBuildingGagdet`, `TowerDefensePlay::fillTowerGadgetParam` and
  `PlatformComp::rotateBySpeedAndAngle`: a rotating gear spawns as a point array platform, a
  rotate turns it by the mechanicus rotation constants (048's `rotate_by_speed_and_angle`) and
  answers 9266 until the turn's time has passed. The constants' slots are a guess
  (079#mechanicus-rotation-slots). Tests seen failing on `todo!()` first. In-game check under
  WLD-387, not run.
- [12-01-2026] WLD-202 on `docs/settle-static-client-recovery`: the 7.2 version dump gives
  `GadgetPlayInfo`, `GadgetCrucibleInfo` and `SceneGadgetInfo.play_info` their shared numbers, so
  the field number blocker is gone; the v72 golden
  `v72_gadget_play_info_keeps_the_shared_numbering_at_gadget_100` pins them. Four of the seven
  Stage A score notifies are absent from 7.2 (009 12-01). In-game checks under WLD-202 and
  WLD-344 reworded, not run.
- [12-01-2026] Scene play battle joins on `feat/feature-match-mp-play-tables`, as designed under
  "Scene play battle joins", against official 3.4 `BaseScenePlayBattle::onPlayerJoin`,
  `onPlayerExit`, `onWorldPlayerChangeEvent`, `onBattleClear` and `fireSettleResultEvent` and
  `MpPlayExcelConfigMgr`: the prepare and later world entries join, leaving and the clear exit,
  each with the play's `MpPlayWatcherConfigData` watchers (the seam's) and its
  `MpPlayAbilityGroupExcelConfigData` groups; the settle hands the finished watchers to
  `REACH_MP_PLAY_RECORD`; a direct battle is interrupted the moment a second player enters after
  its prepare. The 7.2 ability group rows have no names, which official 3.4's fill; the pack has to
  seed them (018) before a join grants one. `MpPlayStatisticConfigData` is not loaded: official 3.4
  computes its statistics and never reads them. Tests failed first against `todo!()` stubs. In-game
  checks under WLD-413, not run.
- [12-01-2026] Review fixes on `feat/feature-match-mp-play-tables` (WLD-413), against official 3.4
  `onBattleStop` and `onWorldPlayerChangeEvent`: a stop queues its clear behind the settle event,
  whose seam handler feeds the settle to every player before it reads the finished watchers, so
  `MP_PLAY_GROUP_STATISTIC` watchers progress and count at a win outside Lua too; a leave
  interrupts a direct battle while more than one player stays; a battle keeps watching leaves until
  its queued clear runs. Tests failed first against `todo!()` stubs. In-game checks under WLD-413,
  not run.
- [12-02-2026] (18:48:00) Table readers on `feat/world-home-play-table-readers`: the co-op gallery
  prepare (WLD-418) and the multistage unload hold (WLD-419). Tests failed first against `todo!()`
  stubs. Not run in game.
- [12-02-2026] (22:36:52) A seal ending because its gadget leaves (WLD-391) handles
  `EVENT_SEAL_BATTLE_END` at once, from a `leaving` hook ahead of world-group's, so the end
  trigger's condition still finds the seal in its group (official `onBeforeLeaveScene` and
  `battleEnd`). Other ends stay queued, as under "Seal battles". Test seen failing first. In-game
  check under WLD-391, not run.
- [12-02-2026] (18:23:52) Review fixes for the leaving seal end: the listing claim is limited to
  direct despawns, the WLD-391 leave check moved to group 133007230's loss path, and the new test
  asserts the end trigger runs inside the despawn. Not run in game.
- [12-03-2026] (00:25:00) WLD-420 on `feat/world-play-battle-team-entity`, as designed under "Scene
  play battle team entity, born moves and rewards": the play team entity and its notifies, the
  init's co-op switch and born move, the count's and the out of region pull back, the safe point at
  an interrupt and the direct-to-bag reward. Tests failed first against `todo!()` stubs. The reborn
  point stays unbuilt. Not run in game.
- [12-03-2026] (01:35:00) Review fixes on `feat/world-play-battle-team-entity` (WLD-420), against
  official 3.4 `Scene::onPlayerLeaveWorld`, `transferPlayersToBornPos`, `setPlayerLocation` and
  `tryGrantReward`: a play team entity survives its player's scene changes and is deleted with a
  `DelScenePlayTeamEntityNotify` when its player leaves the world; the born move skips offline
  and entering players; the safe point is saved for an owner in another scene; the reward cuts
  each line to its stack, lists what was added and takes the source activity's drop limit,
  saved on the play record; a GM win or lose needs a running battle. Tests failed first. Not
  run in game.
- [12-03-2026] (02:40:00) Second review fixes on `feat/world-play-battle-team-entity` (WLD-420):
  the settle lists the stack-cut lines (official's add never fails), the play record saves the
  activity's schedule (`ScenePlaySourceBin.param`) and the limit reads its activity from the
  calendar, a pack without activity tables gives no limit, and an owner in a domain at the
  interrupt returns to the safe point on quitting it. Tests failed first. Not run in game.
- [12-03-2026] (03:05:00) Halfway joins and leaves on `feat/world-play-mp-halfway-join`, against
  official 3.4 `BaseScenePlayBattle::onWorldPlayerChangeEvent`, `onWorldMpModeChangeEvent`,
  `tryGrantReward`, `GadgetCruciblePlay::onWorldPlayerChangeEvent`, `onPlayerJoin` and
  `onPlayerExit`: the scene play joins, exits, halfway team entity and rewards (WLD-413, WLD-420)
  and the crucible play's (071, FEA-386) were already built; the scene play battle's mp-mode
  observer is now built, as "Scene play battle joins" says, and the gadget play's stale "not
  built" line is corrected. Tests failed first against a `todo!()` stub. In-game check under
  WLD-413, not run.
- [12-03-2026] (03:55:00) Review fixes on `feat/world-play-mp-halfway-join`: 033's `quit_now`
  interrupts scene play battles before stopping galleries, as official; the single-world test
  also checks the interrupted result, and a battle stopped but not yet cleared is left to its
  clear. That test passes without the running filter too, as `interrupt` refuses Stop itself.
- [12-03-2026] (04:20:00) WLD-420's reborn point on `feat/world-play-reborn-point`, as designed
  under "Scene play battle team entity, born moves and rewards": 041's `NearestReborn` on the
  battle's scene, written at the prepare, the stop and the clear, read by `revive_destination`
  between the last valid position and the gallery's override. Tests failed first against `todo!()`
  stubs. Not run in game.
- [12-03-2026] (00:08:08) Stale lines on `docs/stale-plan-lines-a21`, docs only: the bounce
  conjuring co-op leaver's match punish is built (`force_quit_match`, banned from the game seam's
  `bounce_conjuring.rs`). Still open: the scene play battle's reborn point.
- [12-03-2026] (01:12:00) The scene play battle's all-avatar-die observer on
  `feat/world-play-all-avatar-die`, against official 3.4
  `BaseScenePlayBattle::onWorldAvatarDieEvent` and `Avatar::onDie`: a team wipe raises
  `EVENT_SCENE_MP_PLAY_ALL_AVATAR_DIE` with the dead player's uid to each battle from the init
  to the start, as "Scene play battle joins" says; the script decides the fail. The doubled "Not
  built" paragraph under "Scene play battles" is merged. Tests failed first against a `todo!()`
  stub. In-game check under WLD-413, not run.
- [12-03-2026] Review fixes on `feat/world-play-all-avatar-die`: the all-avatar-die observer
  and the seal's lone team death read 043's `AvatarDied::team_wiped`, so a drown or abyss wipe
  of several avatars raises `EVENT_SCENE_MP_PLAY_ALL_AVATAR_DIE` once, as official; the
  galleries' team check is 043's `all_avatars_dead` (any life state but alive is dead) and
  `team.rs` is gone. Tests failed first. In-game check under WLD-413, not run.
- [12-03-2026] Tower defense settles on `feat/world-play-tower-defense-settles`, as "Tower
  defense settles" designs: a mechanicus play counts its kills and grants each kill's score to
  every play player, and its dungeon settle raises `MechanicusDungeonSettled` per play player (a
  cancel raises none); the chess settle carries the towers standing at the end. The start needed
  no code: the pack's `Common/TowerDefense_Challenge` inits the play. Tests failed first.
  In-game checks under QST-181, not run.
- [12-03-2026] Review fixes on the same branch: a player entering a running mechanicus play's
  scene joins it at the initial points and hears the stage (official `onPlayerEnter`), so a late
  co-op joiner gets kill points and the settle; the teach level comes from
  `MechanicusExcelConfigData.teachDifficultLevel`, the 1000 floor only without the file. Tests
  failed first. In-game check under WLD-348, not run.
- [12-03-2026] (04:50:00) Client recovery on `feat/protocol-client-recovery-batch-12-03` (WLD-344, PRO-184): the 7.2
  client has no class for `GalleryBalloonScoreNotify`, `GalleryFallScoreNotify` and
  `GalleryBrokenFloorFallNotify` (009 12-03), so the seven Stage A score notifies stay on the
  base schema; a blocker that cannot be obtained (7.2 behaviour).
- [12-03-2026] (12:20:00) On `fix/proto-v72-cmd-id-recovery` (009 12-03): the hide and seek reply
  ids stay unplaced; no client read tells the eight candidates apart, so
  WLD-347's waiting line moves to its 079 entry "Hide and seek reply command ids", a limited
  event that never reruns.
- [12-03-2026] (12:07:54) On `feat/game-waiting-builds-b`, docs only: WLD-202's Aster check loads
  group 133001413 with 034's `dynamicgroup reg 133001413` (official GM `DYNAMICGROUP REG`), so it
  no longer waits on a build. In-game check under WLD-202, not run.
- [12-03-2026] (22:57:00) AREA-PUSH on `fix/game-area-pushback-and-heat-bar` (WLD-352): client 4
  kept scene play 2's battle from a 21:13Z run (Start, never stopped: the server restarted
  mid-battle) through relogs onto uids 28, 29 and 26, so its limit region 32001 boxed them all.
  An out-of-region report with no battle running now ends the client's battle. Tests seen failing
  first. In-game check under WLD-352, not run.
- [12-04-2026] (10:12:00) On `fix/world-scene-play-reborn-point`, docs only (C-22, WLD-413): a
  wipe in the Oceanid battle revives at waypoint 180, as official. `Oceanid_Boss_1_4`'s all-dead
  trigger calls `FailScenePlayBattle` at the last death, official `onBattleStop` sets the state to
  stop at once, and `PlayerScenePlayComp::findNearestRebornPosRot` reads only a battle past init
  up to start, so `rebornTeam` falls through to the nearest unlocked point. The check is reworded;
  the Aster battle has no such trigger, so WLD-420's reborn point check stands.
- [12-04-2026] (10:20:00) Same branch, docs only (WLD-413's ability group check): official
  `onBattleInit` turns the world to co-op (`setIsInMpMode`), which only `internalQuitMpMode`
  undoes, and official `setUpAvatarTeam` syncs the scene team only outside co-op, so a `team set`
  after a battle's init sends `AvatarTeamUpdateNotify` alone and the field keeps the co-op team
  until a relog. Ours matches; the check now sets the team on a fresh login before the battle.
- [12-04-2026] (10:26:00) Same branch, docs only (C-24, WLD-348, WLD-387): dungeon 7001's waves
  need route-bound pool tides (`AutoPoolMonsterTide` with a `point_array_id`), left unbuilt for
  a limited event play; both wave checks are blocked and the domain is a known issue. Its build
  HUD read 71582788:01, about -15 s as an unsigned count, for `begin_time` 2 and `begin_time_ms`
  2047: both are on the scene clock as official 3.4 (`stage_begin_scene_time_`,
  `getSceneTimeMs`), so this is no plain field error. Client recovery: the clock the 7.2 HUD
  counts `begin_time_ms` against.
- [12-24-2026] (01:06:14) `fix/stygian-attack`: a scene despawned with its last player takes its
  galleries' ability groups off them. The leave queues `LeftScene` and despawns the scene at once,
  so the event found no gallery and a prepare gallery's groups stayed on until a logout. Players
  already in another scene keep theirs. The other holders of groups either keep them on the player
  or have a leave hook of their own.
- [12-30-2026] (07:00:00) Musket galleries (WLD-474). From the 7.3 client: `GalleryPreStartNotify` opens the page
  `InLevelMusketChallengePage`, and `GalleryStopNotify` closes one page of that kind with the page's own `ClosePage`.
  Each start opens a page while the one before still loads, so a script that starts, stops and starts the gallery in one
  tick can leave pages behind. That is the likely cause of the pages that stayed open, not proven on a client: the
  script has to start the gallery once. The client event 2891, which the running gallery raises for a
  `GalleryContextNotify` (28645, 4748 in 7.2) titled `ClosePage`, ends in the same close, and `kinds/musket.rs` sends it
  before every stop as a second try. A context without an entry is dropped. Other titles it reads, unsent:
  `SniperInitPlay` (`groupID`, `configID`), `SniperChangeStage` (`stage`), `SniperUpdateScore` (`playerScore`,
  `npcScore`), `TargetInfo` (`HitNumber`, `MaxNumber`), `StartCountdown` (`StartTimeStamp`, `Duration`). In-game checks
  under WLD-474, not run.
- [01-02-2027] (02:50:00) The gun fight at the robots (WLD-477). From the 7.3 client: the page `InLevelRobotAbyssalPage`
  reads its state from the running gallery, which a `GalleryInitNotify` creates, `GalleryStartNotify` starts and
  `GalleryContextNotify` fills. A client that reconnects makes it anew from `GetAllSceneGalleryInfoRsp`, whose
  `SceneGalleryInfo.context_info` holds the same contexts, so `fill_info` puts the state there (7.3 only, the 7.2 field has no name yet).
  The title `SniperEndPhase` (`Phase`) ends an act, once each. Any other title replaces the whole state from the first
  entry: `Health` (of 100), `Injury`, `HUDSTATE`, `HEALTHBAR`, `FIRESTATE`, a key left out reading 0 or off.
  `FIRESTATE` gates the shot. `kinds/robot_sniper.rs` keeps the state and sends it whole.
  - The title `SniperState` is ours, as the client compares with `SniperEndPhase` alone.
  - Group 220293001 has to start the gallery and send the state. What a hit takes (`SLC_WildHunt_Attack`) is not in the
    client, nor is the row's team ability `Activity_TargetShooting_Shoot_TeamAbility_V2`.
  - Tests seen failing first. Not run in the game.
