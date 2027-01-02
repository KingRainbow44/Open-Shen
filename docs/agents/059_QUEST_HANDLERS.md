# Human - Quest Handlers

"Design fully, mark newer quests blocked"

"World / player / features"

"Pure logic, outbox + events"

"World first"

---

# Agent - Quest Handlers

## Scope

The three handler families of `crates/open-shen-player-quest`: conditions (accept checks), contents
(finish and fail progress) and execs (effects run on begin, finish and fail). Each family is a
table of plain functions keyed by the type enum from `open-shen-resources`. Also here: the
`QuestTrigger` input enum that world and leaf events are translated into, the quest intents that
reach the world, the refresh keys that decide which quests re-check after a change, the
catalog of every 3.4 type with its 7.2 usage, inputs, driver and stage, the rule by which types
added after 3.4 are recovered from the 7.2 client, and the failed-exec counters.

Left to other plans: the quest state machine, operation queue, rows and startability gate
(`058_QUEST_CORE`); talk execs, giving, bargain, daily task, hangout and personal line state that
some handlers read or call (`060_QUEST_TALK_TASKS`); the executors of the intents and the routes
that build `QuestTrigger` values (`032_GAME_SEAM`).

Rule ("No invented quest logic"): a 3.4 type is implemented from the official 3.4 code. The 7.2
client knows 195 cond, 116 content and 141 exec names; the 97 cond, 35 content and 66 exec names
added after 3.4 have no official source, so each is recovered from the 7.2 client and the 7.2
data where its meaning is unambiguous, and runs as a handler marked `Recovered`. A type that
cannot be recovered gets no handler and blocks every main quest that uses it
(058 `BlockReason::Unsupported`); `quest-report` lists it. Nothing is guessed.

## Depends on

- 058_QUEST_CORE: `QuestBook`, `QuestOp`, `push`, `ContentUpdate` (defined here), `QuestFacts`,
  `QuestTables`, `QuestCond`, `QuestContent`, `QuestExec`, `TypeName`, `LogicType`,
  `set_global_var`, `Startability`, `BlockReason`, `HandlerKind`.
- 017_RESOURCES_TABLES: the enums `QuestCondType`, `QuestContentType`, `QuestExecType`, written
  with 058's row task, every 7.2 name, string-parsed per 017's enum rule.
- 032_GAME_SEAM: `QuestTrigger` and the intent names `RefreshGroupSuite`, `RegisterDynamicGroup`,
  `UnregisterDynamicGroup`, `RefreshWorldQuestFlowSuite`, `NotifyGroupLua`, `SetSceneTag`, `ChangeLevelTag`, `SetWeatherArea`,
  `LockGameTime`. 032 typed two fields with world-group types (`SuiteRef`, `LuaEvent`), which this
  crate may not name; they become `QuestSuite` and `QuestLuaEvent` here and the executor
  translates (agent; 032 to reconcile).
- 054_PLAYER_BASIC: `PlayerEvent`, `PlayerEventKind`, `set_prop`, `PlayerProp::{IsFlyable,
  IsTransferable, IsGameTimeLocked}`, `open_state::set`, intent `AddAvatarEnergy`. The revive and
  the talk exec's transfer use this crate's `ReviveTeam` and `TransferToScenePoint` instead.
- 039_WORLD_SCENE_CORE: the game clock and its lock, reached through this crate's `SetGameTime`
  and `LockGameTime` intents; `LeftQuestSceneRange { uid, quest }` from the range executor.
- 055_PLAYER_ITEM: `item::count`, `ItemHistory`, `Cost`, `check_cost`, `pay`, `ActionReason`.
- 056_PLAYER_AVATAR: `trial::{grant, remove, remove_by_grant}` with `TrialId` and
  `TrialGrant::Quest { main_quest }`; `depot::{check_change_element_to, check_set_depot,
  change_element, element, unlocked_elements}`; `avatar::by_guid`.
- 057_PLAYER_TEAM_PROGRESS: `team::{lock, unlock}` with `TeamLockBy::Quest(MainQuestId)`,
  `team::current_avatar(&World, Entity) -> Option<Guid>`, `scene_progress::{record_point,
  lock_point, unlock_point, set_point_hidden, unlock_area, set_map_area, set_force,
  unlock_scene, lock_scene, is_point_unlocked}` with `PointVisibility`, `ForceState` and
  `MapAreaState`.
- 030_GAME_RUNTIME: the bootstrap crate's metrics registry, exported on `/metrics`;
  `ProcessResources::quest_exec_failures`, which `WorldPreset::insert` clones into every world.
- 022_SERVER_FACADE: the metric naming rule (`open_shen_<server>_<what>`, `_total` on counters).
- Events translated by 032 routes into `QuestTrigger` (names from the written plans): 039
  `GameHourPassed`, `SceneTagChanged`, `LevelTagChanged`; 041 `EnteredScene`, `LeftScene`,
  `TransPointUnlocked`; 043 `AllAvatarsDead`, `SkillCast`; 046 `GroupTriggerFired`,
  `GroupMonstersCleared`, `PlayerEnteredRegion`; 048 `GadgetStateChanged`, `GadgetInteracted`,
  `ChestOpened`, `WorktopSelected`, `GadgetDied`; 049 `MonsterDied` (032 turns it into the
  `KillMonster` trigger); 050 `DungeonStarted`, `DungeonSettled`; 041 `TransferFinished` for
  `ANY_MANUAL_TRANSPORT`; 039 `LeftQuestSceneRange`.

## Design

### Module layout

Superseded in part by the slice A build (see Progress): contents live in `content.rs` with `content/`
`client.rs`, `group.rs`, `items.rs`, `player.rs`, `quest.rs`, `scene.rs`; conds in `cond/`
`items.rs`, `player.rs`, `state.rs`, `vars.rs`; world reads in `reads.rs`; no `refresh.rs`.

```
crates/open-shen-player-quest/src/
  cond.rs          CondHandler, CondCx, CONDS, eval_conds
  cond/            one file per group: state.rs vars.rs items.rs player.rs facts.rs tasks.rs leaf.rs
  content.rs       ContentHandler, ContentMode, CONTENTS, ContentUpdate, apply_update, refresh
  content/         event.rs state.rs client.rs tasks.rs leaf.rs
  exec.rs          ExecHandler, ExecCx, EXECS, run_execs, ExecParams, ExecError,
                   QuestExecFailures
  exec/            quest.rs items.rs progress.rs avatar.rs world.rs tasks.rs leaf.rs
  trigger.rs       QuestTrigger, TriggerKind, trigger()
  refresh.rs       RefreshKey, QuestIndex
  intent.rs        every quest intent
```

### Handler tables

Superseded in part by the slice A build (see Progress): `ContentHandler` carries `update` (an
`Option<Step>` of `Add`, `Set` or `Sub`) and an optional `refresh` instead of `ContentMode`, and
`CondHandler` has no `on` field.

One shape per family, no traits: a static slice sorted by kind, searched by binary search, with a
test that the slice is sorted and has no duplicates (agent).

```rust
/// What a handler needs beyond this crate; the gate blocks the quest when it is missing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Needs { Core, Plugin(&'static str) }

/// Official: transcribed from the 3.4 code. Recovered: a post-3.4 type, rule from the 7.2 client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provenance { Official, Recovered }

pub struct CondHandler {
    pub kind: QuestCondType,
    pub needs: Needs,
    pub provenance: Provenance,
    pub on: &'static [RefreshKey],          // changes that re-run accept checks for this kind
    pub eval: fn(&CondCx, &QuestCond) -> bool,
}

pub struct ContentHandler {
    pub kind: QuestContentType,
    pub needs: Needs,
    pub provenance: Provenance,
    pub mode: ContentMode,
}

pub enum ContentMode {
    /// Progress grows by the returned step when a matching trigger arrives.
    Event { on: TriggerKind, step: fn(&QuestContent, &QuestTrigger) -> Option<u32> },
    /// Progress is recomputed from state on start, at login and after each listed change.
    State { on: &'static [RefreshKey], eval: fn(&CondCx, &QuestContent) -> u32 },
    /// Only `AddQuestContentProgressReq` moves it (FINISH_PLOT, NOT_FINISH_PLOT).
    Client,
}

pub struct ExecHandler {
    pub kind: QuestExecType,
    pub needs: Needs,
    pub provenance: Provenance,
    pub run: fn(&mut ExecCx, &QuestExec) -> Result<(), ExecError>,
}

pub(crate) static CONDS: &[CondHandler];
pub(crate) static CONTENTS: &[ContentHandler];
pub(crate) static EXECS: &[ExecHandler];
pub fn cond_handler(kind: QuestCondType) -> Option<&'static CondHandler>;
pub fn content_handler(kind: QuestContentType) -> Option<&'static ContentHandler>;
pub fn exec_handler(kind: QuestExecType) -> Option<&'static ExecHandler>;
```

A type with no entry is unsupported; 058's gate turns that into `BlockReason::Unsupported`, and
`Needs::Plugin(name)` with the plugin absent from 020's registry into `BlockReason::NeedsPlugin`.
A `Recovered` entry passes the gate like an official one; 058's report lists the mains that use
one. Landing a stage or a recovery means adding entries; nothing else changes.

### Contexts

```rust
pub struct CondCx<'w> {
    pub world: &'w World,
    pub player: Entity,
    pub main: MainQuestId,          // the parent whose quest vars QUEST_VAR_* read
    pub raised: Option<&'w Raised>, // the event being processed, for event-param conds
}
/// COMPLETE_TALK and LUA_NOTIFY accept conds hold only while their event is being raised.
pub enum Raised { Talk(TalkId), Lua(Arc<str>) }

pub struct ExecCx<'w> {
    pub world: &'w mut World,
    pub player: Entity,
    pub uid: Uid,
    pub quest: QuestId,
    pub main: MainQuestId,
}

pub struct ExecParams<'a>(&'a [Box<str>]);
impl ExecParams<'_> {
    pub fn u32(&self, i: usize) -> Result<u32, ExecError>;
    pub fn i32(&self, i: usize) -> Result<i32, ExecError>;
    /// "a,b;c,d" style lists the data uses for batches and group suites.
    pub fn pairs(&self, i: usize) -> Result<Vec<(u32, u32)>, ExecError>;
    pub fn list(&self, i: usize, sep: char) -> Result<Vec<u32>, ExecError>;
}

#[derive(Debug, thiserror::Error)]
pub enum ExecError {
    #[error("param {index} is {raw:?}, expected {want}")]
    BadParam { index: usize, raw: Box<str>, want: &'static str },
    #[error("target refused: {0:?}")]
    Refused(Retcode),
}
```

### Evaluating conditions

Superseded in part by the slice A build (see Progress): accept checks run where official calls
`tryAcceptQuestByCond`, through `trigger::accept_by_cond`; only `PACK_HAVE_ITEM` narrows by its
item, every other kind tries all its candidates.

```rust
/// LogicType rules from 058; an unsupported kind holds, as official `checkCond`'s `default:`.
pub fn eval_conds(cx: &CondCx, comb: LogicType, conds: &[QuestCond]) -> bool;
```

The `default:` reading is official; `[game.quest] strict_unsupported_cond` (player-quest's
`QuestConfig`, off by default) reads an unsupported or unknown kind false instead, stricter than
official. The gate still blocks a main using one (058), so the default matters for a live parent's
later steps and forced chains. Contents have no such default: official moves progress only on a
matching event, so a content kind with no handler never moves.

Accept checks run (official `tryAcceptQuestByCond(type, param)`) when a change named in a cond
handler's `on` happens: 058 looks up `QuestTables::by_accept_cond[(kind, first param)]` for each
kind listening on that key and pushes `Accept { source: Cond }` for each candidate. A change with
no natural first param (level, items held) checks every candidate of the kind. After login 058
also checks every quest once with `QUEST_COND_NONE` semantics (all kinds).

### Applying contents

Superseded in part by the slice A build (see Progress): the input is `ContentEvent`, queued as
`QuestOp::Update` (no `ContentUpdate` or `InternalTrigger`); every live `Unfinished` quest is
scanned, nothing caps a counter, and `refresh_quest` runs on start and at login only.

```rust
pub enum ContentUpdate { External(QuestTrigger), Internal(InternalTrigger) }

/// For each live Unfinished quest indexed under the trigger's kind: step each matching finish and
/// fail content, cap at target, notify, then check finish and fail.
pub(crate) fn apply_update(world: &mut World, player: Entity, update: &ContentUpdate);
/// Recompute every State content of the quests indexed under `key`.
pub(crate) fn refresh(world: &mut World, player: Entity, key: RefreshKey);
```

Rules:

1. Target of a content is `max(count, 1)` (058). An `Event` step adds; a `State` eval sets the
   counter to `min(eval, target)`; the content holds at `counter >= target`.
2. Counters only change while the quest is `Unfinished`. A guest in another player's world
   updates only quests whose main quest allows it (058 single-mode rule).
3. Changed counters go out in one `QuestProgressUpdateNotify { quest_id, finish_progress_list,
   fail_progress_list }` per quest per update, before any state change of that quest.
4. Finish is checked before fail, both through `eval_conds`-style logic over `finish_cond_comb`
   and `fail_cond_comb` (finish wins, 058).
5. Default param match is `params[0] == event param`; the table lists the exceptions
   (`param_str` keys, lists, two-param matches), per the official `Quest::isParamMatch`.

### Running execs

```rust
/// Data order; a failing exec logs warn! with quest id, exec index and error, and the rest run.
pub(crate) fn run_execs(world: &mut World, player: Entity, quest: QuestId, execs: &[QuestExec]);
```

The official server logs and continues on a bad exec (agent, verify `Quest::execAction`); a quest
never stalls half-way through its exec list. A parent's own execs (058's parent finish, fail and cancel) go
through the same `run_execs` as quest 0, as official `ParentQuest::execAction` passes no quest.
Execs that change other quests push `QuestOp`s, so
their effects follow the current op (058). Execs that touch the world push an intent; 032 runs
intents in the same settle (accepted ruling: quest group actions run in the same settle).

Every failed exec is also counted for operators:

```rust
/// One per process: 030's preset clones it into every world, all clones share the table.
#[derive(Resource, Clone, Debug, Default)]
pub struct QuestExecFailures(Arc<Mutex<BTreeMap<(MainQuestId, QuestExecType), u64>>>);
impl QuestExecFailures {
    pub fn record(&self, main: MainQuestId, kind: QuestExecType);
    pub fn snapshot(&self) -> BTreeMap<(MainQuestId, QuestExecType), u64>;
}
```

`run_execs` reads the world's `QuestExecFailures` resource and calls `record` beside its `warn!`.
030's `ProcessResources` holds the one value (022's `GameBuilder::build` creates it) and its
`WorldPreset` clones it into every world, so every clone records into the same table. `run_execs`
also increments the counter `open_shen_game_quest_exec_failures_total` (022's
`open_shen_<server>_<what>` rule, the game server's name) labelled `exec` (the type name; quest
ids stay out of the labels to bound their number) in the bootstrap crate's metrics registry
(030), exported on `/metrics`. The per-quest table is read by 058's `report_live`
(`quest-report --live`). A `std::sync::Mutex` is enough: it is taken once per failure, never
across an await.

### Triggers

Superseded in part by the slice A build (see Progress): `QuestTrigger` holds only the variants with
a built route (`trigger.rs`); there is no `TriggerKind` or `InternalTrigger`, player-core events
and plot progress become `ContentEvent`s.

```rust
/// Every input that moves a content or re-runs an accept check. Built by 032 routes for world
/// events, by this crate for player-core events, by leaves for their own events.
#[derive(Clone, Debug, PartialEq)]
pub enum QuestTrigger {
    // world, through 032 routes
    EnterScene { scene_id: SceneId, world: WorldOwner, kind: SceneKind },
    LeaveScene { scene_id: SceneId },
    EnterRegion { scene_id: SceneId, region_id: u32 },
    LeaveRegion { scene_id: SceneId, region_id: u32 },
    LeaveQuestSceneRange { quest: QuestId },
    UnlockTransPoint { scene_id: SceneId, point_id: PointId, point_type: u32 },
    ManualTransport { scene_id: SceneId, point_id: PointId },
    /// From 049's `MonsterDied`.
    KillMonster { monster_id: MonsterId, group_id: GroupId, config_id: ConfigId },
    GadgetState { group_id: GroupId, config_id: ConfigId, gadget_id: GadgetId, state: u32 },
    InteractGadget { gadget_id: GadgetId },
    /// From 048's `GadgetDied`.
    GadgetDestroyed { group_id: GroupId, config_id: ConfigId },
    OpenChest { gadget_id: GadgetId },
    WorktopSelect { scene_id: SceneId, group_id: GroupId, config_id: ConfigId },
    GroupTrigger { group_id: GroupId, config_id: ConfigId },
    GroupCleared { group_id: GroupId },
    GameHour { day: u32, hour: u32 },
    TeamDead,
    SkillCast { skill_id: u32 },
    EnterDungeon { dungeon_id: DungeonId, kind: DungeonKind },
    DungeonFailed { dungeon_id: DungeonId },
    DungeonStatue { dungeon_id: DungeonId },
    EnterVehicle { gadget_id: GadgetId },
    // leaves call trigger() themselves
    TowerLevel { floor: u32, level: u32 },
    ActivityTrigger { trigger_id: u32, outcome: ActivityOutcome },
    GcgLevelSettle { level_id: u32, won: bool },
    GcgExpOverflow,
    RecipeUnlocked { recipe_id: u32 },
    FishingSucc { fish_id: u32, furniture: bool },
    UseWidget { widget_id: u32 },
    Capture { capture_id: u32, tags: Vec<u32>, materials: Vec<ItemId> },
    SealBattle { id: u32, result: Arc<str> },
    Irodori { kind: IrodoriKind, theme_id: u32 },
}

pub enum SceneKind { World, Room, Dungeon, Home, Other }
pub enum WorldOwner { Own, Other }
pub enum DungeonKind { Normal, Rogue }
pub enum ActivityOutcome { Update, Failed }
pub enum IrodoriKind { FlowerCombination, PoetryMinProgress, PoetryFilled }

/// The discriminant, used by the index.
pub enum TriggerKind { /* one per variant above */ }

/// The single public entry: pushes `QuestOp::Update` and the accept checks the trigger implies.
pub fn trigger(world: &mut World, player: Entity, trigger: QuestTrigger);
```

Player-core events never become `QuestTrigger`s: this crate subscribes to `PlayerEvent` and turns
each kind straight into `refresh(RefreshKey::..)` or an internal update (agent), since no route is
needed on the same side. Quest-internal and 060 inputs (talk, giving, bargain, hangout, vars, time
vars, `ADD_QUEST_PROGRESS`) call `apply_update` or `refresh` with internal variants
`InternalTrigger`:

```rust
pub(crate) enum InternalTrigger {
    Talk(TalkId),
    Plot { kind: QuestContentType, plot_id: u32, add: u32 },   // AddQuestContentProgressReq
    Giving(u32),
    Bargain { id: u32, outcome: BargainState },                 // 060
    CoopPoint { coop: u32, point: u32 },
    AddProgress { id: u32, count: u32 },
}
```

### Refresh keys and the index

Superseded by the slice A build (see Progress): neither `RefreshKey` nor `QuestIndex` exists.

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RefreshKey {
    QuestState, QuestVar(MainQuestId), GlobalVar, TimeVar, Items, Level, OpenState,
    Scene, Region, LevelTag, Climate, TransPoints, Areas, DungeonRecords, Gadget, Avatar,
    Giving, DailyTask, Coop, PersonalLine, Bargain, ActivityFacts, CityFacts, GcgFacts,
    Trigger(TriggerKind),
}

#[derive(Component, Default)]
pub(crate) struct QuestIndex {
    by_trigger: BTreeMap<TriggerKind, BTreeSet<QuestId>>,
    by_refresh: BTreeMap<RefreshKey, BTreeSet<QuestId>>,
}
```

Built on `PlayerPhase::Spawned` from the live quests; a quest is added on start and dropped on
finish, fail or remove (official `registerEventQuestMap`, `unregisterEventQuestMap`). Facts
changes map to keys in a `Changed<QuestFacts>` react system that diffs the previous copy.

### Intents (`intent.rs`)

Superseded in part by the slice B build (see Progress): no `QuestSuite`, `RefreshGroupSuite`
carries a suite (0 lets the group pick); `NotifyGroupLua` carries the quest and a `QuestLuaEvent`
of `Started`, `Finished` or `Failed`; `TagOp` is `Add` or `Del`; `ChangeLevelTag` has no scene
(the level tag row names it); `SetGameTime` has no extra days; `SetWeatherArea` carries an
`AreaState` (official opens on any non-zero state).

Each implements 020's `Intent` and carries `uid`; 032 registers every executor, world targets
and leaf targets alike. The list below covers the official exec types; each post-3.4 exec type
recovered later that needs a world call no listed intent covers adds its own intent here, and 032
its executor under mechanism 2.

```rust
pub enum QuestSuite { Next, Index(u32), Random(Vec<u32>) }
pub enum QuestLuaEvent { QuestStart(QuestId), QuestFinish(QuestId), Notify { param: u32 } }

pub struct RefreshGroupSuite { pub uid: Uid, pub scene_id: SceneId, pub group_id: GroupId,
                               pub suite: QuestSuite }
pub struct RefreshGroupMonster { pub uid: Uid, pub group_id: GroupId }
pub struct RegisterDynamicGroup { pub uid: Uid, pub scene_id: SceneId, pub group_id: GroupId,
                                  pub revise_level: u32, pub suite: InitSuite }
pub enum InitSuite { Refresh, Keep }   // REGISTER_DYNAMIC_GROUP refreshes, the _ONLY exec keeps
pub struct UnregisterDynamicGroup { pub uid: Uid, pub scene_id: SceneId, pub groups: Vec<GroupId>,
                                    pub unload: GroupUnload }
pub enum GroupUnload { Now, WhenOutOfRange }   // official is_force_unload true or false
pub struct RefreshWorldQuestFlowSuite { pub uid: Uid, pub scene_id: SceneId,
                                        pub group_id: GroupId, pub suite: u32, pub force: bool,
                                        pub load: FlowGroupLoad }
pub enum FlowGroupLoad { IfMissing, ActiveOnly }   // the plain exec, the builtin one
pub struct CreatePatternGroup { pub uid: Uid, pub scene_id: SceneId, pub pattern_id: u32,
                                pub main: MainQuestId }   // official passes a pattern id
pub struct RemovePatternGroup { pub uid: Uid, pub scene_id: SceneId, pub group_id: GroupId }
pub struct NotifyGroupLua { pub uid: Uid, pub scene_id: SceneId, pub group_id: GroupId,
                            pub event: QuestLuaEvent }
pub struct SetSceneTag { pub uid: Uid, pub scene_id: SceneId, pub tag: u32, pub op: TagOp }
pub enum TagOp { Add, Del, Reload }   // 032 maps it to 039's TagOp (Del is Remove)
pub struct ReloadTerrain { pub uid: Uid, pub scene_id: SceneId }   // RELOAD_SCENE_TAG
pub struct ChangeLevelTag { pub uid: Uid, pub scene_id: SceneId, pub level_tag: u32 }
pub struct SetWeatherArea { pub uid: Uid, pub area_id: u32, pub state: AreaState }
pub enum AreaState { Open, Closed }   // 032 calls 039's open_weather_area or close_weather_area
/// 032 calls 039's `modify_climate_area(world, scene_id, area_id, climate_type, 0.0)`.
pub struct SetClimateArea { pub uid: Uid, pub scene_id: SceneId, pub area_id: u32,
                            pub climate_type: u32 }
pub enum QuestLock { Free, Locked }   // 032 maps it to 039's TimeLock
pub struct LockWeather { pub uid: Uid, pub lock: QuestLock }
pub struct LockGameTime { pub uid: Uid, pub lock: QuestLock }
/// 032 calls 039's `set_game_time(world, minute_of_day, extra_days)` for the player's world.
pub struct SetGameTime { pub uid: Uid, pub minute_of_day: u32, pub extra_days: u32 }
pub struct RegisterQuestSceneRange { pub uid: Uid, pub quest: QuestId, pub scene_id: SceneId,
                                     pub center: Vec3, pub radius: f32 }
pub struct UnregisterQuestSceneRange { pub uid: Uid, pub quest: QuestId }
// executed by 032 through a leaf function: 062 and 069
pub struct SetActivityCondState { pub uid: Uid, pub activity_id: u32, pub cond_id: u32,
                                  pub state: CondActive }                            // 062
pub enum CondActive { Active, Inactive }
pub struct SetAranaraCollection { pub uid: Uid, pub collection_type: u32, pub id: u32,
                                 pub state: u32 }                                       // 069
// blocked: no world plan has a bored play entry point yet (051 defines none)
pub struct OpenBored { pub uid: Uid, pub bored_id: u32 }
```

Scene ranges are the `LEAVE_SCENE_RANGE` contents' own params: scene id, radius, and a `param_str`
such as `[3_14832:2449.336,194.600,-2011.861]` holding the centre, which 210 uses follow with
a rotation that is ignored (`[3_13678:2384.473,204.613,-1142.478,0.000,106.232,0.000]`);
registered on start, dropped on finish, fail and remove (official `SceneRangeHelper`), and
registered again on every scene entry while the quest runs, since world-scene drops a range once
left and a relog drops them all (official keeps the helper on the in-memory player). A
`param_str` naming a scene dummy point (`Q10101BookRoute2`, 237 of the 1,004 uses, the only form
official 3.4 reads) is that point's `pos` in the content's scene, found through `WorldReads`'
`dummy_point`, which the game seam installs over 039's `SceneDummyPoints` (official
`SceneRange::getPosFromConfig`, the name untrimmed). A name the scene lacks registers no range and
`isNotInSceneRange` reads it as unmet, both logged (official `addQuestSceneRange fail`). The gate
lets both forms through. No group effect is remembered in `QuestBook`: dynamic registrations are
runtime only in 046, as official, and only the login hooks register again (quest rollbacks and
starts, daily scene tasks).

Intents run after the quest notify that caused them, in the same settle, so their appear notifies
follow it in the batch (058 ordering summary).

### Catalog

Columns: 7.2 uses are occurrences in the 7.2 client's `BinOutput/Quest` (finish and fail
conditions, finish and fail execs) plus fan-seed begin execs; accept uses come from the fan-made
accept seed, talk uses from talk begin conditions (evaluated by the client, 060). Mode and driver
are what the handler reads. Stage is when the driver exists. Ref: `G` Grasscutter has a handler,
`A` AstaPS has one, `-` neither (the 3.4 code is the source in every case).

Selection rule for M5 (agent): every type whose driver is built by the end of M5 (world crates of
M1 to M4, player-core, this crate). By occurrence that is 44,226 of 47,438 content uses (93%) and
22,856 of 26,151 exec uses (87%), and 2,979 of 4,507 main quests fully supported (058). The tasks
of 060 add 3,633; dungeon contents at M7 3,762; leaf types at M8+ 3,879. The mains blocked by
an unsupported type wait on its recovery (below), the type blocking the most mains first, in the
order measured next.

Measured by `quest-report` over the 7.2 pack with this build's handlers (11-20-2026): 4,543 main
quest rows, 102 startable, 4,441 blocked; mains blocked per reason: `NoAcceptData` 4,395,
`Unsupported` 778, `NoFinishData` 248, `NoSubQuests` 36; no startable main runs a recovered
handler. 110 unsupported types block a main; the most: exec `UNLOCK_MIRROR_AVATAR_TEAM` 183,
content `MAIN_COOP_ENTER_SAVE_POINT` 134, exec `SET_MAP_LAYER_UNLOCK_STATE` 101, exec
`SET_IS_GAME_TIME_LOCKED_V2` 60, exec `UNLOCK_AVATAR_TEAM_V2` 45, content
`ACTIVITY_TRIGGER_UPDATE` 34, talk exec `NOTIFY_GROUP_LUA_TALK_FINISH` 27, exec `EXIT_VEHICLE` 26,
exec `ACTIVE_DAMSELETTE_FREE_MOON_PHASE` 24, content `ACTIVITY_TRIGGER_FAILED` 21.

#### Conditions (40 types used by 3.4 code)

| Type | Accept uses | Talk uses | Params | Reads | Stage | Ref |
|---|---|---|---|---|---|---|
| `STATE_EQUAL` | 33261 | 28448 | quest id, state | quest state | M5 | GA |
| `QUEST_GLOBAL_VAR_EQUAL` | 9 | 1423 | key, value | global var | M5 | GA |
| `QUEST_VAR_EQUAL` | 6 | 1022 | index, value | parent quest var | M5 | GA |
| `STATE_NOT_EQUAL` | 4 | 67 | quest id, state | quest state | M5 | GA |
| `PLAYER_LEVEL_EQUAL_GREATER` | 3 | 1 | level | 054 player level | M5 | GA |
| `PACK_HAVE_ITEM` | 0 | 192 | item id, count | 055 `item::count` | M5 | GA |
| `QUEST_GLOBAL_VAR_GREATER` | 0 | 55 | key, value | global var | M5 | GA |
| `QUEST_VAR_GREATER` | 0 | 34 | index, value | parent quest var | M5 | GA |
| `QUEST_VAR_LESS` | 0 | 34 | index, value | parent quest var | M5 | GA |
| `ITEM_NUM_LESS_THAN` | 0 | 33 | item id, count | 055 `item::count` | M5 | GA |
| `PLAYER_CHOOSE_MALE` | 0 | 28 | none | 054 born avatar | M5 | - |
| `QUEST_GLOBAL_VAR_LESS` | 0 | 21 | key, value | global var | M5 | GA |
| `OPEN_STATE_EQUAL` | 0 | 5 | open state, value | 054 `OpenStates` | M5 | GA |
| `LUA_NOTIFY` | 0 | 3 | `param[0]` number | the raised key parsed as a number (`LuaNotifyParam`), 0 outside a notify | M5 | GA |
| `SCENE_LEVEL_TAG_EQ` | 0 | 2 | level tag id | fact `level_tags` | M5 | - |
| `AVATAR_CAN_CHANGE_ELEMENT` | 0 | 1 | 1 or 0: whether the current avatar's row has candidate skill depots | 056 current avatar; talk begin conds only (the client evaluates them) | M5 | - |
| `AVATAR_ELEMENT_EQUAL` | 0 | 1 | element | 056 current avatar's energy skill `costElemType`; talk begin conds only | M5 | - |
| `AVATAR_ELEMENT_NOT_EQUAL` | 0 | 11 | element | 056 current avatar's energy skill `costElemType`; talk begin conds only | M5 | - |
| `COMPLETE_TALK` | 0 | 0 | talk id | 060 current talk (client-accept cond) | M5 | GA |
| `CUR_CLIMATE` | 0 | 0 | climate type, climate area (0 any) | 054 climate area props | M8 | - |
| `HISTORY_GOT_ANY_ITEM` | 0 | 0 | item id | 055 obtain history | M5 | GA |
| `PLAYER_ENTER_REGION` | 86 | 0 | group id, region config id | `WorldReads::in_group_region` (the current avatar in that region of the group active in the player's scene), accepted on `QuestTrigger::EnterRegion`; built | M5 | - |
| `TIME_VAR_GT_EQ` | 0 | 0 | main quest id, index, hours | time var, wall clock | M5 | GA |
| `TIME_VAR_PASS_DAY` | 0 | 0 | main quest id, index, days | time var, 054 `DailyRules` | M5 | GA |
| `ITEM_GIVING_FINISHED` | 2 | 26 | giving id | 060 giving | M5+ | GA |
| `ITEM_GIVING_ACTIVED` | 0 | 643 | giving id | 060 giving | M5+ | - |
| `DAILY_TASK_VAR_EQ` | 0 | 32 | task id, index, value | 060 daily task vars | M5+ | - |
| `DAILY_TASK_VAR_GT` | 0 | 9 | task id, index, value | 060 daily task vars | M5+ | - |
| `DAILY_TASK_VAR_LT` | 0 | 3 | task id, index, value | 060 daily task vars | M5+ | - |
| `DAILY_TASK_START` | 0 | 0 | task id | 060 daily task | M5+ | - |
| `MAIN_COOP_ENTER_SAVE_POINT` | 0 | 0 | coop id, save point | 060 hangout | M5+ | - |
| `MAIN_COOP_START` | 0 | 0 | coop id | 060 hangout | M5+ | GA |
| `PERSONAL_LINE_UNLOCK` | 0 | 0 | personal line id | 060 personal line | M5+ | GA |
| `ACTIVITY_COND` | 6 | 0 | activity cond id, 1 met or 2 expired | `WorldReads::activity_cond_met` and `activity_cond_expired` (062 cond states), needs feature-activity; built | M8+ | GA |
| `ACTIVITY_END` | 5 | 0 | schedule id | `WorldReads::activity_schedule_ended` (062 calendar), needs feature-activity; built | M8+ | GA |
| `CITY_LEVEL_EQUAL_GREATER` | 0 | 1 | city id, level | `WorldReads::city_level` (069 `city::level`), needs feature-exploration; built | M8+ | - |
| `ACTIVITY_SCHEDULE_OPEN_AND_COND` | 0 | 0 | schedule id, cond id | `WorldReads::activity_schedule_cond_met` (062 records and calendar), needs feature-activity; built | M8+ | - |
| `ARANARA_COLLECTION_STATE_EQ` | 0 | 0 | collection type, id, state | `WorldReads::aranara_state` (069 `aranara::state`, `None` for an invalid pair), needs feature-exploration; built | M8+ | - |
| `CITY_REPUTATION_REQUEST` | 0 | 0 | none (the accepting quest) | `WorldReads::reputation_request` (069 `request::is_accepted_by_request`), needs feature-exploration; built | M8+ | - |
| `GCG_EXP_OVERFLOW` | 0 | 0 | Invokation level | `WorldReads::gcg_exp_overflow` (074 `is_exp_overflow`), accepted on `GcgExpOverflow`, needs feature-gcg; built | M8+ | - |

#### Contents (79 types used by 3.4 code)

| Type | 7.2 uses | Mode | Params | Driver | Stage | Ref |
|---|---|---|---|---|---|---|
| `COMPLETE_TALK` | 16462 | Event | talk id | 060 talk finish (internal) | M5 | GA |
| `LUA_NOTIFY` | 6801 | Event | `param_str` key | `LuaNotify { key }` (053 `AddQuestProgress`) | M5 | GA |
| `FINISH_PLOT` | 6797 | Client | plot id | `AddQuestContentProgressReq` | M5 | GA |
| `QUEST_STATE_EQUAL` | 3581 | State | quest id, state | quest state change (internal) | M5 | GA |
| `LEAVE_SCENE` | 1997 | State | scene id | `LeaveScene`; fact `scene_id` | M5 | GA |
| `LEAVE_SCENE_RANGE` | 1004 | State | scene id, radius, `param_str` centre | `LeaveQuestSceneRange { quest }` | M5 | - |
| `ANY_MANUAL_TRANSPORT` | 974 | Event | none | `ManualTransport { scene_id, point_id }` | M5 | GA |
| `GADGET_STATE_CHANGE` | 927 | State | gadget state, group id, config id | `GadgetState { group_id, config_id, state }` | M5 | - |
| `ENTER_MY_WORLD` | 872 | Event | none | `EnterScene` with `WorldOwner::Own` | M5 | GA |
| `GAME_TIME_TICK` | 817 | State | `param_str` hour window, days | `GameHour { day, hour }` (039 `GameHourPassed`) | M5 | GA |
| `TEAM_DEAD` | 633 | Event | none | `TeamDead` (043 team wipe) | M5 | A |
| `ADD_QUEST_PROGRESS` | 558 | Event | progress id | exec `ADD_QUEST_PROGRESS` (internal) | M5 | GA |
| `NOT_FINISH_PLOT` | 517 | Client | plot id | `AddQuestContentProgressReq` | M5 | GA |
| `OBTAIN_ITEM` | 468 | State | item id | 054 `ItemsObtained`, `ItemsLost`; 055 count | M5 | GA |
| `QUEST_VAR_EQUAL` | 432 | State | index, value | quest var write (internal) | M5 | GA |
| `QUEST_GLOBAL_VAR_EQUAL` | 320 | State | key, value | global var write (internal) | M5 | - |
| `TIME_VAR_PASS_DAY` | 190 | Event | main quest id, index; days in `param_str` | time var check timer (internal) | M5 | GA |
| `INTERACT_GADGET` | 184 | Event | gadget id | `InteractGadget { gadget_id }` (048) | M5 | GA |
| `TRIGGER_FIRE` | 145 | Event | `TriggerExcelConfigData` id | `GroupTrigger { trigger_id }` (046 `GroupTriggerFired`, scene, group and trigger name looked up as official `findSceneTriggerId`) | M5 | GA |
| `SCENE_LEVEL_TAG_EQ` | 93 | State | level tag id | fact `level_tags` | M5 | - |
| `ENTER_ROOM` | 88 | Event | scene id | `EnterScene` (room scene) | M5 | GA |
| `UNLOCK_TRANS_POINT` | 72 | State | scene id, point id | `UnlockTransPoint`; 057 `is_point_unlocked` | M5 | GA |
| `ITEM_LESS_THAN` | 53 | State | item id | 054 `ItemsLost`, `ItemsObtained`; 055 count | M5 | GA |
| `ENTER_MY_WORLD_SCENE` | 44 | Event | scene id | `EnterScene` with `WorldOwner::Own` | M5 | GA |
| `CLEAR_GROUP_MONSTER` | 40 | Event | group id | `GroupCleared { group_id }` (046 `GroupMonstersCleared`) | M5 | GA |
| `COMPLETE_ANY_TALK` | 31 | Event | `param_str` talk id list | 060 talk finish (internal) | M5 | GA |
| `QUEST_VAR_GREATER` | 31 | State | index, value | quest var write (internal) | M5 | GA |
| `QUEST_STATE_NOT_EQUAL` | 20 | State | quest id, state | quest state change (internal) | M5 | GA |
| `QUEST_GLOBAL_VAR_GREATER` | 16 | State | key, value | global var write (internal) | M5 | - |
| `TIME_VAR_GT_EQ` | 13 | Event | main quest id, index; hours in `param_str` | time var check timer (internal) | M5 | GA |
| `LEAVE_SCENE_RANGE_AND_ROOM` | 8 | State | scene id, radius; `param_str` `"<dummy point>;<room>,<room>"` | `LeaveQuestSceneRange`, `EnterScene`; built | M5 | - |
| `PLAYER_LEVEL_UP` | 8 | State | level | 054 `LevelUp` | M5 | GA |
| `QUEST_VAR_LESS` | 7 | State | index, value | quest var write (internal) | M5 | GA |
| `MONSTER_DIE` | 6 | Event | monster id | `KillMonster` | M5 | GA |
| `DESTROY_GADGET` | 5 | Event | config id | `GadgetDestroyed { group_id, config_id }` (048) | M5 | GA |
| `USE_ITEM` | 5 | Event | item id | 054 `ItemUsed` | M5 | GA |
| `SKILL` | 3 | Event | skill id | `SkillCast { skill_id }` (044) | M5 | GA |
| `OBTAIN_VARIOUS_ITEM` | 2 | Event | `param_str` item id list | 054 `ItemsObtained` | M5 | - |
| `OBTAIN_MATERIAL_WITH_SUBTYPE` | 1 | State | 3.4 material type code | 054 `ItemsObtained`, `ItemsLost`; refresh the held count of the type; built | M5 | - |
| `QUEST_GLOBAL_VAR_LESS` | 1 | State | key, value | global var write (internal) | M5 | - |
| `KILL_MONSTER` | 0 | Event | monster id | `KillMonster { monster_id, group_id, config_id }` | M5 | GA |
| `NICK_NAME` | 0 | Event | none | 054 `ProfileChanged { Nickname }` | M5 | - |
| `OPEN_CHEST_WITH_GADGET_ID` | 0 | Event | gadget id | `OpenChest { gadget_id }` | M5 | - |
| `PATTERN_GROUP_CLEAR_MONSTER` | 0 | Event | pattern group id | `GroupCleared` on a pattern group | M5 | - |
| `UNLOCK_AREA` | 0 | State | scene id, area id | 054 `AreaUnlocked` | M5 | GA |
| `UNLOCK_TRANS_POINT_WITH_TYPE` | 0 | State | scene id, point type | `UnlockTransPoint`; 057 point list | M5 | - |
| `WORKTOP_SELECT` | 0 | Event | `param[0]` 0, `param_str` `"scene,group,config"` | `WorktopSelect { scene_id, group_id, config_id }` (053's `NotifyQuestWorktopSelection`) | M5 | GA |
| `MAIN_COOP_ENTER_SAVE_POINT` | 665 | State | coop id, save point | 060 hangout (internal) | M5+ | - |
| `FINISH_ITEM_GIVING` | 596 | Event | giving id | 060 giving (internal) | M5+ | GA |
| `MAIN_COOP_ENTER_ANY_SAVE_POINT` | 32 | Event | coop id | 060 hangout (internal) | M5+ | - |
| `BARGAIN_FAIL` | 11 | Event | bargain id | 060 bargain (internal) | M5+ | GA |
| `BARGAIN_SUCC` | 11 | Event | bargain id | 060 bargain (internal) | M5+ | GA |
| `ITEM_LESS_THAN_BARGAIN` | 3 | State | bargain id | 060 bargain (internal) | M5+ | GA |
| `FAIL_DUNGEON` | 777 | State | dungeon id | `DungeonFailed` (050 settle) | M7 | GA |
| `ENTER_DUNGEON` | 288 | Event | dungeon id | `EnterDungeon` (050 `DungeonStarted`) | M7 | GA |
| `FINISH_DUNGEON` | 22 | State | dungeon id | 054 `DungeonFinished`; 057 records | M7 | GA |
| `ENTER_ROGUE_DUNGEON` | 11 | Event | dungeon id | `EnterDungeon` with `DungeonKind::Rogue` | M7 | - |
| `DUNGEON_OPEN_STATUE` | 0 | Event | dungeon id | `QuestTrigger::DungeonOpenStatue` (seam from 050's `DungeonStatueClaimed`, to the claiming player); built | M7 | - |
| `FINISH_DAILY_DUNGEON` | 0 | Event | dungeon id, unread | `FinishDungeon` (seam from 050's `DungeonSettled`) of a `DUNGEON_DAILY_FIGHT` row; built | M7 | - |
| `FINISH_TOWER_LEVEL` | 0 | Event | floor, level | `QuestTrigger::FinishTowerLevel` (070 calls `trigger`); built | M7 | - |
| `FINISH_WEEKLY_DUNGEON` | 0 | Event | dungeon id, unread | `FinishDungeon` (seam from 050's `DungeonSettled`) of a `DUNGEON_WEEKLY_FIGHT` row (none in 7.2); built | M7 | - |
| `ACTIVITY_TRIGGER_UPDATE` | 67 | State | activity id, key | `QuestTrigger::ActivityTriggerUpdate` (seam from 062's `ActivityTriggerUpdated`, adds 1), refresh `WorldReads::activity_quest_content` (062's count while the record is opening), needs feature-activity; built | M8+ | - |
| `GCG_LEVEL_WIN` | 30 | Event | gcg level id, 1 win or 2 loss | `GcgLevelSettle` (074 on every settle), needs feature-gcg; built | M8+ | - |
| `ACTIVITY_TRIGGER_FAILED` | 21 | Event | activity id | `QuestTrigger::ActivityTriggerFailed` (sets 1), needs feature-activity; built, but 062's delivery kind that raises it is not | M8+ | - |
| `ENTER_MY_HOME_WORLD` | 17 | Event | home scene id list in `param_str` | `EnterScene` with `Entered::MyHomeWorld` (the owner's own home world scene); built | M8+ | - |
| `ENTER_VEHICLE` | 9 | State | vehicle gadget id, 0 for any | `QuestTrigger::EnterVehicle` (seam from 048's `VehicleEntered`), refresh `WorldReads::cur_vehicle` (riding a match sets 1); built | M8+ | GA |
| `FISHING_SUCC` | 4 | Event | param 0: 1 refuses a furniture fish, 2 refuses any other, else any; an empty list never counts (official); param 1 unread | `QuestTrigger::FishingSucc` (069's seam on each caught fish, `furniture` from the fish row's `fishCateId`); +1 | M8+ | - |
| `IRODORI_FINISH_FLOWER_COMBINATION` | 4 | Event | theme id | `QuestTrigger::Irodori` `FlowerCombination` (seam from 062's `IrodoriFlowerThemeFinished`, only its GM finish while the edit request has no 7.2 id), sets 1, needs feature-activity; built | M8+ | - |
| `UNLOCKED_RECIPE` | 4 | Event and refresh | `param_str` recipe id list | `QuestTrigger::RecipeUnlocked` (seam from 068 `RecipeUnlocked`), refresh `WorldReads::recipe_unlocked`, needs feature-craft; built | M8+ | - |
| `IRODORI_POETRY_FINISH_FILL_POETRY` | 3 | Event | theme id | `QuestTrigger::Irodori` `PoetryFilled`, sets 1, needs feature-activity; built, but nothing raises it until `IrodoriFillPoetryReq` has a 7.2 id (062) | M8+ | - |
| `IRODORI_POETRY_REACH_MIN_PROGRESS` | 3 | Event | theme id | `QuestTrigger::Irodori` `PoetryMinProgress`, sets 1, needs feature-activity; built, but nothing raises it until `IrodoriScanEntityReq` has a 7.2 id (062) | M8+ | - |
| `NOT_UNLOCKED_RECIPE` | 3 | Refresh | `param_str` recipe id list | refresh `WorldReads::recipe_unlocked` only, needs feature-craft; built | M8+ | - |
| `CITY_LEVEL_UP` | 2 | Event and refresh | city id, level | `QuestTrigger::CityLevelUp` (seam from 069 `CityLevelChanged`), refresh `WorldReads::city_level`, needs feature-exploration; built | M8+ | - |
| `AVATAR_RENAME_COMPLETE` | 1 | State | rename id (`AvatarRenameExcelConfigData`) | `QuestRenameAvatarReq` (`rename.rs`, adds 1), refresh: the row's avatar was renamed by quest (056's `AvatarRenames`); built | M8+ | - |
| `CAPTURE_USE_MATERIAL_LIST` | 1 | Event | material list, none for any | `QuestTrigger::CaptureSucc` (seam, a `WidgetCaptureAnimalReq` that caught, 072); built | M8+ | - |
| `USE_WIDGET` | 1 | Event | widget material id | `QuestTrigger::UseWidget` (seam, a `WidgetDoBagReq` or `QuickUseWidgetReq` that went through); built | M8+ | - |
| `CAPTURE_SUCC` | 0 | Event | monster id list, none for any | `QuestTrigger::CaptureSucc` (seam, 072); built | M8+ | - |
| `CAPTURE_USE_CAPTURETAG_LIST` | 0 | Event | tag list, none for any; matched against the widget's tags the monster also has | `QuestTrigger::CaptureSucc` (seam, 072); built | M8+ | - |
| `SEAL_BATTLE_RESULT` | 0 | Event | win as 1 or 0, `param_str` `"scene,group,config"` | `QuestTrigger::SealBattle` (seam from world-play `SealBattleEnded`); built | M8+ | - |

Notes on the content table (agent, each to verify against `Quest::isParamMatch` and
`Quest::refreshProgress` in the task that implements it):

- `GAME_TIME_TICK`: `param_str` holds the hour window `start,end` (may wrap midnight) and the
  counter counts distinct game days the player saw inside it (official
  `isGameTimeTickParamMatch`).
- `LEAVE_SCENE_RANGE`: the range is the content's own scene id, radius and centre; 039's
  executor of `RegisterQuestSceneRange` emits `LeftQuestSceneRange { uid, quest }`, which 032
  routes here.
- `KILL_MONSTER` and `MONSTER_DIE` both count kills by monster id; the official difference is
  whether the killer must be the player (`KILL_MONSTER`) or any death counts (`MONSTER_DIE`).
- `OBTAIN_VARIOUS_ITEM` reads its items from `param_str` (`"120223,120224,120225"`), as official
  `rewriteQuestContent` replaces `param` with that list for this type.
- `OBTAIN_ITEM` progress is the held count, not the amount gained, so items held before the quest
  started count at once; `ITEM_LESS_THAN` holds while the held count is below `params[1]`.
- `FINISH_DUNGEON` is state: a dungeon passed before the quest started counts, from 057's records.

#### Execs (74 types used by 3.4 code)

| Type | 7.2 uses | Params | Effect | Stage | Ref |
|---|---|---|---|---|---|
| `ROLLBACK_QUEST` | 3996 | quest id | internal `RollbackParent` (official's dead avatar branch only moves the teleport) | M5 | GA |
| `UNREGISTER_DYNAMIC_GROUP` | 3431 | group list, optional delay flag; a 7.2 third param (27 uses), a quest place, ignored, see Open questions | intent `UnregisterDynamicGroup` | M5 | GA |
| `REFRESH_GROUP_SUITE` | 3020 | scene id, `group;suite` list | intent `RefreshGroupSuite` | M5 | GA |
| `NOTIFY_GROUP_LUA` | 2833 | scene id, group id list | intent `NotifyGroupLua` per group | M5 | GA |
| `ADD_QUEST_PROGRESS` | 1685 | progress id, count | internal `ContentUpdate` | M5 | GA |
| `SET_QUEST_GLOBAL_VAR` | 1624 | key, value | internal `set_global_var` | M5 | GA |
| `REMOVE_TRIAL_AVATAR` | 801 | trial avatar ids | 056 `trial::remove` per id | M5 | GA |
| `DEL_PACK_ITEM` | 586 | item id, count | 055 `check_cost` then `pay`, `QUEST_ACTION` | M5 | GA |
| `DEL_ALL_SPECIFIC_PACK_ITEM` | 410 | item id list | 055 `check_cost` of the held count, `pay` | M5 | A |
| `SET_GAME_TIME` | 409 | hour | intent `SetGameTime` (039 through 032) | M5 | A |
| `LOCK_POINT` | 346 | scene id, point id | 057 `scene_progress::lock_point` | M5 | A |
| `UNLOCK_POINT` | 322 | scene id, point id | 057 `scene_progress::record_point` | M5 | GA |
| `SET_QUEST_VAR` | 319 | index, value | internal | M5 | GA |
| `SET_WEATHER_GADGET` | 316 | weather area id, state | intent `SetWeatherArea` | M5 | A |
| `INC_QUEST_GLOBAL_VAR` | 285 | key, delta | internal | M5 | GA |
| `DEL_SCENE_TAG` | 278 | scene id, tag id | intent `SetSceneTag` | M5 | A |
| `ADD_SCENE_TAG` | 252 | scene id, tag id | intent `SetSceneTag` | M5 | A |
| `INC_QUEST_VAR` | 244 | index, delta | internal | M5 | GA |
| `INIT_TIME_VAR` | 220 | key | internal | M5 | GA |
| `UNLOCK_AVATAR_TEAM` | 197 | none | 057 `team::lock::unlock` | M5 | - |
| `CHANGE_MAP_AREA_STATE` | 181 | map area id, state | 057 `scene_progress::change_map_area` | M5 | A |
| `REGISTER_DYNAMIC_GROUP` | 173 | scene list, group list, optional revise level | intent `RegisterDynamicGroup` | M5 | GA |
| `MODIFY_WEATHER_AREA` | 155 | `a;b` area ids, `1;0` states | intent `SetWeatherArea` per pair | M5 | - |
| `SET_IS_GAME_TIME_LOCKED` | 130 | 0 or 1 | 054 `set_prop(IsGameTimeLocked)`; intent `LockGameTime` (039) | M5 | GA |
| `UPDATE_PARENT_QUEST_REWARD_INDEX` | 95 | index | internal | M5 | - |
| `UNLOCK_AREA` | 75 | scene id, area id | 057 `scene_progress::unlock_area` | M5 | GA |
| `ROLLBACK_PARENT_QUEST` | 70 | none | internal, official `tryResetParentQuest` | M5 | GA |
| `CLEAR_TIME_VAR` | 69 | main quest id (0 its own), key | internal | M5 | GA |
| `CHANGE_SCENE_LEVEL_TAG` | 58 | level tag id | intent `ChangeLevelTag` | M5 | - |
| `GRANT_TRIAL_AVATAR` | 51 | trial avatar id | 056 `trial::grant(.., TrialGrant::Quest { main_quest })` | M5 | GA |
| `UNHIDE_SCENE_POINT` | 46 | scene id, point list | 057 `scene_progress::set_points_hidden` | M5 | - |
| `SET_OPEN_STATE` | 34 | open state, value | 054 `open_state::set` | M5 | GA |
| `DEL_PACK_ITEM_BATCH` | 23 | `id,count` list | 055 `check_cost` then `pay` | M5 | GA |
| `REFRESH_WORLD_QUEST_FLOW_GROUP_SUITE` | 21 | `group,suite;group,suite` | intent `RefreshWorldQuestFlowSuite` per pair | M5 | - |
| `REGISTER_DYNAMIC_GROUP_ONLY` | 17 | group list, optional revise level | intent `RegisterDynamicGroup`, no refresh | M5 | - |
| `MODIFY_CLIMATE_AREA` | 14 | scene id, climate area id, climate type | intent `SetClimateArea` | M5 | - |
| `RANDOM_QUEST_VAR` | 14 | index, min, max | internal, `WorldRng` | M5 | GA |
| `RANDOM_CLOSED_QUEST_VAR` | 11 | index, min, max | internal, `WorldRng` | M5 | - |
| `REFRESH_GROUP_SUITE_RANDOM` | 9 | scene id, `group,suite,suite` list | intent `RefreshGroupSuite` with a suite drawn evenly | M5 | A |
| `HIDE_SCENE_POINT` | 8 | scene id, point list | 057 `scene_progress::set_points_hidden` | M5 | - |
| `OPTIONAL_REVIVAL_TEAM` | 5 | revival type (1 HP, 2 energy, 3 both) | intent `ReviveTeam` | M5 | - |
| `CHANGE_SKILL_DEPOT` | 4 | candidate depot index | 056 `check_change_element_to` then `change_element` | M5 | - |
| `LOCK_AVATAR_TEAM` | 4 | avatar ids | 057 `team::lock::lock_avatar_ids` | M5 | - |
| `GRANT_TRIAL_AVATAR_AND_LOCK_TEAM` | 3 | trial avatar id, force flag | 056 `trial::grant`, 057 `team::lock::lock_guids` | M5 | - |
| `REFRESH_GROUP_MONSTER` | 3 | group id (the player's current scene) | intent `RefreshGroupMonster` | M5 | GA |
| `CHANGE_AVATAR_ELEMET` | 2 | element | 056 `check_change_element_to` then `change_element` | M5 | GA |
| `DEC_QUEST_VAR` | 2 | index, delta | internal | M5 | GA |
| `UNLOCK_PLAYER_WORLD_SCENE` | 2 | scene id | 057 `scene_progress::unlock_scene` | M5 | A |
| `ADD_CUR_AVATAR_ENERGY` | 1 | none | intent `AddAvatarEnergy` (full) on the current avatar | M5 | GA |
| `SET_IS_FLYABLE` | 1 | 0 or 1 | 054 `set_prop(IsFlyable)` | M5 | GA |
| `SET_IS_WEATHER_LOCKED` | 1 | 0 or 1 | 054 `set_prop(IsWeatherLocked)`; intent `LockWeather` | M5 | A |
| `CREATE_PATTERN_GROUP` | 0 | pattern id, dummy point of scene 3, revise level | intent `CreatePatternGroup` (046 `create_pattern_group`); 14 random quest template uses | M5 | - |
| `DEC_QUEST_GLOBAL_VAR` | 0 | key, delta | internal | M5 | GA |
| `GRANT_TRIAL_AVATAR_BATCH_AND_LOCK_TEAM` | 0 | trial avatar ids, force flag | 056 `trial::grant`, 057 `team::lock::lock_guids` | M5 | - |
| `LOCK_FORCE` | 0 | scene id, force ids | 057 `scene_progress::set_forces` | M5 | - |
| `LOCK_PLAYER_WORLD_SCENE` | 0 | scene id | 057 `scene_progress::lock_scene` | M5 | - |
| `REFRESH_WORLD_QUEST_FLOW_GROUP_SUITE_BUILTIN` | 0 | `group,suite;group,suite`, `is_force` | intent `RefreshWorldQuestFlowSuite` per pair, active group only | M5 | - |
| `RELOAD_SCENE_TAG` | 0 | scene id | intent `ReloadTerrain` (039 `reload_terrain`) | M5 | - |
| `REMOVE_PATTERN_GROUP` | 0 | pattern id | intent `RemovePatternGroup` (046 `find_pattern_group`, `remove_pattern_group`); 18 random quest template uses | M5 | - |
| `SET_IS_TRANSFERABLE` | 0 | 0 or 1 | 054 `set_prop(IsTransferable)` | M5 | - |
| `UNLOCK_FORCE` | 0 | scene id, force ids | 057 `scene_progress::set_forces` | M5 | - |
| `NOTIFY_DAILY_TASK` | 451 | task id, finish | 060 `daily::on_quest_notify` | M5+ | - |
| `SET_DAILY_TASK_VAR` | 68 | task id, index, value | 060 `daily::set_var` | M5+ | - |
| `INC_DAILY_TASK_VAR` | 34 | task id, index, delta | 060 `daily::set_var` | M5+ | - |
| `STOP_BARGAIN` | 23 | bargain id | 060 `bargain::stop` | M5+ | GA |
| `DEACTIVE_ITEM_GIVING` | 20 | giving id | 060 `giving::deactivate` | M5+ | GA |
| `ACTIVE_ITEM_GIVING` | 14 | giving id | 060 `giving::activate` | M5+ | GA |
| `DEC_DAILY_TASK_VAR` | 0 | task id, index, delta | 060 `daily::set_var` | M5+ | - |
| `FAIL_MAINCOOP` | 0 | coop id | 060 `coop::fail` | M5+ | - |
| `START_BARGAIN` | 0 | bargain id | 060 `bargain::start` | M5+ | GA |
| `MODIFY_ARANARA_COLLECTION_STATE` | 31 | collection type, id, state | intent `SetAranaraCollection` (032 calls 069 `aranara::set_state`), needs feature-exploration; built | M8+ | - |
| `ACTIVE_ACTIVITY_COND_STATE` | 18 | activity id, activity cond id | intent `SetActivityCondState` (032 calls 062 `set_cond_state`), needs feature-activity; built | M8+ | - |
| `INACTIVE_ACTIVITY_COND_STATE` | 18 | activity id, activity cond id | intent `SetActivityCondState`, needs feature-activity; built | M8+ | - |
| `OPEN_BORED` | 0 | bored id (unread) | `ExecState::bored_open`, saved (official `PlayerBoredComp::open`); built | M8+ | - |

Notes on the exec table (agent):

- `ROLLBACK_QUEST` is the most used exec: a fail exec that returns the parent to a checkpoint.
  Official always calls `rollbackParentQuest`; a dead current avatar only defers the rollback
  move to revive instead of making it at once. 058's rollback refuses in multiplayer for
  single-mode quests.
- `REFRESH_GROUP_SUITE` params are `scene id` and a `group,suite;group,suite` list; one intent per
  pair. The dynamic group execs record nothing: official saves no registration, so only the
  login hooks register again, quest rollbacks and starts and daily scene tasks (see Progress,
  11-20-2026 06:57:02).
- `DEL_PACK_ITEM` with too few items removes what is held (official `subItem` clamps), so it runs
  `check_cost(Cost(vec![(item, min(held, count))]), QUEST_ACTION)` and `pay`; it never fails the
  exec. 055 has no remove primitive; every removal is this pair.
- Trial avatars granted by a quest are removed by `trial::remove_by_grant(TrialGrant::Quest
  { main_quest })` when the parent ends, as well as by `REMOVE_TRIAL_AVATAR`.
- `LOCK_AVATAR_TEAM` and the `_AND_LOCK_TEAM` grants record the lock on the parent so canceling
  the parent unlocks it even if the data forgot `UNLOCK_AVATAR_TEAM` (official
  `ParentQuest::setIsLockTeam`, read only by `cancel`); a finish or fail keeps the lock.
- `SET_GAME_TIME` takes an hour of day; it pushes `SetGameTime { minute_of_day: hour * 60 }`,
  and 032 calls 039's `force_set_game_time`, which never moves backwards.
- `MODIFY_CLIMATE_AREA` reads three params, as official (fewer is an error): the scene, the
  climate area and its json climate type, 0 closing the area.
- `OPEN_BORED` only sets the saved switch, as official `PlayerBoredComp::open(true)`; the bored
  play it enables (bored events, monster actions) has no plan, so the switch changes nothing yet.

Unused 3.4 names (no handler needed, no 7.2 use): every other name of the 3.4 enums, among them
cond `QUEST_COND_NONE`, content `QUEST_CONTENT_NONE`, exec `ACTIVATE_SCANNING_PIC`. The gate blocks
them like any other unsupported type should a pack ever use one.

#### Types added after 3.4 (recovered from the 7.2 client)

These have no official source. Each is recovered where the evidence makes its meaning
unambiguous, and gets an entry with `provenance: Provenance::Recovered`; until then it has no
entry and blocks its main quests. Evidence, strongest first:

1. The 7.2 client's own code for the type. The client evaluates talk begin conds and shows quest
   progress itself, so static analysis of the 7.2 client (the obfuscated cond, content and exec
   enums are located by their member names, then their uses followed) or runtime inspection
   names what a type reads and compares.
2. The 7.2 data: the param shapes of every use (`BinOutput/Quest`, the talk tables, the fan seed),
   which table each param's ids resolve in, and the quest steps around each use.
3. A 3.4 sibling the name extends (`_NOT_EQUAL`, `_GREATER`, `_LESS`, `_EQUAL`, `_V2`, `BATCH_`,
   `UNIQUE_`): the sibling's official code is the base, changed only where the name and the
   evidence of 1 and 2 say so.

A type counts as recovered when the evidence fixes what it reads, how each param is used, its
refresh keys, and for a content whether it is `Event` or `State` driven. If two readings fit, it is
not recovered and stays reported. Each recovered row of the catalog gains an "Evidence" note
(client function or data pattern), and its most used quest gets an in-game check. A recovered type
whose subject is a system no plan builds yet (for example the Abyss war, holy soil and Snezhnaya
train types) gets its entry with `Needs::Plugin` of the plan that builds it, so the gate reports
`NeedsPlugin` rather than `Unsupported`. A recovered exec type that targets a world crate is
handled like an official one: its handler pushes an intent defined in `player_quest::intent`
(`intent.rs`, below), added with the type's entry, and 032 adds the executor under mechanism 2;
an intent already listed is reused when it covers the call.

Recovery order (agent; a work list, not a ruling on meaning):

- Siblings whose 7.2 param shapes match the sibling's, first. Observed shapes: cond and content
  `QUEST_GLOBAL_VAR_NOT_EQUAL` (key, value), `QUEST_VAR_NOT_EQUAL` (index, value),
  `ITEM_NUM_EQUAL`, `ITEM_NUM_GREATER`, `ITEM_NUM_LESS` (item id, count), content
  `PARENT_QUEST_STATE_EQUAL` (main quest id, state), content `PRESENT_AT_SPECIFIC_SCENE` (scene
  id; sibling `LEAVE_SCENE`), exec `SET_OPEN_STATE_V2` (open state, value), `BATCH_SET_OPEN_STATE`
  (comma lists of open states and values), `BATCH_SET_QUEST_VAR` (index, value),
  `SET_IS_GAME_TIME_LOCKED_V2` (0 or 1), `UNLOCK_AVATAR_TEAM_V2` (none), `LOCK_AVATAR_TEAM_V2`
  (a flag, then avatar ids), the `GRANT_TRIAL_AVATAR_*_V2` pair, `UNIQUE_RANDOM_QUEST_VAR`,
  `CLEAR_INFERENCE_PAGE_DATA` (058 clears pages), `CHANGE_CURRENT_AVATAR`; conds
  `PACK_HAVE_ANY_ITEM`, `PACK_HAVE_ITEM_WITH_ID`, `PLAYER_HAVE_AVATAR`,
  `PLAYER_CURRENT_AVATAR`, `PLAYER_CURRENT_NOT_AVATAR`, `PLAYER_TEAM_CONTAINS_AVATAR`,
  `PLAYER_TEAM_NOT_CONTAINS_AVATAR`, `AVATAR_LEVEL_EQUAL_GREATER`, `AVATAR_FETTER_EQUAL_GREATER`,
  `OPEN_STATE_EQUAL_V2`, `PLAYER_LEAVE_REGION`, `SCENE_TAG`, `WORLD_LEVEL_REACH`,
  `PARENT_QUEST_NOT_EXIST`, `QUEST_STATE_NOT_EQUAL`; content `UNLOCK_ANY_TRANS_POINT`.
- Types of a system another plan builds, recovered with that system: mirror avatar teams
  (`UNLOCK_MIRROR_AVATAR_TEAM`, `LOCK_MIRROR_AVATAR_TEAM`, the `_DUNGEON_MIRROR_` pair) with 056's
  mirror avatars; vehicles (`ENTER_VEHICLE`, `EXIT_VEHICLE`, `CLEAR_VEHICLE`, `CREATE_VEHICLE`,
  `LEAVE_VEHICLE`, the `_FEATURE_TAG_VEHICLE` types, `IN_VEHICLE`, `IN_VEHICLE_BY_FEATURETAG`)
  with 048's vehicle gadgets; achievements (`ACHIEVEMENT_ISACHIEVED`, `ACHIEVEMENT_STATE_EQUAL`)
  with 067; `ACTIVITY_*` types with the 062 kind that owns them; persistent dungeons
  (`ACTIVATE_PERSISTENT_DUNGEON_SCENE`, `CLEAR_PERSISTENT_DUNGEON_SCENE`,
  `MODIFY_DUNGEON_EXIT_POINT`,
  the `DEFERRED_DUNGEON_*` execs) with 050; `FINISH_ANY_FOOD_COOK` with 068.
- Everything else, by client analysis. Map layers have no owning plan: `SET_MAP_LAYER_UNLOCK_STATE`
  and the client's group unlock keep their state beside 057's scene progress (Progress 11-28
  09:05:32, 10:39:35); `SHOW_MAP_LAYER_GROUP` is not recovered.

Conditions (97):

`QUEST_GLOBAL_VAR_NOT_EQUAL` 86, `IN_VEHICLE_BY_FEATURETAG` 82, `QUEST_STATE_NOT_EQUAL` 70,
`STATE_INTERVAL` 45, `PACK_HAVE_ANY_ITEM` 40, `PACK_HAVE_ITEM_WITH_ID` 40, `PLAYER_CURRENT_AVATAR`
38, `GROUP_GADGET_STATE_EQUALS` 33, `EVENT_ITEM_LOCK_STATE_EQUAL` 29, `PLAYER_TEAM_CONTAINS_AVATAR`
26, `ITEM_NUM_GREATER` 23, `STORY_GLOBAL_VALUE` 16, `ITEM_NUM_EQUAL` 15, `ITEM_NUM_LESS` 14,
`QUEST_CHECK_RESULT` 14, `IN_VEHICLE` 12, `PLAYER_CURRENT_NOT_AVATAR` 12, `STORYBOARD_RUNNING` 10,
`EVENT_ITEM_SUBMIT_STATE_EQUAL` 6, `QUEST_CHECK_NOT_VALUE` 4, `QUEST_CHECK_VALUE` 4,
`QUEST_VAR_NOT_EQUAL` 4, `AVATAR_FETTER_EQUAL_GREATER` 2, `PLAYER_HAVE_AVATAR` 2,
`PLAYER_TEAM_NOT_CONTAINS_AVATAR` 2, `PRESENT_AT_SPECIFIC_SCENE` 2,
`WEAPON_IS_ARKHE_OUSIA_OR_PNEUMA` 2, `ABYSS_WAR_ACCOUNT_DATA_IN_INTERVAL`,
`ABYSS_WAR_LEVEL_STATE_EQUAL`, `ACHIEVEMENT_ISACHIEVED`, `ACHIEVEMENT_STATE_EQUAL`,
`ACTIVITY_AKA_FES_REASONING_QUEST_NUM`, `ACTIVITY_ALCHEMY_SIM_EXAM_CAN_SUBMIT`,
`ACTIVITY_ALCHEMY_SIM_LOCK_STAGE`, `ACTIVITY_ALCHEMY_SIM_STATE`, `ACTIVITY_BLESSING_V2_HAVE_REWARD`,
`ACTIVITY_COND_MEET_OR_END`, `ACTIVITY_CUSTOM`, `ACTIVITY_GCG_PVE_HARD_REFRESH`,
`ACTIVITY_GCG_PVE_HARD_REWARD_CAN_TAKE`, `ACTIVITY_GCG_PVE_INFINITE_REFRESH`,
`ACTIVITY_GCG_PVE_INFINITE_REWARD_CAN_TAKE`, `ACTIVITY_GCG_PVE_PUZZLE_REFRESH`,
`ACTIVITY_GCG_PVE_PUZZLE_REWARD_CAN_TAKE`, `ACTIVITY_JOURNEY_GCG_PICK_STAGE_STATE_EQ`,
`ACTIVITY_NPC_BORN`, `ANECDOTE_STATE_EQUALS`, `ANY_TALK_FINISH_SAVED`, `AQUARIUM_TASK_MEET`,
`AVATAR_LEVEL_EQUAL_GREATER`, `CURATORIUM_INTELLIGENCE_FINISH_SCAN`, `CURATORIUM_STAFF_BOARD_SCENE`,
`DANICA_DINNER_FOCUS_TARGET_TRIGGERED`, `DANICA_DINNER_LOOK_UP_COUNT_EQUAL_GREATER`,
`EVENT_ARCHIVE_STATE_EQUAL`, `EXTERNAL_SYSTEM_UNLOCK`, `FATUI_KILL_COUNT_LESS`,
`FINISH_ANY_LEY_LINE_CHALLENGE`, `FINISH_ROLE_COMBAT_ROUND`, `FLOWER_TASK_ACTIVE`,
`GALLANT_PATH_REWARD_CAN_GET`, `HAS_FINISH_MET_NPC`, `HOMEWORLD_COIN_REACH_MAXIMUM`,
`INSTRUMENT_TRIAL`, `INTELLIGENCE_SHOP_ITEM_HAS_BOUGHT`, `ITEM_EXCHANGE_FINISH`,
`LANV6_SHOP_CAN_BUY`, `MARIONETTE_TASK_ACTIVE`, `NICOLE_TASK_ACTIVE`, `ODETTE_TASK_ACTIVE`,
`OFFERING_LEVEL_EQUAL_GREATER`, `OFFERING_PARI_NEW`, `OPEN_STATE_EQUAL_V2`,
`PARENT_QUEST_NOT_EXIST`, `PASS_ROLE_COMBAT_DIFFICULTY`, `PASS_ROLE_COMBAT_ROUND`,
`PLAYER_ENTER_CITY`, `PLAYER_ENTER_FIRST_AREA`, `PLAYER_ENTER_SECOND_AREA`, `PLAYER_LEAVE_REGION`,
`PLAYER_ON_SNEZHNAYA_TRAIN`, `REPUTATION_SNEZ_TASK_ACTIVE`, `ROLE_COMBAT_HAS_DIFFICULTY_LEVEL`,
`ROLE_COMBAT_NPC_RANDOM_VALUE`, `SCENERY_STATE_EQUAL`, `SCENE_TAG`, `SHOP_NEW_FORMULA_GOODS`,
`SHOP_NEW_GADGET_GOODS`, `SNEZHNAYA_QUEST_WEAPON_UPGRADED`, `SNEZHNAYA_QUEST_WEAPON_UPGRADED_LEVEL`,
`SNEZHNAYA_TRAIN_NEW_STATION_UNLOCK`, `STORY_REFRESH_POINT_MEET`, `TALK_FINISH_SAVED`,
`TIME_VAR_PASS_REFRESH_POLICY`, `TPS_GLASSES_CHAT_PROGRESS_EQUAL`, `TRIBAL_CHAPTER_UNLOCK`,
`WORLD_LEVEL_REACH`.

Contents (35):

`PRESENT_AT_SPECIFIC_SCENE` 359, `SCENERY_STATE_EQUAL` 51, `ITEM_NUM_EQUAL` 25,
`PARENT_QUEST_STATE_EQUAL` 22, `QUEST_GLOBAL_VAR_NOT_EQUAL` 22, `LEAVE_VEHICLE` 20,
`ABYSS_WAR_LEVEL_STATE_EQUAL` 18, `ABYSS_WAR_LIMIT_REIGON_STATE_EQUAL` 18, `QUEST_CHECK_EQUAL` 10,
`TIME_VAR_PASS_REFRESH_POLICY` 10, `FINISH_ANY_FOOD_COOK` 8, `EVENTS_ITEM_STATUS` 6,
`ITEM_NUM_GREATER` 6, `LEAVE_FEATURE_TAG_VEHICLE` 6, `ENTER_FEATURE_TAG_VEHICLE` 5, `SHOP_SELL_OUT`
5, `UNLOCK_ANY_TRANS_POINT` 5, `EXHIBITION_ACCUMULATE_GT_EQ` 4, `GCG_GUIDE_PROGRESS` 4,
`ACTIVITY_END` 3, `AVATAR_CAPTURE_ANIMAL` 3, `PLACE_NOT_OCCUPIED` 3, `PLACE_OCCUPIED` 3,
`QUEST_VAR_NOT_EQUAL` 3, `CALL_PLAYER_TRAIN_IN_RANGE` 2, `ACHIEVEMENT_ISACHIEVED` 1,
`ACHIEVEMENT_STATE_EQUAL` 1, `ITEM_NUM_LESS` 1, `MISC_RENAME_COMPLETE` 1, `SPECIFIC_WIDGET_ATTACHED`
1, `ABYSS_WAR_ACCOUNT_DATA_IN_INTERVAL`, `AVATAR_FETTER_EQUAL_GREATER`, `PLAYER_HAVE_AVATAR`,
`QUEST_CHECK_VALUE`, `TPS_GLASSES_CHAT_PROGRESS_EQUAL`.

Execs (66):

`UNLOCK_MIRROR_AVATAR_TEAM` 1106, `SET_IS_GAME_TIME_LOCKED_V2` 227, `SET_MAP_LAYER_UNLOCK_STATE`
226, `UNLOCK_AVATAR_TEAM_V2` 164, `BATCH_SET_QUEST_VAR` 155, `ADD_ABYSS_WAR_ACCOUNT_DATA` 79,
`EXIT_VEHICLE` 67, `SET_ABYSS_WAR_LEVEL_STATE` 44, `UNLOCK_EVENTS_ITEM` 43,
`SET_ABYSS_WAR_LIMIT_REGION_STATE` 33, `DEFERRED_DUNGEON_NOTIFY_GROUP_LUA` 30,
`ACTIVE_DAMSELETTE_FREE_MOON_PHASE` 28, `CLEAR_VEHICLE` 28, `UNLOCK_DUNGEON_MIRROR_AVATAR_TEAM` 27,
`BATCH_SET_OPEN_STATE` 24, `ENTER_VEHICLE` 23, `SET_OPEN_STATE_V2` 22, `DEL_SCENE_TEMP_RES` 21,
`ENABLE_HOLY_SOIL_MAP_REGION` 18, `CLEAR_FEATURE_TAG_VEHICLE` 15, `SET_TPS_GLASSES_CHAT_PROGRESS`
15, `LOCK_MIRROR_AVATAR_TEAM` 14, `SET_WORKER_NOTEBOOK_DATA_VALUE` 14,
`DEFERRED_DUNGEON_REFRESH_GROUP_SUITE` 12, `CHANGE_PLAYER_TRAIN_FIGURE_SGV` 11,
`DISABLE_HOLY_SOIL_MAP_REGION` 11, `MODIFY_DUNGEON_EXIT_POINT` 9, `ACTIVATE_SCENERY` 6,
`CLEAR_PERSISTENT_DUNGEON_SCENE` 6, `GRANT_TRIAL_AVATAR_BATCH_AND_LOCK_TEAM_V2` 4,
`ACTIVATE_PERSISTENT_DUNGEON_SCENE` 3, `GRANT_TRIAL_AVATAR_AND_LOCK_TEAM_V2` 3,
`LOCK_AVATAR_TEAM_V2` 3, `ADD_ALCHEMY_SIM_CROP` 2, `CHANGE_AVATAR_COSTUME` 2, `CREATE_VEHICLE` 2,
`DEFERRED_DUNGEON_MODIFY_WEATHER_AREA` 2, `SHOW_MAP_LAYER_GROUP` 2, `BEGIN_HOLY_SOIL` 1,
`DEFERRED_DUNGEON_ADD_SCENE_TAG` 1, `DEFERRED_DUNGEON_DEL_SCENE_TAG` 1,
`ENTER_AQUARIUM_DIVING_DUNGEON` 1, `FINISH_ABYSS_WAR_ACCOUNT_PERFORMANCE` 1, `FINISH_HOLY_SOIL` 1,
`SET_IS_DIVEABLE` 1, `SET_LIMIT_REGION_STATE` 1, `SET_SCENE_VAR` 1, `UNIQUE_RANDOM_QUEST_VAR` 1,
`UNLOCK_SCENE_MP` 1, `UNLOCK_TPS_AVATAR` 1, `BEGIN_ABYSS_WAR`, `CHANGE_CURRENT_AVATAR`,
`CLEAR_ABYSS_WAR_DATA`, `CLEAR_INFERENCE_PAGE_DATA`, `CLEAR_QUEST_CHECK_DATA`,
`CLEAR_TEMPORARY_EVENTS_ITEM`, `FINISH_ANECDOTE`, `GRANT_DUNGEON_TRIAL_AVATAR`,
`INHERIT_FINISHED_PARENT_QUEST_SCENE_TEMP_RESOURCE`, `LOCK_DUNGEON_MIRROR_AVATAR_TEAM`,
`LOCK_PLAYER_ROOM_SCENE`, `REMOVE_DUNGEON_TRIAL_AVATAR`, `RESET_EVENTS_GIVING`, `RESET_EXHIBITION`,
`SET_ABYSS_WAR_MIST_AREA`, `UNLOCK_PLAYER_ROOM_SCENE`.

### Quest avatar rename (`rename.rs`, M8 sweep batch 15)

Official `QuestHandler::onQuestRenameAvatarReq` and `PlayerQuestComp::checkQuestAvatarRename`,
the request behind the Wanderer's naming step (303202, whose finish content is
`AVATAR_RENAME_COMPLETE` on rename id 1). It lives here because its check reads quest state; the
rename itself is 056's `AvatarRenames`.

```rust
/// Official `checkQuestAvatarRename` on the trimmed name.
pub(crate) fn check(world: &World, player: Entity, rename_id: u32, name: &str)
    -> Result<AvatarId, Retcode>;
fn on_rename_avatar(world: &mut World, ctx: &HandlerCtx, req: QuestRenameAvatarReq)
    -> QuestRenameAvatarRsp;
```

`check`, in official order: no `AvatarRenameExcelConfigData` row is `FAIL`; the name fails
054's `check_nickname` with its retcode; the row's `renameQuestID` not `Unfinished` is `FAIL`;
the row's avatar already renamed by quest is `FAIL`; a name on the row's
`AvatarInappropriateNameExcelConfigData` lists is `AVATAR_RENAME_IN_IP_BLACK_LIST` (177).
Official also checks the row's type is `AVATAR_RENAME_TYPE_WANDERER`; the 7.2 row has no type
column, and a row with no rename quest already fails the quest state check (agent).

The response echoes `rename_id`, `is_check` and the untrimmed `avatar_name`. Unless `is_check`
or the check failed, 056's `rename_by_quest` stores the trimmed name, then
`ContentEvent::AvatarRenamed { rename_id }` moves `AVATAR_RENAME_COMPLETE` (official
`QuestAvatarRenameEvent`, `UPDATE_ADD` 1), then 056's `notify_renames` sends
`AvatarRenameInfoNotify`, official `setAvatarRenameByQuest`'s order. The content's refresh is 1
once the row's avatar was renamed by quest. The 7.2 content carries `[1, 0]`; only `params[0]` is
read. Official's refresh handles one param only, but the 7.2 export pads every quest content to
two params, so the 3.4 row's count is unrecoverable (agent pick: any count).

Not built: official's remote word filter (`is_word_filter_use_remote`, retcode 132) and the
quest rename's own audit (`asyncAvatarRenameAuditRequest` with source
`AVATAR_RENAME_AUDIT_SOURCE_QUEST`, skipped while `isQuestAvatarRenameAuditClosed`).
`ItemRenameAvatarReq` (the paid rename with its cooldown) is 056's, built as `on_item_rename` in
player-core's `avatar/rename.rs`, with its audit, resets and cooldown in `avatar/rename_audit.rs`.

Tests: each refusal of `check` in order; `is_check` answers without renaming; a rename stores
the trimmed name, finishes a step waiting on its rename id but not another's, then notifies; a
second rename is refused; the refresh finishes a step started after the rename.

### Climate cond (`CUR_CLIMATE`, M8 small leftovers)

Official `checkCond`'s `QUEST_COND_CUR_CLIMATE`: `params[0]` must equal the climate type of the
area the player stands in (`PlayerBasicComp::getCurClimateAreaType`) and, when `params[1]` is
present and nonzero, `params[1]` must equal that area's id (`getCurClimateAreaId`). No param
fails. Both values are 039's climate meter (`ClimateMeter.area_type`, `area_id`), which the seam
already mirrors into 054's props `CUR_CLIMATE_AREA_CLIMATE_TYPE` (10038) and
`CUR_CLIMATE_AREA_ID` (10037); the cond reads the props, so it needs no `WorldReads` entry and
reads 0 (no area) while the meter is off, as a player outside every climate area.

Official `onChangeClimateAreaEvent` re-runs the accept checks of every `CUR_CLIMATE` quest;
`ChangeClimateAreaEvent` fires when the area id changes (`updateClimateMeter`). 039's
`update_climate` emits `ClimateAreaChanged { uid }` on a new area id, after `ClimateChanged`
(whose seam handler writes the props first), and the seam's quest registration turns it into
`trigger(QuestTrigger::ClimateArea)`, which only accept checks hear.

```rust
// trigger.rs
/// Official `ChangeClimateAreaEvent`; only accept checks hear it.
QuestTrigger::ClimateArea,
// cond/player.rs
pub(super) fn cur_climate(cx: &CondCx, cond: &QuestCond) -> bool;
```

No 7.2 quest uses the cond, and no quest content reads the climate. Tests: the cond holds on the
area's type with no area id or the area's own, fails on another type, another area or no param;
`ClimateArea` accepts a quest waiting on the cond; walking into an area emits one
`ClimateAreaChanged` and standing in it none (039).

## Persistence

None of its own. Handlers write only 058's `QuestBook` (vars, dynamic groups, team lock) and the
state of the crates they call.

## Events and intents

- Consumed: `QuestTrigger` through `trigger` (032 routes, leaves); `PlayerEvent` (054,
  `ItemsObtained`, `ItemsLost`, `ItemUsed`, `LevelUp`, `OpenStateChanged`, `AreaUnlocked`,
  `PointUnlocked`, `DungeonFinished`, `ProfileChanged`, `CurrentAvatarChanged`); world state
  read through `WorldReads` (mechanism 8).
- Pushed: the intents above, `ReviveTeam` and 060's `TransferToScenePoint`; 054 `AddAvatarEnergy`.
- Published: nothing beyond 058's events.

## Packets

Sent through 058's builders: `QuestProgressUpdateNotify` (one per quest per update),
`QuestUpdateQuestVarNotify`, `QuestGlobalVarNotify`, `QuestUpdateQuestTimeVarNotify`. Handled
here: `QuestRenameAvatarReq` (`rename.rs`) and the 7.2 `QuestAbyssWarStartLevelReq` and
`QuestAbyssWarSetLimitRegionReq` (`abyss_war.rs`, answered by `QuestAbyssWarDataNotify`, also sent
at login).

## Data

The rows are 058's. What the handlers need from them:

| Need | Source | 7.2 status |
|---|---|---|
| type names as strings | `BinOutput/Quest` `finishCond`, `failCond`, `finishExec`, `failExec` | present, readable names |
| content `count` | same | present in 7,892 of 47,438 contents; absent reads as 0, target 1 |
| `param`, `param_str` | same | `param` named; `param_str` under the scrambled key `BGHPAKBEPND`, mapped by 018's name map |
| accept conds, begin execs | `Server/QuestAccept.json` (058) | fan seed |
| rewind data | `Quest/Share` configs (058 `QuestScripts`) | 7.1-era, 2,882 files |
| type enums | Genshin-Reverse 7.1 metadata names, plus the 8 names first seen in 7.2 data | complete |

## Tests

Unit tests, each in the file of the handler group:

- `cond.rs`: `handler_tables_are_sorted_and_unique`,
  `every_3_4_type_used_by_the_data_has_a_table_entry_by_its_stage`,
  `an_unknown_or_unsupported_cond_holds_by_default`,
  `strict_unsupported_cond_reads_an_unknown_or_unsupported_cond_false`,
  `complete_talk_holds_only_while_its_talk_is_raised`,
  `lua_notify_cond_matches_the_raised_key`.
- `cond/state.rs`: `state_equal_holds_only_for_the_named_state`,
  `state_not_equal_holds_for_a_quest_that_never_existed`.
- `cond/vars.rs`: `quest_var_conds_read_the_parent_of_the_accepting_quest`,
  `time_var_pass_day_counts_daily_reset_boundaries_not_24_hours`.
- `cond/items.rs`: `pack_have_item_needs_the_full_count`,
  `history_got_any_item_holds_after_the_item_is_spent`.
- `content.rs`: `an_event_step_is_not_capped_at_the_target` (official has no cap),
  `a_state_content_is_refreshed_on_start`, `progress_is_notified_before_the_finish`,
  `a_guest_does_not_progress_any_quest`, `a_single_mode_quest_does_not_progress_in_multiplayer`,
  `a_finished_quest_ignores_later_triggers`.
- As built, the event and state tests sit in `content/group.rs`, `content/items.rs` and
  `content/scene.rs`; `kill_monster_counts_one_per_kill` is in `content/group.rs`.
- As built, the Lua notify key travels as `ContentEvent::LuaNotify { key }`, not a `QuestTrigger`
  variant (`QuestTrigger` stays `Copy`), and its test is `content/group.rs`:
  `lua_notify_matches_its_param_str_key`.
- `content/event.rs`: `lua_notify_matches_on_param_str_only`,
  `complete_any_talk_matches_any_listed_talk`,
  `worktop_select_needs_both_config_and_option`,
  `game_time_tick_matches_a_window_that_wraps_midnight`.
- `content/state.rs`: `obtain_item_progress_is_the_held_count`,
  `item_less_than_flips_back_when_items_return`,
  `quest_state_equal_completes_when_the_named_quest_finishes`.
- `content/client.rs`: `only_plot_contents_take_client_progress`.
- `exec.rs`: `a_failing_exec_logs_and_the_rest_still_run`, `execs_run_in_data_order`,
  `a_failing_exec_is_counted_per_main_quest_and_type`,
  `clones_of_quest_exec_failures_record_into_one_table`.
- Recovered entries: one test per recovered type against its evidence (the param shape
  and comparison), in the file of its group; `every_post_3_4_entry_is_marked_recovered` and
  `no_3_4_entry_is_marked_recovered` in `cond.rs`.
- `exec/quest.rs`: `add_quest_progress_moves_the_matching_content`,
  `quest_var_execs_write_the_parents_var`, `global_var_execs_change_the_current_value`,
  `a_random_draw_includes_both_ends_and_swaps_reversed_ones`,
  `random_quest_var_stays_below_its_max_and_the_closed_one_reaches_it`,
  `rollback_quest_rolls_the_parent_back_to_its_target`,
  `rollback_parent_quest_restarts_the_parent_from_its_first_step`,
  `update_parent_quest_reward_index_refuses_an_index_past_the_rewards`.
- `exec/items.rs`: `del_pack_item_removes_what_is_held_when_short`,
  `del_pack_item_batch_takes_id_count_pairs_and_skips_what_is_not_held`,
  `del_all_specific_pack_item_takes_every_held_one`.
- `exec/player.rs`: `set_is_game_time_locked_sets_the_prop_and_locks_the_world_clock`.
- `exec/world.rs`: `refresh_group_suite_pushes_one_intent_per_pair`,
  `refresh_group_suite_random_draws_only_from_the_listed_suites`,
  `notify_group_lua_carries_the_quest_state_to_each_group`,
  `notify_group_lua_names_the_started_quest`, `set_game_time_takes_fractional_hours`,
  `set_weather_gadget_opens_on_any_non_zero_state`,
  `modify_weather_area_pairs_areas_with_their_states`.
- `exec/trial.rs`: `lock_avatar_team_locks_the_listed_avatars_until_unlocked`, and for the
  cancel release (official `ParentQuest::setIsLockTeam`)
  `cancelling_the_locking_parent_releases_the_team` and
  `a_finished_or_failed_parent_keeps_its_team_lock`, among others.
- `content/group.rs`: `destroy_gadget_matches_its_gadget_id`; `content/quest.rs`:
  `add_quest_progress_adds_its_count_to_the_matching_id`; `gate.rs`:
  `a_leave_scene_range_on_a_named_point_is_startable`; `content/scene.rs`:
  `a_named_scene_range_centres_on_the_scenes_dummy_point`.
- `seam/quest.rs` in the game crate: `the_dummy_point_read_finds_the_scenes_named_point`.
- `seam/quest_exec.rs` in the game crate:
  `a_group_exec_reaches_its_own_world_or_the_dungeon_the_player_is_in`,
  `a_failed_quest_notifies_its_groups_as_finished_with_param2_zero`.
- `refresh.rs`: `index_drops_a_quest_when_it_finishes`,
  `a_facts_change_refreshes_only_the_keys_that_changed`.
- `ExecParams`, in `exec.rs`: `params_read_a_blank_one_as_zero_and_refuse_padding`,
  `a_bad_or_missing_param_names_its_index`, `a_flag_takes_only_0_or_1`,
  `a_list_splits_on_every_separator`.

In-game checks live in `docs/CATALOGUE.md` (9.4 and 9.5, the QST objective and effect features)
under the feature each proves: QST-42 (`LUA_NOTIFY`), QST-70 (`REFRESH_GROUP_SUITE`), QST-68
(trial characters), QST-74 (`SET_GAME_TIME`), QST-50 (a scene range left), QST-61 (quest items
taken), QST-53 (`ENTER_VEHICLE`, steps 4003905 and 4006504). Each recovered type's check sits
under its own feature (QST-214 for `PRESENT_AT_SPECIFIC_SCENE`, and so on).

## References

- hk4e-sources: `gameserver/src/player/quest/quest.cpp` (`isParamMatch`,
  `isGameTimeTickParamMatch`, `refreshProgress`, `updateContentProgress`, `execAction`),
  `gameserver/src/player/quest/player_quest_comp.cpp` (`checkCond`, `tryAcceptQuestByCond`,
  `checkAndPushQuestGroupAction`, `updateQuestVarByServer`, `rollbackParentQuest`; the cond
  switch is in `checkCond`, the exec switch in `execAction`, the accept triggers in the event
  handlers that call `tryAcceptQuestByCond`),
  `hk4e_data/src/json_data_auto/ComponentDefines/ConfigQuestType.cpp` (3.4 enum names).
- Grasscutter: `src/main/java/emu/grasscutter/game/quest/conditions/`,
  `src/main/java/emu/grasscutter/game/quest/content/`,
  `src/main/java/emu/grasscutter/game/quest/exec/`,
  `src/main/java/emu/grasscutter/game/quest/enums/QuestCond.java`, `QuestContent.java`,
  `QuestExec.java`.
- AstaPS: the same three folders under `src/main/java/emu/grasscutter/game/quest/`.
- Genshin-Reverse: `versions/7.1.0-global/windows-x64/metadata/fields.csv` (7.1 enum members, the
  starting point for locating the client's quest type enums).
- The 7.2 client: static analysis and runtime inspection for the post-3.4 types.
- animegamedata2: `BinOutput/Quest/` (usage counts and param shapes).

## Tasks

- [x] Resources: `QuestCondType`, `QuestContentType`, `QuestExecType` with every 7.2 name and
  `Unknown`; parse tests over a slice of real rows.
- [x] `trigger.rs`, `refresh.rs`, `intent.rs`: types; `QuestIndex` tests, then code.
- [x] `cond.rs` tables and `eval_conds`: table tests, then the M5 cond groups whose driver is
  built, `LUA_NOTIFY` included, each test-first.
- [x] The M5 element conds: `AVATAR_CAN_CHANGE_ELEMENT`, `AVATAR_ELEMENT_EQUAL`,
  `AVATAR_ELEMENT_NOT_EQUAL`, as official 3.4, which the 7.2 client's talk cond evaluator matches
  (Progress, 11-26); tests first. No 7.2 accept row uses them (only 13 talk begin conds do, which
  the client evaluates).
  - [x] Their accept checks on a current avatar change, on player-core's `CurrentAvatarChanged`.
  - [x] `CUR_CLIMATE` on 039's climate meter, as designed under "Climate cond"; tests first.
  - [x] `PLAYER_ENTER_REGION` on world-group's region enters (Progress, 11-25); tests first.
- [x] The M5 contents the 7.2 data uses with no driver on main: `LEAVE_SCENE_RANGE_AND_ROOM` and
  `OBTAIN_MATERIAL_WITH_SUBTYPE` (Progress, 11-25); tests first. The exec `OPEN_BORED` stays
  unbuilt: no plan has the bored play.
  - [x] `OPEN_CHEST_WITH_GADGET_ID`, `PATTERN_GROUP_CLEAR_MONSTER` and
    `UNLOCK_TRANS_POINT_WITH_TYPE`, which no 7.2 quest row uses, as official 3.4 (Progress,
    11-26); tests first.
  - [x] `CREATE_PATTERN_GROUP` and `REMOVE_PATTERN_GROUP`, which the 7.2 random quest templates use
    (Progress, 11-25); tests first.
  - [x] `RELOAD_SCENE_TAG` and `REFRESH_WORLD_QUEST_FLOW_GROUP_SUITE_BUILTIN`, which no 7.2 row
    uses, as official 3.4 (Progress, 11-27); tests first.
- [x] `content.rs` `apply_update` and `refresh`: rule tests, then code.
- [x] Content groups, test-first, in usage order: talk and Lua and plot; quest state and vars;
  scene and region; items; gadgets, triggers and groups; time.
- [x] `exec.rs`, `ExecParams`: tests, then code; `QuestExecFailures` and the metric counter.
- [x] Exec groups, test-first: scene progress; avatars and team (the scene lock, force, skill
  depot and team lock execs).
- [x] Exec groups, test-first: quest and vars; items; world intents.
- [x] 032: register executors for the new intents (`SetGameTime`, `LockGameTime` and
  `LockWeather` mapping `QuestLock` to 039's `TimeLock`, `SetAranaraCollection`,
  `SetActivityCondState`); routes for each `QuestTrigger` variant.
- [x] Run `quest-report` against the built pack and record the counts in this plan's catalog.
- [ ] Recover the post-3.4 types in the work list order: for each, record the evidence in its
  catalog row, write its test, add the `Recovered` entry and its in-game item; list in this plan
  every type found ambiguous, with why.
  - [x] `LOCK_MIRROR_AVATAR_TEAM`, `UNLOCK_MIRROR_AVATAR_TEAM` and
    `UNLOCK_DUNGEON_MIRROR_AVATAR_TEAM`: built on assumed readings (Progress 11-30 02:40:41; the
    11-22 readings stay open until 079's server-only data checks them; the loan scoping of Progress
    11-30 03:52:10 replaces the "any held team" unlock).
  - [x] Exec `ENTER_VEHICLE` (23 uses, no 3.4 source): built on an assumed reading with
    `CREATE_VEHICLE`, `EXIT_VEHICLE` and `CLEAR_VEHICLE` (Progress 11-30 02:54:30).
  - [x] Execs `SET_OPEN_STATE_V2` and `BATCH_SET_OPEN_STATE` (Progress 11-28 06:59:43).
  - [x] Execs `SET_IS_GAME_TIME_LOCKED_V2` and `UNLOCK_AVATAR_TEAM_V2`: built on reading (a)
    each, the assumed answer (Progress 11-28 07:50:38 and 11-30 02:36:46; the 079 server-only data
    still check it).
  - [x] Exec `SET_MAP_LAYER_UNLOCK_STATE` and the 7.2 `GetGameTimeLockedQuestListReq` (Progress
    11-28 09:05:32).
  - [x] The last five post-3.4 contents: the `*_FEATURE_TAG_VEHICLE` pair recovered,
    `TIME_VAR_PASS_REFRESH_POLICY`, `SPECIFIC_WIDGET_ATTACHED`, `EXHIBITION_ACCUMULATE_GT_EQ` and
    `CALL_PLAYER_TRAIN_IN_RANGE` on documented guesses (Progress 12-01 02:36:31).
- [x] M5+ entries with 060; M7 entries with 050; M8+ entries with each leaf plan.
  - [x] `ENTER_VEHICLE` content with 048's vehicles; tests first.
  - [x] `GCG_LEVEL_WIN` content and the `GCG_EXP_OVERFLOW` cond's fact, with 074's reports.
  - [x] `FISHING_SUCC` with 048's fish pool (069's seam raises it); tests first.
  - [x] The three `IRODORI_*` contents with 062's Irodori kind; tests first. The poetry ones are
    raised only once 062's scan and fill requests are recovered (062's task).
  - [x] `ACTIVITY_TRIGGER_UPDATE` and `ACTIVITY_TRIGGER_FAILED` with 062's quest contents, and
    `AVATAR_RENAME_COMPLETE` with `QuestRenameAvatarReq` and 056's renames, as designed under
    "Quest avatar rename"; tests first.
  - [x] `DUNGEON_OPEN_STATUE`, `FINISH_DAILY_DUNGEON` and `FINISH_WEEKLY_DUNGEON`, as designed
    in Progress (11-28 09:10:00); tests first (QST-289).
  - [x] `ENTER_ROGUE_DUNGEON` (QST-260): the game seam raises it on each roguelike level entry
    of 062's runs (FEA-283); the pack carries `Server/RoguelikeDungeonWeight.json`.
  - [x] Exec `OPEN_BORED`: the saved bored play switch, as official (Progress 11-30 12:15:34); the
    bored play it enables has no plan.
- [x] Record the in-game items; full gate. Recorded under the QST features of
  `docs/CATALOGUE.md` (9.4, 9.5).
- [x] `GetParentQuestVideoKeyReq` in `handlers.rs`, official 3.4 `getVideoKeyByParentQuestId`:
  the player must have or have had the parent (the travel log replays a finished one's videos) and
  its main row be present, else -1; the answer echoes `parent_quest_id` and carries the main's `video_key` from 017's
  `Server/QuestVideoKey.json` overlay, 0 for a main the overlay leaves out, as official's default
  (`079#parent-quest-video-keys`). Random parents, which official also refuses, are not built.
  058's `parent_proto` carries the same key, for a finished parent too, as official
  `ParentQuest::toClient`; the client reads it as text (next item). Base gives the
  request stable command 1776. Neither message has a 7.2 cmd id (7.0 numbered the response 28560):
  client recovery in 009, so a 7.2 client cannot reach the handler yet. Tests: a running parent
  with and without a key, a finished and an unknown parent, the parent proto's key.
- [x] The video key as text for 7.2: base `video_key_text` on `GetParentQuestVideoKeyRsp` (4) and
  `ParentQuest` (13), mapped to 7.2 4 and 395 (009), filled by `notify::video_key_text` with the
  decimal of the u64 key wherever `video_key` is filled, and left empty for no key, as a 0 uint64
  stays off the wire (agent). Tests: the decimal fill, and the text beside the key in the reply
  and parent proto tests.
- [x] The AES video key text for 7.2: base `aes_key_text` on `GetParentQuestVideoKeyRsp` (5) and
  `ParentQuest` (14), mapped to 7.2 3 and 773 (009), filled with the main's `aes_key` from the
  overlay's optional `aesKey` wherever `video_key_text` is filled, empty otherwise. Tests: the
  reply and parent proto tests carry it beside the key text.

## Open questions

- `UNREGISTER_DYNAMIC_GROUP` carries a third param in 27 of its 7.2 uses (for example
  `['133719012', '1', '37190978']`), an id 3.4 never reads and not the exec's own quest. What does
  it name? Until recovered it is ignored.
  Answered (human, 11-26-2026): recover it from the 7.2 client now (QST-71, client recovery).
  Recovered (12-01-2026 progress entry): a `QuestPlaceConfigData` place id. What official does
  with the place when it unregisters is server code no client file holds, so it stays ignored
  (079 "Post-3.4 quest, talk and watcher server types", 12-01 line).
- Answered (human, 11-21-2026): a missing `finishCondComb` or `failCondComb` reads AND, as 3.4.
  The 7.2 data has none for the 103 finish and 17 fail lists that
  mix `PRESENT_AT_SPECIFIC_SCENE` or `ITEM_NUM_*` with other contents, so they read as
  `LOGIC_NONE`, an AND. None becomes impossible while the scene content stays set, but some read
  as an OR: `ENTER_ROOM` X with `PRESENT_AT_SPECIFIC_SCENE` X (16 lists, 11010/1101005 the first)
  waits for a fresh room entry when the step starts with the player already in X, and 3038/303804
  needs all four of 20343 to 20346 visited; which combination the 7.2 export dropped is server
  data (079 "Quest accept data").

- Should a main stay blocked by an exec type with no handler? Official 3.4's
  `PlayerQuestComp::execAction` skips such a type (`default:`), and so does the run; only the
  gate blocks, by this plan's rule and the human note "mark newer quests blocked". Making the
  gate's exec check an off-by-default switch (001 principle 3) would unblock 396 of the
  7.2.0-wave52 pack's mains, whose only blocks are post-3.4 execs, `UNLOCK_MIRROR_AVATAR_TEAM`
  the most (183 mains); each would then run without that effect. Until answered the gate blocks.

- A quest that relocks a layer the 7.2 client unlocks by default (15 layers are only ever
  relocked, for example 2401 in main 7013 and 4301 in 77318) cannot hide it through
  `MapLayerInfo`, which only adds to the client's default set. How does the official server
  relock one? Until answered the relock is kept on the server (a no-op when the layer was never
  quest-unlocked) and nothing is sent for it (Progress 11-28 10:39:35; the server-only data that
  decides it is in `079#post-34-quest-talk-and-watcher-server-types`).

## Progress

- [11-19-2026] (06:49:47) Slice A built, test-first, each official 3.4: the cond table
  (`STATE_EQUAL`, `STATE_NOT_EQUAL`, `PACK_HAVE_ITEM`, `ITEM_NUM_LESS_THAN`, `OPEN_STATE_EQUAL`,
  `PLAYER_LEVEL_EQUAL_GREATER`, `QUEST_VAR_*`, `QUEST_GLOBAL_VAR_*`, `PLAYER_CHOOSE_MALE`,
  `HISTORY_GOT_ANY_ITEM`, `SCENE_LEVEL_TAG_EQ`); the content table (`KILL_MONSTER`,
  `MONSTER_DIE`, `FINISH_PLOT`, `NOT_FINISH_PLOT`, `OBTAIN_ITEM`, `TRIGGER_FIRE`,
  `CLEAR_GROUP_MONSTER`, `ENTER_MY_WORLD`, `ENTER_MY_WORLD_SCENE`, `ENTER_ROOM`, `NICK_NAME`,
  `GAME_TIME_TICK`, `TEAM_DEAD`, `UNLOCK_TRANS_POINT`, `UNLOCK_AREA`, `ITEM_LESS_THAN`,
  `PLAYER_LEVEL_UP`, `QUEST_VAR_*`, `OBTAIN_VARIOUS_ITEM`, `ANY_MANUAL_TRANSPORT`, `USE_ITEM`,
  `QUEST_STATE_EQUAL`, `QUEST_STATE_NOT_EQUAL`, `SCENE_LEVEL_TAG_EQ`, `LEAVE_SCENE`,
  `LEAVE_SCENE_RANGE`, `GADGET_STATE_CHANGE`, `QUEST_GLOBAL_VAR_*`); `apply_update` and
  `refresh_quest`; the accept checks at the official call sites (level-up, obtain item, global
  var write, open state, level tag, `onQuestVarUpdate` on every var write and start);
  `QuestExecFailures` and its counter; 058's `AddQuestContentProgressReq`; 032's routes in the
  game seam (`EnteredScene`, `LeftQuestSceneRange`, `GadgetStateChanged`, `GroupTriggerFired`,
  `GroupMonstersCleared`, `MonsterDied`, `LevelTagChanged`, `GameHourPassed`, `GameTimeChanged`,
  the team death, `SceneTransToPointReq`) and the scene range intents. Execs are slice B.
- [11-19-2026] (06:49:47) Deviations from the design above, each official 3.4 or 7.2 data:
  contents take an update fn and an optional refresh fn instead of `ContentMode`, and steps are
  ADD, SET or SUB (floored at 0) with no cap at `count`; a matched content notifies
  `QuestProgressUpdateNotify` even when its value is unchanged, and a start always notifies;
  updates skip a guest and a single-mode quest in multiplayer; no `RefreshKey` or `QuestIndex`
  (official refreshes only on start and login, and updates scan the live quests); conds carry no
  `on` field and no `CondCx.raised`, since the accept checks run where official calls
  `tryAcceptQuestByCond`; `QuestFacts` is `WorldReads`, fn pointers the seam installs;
  `QuestTrigger` variants follow the built world events; `KILL_MONSTER` goes to the killer's
  player and `MONSTER_DIE` to the scene owner; the 7.2 `GADGET_STATE_CHANGE` state is read from
  `param_str` (3.4 read `param[2]`) and the `LEAVE_SCENE_RANGE` centre from its `param_str`
  `[scene_point:x,y,z]`; an unsupported cond stays false (3.4 `default:` returns true);
  `ExecParams` is left to slice B; the shared `QuestExecFailures` lives on `WorldPreset`, as there
  is no `ProcessResources`.
- [11-19-2026] (06:49:47) Not built, by reason. No driver on main: `COMPLETE_TALK` and
  `COMPLETE_ANY_TALK` (060), `LUA_NOTIFY` cond and content (the script binding), `TIME_VAR_*`
  conds and contents (time vars), `ADD_QUEST_PROGRESS` (slice B exec), `DESTROY_GADGET` (main now has
  world-gadget's `GadgetDied`; its route waits on this branch's merge of main), `SKILL` (no skill cast event), `PATTERN_GROUP_CLEAR_MONSTER` (no pattern groups),
  `WORKTOP_SELECT` (`NotifyQuestWorktopSelection` unbound), `CUR_CLIMATE` (no climate),
  `INTERACT_GADGET` (raised only by quest gadgets). Not recovered without a guess:
  `LEAVE_SCENE_RANGE_AND_ROOM` (a named point and rooms), `OPEN_CHEST_WITH_GADGET_ID` (a group's
  city), `UNLOCK_TRANS_POINT_WITH_TYPE` (city tables), `OBTAIN_MATERIAL_WITH_SUBTYPE` (the
  material type codes), `AVATAR_CAN_CHANGE_ELEMENT` and `AVATAR_ELEMENT_*` (the element read is
  an unresolved virtual call), `PLAYER_ENTER_REGION` (its params are only inferred). M5+, M7 and
  M8+ entries wait on their plans.
- [11-19-2026] (09:30:00) Review fixes, each official 3.4: `TRIGGER_FIRE` matches the
  `TriggerExcelConfigData` id the seam resolves from scene, group and trigger name (resources
  reads the table); `OBTAIN_VARIOUS_ITEM` reads its `param_str` list; a removed quest
  unregisters its scene range; `HISTORY_GOT_ANY_ITEM` accepts run on each obtained item; the
  level tag accepts run before its update; a refused `AddQuestContentProgressReq` leaves
  `content_type` 0; the tables are pinned to the M5 catalog rows and all `Official`. Agent pick
  pending a human ruling: `WorldReads` instead of 058's `QuestFacts` (001 section 5, 032, 058).
  Not built: the named dummy point form of `LEAVE_SCENE_RANGE`, which still passes the gate.
- [11-19-2026] (09:55:52) Second review fixes: `no_3_4_entry_is_marked_recovered` checks only the
  M5 3.4 cond and content kinds, so a later `Recovered` entry passes it; the test list and 058's
  var and blocked-on-059 sentences match the build.
- [11-19-2026] (10:20:43) Slice B design, each official 3.4 `PlayerQuestComp::execAction`:
  - `ExecParams` reads params as official `strVecToNum` and `splitToList`: a missing index is
    `ExecError::MissingParam`, extra params are ignored, a blank value reads 0 and a padded one is
    refused (official `strToNum` compares the parse end with the untrimmed length), a number
    must fit its type whole (`u32`, `i32`, `f32`), a flag is 0 or 1, and
    `list(index, separators)` splits on every listed separator and reads each piece as a scalar
    (blank 0, padding refused); `trimmed_list` trims each piece first, used only where official
    passes `auto_trim` (`REFRESH_GROUP_SUITE`, `REFRESH_GROUP_SUITE_RANDOM`, `NOTIFY_GROUP_LUA`).
  - Quest execs (`exec/quest.rs`): `ADD_QUEST_PROGRESS` queues `ContentEvent::AddProgress`, which
    the `ADD_QUEST_PROGRESS` content adds by its count when `params[0]` is the id; the quest and
    global var execs read the current value and write it back (`INC` and `DEC` wrap as `int32`);
    `RANDOM_QUEST_VAR` draws from `min..=max - 1` and `RANDOM_CLOSED_QUEST_VAR` from
    `min..=max`, both as official `RandomUtils::rand` (reversed bounds swap); `ROLLBACK_QUEST`
    queues `RollbackParent` to `params[0]` whether or not the avatar is dead (official only
    delays the rollback teleport then, and no rollback here teleports); `ROLLBACK_PARENT_QUEST`
    is official `tryResetParentQuest`: every child removed with its post quests, the parent
    dropped, every child accepted again; `UPDATE_PARENT_QUEST_REWARD_INDEX` refuses an index past
    the main's reward list.
  - Item execs (`exec/items.rs`): only materials count (official `getPackMaterialCount`); each
    line takes `min(held, count)`, a line holding none is skipped, and the rest are paid under
    `ACTION_REASON_QUEST_ACTION`. `DEL_PACK_ITEM_BATCH` reads `id:count,id:count`,
    `DEL_ALL_SPECIFIC_PACK_ITEM` a comma list of ids.
  - Player execs (`exec/player.rs`): `UNLOCK_POINT` unlocks each listed point and stops at the
    first that cannot unlock, `UNLOCK_AREA` tries every listed area; `SET_OPEN_STATE`,
    `SET_IS_FLYABLE` and `SET_IS_TRANSFERABLE` write player-core; `SET_IS_WEATHER_LOCKED` and
    `SET_IS_GAME_TIME_LOCKED` also set the owner's world lock through `LockWeather` and
    `LockGameTime`.
  - World execs (`exec/world.rs`) push intents the seam executes (`seam/quest_exec.rs`):
    `REFRESH_GROUP_SUITE` one `RefreshGroupSuite` per `group,suite;group,suite` pair,
    `REFRESH_GROUP_SUITE_RANDOM` one for a suite drawn evenly from the list after the group,
    `NOTIFY_GROUP_LUA` one `NotifyGroupLua` per listed group with the quest's state as the
    event, `ADD_SCENE_TAG` and `DEL_SCENE_TAG` `SetSceneTag`, `CHANGE_SCENE_LEVEL_TAG`
    `ChangeLevelTag`, `SET_WEATHER_GADGET` and `MODIFY_WEATHER_AREA` (`a;b` areas with `1;0`
    flags) `SetWeatherArea`, `SET_GAME_TIME` `SetGameTime` (fractional hours, as official
    `forceSetGameTime(60 * hour)`). Each executor acts only on the player's own world (official
    `getPersonalScene`), except a group exec on a dungeon scene, which needs the player in it.
  - Not built, each with no target on main: `LOCK_POINT`, `HIDE_SCENE_POINT`,
    `UNHIDE_SCENE_POINT`, `CHANGE_MAP_AREA_STATE`, `LOCK_FORCE`, `UNLOCK_FORCE`,
    `LOCK_PLAYER_WORLD_SCENE`, `UNLOCK_PLAYER_WORLD_SCENE` (player-core scene progress has none of
    these), the trial avatar and team lock execs, `CHANGE_SKILL_DEPOT`, `CHANGE_AVATAR_ELEMET`
    (no depot change), `INIT_TIME_VAR` and `CLEAR_TIME_VAR` (no time vars),
    `ADD_CUR_AVATAR_ENERGY` and `OPTIONAL_REVIVAL_TEAM` (no executor for player-core's
    `AddAvatarEnergy` or `ReviveAvatar`), `MODIFY_CLIMATE_AREA` (039 blocks climate),
    `RELOAD_SCENE_TAG` (no terrain reload), `REFRESH_GROUP_MONSTER` (no
    `refreshAllMonsterInGroup`), the world quest flow suite pair (no `refreshWorldQuestFlowSuite`),
    the pattern group pair (no pattern groups), and the dynamic group execs: world-group's
    `register_dynamic_group` does not refresh a loaded group to its init suite, its
    `unregister_dynamic_group` always unloads at once where official leaves a non-forced group
    (`params[1]` 1, 570 of 3,431 uses) loaded, and neither takes official's revise level.
  - Slice A follow-ups: `DESTROY_GADGET` takes `QuestTrigger::GadgetDestroyed { gadget_id }`,
    routed from world-gadget's `GadgetDied` to the world owner, and matches `params[0]` to the
    gadget id (official `Gadget::onDie` and `onGadgetDie`); the gate blocks a main whose
    `LEAVE_SCENE_RANGE` names a dummy point instead of `[id:x,y,z]` (or `[id:x,y,z,rx,ry,rz]`) as
    `Unsupported(Content(LEAVE_SCENE_RANGE))` until a dummy point table exists.
  - Tests: `ExecParams` parsing, each quest and item exec against the harness, the world execs'
    intents, the seam's scene resolution, `DESTROY_GADGET` and `ADD_QUEST_PROGRESS` contents, the
    gate's named point block. In-game: the group suite, Lua notify, item, time and weather execs.
- [11-19-2026] (11:05:00) Slice B built as designed above: 31 execs in `EXECS`, the exec
  intents' executors in the game crate's `seam/quest_exec.rs`, `ADD_QUEST_PROGRESS` and
  `DESTROY_GADGET` contents, the gate's named point block; `cond.rs` lists the 30 M5 execs left
  out in `M5_EXECS_WAITING`. The exec groups task stays open for the execs listed as not built.
  Catalog rows corrected from official: `DEL_PACK_ITEM` pays as `QUEST_ACTION`,
  `RANDOM_CLOSED_QUEST_VAR` takes a min and a max, `ROLLBACK_PARENT_QUEST` takes no param and
  resets the parent, `CHANGE_SCENE_LEVEL_TAG` takes only the level tag, `NOTIFY_GROUP_LUA` a group
  list, `MODIFY_WEATHER_AREA` paired `;` lists. `REFRESH_GROUP_SUITE_RANDOM` draws evenly, as
  official, so the plan's `QuestSuite` type is not needed: the intent carries a suite, 0 letting
  the group pick. `SetGameTime` has no extra days. Official ignores `SET_QUEST_VAR`'s third param
  (169 uses in 7.2), and so does this build.
- [11-19-2026] (11:09:23) Slice B review fixes: a padded scalar exec param is refused as official
  `strToNum`; a `LEAVE_SCENE_RANGE` centre may carry a rotation that is
  ignored (210 of 1,004 uses), so only the named point form is blocked; `SET_WEATHER_GADGET` and
  `MODIFY_WEATHER_AREA` are unbuilt (scene-level weather area open/close missing in
  world-scene), leaving 29 execs in `EXECS` and 32 in `M5_EXECS_WAITING`; the rollback move is
  a follow-up in 058's Progress. Post-3.4 execs considered and not recovered, no 7.2 client analysis having
  been done on this branch: `SET_OPEN_STATE_V2`, `BATCH_SET_OPEN_STATE`, `BATCH_SET_QUEST_VAR`,
  `SET_IS_GAME_TIME_LOCKED_V2`, `UNIQUE_RANDOM_QUEST_VAR`, `CLEAR_INFERENCE_PAGE_DATA` and
  `CHANGE_CURRENT_AVATAR` (the data shapes alone do not say what changed from the 3.4 sibling),
  `UNLOCK_AVATAR_TEAM_V2`, `LOCK_AVATAR_TEAM_V2` and the `GRANT_TRIAL_AVATAR_*_V2` pair (also
  no team lock or trial avatar target on main).
- [11-19-2026] (11:20:00) Final review fixes: `ExecParams` trims list pieces only where official
  passes `auto_trim` (`trimmed_list`, the group suite and Lua notify execs); a padded piece in
  `UNLOCK_POINT`, `UNLOCK_AREA`, `DEL_PACK_ITEM_BATCH` or `DEL_ALL_SPECIFIC_PACK_ITEM` is refused.
  The rollback move moved from 058's task list to a follow-up in its Progress, with no in-game
  item until it is built.
- [11-19-2026] (11:27:13) Weather exec design on `feat/world-scene-weather-areas`, each official
  3.4 `execAction`, over 039's new scene weather areas: `SET_WEATHER_GADGET` reads a height area
  (a weather row's `areaID`) and a state, any non-zero opening it; `MODIFY_WEATHER_AREA` reads
  `;` lists of height areas and states without trimming, pairs stopping at the shorter list.
  Each pushes `SetWeatherArea { uid, area_id, state: AreaState }` (`Open` or `Closed`). The
  seam executor acts only in the player's own world (official `getPersonalScene`): no row is
  logged and skipped, as official; a row whose scene is not `World` or `Room` is skipped
  (official `isPlayerScene` in `createPersonalScene`); then 039's `open_weather_area` or
  `close_weather_area`, a refusal logged. Tests: `exec/world.rs`
  `set_weather_gadget_opens_on_any_non_zero_state`,
  `modify_weather_area_pairs_areas_with_their_states`. In-game: the weather exec item in the
  seam's index.
- [11-19-2026] (11:35:16) Weather execs built as the design above: `SET_WEATHER_GADGET` and
  `MODIFY_WEATHER_AREA` moved from `M5_EXECS_WAITING` to `EXECS` (31 built, 30 waiting), the
  catalog rows unblocked, `SetWeatherArea` and `AreaState` in `intent.rs` and the seam executor
  in `seam/quest_exec.rs`. Both tests seen failing on `todo!()` stubs first. Its in-game item
  waits on 039's position weather notify.
- [11-19-2026] (11:56:35) 039 now takes players' weather from position (pick: official, banked), so
  the weather exec's in-game item no longer waits; the seam executor passes the row's scene to
  `open_weather_area` and `close_weather_area`.
- [11-19-2026] (12:33:39) From plan 060's review on `feat/player-quest-talk`: quest
  `SET_GAME_TIME` reads a bad hour as 0 and fails only a missing one, as official, through
  `exec::request_game_time`, which the talk exec shares; the global var execs' body is
  `exec::change_global_var`, also called by the talk execs.
- [11-19-2026] (14:47:04) On `feat/script-player-quest`: the `LUA_NOTIFY` content is built
  (official `isParamMatch`: `param_str` equals the key, no trim), driven by the new pub
  `trigger::lua_notify`, which 053's `AddQuestProgress` calls for the scene owner; `ContentEvent`
  carries the key, so it and `QuestOp` are `Clone`, no longer `Copy`. Test
  `lua_notify_matches_its_param_str_key`, seen failing first. Still not built: the `LUA_NOTIFY`
  cond (official sets the key parsed as a number while the accepts run; no 7.2 accept uses it)
  and `WORKTOP_SELECT` (`NotifyQuestWorktopSelection` stays unbound).
- [11-19-2026] (21:59:49) Server-side-only data this plan meets is recorded in 079 entry
  `079#post-34-quest-talk-and-watcher-server-types`.
- [11-20-2026] (00:52:18) Human decision: the slice A agent pick stands; `WorldReads` instead of
  058's `QuestFacts` is crossing mechanism 8 (001 section 5, 032, 058).
- [11-20-2026] (01:04:07) `WORKTOP_SELECT` content built for 053's `NotifyQuestWorktopSelection`
  (human, 2026-11-19, bound in script-world-gadget): `QuestTrigger::WorktopSelect { scene_id,
  group_id, config_id }` to the context player, matched as official `onWorktopSelect` and
  `isParamMatch` (`param[0]` 0, `param_str` `"scene,group,config"`); `SelectWorktopOptionReq`
  drives nothing here, as official. Test
  `worktop_select_matches_param_0_and_the_scene_group_config_string`, seen failing on a `todo!()`
  stub. The table row above is corrected (official carries no option).
- [11-20-2026] (01:58:03) On `feat/world-scene-terrain-reload`, from the human's answer of
  2026-11-19 (build 039's dummy point table, ungate the named ranges): `scene_range` takes the
  world and reads a named `param_str` through `WorldReads::dummy_point`, which the game seam
  installs over 039's `SceneDummyPoints` (official `SceneRange::getPosFromConfig`); a range with
  no centre is logged and not registered. The gate no longer blocks the 237 named uses; all 237
  names are found in the 7.2 pack's dummy point files. Tests
  `a_named_scene_range_centres_on_the_scenes_dummy_point`,
  `a_leave_scene_range_on_a_named_point_is_startable` and the seam's
  `the_dummy_point_read_finds_the_scenes_named_point`, seen failing on a `todo!()` stub first.
- [11-20-2026] (01:27:00) Opening chain design on `feat/player-quest-opening-chain`, each official
  3.4. The Prologue chain in story order is 351, 352, 353, 355, 354, 360, 356, 357, 358, 306 to
  308, 309, 311 (Act I, series 1001), then Act II from 370 and Act III from 397. `quest-report`
  blocks 351 on `LOCK_POINT`, 352 on `CHANGE_AVATAR_ELEMET`, 353 on `SKILL` and
  `ADD_CUR_AVATAR_ENERGY`, 357 on `ENTER_DUNGEON`, 306 to 308 on the dungeon contents and the
  trial avatar execs, 309 on `FINISH_DUNGEON`. Types, in that order:
  - `LOCK_POINT` (`exec/player.rs`): `params[0]` scene, `params[1]` a `,` list; player-core's
    `lock_points` locks them in order and sends one `ScenePointUnlockNotify` with the list; the
    first point with no config refuses the exec and sends nothing (official
    `PlayerSceneComp::lockPoint` stops at the first failure and skips the notify).
  - `ADD_CUR_AVATAR_ENERGY` (`exec/world.rs`): no params; pushes `FillCurAvatarEnergy { uid }`,
    which the seam executes as official `changeCurEnergy(getMaxEnergy)` on the player's current
    scene avatar through world-combat's `add_energy`; nothing happens with no current avatar.
  - `SKILL` (`content/player.rs`): event content, `params[0]` the skill id, `ADD 1` on
    `QuestTrigger::Skill { skill_id }`. Two drivers, as official: world-combat's
    `EvtDoSkillSuccNotify` handler emits `SkillSucceeded { uid, caster, skill_id }` for an avatar
    caster (official `SkillEvent` to the sender), and world-ability's `AvatarSkillStart` action
    emits `AvatarSkillStarted { avatar, skill_id }` (official `AbilityAvatarSkillStartEvent` to
    the avatar's owner). The seam drops the first, like official, when the skill is the caster's
    current depot's first skill (the normal attack, `Avatar::getFirstSkillId`).
  - Dungeon contents (`content/dungeon.rs`): `ENTER_DUNGEON` adds 1 on `EnterDungeon
    { dungeon_id }`, raised from 041's `EnteredScene` when the scene is a dungeon (official
    `triggerEnterSceneEvent`, which also checks the enter type is dungeon; `EnteredScene`
    carries no enter type, and no login lands in a dungeon here). `FINISH_DUNGEON` and `FAIL_DUNGEON` add 1 on `DungeonSettled` per settled player,
    success finishing and any other outcome failing (official `playerSettle`), and record the
    outcome in `QuestBook::last_dungeon_settle` (official `last_dungeon_settle_map_`, saved as
    `QuestCompBin.last_dungeon_settle`, cleared at the end of the login refresh). Their refresh
    reads 1 when the record says so and the player is not in that dungeon now (official
    `isLastDungeonFinished`, `isLastDungeonFailed`, `getCurDungeonId` through a new
    `WorldReads::cur_dungeon`), only in the login refresh: official skips the record when the
    quest was just created (`refreshProgress`'s `is_new_created`), so the refresh reads the
    record only while the login refresh's `Refreshing` marker is on the player.
  - `CHANGE_AVATAR_ELEMET` (player-core `avatar/depot.rs`, 056's design): `check_change_element_to`
    and `change_element` on the current avatar (`ActiveTeam.current`): the depot of
    `candSkillDepotIds` whose energy skill's `costElemType` is the element, refused `FAIL` with
    none (official -1) and `SKILL_DEPOT_IS_THE_SAME` (911) for the current one. The exec only
    checks and pushes `ChangeAvatarElement`; the seam zeroes the old element's energy through
    world-combat's `zero_energy`, then player-core's `change_element` opens the new depot's
    state, rebuilds the depot, talent and base sources, and sends `AvatarSkillDepotChangeNotify`
    to the avatar's scene, or its owner off field (official `changeSkillDepotId`).
  - `GRANT_TRIAL_AVATAR` and `REMOVE_TRIAL_AVATAR`: need 056's `trial.rs` and 057's trial team;
    built after the above if the batch allows, else reported.
  - Time of day (039, 054): a fresh owner's `OwnedWorld` is created at `FirstLogin` with
    `CONST_VALUE_INIT_GAME_TIME` hours (7.31 in 7.2, so 438 minutes, official
    `PlayerBasicComp::onFirstLogin`'s `(int)(hours * 60)`), with game time and weather locked
    and `IS_GAME_TIME_LOCKED` and `IS_WEATHER_LOCKED` at 1, as the same official function sets
    them. The opening stays at 07:18 until 357's `SET_IS_GAME_TIME_LOCKED 0`, and the weather
    holds until 360's `SET_IS_WEATHER_LOCKED 0`.
  - Accept path: official accepts at login (`PlayerQuestComp::onLogin`, `refreshQuestComp`,
    `tryAcceptQuestByCond` then `tryStartAllQuest`), before the born screen; ours runs the same
    `Login` refresh, so once 351 is startable 35104 (no accept conds) is accepted with no change
    to the born code.
  - Tests: one per exec and content; the dungeon settle record and its refresh; the seam's skill
    filter; world-scene's first login clock; player-core's element change; a real-pack test
    (`tests/pack.rs`, `OPEN_SHEN_TEST_PACK`) that a fresh player's first login accepts 35104 and
    that Act I's mains are startable. In-game: the items the brief lists, in the seam and quest
    indexes.
- [11-20-2026] (01:37:34) Opening chain built as designed above on
  `feat/player-quest-opening-chain`, each test seen failing on a `todo!()` first: `LOCK_POINT`,
  `ADD_CUR_AVATAR_ENERGY` (`FillCurAvatarEnergy`, the seam's `add_energy` of the max on
  world-scene's current avatar), `CHANGE_AVATAR_ELEMET` (player-core `avatar/depot.rs`), `SKILL`
  (world-combat `SkillSucceeded`, world-ability `AvatarSkillStarted`), `ENTER_DUNGEON`,
  `FINISH_DUNGEON` and `FAIL_DUNGEON` with the saved `last_dungeon_settle`; all `Official`. The
  real-pack test `tests/pack.rs` pins 35104's accept at a first login and Act I's startability.
  `quest-report` now: Act I's 306, 307 and 308 blocked only on `GRANT_TRIAL_AVATAR` and
  `REMOVE_TRIAL_AVATAR`, so Act I is partial; Act II's 20101 on those and `INTERACT_GADGET`; Act
  III's 394 on the trial pair and 388 on `REFRESH_GROUP_MONSTER`; every other Act I to III main
  startable.
  Not built, each a task of its own: trial avatars (official `setUpTrialAvatarInTeam` creates
  the avatar with template gear and a dynamic level, compares combat force with a formal one,
  puts it in the temp team and syncs the scene team; 056 `trial.rs` and 057's overrides are
  unbuilt); `INTERACT_GADGET` (no driver); `REFRESH_GROUP_MONSTER` (official
  `Group::refreshAllMonsterInGroup` has no world-group counterpart); the 7.2
  `unlocked_skill_depot_id_list`. No Act I to III step lacks accept data, so 079 gains
  nothing.
- [11-20-2026] (02:31:16) Review fixes on `feat/player-quest-opening-chain`: a new owner starts with game
  time and weather locked and both lock props at 1 (official `onFirstLogin`; 35104's seeded begin
  exec no longer carries the lock alone); `LOCK_POINT` sends one notify for its list and none on a
  failure; `CHANGE_AVATAR_ELEMET` zeroes the old element's energy before the swap (the exec
  pushes `ChangeAvatarElement`, the seam runs world-combat's `zero_energy` then player-core's
  `change_element`) and the notify goes to the avatar's scene; a dungeon the player is in when
  the quest book is saved is saved as a failed settle, so a logout inside a running domain fails
  its `FAIL_DUNGEON` steps at the next login (official `last_unsettled_dungeon_id`, set by
  `ENTER_DUNGEON`'s trigger and cleared by the settle or the next scene entry). Tests: the login
  refresh finishing a quest from a recorded settle, a quest started inside that refresh ignoring
  it, the unsettled save failing its quest at login, and the real-pack test now runs the born
  step. Act I stays partial: 306 to 308 wait on trial avatars.
- [11-20-2026] (02:50:18) Second review fixes on `feat/player-quest-opening-chain`, after merging
  main: the login refresh holds the op queue across `refresh_all` and the settle clear (official
  `refreshAllQuestProgress` under one `QuestOperatorGuard`), so a quest a refresh finish or fail
  accepts starts after the record is cleared and reads 0. Test
  `a_post_quest_of_a_login_refresh_finish_ignores_the_recorded_settle`, seen failing first.
- [11-20-2026] (02:40:00) Trial avatar exec design on `feat/player-core-trial-avatars`, official
  3.4 `PlayerQuestComp::execAction`, in a new `exec/trial.rs`:
  - `GRANT_TRIAL_AVATAR`: `params[0]` the trial id (missing or bad is a param error), `params[1]`
    the optional `is_force_grant` flag (read, and moot while the combat force comparison is not
    built); player-core's `trial::grant` with `TrialGrant::Quest(main)`, a refusal ending the
    exec as `Refused`.
  - `REMOVE_TRIAL_AVATAR`: `params[0]` the trial id; 0 is skipped with a `debug!`, as official
    logs and skips; `trial::remove` with notifies, its result ignored like official's.
  - Login: a `Login` hook in the same file removes, without notifies, every trial avatar whose
    granting main is not running (official `checkAndClearInvalidTrialAvatar` keeps one while a
    quest of its `trialAvatarList` is unfinished; that column is server-only,
    `079#trial-avatar-loadouts`, so the granting main stands in).
  - Tests: param errors and refusals, a grant and remove round trip on the exec pair, the login
    removal; the real-pack `tests/pack.rs` pins 306 to 308 and 394 startable once the opening
    chain branch is merged. The `_AND_LOCK_TEAM` variants stay unbuilt.
- [11-20-2026] (02:51:05) Trial avatar execs built as designed above on
  `feat/player-core-trial-avatars`: `GRANT_TRIAL_AVATAR` and `REMOVE_TRIAL_AVATAR` in
  `exec/trial.rs`, moved from `M5_EXECS_WAITING` to `M5_EXECS`, and `clear_ended_trials` on
  `Login` after the quest refresh.
  On this branch's main base, quest-report blocks 306 to 308 and 394 only on `ENTER_DUNGEON` and
  `FAIL_DUNGEON`, which the opening chain branch builds; 20101 also waits on `INTERACT_GADGET`.
  The real-pack startable test for 306 to 308 and 394 waits on that branch's `tests/pack.rs`.
- [11-20-2026] (03:02:27) Main merged into `feat/player-core-trial-avatars` after the opening chain
  landed: `tests/pack.rs` now pins Prologue Act I startable, the 306 to 308 temples included,
  394 startable, and 20101 blocked only on `INTERACT_GADGET`.
- [11-20-2026] (03:34:29) Trial avatar cleanup fix design on `feat/player-core-trial-avatars`,
  official 3.4: `checkAndClearInvalidTrialAvatar(is_notify = true)` runs from
  `PlayerQuestComp::afterQuestOpProcessed` at the end of every `QuestOperator::process`, and
  login uses `PlayerAvatarComp::checkAndClearInvalidInformalAvatarOnLogin` (the avatar component
  logs in before the quest component), which removes without notifies. The earlier entry named
  the first as the login call; both are built now:
  - `exec::clear_ended_trials(world, player, DelNotify)`: `push_all` runs it with `Send` once
    the outermost drain is idle again; a `Login` hook registered before the quest refresh runs it
    with `Skip`.
  - Keep rule: official keeps a quest trial avatar while a quest of its `trialAvatarList` is
    unfinished (server-only, `079#trial-avatar-loadouts`). The stand-in is now the granting sub
    quest still `Finished` in a running main: `GRANT_TRIAL_AVATAR` passes `TrialGrant::Quest
    { main, quest }` with `cx.quest`, saved by player-core. A finish exec grant's step is
    finished by the drain's end (a begin exec grant: see the 03:56:20 entry); a rollback to or
    past it (306 to 308's failed domains roll back to 30602, 30702, 30802) re-accepts or
    removes it, and the trial avatar leaves with notifies, so the next entry grants again. A
    main that ends takes its trial avatars back in session.
    One of the 51 7.2 grants (40015's trial 13) is removed only in another main; the stand-in
    takes it back when 40015 ends.
  - `GRANT_TRIAL_AVATAR` passes `params[1]` as player-core's `GrantMode` (official
    `is_force_grant`), now that 056 builds the combat force comparison.
  - Tests: a finished main takes its trial avatar back at the end of the drain with
    `AvatarTeamUpdateNotify` and `AvatarDelNotify` and no relog; a rollback to the granting step
    does the same; the login hook still removes silently.
- [11-20-2026] (03:38:02) Trial avatar cleanup fix built as designed above on
  `feat/player-core-trial-avatars`: `push_all` runs `clear_ended_trials` with notifies once
  the outermost drain is idle, the `Login` hook runs it silently before the quest refresh,
  and `GRANT_TRIAL_AVATAR` passes its granting step and `params[1]` as `GrantMode`. Tests
  `a_main_that_ends_takes_its_trial_avatar_back_when_the_drain_ends` and
  `a_rollback_to_the_granting_step_takes_the_trial_avatar_back`, seen failing first.
- [11-20-2026] (03:56:20) Trial avatar begin exec fix design on `feat/player-core-trial-avatars`.
  The 7.2 data grants trial avatars from 51 finish execs in the quest data and one begin exec in
  the server accept overlay: 20101's 2010102 grants trial 11 when it starts, and 2010151 removes
  it. The keep rule above held only `Finished` steps, so the drain that started 2010102 took
  trial 11 straight back.
  - `is_kept` takes the `TrialAvatar`: its granting step `Finished` in a running main, or
    `Unfinished` there when the step's accept begin execs hold a `GRANT_TRIAL_AVATAR` of that
    trial id. A finish exec grant stays `Finished`-only, so the 306 to 308 rollbacks still
    remove.
  - 394 removes Venti itself: the accept overlay orders 39401, 39404 (grants 5), 39402, 39403,
    and 39403's finish exec removes 5. Its in-game check goes; 306's failed domain check already
    covers the drain-end cleanup, since 30603 rolls back to 30602 with no `REMOVE_TRIAL_AVATAR`.
  - A relog inside 306's domain fails the domain (unsettled at save), so Amber leaves; the relog
    check that keeps a trial avatar moves to 20101's trial 11 after 2010102.
  - Test: a step whose begin exec grants a trial avatar keeps it through the drain and a login,
    and a later step's `REMOVE_TRIAL_AVATAR` takes it back.
- [11-20-2026] (05:42:04) Trial avatar begin exec fix built as designed above on
  `feat/player-core-trial-avatars`: `is_kept` keeps an `Unfinished` granting step whose begin
  execs grant that trial id. Test
  `a_begin_exec_grant_stays_while_its_step_runs_until_a_remove_exec`, seen failing first; the
  relog and 394 in-game checks in `src/INDEX.md` reworded to match.
- [11-20-2026] (03:14:00) Design, quest entity requests on `feat/game-quest-entity-requests` (the
  human's in-game finding: 35504's Dvalin's tear never spawns). Seam file
  `src/open-shen-game/src/seam/quest_entity.rs`, after official 3.4 `QuestHandler` and
  `PlayerSceneComp::createEntityFromClient`:
  - `QuestCreateEntityReq`: the response echoes `entity`, `quest_id`, `parent_quest_id` and
    `is_rewind`; a nonzero `quest_id` replaces the parent with its row's main (0 when unknown,
    `findParentQuestId`). No scene answers `FAIL`. The target scene is `entity.scene_id`, or the
    current dungeon when it is 0; a dungeon must be the current scene, a world or room scene must
    be in the player's own world and loaded (agent: official creates it in the player's personal
    world). An `npc_id` replaces the player's quest NPC of the same id and parent (agent: respawned
    rather than moved) and needs no script. Any other kind needs the parent's
    `Q<main>ShareConfig.lua` to list it under the quest in `rewind_data`, then `quest_data`
    (`findMonsterConfig`, `findGadgetConfig` with its chest drop, `findItemConfig`), and the parent
    running (`parent_state` is `None`). A monster spawns at the request's level, a gadget bare with
    the request's born type (one with a chest drop id answers `FAIL`, not built), an item as one
    owner-only trifle of count 1 at the exact position under `QUEST_ITEM`, picked through the
    existing `GadgetInteractReq` path so `OBTAIN_ITEM` counts it. Every created entity carries
    `QuestEntity { creator }` and leaves when its creator leaves the world (official
    `addDisconnectDestroyEntity`); nothing is saved, the client asks again with `is_rewind`.
  - `QuestDestroyEntityReq`: the scene of `scene_id` in the player's own world, else the current
    one; the entity must carry `QuestEntity` (`getIsClientCreated`); it leaves with `VISION_MISS`.
    The response echoes `entity_id` and `scene_id` only, as official.
  - `QuestDestroyNpcReq`: only an NPC the create request made for that NPC id and parent
    (official `quest_npc_entity_map_`: non-group NPCs only) leaves with `VISION_MISS`; none answers
    `FAIL`. Group NPCs are never touched, and nothing re-creates the NPC later.
  - `QuestTransmitReq`: not built; the 7.2 dump has no `QuestTransmitReq` mapping and its point
    check needs the share config's transmit points (058's quest scripts question).
  - Tests: unit tests for the parent resolution, the scene resolution, the share config listing
    (rewind before quest data, gadgets by id and chest drop) and the NPC lookup; a real-pack test
    in `tests/pack.rs`: 35503's request spawns the tear, picking it grants 100135 and finishes
    35504, and a destroy NPC request for Paimon with nothing created answers `FAIL`. Spawning,
    sight and the client's reaction are in-game checks.
- [11-20-2026] (03:22:26) Built, test-first, as designed above: `seam/quest_entity.rs` with the
  three handlers and the `Leaving` cleanup; world-gadget's `spawn_trifle` is now public for the
  item path. Unit tests pin the parent resolution, the scene resolution, the share config listing
  and the quest NPC lookup; `tests/pack.rs` pins 35503's tear request spawning the tear, its
  pickup granting 100135 and finishing 35504, its destroy, an unlisted item (201) refused, a
  created Paimon removed only by its own parent's destroy, and Paimon's destroy with none created
  answering `FAIL`. Agent picks: the share config check reads `Q<main>ShareConfig.lua` through the
  world VM per request (058's quest scripts question stays open for the full types); a quest NPC
  already there is respawned instead of moved; a world or room scene must be the player's own
  world's and loaded; a gadget with a chest drop id answers `FAIL`. The 7.2 dump maps the create,
  destroy entity and destroy NPC pairs (8659/3512, 9293/20032, 21951/3635) but not
  `QuestTransmitReq`, so the transmit request stays unbuilt.
- [11-20-2026] (03:22:26) Two Paimons in Act I: the server never spawns NPC 1005 (no 7.2 scene
  group lists it, and a gate trace of a 7.2 session shows the server sending only NPCs 10094 and 1201),
  and the client sent no `QuestCreateEntityReq` for an NPC. Official 3.4 removes only NPCs made by
  the create request (`addQuestNpcEntity` skips group NPCs), so the destroy requests for 351 to
  353 answer `FAIL` here as there; they were unanswered before. Whether the client drops its own
  Paimon on that answer is the in-game check on `quest_entity.rs`.
- [11-20-2026] (03:44:41) Review fixes for the quest entity requests, designed then built:
  - Tear expiry: world-gadget's `spawn_trifle` takes `lifetime: Option<Duration>`; drops and
    element balls pass `Some(TRIFLE_LIFETIME)`, the quest item path `None`, since official
    `TrifleComp::start` sets no timer for a gadget without `timer.life_time` (the tear's 70300038
    has none). Test `a_trifle_without_a_lifetime_outlives_the_default_one`.
  - Disconnect: official `destroyEntityWhenDisconnect` runs on every disconnect and logout, but a
    disconnect inside `reconnect_grace` only holds the player here, so `save::hold` calls
    `destroy_created` too; a relogin finds no tear and the client's rewind asks again. Pack test
    `leaving_removes_the_tear_its_creator_left_behind`.
  - Quest NPC fields: `Npc` and `NpcSpawn` gain `parent_quest: MainQuestId` (0 for group NPCs),
    set from the resolved parent, and `SceneNpcInfo` sends it with `room_id`, read from the room
    sight (0 outside a room scene). The 7.2 client numbers `SceneNpcInfo` as shared `define.proto`
    (npc 1, room 2, parent quest 3, block 4); 009's shared check found no difference. Tests on
    `npc/mod.rs` info and the pack test of a created Paimon.
  - Room: in a room scene the created entity moves to the request's `room_id` after its spawn
    through world-scene's `move_room`, the `EntityMoveRoomNotify` path (official sets `room_id` in
    every param). The call is wiring; `npc/mod.rs`'s room test covers the move and the info.
  - NPC replace: the new quest NPC spawns first and the old one leaves only after that succeeds,
    so a failed spawn keeps the old one (official keeps it when its move fails). No test: a
    failing spawn of a known NPC cannot be staged.
  - Built test-first. Seen failing first: `a_trifle_without_a_lifetime_outlives_the_default_one`,
    `a_quest_npc_reports_its_parent_and_the_room_it_stands_in`,
    `leaving_removes_the_tear_its_creator_left_behind` and the parent assertion in
    `destroying_a_created_quest_npc_removes_only_that_parents_one`. New unticked in-game checks
    on `quest_entity.rs`: the tear outlives 10 minutes, a relogin inside the grace shows one tear.
- [11-20-2026] (05:50:01) Review fix: official `onDisconnect` runs `destroyEntityWhenDisconnect`
  at once, so `save::hold` now calls `destroy_created` before detaching (guarded on the seam being
  registered) and the `PlayerPhase::Login` hook is gone; it ran after `attach` and sent the tear's
  disappear ahead of `PlayerLoginRsp`. The hold call is wiring; the pack test is now
  `leaving_removes_the_tear_its_creator_left_behind`, seen failing with the `Leaving` hook unset.
  The relogin in-game check on `quest_entity.rs` stays unticked.
- [11-20-2026] (03:34:45) Story driver design on `feat/player-quest-interact-and-refresh`, each
  official 3.4. `quest-report` blocks 388 only on `REFRESH_GROUP_MONSTER` and 20101 on
  `INTERACT_GADGET` and the trial pair.
  - `INTERACT_GADGET`: official `QuestGadgetComp::interact` raises `InteractGadgetEvent
    { gadget_id, group_id }` to the interacting player on a `Finish`, then the gadget dies
    (`LIFE_DEAD`, `VISION_DIE`); `interactCheck` is 0 and only the comp's gadgets raise it. The
    comp sits on excel type `QuestGadget` (38), which the interact row's comp displaces, and
    answers `INTERACT_QUEST_GADGET` (14). `onInteractGadget` matches `params[0]` to the gadget id
    alone, so the trigger is `QuestTrigger::InteractGadget { gadget_id }`, routed by the seam from
    048's `GadgetInteracted` when its kind is `QuestGadget`. 20101's gadget 70700016 is created
    by the quest itself (`Q20101ShareConfig`); any gadget spawned through world-gadget's
    `spawn_gadget` gets the comp, so quest-created gadgets need no extra hook.
  - `REFRESH_GROUP_MONSTER`: official `execRefreshGroupMonster` reads `params[0]` as the group
    (strict `strToNum`), finds it in the player's current scene (`Scene::findGroup`, loading it)
    and runs `Group::refreshAllMonsterInGroup`; the catalog row's scene param is wrong (the 7.2
    data has one param). The exec pushes `RefreshGroupMonster { uid, group_id }`; the seam
    runs 046's `refresh_all_monsters`.
  - Tests: `interact_gadget_matches_the_gadget_id`,
    `refresh_group_monster_asks_for_the_group_in_params_0`, and the real-pack
    `main_388_is_startable` and `main_20101_waits_only_on_the_trial_avatars`. In-game: 20101's
    harp step and 388's monster refresh.
- [11-20-2026] (03:47:34) Story drivers built as designed above, all `Official`, each test
  seen failing on a `todo!()` stub (the real-pack pair on the missing table entries): `INTERACT_GADGET` in
  `CONTENTS` and `REFRESH_GROUP_MONSTER` in `EXECS` (moved out of the waiting lists), the
  seam's `GadgetInteracted` route and `RefreshGroupMonster` executor. `quest-report`: 388 is
  startable, 20101 waits only on `GRANT_TRIAL_AVATAR` and `REMOVE_TRIAL_AVATAR`, and 9 more
  mains are startable (4,477 blocked before, 4,468 after); no main is blocked on either type now.
  Nothing here is server-side only, so 079 gains nothing.
- [11-20-2026] (05:48:12) Review fixes: 046's `refresh_all_monsters` respawns only a dead
  current-suite monster and clears the dead record of every monster it brings back; the 388
  in-game check names step 38801 as the plot after the 1062 trigger.
- [11-20-2026] (06:22:36) From 055 and 056 (`feat/player-core-gain-avatar-on-use`): player-core runs
  `ITEM_USE_GAIN_AVATAR` on gain, so an avatar card granted as a step's gain item or a main's
  reward adds the avatar and puts it in a current team of three or fewer. 307's and 308's
  rewards (the 7.2 client's reward rows) now grant Kaeya and Lisa. 35402's gain item 1021 (Amber)
  comes from AstaPS-Resource's restoration, not official data; once the quest accept overlay
  carries it, finishing 35402 adds Amber as slot 2 for 35404's switch tutorial.
- [11-20-2026] (06:57:02) Slice B part 1 design on `feat/player-quest-slice-b-world`, each official
  3.4 `PlayerQuestComp::execAction` unless marked recovered:
  - Time vars (`time_var.rs`, official `ParentQuest` time vars): `INIT_TIME_VAR` sets key
    `params[0]` (0 to 9, `QUEST_TIME_VAR_LEN`) of the exec's parent to now in unix seconds;
    `CLEAR_TIME_VAR` erases key `params[1]` of parent `params[0]` (0 is the exec's own) and
    notifies only when one went; both send the parent's whole map in
    `QuestUpdateQuestTimeVarNotify` with `parent_quest_id` unset. The conds read the parent,
    key and hours (`GT_EQ`) or reset days (`PASS_DAY`) from `params`; the contents read parent and
    key from `params` and the amount from `param_str` (blank 0, unreadable matches, official
    `isParamMatch`). An unset var or one set after now never holds. Days are reset boundaries
    (player-core's `boundaries_crossed` over `DailyRules`, official `getTimeDay` with
    `NextDayClock`). The contents move only on the check timer (official `refreshProgress` has no
    time var case) and are only ever set to 1. The check timer (official
    `tryStartCheckQuestTimeVarTimer`) repeats every 300 s and is never stopped; it starts on a
    successful `INIT_TIME_VAR` and at login when a parent holds a time var; each pass updates the
    contents, then accepts by both conds. Saved as `ParentQuestBin.time_vars_secs` (field 6),
    kept while the parent is, sent in `ParentQuest.time_var_map`.
  - Dynamic groups: `REGISTER_DYNAMIC_GROUP` pairs `,` lists of scenes and groups (trimmed,
    unequal lengths refused), `params[2]` the revise level only with exactly three params; an
    unknown scene is skipped, a dungeon or any scene but a world or room ends the list. Each
    pair registers in the player's own world, then a loaded group refreshes to its init suite
    (official `Group::refresh` with suite 0, chests cleared). `REGISTER_DYNAMIC_GROUP_ONLY` takes a
    group list in the first group's scene and an optional revise level, no refresh.
    `UNREGISTER_DYNAMIC_GROUP` takes a group list in the first group's scene; `params[1]` other
    than 0 leaves a loaded group until it is out of range (official `is_force_unload` false),
    anything else unloads at once. Official saves no registration: 058's `dynamic_groups` and
    `DynamicGroupBin` are dropped, as official `GroupsReplacementMgr` keeps `reg_groups_map_` in
    memory only and `afterPlayerLogin` clears the saves no login registration re-registered.
  - Map areas and points: `CHANGE_MAP_AREA_STATE` (a `MapAreaConfigData` row, any non-zero
    state opens) through player-core's `change_map_area` and `MapAreaChangeNotify` (plan 057);
    `HIDE_SCENE_POINT` and `UNHIDE_SCENE_POINT` (a scene and a `,` point list, one notify).
  - `REFRESH_WORLD_QUEST_FLOW_GROUP_SUITE`: `group,suite;group,suite`, each group's scene from
    `WorldReads::group_scene`, which must be a world or room scene or the list ends; a loaded
    world quest flow group takes the suite, forced (046's `refresh_world_quest_flow_suite`).
  - Recovered, each on its 3.4 sibling and the 7.2 data: `BATCH_SET_QUEST_VAR` (`,` lists of
    indexes and values, each pair a `SET_QUEST_VAR` in order); `ITEM_NUM_EQUAL` content
    (`ITEM_LESS_THAN` with `==`: set on a matching count change, recomputed on start);
    `PRESENT_AT_SPECIFIC_SCENE` content (`LEAVE_SCENE` with the scene matched: set on entering
    `params[0]`, or standing there on start).
  - Not recovered, each with two readings left: `SET_MAP_LAYER_UNLOCK_STATE` (which field of the
    7.2 map layer message carries layers, which scene's info, which notify in session),
    `SET_IS_GAME_TIME_LOCKED_V2` (the 3.4 lock, or a per-quest locked list behind the 7.2
    `GetGameTimeLockedQuestListRsp`), `DEL_SCENE_TEMP_RES` (no temp resource exists in the data
    to delete), content `TIME_VAR_PASS_REFRESH_POLICY` (no 3.4 sibling, its policy ids
    unexplained). `BATCH_SET_QUEST_VAR` writes past index 4 (7 mains) are refused as
    `SET_QUEST_VAR`'s are: the 7.2 data uses quest vars up to index 18 against official's five.
  - Tests: one per exec, cond and content, the time var save and login timer, player-core's
    map area change, save and point list; world-group's register, unregister and flow suite
    calls (046). In-game: map area 152 (70135), group 133004148 (427), flow suite of 133303011
    (73014).
- [11-20-2026] (06:57:02) Slice B part 1 built as designed above; every new test was seen failing
  on a `todo!()` stub first. The 7.2 data has no `finishCondComb` or `failCondComb` for steps that
  mix `PRESENT_AT_SPECIFIC_SCENE` or `ITEM_NUM_EQUAL` with other contents, so those take the
  default combination. `QuestUpdateQuestTimeVarNotify` has no 7.2 command id yet, so the gate
  drops it; login still carries the map. On the 7.2 pack, quest-report's mains blocked by an
  unsupported type fell from 1845 to 823 and startable mains rose from 66 to 99.
- [11-20-2026] (07:40:17) Slice B part 1 review fixes, each new test seen failing first:
  - `BATCH_SET_QUEST_VAR` is unrecovered again, as the 11-19 (11:09:23) entry recorded: the data
    shapes leave two readings (see Open questions, with the quest var count). Its mains are
    blocked by it again.
  - The time var check timer checks at once as it starts, inside the `INIT_TIME_VAR` exec or the
    login, then every 300 s (official `tryStartCheckQuestTimeVarTimer` calls
    `updateTimeVarQuest` inline).
  - The dynamic group refresh and the flow suite refresh look up an active group only (046's
    `find_active_group`), and the owner's login clears the saves of dynamic groups no login
    registration re-registered (046's `clear_unregistered_dynamic_saves`, official
    `afterPlayerLogin`).
  - `UNREGISTER_DYNAMIC_GROUP`'s 7.2 third param is ignored and listed in Open questions.
  - The design rewrites of 046, 057 and 058 are back to their owners' text; each change is a
    contract note in that plan's Progress. The intent block above matches `intent.rs`.
  - Evidence, `ITEM_NUM_EQUAL` content: 25 uses, all `[item id, count]` finish conds, the ids
    `MaterialExcelConfigData` rows (22 quest materials), counts 0 to 10; sibling `ITEM_LESS_THAN`
    with `==`. Most used: 76113 (step 7611301, four items at count 1, their finish execs taking
    them).
  - Evidence, `PRESENT_AT_SPECIFIC_SCENE` content: 359 uses, all `[scene id, 0]` with a blank
    `param_str`, 335 finish and 24 fail conds, the ids `SceneExcelConfigData` rows (279 dungeon,
    62 room, 18 world); sibling `LEAVE_SCENE` with the scene matched on entry. Most used: 6037
    (17 uses, step 603701 on dungeon scene 20343).
  - In-game: the two contents' most used steps, on `content/items.rs` and `content/scene.rs`;
    neither main is startable yet (no accept data among other blocks).
  - quest-report on the 7.2 pack: mains blocked by an unsupported type 823 -> 837 (1845 before
    the slice), startable mains 99 (66 before).
- [11-20-2026] (07:55:34) Second review fixes: `REFRESH_GROUP_SUITE`, `NOTIFY_GROUP_LUA` and the
  talk group check look up an active group only, and 046 drops a leaving player's dynamic
  registrations so a world reused for their next login starts with none (test seen failing first).
- [11-20-2026] (08:15:12) Slice B part 2 design on `feat/player-quest-slice-b-part-2`, each
  official 3.4 `PlayerQuestComp::execAction`. On main (6dcf9e75) `quest-report` over the 7.2 pack
  gives 99 startable mains and 837 blocked by an unsupported type.
  - `UNLOCK_AVATAR_TEAM` (`exec/trial.rs`): official `unlockTeamAvatarByQuest` does nothing when
    the quest team lock list is empty, then clears the parent's lock flag. Nothing fills that list
    here (`LOCK_AVATAR_TEAM`, the `_AND_LOCK_TEAM` grants and 057's team lock are unbuilt), so the
    exec does nothing. Agent pick: an entry rather than a block, since every state this server
    reaches takes official's empty branch; the build of the lock extends it.
  - `OPTIONAL_REVIVAL_TEAM` (`exec/world.rs`): `params[0]` the revival type (missing or bad fails
    the exec, as official); pushes `ReviveTeam { uid, refill }`, `TeamRefill` `Hp` (1), `Energy`
    (2), `HpAndEnergy` (3) or `Nothing` (any other: official still revives, then logs). The seam
    runs it in the player's world on each of their field avatars (official
    `foreachMyAvatarInSceneTeam`): a dead one revives at `ReviveRules::hurt_revive_hp_percent`
    under `ADD_REVIVE`, then HP to full with no reason (official `setCurHpFull`) and energy to max
    as the refill says. The catalog row's "hp percent" param is wrong: all 5 uses pass type 1.
  - Not built, by reason. No target on main: `UNLOCK_MIRROR_AVATAR_TEAM`,
    `LOCK_MIRROR_AVATAR_TEAM` and `UNLOCK_DUNGEON_MIRROR_AVATAR_TEAM` (no mirror avatars),
    `EXIT_VEHICLE`, `ENTER_VEHICLE`, `CLEAR_VEHICLE`, `CLEAR_FEATURE_TAG_VEHICLE` and contents
    `ENTER_VEHICLE` and `LEAVE_VEHICLE` (048 has no vehicles), contents `ACTIVITY_TRIGGER_UPDATE`
    and `ACTIVITY_TRIGGER_FAILED`, execs `ACTIVE_ACTIVITY_COND_STATE` and
    `INACTIVE_ACTIVITY_COND_STATE` and cond `ACTIVITY_END` (062 is unbuilt; the cond reads an
    activity schedule), `MODIFY_ARANARA_COLLECTION_STATE` (069 is unbuilt), `MODIFY_CLIMATE_AREA`
    (039 has no climate areas), contents `GCG_LEVEL_WIN` (no card game) and
    `ENTER_MY_HOME_WORLD` (no home world). No driver: contents `MAIN_COOP_ENTER_SAVE_POINT` and
    `MAIN_COOP_ENTER_ANY_SAVE_POINT` (060's `SaveMainCoopReq` refuses every save point while the
    coop graphs are unread, so nothing raises official `MainCoopSavePointEvent`). Post-3.4 with
    no reading the evidence fixes: `UNLOCK_AVATAR_TEAM_V2` (no V2 lock exists to read),
    `ACTIVE_DAMSELETTE_FREE_MOON_PHASE`, `SET_TPS_GLASSES_CHAT_PROGRESS`,
    `CHANGE_PLAYER_TRAIN_FIGURE_SGV`, `UNLOCK_EVENTS_ITEM`, `CLEAR_PERSISTENT_DUNGEON_SCENE`,
    `SET_WORKER_NOTEBOOK_DATA_VALUE`, `DEFERRED_DUNGEON_NOTIFY_GROUP_LUA`,
    `ENABLE_HOLY_SOIL_MAP_REGION`, `SET_OPEN_STATE_V2` and `BATCH_SET_OPEN_STATE` (as the 11-19
    entry), content `SCENERY_STATE_EQUAL`, and content `PARENT_QUEST_STATE_EQUAL` (22 uses, 17
    `[main, 1]` and 5 `[main, 0]`: state 0 reads as running or as never accepted, and 7710407
    waits on its own parent 77104). Left as earlier entries record: `LEAVE_SCENE_RANGE_AND_ROOM`
    and the part 1 types. The talk execs are 060's.
  - Tests: `unlock_avatar_team_without_a_lock_changes_nothing` in `exec/trial.rs`;
    `optional_revival_team_asks_the_world_to_revive_and_refill_by_type` and
    `optional_revival_team_fails_without_a_revival_type` in `exec/world.rs`. The seam executor is
    wiring over world-combat's `revive`, `set_hp_ratio` and `add_energy`; in-game: 3028's step
    302825 revives a fallen party and fills its HP.
- [11-20-2026] (08:21:11) Slice B part 2 built as designed above; every new test was seen failing
  on a `todo!()` stub first. `UNLOCK_AVATAR_TEAM` and `OPTIONAL_REVIVAL_TEAM` moved from
  `M5_EXECS_WAITING` to `EXECS`; the seam executes `ReviveTeam` in `seam/quest_exec.rs`. With
  060's `TRANS_SCENE_DUMMY_POINT`, `quest-report` on the 7.2 pack: mains blocked by an unsupported
  type 837 -> 796, startable mains 99 -> 102 (2012, 2017 and 2020, each blocked only by
  `UNLOCK_AVATAR_TEAM` before; none of them locks the team).
- [11-20-2026] (08:40:05) Slice B part 2 review fixes: `revive` leaves a pending `ReviveAfterDie`
  alone, as official keeps the flag until the next `procAfterAvatarDie` or logout (a first-round
  change clearing it was reverted as stricter than official). `ReviveTeam` acts on the field
  avatars in whatever world the player is in, as official `foreachMyAvatarInSceneTeam`; only the talk exec's transfer is limited to the own
  world. The 054 intent names this plan listed are replaced by the ones pushed; 032 lists both.
- [11-20-2026] (10:41:16) Post-3.4 types design on `feat/player-quest-post34-types`, each
  `Recovered`:
  - `BATCH_SET_QUEST_VAR` (`exec/quest.rs`): `params[0]` a `,` list of indexes, `params[1]` the
    matching signed values, both read whole first (official `splitToList` without trimming); a
    bad number or uneven lengths fail the exec before any write, as `SET_QUEST_VAR`'s bad param.
    Each pair then runs as `SET_QUEST_VAR` (official `updateQuestVarByServer`) in order, one
    sequence bump and var notify per pair; the first refused write ends the exec, earlier pairs
    kept (agent pick, as two `SET_QUEST_VAR` execs in a row). An index past the parent's quest
    vars is refused like `SET_QUEST_VAR`'s. Settles the open question this entry removes.
  - `ITEM_NUM_EQUAL`, `ITEM_NUM_GREATER`, `ITEM_NUM_LESS` (`content/items.rs`): a state, held
    count of `params[0]` `==`, `>` or `<` `params[1]`, recomputed on start and at login and set to
    0 or 1 on every count change of that item, so it falls back to 0 (official `ITEM_LESS_THAN`
    only ever sets 1 on a change; `GREATER` and `LESS` existing beside `EQUAL` make each strict).
  - `PRESENT_AT_SPECIFIC_SCENE` content stays as built (set on entering `params[0]` or standing
    there on start); agent pick: leaving never resets it, as its sibling `LEAVE_SCENE` never
    does, which keeps every shipped AND list reachable. Its cond twin (132) holds while the
    player's scene is `params[0]`, re-checked on every scene entry (official
    `tryAcceptQuestByCond`); no 7.2 accept uses it, only client-checked talk conds.
  - Tests: per exec and content, the pair notifies, the fall back to 0, the cond and its accept
    on entry. In-game: one shipped step each.
- [11-20-2026] (10:54:53) Post-3.4 types built as designed above; every new test was seen failing
  on a `todo!()` stub first (the `ITEM_NUM_EQUAL` one on its old assertion). `BATCH_SET_QUEST_VAR`
  is in `EXECS`, `ITEM_NUM_GREATER` and `ITEM_NUM_LESS` in `CONTENTS`, the
  `PRESENT_AT_SPECIFIC_SCENE` cond in `CONDS`, all `Recovered`; no seam change was needed, as
  scene entry and every item count change already reach the crate. No shipped list becomes
  impossible under the default combination with the scene content kept set; the lists that read
  as an OR are in Open questions. `quest-report` on the 7.2 pack: mains blocked by an unsupported
  type 796 -> 778 (the 18 now wait only on accept or finish data), startable mains 102 -> 102.
  In-game: `BATCH_SET_QUEST_VAR` on 75024 (7502401, 7502409, then 7502411), `ITEM_NUM_GREATER`
  on 40162 (4016230), the scene content at a step start on 10003 (1000315); `ITEM_NUM_LESS` has
  one use, in test main 800, and the cond no accept, so neither has a check.
- [11-20-2026] (11:20:00) Post-3.4 types review fixes. Evidence (7.2 data):
  - `BATCH_SET_QUEST_VAR`: 155 uses in 51 mains (109 finish, 46 fail exec); 153 single pairs plus
    6004/600409 and 76089/7608901; index and value lists always the same length; 47 pairs are read
    by a quest var cond or content in the same main.
  - `ITEM_NUM_GREATER` content: 6 uses, `[item, n]` with `MaterialExcelConfigData` ids (40162 x3,
    70061 x2, test main 800). `ITEM_NUM_LESS`: 1 use (test main 800).
  - `PRESENT_AT_SPECIFIC_SCENE` cond (132): 2 uses, both talk begin conds.
  - The 75024 in-game check now starts from 7502401, since 7502411 is only accepted after 7502410.
- [11-20-2026] (17:55:00) Design on `feat/player-quest-watcher-tooling`, official 3.4
  `onLuaNotifyQuest` and `checkCond`: `trigger::lua_notify` parses the key as a `u32` (official
  `strToNum`; a key such as `Q1000303` leaves the param 0), holds it on the player as the runtime
  component `cond::LuaNotifyParam` while it pushes the content update and runs the
  `LUA_NOTIFY` accept checks, then drops it (official `setLuaNotifyQuestParam(0)`). The cond
  (`cond.rs`, `Official`) holds when `params[0]` equals the held param, 0 when none is held;
  no params is false. Tests: `cond.rs` `lua_notify_cond_matches_the_raised_key`; `trigger.rs`
  `a_lua_notify_accepts_quests_waiting_on_its_number_only_while_raised`. The catalog counts are
  refreshed by running `quest-report` over the 7.2 pack once the branch builds.
- [11-20-2026] (18:14:00) Built as designed on `feat/player-quest-watcher-tooling`, each test
  seen failing on a `todo!()` stub first: the `LUA_NOTIFY` cond (`Official`, moved from
  `M5_CONDS_WAITING` to `M5_CONDS`), `cond::LuaNotifyParam`, and `trigger::lua_notify` holding the
  key as a number around the `LUA_NOTIFY` accept checks; the test pack gains main 920, accepted
  by key `42`. No in-game check: no 7.2 accept uses the cond and its 3 talk uses are checked by
  the client. `quest-report` over the 7.2 pack is unchanged by the cond (102 startable, 778
  blocked by an unsupported type); the catalog records the full counts.
- [11-20-2026] (19:19:46) Review fixes on `feat/player-quest-watcher-tooling`: the `LUA_NOTIFY`
  cond row reads the numeric `param[0]`, and the selection rule points to the measured blocking
  order instead of the research counts.
- [11-20-2026] (17:30:00) Design on `feat/player-core-team-scene-progress` for the last scene and
  team execs, each official 3.4 `PlayerQuestComp::execAction`, correcting the catalog rows:
  - `LOCK_FORCE`, `UNLOCK_FORCE` (`exec/player.rs`): `params[0]` the scene, `params[1]` a `,`
    list of forces; player-core's `set_forces`. Never refused past the params.
  - `LOCK_PLAYER_WORLD_SCENE`, `UNLOCK_PLAYER_WORLD_SCENE`: `params[0]` the scene; player-core's
    `lock_scene` or `unlock_scene`, a refusal `FAIL`.
  - `LOCK_AVATAR_TEAM` (`exec/trial.rs`): every param is an avatar id (7.2: `['10000026']`,
    `['0']`), the catalog's "none" is wrong; empty or unreadable params are skipped and repeats
    dropped, as official; player-core's `lock_avatar_ids`. `UNLOCK_AVATAR_TEAM` calls `unlock`.
    Official also flags the parent so cancelling it unlocks (`ParentQuest::setIsLockTeam`, read
    only by `cancel`); that flag lives in the quest state outside this change and is not built.
  - `GRANT_TRIAL_AVATAR_AND_LOCK_TEAM`: as `GRANT_TRIAL_AVATAR`, then the granted avatar (the
    formal one when it outweighs the trial) is the whole lock team.
    `GRANT_TRIAL_AVATAR_BATCH_AND_LOCK_TEAM`: `params[0]` a `,` list of trial ids, `params[1]`
    the optional force flag; every grant must hold, else the ones granted go again and the exec
    fails (official `setUpTrialAvatarVecInTeamAndLockTeam`); then all of them are the lock team.
  - `CHANGE_SKILL_DEPOT` (`exec/player.rs`): `params[0]` is an index into the current avatar's
    `candSkillDepotIds` (7.2: `['3']` in 2001), not an avatar and depot id. The depot at that
    index goes through `check_change_element_to` of its energy element, which picks the same
    depot for the traveler (one depot per element; agent pick, player-core has no depot plan by
    index), and the seam's `ChangeAvatarElement` executor swaps it. A missing row or index past
    the list is `FAIL`.
  - Tests: one per exec against the harness. In-game: the team lock and scene lock execs.
- [11-20-2026] (17:46:02) Built as designed above on `feat/player-core-team-scene-progress`:
  `LOCK_FORCE`, `UNLOCK_FORCE`, `LOCK_PLAYER_WORLD_SCENE`, `UNLOCK_PLAYER_WORLD_SCENE` and
  `CHANGE_SKILL_DEPOT` in `exec/player.rs`; `LOCK_AVATAR_TEAM`, `UNLOCK_AVATAR_TEAM` (now a real
  unlock), `GRANT_TRIAL_AVATAR_AND_LOCK_TEAM` and `GRANT_TRIAL_AVATAR_BATCH_AND_LOCK_TEAM` in
  `exec/trial.rs`; all eight moved from the waiting list to the built M5 list. 7.2 evidence:
  `CHANGE_SKILL_DEPOT` `['3']` in 2001 names the traveler's fourth candidate, depot 504 (Anemo),
  so the index counts from 0. A grant that keeps the formal avatar locks the formal one. Catalog
  rows corrected above. The parent cancel unlock is still not built.
- [11-20-2026] (21:50:02) From 046 on `feat/world-group-followups`: `CreatePatternGroup` names a pattern id, not
  a template group (official `SceneBlockGroupComp::createPatternGroup(pattern_id, ..)` looks the
  script up with `LuaConfigMgr::findPatternGroupInfoConfig(pattern_id)`); world-group's
  `create_pattern_group` and `remove_pattern_group` are built, scripts from fixtures only (079).
- [11-21-2026] (12:30:00) Design for 069's leaf rows (feature-exploration), each official 3.4.
  `WorldReads` gains `city_level` (city id to level, `None` with no record), `reputation_request`
  (the quest is on an accepted city request) and `aranara_state` (`None` for an invalid type and
  id), defaulting to unmet; the seam installs them over 069's `city::level`,
  `request::is_accepted_by_request` and `aranara::state`. `CondCx` gains the accepting `quest`.
  Conds, each `Needs::Plugin("feature-exploration")`, from `PlayerQuestComp::checkCond`
  (`player/quest/player_quest_comp.cpp`): `CITY_LEVEL_EQUAL_GREATER` (city, level; a city with no
  record fails), `CITY_REPUTATION_REQUEST` (the accepting quest, params unread),
  `ARANARA_COLLECTION_STATE_EQ` (type, id, state; `getCollectionState` failing on an invalid
  type and id fails it). Content `CITY_LEVEL_UP` (city, level): `Quest::isParamMatch` adds 1 when
  the level went from below the target to at least it, `Quest::refreshProgress` writes 1 once the
  level is reached. Exec `MODIFY_ARANARA_COLLECTION_STATE` (type, id, state; fewer than three
  fails, as `execAction`) pushes `SetAranaraCollection { uid, collection_type, id, state }`.
  `QuestTrigger::CityLevelUp { city_id, last_level, level }` re-checks `CITY_LEVEL_EQUAL_GREATER`
  accepts, then moves the contents (`City::onLevelup`, then `onCityLevelup`);
  `QuestTrigger::AranaraState` only re-checks `ARANARA_COLLECTION_STATE_EQ`
  (`onAranaraCollectionStateChangeEvent`). Tests: each cond, content and exec fn, the table rows
  needing the plugin, and a city level trigger accepting a waiting quest and moving its content;
  the seam's translation and reads are wiring. In-game: 46902 and 80013 finish on the statue
  level; a request quest starts at the board; 73090's Aranara step shows in the catalog.
- [11-21-2026] (12:38:09) Built as designed above on `feat/player-quest-watcher-exploration`,
  each test seen failing on a `todo!()` stub first: `cond/exploration.rs`, `CITY_LEVEL_UP` in
  `content/player.rs`, `MODIFY_ARANARA_COLLECTION_STATE` in `exec/player.rs`, the two triggers
  and the `WorldReads` entries; the test harness registers a stand-in `feature-exploration`
  plugin so the gate passes their quests. Catalog rows above updated. 7.2 data: no accept cond
  uses the three conds (the request quests have no accept rows), `CITY_LEVEL_EQUAL_GREATER`
  appears once in a talk begin cond of 800, `CITY_LEVEL_UP` finishes 46902 and 80013, and the 31
  Aranara execs sit in 73090 to 73099, 73234, 73269, 73283, 73284, 73288, 73324 and 73325;
  `quest-report` still blocks 469, 800 and 73090 on other sub quests' missing accept rows.
- [11-21-2026] (19:35:42) Design for `QuestTransmitReq` (7.2 cmd 8227), official 3.4
  `onQuestTransmitReq`, in a new seam file `seam/quest_transmit.rs`. The response echoes
  `quest_id` and `point_id`; every refusal is `FAIL`. The parent is the quest row's main (no row
  answers `FAIL`), and it must be running (`parent_state` is `None`); the quest's own state is not
  checked. The point is `quest_data[quest].transmit_points` of `Q<main>ShareConfig.lua`, keyed by
  `point_id` (official `findTransmitPointConfig` reads only `quest_data`, not `rewind_data`); its
  `pos` names a dummy point of its `scene_id`, which official resolves at load
  (`rewriteQuestScriptData`) and world-scene's `TransferDest::DummyPoint` resolves here. The move
  is `begin_transfer` with `TransferReason::ClientTransmit` (official `jumpToScene` with
  `ENTER_REASON_CLIENT_TRANSMIT`), its retcode passed through; a destination in the other world
  kind answers `FAIL`, as official only reaches scenes of the current world. Leaving a dungeon
  needs nothing extra: world-dungeon drops the player on `LeftScene` and cancels the run when the
  scene empties (official only sets the log quit reason). The 7.2 pack keeps the points in the
  share configs (`Q357ShareConfig.lua` lists 35722 point 1 at scene 3 `Q35707Player`); the empty
  obfuscated string keys of `BinOutput/Quest/357.json` hold nothing. `QuestTransmitRsp` is already
  mapped (3380: `quest_id` 4, `retcode` 3, `point_id` 12) as AstaPS has it; the client's getter
  returning 3380 is unique and its reader reads tag 3 as int32 and tags 4 and 12 as uint32.
  Tests: the `transmit_points` reader on a fixture (point by id, `rewind_data` ignored), the parent
  check (no row, parent not running), and a real-pack test: 35722 point 1 starts a transfer to
  scene 3 at `Q35707Player`. The transfer itself is an in-game check.
- [11-21-2026] (19:58:54) Built `seam/quest_transmit.rs` as designed above, each test seen
  failing on a `todo!()` stub first; the quest entity reader now shares `share_config` with it.
  Unit tests pin the `transmit_points` reader (by id, `quest_data` only, a missing config an
  error) and the running parent check; `tests/pack.rs` pins 35722 point 1 starting a
  `ClientTransmit` transfer to scene 3 at `Q35707Player` (2308.049, 249.981, -764.204, rot y
  251.073), and an unlisted point and a quest with no row answering `FAIL` with no transfer. The
  client sends the request after the Stormterror win; that is an unticked in-game check on the
  seam index.
- [11-21-2026] (20:10:52) Review fixes. `tests/pack.rs` now pins the running parent check on a
  listed point: 35722 point 1 answers `FAIL` with no transfer before 357 is accepted and starts
  the transfer after. A point in a dungeon scene the player is not in answers `FAIL` (official
  reuses the current scene only by id, and `createPersonalScene` refuses a non-player scene),
  unit tested on `entered_scene`. The quest log teleport check is dropped: 1001 is
  `QUEST_HIDDEN`, and no client action besides the Stormterror win is known to send
  `QuestTransmitReq`.
- [11-22-2026] (11:57:52) Mirror team execs design on `feat/player-quest-mirror-avatar-team`.
  None of the four is in the 3.4 code; the 7.2 data (`BinOutput/Quest`, the accept overlay) is
  the only evidence, and it does not say how a mirror team is lent:
  - `LOCK_MIRROR_AVATAR_TEAM` (14 uses, all finish execs, 12 mains): `params[0]` is `0` (5
    uses), one `,` list of `TrialAvatarExcelConfigData` ids (5), or two `;`-split lists (4) that
    differ only in the traveler's trial id (10031, 10527 or 10060 in the first, avatar 10000005;
    10032, 10528 or 10061 in the second, avatar 10000007). Then numbers whose roles no data fixes:
    `1,3` (3 uses), `0,1,1` (3), `0,1,3` (2), `0,0,3` (2), `1,1,3`, `0,0,1` and `2,3` (1 each),
    and one use (7602807) with only `['0']`. Whether it lends trial avatars, snapshots of the
    player's own formal avatars (7.2 `MirrorAvatarInfo.copy_from_avatar_type`), or lets the
    player pick, and which `SnapshotKind` a quest mirror carries, are server behaviour. Not
    recovered: no entry, its mains stay blocked;
    `079#post-34-quest-talk-and-watcher-server-types` names the server-only data that would settle
    it.
  - `LOCK_DUNGEON_MIRROR_AVATAR_TEAM`: no use in the 7.2 data. Not built.
  - `UNLOCK_MIRROR_AVATAR_TEAM` (1,106 uses in 183 mains: 833 fail execs, 773 of them in a
    fail list that also holds `ROLLBACK_QUEST`, and 273 finish execs; never a param): only 12 of
    its mains hold a `LOCK_MIRROR_AVATAR_TEAM`, no accept row's begin exec locks one, and no main
    uses it beside `LOCK_AVATAR_TEAM`, `UNLOCK_AVATAR_TEAM` or a `_AND_LOCK_TEAM` grant. Read
    then as releasing the mirror team its own lock lent (3.4 sibling `UNLOCK_AVATAR_TEAM`); the
    review at 18:19:34 found the data against that.
  - `UNLOCK_DUNGEON_MIRROR_AVATAR_TEAM` (27 uses in 14 mains, 15 finish and 12 fail execs):
    `params[0]` a `DungeonExcelConfigData` id, releasing that dungeon's mirror team: 1345 (8
    uses), 1322, 1347 and 1349 are `DUNGEON_BIGWORLD_MIRROR`, 1321, 1333 to 1335 and 2222
    `DUNGEON_PLOT`, 1338 `DUNGEON_SUMMON_BATTLE_QUEST`, and one use names boss dungeon 133.
  - Agent pick, reversed at review (18:19:34), as `UNLOCK_AVATAR_TEAM` before the team lock
    existed (11-20 08:15:12): both unlocks get a `Recovered` entry in `exec/trial.rs` that
    releases nothing, because nothing on this server lends a mirror team while both locks are
    unrecovered; the dungeon one still reads `params[0]`, a missing or non-numeric one failing
    the exec, the id unchecked against `DungeonExcelConfigData`. The ordinary quest team lock is
    left alone. Whoever recovers a lock extends its unlock over 056's `mirror::remove_kind`.
  - Tests (`exec/trial.rs`): `unlock_mirror_avatar_team_leaves_the_quest_team_lock_alone` and
    `unlock_dungeon_mirror_avatar_team_reads_the_dungeon_and_changes_nothing`; `cond.rs`'s
    `RECOVERED_EXECS` gains both. In-game: a step whose fail or finish exec runs the unlock,
    picked from `quest-report` once built.
- [11-22-2026] (12:43:00) Design for the quest group execs loading a missing group (35404 of
  main 354 never spawned its target; 36001's `REFRESH_GROUP_SUITE` was dropped for a group out of
  range). Official `execNotifyGroupLua`, `execRefreshGroupSuite`, `execRefreshGroupSuiteRandom` and
  the talk `NOTIFY_GROUP_LUA` keep the scene check (the current dungeon, else the personal scene)
  and then call `Scene::findGroup`, which loads a missing non-dynamic group. The seam's shared
  `group_of` keeps its scene check and calls world-group's `find_or_load_group` instead of
  `find_active_group`, which covers `refresh_group_suite`, `notify_group_lua` and the talk's
  `reaches_group`; `WorldReads::reaches_group` takes `&mut World` for it. Tests in
  `src/open-shen-game/tests/pack.rs` on the 7.2 pack: `EVENT_QUEST_START` for 35404 on the loaded
  group 133003439 creates gadget 3834 once the `born` timer fires; the `NotifyGroupLua` intent
  loads the unloaded group and does the same; `RefreshGroupSuite` loads the unloaded 133003435 at
  suite 1 with hilichurl 1442; and refreshes the loaded 133003136 from init suite 2 to suite 1
  with hilichurls 623, 1443 and 1444. Spawns reaching the client are in-game checks.
- [11-22-2026] (12:50:39) Same change for `execRefreshWorldQuestFlowGroupSuite` and
  `execRefreshDynamicGroupsAndSetInitSuite`, which also find through the block group comp's
  loading `findGroup`: `refresh_world_quest_flow` and `register_dynamic` call
  `find_or_load_group`. A copy still unloading is finished and loaded afresh (046). Test: a
  `RegisterDynamicGroup` with `InitSuite::Refresh` for the unloaded dynamic group 133003007 loads
  it; the flow path has no test (no cheap flow group fixture).
- [11-22-2026] (16:12:57) The quest group execs that load a missing group now see its
  `GROUP_LOAD` run first: world-group's `find_or_load_group` runs it before returning (046), so
  `refresh_group_suite`, `register_dynamic` and `refresh_world_quest_flow` refresh after a
  `GROUP_LOAD` trigger that sets its own suite, as official `Group::enterScene` handles the event
  inside `Scene::findGroup`. A group a dynamic registration reloads itself still queues it.
- [11-22-2026] (16:40:00) Design for 062's leaf rows on `feat/player-quest-activity-conds`, each
  official 3.4 `PlayerQuestComp::checkCond` and `execAction`, correcting the catalog rows:
  - `WorldReads` gains `activity_cond_met` and `activity_cond_expired` (a cond id; an opening
    record of the player holds it in that state, official `isActivityCondMeet` and
    `isActivityCondExpired` over `getActivitySetByCondId`), `activity_schedule_cond_met` (a
    schedule and a cond: the record of the schedule's activity is opening, on that schedule, with
    the cond met, official `findBaseActivity`, `isOpening`, `getScheduleId` and `isMeetCond`) and
    `activity_schedule_ended` (the schedule's calendar entry has passed its end), all false until
    the seam installs them over 062's records and calendar. A schedule the calendar lacks reads
    not ended, as official reads a schedule with no row (agent pick for schedules nobody entered,
    `079#activity-schedules-and-conditions`).
  - Conds in `cond/activity.rs`, each `Needs::Plugin("feature-activity")`: `ACTIVITY_COND`
    (`params[0]` the cond, `params[1]` 1 for met or 2 for expired, any other mode false),
    `ACTIVITY_END` (`params[0]` a schedule id, not an activity id: the 7.2 accepts pass 2013001,
    2005001 and 2003001) and `ACTIVITY_SCHEDULE_OPEN_AND_COND` (schedule, cond). Too few params
    is false, as official.
  - Execs `ACTIVE_ACTIVITY_COND_STATE` and `INACTIVE_ACTIVITY_COND_STATE` (`exec/player.rs`):
    `params[0]` the activity and `params[1]` the cond (7.2: `['2005', '2005005']`), both or the
    exec fails, as official; they push `SetActivityCondState { uid, activity_id, cond_id, state:
    CondActive }`, official `ChangeCondStateEvent`. The seam runs it only for an opening record
    of that activity when the activity lists the cond (official `onQuestChangeCondState` and
    `setCondDefaultState`), through 062's `set_cond_state`.
  - `QuestTrigger::ActivityEnded`, from the seam on 062's `ActivitySettled`, only re-checks the
    `ACTIVITY_END` accepts (official `refreshActivity` after a settle). Official quests hear no
    cond change, so `ActivityCondChanged` and `ActivityStarted` get no route.
  - Not built: contents `ACTIVITY_TRIGGER_UPDATE` (activity id and key, plus 1 on official
    `BaseActivity::updateQuestContent`, refreshed from the record's `quest_content_map`) and
    `ACTIVITY_TRIGGER_FAILED` (activity id, set to 1 by `DeliveryActivity`'s failed watcher).
    Their driver is a per-record quest content map in 062 and the fungus fighter, vintage, gacha,
    gear and delivery calls into it, none built; a handler now would let the 88 7.2 steps that
    use them start and never move.
  - 7.2 data: `condGroupId` names cond groups (`201301` for 2013's conds 2013001 to 2013016), not
    conds, in 243 of its 247 entries, and the group table is server-side (079), so 062's index
    lists few conds and the cond reads and the exec reach few activities until it is recovered.
  - Tests: each cond fn on stand-in reads, the exec params and intent, the table rows needing the
    plugin, and a settle trigger accepting a quest waiting on its schedule's end; the seam's
    record checks as plain functions. In-game: the settle accept; the cond and exec checks wait on
    the cond groups.
- [11-22-2026] (17:02:37) Design for the 068 recipe contents on
  `feat/feature-craft-watcher-reports`, official 3.4 (`player/quest/quest.cpp`):
  `content/craft.rs`, both entries `Needs::Plugin(CRAFT)` (`"feature-craft"`). The recipes are
  `param_str` split on `,` (official `rewriteQuestContent`, types 138 and 139; the 7.2 rows carry
  `"3107,2105,2102"`, `"2703,1701"`, `"3701"`), a bad or empty list moving nothing (official
  refuses to load it). `UNLOCKED_RECIPE`: `QuestTrigger::RecipeUnlocked { recipe_id }` sets 1
  when the recipe is listed and every listed one is learned (`isParamMatch`, `UPDATE_SET` 1 in
  `onUnlockRecipeEvent`); the refresh writes 1 once every listed one is learned.
  `NOT_UNLOCKED_RECIPE`: no event matches it; the refresh writes 1 while none of them is learned.
  Both read the new `WorldReads::recipe_unlocked` (`None` until the seam installs feature-craft's
  `cook::is_recipe_unlocked`, so nothing moves), and the seam's `seam/craft.rs` routes craft's
  `RecipeUnlocked` event into `trigger`. Tests: `unlocked_recipe_steps_once_every_listed_recipe_is_learned`,
  `unlocked_recipe_waits_for_the_rest_of_its_list`, `unlocked_recipe_ignores_a_recipe_off_its_list`,
  `unlocked_recipe_refreshes_to_1_only_with_every_listed_recipe_learned`,
  `not_unlocked_recipe_refreshes_to_1_only_while_none_is_learned`,
  `recipe_contents_stay_put_until_the_read_is_installed`, `a_malformed_recipe_list_moves_nothing`,
  `craft_entries_are_official_and_need_its_plugin`. In-game: 77681's step 7768110 and 40015's
  step 4001503, on the `content/craft.rs` entry, unticked.
- [11-22-2026] (17:22:21) Mirror team unlocks built as designed (11:57:52), both tests seen
  failing on a `todo!()` stub first. `quest-report` on the 7.2 pack (main at bd8ed0d9, then this
  branch): mains blocked by an unsupported type 754 -> 650, startable mains 104 -> 104, since
  every main they unblock still lacks accept data. In-game: 10011's step 1001115, accepted past
  the gate, whose only finish exec is the unlock.
- [11-22-2026] (17:24:26) Design on `feat/player-quest-leaf-contents` for three leaf contents with
  a driver on main, each official 3.4 `Quest::isParamMatch` and the `PlayerQuestComp` handler
  named, `Official`, `Needs::Core` (agent pick: they only listen, and the seam raises nothing
  without the plugin, as for every world event; a plugin need would block the 1908x mains, which
  use the home content only as a fail cond):
  - `SEAL_BATTLE_RESULT` (`content/group.rs`): `onSealBattleEnd` passes the win as `param1` and
    `"scene,group,config"` as `param_str`; it matches when `params[0]` is the win (1 or 0) and
    `param_str` is that string, as `WORKTOP_SELECT`. `QuestTrigger::SealBattle { scene_id,
    group_id, config_id, win }`, routed by the seam from world-play's `SealBattleEnded` to its
    `uid` (official `SealBattleBase::getPlayerPtr`, the battle's starter). No accept check.
  - `ENTER_MY_HOME_WORLD` (`content/scene.rs`): official `triggerEnterSceneEvent` raises
    `EnterMyHomeWorldEvent` when the scene is a home world scene of the player's own home; the
    seam's `enter_trigger` gives `SceneKind::HomeWorld` with the owner entering
    `Entered::MyHomeWorld`. `rewriteQuestContent` swaps `param` for the `param_str` list (7.2:
    `"2001,2002,2003"`, `param` `[0, 0]`), and `isParamInContentParamVec` matches any listed
    scene. One added per entry.
  - `USE_WIDGET` (`content/items.rs`): `onUseWidgetEvent` adds 1 when `params[0]` is the widget's
    material (7.2: `[220009, 0]` in test main 998). Official raises `UseWidgetEvent` at the end of
    a `doBag` or `quickUseWidgetNew` that went through; the seam raises `QuestTrigger::UseWidget
    { material_id }` after its `do_bag` and `quick_use` return `Ok`, so a `UseWidgetCreateGadgetReq`
    (taken as a bag use) raises it too.
  - Tests: each content fn (the win and the key both needed; any listed home scene, only in the
    own home world; the material); the seam's `enter_trigger` on a home world scene. The two seam
    routes are wiring. In-game: 7165401 finishes on entering the Serenitea Pot realm. No shipped
    quest uses `SEAL_BATTLE_RESULT`; `USE_WIDGET` sits only in test main 998 beside a plot content.
- [11-22-2026] (18:19:34) Mirror team review fixes on `fix/player-quest-mirror-team-review`, by
  the rule above (two readings fit, so not recovered) and the `UNLOCK_AVATAR_TEAM_V2` precedent
  (11-20 08:15:12):
  - Not recovered, each with two readings left: `UNLOCK_MIRROR_AVATAR_TEAM` (releases the team
    its own main lent, or any the player still holds, whoever lent it: 171 of its 183 mains hold
    no `LOCK_MIRROR_AVATAR_TEAM`, 6017 and 15037 among them, which finish with an unlock at
    601709 and 1503716 after 6016 and 15036 lent one, though both also unlock their own at
    601615 and 1503604; 6016 unlocks in fail execs from 601607 on, before its first lock at
    601623), `UNLOCK_DUNGEON_MIRROR_AVATAR_TEAM` (its lock, `LOCK_DUNGEON_MIRROR_AVATAR_TEAM`, has
    no 7.2 use, so what it holds and for how long is unread). Their `Recovered` entries,
    functions and tests in `exec/trial.rs`, their `RECOVERED_EXECS` rows in `cond.rs` and the
    10011 in-game item are removed; their mains are blocked again.
  - Client evidence cannot settle them: an exec runs only on the server (official
    `Quest::execAction`), so the 7.2 client holds the type names and its handling of the
    resulting notifies, not the effect. Its code was not examined on either branch; the 079
    server-only data settles all three.
  - 058's "Lent avatars" now notes the cross-main release against its pop at parent end.
- [11-22-2026] (20:25:09) Quest chests, designed then built on `fix/world-scene-quest-entity-miss`
  (the human's live finding: 38003 asked for chest 70211021 with `chest_drop_id` 1010500 by the
  statue and got `FAIL`, so Dvalin's tear 100158 could never be obtained). After official 3.4
  `createEntityFromClient` and `ChestComp`: a share-listed chest gadget spawns as any quest
  gadget, then world-gadget's `set_chest_drop` gives its `Chest` the request's `chest_drop_id`
  (a gadget that is no chest ignores it, as official adds `ChestComp` only to a chest). Opening
  goes through the existing `GadgetInteractReq` chest path: the drop rolled once, `ChestOpened`
  with group and config 0, then the chest dies. Not built: `is_show_cutscene` (official
  `ChestComp::toClient` sets it for a group-less chest while the scene owner is not in
  multiplayer; the flag needs the owner's multiplayer state, which world-gadget cannot read).
  Tests: a group-less chest given a drop plans it and opens (world-gadget), and a real-pack test
  where 38003's request spawns the chest and opening it puts the tear straight in the bag (the
  existing drop path; its other two items land as trifles), finishing 38003 at player level 10.
  The room scene `MISS` of quest gadgets (379's lyre) is fixed in 040's room sight, same branch.
- [11-22-2026] (21:30:20) `ADD_QUEST_PROGRESS` reaches only quests live when its update runs, as
  official 3.4 (no progress store; evidence in 058's Progress of the same time). Quest 398's
  counters 39805 and 39806 were accepted after their increments by the fan seed's chain, so they
  never finished; 058's 21:52:40 agent pick gives them `Curated` rows. Two regression tests in
  `exec/quest.rs` and an unticked in-game check on its index entry
  (`fix/player-quest-add-progress-before-accept`).
- [11-22-2026] (21:43:22) Mirror team execs, client pass on
  `feat/player-quest-mirror-avatar-team-execs` (human: "Recover from client now"), by static
  analysis of the 7.2 client binary and its metadata dump:
  - The client names all four in `QuestExecType`: 92 `LOCK_MIRROR_AVATAR_TEAM`, 93
    `UNLOCK_MIRROR_AVATAR_TEAM`, 136 and 137 the `_DUNGEON_` pair. The names are used only by the
    string to enum parser and the Lua enum export.
  - The client's subquest config keeps the finish and fail exec lists. Its compiled code reads an
    exec's type through one accessor (RVA `0x87CC690`) and a param through another
    (`0x87CC8C0`); each has a single caller (`0xD38F1F0`), which acts only when the step's first
    finish cond is type 4 and its first finish exec is `DEL_PACK_ITEM` (1), and then picks an
    item hand-over entry by that exec's first param. No compiled code compares an exec type with
    92, 93, 136 or 137. Lua could still read the type through the export; the client's Lua is
    not on disk and was not examined.
  - So the 7.2 client does not run, predict or show these execs. What they lend and release is
    server behaviour, as the 18:19:34 review said, and the client cannot settle either reading.
    The protocol carries the result as `AvatarInfo.avatar_type` 3 (`Mirror`),
    `AvatarInfo.mirror_avatar_info` (`copy_from_avatar_type` and a u64) and
    `MirrorAvatarDataUpdateNotify`, command 922 in `v72`.
  - 3.4 sibling: official `UNLOCK_AVATAR_TEAM` calls `unlockTeamAvatarByQuest` whichever main
    locked, then clears its own parent's lock flag. That matches the "any team the player still
    holds" reading of `UNLOCK_MIRROR_AVATAR_TEAM` and the data does not contradict it, but
    `MIRROR` is not a suffix or prefix the sibling rule above extends, so it stays a reading.
  - Dungeon side: `LOCK_DUNGEON_MIRROR_AVATAR_TEAM` has no 7.2 use. 7.2 `DungeonExcelConfigData`
    carries an unnamed column, `MIIDLGLEBDP` (client enum `FORBID` 0, `ALLOW` 1, `SYNC` 2): `SYNC`
    on the `DUNGEON_BIGWORLD_MIRROR` dungeons 1222, 1314, 1344, 1345 and 1349, `ALLOW` on 1246,
    1322 and some plot and challenge dungeons. What it controls is unread; it is the likeliest
    place a dungeon lends its mirror team, since no exec does.
  - Result: none of the three recovered, no code changed, their mains stay blocked. The server-only
    data that decides them is the 21:43:22 line of
    `079#post-34-quest-talk-and-watcher-server-types`.
- [11-22-2026] (21:43:58) Human answer for `ACTIVITY_END`: a schedule missing from the operator
  calendar counts as ended (not official; official's excel never lacked a row). It overrides the
  agent pick on `feat/player-quest-activity-conds` that read a missing schedule as not ended, so the
  7.2 accepts 101907, 102901 and 103001 (2013001), 200001 (2005001) and 800001 (2003001) need no
  operator entry. The read is 062's `ActivityCalendar::schedule_ended`, written test-first and not
  yet compiled; that branch's cond and its seam's `WorldReads::activity_schedule_ended` call it.
- [11-22-2026] (21:55:00) The Holy Lyre repair page (`RepairSkyHarpPage`, steps 37903 and 38303)
  freezing after the first click, investigated on `fix/player-quest-lyre-repair-page`. Blocked on
  a runtime check; no code changed. Static reading of the 7.2 client's page context (virtual
  addresses at image base 0x140000000), checked against the same class in the 7.0 build:
  - A dialog interaction opens the page with a numeric string parameter, the step's quest id
    (constructor 0x14D38EC30, called only from the interaction handler). The page registers one
    packet, `QuestListUpdateNotify` (24303), and reads no response, item, gadget or var notify.
  - The repair button (0x14D38ECA0, also the gamepad confirm in 0x14D38F5B0) sends
    `AddQuestContentProgressReq` with `FINISH_PLOT` and the step's own finish cond param: 37903,
    and 0 for 38303, whose 7.2 cond param is 0. It sends again on every click until the page
    closes.
  - The quest list handler (0x14D38E960) calls the finish handler (0x14D38EA60) when an entry has
    `quest_id` equal to the page's id (context +0x234) and `state` 3. The finish handler sets the
    result text and fires the animator's `REPAIR_1` or `REPAIR_2` by harp level (+0x230, the index
    of the cond param in a client config list, 0 when absent), which brings up the complete
    button; escape closes the page only while that button shows.
  - The server's packets meet that: at 00:51:13 UTC (37903) and 01:32:38 UTC (38303) it sent
    `QuestListUpdateNotify` with the step at state 3, one quest per notify, then
    `AddQuestContentProgressRsp`, as official 3.4 `Quest::notifyQuest` and
    `QuestHandler::onAddQuestContentProgressReq` do. The repeated requests show the button stayed
    live, so the finish handler never ran or its trigger did nothing.
  - The room `MISS` of 37902's lyre gadget is not the cause: the page reads no entity, the build
    behind both gate traces predates 040's lobby room fix, and 38303 runs in scene 3, which has no
    rooms, and stuck the same way. The earlier check that the page getters saw no calls proves
    nothing, since the handlers read the page's fields directly.
  - Runtime check needed, on the 7.2 client at the 37903 or 38303 page before the first click:
    trace 0x14D38F070 (the page's packet entry), 0x14D38E960 and 0x14D38EA60; read the context's
    uint at +0x234 and +0x230; read the client hotfix redirect bytes 0x1457E554C, 0x1457E554D,
    0x1457E5550 and 0x1457E5553 (non-zero means a patch replaced that method). Then click once.
    No hit on 0x14D38F070: the notify never reaches the page, so check that its handled packet
    set holds 24303 and that it is the active context. A hit on 0x14D38E960 with no finish:
    compare +0x234 with the notify's quest id. A hit on 0x14D38EA60: the stall is in the page's
    animator, on the client side.
- [11-23-2026] (03:58:08) Content `ENTER_VEHICLE` built on `feat/world-gadget-vehicle-feeds`, test-first
  (seen failing against `todo!()`), as official 3.4: `isParamMatch` takes `params[0]` 0 or the
  boarded vehicle's gadget id and adds 1 (an empty list never matches); `refreshProgress` sets 1
  while the player rides a matching vehicle (`WorldReads::cur_vehicle`, official `getCurVehicle`)
  and writes nothing otherwise. 032 routes 048's `VehicleEntered` to the rider as
  `QuestTrigger::EnterVehicle`. Exec `ENTER_VEHICLE` is not built: 3.4 has no such exec, and two
  readings of its 7.2 params fit. It names a vehicle gadget, a scene and either a bracketed pose
  (`[3_352000004:734.661,268.536,13724.780,0.000,10.000,0.000]`, whose id after the scene is not
  pinned to a table) or a bare name (`Q7508301`), and nothing says whether it creates the vehicle
  or seats the player in one the quest made. Recovery needs the 7.2 client's handler or 079's
  server-only data of a quest that runs it (75083, 40206).
- [11-23-2026] (04:56:02) From 072's `feat/feature-widget-rest`:
  `QuestTrigger::CaptureSucc { monster_id, material_id }` (official `CaptureSuccEvent`) moves
  `CAPTURE_SUCC`, `CAPTURE_USE_MATERIAL_LIST` and `CAPTURE_USE_CAPTURETAG_LIST` (official
  `Quest::checkAndUpdateState`: any listed param matches, an empty list matches anything; the tag
  list against the widget's tags the monster also has), raised by the seam's capture.
- [11-23-2026] (05:00:48) `GetParentQuestVideoKeyReq` built test-first on
  `feat/player-quest-video-keys` (task above), with base command 1776 for the request. Tests seen
  failing on `todo!()` stubs, then passing. Gate: fmt and workspace clippy pass; `cargo test`
  passes on resources, player-quest, feature-exploration, proto, proto-base, transport and game.
  In-game check recorded on `handlers.rs`, unticked, blocked on the 7.2 cmd id.
- [11-23-2026] (06:10:36) M8 plan tick sweep against main: removed the second, stale
  `ENTER_MY_HOME_WORLD` content row (the built row above it stays). Added subtasks under the M8+
  entries for the content and cond rows still unbuilt on main: `GCG_LEVEL_WIN` and
  `GCG_EXP_OVERFLOW`, the two activity trigger contents and `AVATAR_RENAME_COMPLETE`, and
  `FISHING_SUCC` with the `IRODORI_*` contents. The activity conds and execs, the capture and
  `USE_WIDGET` contents and `ENTER_VEHICLE` are built. Nothing else to tick: the other open
  boxes are the pre-M8 umbrella tasks.
- [11-23-2026] (05:29:34) `feat/feature-gcg-watcher-quest-reports`: cond `GCG_EXP_OVERFLOW` and
  content `GCG_LEVEL_WIN` built in `cond/gcg.rs` and `content/gcg.rs`, needing feature-gcg, as
  official 3.4: the cond asks `GCGBasic::isExpOverflow` of its `params[0]` level and is accepted
  on `QuestTrigger::GcgExpOverflow`; the content takes exactly two params, the level id and 1 for
  a win or 2 for a loss, and moves on every `GcgLevelSettle`. The catalog rows are updated; the
  cond's 7.2 accept rows are missing (`079#quest-accept-data`).
- [11-23-2026] (05:42:07) M8 sweep batch 15 on `feat/player-quest-m8-leaf-rows`: contents
  `ACTIVITY_TRIGGER_UPDATE`, `ACTIVITY_TRIGGER_FAILED` and `AVATAR_RENAME_COMPLETE` and
  `QuestRenameAvatarReq` written, tests first, as designed under "Quest avatar rename". Tests and
  implementation are not compiled yet (no compile slot), so the red run is not seen. Not built:
  the remote word filter (132), the rename audit, `ItemRenameAvatarReq` (056), and any
  `ACTIVITY_TRIGGER_FAILED` producer (062's delivery kind). In-game checks recorded, not run.
- [11-23-2026] (06:03:22) Batch 15 compiled after merging `main`. Red run: with the new functions
  stubbed to `todo!()`, every new rename and activity content test failed. Gate: `cargo fmt --all
  --check` and workspace clippy with `-D warnings` pass; tests of resources (with the 7.2 pack),
  player-core, player-quest, feature-activity and game with all features pass, the save schema lock
  tests among them. In-game checks recorded, not run.
- [11-23-2026] (06:26:14) Dropped the stale `ACTIVITY_TRIGGER_FAILED` content row (activity
  trigger id, 062 calls `trigger`); the row kept names the activity id, as the progress notes
  on `DeliveryActivity`'s failed watcher do.
- [11-23-2026] (06:27:23) Client recovery batch 2 on `fix/proto-v72-client-recovered-ids-2`, static analysis of the 7.2
  client, report only. 7.2 sends the video key as text: `GetParentQuestVideoKeyRsp`'s string 4
  (`ParentQuest`'s 395) is the key as a decimal unsigned 64-bit number, string 3 (`ParentQuest`'s
  773) a second string. The 9768 handler shows a nonzero retcode as an error; otherwise it stores
  the pair under the parent quest id written as decimal text, each non-empty string replacing the
  stored one, and the `ParentQuest` copy fills the same store. A cutscene whose config carries no
  key of its own looks its key text up there, parses string 4 into its key with the unsigned
  decimal parse and, for videos of type 1 only, also takes string 3. Not mapped: base's
  `video_key` is a uint64, so carrying the key to 7.2 needs a base string field at 4 (395 in
  `ParentQuest`), a follow-up for this plan. What string 3 holds was not recovered.
- [11-23-2026] (06:59:56) The video key goes to 7.2 as text, test-first on
  `feat/feature-craft-escoffier-and-video-key-text` (task above): the 7.2 client reads
  `GetParentQuestVideoKeyRsp` string 4 and `ParentQuest` string 395 as the u64 key in decimal, so
  base gains `video_key_text` on both (orchestrator decision, banked for the human), mapped in v72
  (009). The 7.2 cmd ids of the request (2974) and reply (9768) were mapped before, so the earlier
  "cannot reach the handler yet" note no longer holds; the `handlers.rs` in-game check is unblocked
  and one for the login copy is added on `notify.rs`, both unticked. Server data:
  `079#parent-quest-video-keys`. Tests seen failing on a `todo!()` stub, then passing; fmt,
  workspace clippy and the tests of the proto crates, player-quest, resources and the game pass.
- [11-23-2026] (07:40:11) Client recovery batch 3 on `fix/proto-v72-client-recovered-ids-3`, report only.
  `GetParentQuestVideoKeyRsp`'s string 3 (`ParentQuest`'s 773) is the AES video key, as text, of
  cutscenes whose encryption type is 1; string 4 (395), the decimal key, is then their audio key,
  and for every other type it is the video key and string 3 is unused. The 7.1 client's matching
  code logs "V_AES_A_HCA: Invalid audio key!" when string 4 fails to parse for type 1 and
  "V_CRISOFDEC_A_HCA: Invalid video key!" otherwise. Base has no field for the AES key; the
  value is official server data (`079#parent-quest-video-keys`).
- [11-23-2026] (07:45:48) Integration L review fix on `fix/game-integration-l-review`: a quest
  rename moves `AVATAR_RENAME_COMPLETE` before `AvatarRenameInfoNotify`, as official
  `setAvatarRenameByQuest`. The refresh's one-param check stays unbuilt: the 7.2 export pads every
  content to two params. Tests seen failing on `todo!()` stubs first; fmt, workspace clippy and the
  resources, feature-shop, player-core, player-quest, feature-activity and game (all features) tests
  pass.
- [11-23-2026] (11:24:23) On `feat/feature-exploration-fishing`: `FISHING_SUCC` designed with
  `furniture` on its trigger (official `isFurnitureFish` against param 0); 069's seam raises it.
- [11-23-2026] (12:19:52) On `feat/feature-exploration-fishing`: `FISHING_SUCC` built (`content/items.rs`, raised by 069's seam), its test seen
  failing on a `todo!()` stub first; in-game check on world quest 70661, unticked. Gate: fmt, workspace clippy with `-D warnings` and workspace tests pass.
- [11-24-2026] (05:45:01) On `feat/m8-small-leftovers-2`: `CUR_CLIMATE`, as designed under
  "Climate cond": the cond over the climate area props, `QuestTrigger::ClimateArea` and 039's new
  `ClimateAreaChanged`, routed by the seam. Tests seen failing on `todo!()` stubs first. In-game
  check on the seam index, not run.
- [11-24-2026] (20:20:00) R7, the four waiting M5 conds read from official 3.4 `checkCond`:
  - `AVATAR_ELEMENT_EQUAL` and `_NOT_EQUAL`: param 0 against the current avatar's element, a
    virtual call whose result keys an `ElementType` map elsewhere and which `Avatar` overrides with
    `getElemType`, the energy skill's `costElemType` (as `getCurElementType` also reads). No
    params or no current avatar: false for both.
  - `AVATAR_CAN_CHANGE_ELEMENT`: param 0 as a bool against whether the current avatar's
    `AvatarExcelConfigData` row has `candSkillDepotIds`. No params or no avatar: false.
  - `PLAYER_ENTER_REGION`: param 0 the group id, param 1 the region config id; true while the
    current avatar is inside that region of the scene's active group, false with fewer than two
    params. Accept checks run on region enter for a region some quest names
    (`isQuestGroupRegionConfigID`); the element conds run on a current avatar change, the two
    element ones also on `changeElemType`.
  - Not built: no 7.2 row uses any of the four, and no region enter event reaches player-quest.
- [11-25-2026] (14:13:04) On `feat/player-avatar-glider-and-buffs`: `MODIFY_CLIMATE_AREA` is built
  (`modify_climate_area` in `exec/world.rs`, the scene, area and climate type of official's three
  params) and leaves `M5_EXECS_WAITING`; 039's executor runs it. The seam's exactly-one-executor
  check was seen failing first; in-game check on WLD-88, unticked.
- [11-25-2026] (14:20:00) M8 quest leaves on `feat/player-quest-leaf-drivers`, design. Use counts
  over the 7.2 pack's quest binout, quest and talk excels and `Server/` overlays: cond
  `PLAYER_ENTER_REGION` 86 (78 `Server/QuestAccept.json` rows, Sumeru world quests 73000 to 73242
  and 71098), `AVATAR_ELEMENT_NOT_EQUAL` 11, `AVATAR_ELEMENT_EQUAL` 1 and
  `AVATAR_CAN_CHANGE_ELEMENT` 1 (all talk begin conds); content `LEAVE_SCENE_RANGE_AND_ROOM` 8
  (fail lists of 3008 to 3016), `OBTAIN_MATERIAL_WITH_SUBTYPE` 1 (40702); none for contents
  `OPEN_CHEST_WITH_GADGET_ID`, `PATTERN_GROUP_CLEAR_MONSTER`, `UNLOCK_TRANS_POINT_WITH_TYPE` or
  execs `CREATE_PATTERN_GROUP`, `REMOVE_PATTERN_GROUP`, `RELOAD_SCENE_TAG`,
  `REFRESH_WORLD_QUEST_FLOW_GROUP_SUITE_BUILTIN`, `OPEN_BORED`. Each as official 3.4:
  - `PLAYER_ENTER_REGION` (`cond/player.rs`): `params[0]` the group, `params[1]` the region, fewer
    false; holds through `WorldReads::in_group_region`, which the seam answers with world-group's
    `find_active_group` in the player's scene, the region member and its `RegionMembers` holding
    the current avatar (official `getActiveGroup`, `findEntityByConfigId<Region>`,
    `isEntityInRegion`). `QuestTrigger::EnterRegion { group_id, region_config_id }`, from
    world-group's `PlayerEnteredRegion` on an enter (official `onPlayerEnterRegionEvent`), runs
    the cond's accept checks only when some accept cond names that group and region (official
    `isQuestGroupRegionConfigID`, read here from the accept index by group).
  - `LEAVE_SCENE_RANGE_AND_ROOM` (`content/scene.rs`): official `rewriteQuestContent` splits
    `param_str` on `;` into the range's point and a `,` list of room scenes, the 7.2 shape
    `"Q3007CityCenterPos;1072,1073,1074,1075"`; a malformed one never moves. The content sets 1
    on its own `LeaveQuestSceneRange`, and on any scene entry or refresh that finds the player
    outside the range (another scene counts), never while the current scene is a listed room
    (official `isParamMatch` and `refreshProgress`). Its range registers on start like
    `LEAVE_SCENE_RANGE`'s (official `addQuestSceneRange` takes both); world-scene drops a range
    once left, a room visit included, so a scene entry registers the range of every running
    quest holding such a content again.
  - `OBTAIN_MATERIAL_WITH_SUBTYPE` (`content/items.rs`): `params[0]` an official 3.4
    `MaterialType` number, which 017's `MaterialType::code` maps for the kinds it tells apart
    (`MATERIAL_CRICKET` 9 added for 407); an obtained or lost material of the type adds or
    subtracts the amount (official `onObtainItem`, `onLoseItem`), and the refresh is the held
    count of every material of the type (official `getPackMaterialCountWithSubtype`).
  - The element conds stay unbuilt: the server never evaluates talk begin conds (official
    `checkCond` runs only for accept conds), and no 7.2 accept row names them.
  - Tests: the cond's params and read; a region enter accepting only for a named region with the
    avatar inside; the room range parse; the content's leave, enter and refresh, never in a room;
    a scene entry registering the range again; the material content's steps and refresh. In-game:
    a region accept, the city fail of 3008, the cricket step of 407.
- [11-25-2026] (15:40:00) Built as designed above; every new test was seen failing on a `todo!()`
  stub first. `PLAYER_ENTER_REGION` leaves `M5_CONDS_WAITING`, `LEAVE_SCENE_RANGE_AND_ROOM` and
  `OBTAIN_MATERIAL_WITH_SUBTYPE` leave `M5_CONTENTS_WAITING`; the seam routes
  `PlayerEnteredRegion` enters and installs `in_group_region` (`seam/quest.rs`). `quest-report`
  on the 7.2 pack: 1557 of 4543 mains startable, among them 75 of the 78 region mains (73000,
  73023 and 73064 still lack finish rows), 3008 to 3016 and 407.
  In-game checks recorded on QST-247, QST-248 and QST-249, not run.
- [11-25-2026] (18:30:00) Design: plain `LEAVE_SCENE_RANGE` ranges come back on scene entry too.
  Official 3.4 fills `SceneRangeHelper` only in `Quest::onStart` and never saves it; the helper
  lives on the in-memory player, so it outlives scene changes and a relog, and a cold login sets
  an already left content through `refreshAllQuestProgress` (`isNotInSceneRange`). world-scene
  drops a range once left and holds none after a relog, so `rearm_room_ranges` becomes
  `rearm_scene_ranges` and registers, on every `EnterScene`, the ranges of each running quest
  holding either content, through the start's `register_scene_ranges`. The list is a plain
  `ranged_quests(&QuestTables, &QuestBook)`; test: a running plain or room range quest is listed,
  a running one without a range and a failed one are not. In-game: QST-50's relog fail of 102205.
- [11-25-2026] (18:30:00) Built as designed; the new test was seen failing on a `todo!()` stub
  first. In-game check recorded on QST-50, not run.
- [11-25-2026] (18:27:37) on `fix/game-clock-rewind-stamps`: `time_var::on_clock_rewound` moves every time var
  back by `WallClockRewound::back_secs`, so `TIME_VAR_GT_EQ` and `TIME_VAR_PASS_DAY` count the
  age the var had instead of waiting for real time to pass the later stamp, and sends each moved
  parent's map as `init_time_var` does (`QuestUpdateQuestTimeVarNotify`, dropped at the gate
  until PRO-165). Agent: keep the age, never grant time. Test seen failing first; in-game check
  under QST-24, not run.
- [11-25-2026] (20:49:12) on `feat/player-quest-chair-lock-and-execs`, design. QST-223: step
  39808 of 398 needs no quest-side handler. Its finish is `FINISH_PLOT` 39808, sent by the client
  once the player sits on the bench by `Q39808SitTarget`; the M5 exit run (11-22) saw the 7.2
  client repeat `EvtAvatarLockChairReq` with nothing answering, then the step was forced. Official
  3.4 answers the lock in `FightHandler` only (no gadget or interact side; `triggerSitDown` feeds
  watchers, not quests), and world-combat's `chair.rs` (CMB-80) has done so since that run, so the
  step finishes in play; the in-game check goes on QST-223. QST-222, use counts over the whole
  7.2 pack again: `CREATE_PATTERN_GROUP` 14 (begin) and `REMOVE_PATTERN_GROUP` 18 (16 fail, 2
  finish), all in `RandomQuestExcelConfigData`, the random quest templates of mains 30000 to
  30033 (`{PatternID}` and `{QuestRescuePos}` placeholders); `RELOAD_SCENE_TAG`,
  `REFRESH_WORLD_QUEST_FLOW_GROUP_SUITE_BUILTIN` and `OPEN_BORED` none, so those three stay
  unbuilt. The two pattern execs, as official `execCreatePatternGroup` and
  `execRemovePatternGroup`, on the main world scene (3) of the player's own world:
  - `CREATE_PATTERN_GROUP` (`exec/world.rs`): fewer than two params fails; `params[0]` the
    pattern, `params[1]` a dummy point of scene 3 (`WorldReads::dummy_point`, none fails),
    `params[2]` an optional revise level that must parse. Intent `CreatePatternGroup { uid,
    scene_id, pattern_id, parent_quest }`; the seam calls world-group's `create_pattern_group`.
    The point's position and the revise level (official falls back to the encounter's last zone
    level) are passed since 11-26-2026 (`pos`, `revise_level: Option<u32>`, WLD-150).
  - `REMOVE_PATTERN_GROUP`: `params[0]` the pattern. Intent `RemovePatternGroup { uid, scene_id,
    pattern_id, parent_quest }`; the seam finds the group with world-group's new
    `find_pattern_group` (official `findPatternGroupByParentQuest`, by parent quest and pattern)
    and removes it.
  - Tests: each exec's intent and its param failures; `find_pattern_group` by parent and
    pattern. The executors are wiring. In-game: blocked on QST-16, since only random parents
    hold these rows.
- [11-25-2026] (21:00:15) Built as designed above; every new test was seen failing on a `todo!()` stub
  first, and the seam's exactly-one-executor check on the two new intents. QST-223 is marked
  built on CMB-80's lock. The same random quest templates finish on `PATTERN_GROUP_CLEAR_MONSTER`,
  which QST-216 still lists as unused. In-game checks recorded on QST-222 (blocked on QST-16) and
  QST-223, not run.
- [11-26-2026] (08:36:24) QST-216 on `feat/player-quest-unused-objectives-and-element-reaction`,
  design. No 7.2 quest row uses the three contents, but the random quest templates finish on
  `PATTERN_GROUP_CLEAR_MONSTER`, so all three are built as official 3.4 drives them
  (`Quest::isParamMatch`, `Quest::refreshProgress`, `PlayerQuestComp::onChestOpen`,
  `onClearGroupMonster` and `onUnlockPoint`), each adding 1:
  - `OPEN_CHEST_WITH_GADGET_ID` (`content/group.rs`): new `QuestTrigger::ChestOpened { scene_id,
    gadget_id, area_id }` (official `ChestOpenEvent`), which the seam raises for the world owner
    with the opener's scene and the chest group's block entry area (official
    `deprecated_group_city_id` is `Group::getCityId`, the city of that area; 0 outside a group).
    Counts only in scene 3, when `params[0]` is 0 or the area's city, and the gadget is in the
    `param_str` list (`"70210001,70210002"`, official `rewriteQuestContent` builds `param_map`
    from it). No refresh.
  - `PATTERN_GROUP_CLEAR_MONSTER` (`content/group.rs`): new `QuestTrigger::PatternGroupCleared {
    pattern_id, parent_quest }`. The seam raises it after `GroupCleared` when the cleared id is a
    pattern group of the world's scene 3 (official looks the id up in the main world scene's
    pattern groups whatever scene cleared it). Counts when `params[0]` is the pattern and the
    quest's own parent is the group's parent quest. No refresh.
  - `UNLOCK_TRANS_POINT_WITH_TYPE` (`content/player.rs`): on the existing `PointUnlocked`. The
    point must be a plain `SceneTransPoint` (official compares the type name, so no virtual point
    or domain entry); counts in scene 3 when `params[1]` (the city) is 0 or the point area's city
    and `params[0]` is the point's 3.4 `ScenePointType` code (`NORMAL` 0, `TOWER` 1, `PORTAL` 2,
    `Other` 3). Refresh only with exactly two params: the count of the player's saved unlocks over
    the city's scenes (official `city_to_scene_ids_map`, the scenes of the city's level 1 areas)
    whose point is such a point of that city and type; an unknown city writes nothing.
  - Tests: each handler's matching and its refusals, and the refresh count, against the harness
    pack grown by a city, its level 1 area and three typed points. The two seam routes are
    wiring: in-game checks on QST-216, which no 7.2 row reaches, so they wait on content.
- [11-26-2026] (08:56:27) QST-216 built as designed above: the three handlers, the two triggers
  and the seam routes. Every new test was seen failing on a `todo!()` stub first, then passing.
  In-game checks recorded on QST-216, unticked and not run: the pattern one waits on QST-16, the
  other two need a pack edit giving a live step the content.
- [11-26-2026] (15:29:23) `feat/feature-activity-irodori-kinds`: the three `IRODORI_*` contents built in
  `content/activity.rs` as official 3.4 (`onIrodori*Event`: set 1 when the event's theme id is
  `params[0]`), needing feature-activity, on `QuestTrigger::Irodori { kind, theme_id }`. 062's
  GM flower finish raises the flower one; the poetry ones wait on client recovery of 062's scan
  and fill requests. Test seen failing on a `todo!()` stub first. In-game check under QST-58,
  not run.
- [11-26-2026] (15:24:08) QST-38 on `feat/player-quest-element-conds`, client pass and design.
  Static analysis of the 7.2 client binary and its metadata dump: `QuestCondType` keeps 4
  `AVATAR_ELEMENT_EQUAL`, 5 `_NOT_EQUAL` and 6 `AVATAR_CAN_CHANGE_ELEMENT`, and the talk cond
  evaluator (RVA `0x85F5340`, a switch over the cond type with the params as ints) reads them as
  official 3.4 does:
  - 4 and 5: the local avatar's data by guid, whose current skill depot id (the field
    `AvatarSkillDepotChangeNotify` writes) goes through the depot row's energy skill to that
    skill's `costElemType` (RVA `0x11848AB0`; 0 when a row is missing), then equals or differs
    from param 0. No local avatar: false for both.
  - 6: the avatar row's candidate depot array is non-empty (RVA `0x1185F160`), compared with
    `param 0 > 0`. No local avatar: false. Official reads param 0 as `!= 0`; the two differ only
    on a negative param, which no row has, so official stands.
  - The only other uint arrays on the avatar row are the promote reward lists, which every formal
    avatar has, so the check reads `candSkillDepotIds`.
  Design, each official 3.4 (`checkCond`), in `cond/player.rs`, entries `official`:
  - `avatar_element_equal`, `avatar_element_not_equal`: `params[0]` against the current avatar's
    element, `cur_element`: `ActiveTeam::current`'s `AvatarDepots::current` depot, its energy skill,
    that skill's `cost_elem_type` code, `None` (element 0) when a row is missing. No params or no
    current avatar: false.
  - `avatar_can_change_element`: `params[0] != 0` against the current avatar's row having
    `cand_skill_depot_ids`, a missing row reading as no (official `canChangeElement`). No params
    or no current avatar: false.
  - Accept checks: `PlayerEventKind::ElementChanged` runs `AVATAR_ELEMENT_EQUAL` and `_NOT_EQUAL`
    (official `changeElemType`). Official also runs all three on a current avatar change
    (`PlayerAvatarComp`); player-core raises no event for it, so that trigger waits (follow-up).
  - Tests: each cond's table (match, mismatch, no params, no current avatar); a traveler on its
    wind depot accepts a quest waiting on element 7 when `ElementChanged` arrives and not before.
    No in-game check: no 7.2 accept row uses the three, and the 7.2 client evaluates the talk
    begin conds that do.
- [11-26-2026 (15:54:30)] QST-38 finished on `feat/player-core-cur-avatar-changed-event`: player-core raises
  `CurrentAvatarChanged` on official `changeCurAvatar` (057 progress), and `on_player_event`
  runs `AVATAR_CAN_CHANGE_ELEMENT`, `AVATAR_ELEMENT_EQUAL` and `_NOT_EQUAL` accept checks on
  it, in official's order. Test
  `a_current_avatar_change_accepts_quests_waiting_on_the_new_avatar_s_element` (a wind traveler
  replacing an elementless lead accepts a wind quest and a can-change quest), seen failing first.
  No in-game check, as before.
- [11-27-2026] (12:49:38) QST-39 and QST-77 client pass and design on
  `feat/player-quest-post-34-conds-execs`. Usage in the 7.2.0 pack: no accept row
  (`QuestAccept`) names a post-3.4 cond; the 54 post-3.4 cond types it uses all sit in talk begin
  conds (the 7.2 client checks them; official 3.4 never evaluates a talk begin cond on the
  server), so none blocks a main today. Execs: 2,513 post-3.4 rows over 50 types, led by
  `UNLOCK_MIRROR_AVATAR_TEAM` 1106, `SET_IS_GAME_TIME_LOCKED_V2` 227,
  `SET_MAP_LAYER_UNLOCK_STATE` 226, `UNLOCK_AVATAR_TEAM_V2` 164 and `BATCH_SET_QUEST_VAR` 155.
  - Evidence: the 7.2 client's talk cond evaluator (RVA `0x85F5340`, a switch over the cond type
    with params 0 to 2 as ints) reads each recovered cond through the same accessor as its 3.4
    sibling's case: 119 `QUEST_STATE_NOT_EQUAL` is case 2 (`STATE_NOT_EQUAL`) line for line;
    118 `QUEST_GLOBAL_VAR_NOT_EQUAL` reads the global var of case 44 and compares `!=`; 117
    `QUEST_VAR_NOT_EQUAL` reads the quest var of case 24 and compares `!=`; 114, 115 and 116
    `ITEM_NUM_EQUAL`, `_GREATER` and `_LESS` read the item count of case 3 (`PACK_HAVE_ITEM`)
    and compare `==`, `>` and `<` with param 1; 110 `STATE_INTERVAL` holds while quest param 0
    is `UNFINISHED` or `FINISHED` and quest param 1 is missing, `UNSTARTED` or `UNFINISHED`
    (both through the quest manager's lookup and the state getter, RVA `0x15001B570`, a copy of
    case 1's); 132 `PRESENT_AT_SPECIFIC_SCENE` compares the scene with param 0, negated when
    param 1 is 1.
  - Design, each `Recovered`, `Needs::Core`: `QUEST_STATE_NOT_EQUAL` reuses
    `state::state_not_equal`; `state::state_interval` (a missing param reads as quest 0, as the
    client's: a missing first fails, a missing second holds); `vars::quest_var_not_equal` (the
    main param 2 names, else the accepting quest's parent; talk 7518501 names 75178, not its own
    main; the 3.4 siblings ignore param 2, which accept row 200918 fills with a sub quest id) and
    `vars::global_var_not_equal`; `items::item_num_equal`,
    `item_num_greater`, `item_num_less`; `present_at_specific_scene` gains the param 1 negation.
  - Accept checks (agent picks, no 3.4 source): the global var write runs
    `QUEST_GLOBAL_VAR_NOT_EQUAL` beside its siblings; every item obtain or loss runs the three
    `ITEM_NUM_*` conds of that item, as their contents move on every count change;
    `QUEST_VAR_NOT_EQUAL` rides the quest var change of the parent it names (resources'
    `quest_var_readers` add the steps of other mains); resources' post quest index and entrance
    rule read `QUEST_STATE_NOT_EQUAL` and `STATE_INTERVAL` (its
    param 0) as they read `STATE_EQUAL`, so a state change of param 0 accepts the step.
  - Not recovered, conds: `PLAYER_CURRENT_AVATAR`, `_NOT_AVATAR`, `PLAYER_TEAM_CONTAINS_AVATAR`,
    `_NOT_CONTAINS_AVATAR` and `PLAYER_HAVE_AVATAR` (param 1, as 1011 or 2201, is a feature tag
    looked up through a per-avatar config table the pack does not carry; params 2 and 3 admit
    trial avatars); `PACK_HAVE_ANY_ITEM` (the evaluator's default case, false);
    `PACK_HAVE_ITEM_WITH_ID` (compares an id read off a manager that is not the bag);
    `WORLD_LEVEL_REACH` (reads `PLAYER_WORLD_LEVEL_LIMIT >= param 0`, recovered, not built:
    nothing raises a change of that prop); the vehicle, gadget, story and activity kinds wait on
    the systems that own them.
  - Not recovered, execs: none newly. The 7.2 client runs no quest exec (the 11-22 21:43:22
    entry), so an exec's effect is server behaviour; the four unrecovered kinds above
    `BATCH_SET_QUEST_VAR` keep the two readings earlier entries record, and
    `UNLOCK_AVATAR_TEAM_V2` stays as its precedent: 40 of the 45 mains using it lock no team at
    all. `SET_OPEN_STATE_V2` and `BATCH_SET_OPEN_STATE` write value 2 (6001 and 6002), which the
    3.4 flag sibling cannot hold; `SET_MAP_LAYER_UNLOCK_STATE` has no 7.2 message the protocol
    names yet. The 079 server-only data still decides them.
  - Tests: one per cond in its file (holds, fails, short params), the accepts on an item change,
    a global var write and a quest start in `trigger.rs`, resources' post quest index, and a
    real-pack test that evaluates every talk begin cond of the three most used recovered kinds on
    a fresh player. In-game checks for `QUEST_STATE_NOT_EQUAL` and `QUEST_GLOBAL_VAR_NOT_EQUAL`
    on QST-39, blocked until an accept row names them.
- [11-27-2026] (13:02:51) Built as designed above on `feat/player-quest-post-34-conds-execs`;
  every new test was seen failing on a `todo!()` stub first (the real-pack one on the
  `STATE_INTERVAL` stub), then passing. The harness pack gains mains 971 to 973, one per new
  accept path. No exec changed. Nothing here is server-side only, so 079 gains nothing.
- [11-27-2026] (13:32:34) Review fixes on `feat/player-quest-post-34-conds-execs`, the design
  bullets above reworded to match: `STATE_INTERVAL` holds with no second param, as the 7.2
  client's quest 0 reads; `QUEST_VAR_NOT_EQUAL` reads the main its param 2 names, and a quest var
  change re-checks the steps of other mains naming it (harness main 974). `QUEST_VAR_EQUAL`,
  `_GREATER` and `_LESS` keep ignoring param 2, as official 3.4 does. The real-pack tests pin the
  global var expectation to the pack's 0 defaults and run talk 60114's `STATE_INTERVAL` (60101,
  60115) through a start, a second start and a finish. The new unit tests were seen failing first.
- [11-27-2026] (12:34:13) QST-59 on `feat/player-quest-post-34-content-kinds`, client pass and
  design. The 26 post-3.4 contents with no handler, by 7.2 steps: `SCENERY_STATE_EQUAL` 50,
  `LEAVE_VEHICLE` 19, `ABYSS_WAR_LIMIT_REIGON_STATE_EQUAL` 18, `PARENT_QUEST_STATE_EQUAL` 16,
  `QUEST_GLOBAL_VAR_NOT_EQUAL` 16, `ABYSS_WAR_LEVEL_STATE_EQUAL` 14, `TIME_VAR_PASS_REFRESH_POLICY`
  10, `FINISH_ANY_FOOD_COOK` 7, `EVENTS_ITEM_STATUS` 6, `LEAVE_FEATURE_TAG_VEHICLE` 5,
  `QUEST_CHECK_EQUAL` 5, `SHOP_SELL_OUT` 5, `UNLOCK_ANY_TRANS_POINT` 5,
  `ENTER_FEATURE_TAG_VEHICLE` 4, `EXHIBITION_ACCUMULATE_GT_EQ` 4, `ACTIVITY_END` 3,
  `AVATAR_CAPTURE_ANIMAL` 3, `PLACE_NOT_OCCUPIED` 3, `PLACE_OCCUPIED` 3,
  `CALL_PLAYER_TRAIN_IN_RANGE` 2, `GCG_GUIDE_PROGRESS` 2, `ACHIEVEMENT_ISACHIEVED` 1,
  `ACHIEVEMENT_STATE_EQUAL` 1, `MISC_RENAME_COMPLETE` 1, `QUEST_VAR_NOT_EQUAL` 1,
  `SPECIFIC_WIDGET_ATTACHED` 1.
  - Client: the 7.2 content config class keeps the type at offset `0x20`; no compiled code
    compares it with 171, 172, 182, 186 or 190 (the one inline content type compare found is
    `GAME_TIME_TICK`'s, in the quest trace UI), and `AddQuestContentProgressReq` stays the plot
    pair's. So the client neither runs nor reports these; each is the server's, as 3.4's
    contents are. The client fixes one meaning the data leaves open: `QuestSceneryState` in the
    maintainer-supplied 7.2 version dump is `NONE` 0, `PAUSING` 1, `RUNNING` 2, `FINISH` 3, the
    values `SCENERY_STATE_EQUAL` carries in `param_str` after a scenery id in `params[0]`.
  - Design, each `Recovered`:
    - `LEAVE_VEHICLE` (`content/scene.rs`): `ENTER_VEHICLE`'s params (`params[0]` the vehicle's
      gadget id, 0 for any; every listed id is a `Vehicle` gadget), `Add(1)` on
      `QuestTrigger::LeaveVehicle { gadget_id }`, no refresh. Event only, as the data fixes:
      7508307 finishes on leaving 45003011 and fails on leaving 45003021, so a state read would
      settle both at once on foot. World-gadget's `VehicleExited` gains `gadget_id`, and the
      seam's quest routes add an exit hook (run inline beside the watcher's) that raises the
      trigger to the rider.
    - `QUEST_GLOBAL_VAR_NOT_EQUAL` (`content/quest.rs`): `QUEST_GLOBAL_VAR_EQUAL` with `!=`, its
      sibling's update on `GlobalVar` (set 1 while it holds) and refresh (1 while it holds). The
      data reads it so: main 14034's branch steps 1403404 to 1403411 each finish on
      `QUEST_GLOBAL_VAR_EQUAL` 1403201 X and fail on `_NOT_EQUAL` 1403201 X. They do not start
      together: the seeded accept rows chain them, each waiting for the one before it Finished.
      A single fail content step (1403404, 1403405, 1403408, 1403409) fails at its start unless
      the var names its branch. 1403406, 1403407, 1403410 and 1403411 fail on two `_NOT_EQUAL`s
      (1403201 and 1403203) with no comb in the 7.2 data or the seed, so under AND they fail only
      when both vars leave the branch (Progress, 11-27 review fixes).
    - `ACTIVITY_END` (`content/activity.rs`, `Needs::Plugin(ACTIVITY)`): the official 3.4 cond of
      the same name as a state content, `params[0]` a schedule (all three uses: 2045001, 2052001,
      5328001); refresh 1 once `activity_schedule_ended`, and `Set(1)` on the
      `QuestTrigger::ActivityEnded` the activity settle raises, which now also queues a content
      update after its accept checks.
    - `QUEST_VAR_NOT_EQUAL` (`content/quest.rs`): `QUEST_VAR_EQUAL` with `!=`, on the parent's
      own `QuestVar` event only and with no refresh, as its sibling; joins the `QuestVar`
      event's `content_kinds`.
  - Not built, meaning unproven or nothing to raise it: `SCENERY_STATE_EQUAL` (no scenery state
    exists: the `ACTIVATE_SCENERY` exec and `QuestSceneryInfoUpdateNotify` are unbuilt and which
    step pauses or finishes a scenery is server data, 079 "Post-3.4 quest, talk and watcher
    server types" 11-27), `PARENT_QUEST_STATE_EQUAL` (as the 11-20
    entry: a never accepted parent may or may not read as state 0), the `ABYSS_WAR_*` pair (no
    Abyss war state), `TIME_VAR_PASS_REFRESH_POLICY` (its `param_str` ids 990210, 200004 and
    200005 are in no 7.2 refresh table), `FINISH_ANY_FOOD_COOK` (a group and config, then food
    lists: cooking at a quest pot is not modelled), the `*_FEATURE_TAG_VEHICLE` pair (the tags,
    30011 to 30015, are saurian ones no vehicle gadget config names), `UNLOCK_ANY_TRANS_POINT`
    (7509702 and 7509703 share a list, so a count the 7.2 export dropped decides it), and the
    one to five use types with no system or sibling (`EVENTS_ITEM_STATUS`, `QUEST_CHECK_EQUAL`,
    `SHOP_SELL_OUT`, `EXHIBITION_ACCUMULATE_GT_EQ`, `AVATAR_CAPTURE_ANIMAL`, the `PLACE_*` pair,
    `CALL_PLAYER_TRAIN_IN_RANGE`, `GCG_GUIDE_PROGRESS`, the `ACHIEVEMENT_*` pair,
    `MISC_RENAME_COMPLETE`, `SPECIFIC_WIDGET_ATTACHED`).
  - Tests: one per kind in its file (the param shape, the event, the refresh), world-gadget's
    exit event carrying the gadget, and a real-pack test moving a shipped step of each built
    kind. In-game, by a forced accept since neither main has accept data: `LEAVE_VEHICLE` on
    7508310 (any vehicle, so a Waverider does) and `QUEST_GLOBAL_VAR_NOT_EQUAL` on 14034's
    branch steps 1403404 and 1403405.
- [11-27-2026] (13:02:47) QST-59 built as designed above, each entry `Recovered`; every new test
  was seen failing on a `todo!()` stub first (world-gadget's exit event on a placeholder gadget
  id). `LEAVE_VEHICLE`, `QUEST_GLOBAL_VAR_NOT_EQUAL` and `QUEST_VAR_NOT_EQUAL` are `Needs::Core`,
  `ACTIVITY_END` `Needs::Plugin(ACTIVITY)`. The seam's `register_gadget` (with world-gadget) adds
  the quest exit hook. Real-pack tests: 7508307 finishes on getting off 45003011, 7551201 on the
  activity settle once schedule 5328001 has ended, 80062 on a quest var write leaving vars 0 to 2
  off 1, and 80060 waits while global var 10002 is 1 and finishes when it turns 2. The mains
  checked with `startability` still wait: 14034, 16019, 75083 and 75512 lack accept data, and
  75083 also needs the feature tag vehicle contents and the vehicle execs. In-game checks under
  QST-59, by forced accepts, not run.
- [11-27-2026] (14:10:00) QST-59 review fixes, design. The handlers stand; the data under them
  does not. Steps whose finish or fail list holds one of the four kinds beside other contents,
  in the 7.2.0 pack, none with a comb in the 7.2 data or the seed:
  - Fail lists given `LOGIC_OR` as `Inferred` rows (resource pack branch
    `fix/quest-post34-content-combs`): 14 `LEAVE_VEHICLE` lists that sit beside the other ways
    of abandoning a ride (`LEAVE_SCENE`, `LEAVE_SCENE_RANGE`, `ANY_MANUAL_TRANSPORT`,
    `TEAM_DEAD`, `LUA_NOTIFY`): 1504005, 1504009, 1504706, 1504707, 4020606, 7501806, 7507114,
    7521004 to 7521006, 7521410, 7521411, 7521419 and 7526703. Official 3.4 gives `LOGIC_OR` to
    68 of its 73 fail lists built only from those five kinds (the other 5 carry no comb), and
    to 623 of its 640 fail lists of two or more contents. And 14034's 1403406, 1403407, 1403410
    and 1403411, whose two `QUEST_GLOBAL_VAR_NOT_EQUAL`s negate the two `_EQUAL`s of the finish
    list: the step is the branch where 1403201 is 2 and 1403203 is 0 (or 1), so it must fail once
    either var leaves it. Under AND, 1403406 with 1403201 at 2 and 1403203 at 1 neither finishes
    nor fails.
  - Left out. Main 4015's 401558, 401560, 401561, 401562, 401564 and 401565 finish on
    `_NOT_EQUAL` X 2 beside `_EQUAL` X 2 on the same var, so AND never holds, but two combs fit:
    `LOGIC_A_OR_ETCAND` (X is not 2, or all the rest) and `LOGIC_A_AND_B_OR_ETCAND` (X is not 2
    and Y is 1, or X is 2 with Y and the others; the list repeats Y's cond at 2 and 4, as that
    form would). They differ while X is not 2 and Y is not yet 1, no official 3.4 list has the
    shape, and the steps carry no exec that tells, so they keep AND and wait on accept data
    (079 "Quest accept data"). 1601906 finishes on its talk and `_NOT_EQUAL` 1601904 0, which
    reads as AND as well as OR. 4023401 (finish, `ACTIVITY_END` 2045001 beside a quest state)
    and 703902 (fail, `ACTIVITY_END` 2052001 beside `QUEST_STATE_NOT_EQUAL`) have no accept
    row, and a comb-only row would accept them at login. Test main 800's 80060 and 80062 keep
    AND, which they test.
  - `ACTIVITY_END` with a schedule the calendar lacks: official 3.4 `checkCond` reads a schedule
    id with no `NewActivityExcelConfig` row as not ended, and one with a row as ended once now
    passes its end time. Open Shen's operator calendar stands in for that table, and the human
    answer of 11-22 (062) reads a schedule missing from it as ended once a calendar has loaded,
    since official's table never lacked a row. That stays: 7551201 finishes on accept when the
    loaded calendar lacks 5328001, which is the human's choice, not official's literal read. The
    11-22 design line above ("a schedule the calendar lacks reads not ended") is superseded.
  - Tests. Unit, on fixture steps with a `LOGIC_OR` and an AND fail comb: a 14034-shaped branch
    step fails once its second var leaves the branch, the AND one stays; a ride step fails on
    getting off its vehicle, the AND one stays. Real pack: main 800's 80060 finishes on accept
    when every var already differs (fails if `QUEST_GLOBAL_VAR_NOT_EQUAL` had no refresh),
    7508307 fails on getting off 45003021, and on a pack built with the rows the listed steps
    read `LOGIC_OR`, a forced 1403406 fails with 1403201 at 2 and 1403203 at 1 while 1403407
    stays, and a forced 7526703 fails on getting off 45003053.
- [11-27-2026] (15:05:00) QST-59 review fixes built. Resource pack branch
  `fix/quest-post34-content-combs` at `b5ebce8`: 18 `Inferred` rows, `failCondComb` `LOGIC_OR`,
  each its seed row otherwise. Tests: the two unit tests hold their AND controls unmoved; the
  main 800 refresh test fails with `QUEST_GLOBAL_VAR_NOT_EQUAL`'s refresh set to `None`; on the
  7.2.0-wave43 pack the three tests of the new rows fail (`None` comb, 1403406 and 7526703 left
  `Unfinished`) and pass on that pack with the 18 rows applied, as does the rest of player-quest.
  A forced 1403406 needs adventure rank 40, chapter 2050's `needPlayerLevel`, or it stays
  `Unstarted`. In-game check added under QST-59 (a forced 1403406 failing at once), not run.
- [11-27-2026] (19:20:29) QST-59's Waverider check (no `CreateVehicleReq` on F at waypoint 1003, two
  runs) checked on `fix/game-waverider-summon-and-aster-prompt`. No server change: both runs had a
  boat on the summon spot, the summoner's own one restored from its save (official
  `initVehicleEntity`, WLD-399) or the co-op host's kept one. The 7.2 summon handler checks every
  born point of the point (1003's four are one spot) for any entity within `vehicleRadius` (6 m,
  plane distance), with no owner test, and on none free says "No space to summon" and sends
  nothing, so official does the same. The check now says to clear the spot first; still not run.
- [11-27-2026] (19:33:04) QST-222's rest on `feat/player-quest-pattern-group-execs`, design. The
  pattern execs are built (11-25). Use counts over the newest 7.2 pack: `RELOAD_SCENE_TAG`,
  `REFRESH_WORLD_QUEST_FLOW_GROUP_SUITE_BUILTIN` and `OPEN_BORED` still none. The first two have
  their targets on main now, so they are built as official 3.4 `execAction`:
  - `RELOAD_SCENE_TAG` (`exec/world.rs`): `params[0]` the scene (missing or unparsable fails),
    which needs a scene row (else fails). Intent `ReloadTerrain { uid, scene_id }`; the seam, in
    the player's own world with that scene loaded, calls world-scene's `reload_terrain` (made
    public) with no jump spot: each player of the scene jumps in place with
    `ENTER_REASON_RELOAD_TERRAIN` (official `notifyClientReloadTerrain(nullptr)`). No scene tag
    moves, so the exec table's `SetSceneTag` for it is corrected.
  - `REFRESH_WORLD_QUEST_FLOW_GROUP_SUITE_BUILTIN`: fewer than two params fails; `params[0]` the
    plain exec's `group,suite;group,suite` list (no pair fails), `params[1]` `is_force` (official
    `strToNum<bool>`, so 0 or 1). Each pair as the plain exec (a group outside a player scene
    stops the list). `RefreshWorldQuestFlowSuite` gains `force: bool` and `load: FlowGroupLoad`:
    `IfMissing` and forced for the plain exec as before, `ActiveOnly` for the builtin (official
    `getActiveGroup`), so a group that is not loaded is skipped.
  - `OPEN_BORED` stays unbuilt: official `PlayerBoredComp::open` switches on the whole bored play
    (the bored meter, its event timer and the ambush monster actions), which no plan has.
  - Tests: each exec's intents and param failures; the exec table test moves both kinds from
    waiting to built. The seam executors are wiring. In-game: no 7.2 quest uses either exec, so
    each check rides a pack edit of a step that exists.
- [11-27-2026] (20:33:05) Built as designed above; both new exec tests were seen failing on a
  `todo!()` stub first, and the seam's exactly-one-executor check covers `ReloadTerrain`. In-game
  checks recorded on QST-222 (the pattern pair still blocked on QST-16, the other two on pack
  edits), not run.
- [11-27-2026] (20:41:11) on `fix/player-quest-pattern-level-and-owner-kinds`: the 7.2 template
  of main 30000 leaves `CREATE_PATTERN_GROUP`'s `params[2]` blank, which read as revise level 0.
  Official `execCreatePatternGroup` parses it with `strToNum` allowing empty (blank is 0) and
  takes the main world scene encounter's `getLastZoneLevel` for any 0, so a blank or `0` level now
  gives `revise_level: None`, as a missing one did. Test
  `create_pattern_group_takes_the_last_zone_level_for_a_blank_or_zero_level`, seen failing first.
- [11-28-2026] (01:58:16) on `fix/player-quest-runtime-side-findings`, from run logs:
  - `QuestTransmitReq` for 400428 and 802104 point 1 answered retcode 5 (`NOT_FOUND_CONFIG`):
    their share config `pos` is the placed form (`[3_340100040:3231.220,483.676,...]`), which
    `rewriteQuestScript` already turns into a pose at load, but the handler looked the raw name
    up again as a dummy point. It now moves the player to the point's resolved pose (official
    `jumpToScene` with the point config's `pos` and `rot`); a point that never resolved answers
    `FAIL`. The pose and rotation are the string's own only in the six-coordinate placed form:
    the three-coordinate form (115 points in 7.2, e.g. 1400121's
    `[3_4745:2637.436,463.472,4278.700]`) lands at rotation (0, 0, 0), where official copies the
    numbered dummy point's (079#server-group-block-and-scene-lua). Unit test
    `a_transmit_goes_to_the_points_placed_pose_and_never_to_an_unplaced_one`, seen failing
    first, and pack test `a_placed_transmit_point_moves_the_player_to_its_own_pose`.
  - 400428's finish exec `UNREGISTER_DYNAMIC_GROUP` 133405030 fails because no scene 3 block
    lists the group and the pack has no script for it (also 133405031 and 133401651 of 4004);
    official `getSceneIdByGroupId` fails on the same gap. No code change: missing server Lua,
    dated under 079#server-group-block-and-scene-lua.
  - `QuestDestroyNpcReq` for 4012's NPCs answers -1 because none was made by
    `QuestCreateEntityReq` (no run log holds one). Official `onQuestDestroyNpcReq` answers -1
    from `findNpcEntity` the same way, its map filled only by `createEntityFromClient`; QST-81
    already records -1 as seen. No change.
  - 802104 failed at once on a forced accept in scene 1204: its fail cond is `LEAVE_SCENE` 20226,
    and official `Quest::onStart` runs `refreshProgress`, whose `LEAVE_SCENE` case sets 1 while
    the current scene is not `params[0]`, so official fails it the same way. The step is meant to
    start inside dungeon 1212 (802101 finishes on `ENTER_DUNGEON`); the forced accept outside it
    is the cause. No change.
- [11-28-2026] (07:45:00) on `feat/player-quest-official-cond-default`: an unknown or unsupported
  accept cond holds, as official 3.4's `checkCond` `default:` (the Evaluating conditions design
  above). `cond::holds` is the one reading, shared by `eval_conds`, the cond meet check and the
  chain check; it logs each such type once per process at `debug!`. `[game.quest]
  strict_unsupported_cond` (player-quest's `QuestConfig`, inserted by the game, off by default)
  reads it false, stricter than official. Contents are unchanged: official moves a content's
  progress only on a matching event. The startability gate still blocks a main using an
  unsupported cond kind (058), so the default reaches a live parent's later steps and forced
  chains only. Tests seen failing on a `todo!()` stub first:
  `an_unknown_or_unsupported_cond_holds_by_default`,
  `strict_unsupported_cond_reads_an_unknown_or_unsupported_cond_false`,
  `an_unsupported_or_unknown_accept_cond_holds_and_is_no_touchpoint`. The chain check on
  7.2.0-wave52 is unchanged (080 Progress, 11-28). Also `ENTER_DUNGEON` now counts only an entry
  of enter type `ENTER_DUNGEON` (`EnteredScene::enter_type`), test
  `only_an_enter_dungeon_entry_into_a_dungeon_raises_the_dungeon_content`, seen failing first.
  In-game: QST-287, not run.
- [11-28-2026] (06:59:43) L25-1 on `fix/player-quest-unsupported-execs`, design. Main 6008 never
  started: its gate refuses `SET_OPEN_STATE_V2` (600802's finish exec `["6001", "1"]`). On the
  7.2.0-wave52 pack, 438 mains carry an exec with no handler, 396 of them blocked by nothing else;
  49 post-3.4 exec types have no handler, none of them in official 3.4's `QuestExecType` (76
  names). Mains each blocks, and steps using it: `UNLOCK_MIRROR_AVATAR_TEAM` 183 (875),
  `SET_MAP_LAYER_UNLOCK_STATE` 101 (174), `SET_IS_GAME_TIME_LOCKED_V2` 60 (169),
  `UNLOCK_AVATAR_TEAM_V2` 45 (120), `EXIT_VEHICLE` 26 (57), `ACTIVE_DAMSELETTE_FREE_MOON_PHASE` 24
  (28), `DEL_SCENE_TEMP_RES` 18 (21), `ENTER_VEHICLE` 18 (23),
  `UNLOCK_DUNGEON_MIRROR_AVATAR_TEAM` 14 (23), `SET_TPS_GLASSES_CHAT_PROGRESS` 13 (15),
  `LOCK_MIRROR_AVATAR_TEAM` 12 (14), `CHANGE_PLAYER_TRAIN_FIGURE_SGV` 11 (11), `SET_OPEN_STATE_V2`
  8 (13), `BATCH_SET_OPEN_STATE` 6 (20), `UNLOCK_EVENTS_ITEM` 6 (43),
  `CLEAR_PERSISTENT_DUNGEON_SCENE` 6 (6), `CLEAR_VEHICLE` 6 (23), `SET_WORKER_NOTEBOOK_DATA_VALUE`
  6 (14), `CLEAR_FEATURE_TAG_VEHICLE` 5 (13), `DEFERRED_DUNGEON_NOTIFY_GROUP_LUA` 5 (5),
  `ENABLE_HOLY_SOIL_MAP_REGION` 5 (10), `ADD_ABYSS_WAR_ACCOUNT_DATA` 4 (41),
  `SET_ABYSS_WAR_LEVEL_STATE` 4 (34), `DEFERRED_DUNGEON_REFRESH_GROUP_SUITE` 4 (12),
  `ACTIVATE_SCENERY` 4 (6), `SET_ABYSS_WAR_LIMIT_REGION_STATE` 3 (26),
  `DISABLE_HOLY_SOIL_MAP_REGION` 3 (9), `MODIFY_DUNGEON_EXIT_POINT` 3 (9),
  `ACTIVATE_PERSISTENT_DUNGEON_SCENE` 3 (3), `GRANT_TRIAL_AVATAR_AND_LOCK_TEAM_V2` 3 (3),
  `CREATE_VEHICLE` 2 (2), `LOCK_AVATAR_TEAM_V2` 2 (3), `ADD_ALCHEMY_SIM_CROP` 2 (2),
  `SHOW_MAP_LAYER_GROUP` 2 (2), and one main each for `GRANT_TRIAL_AVATAR_BATCH_AND_LOCK_TEAM_V2`,
  `UNIQUE_RANDOM_QUEST_VAR`, `SET_LIMIT_REGION_STATE`, `SET_IS_DIVEABLE`,
  `ENTER_AQUARIUM_DIVING_DUNGEON`, `UNLOCK_SCENE_MP`, `SET_SCENE_VAR`, `UNLOCK_TPS_AVATAR`,
  `CHANGE_AVATAR_COSTUME`, `FINISH_ABYSS_WAR_ACCOUNT_PERFORMANCE`, `BEGIN_HOLY_SOIL`,
  `FINISH_HOLY_SOIL` and the three other `DEFERRED_DUNGEON_*` execs.
  - Evidence, the open state pair: 22 `SET_OPEN_STATE_V2` uses (12 finish, 10 fail), all
    `[open state, value]` over seven ids, values 0, 1 and 2; 24 `BATCH_SET_OPEN_STATE` uses,
    all a `,` list of open states and a `,` list of as many values, 0 to 2 (602219:
    `6310,6309,6308,6303` to `1,1,1,0`). Every id is an `OpenStateConfigData` row. Value 2
    is what the 3.4 sibling's `strVecToNum<bool>` refuses; official `setOpenState(id, value,
    notify)` itself takes any `u32`, and the 7.2 `OpenStateChangeNotify` and the stored map are
    `u32` to `u32`. The 7.2 client runs no quest exec (11-22 21:43:22) and its database holds no
    exec name string, so it shows nothing else changed.
  - Design, both `Recovered`, `Needs::Core`, in `exec/player.rs`: `SET_OPEN_STATE_V2` is
    `SET_OPEN_STATE` with `params[1]` read as a `u32`; `BATCH_SET_OPEN_STATE` splits both lists
    on `,`, refuses uneven or unparsable lists before writing anything, then sets each pair in
    order as `SET_OPEN_STATE_V2`, one `OpenStateChangeNotify` per changed state (the
    `BATCH_SET_QUEST_VAR` precedent). Main 6008 then has no block left.
  - Unknown execs in the gate: official 3.4 `PlayerQuestComp::execAction` skips a type its switch
    lacks (`default:` moves to the next exec, no log), and the run already does
    (`run_execs`). The gate blocking a main for an exec is this plan's rule ("a type that cannot
    be recovered blocks every main quest that uses it") and the human note above ("mark newer
    quests blocked"), so it stays; whether it should turn opt-in (001 principle 3), unblocking
    the 396 mains, is an open question below.
  - Not recovered, as before: `UNLOCK_MIRROR_AVATAR_TEAM` and `DEL_SCENE_TEMP_RES` (seen on
    600713; the 11-22 and 11-20 entries' two readings, the 079 server-only data decides), and the
    rest above, whose systems no plan builds or whose readings earlier entries list.
  - Tests: each exec's write, value 2 and notify; the batch's order, its uneven and bad lists
    writing nothing. The exec table test covers the two new entries. In-game: under QST-217,
    6008's 600802 (6001 to 1), 6024's 602410 and 6022's 602220 batch, by forced accepts.
- [11-28-2026] (07:14:35) Built as designed above on `fix/player-quest-unsupported-execs`: the
  three new tests were seen failing on `todo!()` stubs first, then passing. quest-report's gate on
  the 7.2.0-wave52 pack with the stock plugins: startable mains 2,066 to 2,068 (6008 and 6024),
  mains with an unsupported exec 438 to 436, mains blocked only by execs 396 to 394; 3038, 6015,
  6016, 6022, 6023, 6026, 6028, 7011, 7012, 7013 and 77160 lose the open state blocks but keep
  others (`UNLOCK_MIRROR_AVATAR_TEAM` in most). In-game checks under QST-217, not run.
- [11-28-2026] (07:50:38) Client pass on the four post-3.4 execs that block the most 7.2.0-wave52
  mains, on `feat/player-quest-post34-execs`. The 7.2 client database was not open to this task,
  so the client reading below is static, on the 7.1 build's metadata dump and binary; the 7.2
  client carries the same messages (its name table maps `GetGameTimeLockedQuestListRsp`). None of
  the four is recovered and no code changed; each keeps two readings, written down here.
  - `SET_IS_GAME_TIME_LOCKED_V2` (227 uses in 60 mains, always one param: `0` 215 times, 138 of
    them fail execs, `1` 12 times). Its 3.4 sibling `SET_IS_GAME_TIME_LOCKED` keeps the same shape
    in the 7.2 data (130 uses, `1` 10 times): mostly unlocks of the first-login lock, and a lock
    set beside `SET_GAME_TIME` and released by a later step of the same main (10 of the 12 V2
    locks sit beside `SET_GAME_TIME`; 40218 locks at 4021820 and unlocks at 4021814). The client
    side is new since 3.4: the Paimon menu's clock entry sends an empty
    `GetGameTimeLockedQuestListReq` (behind a client switch; with it off the entry opens its page
    at once), and on the `GetGameTimeLockedQuestListRsp` event opens that page when
    `game_time_locked_quest_list` is empty, else shows a hint naming each listed id through the
    client's main quest wrapper (`MainQuestExcelConfigData`, or the random main table). So the
    list holds main quest ids, the mains that hold the lock. Readings left: (a) V2 is the 3.4
    exec under a new name (prop `IS_GAME_TIME_LOCKED` and the world clock, nothing per main), the
    list coming from elsewhere; (b) V2 records or drops its own main in a per-player locked
    list, the clock is locked while that list is non-empty, and the list answers the request.
    Under (a) main 76096, whose 7609618 locks two steps before its end with no V2 unlock after,
    leaves game time locked for good; under (b) it holds only while 76096 runs, which no data
    fixes either. The server has
    no `GetGameTimeLockedQuestListReq` handler, and the 7.2 protocol maps no cmd id for either
    message (base gives the response command 710), so (b) would also need 009's numbering.
  - `SET_MAP_LAYER_UNLOCK_STATE` (226 uses in 101 mains, 224 finish and 2 fail execs, always
    two params): `params[0]` a `MapLayerExcelConfigData` id (221) or a `;` list of them (5),
    every id a row, 156 of the 240 also a `MapLayerFloorExcelConfigData` row; `params[1]` `1`
    (192) or `0` (34), so it unlocks or relocks map layers. The client's state is `MapLayerInfo`
    (`unlock_map_layer_group_list`, `unlock_map_layer_list` and a third unnamed list), carried per
    scene in `PlayerWorldSceneInfo`, `SceneDataNotify`, `PlayerEnterSceneNotify` and
    `MirrorWorldSceneDetail` in the 7.0 numbering. Not built: base has no `MapLayerInfo` and the
    7.2 protocol maps none of those fields, so nothing can carry the change (009's numbering
    first); and which scene's info a layer belongs to is unread (`MapLayerGroupExcelConfigData`'s
    list column, 11, 20, 27, 58, 1000 and so on, matches a scene row only for 11). The paired
    `SHOW_MAP_LAYER_GROUP` (2 uses) names group rows 33104 and 33001.
  - `UNLOCK_AVATAR_TEAM_V2` (164 uses in 45 mains, 108 fail and 56 finish execs, never a
    param): 21 of its mains hold only `REMOVE_TRIAL_AVATAR`, 16 no trial or team exec at all, 5
    a V2 grant or lock (`GRANT_TRIAL_AVATAR_AND_LOCK_TEAM_V2`, `_BATCH_` or
    `LOCK_AVATAR_TEAM_V2`), 2 `UNLOCK_MIRROR_AVATAR_TEAM`, and 1029 the 3.4 unlock: 102906's fail
    list runs both `UNLOCK_AVATAR_TEAM` and `UNLOCK_AVATAR_TEAM_V2`, which hints that they release
    different locks. Over the 7.2 data, 801 `REMOVE_TRIAL_AVATAR` face 51 `GRANT_TRIAL_AVATAR`,
    and 197 3.4 unlocks face 4 `LOCK_AVATAR_TEAM` and 3 3.4 grant-and-locks, so most locks come
    from outside quest execs. Readings left as before: (a) official 3.4's
    `unlockTeamAvatarByQuest`, releasing any quest team lock; (b) releasing only a V2 lock, which
    nothing here takes while the V2 locks are unrecovered. The client runs no quest exec
    (11-22 21:43:22), and its team packets after an unlock are the existing lock's.
  - `UNLOCK_MIRROR_AVATAR_TEAM`: nothing new; the 11-22 18:19:34 and 21:43:22 readings stand.
  - `079#post-34-quest-talk-and-watcher-server-types` gains the server-only data that decides the
    first three. quest-report's gate on the 7.2.0-wave52 pack with every plugin: startable mains
    2,068 before and after, as no code changed. These four alone block 64 mains (25
    `UNLOCK_MIRROR_AVATAR_TEAM`, 13 `UNLOCK_AVATAR_TEAM_V2`, 11 `SET_MAP_LAYER_UNLOCK_STATE`, 4
    `SET_IS_GAME_TIME_LOCKED_V2`, the rest two or more of them). No in-game check is added:
    nothing was built.
- [11-28-2026] (09:10:00) Coverage sweep of the open items against main
  (`docs/plan-sweep-049-047-039-027-024-059`), and the design of the three M7 dungeon contents
  found unbuilt.
  - STALE, the 8 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under QST-42, QST-50, QST-53, QST-61, QST-68, QST-70 and QST-74, where their state
    lives (QST-53's two and QST-68's are ticked there; none was run here). The "for each
    recovered type" item is the rule each recovered type's own feature follows (QST-214 and the
    rest). The list now names the catalogue features.
  - DONE: "Record the in-game items; full gate", ticked (the checks are under 9.4 and 9.5).
  - BLOCKED, kept open: the post-3.4 recovery item and its three ambiguous sub-items (079
    "Post-3.4 quest, talk and watcher server types" decides them; 11-28 07:50:38); the rest of
    the work list needs a client pass per type (client recovery), not a small build.
  - GAP, the "M5+ ... M8+ entries" item: every M5+ and M8+ row is built but `OPEN_BORED` (no
    bored play entry point, 069), and four M7 contents have no entry. `ENTER_ROGUE_DUNGEON` (11
    7.2 uses) is BLOCKED: no rogue dungeon entry raises official `EnterRogueDungeonEvent` (062's
    rogue diary and roguelike starts, 079 "Roguelike dungeon weights"). The other three are built
    below; no 7.2 quest row uses them.
  - Design, official 3.4 `PlayerQuestComp::onDungeonOpenStatue` and `onFinishDungeon`:
    - `QuestTrigger::DungeonOpenStatue { dungeon_id }`, raised by the seam from world-dungeon's
      `DungeonStatueClaimed` (official `DungeonOpenStatueEvent`, after the claim's items) to
      the claiming player. `DUNGEON_OPEN_STATUE` adds 1 when `params[0]` is that dungeon
      (official default `isParamMatch`); no refresh.
    - `FINISH_DAILY_DUNGEON` and `FINISH_WEEKLY_DUNGEON` hear the existing `FinishDungeon`
      trigger and add 1 when the dungeon's row type is `DUNGEON_DAILY_FIGHT` or
      `DUNGEON_WEEKLY_FIGHT` (none in 7.2); official `isParamMatch` passes them whatever the
      params, so any dungeon of the type counts. No refresh.
    - `content/dungeon.rs`: `dungeon_open_statue`, `finish_daily_dungeon`,
      `finish_weekly_dungeon`, official entries in `CONTENTS`.
    - Tests, seen failing on `todo!()` stubs first:
      `dungeon_open_statue_counts_the_claim_of_its_own_dungeon`,
      `a_daily_or_weekly_content_counts_any_finished_dungeon_of_its_type`, and the three kinds
      added to cond.rs's dungeon list. The seam route is wiring: an in-game check under a new
      QST feature, run through a pack edit since no 7.2 step uses the kinds.
- [11-28-2026] (09:40:00) Built as designed above: `dungeon_open_statue`, `finish_daily_dungeon`
  and `finish_weekly_dungeon` in `content/dungeon.rs`, the `DungeonOpenStatue` trigger and the
  seam's `DungeonStatueClaimed` route (`seam/quest.rs`); the test pack gained dungeon rows 1001,
  5001 (daily fight) and 5002 (weekly fight). Both new tests were seen failing on their `todo!()`
  stubs first. Two unticked in-game checks under the new QST-289 (a pack edit, CHECKLIST batch
  3); not run.
- [11-28-2026] (09:05:32) `SET_MAP_LAYER_UNLOCK_STATE` recovered and the 7.2
  `GetGameTimeLockedQuestListReq` answered, on `feat/proto-v72-map-layer-and-time-lock`, after
  009's mapping of `MapLayerInfo` and the two messages (009 Progress, same date). Every new test
  was seen failing first (a `todo!()` stub, or the missing field or registration).
  - Client recovery, the owning scene: the 7.2 client's map layer manager builds its scene map
    from `MapLayerGroupExcelConfigData`: a group's first area id (the list column the 07:50:38
    entry read as 11, 20, 27, 58, 1000) is a `WorldAreaConfigData` `LEVEL_1` `areaID1`, and that
    row's `sceneID` owns the group; a layer reaches its group through its
    `MapLayerFloorExcelConfigData` row. On the 7.2.0-wave53 pack all 458 layers land in one
    scene (3 for 385, then 103, 102, 11, 101, 100); 3701 and 2901 in 3. Resources'
    `SceneTables::map_layer_scene` reads that chain, so no 079 entry is needed for it.
  - Client recovery, the carrier: the client applies `PlayerWorldSceneInfo.map_layer_info` (7.2
    field 9) to each info's own scene and `SceneDataNotify.map_layer_info` (6) to the current
    scene only, each replacing that scene's state and skipped when absent. A group counts as
    unlocked when listed in `unlock_map_layer_group_list` (7), a layer in
    `unlock_map_layer_list` (1); the third list (6) is never read. So the server sends the layers
    through `PlayerWorldSceneInfoListNotify`, which the login already carries.
  - Built: player-core's `MapLayers` (the unlocked ids, saved as `SceneProgressCompBin`
    `unlocked_map_layers`), `set_map_layers` (a layer the pack places in no scene refuses the
    whole list, nothing written; `MapLayersChanged` once per set that moved a layer) and
    `map_layer_scenes`. The seam writes them into world-scene's `SceneUnlockFacts.map_layers`,
    and `world_scene_info_list` gives every layer scene a `MapLayerInfo` with its unlocked layers
    (an empty one relocks the last), but only once a layer was set, so an untouched save sends
    none. A change resends the list as a scene unlock does. The exec, `Recovered` and
    `Needs::Core` in `exec/player.rs`: `params[0]` a layer or a `;` list, `params[1]` 1 or 0
    (official `strToNum<bool>`), a refusal `FAIL`.
  - Not sent: `unlock_map_layer_group_list`. No exec or data names an unlocked group and the
    client's default for one is unread; whether a layer shows while its group is unlisted is
    QST-217's in-game check. `SHOW_MAP_LAYER_GROUP` stays unrecovered. In co-op the guests get the
    owner's layers, as they get the owner's scene locks.
  - `GetGameTimeLockedQuestListReq`: official 3.4 has neither message. The handler answers an
    empty `game_time_locked_quest_list` with retcode 0, which the client's listener reads as
    "open the clock page"; a listed id would show a hint naming that main instead. No exec keeps
    a per-main lock (`SET_IS_GAME_TIME_LOCKED_V2` is still unrecovered), so empty is the only
    answer the server can give today.
  - In-game: QST-217 (7719213 unlocking 3701), PRO-311 (the Paimon menu clock), both not run.
- [11-28-2026] (10:39:35) Review fixes to the 09:05:32 map layer entry, on the same branch; it is
  wrong in two places and superseded here. Every new or changed test was seen failing first.
  - Client recovery, the layers: a layer's unlocked flag is "the server's
    `unlock_map_layer_list` holds it, or the client's own per-scene default set does". The group
    apply (0x152914190) falls back to that set (0x152914620) for every layer the list leaves out,
    and the manager's init (0x14FCE3EE0, through 0x152913AA0) seeds the flags from it alone. The
    set is a scene-keyed client table (loader 0x15251DEC0, a list of layer ids per scene) that the
    7.2 data dump lacks. So the list only adds: leaving a layer out never hides a default one, and
    no default needs seeding. It also means a quest relock of a default layer cannot reach the
    client this way (open question below).
  - Client recovery, the groups: in a world scene a group shows only when listed in
    `unlock_map_layer_group_list`; there is no default. The client asks for one itself: every 2 s
    it finds the layer the avatar stands in (0x14FCE5810), and on a change sends
    `UnlockMapLayerGroupReq` (7.2 cmd 27899, the group at 2) when that layer's group is locked,
    then `EnterMapLayerReq`. It shows a non-zero retcode of `UnlockMapLayerGroupRsp` (5200)
    and nothing else; the group can only come back through a `MapLayerInfo`. 009 maps both (009
    Progress, same date).
  - Built: player-core's `MapLayers` holds the quest-unlocked layers and the asked-for groups
    (saved as `SceneProgressCompBin` `unlocked_map_layers` 6 and `unlocked_map_layer_groups` 7).
    `unlock_map_layer_group` and its handler keep a group the pack places in a scene (else
    `FAIL`); the handler answers retcode 0 and `MapLayersChanged` resends the list. A set or
    unlock that moves nothing writes nothing and raises nothing, so an empty `MapLayers` and none
    save, load and send alike. `map_layer_scenes` and the new `map_layer_group_scenes` now list
    every layer scene (the scene of each group row) always, the groups being the asked-for ones
    plus each unlocked layer's; world-scene sends every layer scene a `MapLayerInfo`, an empty
    one included, which equals the client's default.
  - Co-op: the info a guest's client keeps is the last world's, so the always-sent info fixes the
    stale host layers after a guest goes home. A guest's own change in another world (a quest
    exec or a group it walks into, kept on the guest) is treated as a scene unlock is: the owner's
    list carries only the owner's state, and the guest's client sees its change on its next
    return home. The guest's client asks again for that group on each layer change there.
  - Superseded from 09:05:32: "each replacing that scene's state" (layers add to the defaults,
    groups replace), "only once a layer was set, so an untouched save sends none" (every layer
    scene gets an info now) and "Not sent: `unlock_map_layer_group_list`" (sent).
  - In-game: QST-290 (7719213, layer 3701 and its group 37 shown; moved off QST-217), ACC-293
    (walking into a locked group, and a guest going home), PRO-312 (the two ids), none run.
- [11-28-2026] (11:03:28) On `feat/world-scene-climate-from-pack`: `FINISH_DAILY_DUNGEON` and
  `FINISH_WEEKLY_DUNGEON` read the dungeon row through 017's `ResourcePack::try_dungeon`, so a
  pack loaded without the dungeon tables counts nothing instead of panicking. Test
  `a_pack_without_dungeon_tables_counts_no_daily_or_weekly_finish` seen failing (the panic) first.
- [11-28-2026] (12:12:50) `feat/proto-v72-enter-map-layer`: the 7.2 client's `EnterMapLayerReq`
  (cmd 7526) is answered, so game no longer logs "no handler for" it at debug.
  - Client recovery: the 2 s layer check (0x14FCE5810) sends `EnterMapLayerReq` with the layer
    it found the avatar in (0 for none) on a layer change (behind a client flag not
    identified), after the group unlock check; the 10:39:35 entry's "then `EnterMapLayerReq`"
    holds for a locked group or not. The reply, `EnterMapLayerRsp` (8723, retcode 12), is
    registered by the client's map layer module, which accepts and drops it. 009 maps both
    (009 Progress, same date).
  - Official 3.4 has no map layer messages, so nothing keeps the layer: player-core's
    `on_enter_map_layer`, beside the group unlock handler, answers retcode 0 and writes nothing.
  - In-game: PRO-313 (walking between layers in The Chasm), not run.
- [11-28-2026] (12:38:14) The `quest ops for <player> passed 2000 in one drain` error (seen at
  17:25:13 UTC when a guest joined a host after `time shift +1d` and `time reset`) is a burst
  official 3.4 runs too, not a cycle and not the clock. Fixed by taking official's cap.
  - Seen: 65 of these errors in that day's log, 64 at a login (own world or co-op, with no time
    shift) and one after a console `quest` command, all ending on the same steps. Each login
    one is the `Login` hook's `daily::on_login` start: a quest commission held makes
    `accept_by_cond(DAILY_TASK_START)` queue one `Cond` accept per step with that cond, ascending,
    in one drain. The 7.2.0-wave55 pack has 2144 such steps (1757 official 3.4 rows, the rest
    inferred or seeded). One of the 2001 below 2501902 was already live or queued, which
    `accept_all` skips, so the drain queued 2143, ran 2000 refused accepts and dropped the last
    143 (2501902 on), which then never accept at that login. The rollbacks and time var accepts
    before it are drains of their own and stay small. The `daily reset ... after now` warning is
    QST-113's held refresh and plays no part.
  - Official 3.4: `PlayerDailyTaskComp`'s start calls `tryAcceptQuestByCond(DAILY_TASK_START)`
    whenever a quest task is held, which queues `acceptQuest` for every step of
    `findAcceptCondQuestSet` before any runs; `QuestOperator::process` counts ops per drain and
    asserts only past 1,000,000 (`0xF4240`). The 2000 cap is 058's agent pick, stricter than
    official.
  - Built (coordinator decision, same day): `DRAIN_CAP` is official's 1,000,000; past it the
    queue still clears and logs instead of asserting. The accepts are not pre-checked at push
    time instead: an accept earlier in the drain can make a later step's `STATE_EQUAL` cond
    hold, as official checks each one when it runs. Test (seen failing at 2000 first):
    `the_cap_holds_a_burst_of_2143_ops`; the runaway test now runs the full 1,000,000 ops in
    about 2 s.
  - In-game: QST-14 (time shift, reset and a guest join; no drain error), not run.
- [11-28-2026] (13:05:12) Drain cap review fixes.
  - A drain warns once at 10,000 ops (`DRAIN_WARN`, agent pick, about five times the largest
    real burst), so a cycle shows in the log long before the 1,000,000 cap ends it.
  - `parallel_steps_accepted_together_leave_the_drain_room_for_other_quests` passed with
    `accept_all`'s live-or-queued filter removed once the cap was 1,000,000; it now counts the
    ops of the fan's drain and bounds them at five a step (291 with the filter, 5194 without,
    seen failing with it removed).
  - The burst test is renamed to what it proves, `the_cap_holds_a_burst_of_2143_ops`.
  - QST-14's FAIL line is back (CAT-5, CAT-4 was taken by 080) and stays until the check passes.
- [11-28-2026] (17:00:00) QST-261 on `feat/world-ability-client-recovery`: no recovery is needed.
  `IS_DAYTIME` is a 3.4 cond, and official `checkCond` has no case for it, so its `default:` holds
  at any hour; the `Official` entry `is_daytime` already does that (080's audit, tests
  `is_daytime_holds_whatever_its_param` and
  `an_is_daytime_accept_cond_is_the_server_s_and_no_touchpoint`). A daytime window would be
  stricter than official, so the 7.2 client's hours were not looked for. The catalogue entry was
  stale and is now built, with an in-game check.
- [11-28-2026] (17:02:00) QST-39 on the same branch, static only: the per-avatar table may be in
  the pack after all. `AvatarExcelConfigData` carries `featureTagGroupID`, and
  `FeatureTagGroupExcelConfigData` lists each group's `tagIDs`: tag 1011 is in groups 10000005 and
  10000007 (the two travelers), 10000134, 10000135 and the 11000001 to 11000077 groups; tag 2201
  in 10000119 and 10000125. Two candidates for what the avatar conds read stay: that excel pair
  (045 reads the same pair for `ByHasFeatureTag`), or a config table keyed by avatar that the pack
  lacks, as the 11-22 entry found. The talk cond evaluator's cases 156 to 160
  (`PLAYER_HAVE_AVATAR` to `PLAYER_TEAM_NOT_CONTAINS_AVATAR`, in `0x1485F5340`, 10 KiB) were not
  decompiled in this batch. Static trace wanted: those five cases, and which table the lookup
  under param 1 walks. Nothing built.
- [11-29-2026] (12:35:00) QST-286 test run L29 on `fix/player-quest-content-conds-l29`, design.
  - L29-4: `PARENT_QUEST_STATE_EQUAL` (`content/quest.rs`, `Recovered`) is built from its
    `QUEST_STATE_EQUAL` sibling with `params[0]` a main and `params[1]` a `ParentQuestState` code
    (0 none, 1 finished, 2 failed, 3 canceled): `Set(1)` on the new
    `ContentEvent::ParentQuestState { main, state }`, which `emit_parent_state` queues as a main
    finishes, fails or is canceled (only steps naming that main are tried, as for quest states),
    and a refresh to 1 while the main's record holds the state. The 11-20 question stays open for
    one case only: a main with no record (never accepted, or failed and dropped) reads as no state,
    so `[main, 0]` against it never moves (60214 and 7700003, client recovery); a live record
    reads 0 and a finished one 1, which settles all 17 `[main, 1]` uses. The gate no longer
    blocks on the type, so 602 can start and stall at 60214 while 70102 was never accepted.
  - L29-5 needs no change: official 3.4's `refreshProgress` sets `NOT_UNLOCKED_RECIPE` to 1 while
    no listed recipe is learned, its `isParamMatch` never matches, and 3.4's 4001503 row (as the
    pack's `failCondComb`) is `LOGIC_OR`, so a player missing any of the three recipes fails
    4001503 at its start into 4001520, and 4001530 waits on the recipes. The check was wrong.
  - L29-8 needs no content change: `scene::enter_my_home_world` is right, but the teapot entry
    logs the player into the home world, whose login rollback (058) accepts the rewind step
    7165401 again unforced; with 7165404 unfinished after a forced accept the step left the book
    before the entry (the realm's `QuestListNotify` lacked it). Official 3.4 resets a target with
    no begin exec in place (3.4's 7165401 has none), so this is 058's kept begin exec deviation,
    not a content bug. The check now finishes 7165404 first.
  - Lead note, 400809 `TEAM_DEAD`: official `CommonMiscs::evaluateLogicComb` reads `LOGIC_NONE`
    as AND (its `default:`), as the 11-21 human answer has it, and 3.4 to 4.0 hold no row for
    400809, so its three contents stay ANDed. The comb is 079 "Quest accept data" (11-29 line).
  - Tests, against `todo!()` stubs: `parent_quest_state_equal_moves_on_its_main_reaching_the_state`,
    `parent_quest_state_equal_reads_a_live_or_finished_parent_and_never_an_absent_one`
    (`content/quest.rs`), `a_main_finishing_finishes_a_step_waiting_on_its_parent_state` and
    `a_step_on_an_already_finished_parent_finishes_as_it_starts` (`content.rs`, harness main 976
    in 76045's shape). In-game: QST-286's reworded checks for the three contents and `TEAM_DEAD`.
- [11-29-2026] (13:19:33) Review fixes on `fix/player-quest-content-conds-l29`, each new test seen
  failing first.
  - The 11-20 question is settled by official 3.4's `PlayerQuestComp::getQuestState`, which reads
    `QUEST_STATE_NONE` (0) for a quest with no record and for one whose parent has none, and
    `PARENT_QUEST_STATE_NONE` is 0 too (3.4 `ConfigQuestType`; the 7.2 `parent_quest_state` is a
    bare `uint32`). A main with no record (never accepted, or dropped by a fail, cancel or clear)
    now reads 0, so 60214's `[70102, 0]` and 7700003's `[77001..77004, 0]` move at the start and
    602 no longer stalls at 60214; the 17 `[main, 1]` uses are unchanged.
  - `ContentEvent::ParentQuestState` now also fires with state `None` as a main's record is made
    (`begin_parent`) and as it is removed (`remove_parent`, which every fail, cancel, GM clear and
    exec drop goes through), besides the finish, fail and cancel `emit_parent_state` queues.
    Official 3.4 raises only its finish, fail and cancel parent events, and has no content reading
    a main's state; the two extra points cover every change of what the content reads.
    `ParentQuestStateChanged` still fires only at official's three.
  - L29-8: the FAIL is 058's begin exec deviation (official resets 7165401 in place), not a wrong
    check; the CATALOGUE FAIL line and CHECKLIST say so, and the reworded check stays as the rerun.
  - Login hooks on every world entry match official: 3.4's `LoginHandler` runs `Player::login`
    for a transfer too (the `PlayerLoginRsp`'s `target_uid` and `target_home_owner_uid`), and it
    calls every component's `onLogin`, so `PlayerQuestComp::onLogin` -> `refreshQuestComp` ->
    `tryRollbackAllParentQuest` runs on a co-op join, a realm entry and the way back, as our
    `PlayerPhase::Login` hooks do. Nothing changed.
  - Tests: `a_step_on_state_0_of_a_never_accepted_main_finishes_as_it_starts` and
    `a_main_s_record_removed_moves_a_step_waiting_on_its_state_0` (`content.rs`, harness main 977
    in 60214's shape); `parent_quest_state_equal_reads_a_live_or_finished_parent_and_never_an_absent_one`
    is renamed `parent_quest_state_equal_reads_an_absent_main_as_state_0`, its absent case now
    `Some(1)`. The event on a made record has no test: an absent main already reads 0, so it moves
    nothing a test can see. In-game: QST-286's new state 0 check (60214).
- [11-30-2026] (02:27:27) The AES video key text goes to 7.2, test-first on
  `fix/quest-video-aes-key-clean` (task above): base `aes_key_text` on
  `GetParentQuestVideoKeyRsp` (5) and `ParentQuest` (14), mapped to 7.2 3 and 773, and 017's
  overlay row takes an optional `aesKey` (`079#parent-quest-video-keys`); a pack without it still
  loads. The six mains 7017, 7019, 7020, 7023, 7025 and 7031 need one. A main with only a video
  key sends empty AES text. QST-28 reworded to name both strings, PRO-85's 9768 check unticked
  for the new field. Tests seen failing first.
- [11-30-2026] (02:46:52) on `feat/proto-activity-commands`, PRO-165, test-first: every time var
  change (`init_time_var`, `clear_time_var`, a clock rewind) now also sends the parent's
  `FinishedParentQuestUpdateNotify`, since `ParentQuest.time_var_map` is the only 7.2 carrier of
  the map and the 7.2 client has no `QuestUpdateQuestTimeVarNotify` (058's design: time vars go
  out in the parent quest notifies). The official notify is still sent; the gate drops it for
  7.2. Whether the 7.2 client reads the map off a parent update is not recovered, so the in-game
  check on PRO-165 keeps `client recovery`. Test
  `a_time_var_change_also_sends_its_parent_carrying_the_map`, seen failing first.
- [11-30-2026] (02:36:46) Build-first sprint, QST-77 part 1 on `feat/quest-post34-execs-triggers`,
  built on assumed readings (each new test seen failing on a `todo!()` stub first):
  - `SET_IS_GAME_TIME_LOCKED_V2` runs the 3.4 `SET_IS_GAME_TIME_LOCKED` (reading (a) of 11-28
    07:50:38: prop 10008 and the world clock, nothing per main, the locked list left empty).
    `UNLOCK_AVATAR_TEAM_V2` runs the 3.4 `UNLOCK_AVATAR_TEAM` (reading (a), any quest lock).
  - `LOCK_AVATAR_TEAM_V2`, `GRANT_TRIAL_AVATAR_AND_LOCK_TEAM_V2` and
    `GRANT_TRIAL_AVATAR_BATCH_AND_LOCK_TEAM_V2` skip `params[0]` (1 or 2 in the 7.2 data, its role
    unread) and read the rest as their 3.4 siblings (`["1", "10000025", "10000080"]`,
    `["1", "64", "1"]`, `["1", "69,70", "0"]`); an error names the param's real index.
  - `SET_IS_DIVEABLE` (7466801, `["1"]`) sets `IS_DIVEABLE` (10048) the `SET_IS_FLYABLE` way.
  - All seven are `Recovered`, `Needs::Core`. Tests: `the_v2_game_time_lock_is_the_3_4_lock`,
    `set_is_diveable_sets_the_dive_prop` (`exec/player.rs`),
    `unlock_avatar_team_v2_releases_a_3_4_lock`,
    `lock_avatar_team_v2_locks_the_avatars_after_its_first_param`,
    `grant_trial_avatar_and_lock_team_v2_reads_the_trial_after_its_first_param`,
    `the_v2_batch_grant_reads_its_list_after_its_first_param` (`exec/trial.rs`). In-game under
    QST-77, not run.
- [11-30-2026] (02:40:41) Build-first sprint, QST-76 on `feat/quest-post34-execs-triggers`: the
  three mirror team execs, built on assumed readings in a new `exec/mirror.rs` (each new test seen
  failing on a `todo!()` stub first). The readings of 11-22 stay open; these are the ones built.
  - `LOCK_MIRROR_AVATAR_TEAM`: `params[0]` split on `;`, each piece a `,` list of
    `TrialAvatarExcelConfigData` ids. The lent list is the first naming an owned avatar that no
    other list names (the traveler pairs 10031/10032, 10527/10528 and 10060/10061), else the
    first. Its trials are granted and locked as `GRANT_TRIAL_AVATAR_BATCH_AND_LOCK_TEAM` (compare
    mode, one refused grant taking the others back). `0` lends nothing and locks the team as it
    stands. The trailing numbers stay unread. An earlier loan is released first.
  - `UNLOCK_MIRROR_AVATAR_TEAM` and `UNLOCK_DUNGEON_MIRROR_AVATAR_TEAM` (the latter reading its
    dungeon id, unchecked): the "any held team" reading, as the 3.4 `UNLOCK_AVATAR_TEAM`
    whichever main locked. The held loan's trials leave with their `AvatarDelNotify` and the lock
    is released; with no loan nothing changes, so a 3.4 quest lock is left alone and the 833
    fail-exec uses with nothing lent stay no-ops.
  - `MirrorTeamLoan` is unsaved, as the quest lock: a relog ends the lock, and the trials go by
    the usual `clear_ended_trials` rule. The client sees trial avatars, not 922's mirror avatars
    (`copy_from_avatar_type`); whether it needs those is client recovery.
  - Tests in `exec/mirror.rs`: `the_mirror_lock_lends_the_listed_trials_until_the_unlock`,
    `a_zero_mirror_lock_locks_the_team_as_it_stands`, `the_mirror_unlock_leaves_a_3_4_lock_alone`,
    `the_dungeon_mirror_unlock_reads_its_dungeon_then_releases_the_team`,
    `a_bad_mirror_list_lends_nothing`,
    `the_list_naming_an_owned_avatar_no_other_list_names_is_picked`. In-game under QST-76, not
    run.
- [11-30-2026] (02:54:30) Build-first sprint, QST-221 and the vehicle part of QST-77 on
  `feat/quest-post34-execs-triggers`, built on assumed readings (each new test seen failing on a
  `todo!()` stub first). None of these is in 3.4; the readings fit the 7.2 params:
  - `ENTER_VEHICLE` (`["45004101", "3", "[3_352000004:734.661,...]"]` or a dummy point name such as
    `Q7508301`): `params[0]` the vehicle gadget, `params[1]` the scene, `params[2]` the point read
    as the talk `TRANS_SCENE_DUMMY_POINT` reads its own (now `exec.rs`'s `scene_point`, moved
    there in a `refactor:` commit). The seam (`quest_vehicle.rs`) summons the player's vehicle
    there through world-gadget's `create_player_vehicle` (an older one of the gadget dies) and
    seats the player in slot 0 when they stand in that scene. Own world only, as the talk
    transfer; a guest's exec is refused.
  - `CREATE_VEHICLE` (2 uses, `["45001001", "3", "Q201002_Skiff"]`): the same with nobody seated.
  - `EXIT_VEHICLE` (67 uses: `["0"]`, `[]` or a vehicle gadget): the player gets off the ridden
    vehicle when its gadget matches, any for `0` or nothing.
  - `CLEAR_VEHICLE` (28 uses, `["20321", "45007001"]`): the player's vehicles of that gadget in
    that scene die, through world-gadget's new `clear_owned_vehicles`, with `ATTACK_BY_RECYCLE`
    as the 3.4 `Scene::clearVehicleByUidAndConfigid` (its one 3.4 caller, the Lantern Rite
    vehicle recycle, passes it; Progress 11-30 03:52:10).
  - `CLEAR_FEATURE_TAG_VEHICLE` stays unbuilt: its `FeatureTagExcelConfigData` tags (30010
    `NATSAURUSDRAGON`, 30012 `HOOKWALKER`, 30015 `SHAMANSAURUS`, 30019 `PAINT_SEELIE`) name the
    7.x feature tag forms, which no plan builds.
  - Tests: player-quest `enter_vehicle_summons_at_a_placed_or_named_point_with_the_player_driving`,
    `a_vehicle_exec_with_a_bad_point_or_outside_the_own_world_asks_for_nothing`,
    `exit_vehicle_names_its_gadget_and_zero_or_nothing_means_any`,
    `clear_vehicle_names_the_scene_then_the_gadget`; world-gadget
    `clearing_kills_only_the_owners_vehicles_of_that_gadget`. The seam's executors are wiring,
    checked in-game (QST-221, QST-77), not run.
- [11-30-2026] (03:07:24) Build-first sprint, QST-77: `SHOW_MAP_LAYER_GROUP` (2 uses, `["33104"]`
  and `["33001"]`, `MapLayerGroupExcelConfigData` ids) built on an assumed reading: the group
  opens as the client's `UnlockMapLayerGroupReq` opens it (player-core's
  `unlock_map_layer_group`, an unknown group `FAIL`). Test `show_map_layer_group_opens_a_known_group`
  seen failing on a `todo!()` stub first. In-game under QST-77, not run.
- [11-30-2026] (03:52:10) Build-first sprint, review fixes for QST-76, QST-77, QST-102 and QST-221
  on `feat/quest-post34-execs-triggers` (each behaviour change's test seen failing first). The
  coordinator's decisions, each built on an assumed reading:
  - Built on an assumed reading: `MirrorTeamLoan` stores the main that lent it, and the loan ends
    when that main finishes, fails or is cancelled (`end_loan_of_ended_main`, run from
    `clear_ended_trials` after each quest op drain). 75106 (7510605 `['0','0','0','3']`, its last
    step), 76089 (7608939 `['0','0','1','1']`) and 76173 (7617302 `['189','2','3']`, unlocked only
    by 7617303's fail exec) lock and never unlock on success, so a loan outliving its main locked
    the team until relog. This is also the 3.4 `ParentQuest::setIsLockTeam` gap above, closed
    for the mirror loan only.
  - Built on an assumed reading: at `Login` the trial avatars a mirror loan lent (the granting
    step holds a `LOCK_MIRROR_AVATAR_TEAM` naming the trial) are removed silently with the loan
    (`clear_loan_on_login`), so 6016's relock after a relog (601623 lends 187 and 188, 601625
    names them again) is not refused as taken.
  - Built on an assumed reading: `UNLOCK_MIRROR_AVATAR_TEAM` releases only the loan its own main
    lent. `UNLOCK_DUNGEON_MIRROR_AVATAR_TEAM` does the same, so it does nothing in its 7.2 mains:
    all 27 rows sit in 7005 to 7029 and 40250 to 40251, which lend nothing, and name
    `DUNGEON_BIGWORLD_MIRROR` dungeons (1322, 1345, 1347, 1349) or plot and summon dungeons. It
    belongs to the mirror dungeon's team, which no plan builds.
  - A `0` lock releases the held loan before reading the team, so it never locks a lent avatar.
  - Built on an assumed reading: `NOTIFY_GROUP_LUA_TALK_FINISH` reads `params[0]` as a `,` list
    (7612726: `"610203002,610203087,610203102"`); a group with no scene script or out of reach is
    skipped with a debug log and the talk succeeds. 13 of the 55 talk rows name a group in no
    pack script, which used to fail the talk and stall 75230, 76081 and 76127 (060 Progress
    11-30).
  - Built on an assumed reading: `CLEAR_VEHICLE` kills with the new `HpReason::AttackByRecycle`
    (19), as the 3.4 `clearVehicleByUidAndConfigid`.
  - Built on an assumed reading: `ENTER_VEHICLE` seats the player only within the enter distance
    (`CONST_VALUE_VEHICLE_CONFIG` slot 0, read by the seam; official `enterVehicle` refuses past
    `getEnterVehicleMaxDistance`), else leaves them on foot. The vehicle stands either way, as
    official leaves it.
  - Built on an assumed reading: a quest-summoned vehicle is marked `QuestVehicle` and kept out
    of the owner's save, since 13 of the 20 summoning 7.2 mains never clear what they summon
    (75000, 75033, 75063, 75070, 75151, 75209, 75210, 75214, 75285, 75017, 2010, 73025, and 15040,
    15047, 15048 and 75083 clear only through the unbuilt `CLEAR_FEATURE_TAG_VEHICLE`). A clear
    also forgets the saved vehicles of that gadget in that scene, so one run while the scene is
    not spawned still takes. The 3.4 analog saves every owner vehicle; there a quest never
    summoned one.
  - `EXIT_VEHICLE` and `CLEAR_VEHICLE` now run only in the player's own world, as `ENTER_VEHICLE`
    and `CREATE_VEHICLE`; the seam checks it too.
  - Tests: player-quest `the_mirror_unlocks_release_only_a_loan_their_own_main_lent` (replacing
    `the_dungeon_mirror_unlock_reads_its_dungeon_then_releases_the_team`),
    `a_mirror_loan_ends_with_the_main_that_lent_it`,
    `a_relog_takes_back_what_a_mirror_loan_lent_so_it_can_lend_it_again`,
    `a_zero_mirror_lock_over_a_loan_that_was_the_whole_team_locks_nothing`,
    `exit_and_clear_vehicle_outside_the_own_world_ask_for_nothing`,
    `notify_group_lua_talk_finish_tells_each_listed_group_the_talk_finished`,
    `notify_group_lua_talk_finish_skips_a_group_with_no_scene_or_out_of_reach`; world-gadget
    `clearing_recycles_only_the_owners_vehicles_of_that_gadget` (renamed from
    `clearing_kills_only_the_owners_vehicles_of_that_gadget`),
    `a_quest_vehicle_stays_out_of_the_owners_save`,
    `clearing_forgets_the_owners_saved_vehicles_of_that_gadget`; game
    `a_driver_past_the_enter_distance_is_not_seated`. In-game under QST-76, QST-77, QST-102 and
    QST-221, not run.
- [11-30-2026] (03:02:35) Build-first sprint on `feat/quest-post34-conds-objectives` (QST-39,
  QST-40, QST-58, QST-260, QST-59), design and build.
  - QST-39: two more conds the 11-27 client pass recovered, each `Recovered`, `Needs::Core`:
    `WORLD_LEVEL_REACH` (`cond/player.rs`, `PLAYER_WORLD_LEVEL_LIMIT` at least `params[0]`, a
    missing param false), whose accept checks ride player-core's `PropChanged` on
    `WorldLevelLimit`, as player-watcher's do; `PACK_HAVE_ANY_ITEM`
    (`cond/items.rs`), which never holds, as the client's default case. No accept row names
    either, so no in-game check. Still unbuilt: the avatar kinds (the feature tag table),
    `PACK_HAVE_ITEM_WITH_ID` (not the bag) and the vehicle, gadget, story and activity kinds.
  - QST-260: `ENTER_ROGUE_DUNGEON` (`content/activity.rs`, `Official`,
    `Needs::Plugin(ACTIVITY)`) adds 1 on `QuestTrigger::EnterRogueDungeon { stage_id }` when
    `stage_id` is `params[0]`, as official `onEnterRogueDungonEvent` and `isParamMatch`; official's
    `isRoguelikeDungeon` check on the dungeon is implied, since only the roguelike dungeon
    runtime raises the event. Nothing raises it on main yet (FEA-283), so mains 40020 to 40022
    stall at those steps instead of being blocked by the gate.
  - QST-58: no code; the three contents were built, the poetry events' producers are FEA-358's.
  - QST-40: no code; the comb columns of `Server/QuestAccept.json` already fill a `LOGIC_NONE`
    list. The 7.2.0-wave63 pack mixes `PRESENT_AT_SPECIFIC_SCENE` or `ITEM_NUM_*` with other
    contents in 112 finish and 17 fail lists, none with a comb; 3.4 data has 9 of those steps
    with other contents and no comb, and the data holds none of their combs yet (079).
  - QST-59: nothing new built. The 22 types left each wait on a system main lacks (scenery
    state, the Abyss war, quest pot cooking, the saurian feature tag vehicles, exhibitions,
    widgets) or on an unrecovered meaning, as the 11-27 design lists; the sprint's guess rule
    does not reach a type with no producer.
  - Tests: one per new cond and the content, plus the content table's plugin test; each was seen
    failing on a `todo!()` stub first.
- [11-30-2026] (03:40:00) Review fixes on `feat/quest-post34-conds-objectives`. QST-39:
  `WORLD_LEVEL_REACH` re-checks on `PropChanged { prop: WorldLevelLimit }`, so a console prop
  set reaches it too (`WorldLevelChanged` missed it). `PACK_HAVE_ANY_ITEM` was an unknown cond
  that held; it now never holds, so the static chain checker reads a talk with that begin cond as
  one that never begins. No accept row names either. Test seen failing first.
- [11-30-2026] (12:15:34) Build-first sprint, the rest of QST-77 and QST-222 on
  `feat/player-quest-post34-execs-rest`, design. Each post-3.4 exec below is built on an assumed
  reading (none is in 3.4, the 7.2 client runs no quest exec); each is `Recovered`, `Needs::Core`.
  The base protocol has no message for any of their states (`QuestSceneryInfoUpdateNotify` and
  the rest have no command here), so nothing is sent: each in-game check stays blocked on client
  recovery as well as on 079 "Post-3.4 quest, talk and watcher server types".
  - `ExecState` (new `exec_state.rs`, save part `player-quest/exec-state`): the player state these
    execs write that no system on main owns: sceneries, the Abyss war maps, unlocked events items,
    scene vars, the holy soil run and its map regions, weapon modes, finished anecdotes, the bored
    play switch and the held dungeon execs.
  - `ACTIVATE_SCENERY` (`["10100102"]`, a `QuestSubSceneryExcelConfigData` id): its primary
    scenery (the id over 100, 101001, as the table pairs them) runs that sub scenery, state
    `RUNNING` (2 of the client's `QuestSceneryState`). The sub scenery's group suites are not
    refreshed: the table's columns are unnamed.
  - The Abyss war (`exec/abyss_war.rs`): `SET_ABYSS_WAR_LEVEL_STATE` (a `,` list of
    `QuestAbyssWarLevelExcelConfigData` levels, then a state), `SET_ABYSS_WAR_LIMIT_REGION_STATE`
    (a region, then a state), `ADD_ABYSS_WAR_ACCOUNT_DATA` (an account key, then `"low,high"`: a
    draw between both, ends included, added to the key; `"18,18"` adds 18) and
    `CLEAR_ABYSS_WAR_DATA` (all three maps emptied; no 7.2 row).
  - Holy soil (`exec/holy_soil.rs`): `BEGIN_HOLY_SOIL` and `FINISH_HOLY_SOIL` switch the run on and
    off, `ENABLE_HOLY_SOIL_MAP_REGION` and `DISABLE_HOLY_SOIL_MAP_REGION` add and drop a
    `HolySoilMapRegionExcelConfigData` region.
  - Scene execs (`exec/scene.rs`): `SET_SCENE_VAR` (`["3", "Scenevar_GZJR", "0"]`, a scene, a
    name, a signed value); `ACTIVATE_PERSISTENT_DUNGEON_SCENE` checks its scene is a persistent
    dungeon scene and changes nothing (world-dungeon keeps one's state from the first entry);
    `CLEAR_PERSISTENT_DUNGEON_SCENE` asks the world to drop the owner's stored state of that scene,
    as official `PlayerSceneComp::resetPlayerPersistentDungeonByMuip`, own world only, a live
    instance not stored again; `DEL_SCENE_TEMP_RES` and
    `INHERIT_FINISHED_PARENT_QUEST_SCENE_TEMP_RESOURCE` read their scene and do nothing, since
    nothing on this server makes a scene temp resource (agent pick, the `UNLOCK_AVATAR_TEAM`
    precedent of 11-20).
  - Held dungeon execs (`exec/deferred.rs`): the five `DEFERRED_DUNGEON_*` execs read a dungeon
    then the params of `REFRESH_GROUP_SUITE`, `MODIFY_WEATHER_AREA` (a third number unread),
    `NOTIFY_GROUP_LUA`, `ADD_SCENE_TAG` or `DEL_SCENE_TAG`; `MODIFY_DUNGEON_EXIT_POINT`
    (`["1314", "3", "2061"]`) reads a dungeon, a scene and a scene point. Each runs at once while
    the player is in that dungeon, else is held (saved) and runs when the player next enters it
    (`QuestTrigger::EnterDungeon`), in hold order. The exit point asks the world to make that
    point (its `tranPos` when set) the player's way out of the dungeon (world-dungeon's
    `ReturnPoint`).
  - The rest: `UNLOCK_EVENTS_ITEM` (`["4001", "10107"]`, an event and an entry) adds the pair;
    `CHANGE_CURRENT_AVATAR` (no 7.2 row) reads an avatar id and asks the world to make that team
    member current, as `ChangeAvatarReq`; `CLEAR_QUEST_CHECK_DATA` (no 7.2 row) does nothing, as
    nothing stores quest check data; `OPEN_BORED` sets the bored play switch, official
    `PlayerBoredComp::open(true)`, saved as official `PlayerBoredCompBin.is_open` (the bored play
    itself, its events and monsters, stays unbuilt with no plan).
  - Not built, no reading the data fixes and outside this task's triage: `BEGIN_ABYSS_WAR`,
    `FINISH_ABYSS_WAR_ACCOUNT_PERFORMANCE`, `SET_ABYSS_WAR_MIST_AREA`,
    `CLEAR_TEMPORARY_EVENTS_ITEM` (no row, no table marks an entry temporary), the
    `ACTIVE_DAMSELETTE_*`, `TPS_*`, `WORKER_NOTEBOOK`, `PLAYER_TRAIN`, `ALCHEMY_SIM`, costume,
    aquarium, scene MP, limit region, room scene, dungeon trial and dungeon mirror lock execs,
    `UNIQUE_RANDOM_QUEST_VAR`, `CLEAR_INFERENCE_PAGE_DATA` and `CLEAR_FEATURE_TAG_VEHICLE`.
  - Tests per exec: the state each writes, its bad params, the held execs' order and replay, the
    save round trip; world-dungeon's scene reset and exit point. The seam executors are wiring,
    checked in-game (QST-77, QST-222), not run.
- [11-30-2026] (12:34:26) Built as designed at 12:15:34 on `feat/player-quest-post34-execs-rest`
  (QST-77, QST-102, QST-222). Every new exec and talk exec test, and world-dungeon's
  `set_exit_point` and `reset_scene` tests, were seen failing on `todo!()` stubs first; the
  `ExecState` save round trip was written with its code. Against the design: a held dungeon exec
  reads only its dungeon when held, the rest when it runs, its errors naming the exec's own
  param index; `ADD_ABYSS_WAR_ACCOUNT_DATA`'s four-param form (`["1002", "1", "150,150",
  "-300,-200"]`, 3 rows) draws from `params[2]` on a flag of 1, else from `params[3]`, both
  ends included; `OPEN_BORED` (code 13, official 3.4's; the 7.2 client has no such name) joins
  the exec enum. Seam executors (wiring, in-game only): `ChangeCurrentAvatar` in
  `seam/quest_exec.rs` through player-core's `change_avatar`; `ResetPersistentDungeon` (own
  world only) and `SetDungeonExitPoint` in `seam/dungeon.rs`. In-game under QST-77 and QST-102,
  not run; `OPEN_BORED` has no client effect to check.
- [11-30-2026] (13:20:21) Review fixes on `feat/player-quest-post34-execs-rest` (QST-77,
  QST-102), design then build. None of these execs is in 3.4, so each stays an assumed reading.
  - `CHANGE_CURRENT_AVATAR`: the seam runs `ChangeAvatarReq`'s checks (`team.rs`'s
    `change_on_field_avatar`): refused during a transfer, and the avatar must be on the field, so
    a co-op member off the field is never made current.
  - Held dungeon execs run, held or at once, only in the player's own world, else stay held. The
    dungeon must be a `DungeonExcelConfigData` row when held. A step that finishes again holds an
    equal exec (quest, kind, params and quest state) once. A rollback's removal of a step drops
    its held execs; a parent's end keeps them, since a step's main usually ends before its dungeon
    is entered. Each keeps its quest's state at hold time, and a held `NOTIFY_GROUP_LUA` tells
    that state's event. One saved without params fails and is counted like any exec failure.
  - `DEFERRED_DUNGEON_MODIFY_WEATHER_AREA`: official 3.4's `MODIFY_WEATHER_AREA` reaches only world
    and room scenes (`getPersonalScene`), but every official scene has weather areas
    (`ScriptLib::SetWeatherAreaState` changes a dungeon's). The deferred exec asks for the new
    `SetDungeonWeatherArea`, an area of the dungeon scene the player stands in. Since 01-02-2027 the
    3.4 exec reaches that scene too, as 7.3 steps use it there. A dungeon's areas live with its instance; a persistent dungeon stores none.
  - `CLEAR_PERSISTENT_DUNGEON_SCENE`, as official `resetPlayerPersistentDungeonByMuip`: the owner's
    world state of the scene (scene tags, weather areas, location) goes too, its entry kept so the
    scene's tags stay reachable, and the owner inside a live instance is quit (`QuitReason::Reset`,
    official `DUNGEON_QUIT_REASON_MUIP`). Official's group bins are the stored dungeon's groups,
    which go with it; the dead set is cleared at every create. The reset mark is now
    `DungeonScene::mark_reset`, so an in-place restart or a new instance on a kept scene entity
    is stored again.
  - `MODIFY_DUNGEON_EXIT_POINT`: the new exit is also where a logout in the run comes back.
  - `UNLOCK_EVENTS_ITEM` (quest and talk): `params[1]` is a `,` list of entries
    (`["4004", "10106,10102"]`, 400601), each unlocked.
  - Holy soil map regions: `HolySoilMapRegionExcelConfigData`'s scrambled `BIKLFCLIHDP` read as
    the region's starting state (1002 carries it, and the data disables 1002 before it ever
    enables it). `ExecState` keeps a region's state only where it differs; an unknown region is
    refused.
  - `ADD_ABYSS_WAR_ACCOUNT_DATA`'s four-param form is not built: its second param is `1` on every
    row of that form, so a flag reading leaves the other range dead. It is logged and skipped
    until 079 settles what picks the range.
  - `ACTIVATE_SCENERY`: the id must be a `QuestSubSceneryExcelConfigData` row (resources'
    `SubSceneryRow`, the scrambled id and primary columns) and the primary comes from the row.
    Record only: the row's `group,suite;...` column is not applied, as nothing says whether it is
    a refresh or the suites a group loads with, nor which scene holds 201085018; client recovery
    (the 7.2 client's handling of a sub scenery).
  - The talk execs `UNLOCK_EVENTS_ITEM`, `CHANGE_WEAPON_MODE` and `FINISH_ANECDOTE` log and skip
    a bad row instead of failing the talk, as nothing reads what they record; QST-102 goes back to
    unbuilt with a partial line.
  - Tests: player-quest's new and changed tests (held execs, holy soil, events items, scenery,
    account add, talk skips) were seen failing first; world-dungeon's were written before the code
    but first run against it. Seam executors (`change_on_field_avatar`, `SetDungeonWeatherArea`)
    are wiring, checked in-game under QST-77, not run.
- [11-30-2026] (15:49:02) QST-59 on `feat/player-quest-post34-contents`, build-first sprint, design
  and build. None of these contents is in 3.4 and the 7.2 client runs none of them, so each is an
  assumed reading, `Recovered` in the table like the execs it pairs with (11-30 12:15:34).
  - On `ExecState` (`content/records.rs`), refreshed at start and login and moved by the new
    `ContentEvent::ExecState`, which `ACTIVATE_SCENERY`, the Abyss war level, region and clear
    execs and `UNLOCK_EVENTS_ITEM` (quest and talk) queue; each sets 1 while it holds, as
    `QUEST_GLOBAL_VAR_EQUAL`: `SCENERY_STATE_EQUAL` (`[101001, 0]`, the client's
    `QuestSceneryState` code in `param_str`; a primary never activated reads `NONE`),
    `ABYSS_WAR_LEVEL_STATE_EQUAL` and `ABYSS_WAR_LIMIT_REIGON_STATE_EQUAL` (`[id, state]`, unset
    reads 0) and `EVENTS_ITEM_STATUS` (`[event, status]` and a `,` entry list: every listed entry
    unlocked for 1, none for 0; 400625's three entries come from three talks, so all of them).
    Every one of the 36 Abyss war contents (on 32 steps) waits on state 3, which no exec writes to
    a level or region a content reads (the execs write 1, 2 and 4, and 3 only to levels 130, 131,
    133, 134, 136, 137 and 201): the Abyss war play sets it, so they wait on that.
  - `QUEST_CHECK_EQUAL` (`[1005, 1]`): nothing records a check result (the 7.2 request is not on
    main), so a check reads 0, as a quest with no record reads state 0; refresh only. 19182's
    hidden 1918220 to 1918224 then fail beside their `QUEST_STATE_EQUAL` (the main path's stall
    on the check talks, and the gate that follows, in the 11-30 16:35:50 entry).
  - `UNLOCK_ANY_TRANS_POINT` (`[3, 0]` and a point list): how many listed points of the scene are
    unlocked, refreshed and reset on each listed unlock; with the 7.2 count of 0 one point does,
    so 7509702 and 7509703 still finish together (the count the export dropped, 11-27).
  - `GCG_GUIDE_PROGRESS` (`[1, 0]`, count 1 to 4), needing feature-gcg: a won level sets the place
    it holds in its `GCGGameGroupExcelConfigData` group (resources' new optional `game_groups`;
    group 1 is 30101, 30102, 30104, 30105, the four levels 3.4's 7066505 played). 3.4 finished
    7066505 on a win of 30105, which sets 4 here too.
  - `PLACE_OCCUPIED` and `PLACE_NOT_OCCUPIED` (`param_str` a place): refresh only, taken while a
    step the place lists in `QuestPlaceConfigData` (resources' new optional `places`) runs. 37210985, the
    only place 7.2 contents name, lists none, so 7728001 to 7728201 pass and 7728002 to 7728202
    never fail on it.
  - On new `QuestTrigger`s nothing raises yet: `AVATAR_CAPTURE_ANIMAL` (`"10000130;28021403"`,
    `AvatarCaptureAnimal`, Add 1), `FINISH_ANY_FOOD_COOK` (`[group, config]` of the pot, any dish
    or one the `param_str` lists, `FoodCooked`, Add 1, needing feature-craft; 7605906 fails on the
    unlisted 108895), `MISC_RENAME_COMPLETE` (`[2, 0]`, `MiscRenamed`), `SHOP_SELL_OUT` (`[1103,
    1]`, a `ShopGoodsExcelConfigData` shop type, `ShopSoldOut`) and the `ACHIEVEMENT_*` pair
    (`AchievementStatus` with the wire `Achievement.Status`: `ISACHIEVED` reads 2 and 3 as
    achieved, `STATE_EQUAL` compares the code). Each is event only. Producers, outside this
    crate: an avatar's own catch, the pot a 7.2 `PlayerCookReq` cooks at (its pot fields since
    12-01-2026, 068), the misc rename request, the shop's buy and the achievement watcher (seam
    follow-ups).
  - Not built: `TIME_VAR_PASS_REFRESH_POLICY` and the `*_FEATURE_TAG_VEHICLE` pair (client
    recovery, as 11-27), `EXHIBITION_ACCUMULATE_GT_EQ`, `CALL_PLAYER_TRAIN_IN_RANGE` and
    `SPECIFIC_WIDGET_ATTACHED` (outside the triage; no system on main to read).
  - Tests: one per content in its file, and `unlocking_the_last_listed_events_item_finishes_the_step_waiting_on_them`
    (harness main 979, 400625's shape) for the exec event; each was seen failing on a `todo!()`
    stub first. Resources' `GcgGameGroupRow` real-pack test and `QuestPlaceRow` read test were
    written with their rows. In-game checks under QST-59, not run; 079 "Post-3.4 quest, talk and
    watcher server types" has the line on what settles these readings.
- [11-30-2026] (16:35:50) QST-59 review fixes on `feat/player-quest-post34-contents`. The 11-30
  15:49:02 contents had opened their mains at accept though nothing moved them; each now either
  has its producer or keeps its mains refused (`gate.rs`, `UNBUILT_*` in `handler.rs`).
  - Wired: `SHOP_SELL_OUT` needs feature-shop, whose `apply_buy` emits `ShopSoldOut` when the buy
    leaves every goods row of the shop type at its buy limit (`is_sold_out`, the goods view's
    remaining count, visibility not read); the `ACHIEVEMENT_*` pair needs feature-achievement,
    whose finish and reward claim emit `AchievementMoved`. The game seam raises both triggers and
    installs the `shop_sold_out` and `achievement_status` reads. All three now refresh at start
    and login from those reads, as official refreshes its state contents (`QUEST_STATE_EQUAL`,
    `CITY_LEVEL_UP`): an achievement with no entry reads `UNFINISHED` (1), so 80402
    (`ACHIEVEMENT_STATE_EQUAL` 81233 1) finishes at its start under the wire-code reading unless
    81230 was achieved first.
  - Refused at accept, by a `Needs::Plugin` name no plugin carries: `AVATAR_CAPTURE_ANIMAL`
    (76189 to 76191: Linnea's own catch is not built), `FINISH_ANY_FOOD_COOK` (76033, 76059: the
    7.2 cook request's pot fields are not recovered), `MISC_RENAME_COMPLETE` (75000: the 7.2
    request is not recovered), both `ABYSS_WAR_*_STATE_EQUAL` (5011 to 5013: nothing writes state 3
    to a content's level or region) and `QUEST_CHECK_EQUAL` (19182, below).
  - 19182: 3.4 has no quest check. 1918215 to 1918219 finish on talks such as 1918238 and 1918239,
    whose begin conds are `QUEST_COND_QUEST_CHECK_RESULT` 1005 0 and 1005 1. The 7.2 client runs
    the check itself (`ActorUtils.ActiveQuestCheck`, Genshin-Reverse 7.1 metadata) and reads the
    result back through `ActorUtils.QuestCheckResult`, a record the server keeps; no request or
    notify for it is in the base or 7.2 protocol. If the client offers neither talk without a
    result, the main stalls at 1918214, so it stays refused until the check request and its
    result are recovered from the client.
  - `SCENERY_STATE_EQUAL`: a main with a step failing on `RUNNING` (2) is refused (only 71139:
    7113902 to 7113906). `ACTIVATE_SCENERY` in 40223 and 40224 sets primary 101001 running and
    nothing here moves it on, so on an account past those steps each step would fail at its
    start and the rewind at login would loop. 7113908's fail on `PAUSING` or `FINISH` shows
    official moves it on later; what does is server data (079 "Post-3.4 quest, talk and watcher
    server types", 11-30 line). Steps finishing on `RUNNING` (40244 to 40246) and failing on
    `PAUSING` stay open.
  - Resources: `QuestPlaceConfigData` is read as optional, so a pack without it loads with no
    places; the minimal fixture drops its copy.
  - Tests: `a_wired_post_3_4_content_opens_with_its_plugin_and_an_unwired_one_never_does` (written
    with the table change, so not seen failing), and on `todo!()` stubs first
    `a_step_failing_on_a_running_scenery_refuses_its_main_and_one_on_another_state_does_not`,
    `the_achievement_and_sell_out_contents_refresh_to_what_the_world_reads_now`, feature-shop
    `a_shop_sells_out_once_every_goods_of_it_is_at_its_limit` and feature-achievement
    `the_status_code_reads_unfinished_finished_and_taken_and_none_off_the_pack`; on a real pack
    `a_main_waiting_on_an_unbuilt_producer_stays_refused_with_every_plugin_loaded`. The seam glue
    is wiring, checked in-game under QST-59, not run.
- [11-30-2026] QST-39 avatar kinds on `feat/client-recovery-gameplay-readers`, build-first sprint,
  design. Built on a documented guess: the 7.2 client's cases 156 to 160 were not readable in this
  pass, so their meaning is read from the 7.2 data.
  - The 7.2.0 pack's 328 uses (talk begin conds, none in an accept row) give the params:
    `params[0]` an avatar id (`10000119`) or 0, `params[1]` a feature tag (1011, 2201 to 2204) or
    0, `params[2]` 0 or 1, `params[3]` 0 or empty. Every tag in use sits in the
    `FeatureTagGroupExcelConfigData` group of exactly the avatars a reader expects (2201: 10000119
    and 10000125; 1011: the two travelers 10000005 and 10000007, 10000134 and 10000135, and
    11000134 and 11000135 standing in for those two), read through the avatar row's
    `featureTagGroupID`, as `ByHasFeatureTag` reads it (045). So the excel pair is the
    11-28 entry's per-avatar table, and no config table the pack lacks is needed.
  - `AvatarCond` (`cond/player.rs`): `params[0]` wins when non-zero, else the tag; both 0 or
    missing never holds. Guess: `params[2]` 1 lets a trial avatar count, 0 counts only the
    player's own (mirrors included); `params[3]` is not read.
  - `PLAYER_HAVE_AVATAR` reads the formal avatars and the granted trials; `PLAYER_CURRENT_AVATAR`
    and `_NOT_AVATAR` the current avatar (none: both false); `PLAYER_TEAM_CONTAINS_AVATAR` and
    `_NOT_CONTAINS_AVATAR` the team on the field (no team: both false). Each is `Recovered`,
    `Needs::Core`. No accept row names one, so no team, avatar or trial change re-runs accept
    checks for them (agent pick, none needed by the data).
  - Tests per cond and for the param read and tag match; the real-pack talk test gains nothing,
    since a fresh player's answers depend on the team.
  - Built as designed; every new test was seen failing on a `todo!()` stub first. The in-game
    check under QST-39 waits for an accept row naming one of the kinds and keeps the client
    recovery blocker on the trial flag and the tag table.
- [12-01-2026] (01:12:04) `ENTER_ROGUE_DUNGEON` (docs, `docs/tick-audit-3`):
  ticked, as the game seam raises it on each roguelike level entry of 062's runs (FEA-283) and
  the pack carries `Server/RoguelikeDungeonWeight.json`. QST-286's in-game check now waits
  only on the 7.2 fields of `RoguelikeSelectAvatarAndEnterDungeonReq` (9347, client recovery).
- [12-01-2026] (01:34:32) QST-81 on `fix/game-quest-destroy-npc-parent`: the 7.2 client sends
  `QuestDestroyNpcReq` with no `parent_quest_id` (NPC 1645, in the Mondstadt dialogue where
  Paimon says Timaeus isn't here today) and shows an "unknown error -1-4302" popup on each -1.
  - The mapping is right: the maintainer-supplied 7.2 version dump's request has two fields, 3
    and 9; 1645 arrives at 3 and is an `NpcExcelConfigData` row, so 9 is the parent and the
    request truly names none.
  - Official 3.4 `onQuestDestroyNpcReq` looks up `findNpcEntity(npc_id, parent_quest_id)` with
    the parent as given, 0 included, and answers -1 on a miss; its map holds only the non-group
    NPCs `createEntityFromClient` made. The 7.2 client destroys NPCs it never asked the server to
    create, so official 3.4 gives no answer that avoids the popup.
  - Agent pick, a documented guess: a miss with no parent answers `SUCC` (`miss_retcode`); a miss
    under a parent keeps official's -1, so Paimon's 1005 requests answer as before. Unit test
    `a_parentless_miss_succeeds_and_a_miss_under_a_parent_still_fails`, seen failing on a
    `todo!()` stub first.
  - Client recovery: whether the 7.2 client wants retcode 0 for every NPC it destroys, Paimon's
    included. QST-81's Paimon check is unticked (its code changed) and carries that question as a
    note; the new popup check runs today.
- [12-01-2026] (02:36:31) QST-59 on `feat/player-quest-post34-objectives`, build-first sprint,
  client pass and design. The five contents left unbuilt on 11-30, plus the meanings the
  refused producers wait on.
  - `ENTER_FEATURE_TAG_VEHICLE` and `LEAVE_FEATURE_TAG_VEHICLE` (`content/scene.rs`, `Recovered`,
    `Needs::Core`), recovered from the 7.2 data: the vehicle gadget holds the tag, through its
    `VehicleExcelConfigData` row's `featureTagGroupID` (45003011 names group 30000011, tags 30010
    and 30011; 45003021 names 30000012, tag 30012 `HOOKWALKER`). Main 75083 fixes it: 7508301
    seats the player on 45003021, 7508304 finishes on entering tag 30011 and fails on 30012, and
    7508306 then names 45003011 by gadget. `params[0]` the tag, never any. Enter adds 1 on
    `QuestTrigger::EnterVehicle` whose gadget holds the tag and refreshes to 1 while one is ridden,
    as `ENTER_VEHICLE`; leave adds 1 on `QuestTrigger::LeaveVehicle`, no refresh, as
    `LEAVE_VEHICLE`. Resources: `GadgetTables::vehicles` (`VehicleRow`: gadget id, tag group),
    optional.
  - `TIME_VAR_PASS_REFRESH_POLICY` (`time_var.rs`, `Recovered`, `Needs::Core`): `[main, key]` as
    `TIME_VAR_PASS_DAY`, `param_str` a `RefreshPolicyExcelConfigData` id; set 1 on the time var
    check once now reaches the policy's next refresh after the second the key was set
    (`RefreshPolicyRow::next_refresh` in the region's zone). Built on a documented guess for the
    rest: 990210, 200004 and 200005 are in no 7.2 or 3.4 policy table and the 7.2 client has no
    refresh type enum, so a missing id reads as one daily reset, and a `REFRESH_DAY_FOUR_INTERVAL`
    row as `time` daily resets (990110 to 990130, beside the `DAYBEGIN` 990010 to 990030). Policy
    1 (a 86400 second interval, 7715304's fail) is in the table.
  - `SPECIFIC_WIDGET_ATTACHED` (`content/items.rs`, `Recovered`, needing feature-widget), a
    documented guess: `params[0]` a widget material (220133) sits in a widget slot (quick use or
    attach avatar), set 1 on the slot change that puts it there and refreshed at start and login,
    as the state contents. The seam raises `QuestTrigger::WidgetSlotsChanged` on feature-widget's
    `WidgetSlotsChanged` and installs the `widget_attached` read.
  - `EXHIBITION_ACCUMULATE_GT_EQ` (`content/activity.rs`, `Recovered`, needing feature-activity),
    a documented guess: `params[0]` an exhibition id, the step's progress set to its accumulable
    value, so it finishes once that reaches the content's `count` (300 or 500); set on
    feature-activity's new `ExhibitionAccumulated` (the seam raises
    `QuestTrigger::ExhibitionAccumulated`) and refreshed at start and login through the new
    `exhibition_accumulable` read. 13502001 to 13505001 are in no exhibition row the pack carries,
    so their writes are refused and 74025 stalls there: server data (079 "Post-3.4 quest, talk and
    watcher server types").
  - `CALL_PLAYER_TRAIN_IN_RANGE` (`content/scene.rs`, `Recovered`), a documented guess: `LEAVE_SCENE_RANGE`'s shape (`[3, 9]` and
    `"[3_16407:x,y,z,rx,ry,rz]"`), adding 1 on `QuestTrigger::PlayerTrainCalled` when the player
    calls the train inside the range. The game seam raises it on world-ability's
    `PlayerTrainCalled` (045, the ability action `CallPlayerSnezhnayaTrain`) and on the GM
    `train call`; see the 12-01 22:58:45 entry.
  - Client pass on the refused producers (static, the maintainer-supplied 7.2 version dump):
    - `FINISH_ANY_FOOD_COOK`: the 7.2 `PlayerCookReq` (7106) has six fields, four of them the
      base schema's (`cook_count` 12, `assist_avatar` 6, `qte_quality` 4, `recipe_id` 8) and two
      it lacks, 13 and 2, which Starlight's 6.5 protocol names `_cooking_gadget_group_id` and
      `_cooking_gadget_config_id`: the pot's group and config the content's `[133601030, 30001]`
      names. Which of 13 and 2 is the group is not settled statically. The base schema has no
      field for either, so the producer waits on a protocol change; the content stays refused.
    - `MISC_RENAME_COMPLETE`: `params[0]` 2 is the client's `TMP_VALUE_KEY_TYPE_LITTLE_DRILL_TMP_NAME`
      (beside `ITEM_LIMIT_LITTLE_DRILL_RENAME` 5002), the little one 7500007 names. The request
      that sends the name is one of several unnamed 7.2 string requests; not settled statically,
      so it stays refused.
  - Tests per content in its file (the param read, the event, the refresh), the vehicle row read,
    the policy read with a missing and a day-four id, feature-activity's event on an accumulable
    write, and the handler table entries.
- [12-01-2026] (03:08:57) QST-59 built as designed at 02:36:31, so every post-3.4 content of the
  7.2 data has a handler and QST-59 is ticked; the mains whose producer is unbuilt stay refused
  at accept, now with 7013 and 7016 (`UNBUILT_PLAYER_TRAIN`). Every new unit test was seen
  failing on a `todo!()` stub first; resources' `VehicleRow` read test and the real-pack
  `boarding_a_saurian_moves_the_feature_tag_steps_of_its_tag_and_no_other` were written with the
  code. `TIME_VAR_PASS_REFRESH_POLICY` and the chain check's time waits share the time var
  contents' check timer. The guessed policies and exhibition rows are server data (079 "Post-3.4
  quest, talk and watcher server types", the two 12-01 lines). In-game checks under QST-59, not
  run.
- [12-01-2026] (06:10:39) QST-59 review fixes on `feat/player-quest-post34-objectives`, so a main
  whose content cannot move stays refused at accept, as QST-59 claims.
  - `SPECIFIC_WIDGET_ATTACHED` now needs `UNBUILT_WIDGET_ATTACH` instead of feature-widget, so
    7011 stays refused at accept. 220133 has a `WidgetExcelConfigData` row but no widget config
    (`ConfigWidgetNew` or `ConfigWidget`), so feature-widget's slot request refuses it and nothing
    could ever slot it. The slotted reading is also in doubt: 7016's 701608
    (`CALL_PLAYER_TRAIN_IN_RANGE`) carries the guide hint `QUEST_GUIDE_HINT_OPEN_BAG_ITEM` 220133,
    tying the glasses to the train call, and a 7.2 scene ability's `WidgetDisableMixin` lists
    220133 beside real widgets. Either reading needs a producer that is not built.
  - `EXHIBITION_ACCUMULATE_GT_EQ`: the gate reads the pack's `Server/PlayerExhibition.json` rows
    and blocks a main with `BlockReason::NoExhibitionData(id)` while a step's finish or fail
    content names an exhibition with no row, as feature-activity refuses every write to one. 74025
    stays refused at accept until 13502001 to 13505001 have rows (079 "Post-3.4 quest, talk and
    watcher server types"); a pack that carries them opens it with no code change. `startability`
    now takes the pack.
  - `TIME_VAR_PASS_REFRESH_POLICY` moves under the guesses in QST-59: its `param_str` shape is
    read off the 7.2 data, but every policy the quests name except 1 (990210, 200004, 200005) is in
    no table and reads as one daily reset. A typeless policy row never passes; an unknown type
    reads as `time` daily resets.
  - Main 75083 settles the feature tag reading, but 75083 itself stays refused at accept by its
    unbuilt `CLEAR_FEATURE_TAG_VEHICLE` exec (7508303); only a forced accept reaches 7508304.
  - Tests first: the gate's widget refusal and `NoExhibitionData` unit tests and the real-pack
    7011 and 74025 refusals failed before the change.
- [12-01-2026] (12:17:22) On `feat/feature-craft-cook-pot-quest`: `FINISH_ANY_FOOD_COOK` has its
  producer. Main decodes the 7.2 `PlayerCookReq`'s pot (field 2 the group, 13 the config, base
  `cooking_gadget_group_id` and `cooking_gadget_config_id`), so the 11-30 16:35:50 client pass's
  open order is settled. feature-craft's `cook` publishes `FoodCooked` once per dish line cooked at
  a named pot (068 Events and intents), the seam raises `QuestTrigger::FoodCooked`, and the
  content needs `CRAFT` instead of `UNBUILT_QUEST_POT` (removed), so 76033 and 76059 open at
  accept with feature-craft loaded. 3.4 has no quest pot; the content and its per-dish trigger
  stay assumed readings. One auto cook with an assistant can finish and fail 7605906 in item id
  order; the official order is unknown. Tests first: the gate unit test, the real-pack
  `the_quest_pot_mains_open_once_feature_craft_raises_their_cooks` and feature-craft's two publish
  tests failed before the change. In-game checks under QST-59 and QST-286, not run.
- [12-01-2026] (13:49:41) Client recovery on `docs/client-recovery-sweep` (QST-71, open question
  "UNREGISTER_DYNAMIC_GROUP third param"), read from the 7.2 client's quest data:
  - Of 3,431 `UNREGISTER_DYNAMIC_GROUP` uses, 27 carry a third param: 26 a non-zero id beside
    `params[1]` 1 (the out-of-range unregister), and 7618001 `0` beside `params[1]` 0.
  - Every one of the 26 ids is a `QuestPlaceConfigData` place (the place a `PLACE_OCCUPIED`
    content names, QST-59), and in 22 of them the place's quest list holds the exec's own step
    (37190978 lists 7722609, 32200839 lists 2203011 and 2203012, 310414 lists 4025007). The
    other four are 7780101 to 7780401, whose places (37120873, 11580001) list other steps.
  - Official 3.4 reads only the group list and the delay flag (`execAction`), and keeps quest
    places as a step's `exclusive_place_list` with an occupied place map; 7.2 moved the lists
    to `QuestPlaceConfigData`. What the unregister does with the place is server code, so the
    param stays ignored and nothing changes in `intent.rs` or the handler. 079 "Post-3.4 quest,
    talk and watcher server types" gains the line on what settles it.
- [12-01-2026] (22:58:45) On `feat/world-ability-snezhnaya-train`: `CALL_PLAYER_TRAIN_IN_RANGE`
  has its producer. World-ability runs the 7.2 ability action `CallPlayerSnezhnayaTrain` and emits
  `PlayerTrainCalled { uid }` for the calling avatar's player (045, CMB-173); the game seam raises
  `QuestTrigger::PlayerTrainCalled` for that player, and the GM `train call` (034) emits the same
  event. 7013 and 7016 stay refused at accept, now by `UNBUILT_TRAIN_CALL_GADGET` (replacing
  `UNBUILT_PLAYER_TRAIN`): where the call trigger gadget 73154028 comes from is unknown (no group
  the pack carries places it; 701608's guide hint opens the glasses 220133, the 7011 blocker), so
  7016 would stall at 701608. 701326 of 7013 also waits on `LUA_NOTIFY` `Q70132601`, which no pack
  Lua sends: 079 "Server group, block and scene Lua". The checks use `quest accept --force`, which
  skips the gate. In-game checks under QST-59 and QST-286, not run.

- [12-02-2026] (00:46:14) On `feat/player-quest-abyss-war-state`: the Abyss war contents' state 3
  is a start, not a clear. The 7.2 client names the level states `None`, `NotRefresh`,
  `ReadyToAccept`, `Running` (3), `Finish` and `Unavaliable`, and the limit region states `None`,
  `Close`, `ToBeStarted`, `Start` (3) and `ToBeClosed`; the execs' 1, 2 and 4 read the same way
  (501104's level 1 to 4 finishes it, 501107's region 20238005 to 2 readies it for 501116).
  - Player-quest's `exec_state::set_abyss_war_state` writes a state to levels or a limit region
    and queues `ContentEvent::ExecState`; the level and region execs now call it, and
    `ABYSS_WAR_STARTED` names the 3. The GM `abysswar start <level|region> <id>` (034) writes it,
    so a `--force` accepted 501124 or 501302 finishes from the console.
  - What starts a level or region in play is not known (079 "Post-3.4 quest, talk and watcher
    server types", 12-02), so `UNBUILT_ABYSS_WAR_CLEAR` is renamed `UNBUILT_ABYSS_WAR_START` and
    keeps 5011 to 5013 refused at accept. No official 3.4 code has the Abyss war.
  - Test: `starting_a_level_or_region_finishes_the_step_waiting_on_it`. In-game checks under
    QST-59 and QST-286, not run.
- [12-02-2026] On `feat/feature-exploration-avatar-animal-capture` (QST-59, QST-286):
  `AVATAR_CAPTURE_ANIMAL` has its producer. Feature-widget's seam settles 7.2 Linnea's own net
  (`CaptureAnimalByAvatar`, 045 and 072, FEA-385) and raises `AvatarCaptureAnimal` with the
  catching avatar and the monster, so the content needs feature-widget (`WIDGET` in `handler.rs`)
  and `UNBUILT_AVATAR_CATCH` is gone. 76189 to 76191 wait on no producer now, but their
  entrances (7618901, 7619001, 7619101, started from Linnea's Naturalist Archive) have no
  `Server/QuestAccept.json` row, so they still open only by `--force`. The
  `"avatar;monster"` reading of `param_str` stays assumed. The GM `widget catch <monster_id>`
  (034) runs the catch from the current avatar. Test:
  `the_avatar_catch_mains_need_feature_widget_and_no_other_plugin` (real pack), seen failing
  first. In-game checks under QST-59 (the GM twin) and QST-286 (the aimed shot, waiting on client
  recovery), not run.
- [12-02-2026] On `fix/proto-v72-capture-abyss-pari` (QST-59, QST-286): the 7.2 Abyss war map
  asks to start a level with `QuestAbyssWarStartLevelReq` (1864) and reads the states from
  `QuestAbyssWarDataNotify` (29802), both now mapped (009 12-02); the server handles and sends
  neither yet. The aimed shot reaches the server as a `CaptureAnimalByAvatar` invoke (static,
  likely), so QST-286's capture check no longer waits on client recovery.
- [12-02-2026] On `feat/player-quest-abyss-war-messages` (QST-59, QST-77, QST-286): the Abyss war
  messages, built on the assumed answer to 079 "Post-3.4 quest, talk and watcher server types"
  (12-02 lines). No official 3.4 code has the Abyss war, so there is no official handler to follow.
  - `abyss_war::on_start_level` handles `QuestAbyssWarStartLevelReq` (1864): a level with a
    `QuestAbyssWarLevelExcelConfigData` row (resources' new `abyss_war_levels`, optional) goes to
    state 3 through `set_abyss_war_state`, whatever its state (5011 starts level 10 again after
    501130 finishes it), with no quest check; a level with no row is ignored. Nothing answers the
    request but the notify.
  - `QuestAbyssWarDataNotify` (29802) carries both lists whole, in id order, the 7.2 quest module
    storing it whole: sent in the quest login burst (even when empty) and after every level or
    region write and the clear exec, through `audience`, so a write during the login refresh rides
    the burst. The account values stay unsent (their lists at 4 and 12 are unread).
  - Regions are not started in play: the region the 7.2 map sends on 1708 once the level runs is
    unmapped. The level content now needs no plugin; the region content keeps 5011 to 5013 refused
    under `UNBUILT_ABYSS_WAR_REGION_START` (renamed from `UNBUILT_ABYSS_WAR_START`).
  - Tests: `a_listed_level_the_map_asks_for_runs_and_finishes_the_step_waiting_on_it`,
    `a_finished_level_runs_again_and_one_with_no_row_never_does`,
    `the_notify_lists_every_level_and_region_with_its_state_in_id_order`,
    `the_quest_login_burst_sends_the_states_and_a_write_during_its_refresh_sends_nothing` (through
    `notify::notify_all`), `clearing_the_abyss_war_empties_every_map_and_tells_the_client` and the
    gate test's level and region cases, seen failing on `todo!()` or with the send removed first;
    resources `an_abyss_war_level_reads_its_level_id`. In-game checks under QST-77 and QST-286,
    not run.
- [12-02-2026] On `feat/player-quest-abyss-war-region-start` (QST-59, QST-77, QST-286): the Abyss
  war limit regions start in play, built on the assumed answer to 079 "Post-3.4 quest, talk and
  watcher server types" (12-02 lines). No official 3.4 code has the Abyss war.
  - `abyss_war::on_set_limit_region` handles `QuestAbyssWarSetLimitRegionReq` (1708, 009 12-02),
    which the 7.2 map sends with a running level's region: a region some
    `QuestAbyssWarLevelExcelConfigData` row names (resources' `limit_region_id`, the 7.2 column
    `BCHJNHHBKMN`) goes to state 3 through `set_abyss_war_state`, whatever its state and with no
    check that its level runs. A region already at 3 is left alone with no notify, so a map that
    resends 1708 on each 29802 cannot loop. A region at 4 goes back to 3, as steps wait on 3
    after an exec set 4. The watcher's 0 and a region no row names do nothing; nothing answers
    but the notify.
  - Every region a step of 5011 to 5013 waits on is a level row's region, so the region path is
    complete: `UNBUILT_ABYSS_WAR_REGION_START` is gone and the region content needs no plugin.
  - Tests: `a_running_level_s_region_the_map_sends_starts_and_finishes_the_step_waiting_on_it`,
    `the_watcher_s_zero_and_a_region_no_level_names_start_nothing` (seen failing on `todo!()`),
    `a_region_already_started_is_not_written_or_sent_again` (seen failing before the check),
    the gate test's region case, resources `an_abyss_war_level_reads_its_limit_region` and, on a
    real pack, `the_abyss_war_mains_need_no_plugin` (seen failing on the old gate). In-game check
    under QST-286, not run.
  - Two execs the mains now reach have no handler and are skipped with a warning:
    `CLEAR_FEATURE_TAG_VEHICLE` (501249) and `FINISH_ABYSS_WAR_ACCOUNT_PERFORMANCE` (501308).
    Neither blocks a step server-side; both stay queued.
- [12-02-2026] Design, `feat/player-quest-abyss-war-execs` (QST-59, QST-77, QST-286): the two execs
  5012 and 5013 reach with no handler. Neither is in official 3.4, and the 7.2 client runs no
  quest exec, so both are built on assumed readings.
  - `CLEAR_FEATURE_TAG_VEHICLE` (15 rows, `["30010", "20238"]`: a `FeatureTagExcelConfigData`
    tag, then a scene): `CLEAR_VEHICLE` for every `VehicleExcelConfigData` gadget whose tag group
    holds the tag (the reading the `*_FEATURE_TAG_VEHICLE` contents use), one `ClearVehicle` per
    gadget in id order, so the seam and world-gadget's `clear_owned_vehicles` stay as they are.
    Own world only, as `CLEAR_VEHICLE`; a tag of 0 (the tag groups' padding) or one no vehicle
    holds clears nothing.
  - `FINISH_ABYSS_WAR_ACCOUNT_PERFORMANCE` (501308 only, no params): does nothing. The account
    values reach the client only on 29802's list at 12 and the 7658 reply, both unmapped (009
    12-02), so the server holds no account presentation to finish; the step's own finish already
    records that it ran. The account values stay as they are.
  - Tests: `clear_feature_tag_vehicle_clears_each_vehicle_gadget_holding_the_tag`,
    `clear_feature_tag_vehicle_with_tag_0_outside_the_own_world_or_short_asks_for_nothing`,
    `finishing_the_account_performance_keeps_the_account_and_sends_nothing`; the handler table
    tests list both as recovered. The seam is unchanged wiring. In-game checks under QST-77.
- [12-02-2026] Built as designed above on `feat/player-quest-abyss-war-execs` (QST-77), each on
  an assumed reading. `CLEAR_FEATURE_TAG_VEHICLE` (`exec/vehicle.rs`) asks for one `ClearVehicle`
  per vehicle gadget holding the tag; `FINISH_ABYSS_WAR_ACCOUNT_PERFORMANCE`
  (`exec/abyss_war.rs`) logs at debug and succeeds. Both are recovered handlers, so 5012, 5013,
  75083, 15040, 15047 and 15048 are no longer refused at accept for them. The
  test pack now carries the tagged vehicle rows the feature tag content tests used. The three
  tests were seen failing on `todo!()` stubs first. What official sends after either exec stays
  unknown: 079 "Post-3.4 quest, talk and watcher server types" (12-02), and client recovery for
  what the 7.2 client shows once the account performance finishes (29802's list at 12, the 7658
  reply). In-game checks under QST-77, not run.
- [12-02-2026] Design, `feat/player-quest-abyss-war-account` (QST-59, QST-77): the account values
  reach the 7.2 client (009 12-02, protocol 7ab3146). Its Abyss war battle report page, opened by
  the client's own UI action with a stage number, sends `QuestAbyssWarAccountReq` (7295, no field)
  and draws types 1002 to 1004 from the `QuestAbyssWarAccountRsp` (7658) list, and 1005 and 1006
  from `QuestAbyssWarDataNotify`'s (29802) list; the erosion readout takes 1001 from the notify.
  Each entry is a `QuestAbyssWarAccountInfo`: the type, its value, the value the page counts from
  and the stages whose changes it steps through.
  - `abyss_war.rs`: `account_info` makes one entry per held account value, the value clamped to
    `i32`, `start_value` the same value and no stages, as the server holds no earlier value and
    the four-param `ADD_ABYSS_WAR_ACCOUNT_DATA` (the only stage source) stays unbuilt, so the page
    shows the number without counting. `data_notify` lists them at `account_info_list`, the login
    burst included; `on_account` answers 7295 with `SUCC` and the same list.
  - `ADD_ABYSS_WAR_ACCOUNT_DATA` (the two-param form) sends the notify after its add, since the
    page reads 1005 and 1006 only from the notify and 501307 adds to both just before 501308's
    talk shows the page; assumed, official's send is unknown.
  - `FINISH_ABYSS_WAR_ACCOUNT_PERFORMANCE` sends the notify; the values stay as they are.
    Assumed: what official changes at the finish (a new start value, the stages folded in) is
    server-only (079 "Post-3.4 quest, talk and watcher server types").
  - Tests: `the_notify_lists_each_account_value_as_its_own_start`,
    `the_account_request_answers_every_account_value`,
    `adding_account_data_tells_the_client_the_new_value`,
    `finishing_the_account_performance_sends_the_account_values` (replacing the test that it sends
    nothing). The handler registration is wiring. In-game checks under QST-77.
- [12-02-2026] Built as designed above on `feat/player-quest-abyss-war-account` (QST-59, QST-77),
  on the assumed sends: `abyss_war.rs` lists the account values in every
  `QuestAbyssWarDataNotify` and answers `QuestAbyssWarAccountReq` (`on_account`); the two-param
  `ADD_ABYSS_WAR_ACCOUNT_DATA` and `FINISH_ABYSS_WAR_ACCOUNT_PERFORMANCE` send the notify. The four
  tests were seen failing on `todo!()` stubs first. The start value, the stages and what the
  finish changes stay server-only (079 "Post-3.4 quest, talk and watcher server types", 12-02);
  which client action opens the battle report page in 501308's talk stays client recovery.
  In-game checks under QST-77, not run.
- [12-02-2026] `feat/proto-v72-batch-r93` (QST-59, QST-77): `QuestAbyssWarDataNotify`'s list at 4
  is the Abyss war map's mist areas (009 12-02 r93): `mist_area_list`, each a `mist_area_id` (a
  1-based index into the map's mist overlays) and `is_open` (an open area's mist is hidden, and a
  newly opened one plays its clear animation). Its source is likely `SET_ABYSS_WAR_MIST_AREA`,
  which no 7.2 quest row uses, so the server holds no mist state and sends the list empty (079
  "Post-3.4 quest, talk and watcher server types", 12-02). The uint32 at 11 has no reader in the
  7.2 client and stays unmapped.
- [12-03-2026] Design, `fix/player-quest-lock-team-release` (QST-68): the parent's team lock flag,
  official 3.4 `ParentQuest::setIsLockTeam`.
  - `ParentQuest.lock_team` (official `is_lock_team_`, in no bin): set by `LOCK_AVATAR_TEAM` and
    `LOCK_AVATAR_TEAM_V2` whatever the lock returns, and by the `_AND_LOCK_TEAM` grants (V2 too)
    once their lock holds; `UNLOCK_AVATAR_TEAM` (and V2) clears it.
  - Only official `ParentQuest::cancel` reads it: a cancel of a live parent holding the flag runs
    player-core's `lock::unlock` after its event and before the parent update, the official order
    (`fail` too sends its event first). `finish` and `fail` never read it, so a finished
    or failed parent keeps the lock until an unlock exec or a relog, as official; the older note
    that a finish or fail also releases it is corrected above.
  - Tests in `exec/trial.rs`: `cancelling_the_locking_parent_releases_the_team`,
    `cancelling_the_parent_of_a_grant_and_lock_releases_the_team`,
    `a_finished_or_failed_parent_keeps_its_team_lock`,
    `cancelling_another_parent_keeps_the_team_lock`,
    `a_cancel_after_the_quest_unlocked_leaves_a_later_lock_alone`. In-game check under QST-68.
- [12-03-2026] Built as designed above on `fix/player-quest-lock-team-release` (QST-68):
  `ParentQuest.lock_team`, set and cleared by the team lock execs in `exec/trial.rs` (the mirror
  lock's shared grant path leaves it alone), and `drop_parent`'s cancel branch releasing the lock.
  The two cancel tests were seen failing before the release existed. In-game check under QST-68,
  not run.
- [12-03-2026] Review fixes on `fix/player-quest-lock-team-release`: `drop_parent` raises the
  event, releases the lock, then sends `FinishedParentQuestUpdateNotify`, as official `cancel` and
  `fail`; no unit test can see that order, as the unlock sends no packet itself. New tests, each
  seen failing against a wrong mark: `a_refused_lock_avatar_team_still_marks_the_parent`,
  `the_batch_grant_marks_the_parent_only_once_every_grant_holds`,
  `every_v2_locking_exec_marks_the_parent`. CMB-143's relog check is unticked, as its code changed.
- [12-03-2026] (00:08:08) Stale lines on `docs/stale-plan-lines-a21`, docs only:
  `ItemRenameAvatarReq` and its audit are built in player-core (056). Still open for the quest
  rename: the remote word filter and its own audit.
- [12-03-2026] (02:08:07) Stale line on `docs/stale-plan-and-blocker-lines`, docs only: every M5+ to
  M8+ entry under its parent task is built, so the parent is ticked.
- [12-03-2026] (17:58:00) `feat/player-quest-check-and-rename` (QST-59, QST-286): the producers
  of `QUEST_CHECK_EQUAL` and `MISC_RENAME_COMPLETE`, on the 7.2 commands read in 009 12-03. Official
  3.4 has neither, so both are built on assumed behaviour (agent picks below).
  - Misc rename (`rename.rs`): `QuestRenameMiscReq` (9338) runs `checkQuestAvatarRename`'s
    refusals, in order, on a `MiscRenameExcelConfigData` row (resources' new optional
    `misc_renames`, read as an `AvatarRenameRow`): an unknown row `FAIL`, the trimmed name's
    nickname rules, the rename quest not running `FAIL`, a name already set `FAIL`, an
    inappropriate name `AVATAR_RENAME_IN_IP_BLACK_LIST`. Agent pick: the name is kept in
    `ExecState.misc_names` by rename id, as the quest rename keeps the avatar's; a check request
    stores nothing. A rename raises `MiscRenamed` (the content sets 1 on its own id and refreshes
    to 1 once the id has a name), then sends `MiscRenameDataNotify` (24709) with every name; the
    login burst sends it too, empty when none is set. The reply echoes the untrimmed name. 75000
    (the little one, 7500007) no longer waits at accept.
  - Quest check (`check.rs`): `QuestCheckReq` (1054) is refused (`FAIL`) unless the check has a
    `QuestCheckExcelConfigData` row (resources' new optional `checks` and `check_bonuses`) whose
    parent is the request's and that parent is live. Agent picks: the die is uniform over 1 to
    the row's faces column (20); each listed bonus whose conds hold under its logic type adds its
    points (a bonus cond is the 7.2 client's own enum, `QUEST_GLOBAL_VAR_EQUAL`, `_GREATER` or
    `_LESS`: global var `params[0]` against `params[1]`); the total reaching the target column succeeds; the first
    result stands and a repeat answers it. The record goes on the parent (`check_records`, saved),
    raises `QuestChecked` (the content sets 1 when the filed result is the wanted one, and a check
    with no record still reads 0), and `ParentQuest` sends the records at 7.
    `CLEAR_QUEST_CHECK_DATA` now drops its parent's records and sends `QuestCheckDataNotify`
    (20814) with the empty list. The roll and the columns' readings are server behaviour (079
    "Quest check rolls"). 19182 no longer waits at accept.
  - The 12-01 reading of 1054 as `BartenderCompleteOrderReq` is corrected (009 12-03); FEA-285's
    bartender order stays on the base command.
  - Tests, each seen failing on a `todo!()` stub first: `check.rs` (the total and success rule,
    the refusals, the roll and the held bonuses, a repeat, a refusal's reply, the step finishing
    only on success, the records in check order, the clear's notify, the record reader),
    `rename.rs` (the misc refusals, a check request, a rename's store and notify order, a refusal,
    the content, the login copy) and `content/records.rs`
    `quest_check_equal_reads_the_filed_result_and_moves_on_its_own_check`. Resources'
    `quest_check.rs` row tests and the real-pack tests for 7500007 and check 1005 were written
    with their rows, as was pack `the_quest_check_and_misc_rename_mains_need_no_plugin`. In-game
    checks under QST-59 and QST-286, not run.
- [12-03-2026] QST-39 static client pass on `fix/player-quest-talk-cond-recovery`, design. The 7.2
  client's talk cond evaluator (RVA `0x85F5340`, a jump table over the cond type minus one) read
  case by case, params 0 to 4 as ints, a missing one read as 0.
  - 156 to 160, the `PLAYER_*_AVATAR` kinds, settle the 11-30 guess: an avatar matches when
    `params[0]` is positive and its id, or `params[1]` is positive and in its avatar row's
    `featureTagGroupID` group (both are tried, so the id no longer wins over the tag); with
    `params[2]` 0 or less, trial and mirror avatars (avatar types 2 and 3) are skipped (for the
    current avatar kinds such an avatar fails `_AVATAR` and holds `_NOT_AVATAR`); the team kinds
    walk the team on the field and, with `params[3]` 0 or less, skip a member not `LIFE_ALIVE`.
    `PLAYER_HAVE_AVATAR` walks every avatar the client holds, formal, trial and mirror, with no
    life check. The `_NOT_` kinds are the plain kinds negated, so a cond naming nothing holds
    them while a current avatar or team exists. The client may swap the avatar's tag group for an
    override one keyed by a per-avatar field (`GetOverrideFeatureTagGroupID`, its table not
    placed); without one the row's group is read, as built.
  - 134 `IN_VEHICLE`: the vehicle the local avatar rides has gadget id `params[0]`; `params[0]` 0
    asks that it rides none. 141 `IN_VEHICLE_BY_FEATURETAG`: the ridden vehicle's tag group holds
    `params[0]`, 0 again riding none.
  - 148 `GROUP_GADGET_STATE_EQUALS`: the gadget `params[1]` of group `params[0]` is loaded and in
    state `params[2]`.
  - 144 `PACK_HAVE_ITEM_WITH_ID`: compares the material id of the widget the quick-use button
    holds with `params[0]`, wanting equal when `params[1]` is 1 and different otherwise; with no
    widget there, it holds unless `params[1]` is 1. Every 7.2 use names a widget material
    (220108, 220114, 220122), so this is the "manager that is not the bag" of 11-27.
  - 161 `STORY_GLOBAL_VALUE` and 167 `STORYBOARD_RUNNING` read the client's own story actors
    (`ActorManager.GetStoryGlobalValue`, `IsStoryRunning`), and the activity kinds their
    activities' client managers; the server holds neither, so they keep no handler.
  - Design, each `Recovered`, `Needs::Core`: `AvatarCond` gains an optional id and tag, `borrowed`
    (`params[2] > 0`) and `fallen` (`params[3] > 0`); a member is borrowed when it carries
    `TrialAvatar` or `MirrorAvatar`, and alive by player-core's `life_state`. `in_vehicle`,
    `in_vehicle_by_featuretag` (over `WorldReads::cur_vehicle` and the vehicle tag read the
    `*_FEATURE_TAG_VEHICLE` contents use), `group_gadget_state_equals` (over
    `WorldReads::gadget_state`) and `pack_have_item_with_id` over a new
    `WorldReads::quick_use_widget`, filled by the widget seam from `WidgetSlots.quick_use`. No
    accept row names any of them, so no new trigger re-runs accept checks.
  - Tests in `cond/player.rs` and `cond/items.rs`, each seen failing on a `todo!()` first. In-game
    checks under QST-39 (the avatar one, and a new vehicle one), not run.
- [12-03-2026] QST-59 and QST-286 static client pass on `fix/player-quest-talk-cond-recovery`,
  docs only (the producers need v72 messages the protocol repository lacks).
  - `MISC_RENAME_COMPLETE`'s producer: the 7.2 `QuestRenameMiscReq` is command 9338
    (`misc_rename_info` 3, `is_check` 11), its reply 27653 (`retcode` 10, `cooldown_info` 9, `name`
    12, `rename_id` 7, `is_check` 15), `MiscRenameInfo` is `name` 1 and `rename_id` 7, and 20203
    carries one `MiscRenameInfo` at 9. They match Starlight's 7.0 `QuestRenameMiscReq`,
    `QuestRenameMiscRsp` and `MiscRenameInfo` field for field, with the obfuscated field names
    shared across them. `rename_id` 2 is the little one's name.
  - The quest check (`QUEST_CHECK_EQUAL`, the `QUEST_CHECK_*` conds): `QuestCheckExcelConfigData`
    rows name a parent quest, a target (5 to 15) out of 20, and `QuestCheckBonusExcelConfigData`
    bonuses gated by quest conds, a d20 roll with bonuses. The 7.2 request that runs a check is
    command 1054 (`parent_quest_id` 4, the check id 11), its reply 22650 (`retcode` 9,
    `parent_quest_id` 8, the check id 2, a value 3, a result bool 13, a repeated uint32 10), and the
    notify 20814 (`parent_quest_id` 1, the check records 6). A check record is the check id 2, a
    value 8, the result bool 4 and a uint32 5, and `ParentQuest` carries the parent's records as
    repeated field 7, read by the client's parent reader (058 12-03). The client's check conds read
    that record: `QUEST_CHECK_RESULT` the result against `params[1]`, `QUEST_CHECK_VALUE` and
    `_NOT_VALUE` the value. Which reply field is the roll and which the total, and what the
    repeated uint32 holds (the applied bonuses, by their shape), is not settled statically; the
    roll rules are server behaviour (079 "Post-3.4 quest, talk and watcher server types").
  - Widget 220133: the pack's `ConfigWidgetNew` stops at 220113, so it lacks 220133 and every
    later widget (220114 and 220122 too); the 7.2 client's own widget config is a data asset the
    executable does not hold, so what 220133 does is a runtime read of the 7.2 client.
- [12-04-2026] On `fix/game-quest-teleport-and-galleries` (D-18): after accepting 200908 in scene
  3 the 7.2 client sent `QuestTransmitReq`, got a same-scene `ENTER_GOTO` notify and never
  answered it; every later move, its own retries included, was refused with `IN_TRANSFER` (170)
  until a relog. Official `jumpToScene` never checks `isInTransfer` (it refuses a same-scene goto
  only while a non-goto entry is under way), so the transmit now goes through world-scene's
  `begin_transfer_replacing`, replacing an entry the client never answered; the console `tp` does
  the same (034). Why the 7.2 client skips the answer is not known: official sends the notify
  before the reply too. Tests `a_second_transmit_replaces_an_entry_the_client_never_answered`
  (pack) and `a_second_teleport_replaces_an_entry_the_client_never_answered`; in-game check
  under QST-82, not run.
- [12-04-2026] (05:00:00) QST-77, static read of the 7.2 client (009 12-04): the Abyss war battle
  report page opens only from the client's own talk perform (its UI trigger interaction, or a
  script's show context call, each with a stage number), then sends `QuestAbyssWarAccountReq`
  itself. No server message opens it, so 501308's talk needs nothing beyond the answer `on_account`
  already gives.
- [12-04-2026] (21:39:57) On `fix/game-quest-transmit-retcode` (V3): `QuestTransmitReq` for
  7514502 point 1 answered -1 because the pack has no `Q75145ShareConfig.lua` (the 7.1-era set
  lacks it, 75142 too), so no transmit point is found. Official 3.4 `onQuestTransmitReq` answers
  -1 the same way when `findParentQuestScriptConfig` or `findTransmitPointConfig` finds nothing
  (and when the world or scene lookup fails); only `jumpToScene` gives its own retcode. The
  retcode stays; the refusal log now tells a parent with no share config from a missing point.
  The config is client recovery (the 7.2 client holds it, as 058's 11-19 note says), not 079
  data. Test `a_parent_with_no_share_config_is_told_apart_from_a_missing_point`, seen failing
  on a `todo!()` first. In-game: QST-82's 7514502 check, waiting on that recovery.
- [12-06-2026] (07:59:28) On `docs/client-recovery-12-06-4`, client recovery (runtime read of the
  7.2 client, passive; nothing for 079): widget 220133 has a widget config. The client's widget
  manager keeps 132 configs by material, 28 more than the pack's `ConfigWidgetNew` (101516,
  200005 to 200007 and most of 220114 to 220139). 220133's config extends the root widget config
  class directly with one number field of its own (8), a class no pack row uses, so its 7.2
  `$type` and name stay unknown. Its root fields read: `tags` `[ActionPanel]`, `cdGroup` 19 (the
  cooldown group of 220110), `isConsumeMaterial` false, business type 1 (220113's `Activity` is
  2). Its runtime widget takes quick use button calls. So 220133 sits in the quick use slot like
  any `ActionPanel` widget, which fits the slotted reading of `SPECIFIC_WIDGET_ATTACHED`. Built
  next: a pack row for 220133 with those fields, then lifting `UNBUILT_WIDGET_ATTACH` (QST-59).
- [12-06-2026] (08:25:00) On `docs/client-recovery-12-06-4`, QST-82's share config: a passive
  trace of the 7.2 client's Lua loader (`MoleMole.LuaManager.LoadCustomLuaFile` and its by-hash
  twin) saw no load across a scene change, so the client either caches its scripts or loads a
  quest's share config only with the quest. Whether it loads `Q75145ShareConfig` at all is queued
  for an in-game lane with 7514502 accepted; no load would make 7514502's point 1 server data.
- [12-06-2026] (09:08:42) On `fix/player-quest-widget-attach-220133`, QST-59: the pack now
  holds the `ConfigWidgetNew` row of 220133 the 7.2 client keeps (`tags` `[ActionPanel]`,
  `cdGroup` 19, its `$type` unresolved), so `SPECIFIC_WIDGET_ATTACHED` needs feature-widget again
  and `UNBUILT_WIDGET_ATTACH` is gone. 7011 accepts with feature-widget loaded; 7016 stays
  refused for the train call gadget. Feature-widget slots a widget of no known kind like any
  other; only its quick use refuses it (`INVALID_WIDGET_MATERIAL_ID`). Tests
  `a_widget_with_no_known_kind_still_takes_its_slot`,
  `main_7011_needs_feature_widget_and_no_other_plugin` and
  `the_7_2_glasses_220133_sit_in_quick_use_with_no_kind` (pack). In-game check under QST-59,
  not run.
- [12-06-2026] (11:30:00) Client recovery for QST-77 and QST-102 on
  `docs/client-recovery-12-06-5` (the maintainer-supplied 7.2 version dump matched against the
  7.0 names, then the 7.2 client's classes):
  - `QuestSceneryInfoUpdateNotify` is 7.2 cmd 7226 (7.0's 21478): `info` at 4, a
    `QuestSceneryInfo` whose scenery list is at 7. A `QuestScenery` carries its
    `QuestSceneryState` at 12 (none 0, pausing 1, running 2, finish 3) and two uint32s at 5 and
    3; which is the scenery id and which the sub scenery id is unread (7.0 had them at 7 and 10).
    No other message embeds the info, so the client learns sceneries only from this notify.
  - Weapon modes: the 7.2 `Weapon` gains a bool at 5 and `SceneWeaponInfo` the same bool at 10,
    both absent from 7.0 and base. It is the likely carrier of `CHANGE_WEAPON_MODE`'s 0 or 1
    (weapon 11428), not confirmed: no client reader of it was traced.
  - Holy soil and events items: no 7.2 message was matched; the events handbook page reads its
    entries from a view model whose source module is untraced.
  - Not built: the scenery notify needs the protocol repository (outside this task) and the
    field order above; the rest still waits on client recovery.
- [12-09-2026] (02:26:19) `feat/player-quest-unanswered-requests`, PRO-327's quest requests that
  a 7.2 client can send (design, before the tests):
  - `AddQuestContentProgressBatchReq` (7.2 4942): each `QuestProgressInfo` goes through the same
    filter as `AddQuestContentProgressReq` (`client_plot(content_type, param, add) ->
    Option<ContentEvent>`, `FINISH_PLOT` and `NOT_FINISH_PLOT` only), and every plot entry moves
    its content. The reply is `FAIL` when any entry was refused, `SUCC` otherwise. A batch of
    more than 32 entries is refused whole, as each entry runs a full drain. The 7.2 reply id is
    unrecovered (7.0's is 1797), so the gate drops it. Unit tests:
    `a_batch_moves_every_plot_entry`, `a_batch_with_a_non_plot_entry_fails_but_keeps_its_plots`,
    `a_batch_past_the_cap_is_refused_without_moving_anything`.
  - `QuestFocusQuitReq` (700, reply 27014): the server never enters focus mode, so the answer is
    `QUEST_NOT_IN_FOCUS_MODE` (418) with the reason echoed.
  - `QuestQuickLaunchReq` (20326, reply 1657): quick launch is not built (the pack's
    `QuestQuickLaunch` rows name an open state, a teleport and a quest, with no source for what a
    launch does), so the answer is `QUEST_QUICK_LAUNCH_OPENSTATE_OFF` (425), quest and focus flag
    echoed.
  - `UnlockExternalSystemQuestReq` (5776, reply 21513): no external system unlocks quests and the
    pack names none, so the answer is `FEATURE_CLOSED` (142), both ids echoed.
  - The refusals are wiring with a fixed retcode: no unit tests, an in-game check each (PRO).
  - No 7.2 cmd id, left: `AnecdoteCanWishReq`, `AnecdoteConflictInfoReq`, `AnecdoteMakeWishReq`,
    `AnecdoteTakeRewardReq`.
- [12-23-2026] (23:25:00) Three execs 7.3 uses on `fix/quest-dungeon-entry`. The 7.3 client names
  `CHANGE_SCENE_TAG` 153 and `BATCH_CHANGE_MAP_AREA` 154 (and `DEFERRED_DUNGEON_BATCH_CHANGE_SCENE_TAG`
  155, which no quest uses and which stays unbuilt), 3.4 none of them, so all are `Recovered`:
  - `BATCH_CHANGE_MAP_AREA` (`"158,1;159,0"`): each pair a `CHANGE_MAP_AREA_STATE`. An unknown area
    refuses the exec after the others changed.
  - `CHANGE_SCENE_TAG` (`"2153,2289;2152,2191"`): the first list adds, the second removes. Read off
    the order the Snezhnaya mains run them in: 703361 adds 2191 and 703418 has it in the second
    list, as it has the default tags 2152 and 2160; 2289 is in the first list of 703418 and the
    second of 703608. The param names no scene, so the tag's own row does.
  - `LOCK_DUNGEON_MIRROR_AVATAR_TEAM` (`["10565,236;10566,236", "2", "1", "1", "1353"]`):
    `LOCK_MIRROR_AVATAR_TEAM` with the dungeon last. Every use runs while the player stands in that
    dungeon, and 7037's fail lists give no unlock when the player leaves, so the loan is refused
    outside the dungeon and ends as the player leaves it (`end_dungeon_loan`, from the seam's
    `DungeonLeft`). What `"2", "1", "1"` say is unread, as for the plain lock.
  Tests `batch_change_map_area_sets_every_pair_even_past_an_unknown_area`,
  `change_scene_tag_adds_the_first_list_and_removes_the_second_in_each_tags_scene` and
  `a_dungeon_mirror_lock_lends_only_in_its_dungeon_and_ends_as_the_player_leaves_it`. In-game: QST-76
  and QST-77.
- [12-24-2026] (03:15:00) Lent teams kept on `fix/trial-team-kept`. The end of a drain took back every
  trial avatar a running step's begin exec lent, unless the exec was `GRANT_TRIAL_AVATAR`: 32 steps
  that lend a locked team lost it in the drain that started them (seen in game at 703311).
  - `is_kept` asks `lends` of each begin exec now: the plain grant, the two `_AND_LOCK_TEAM` grants, their
    V2 forms and the two mirror locks.
  - A finished step's team stays, as before, for the step whose exec takes it back: 4007316 lends four
    that 4007317 removes, 703316 a team that 703317 unlocks.
  - A step that fails or is rolled back loses its team, and the lock with it: 4007316 and 7726205 fail with
    no unlock of their own, which left a locked team of nobody.
  - The lock is unsaved, so a relog in the step unlocks the team; a mirror team leaves with it. The step
    started again by the login rollback lends again: `grant_for_lock` takes the step's own trial avatar
    where it is still there, which a second grant refuses.
  Tests `every_exec_that_lends_at_the_start_keeps_its_team_until_the_main_takes_it_back`,
  `a_lent_team_goes_and_its_lock_with_it_as_the_step_fails_or_is_rolled_back` and
  `a_step_started_again_after_a_relog_has_its_locked_team_again`. In-game: QST-69 and QST-76.
- [12-24-2026] (05:15:00) `PARENT_QUEST_STATE_EQUAL` on `fix/page-quests-in-game`: the 11-29 13:19 reading
  of state 0 is taken back. A main with no record meets no state; 0 is a main under way.
  - Seen in game: 7700003 (`FINISH_PLOT` or any of mains 77001 to 77004 in state 0, `LOGIC_OR`) ended as it
    began, before a player could pick a day. In play it waits for its scene.
  - 60214 has 0 as its finish and 1 as its fail, so the pair reads "under way" and "over". It waits while
    main 70102 never started; no other step's accept conds name it, so 602 goes on.
  - A main's record going away no longer moves the content; its start still does.
  Tests `a_main_meets_state_0_only_while_it_is_under_way`, `a_step_on_state_0_waits_until_its_main_starts`
  and `a_main_dropped_moves_no_step_waiting_on_its_state_0`. In-game: QST-286 and QST-323.
- [12-24-2026] (05:38:00) `QUEST_COND_ABYSS_WAR_LEVEL_STATE_EQUAL` on `feat/abyss-war-level-cond`: `[level, state]`
  over the levels in `ExecState`, as its content sibling reads them (I). The 7.3 client can't tell more: its
  evaluator (0x14E3CB1E0) sends kinds 145 to 147 to the answer false, so only the server reads the kind. The
  state comes from `QuestAbyssWarStartLevelReq` (7.3 7334, running from then on) and goes out in the level list of
  `QuestAbyssWarDataNotify` (7.3 25757). 5011 and 5012 tell the hotspot the
  player picked by it. A server without the kind counts it met, so both branches start there as before.

- [12-24-2026] (00:57:00) `ChangeAvatarByQuest` on `feat/server-ability-actions` (QST-328): the action
  holds a number from 1 to 4 and quest ids. The fights lend a team of up to four led by the Traveler
  (601625, 703740, 703705), and the abilities use 1 where their names say player and 2 where they
  name Anastasya or Nicole, so the number is read as the place in the team. The switch goes out as an
  ordinary scene team update.
  `SwitchTrialPlayerElement` (24 uses, 7.3 only) names a depot, 501 to 508 or 701 to 708, for the
  Gnosis phase of the same main 7037 (dungeon 177). It needs a lent Traveler, so a mirror lock whose
  second number is 1 (7037, 15036, 15038, 6036) now lends by force, as 3.4 reads that place in
  `GRANT_TRIAL_AVATAR`; 0 (6016) and 2 (40257, 76173) still compare. Main 76202 releases a lent team but no row lends one, so its fight has
  nobody at place 2 yet.
- [12-24-2026] (05:52:00) `fix/mirror-lend-kept` (QST-76): main 76202 lends Nicole and the Traveler anew in each of five
  steps, in another order. A mirror lock now keeps the avatars its main already lends, with HP and
  energy, and hands them to the newer step; it took them back and lent new ones before. A lend that
  fails takes the held team back. In-game check not run.
- [12-24-2026] (06:27:00) `feat/lend-own-traveler` (QST-76): in 25 steps the team is lent characters and the player's
  own Traveler, from the bench too, and no client row shows how that is written. Force 2 (40257,
  76173) might be it, but nothing shows those steps in play, so it keeps its reading. Our packs write
  `own` in the list. It isn't a number, so a server without this refuses the lend before it touches
  the team. In-game check not run.
- [12-25-2026] (06:13:00) Three post-3.4 execs on `feat/glasses-and-journal`. Addresses are the 7.3 client's.
  - `CHANGE_PLAYER_TRAIN_FIGURE_SGV` (`["3", "2", "1"]`, 11 steps): (D) the player's own train (73094085) carries
    `SGV_TrainCollection_01` to `_12` and `SGV_CarriageWallpaper_01` to `_06`, and its head car shows a decoration
    while its value is 1. The steps name 1 to 6 and 14 to 18. (I) They are numbered as they came: six
    decorations, six wallpapers, six more decorations, so 13 to 18 are `_07` to `_12`. The first number is the
    train's scene and isn't read. Design: `ExecState` keeps the figures, world-gadget reads them as a called
    train spawns, and one changed later goes to the train that stands. A login runs the exec again for steps
    finished before.
  - `CHANGE_AVATAR_COSTUME` (`["10000005", "200501"]`, 601714 and 601715): the outfit goes on that avatar, in the
    dungeon the steps play in, where the outfit page refuses. It has to be owned: the reward of 6031 or 6032,
    which the steps wait for, holds it.
  - `ACTIVE_DAMSELETTE_FREE_MOON_PHASE` (no params, 28 steps): (D) `MoonPhaseTypeExcelConfigData` 20000 lends the
    party level 2, whoever is in it. `DamseletteMoonPhaseAreaMixin`, on the team abilities of areas 70 to 76
    of scene 3 and of scene 102, marks where it works. (C) The client's own texts say the same ("in Nod-Krai
    or the Frost Moon region") and count down a time left. It lasts until the seventh daily reset, by the
    wiki, as the refresh policy the client names (200001) is in no table. Design: `ExecState` keeps the end,
    world-ability tells when a team comes onto that ground, and the game's seam works out the phase, tells the
    client and puts it on the team entity.
  - Found on the way: `SGV_MoonPhaseType` and `SGV_MoonPhaseLevel` were never set on the team entity, and 117
    places in the abilities of Nod-Krai's characters read the level, so none of their moonsign bonuses worked.
    Both are set with every phase now (ACC-191).
  - Open: the end time has no base name in `TeamMoonPhaseChangeNotify`, so the client shows neither the
    popup nor the time left.
- [12-29-2026] (12:25:00) The five execs of the 7.3 data without a handler. Two are built, three stay out. Addresses
  are the 7.3 client's.
  - `UNLOCK_SCENE_MP` (`["103"]`, step 7609623): (D) scene 103 is the only one with `mpType`
    `SCENE_MP_DEFAULT_SINGLE_CAN_UNLOCK_MP`. (C) Its map page asks `FKNNMLFGEPI` (0x717F990): in co-op the host can't
    travel to such a scene unless the list of `SceneMpUnlockNotify` (27304) holds it, and each notify replaces the list.
    (C) The client's texts for 1274 (`MP_SCENE_MP_IS_LOCKED_FIRMAMENT`, the player's own scene) and 1275 (`MP_HOST_...`,
    the host's) say co-op is unavailable in this area until "A Long Day in the Mountains" is completed, so it is closed
    to joiners too, not with scene 1068's 1248. (I) Which answers carry 1274. Design: `ExecState` keeps the scenes, the
    exec is one of the record execs a login runs again, the burst carries the list. Tested: the write, the refusal,
    the login, the join check. The client's side is checked in-game (MP-78).
  - `UNIQUE_RANDOM_QUEST_VAR` (`["1,2,3", "1", "6"]`, step 2503601): (D) each of the three vars picks one of six
    talks, by the values 1 to 6, so both ends count. (I) No two are alike, by the name, or Keita would tell the
    same story twice. Without it the vars stay 0, no talk follows, and commission 44100 never ends.
  - `SET_LIMIT_REGION_STATE` (`["31001001", "0"]`, step 1504301), not built: (C) a region with share type
    `CREATOR` is in force only while `limited_region_info` lists it (unnamed in 7.3: field 10 of
    `PlayerWorldSceneInfo`, 12 of `SceneDataNotify`, 1606 of `PlayerEnterSceneNotify`; read at 0xD6E8F00). We never
    send that list, so the region is already off, which is all this step asks for. It is worth building only with the
    other five such regions, all of scene 100.
  - `ENTER_AQUARIUM_DIVING_DUNGEON` (7470001) and `ADD_ALCHEMY_SIM_CROP` (4014402, 4016001), not built: activities
    2049 and 2029 are over and nothing here runs their dungeons, farm or shop.
  - "Open Door" (option 944 in scene 20180) needs no script function: its group raises the key `220180009` or
    `220180010`, which fails 801401 or 801501, and the client's script of that step asks for the dungeon itself.
- [12-30-2026] 7013 and 7016 start: `CALL_PLAYER_TRAIN_IN_RANGE` needs no producer beyond the call menu. (D) Steps
  701608 and 701326 end by `SnezhnayaTrainCallReq` (24039) inside their range, which world-gadget answers and
  raises `PlayerTrainCalled` for; the trigger gadget 73154028 is not part of either step. `UNBUILT_TRAIN_CALL_GADGET`
  is gone. In-game check under QST-286, not run.
- [12-30-2026] (02:40:00) What blocked quest lines still waited for. Addresses are the 7.3 client's.
  - `EXHIBITION_ACCUMULATE_GT_EQ` of 74025 (Game of the Rich; 74026, 74030 to 74033, 74062, 74063, 74167 and
    74168 follow): the four steps count the Credit Coupons got since the step began. Design: a
    `Server/PlayerExhibition.json` row with the server key `ITEM_GAIN` names the item, and the content adds each gain
    to the step's own counter. That counter starts at 0 with the step, is saved with it and hears neither a payment
    nor another player's bag, so no exhibition value and no reset are needed. All four are rewind steps, which a
    login accepts again: `KeepGain` puts the count back, as the jobs that pay the coupons can't be played twice.
    A rollback in play starts it over. Limit: what comes in while a guest in another world isn't counted, as a guest's
    quests stand still.
  - `AVATAR_FETTER_EQUAL_GREATER` [avatar, level] (76189 to 76192 and 76194 to 76197, Linnea's research): (D)
    `NaturalistHandBookExcelConfigData` names friendship 1, 3 and 5 for her three pages. Checked on `FetterLevelUp` and
    on `AvatarObtained`, which now also checks `PLAYER_HAVE_AVATAR`: until now her first page waited for a relog.
  - `INTELLIGENCE_SHOP_ITEM_HAS_BOUGHT` [goods] and `CURATORIUM_INTELLIGENCE_FINISH_SCAN` [NPC, avatar or 0]: (C) the
    client's own evaluator (0xE3CB1E0) reads the scan's avatar only when the second param isn't 0. The shop and the
    scan are feature-exploration's (069, FEA-431).
- [01-02-2027] (00:40:00) Weather execs (QST-73): `SET_WEATHER_GADGET` and `MODIFY_WEATHER_AREA` also reach the
  dungeon the player is in. 39 execs of the 7.3 quests name an area of a dungeon scene, and official 3.4's limit to
  world and room scenes refused them.
  - `SetDungeonWeatherArea` takes a dungeon's area only, then goes `SetWeatherArea`'s way. Both act in the player's
    own world only, so a guest's quest leaves the host's dungeon alone.
  - In scenes 20238, 20321, 20343, 20348, 20374 and 20385 the area opens but the sky stays, as the pack has no weather
    area shapes there (079 "Weather area shapes").
