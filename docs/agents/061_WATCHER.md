# Human - Watcher

"World / player / features"

"Pure logic, outbox + events"

"Drain to fixpoint after each handler"

"Own schema, modelled on official"

"Design fully, mark newer quests blocked"

"World first"

---

# Agent - Watcher

## Scope

`crates/open-shen-player-watcher`: the generic progress engine every "do X, N times" goal runs on.
Achievements, battle pass missions, activity watchers, world watchers, investigations, reunion
and trial goals are all a `triggerConfig` (type and params) plus a `progress` target in their own
tables; the official server runs them all through one `PlayerWatcherComp`. This plan covers that
engine: watcher registration by owners, the input every event is turned into, the handler table
keyed by trigger type, refreshable (state-driven) and client-reported watchers, global watchers
with their predicates, push tips, stat collectors and record values, persistence, and the catalog
of every trigger type with the event that feeds it and its stage.

Left to owners: what a finished watcher grants and which notify shows it (achievement 067,
activities 062, battle pass 064, exploration and investigations 069). Daily commissions do not use
watchers in 3.4 (their `finishType` progress is 060's). The 7.2 data adds 329 trigger types after
3.4. They follow the same rule as quest types (059): each is recovered from the 7.2 client and
the 7.2 data where its meaning is unambiguous and runs as a handler marked `Recovered`; a type
that cannot be recovered gets no handler, its watchers never progress, and `watcher-report` lists
it. Nothing is guessed.

## Depends on

- 020_ECS_CORE, 021_ECS_PERSIST_MOVE: `Plugin`, `Registrar`, `emit`, `request`, `Outbox`,
  `PlayerPhase`, `PersistEntry`, `changed_on_root`, `WallClock`, `GameData`, `GrantedAbilities`,
  `AbilitySource`. Asked of 020 (agent): `AbilitySource::Watcher`.
- 031_GAME_LOGIN_SAVE: `LoginRank` 2400 (Watcher: `WatcherAllDataNotify`, `PushTipsAllDataNotify`).
- 054_PLAYER_BASIC: `PlayerEvent`, `PlayerEventKind`, `DailyRules`.
- 055_PLAYER_ITEM: `ItemStacks::count`, `item::grant`, `ActionReason::PUSH_TIPS_REWARD`.
- 056_PLAYER_AVATAR: `avatar::count`. 057_PLAYER_TEAM_PROGRESS:
  `team::current_avatar(&World, Entity) -> Option<Guid>`.
- 045_WORLD_ABILITY_ACTIONS: world-gadget's `WatcherProgressAdded { uid, watcher_id }` from
  `ServerFinishWatcherMixin`, routed by 032 to `add_raw` (official `tryAddWatcherProgress`).
- 032_GAME_SEAM: routes from world, quest and 060 events into `WatcherEvent` (below); quest and
  watcher are peers, so quest-fed triggers also cross the seam.
- 017_RESOURCES_TABLES: every table with a `triggerConfig` and `WatcherTriggerType` (every 7.2
  name, string-parsed, `TypeName`, as 058's quest enums).
- Names other plans already use for this crate, kept: 062's `WatcherId` (now a struct carrying
  a `WatcherKind`, below), `WatcherConfig`, `add`, `remove`, `progress`,
  `WatcherProgress { cur, total, .. }`,
  `WatcherProgressed { uid, watcher_id, cur, total, .. }` (the bool `finished` becomes
  `status: WatcherStatus`, which 062 and 067 match on); 068's and 070's
  `report(&mut World, Entity, WatcherTriggerType, param: u32, delta: u32)`.

## Design

### Module layout

```
crates/open-shen-player-watcher/
  Cargo.toml        deps: bevy_ecs, open-shen-ecs, open-shen-player-core, open-shen-proto,
                    open-shen-protobuf, open-shen-resources, open-shen-types, tracing;
                    build: open-shen-protobuf-compiler
  build.rs          compiles proto/save.proto
  proto/save.proto  WatcherCompBin
  proto/schema.lock the blessed save schema
  src/lib.rs        PLUGIN, re-exports, the login burst
  src/state.rs      Watchers, WatcherState, WatcherProgress, WatcherIndex
  src/api.rs        add, remove, progress, report, report_with, finish, add_raw, Step
  src/input.rs      WatcherEvent and its kinds, feed, the PlayerEvent translation
  src/event.rs      WatcherProgressed, PushTipsChanged
  src/table.rs      TriggerHandler, TriggerMode, HANDLERS, handler()
  src/table/        quest.rs item.rs avatar.rs scene.rs equip.rs challenge.rs dungeon.rs world.rs
                    stats.rs
  src/stats.rs      the skill collector, the 1 s interval flags, records, motion times
  src/global.rs     global watchers and predicates
  src/world_watcher.rs  world watchers: every row not disused, live from spawn
  src/push_tips.rs  PushTips, start, the all-data notify, GetPushTipsRewardReq
  src/client.rs     WatcherEventNotify, the change and all-data notifies, the ability grant
  src/persist.rs    the PersistEntry
  src/proto.rs      the generated save messages
  src/report.rs     TypeReport, report(), render_text, render_json
  src/testing.rs    the test harness
```

Not built yet: `table/combat.rs` (no handler of its has its event on main).

### Configs and state

```rust
/// The table a watcher row comes from. Saved by code: never renumber.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum WatcherKind {
    Achievement = 1,      // AchievementExcelConfigData (067)
    Activity = 2,         // NewActivityWatcherConfigData (062)
    BattlePass = 3,       // BattlePassMissionExcelConfigData (064)
    Investigation = 4,    // InvestigationTargetConfigData (069)
    Global = 5,           // GlobalWatcherConfigData (this crate)
    World = 6,            // WorldWatcherConfigData (this crate)
    H5Activity = 7,       // H5ActivityWatcherExcelConfigData (062)
    Reunion = 8,          // ReunionWatcherExcelConfigData (084)
    ReunionV2 = 9,        // ReunionV2WatcherExcelConfigData (084)
    MpPlay = 10,          // MpPlayWatcherConfigData (062)
    TrialAvatar = 11,     // TrialAvatarActivityDataExcelConfigData (062)
    Beyond = 12,          // the Beyond* watcher tables (062)
}

/// A row id is unique only inside its table, so the key carries the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WatcherId { pub kind: WatcherKind, pub id: u32 }
impl WatcherId { pub const fn new(kind: WatcherKind, id: u32) -> Self; }

/// The shared `triggerConfig` plus `progress` of every watcher table row.
#[derive(Clone, Debug, PartialEq)]
pub struct WatcherConfig {
    pub trigger: TypeName<WatcherTriggerType>,
    pub params: [Box<str>; 5],       // paramList, empty strings for unused slots
    pub progress: u32,               // target; 0 is finished at add, as official
}

pub struct WatcherProgress { pub cur: u32, pub total: u32, pub status: WatcherStatus }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WatcherStatus { InProgress, Finished }

pub(crate) struct WatcherState {
    pub config: Arc<WatcherConfig>,
    pub cur: u32,
}

#[derive(Component, Default)]
pub struct Watchers {
    pub(crate) active: BTreeMap<WatcherId, WatcherState>,
    pub(crate) dormant: BTreeMap<WatcherId, u32>,          // saved progress not yet re-added
    pub(crate) finished_global: BTreeSet<u32>,
    pub(crate) announced: Announced,     // runtime: the login burst has listed every watcher
}

#[derive(Component, Default)]
pub(crate) struct WatcherIndex(BTreeMap<WatcherTriggerType, BTreeSet<WatcherId>>);
```

`WatcherStatus` is `Finished` exactly when `cur >= progress`: official `isFinished` keeps no
flag, and `getTotalProgress` has no floor, so a row with no `progress` is finished the moment it
is added and reports so through the add's `WatcherProgressed`.

### Owner API (`api.rs`)

```rust
/// Idempotent: a second add with the same config keeps progress; a different config for a live
/// key is an error! and ignored.
pub fn add(world: &mut World, player: Entity, id: WatcherId, config: &WatcherConfig);
pub fn remove(world: &mut World, player: Entity, id: WatcherId);
/// Official `addWatcher` with `initial_progress`: one not live starts at `cur`, not its save.
pub fn add_from(world: &mut World, player: Entity, id: WatcherId, config: &WatcherConfig,
                cur: u32);
pub fn progress(world: &World, player: Entity, id: WatcherId) -> Option<WatcherProgress>;
/// Leaf entry for the common case: one param slot compared, progress added.
pub fn report(world: &mut World, player: Entity, kind: WatcherTriggerType, param: u32,
              delta: u32);
/// Leaf entry for anything richer: the leaf supplies the match over its own input type.
pub fn report_with<T>(world: &mut World, player: Entity, kind: WatcherTriggerType, input: &T,
                      matcher: fn(&WatcherConfig, &T) -> Option<Step>);
/// `report_with` for a matcher that reads the watcher's vars or progress, as an `_AND` kind does.
pub fn report_with_cx<T>(world: &mut World, player: Entity, kind: WatcherTriggerType, input: &T,
                         matcher: fn(&Cx, &WatcherConfig, &T) -> Option<Step>);
/// A `Leaf` kind's refresh, run on add while unfinished; the leaf owns the records it reads.
pub fn set_leaf_refresh(world: &mut World, kind: WatcherTriggerType, refresh: RefreshFn);

/// Official `ServerFinishWatcher`: finishes a live watcher whatever its progress; unknown ids
/// are ignored at `debug!`.
pub fn finish(world: &mut World, player: Entity, id: WatcherId);
/// Official `tryAddWatcherProgress` for the ability mixin's bare row id: every live kind steps.
pub fn add_raw(world: &mut World, player: Entity, id: u32, delta: u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step { Add(u32), Set(u32), Max(u32) }
```

Ids on the wire are bare `u32` row ids (`WatcherAllDataNotify`, `WatcherChangeNotify`, the
client's reports). The official server kept one id space across tables; 7.2 tables reuse ids, so
the key here carries the kind and the wire uses `id.id`. Only client-mode watchers ever reach the
wire, and 018's pack validation reports a bare id shared by two client-mode rows of different
kinds, the one case where the wire would be ambiguous.

`add` (official `addWatcherAndNotify`): move saved progress from `dormant` when present; index
it; a watcher already at its target fires `WatcherProgressed` at once (a global one then
retires, as official `addWatcher` fires `fireWatcherProgressUpdateEvent`), otherwise a
refreshable kind runs its refresh; send
`WatcherChangeNotify { new_watcher_list: [id.id] }` for every kind, as official, once the login
burst has run (before it, the burst's `WatcherAllDataNotify` covers the watcher). `remove`
(official `delWatcherAndNotify`) undoes each step, drops the progress and sends the id in
`removed_watcher_list` (an id still live under another kind stays in `new_watcher_list`).

Owners re-add their watchers on `PlayerPhase::Login` before rank 2400 runs (all owners' login
hooks run before the burst, 031). A saved watcher no owner re-adds stays dormant and is saved
again, so a feature switched off keeps its players' progress (agent).

### The input enum problem

The official server subscribes each watcher class to one event type of a global event bus that
every component publishes on. Here, the crate cannot name world or leaf events (DAG), and one
enum of every event would have to live below all of them. Solution (agent):

1. Core events this crate can name get typed variants of `WatcherEvent`: everything from
   player-core (direct subscriber), and the world and quest facts 032 routes in as plain data.
2. Leaves call `report` or `report_with` themselves, after their own event, the same way the
   official features call `PlayerWatcherComp::trigger*` (`triggerDoneTowerStars`,
   `triggerSkilledAtRecipe`, about 90 such entry points in 3.4). The leaf owns the match, so the
   watcher crate needs no type from it and no trait.

```rust
/// Built by this crate from PlayerEvent and by 032 routes from world and quest events.
#[derive(Clone, Debug, PartialEq)]
pub enum WatcherEvent {
    QuestFinished { quest_id: QuestId },
    ParentQuestFinished { main_id: MainQuestId },
    ItemsObtained { items: Vec<ItemCount> },
    ItemsLost { items: Vec<ItemCount> },
    ItemUsed { item_id: ItemId, count: u32 },
    LevelUp { old: u32, new: u32 },
    AvatarLevelUp { old: u32, new: u32 },
    AvatarPromoted { old: u32, new: u32 },
    /// Official `KillMonsterEvent`, raised for the killer only.
    MonsterKilled { group_id: GroupId, config_id: ConfigId },
    /// Official `KilledByCertainMonsterEvent`: the killer's describe id, not its monster id.
    AvatarKilled { describe_id: u32 },
    SceneEntered { scene: SceneClass },
    /// Official `UnlockTransPointEvent`, raised once per fresh unlock.
    PointUnlocked { scene_id: SceneId, point_id: PointId },
    /// Official `GalleryTimeUpEvent`, raised for the gallery's players in its scene.
    GalleryTimeUp { gallery_id: u32 },
}
pub enum SceneClass { Dungeon, Other }

/// The seam and this crate's own subscriber call this.
pub fn feed(world: &mut World, player: Entity, event: &WatcherEvent);
```

A variant is added with the first handler its event feeds; the catalog names each event's
source. The original design listed one variant per catalog source (`QuestGlobalVar`,
`TalkFinished`, `DailyTaskFinished`, `AreaUnlocked`, `ChallengeFinished`, `ChestOpened`,
`Gathered`, `GadgetInteracted`, `BossKilledByHate`, the combat stat inputs, `DungeonSettled`,
`ScenePlaySettled` and others); none of them has a handler yet, so none is built.

### Handler table (`table.rs`)

```rust
pub struct TriggerHandler {
    pub kind: WatcherTriggerType,
    pub provenance: Provenance,      // Official (3.4 class) or Recovered (post-3.4, below)
    pub mode: TriggerMode,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provenance { Official, Recovered }

pub enum TriggerMode {
    /// Official ServerWatcher: `step` on each event of kind `on`; a RefreshableServerWatcher
    /// (86 classes in 3.4) also has `refresh`, run on add while unfinished.
    Server { on: EventKind, step: StepFn, refresh: Option<RefreshFn> },
    /// Only the client moves it (official ClientWatcher, 13 trigger types in 3.4).
    Client,
    /// A leaf reports it through report or report_with; no event here. The leaf may install
    /// a refresh with set_leaf_refresh, run on add while unfinished.
    Leaf,
}

pub struct Cx<'w> { pub world: &'w World, pub player: Entity, pub cur: u32 }
pub type StepFn = fn(&Cx, &WatcherConfig, &WatcherEvent) -> Option<Step>;
pub type RefreshFn = fn(&Cx, &WatcherConfig) -> Option<Step>;

pub(crate) static HANDLERS: &[TriggerHandler];     // sorted by kind, test-checked
pub fn handler(kind: WatcherTriggerType) -> Option<&'static TriggerHandler>;
```

`feed` looks up `EventKind -> kinds -> WatcherIndex -> ids`, runs `step` for each, applies the
step, and on any change emits `WatcherProgressed`. A `report` call runs the
same path for one kind, with the default matcher: config param 0 empty or equal to `param`,
`Step::Add(delta)`. A kind with no entry, or a `Leaf` kind reported by nobody, never progresses.

Step application (verified against `BaseWatcher::addProgress`, `tryCorrectProgress`): `Add`
saturates at `u32::MAX`, not the target; `Set` replaces (official `tryCorrectProgress`, which can
lower); `Max` keeps the larger (the raise-only refreshes). A finished watcher still steps, as
official `onBaseEvent` updates it; `WatcherProgressed` goes out on every change (official fires
even on an equal correction; owners dedupe on `status`), and owners with
`isDeleteWatcherAfterFinish` call `remove` themselves.

Param matching follows each official class: id lists are `;` or `,` separated (the data uses
both), `_AND` kinds are refreshable and finish once every listed id is finished, `_OR` kinds add
1 per listed id. The 3.4 param parser (`rewriteAndCheckWatcherParam`) has no decompiled body, so
a class is built only where the field names and the data fix its slots. Quest state is read
through player-core's registered `QuestFinished` and `MainQuestFinished` conds, since quest is a
peer crate.

### Client-reported watchers (`client.rs`)

Client progress is trusted, as the 3.4 server trusted it: only tutorials and a few achievements
use client-mode triggers, and the server has no way to recompute them.

- `WatcherEventNotify { watcher_id, add_progress }`: every active watcher whose `id.id` is
  `watcher_id` and whose handler is `Client` steps by `Step::Add(add_progress)`; none found is
  dropped at `debug!` (official "watcher not exist or is server trigger").
- `WatcherEventTypeNotify { watcher_trigger_type, param_list, add_progress }` (official
  `onWatcherEventTypeNotify`, no response): the type is read by its 3.4 code
  (`WatcherTriggerType::from_code`); every active `Client` watcher of that type whose filled
  params, parsed as numbers in slot order, equal `param_list` steps by `Step::Add(add_progress)`;
  none found is dropped at `debug!`. A param that is not a number never matches. The 3.4 parser
  that builds `param_vec` has no body; the rule is recovered from the 7.2 client, which reports
  global 3010 (`CHANGE_INPUT_DEVICE_TYPE`, params `["2", "", "", "", ""]`) as type 9 with
  `[2]`, and 1026 (`ENTER_AIRFLOW`) and 8001 (`WIND_CRYSTAL`), both all empty, as types 5 and 11
  with no list. Unhandled, 8001 never finished: the client held the camera on every uncollected
  Anemoculus (the gadget's `openWatcher`) and re-sent type 11 each second. The server never fires
  8001 itself: official 3.4 registers `TRIGGER_WIND_CRYSTAL` as a client watcher, and its
  `GatherComp` fires no watcher of that type when the Anemoculus is gathered. Tests: an empty list
  finishes an all-empty watcher with its change notify, a list steps only the watcher whose filled
  params equal it, and other types and server watchers stay put.
- `WatcherEventStageNotify { watcher_id, stage, add_progress }`: same check, staged watchers
  (`COMBAT_MULTICOND_CONFIG_COMMON`), built since in `stage.rs`.
- The `COMBAT_CONFIG_COMMON` ability grant (official `processAbilityGroupOnAddWatcher` and
  `processAbilityGroupOnDelWatcher`): `params[0]` names the level ability the client watches;
  `params[1]` an ability group and `params[2]` an avatar feature tag (the split recovered from the
  7.2 data, see Progress 11-20-2026). While a watcher of the type with a group is in
  `Watchers.active`, the group's target abilities are in `GrantedAbilities` under
  `AbilitySource::Watcher` on each formal and trial avatar of the player that holds the tag (any
  avatar when no tag is given); an empty group grants nothing, as official.
- `WatcherAllDataNotify { watcher_list }` at login lists every live watcher's bare id once, as
  official `notifyAllData`; `WatcherChangeNotify { new_watcher_list, removed_watcher_list }` on
  add and remove after the burst. The 7.2 client reads the lists at 4 and 12 (009), so it learns of
  a watcher enabled mid-session at once.

### Global watchers and push tips (`global.rs`, `push_tips.rs`)

Global watchers are owned by this crate: the 973 rows of `GlobalWatcherConfigData` (120
`isDisuse`, never added). A finished global watcher is never added again. Disabling one (its
predicate stopped holding at login) keeps its progress dormant for a later enable. A row with no
`progress` retires inside its own enable, so the client gets one `WatcherChangeNotify` with it
removed; official lists it new first, since its finish event is queued behind the caller's
notify, and the net is the same.

1. At `PlayerPhase::Login` each row whose `predicateConfigs` all hold is added as
   `WatcherId::new(WatcherKind::Global, row id)` and each that stopped holding is removed (official `tryEnableGlobalWatcher`, `tryDisableGlobalWatcher`);
   a predicate input changing (quest finished, GCG level, current avatar) enables or disables
   only the rows keyed on it, below.
   Predicates: `PREDICATE_QUEST_FINISH` (72 uses), `PREDICATE_CURRENT_AVATAR` (3),
   `PREDICATE_GCG_LEVEL` (2); a row with an unknown predicate stays off. Trailing zeros of each
   param list are stripped, as the official load does (`[35101, 0]` is one param). The login pass
   runs the full AND check; a finished quest (`WatcherEvent::QuestFinished`, through the seam)
   enables every row naming it in a `QUEST_FINISH` predicate without checking the others, as
   official `onFinishQuest`. Quest state is read through player-core's `QuestFinished` cond, not a
   `GlobalFacts` component (agent). Official `checkGlobalWatcherPredicateConfig` needs exactly one
   param for `QUEST_FINISH` and `GCG_LEVEL` and two for `CURRENT_AVATAR`, else the row is off.
   `CURRENT_AVATAR` `[filter type, value]` holds when official `getAvatarFilterParam` of
   `ActiveTeam.current`'s avatar id equals the value: type 1 the avatar id, 2 the row's weapon
   type, 3 the formal avatar's current element, 0 when the player has no formal avatar of that id
   (a trial). `GCG_LEVEL` `[level]` holds from that card game level (player-core's `GcgLevel`
   cond, feature-gcg's evaluator). A current avatar switch (world-scene's `AvatarSwitched`, seam
   to `on_current_avatar_changed`) disables the rows keyed on the old avatar's three filter values
   that the new one's do not share and enables the new one's, with no check of other predicates,
   as official `onChangeAvatar`. A card game level-up (feature-gcg's `GcgLeveledUp`, seam to
   `on_gcg_level_up`) enables each level's rows from `before + 1` to `after`, stopping at the
   first level no row names, as official `onGCGLevelUp`'s `break`.
2. A finished global watcher is recorded in `finished_global` and removed at once, listed as
   removed in its change notify (official `finishGlobalWatcher` runs
   `internalDisableGlobalWatcher`, whose `delWatcher` erases it from the watcher map); every
   `PushTipsConfigData` row with its `watcherId` (1,826 rows) goes to `PushTipsState::Start`, sent
   in `PushTipsChangeNotify` (official `finishGlobalWatcher`, `internalAddPushTips`).
3. `PushTipsReadFinishReq { push_tips_id }`: `Start` to `Read`; response after the change notify.
   Base command 1796, 7.2 cmd id 23199 (009, 11-24-2026).
4. `GetPushTipsRewardReq { push_tips_id_list }` (official `takePushTipsReward`): every id must
   have a row (else 5), a state (else 1505) and not be `Finish` (else -1), or the whole batch is
   refused; `Start` and `Read` both qualify; the rewards are checked together, every tip moves to
   `Finish`, the rewards are granted with `PUSH_TIPS_REWARD`, then one change notify; the
   response echoes the request's list. An unknown reward id refuses the batch with -1.

```rust
pub enum PushTipsState { None = 0, Start = 1, Read = 2, Finish = 3 }
#[derive(Component, Default)]
pub struct PushTips(BTreeMap<u32, PushTipsState>);
impl PushTips {
    pub fn state(&self, push_tips_id: u32) -> PushTipsState;
    /// Every held tip and its state, ascending id.
    pub fn iter(&self) -> impl Iterator<Item = (u32, PushTipsState)> + '_;
}
```

### World watchers (`world_watcher.rs`)

`WorldWatcherConfigData` (147 7.2 rows, 3 `isDisuse`) is post-3.4: neither the 3.4 server nor
the 3.4 or 4.0 data has it, so this design follows the 7.2 data and the 7.2 messages' shapes.
Its rows are open-world goals (offering quests, local legends, the holiday memory book):
`FINISH_QUEST_AND` (54), `COMBAT_CONFIG_COMMON` (47), `FINISH_PARENT_QUEST_AND` (42),
`FINISH_QUEST_OR` (2), `FINISH_DIFF_GALLERY` (1) and `COMBAT_MULTICOND_CONFIG_COMMON` (1). All but
`FINISH_DIFF_GALLERY` run on the existing handlers; that kind has none yet (QST-145's post-3.4
kinds), so its one row, the holiday memory book 100000000, is added but never moves. The combat
rows name a level ability's modifier, whose `ServerFinishWatcherMixin` steps them through
`add_raw` like any other kind.

1. Owner: this crate, as for global watchers. At `PlayerPhase::Spawned` every row not
   `isDisuse` is added as `WatcherId::new(WatcherKind::World, row id)` with its
   `triggerConfig` and `progress` (`add_all`), so a world move re-adds them as achievements do.
   No row has predicates; `condId` is not read (open question 3).
2. A finished world watcher stays live: unlike a global one it is not retired, since its reward
   is taken later (below) and the client reads its progress.
3. The client side (QST-292), recovered from the 7.2 client's world watcher module (009,
   12-01): `WorldWatcherAllDataNotify` (932) clears the client's table and fills it,
   `UpdateWorldWatcherNotify` (20830) and `WorldWatcherInfoUpdateNotify` (6688) upsert into it,
   keyed by `WorldWatcherInfo.watcher_id`; a watcher missing from the table reads as 0 of the
   row's progress, not taken. The take replies (`TakeWorldWatcherRewardRsp` 22676,
   `TakeWorldWatcherRewardBatchRsp` 22037) only show a non-zero retcode's text, so the taken
   flag reaches the client through the notifies alone.
   - The burst (rank 2400) sends `WorldWatcherAllDataNotify` with every row not disused, in id
     order: its current and total progress and the taken flag. `gallery_state_map` stays empty
     (the client stores it, no reader was located).
   - Each `WatcherProgressed` of a `World` watcher after the burst sends `UpdateWorldWatcherNotify`.
   - `TakeWorldWatcherRewardReq` and its batch form take each row as official
     `BaseActivity::takeWatcherReward`: a row missing or disused is `FAIL` (-1), one not finished
     `WORLD_WATCHER_REWARD_NOT_FINISHED` (14451), one taken `WORLD_WATCHER_REWARD_TAKEN` (14452).
     Then the row is marked taken (saved, the `WatcherCompBin` field `taken_world_watcher`) and
     its `rewardID` granted under `ACTION_REASON_TYPE_WORLD_WATCHER` (1206, the 7.2 client's
     code; 7.2 has no batch reason, unlike 3.4's `ACTIVITY_WATCHER_BATCH`).
   - The batch follows official `onActivityTakeWatcherRewardBatchReq`: each listed row is taken
     on its own, one that fails (a row listed twice included) is logged and skipped, the reply
     lists only the taken rows and is `SUCC`; only an empty list is `FAIL`.
   - The single take answers after an `UpdateWorldWatcherNotify` and echoes the id, the batch
     after one `WorldWatcherInfoUpdateNotify` naming each taken row (none when nothing was taken).
   - Item limit: `WorldWatcherRewardedGoalConfigData` names a limit per group, but none of its
     seven names (`ITEM_LIMIT_LOCAL_LEGEND`, `_NORDKALAI_OFFERING_QUEST_REWARD`,
     `_HOLIDAY_MEMORY_BOOK_REWARD` and the rest) has a 3.4 code, so the grant passes under
     `ItemLimitType::NONE`, the neutral fallback, and the table is not loaded
     (079 "Item output limits").
   - Tests: the take's refusals, the grant and the saved flag, the batch's skip and empty list, the
     burst's list and the progress notify, the save round trip. In-game: QST-292's checks.

```rust
/// Every row not disused, added as `WatcherKind::World`; a world move re-adds them.
pub(crate) fn on_spawned(world: &mut World, player: Entity);
/// The burst's list: every row not disused, in id order.
pub(crate) fn all_data(world: &World, player: Entity) -> WorldWatcherAllDataNotify;
/// `UpdateWorldWatcherNotify` for a `World` watcher's change once the burst ran.
pub(crate) fn on_progressed(world: &mut World, event: &WatcherProgressed);
/// The row is marked taken before its reward is granted, as official `takeWatcherReward`.
fn take(world: &mut World, player: Entity, id: u32) -> Result<(), Retcode>;
pub(crate) fn on_take(world: &mut World, ctx: &HandlerCtx, req: TakeWorldWatcherRewardReq)
    -> TakeWorldWatcherRewardRsp;
pub(crate) fn on_take_batch(world: &mut World, ctx: &HandlerCtx, req: TakeWorldWatcherRewardBatchReq)
    -> TakeWorldWatcherRewardBatchRsp;
```

### Stat collectors and records (`stats.rs`)

Official keeps one collector per player, not per watcher, and fires watchers from flags and
records (`player_watcher_comp.cpp`, `skill_stat_collector.cpp`). Every time is the player's game
time (`PausableClock`, official `getPlayerTimeMs`), so a paused game expires nothing.

```rust
/// Official `SkillStatCollector`: the casts of the last 15 s, newest last.
pub(crate) struct SkillStats { casts: VecDeque<(u64, bool)>, last_stepped: BTreeMap<WatcherId, u64> }
pub fn skill_used(world: &mut World, player: Entity, is_energy: bool);
/// Official `RecordValue`, saved; each only ever rises.
pub struct Records { pub max_dash_ms: f32, pub max_fly_ms: f32, pub max_fly_distance: f32,
                     pub max_critical_damage: f32 }
/// Official `tryUpdateMaxCriticalDamage`.
pub fn raise_critical_damage(world: &mut World, player: Entity, damage: f32);
/// Official `TxtConfigMgr::isMonsterAnimal`: the monster row's feature tag group holds 9001.
pub fn is_animal(feature_tags: &FeatureTagGroups, feature_tag_group_id: u32) -> bool;
/// Official `is_*_in_last_time_interval_` and the state set, emptied by the 1 s timer.
pub(crate) struct Interval { last_tick_ms: u64, marks: BTreeSet<Activity>, states: BTreeSet<u32>, .. }
pub enum Activity { Fly, Dash, Climb, Hurt }
pub fn mark(world: &mut World, player: Entity, activity: Activity);
pub fn mark_ability_state(world: &mut World, player: Entity, state: AbilityState);
/// Official `Avatar`'s dash and fly start times, on the avatar entity.
pub struct MotionTimes { .. }
pub fn motion_changed(world: &mut World, player: Entity, avatar: Entity, step: MotionStep);
```

- `skill_used` (official `triggerSkill`): adds the cast, drops those more than 15 s older than
  the newest, and once more than 2 energy skills remain, steps each live
  `USE_ENERGY_SKILL_NUM_TIMELIMIT` watcher whose last step is 15 s or more back and whose p0 is at
  most that count, by 1. The per-watcher last step is runtime only, as official `last_time_ms_`.
  The entry is a `Leaf` this module moves itself, since a step function cannot write it.
- `Interval` (official `triggerAndResetStatusInLastTimeInterval`): a repeating 1 s game-time
  timer per player, started on `Login`, feeds `Interval(activity)` for each activity marked since
  the last tick, then `IntervalAbilityStates` with the set, and clears them. Official's 1 s guard is
  kept but judged on each tick's due time, not when it fired, so a tick firing less late than the one before
  still counts. `FLY`, `DASH`, `CLIMB` and `CUR_AVATAR_HURT` add 1 on theirs;
  `CUR_AVATAR_ABILITY_STATE` adds 1 when p0, a 3.4 `AbilityState` bit, is in the set. The bits
  are 3.4's `ConfigElementType` name table (`ElementWet` 32, `ElementFrozen` 128, `ElementIce`
  0x8000, `ElementFreeze` 0x10000, `ElementElectric` 0x800000, `ElementFire` 0x1000000, and so
  on), the same values the 7.2 client's state enum keeps; a state above 32 bits or newer than 3.4
  has none.
- Records (official `tryUpdateDashRecord`, `tryUpdateFlyRecord`): a strictly larger value is kept
  and feeds `RecordRaised`; the fly ones are skipped while the player is in a transfer.
  `MAX_DASH_TIME` and `MAX_FLY_TIME` set progress to the record, `MAX_FLY_MAP_DISTANCE` likewise
  once it is above 0, on the event and as their refresh (official `tryCorrectProgress`).
- `raise_critical_damage` (official `Creature::doHurt`): the seam calls it on world-combat's
  `CreatureDamaged` with `critical` set, damage above 0 and a monster target that `is_animal`
  refuses, for the hit's `attacker_uid` (official `findOriginalPlayer`). The record is saved in
  `RecordValueBin.max_critical_damage` (4) and feeds `RecordRaised`; `MAX_CRITICAL_DAMAGE` sets
  progress to its whole part once it is above 0, on the event and on add. The animal tag is 9001:
  official keeps `ANIMAL_FEATURE_TAG_ID` in a function static the 3.4 source does not show, and
  in the 7.2 pack 9001 is the one tag all 120 `MONSTER_ENV_ANIMAL` and `MONSTER_FISH` rows carry.
- `ABILITY_STATE_PASS_TIME` (M8): official times a monster's state from the player of its first
  holder's apply entity; 044's `AbilityStatePassed` carries it, timed only on non-animal monsters
  (the seam installs `is_non_animal_monster` as 044's `StateTimerHooks::timed`). The seam calls
  `ability_state_passed(world, player, state, pass_time_ms)` (official
  `triggerAbilityStatePassTime`): above 2999 ms and with a 3.4 bit (`state_code`) it feeds
  `WatcherEvent::AbilityStatePassed { state, pass_time_ms }`; the `Server` entry adds 1 when
  `pass_time_ms >= p1` and the bit is p0.
- `motion_changed` (official `Avatar::setMotionState`, `setIsInDash`, `setIsInFly`,
  `tryTriggerFlyAndDashWatcher`): an accepted `DASH_BEFORE_SHAKE` marks a dash; a kept state that
  changed to `CLIMB` or `CLIMB_JUMP` marks a climb; the dash flag turning on marks a dash and
  starts the dash clock, turning off raises the dash record by the time since; a glide state
  (`FLY`, or the 7.2 client's `FLY_IDLE`, `FLY_SLOW`, `FLY_FAST`: ecs's `is_gliding`) starting
  marks a fly and keeps the start time and position, ending raises the fly records by the time
  and straight distance since. On every accepted change, a running dash or fly older than 2 s
  since its last record raises the record by its time so far.

M8 adds the reaction collector and the
two ability kinds on 043's server-side reactions:

```rust
/// Official `ElementReactionStatCollector`, the last 2 s of reactions; runtime only.
pub(crate) struct ReactionStats { entries: VecDeque<ReactionEntry>,
    last_stepped: BTreeMap<WatcherId, u64> }
/// Official `triggerElementReaction`; `reaction` is the 3.4 `ElementReactionType` code.
pub fn element_reaction(world: &mut World, player: Entity, reaction: u32, target: Entity,
    drop_hp: f32, is_kill: bool);
/// Official `tryRecordCurAvatarHurtByAbility`.
pub fn hurt_by_ability(world: &mut World, player: Entity, ability: &str);
```

- `element_reaction`: adds the entry at the player's game time, drops those more than 2 s older
  than it, and once the window holds more than 2 reactions, kills or damaging ones (drop above
  0.01), steps each live `ELEMENT_REACTION_TIMELIMIT_NUM`, `_KILL_NUM` and `_DAMAGE_NUM` watcher
  whose last step is 2 s or more behind the newest entry: p0 is `type:num` pairs, `,` separated
  (every 7.2 row), and each pair with a num above 0 needs that many distinct targets of the type
  among the window's reactions, kills or damaging ones; all holding, the watcher adds 1 and keeps
  the newest time (official `tryUpdateProgressImpl`). `Leaf` entries this module moves, as
  `USE_ENERGY_SKILL_NUM_TIMELIMIT`. A player with none of the three kinds keeps no window (agent
  pick for the combat hot path: official always collects, so a watcher added within 2 s of a
  reaction would also count it).
- `hurt_by_ability` keeps a name of official's `ALLOW_ABILITY_NAME_SET`, which holds only
  `SceneObj_Storm_Lightning`, in the interval; the tick feeds `IntervalHurtByAbility(name)` per
  kept name, and `CUR_AVATAR_HURT_BY_SPECIFIC_ABILITY` adds 1 when p0's names (`,` or `;`) list it.
- `KILLED_BY_SPECIFIC_ABILITY` adds 1 on `WatcherEvent::KilledByAbility { ability }` when p0's
  names list it (official `triggerKilledBySpecificAbility` from `Avatar::onDie`).
- The seam: 043's `WatchedReaction` reaches `element_reaction` for its uid, a `site: Hit` one only
  on a monster that is neither `MonsterKind::EnvAnimal` nor `is_animal`; a damaging
  `CreatureDamaged` on an avatar with an ability calls `hurt_by_ability`; `AvatarDied` with an
  ability feeds `KilledByAbility`.

`ELEMENT_REACTION` (29 7.2 rows) is no 3.4 type and no watcher row: all 29 are
`RoleCombatExtraLevelTargetExcelConfigData` targets, outside this crate.

### World boss chest takes (M8)

Official `WorldBossRewardWatcher`, a `RefreshableServerWatcher` on `BossChestTakeEvent`, which
`PlayerSceneComp::addBossChestTakeNum` raises for an open-world boss chest take (048's "World boss
chests", 057's `count_boss_chest_take`). The step adds 1. The refresh, with p0
(`is_trace_back`) nonzero, raises progress to the saved total of takes once it is above
(`Step::Max`; the 3.4 decompile reads `addProgress(progress - total)`, an unsigned wrap that only
makes sense as the other way round). `WatcherEvent::BossChestTaken` translates 057's
`PlayerEventKind::BossChestTaken`. Tests: the step and the refresh with p0 on and off.

### Orderings

Within one settle: the owner's notify for a watcher (for example 067's achievement update) comes
after the event that moved it, since `WatcherProgressed` is emitted inside the same drain;
`WatcherChangeNotify` precedes any `WatcherEventNotify` the client could send for the new id;
`PushTipsChangeNotify` follows the event that finished the global watcher.

### Catalog

Stage is when the event's source exists. A watcher progresses only once its owner exists too, so
achievements start at 067's milestone even when their triggers are M5; global watchers and push
tips (tutorial tips) are this crate's own and start at M5.

#### 3.4 triggers fed by core events (148 official events, 3,770 rows)

| Official event | 7.2 uses | Triggers (7.2 uses) | Source here | Stage |
|---|---|---|---|---|
| `FinishQuestEvent` | 779 | `FINISH_QUEST_AND` 584, `FINISH_QUEST_OR` 195 | 058 `QuestStateChanged` (route) | M5 |
| `GroupMarkPlayerActionEvent` | 619 | `GROUP_NOTIFY` 619 | world-group `PlayerActionMarked` from ScriptLib `MarkPlayerAction` (route); built | M5 |
| `ObtainItemEvent` | 378 | `OBTAIN_MATERIAL_NUM` 356, `OBTAIN_ITEM_NUM` 13, `POSSESS_MATERIAL_NUM` 6, `OBTAIN_RELIQUARY_NUM` 3 | 054 `ItemsObtained` | M5 |
| `FinishParentQuestEvent` | 236 | `FINISH_PARENT_QUEST_AND` 208, `FINISH_PARENT_QUEST_OR` 28 | 058 `ParentQuestStateChanged` (route) | M5 |
| `DungeonChallengeSuccessEvent` | 199 | `FINISH_CHALLENGE` 199 | 047 `ChallengeFinished` (route) | M5 |
| `LoseItemEvent` | 107 | `COST_MATERIAL` 107 | 054 `ItemsLost` | M5 |
| `ChestOpenEvent` | 89 | `OPEN_WORLD_CHEST` 78, `OPEN_CHEST_WITH_GADGET_ID` 11 | 048 `ChestOpened` (route); built | M5 |
| `RoundMonsterDieEvent` | 89 | `MONSTER_DIE` 71, `MONSTER_CATEGORY_DIE` 12, `KILL_MONSTER_IN_AREA` 6 | 049 `BossKilledByHate` (route); `MONSTER_DIE` built | M5 |
| `PlayerLoginEvent` | 62 | `LOGIN` 50, `ACCUMULATE_DAILY_LOGIN` 12 | `PlayerPhase::Login` hook | M5 |
| `UnlockTransPointEvent` | 45 | `UNLOCK_TRANS_POINT` 31, `UNLOCK_SPECIFIC_TRANS_POINT` 14 | 054 `PointUnlocked` | M5 |
| `ChallengeFinishEvent` | 44 | `FINISH_CHALLENGE_LEFT_TIME` 31, `FINISH_CHALLENGE_IN_DURATION` 10, `FINISH_ALL_ARENA_CHALLENGE_WATCHER_IN_SCHEDULE` 3 | 047 `ChallengeFinished` (route) | M5 |
| `UseElementEnergyItemEvent` | 41 | `ELEMENT_BALL` 41 | 042 energy orb pickup (route; assumed event) | M5 |
| `UnlockAreaEvent` | 38 | `UNLOCK_AREA` 38 | 054 `AreaUnlocked` | M5 |
| `AvatarPromoteEvent` | 33 | `AVATAR_PROMOTE_EXCLUDING_PLAYER` 25, `AVATAR_PROMOTE` 8 | 054 `AvatarPromoted` | M5 |
| `ElementReactionStatUpdateEvent` | 27 | `ELEMENT_REACTION_TIMELIMIT_KILL_NUM` 21, `ELEMENT_REACTION_TIMELIMIT_NUM` 6, `ELEMENT_REACTION_TIMELIMIT_DAMAGE_NUM` 0 | stat collector, fed by 043 reactions (route) | M5 |
| `InteractConsumeGadgetEvent` | 27 | `UNLOCK_GATE_TEMPLE` 26, `INTERACT_GADGET_WITH_INTERACT_ID` 1 | 048 `GadgetInteracted` (route) | M5 |
| `MonsterBeKilledByHateListEvent` | 25 | `BATTLE_FOR_MONSTER_DIE_OR` 14, `BATTLE_FOR_MONSTER_DIE_AND` 11 | 049 `BossKilledByHate` (route) | M5 |
| `KillMonsterEvent` | 16 | `KILL_GROUP_MONSTER` 14, `KILL_GROUP_SPECIFIC_MONSTER` 2 | 049 `KillMonster` (route) | M5 |
| `WeaponLevelupEvent` | 16 | `SPECIFIED_WEAPON_UPGRADE` 10, `WEAPON_UPGRADE` 6 | 054 `WeaponUpgraded` | M5 |
| `ReliquaryLevelupEvent` | 15 | `RELIQUARY_UPGRADE_EQUAL_RANK_LEVEL` 8, `RELIQUARY_UPGRADE` 7 | 054 `RelicUpgraded` | M5 |
| `AvatarExpeditionFinishEvent` | 13 | `AVATAR_EXPEDITION` 13 | 054 `ExpeditionFinished` | M5 |
| `QuestGlobalVarUpdateEvent` | 13 | `QUEST_GLOBAL_VAR_EQUAL` 13 | 058 `QuestGlobalVarChanged` (route) | M5 |
| `ReliquaryAddExpEvent` | 10 | `ANY_RELIQUARY_UPGRADE` 7, `ANY_RELIQUARY_UPGRADE_NUM` 3 | 054 `RelicUpgraded` | M5 |
| `PlayerWorldLevelLimitUpEvent` | 9 | `WORLD_LEVEL_UP` 9 | 054 `WorldLevelChanged` | M5 |
| `WorldGatherEvent` | 9 | `WORLD_GATHER` 9 | 048 `Gathered` (route) | M5 |
| `WeaponAddExpEvent` | 8 | `ANY_WEAPON_UPGRADE_NUM` 8 | 054 `WeaponUpgraded` | M5 |
| `WeaponPromoteEvent` | 8 | `WEAPON_PROMOTE` 8 | 054 `WeaponPromoted` | M5 |
| `ElementTypeChangeEvent` | 6 | `ELEMENT_TYPE_CHANGE` 6 | 054 `SkillDepotChanged` | M5 |
| `TimeIntervalAbilityStateEvent` | 6 | `CUR_AVATAR_ABILITY_STATE` 6 | 044 `AbilityStateChanged` window (route) | M5 |
| `UseItemEvent` | 6 | `USE_ITEM` 6 | 054 `ItemUsed` | M5 |
| `AvatarLevelupEvent` | 5 | `AVATAR_UPGRADE` 5 | 054 `AvatarLevelUp` | M5 |
| `CombatMulticondConfigCommonEvent` | 5 | `COMBAT_MULTICOND_CONFIG_COMMON` 5 | client report (`WatcherEventTypeNotify`) | M5 |
| `KilledBySpecificAbilityEvent` | 5 | `KILLED_BY_SPECIFIC_ABILITY` 5 | 043 `AvatarDied { ability, .. }`, matched on the ability's name (route) | M5 |
| `WeaponAwakenEvent` | 4 | `SPECIFIED_WEAPON_AWAKEN` 4 | 054 `WeaponRefined` | M5 |
| `WearOrTakeOffEquipEvent` | 4 | `RELIQUARY_SET_NUM` 3, `WEAR_RELIQUARY` 1 | 054 `EquipChanged` | M5 |
| `AbilityStatePassTimeEvent` | 3 | `ABILITY_STATE_PASS_TIME` 3 | 044 `AbilityStatePassed` (route) | M8 |
| `FetterLevelUpdateEvent` | 3 | `FETTER_LEVEL_AVATAR_NUM` 3 | 054 `FetterLevelUp`; built | M5 |
| `KilledByCertainMonsterEvent` | 3 | `KILLED_BY_CERTAIN_MONSTER` 3 | 043 `AvatarDied { killer: Option<Entity>, .. }`, the killer's top owner's creature describe id (route) | M5 |
| `PlayerLevelupEvent` | 3 | `PLAYER_LEVEL` 3 | 054 `LevelUp` | M5 |
| `RecordMaxCriticalDamageUpdateEvent` | 3 | `MAX_CRITICAL_DAMAGE` 3 | record value, fed by 043 `CreatureDamaged` (route) | M5 |
| `PlatformStartMoveEvent` | 2 | `PLATFORM_START_MOVE` 2 | 048 platform start (route; assumed) | M5 |
| `PostEnterSceneEvent` | 2 | `ENTER_SCENE_NOT_DUNGEON` 2 | 041 `SceneEnterDone` (route) | M5 |
| `AvatarSkillOrProudSkillLevelupEvent` | 1 | `UPGRADE_TALENT` 1 | 054 `SkillUpgraded` | M5 |
| `CompleteTalkEvent` | 1 | `TALK_NUM` 1 | 060 `TalkFinished` (route) | M5 |
| `EnterClimateAreaEvent` | 1 | `ENTER_CLIMATE_AREA` 1 | 039 `WorldAreaEntered` (route) | M5 |
| `EnvAnimalEvent` | 1 | `CAPTURE_ENV_ANIMAL_REACH_NUM` 1 | 049 animal event (route; assumed) | M5 |
| `FullSatiationEvent` | 1 | `FULL_SATIATION_TEAM_AVATAR_NUM` 1 | 056 satiation (assumed event) | M5 |
| `GadgetInteractableEvent` | 1 | `GADGET_INTERACTABLE` 1 | 048 `GadgetInteracted` (route) | M5 |
| `KillGadgetsBySpecificSkillEvent` | 1 | `KILL_GADGETS_BY_SPECIFIC_SKILL` 1 | 043 `CreatureDied` with its `attack_tag` (route) | M5 |
| `RecordMaxDashTimeUpdateEvent` | 1 | `MAX_DASH_TIME` 1 | record value, fed by motion (route; assumed) | M5 |
| `RecordMaxFlyMapDistanceUpdateEvent` | 1 | `MAX_FLY_MAP_DISTANCE` 1 | record value, fed by motion (route; assumed) | M5 |
| `RecordMaxFlyTimeUpdateEvent` | 1 | `MAX_FLY_TIME` 1 | record value, fed by motion (route; assumed) | M5 |
| `ShieldSourceNumUpdateEvent` | 1 | `SHIELD_SOURCE_NUM` 1 | 044 ability state (route) | M5 |
| `SitDownEvent` | 1 | `SIT_DOWN_IN_POINT` 1 | 048 `GadgetInteracted` seat (route) | M5 |
| `SkillStatUpdateEvent` | 1 | `USE_ENERGY_SKILL_NUM_TIMELIMIT` 1 | stat collector, fed by 043 `SkillCast` (route) | M5 |
| `TeleportWithCertainPortalEvent` | 1 | `TELEPORT_WITH_CERTAIN_PORTAL` 1 | 041 transfer (route; assumed) | M5 |
| `TimeIntervalClimbEvent` | 1 | `CLIMB` 1 | 040 motion window (route; assumed) | M5 |
| `TimeIntervalDashEvent` | 1 | `DASH` 1 | 040 motion window (route; assumed) | M5 |
| `TimeIntervalFlyEvent` | 1 | `FLY` 1 | 040 motion window (route; assumed) | M5 |
| `TimeIntervalHurtByAbilityEvent` | 1 | `CUR_AVATAR_HURT_BY_SPECIFIC_ABILITY` 1 | 043 `CreatureDamaged` window (route) | M5 |
| `TimeIntervalHurtEvent` | 1 | `CUR_AVATAR_HURT` 1 | 043 `CreatureDamaged` window (route) | M5 |
| `UnlockScenePointEvent` | 1 | `UNLOCK_SCENE_POINT` 1 | 054 `PointUnlocked` | M5 |
| `AvatarExpeditionStartEvent` | 0 | `START_AVATAR_EXPEDITION` 0 | 054 `ExpeditionStarted` | M5 |
| `ObtainAvatarEvent` | 0 | `OBTAIN_AVATAR` 0 | 054 `AvatarObtained`; built on the slot order the human ruled (open question 1) | M5 |
| `DailyTaskRewardEvent` | 40 | `DAILY_TASK` 40 | 060 `DailyTaskFinished` (route); built | M5+ |
| `MainCoopSavePointAndEvent` | 37 | `MAIN_COOP_SAVE_POINT_AND` 37 | 060 `MainCoopSavePoint` (route) | M5+ |
| `DailyTaskVarUpdateEvent` | 7 | `DAILY_TASK_VAR_EQUAL` 7 | 060 `DailyTaskVarChanged` (route) | M5+ |
| `MainCoopVarEqualEvent` | 2 | `MAIN_COOP_VAR_EQUAL` 2 | 060 `MainCoopSavePoint` vars (route) | M5+ |
| `MainCoopSavePointOrEvent` | 1 | `MAIN_COOP_SAVE_POINT_OR` 1 | 060 `MainCoopSavePoint` (route) | M5+ |
| `MpKillMonsterNumEvent` | 61 | `MP_KILL_MONSTER_NUM` 54, `MP_KILL_MONSTER_ID_NUM` 7 | 049 `BossKilledByHate` with several uids (route); built | M6 |
| `MpAreaGatherTimesEvent` | 3 | `STEAL_FOOD_TIMES` 3 | 048 `Gathered` in co-op (route) | M6 |
| `FinishDungeonEvent` | 71 | `FINISH_DUNGEON` 61, `FINISH_DUNGEON_AND_CHALLENGE_REMAIN_TIME_GREATER_THAN` 6, `TAKE_DUNGEON_FIRST_PASS_REWARD` 4, `LEVEL_AVATAR_FINISH_DUNGEON_COUNT` 0 | 054 `DungeonFinished`; `FINISH_DUNGEON` and `TAKE_DUNGEON_FIRST_PASS_REWARD` built | M7 |
| `DoneTowerStarsEvent` | 42 | `TOWER_STARS_NUM` 41, `DONE_TOWER_STARS` 1 | 070 `report` | M7 |
| `FinishTowerLevelEvent` | 11 | `FINISH_TOWER_LEVEL` 11 | 070 `report` | M7 |
| `WeeklyBossKillEvent` | 9 | `WEEKLY_BOSS_KILL` 9 | 054 `DungeonFinished` (built); the open-world kill needs the config id on 049 `BossKilledByHate` | M7 |
| `DoneTowerUnhurtEvent` | 3 | `DONE_TOWER_UNHURT` 3 | 070 `report` | M7 |
| `MpDungeonSucceedEvent` | 3 | `MP_DUNGEON_TIMES` 3 | 054 `DungeonFinished` of a co-op run; built | M7 |
| `BossChestTakeEvent` | 2 | `WORLD_BOSS_REWARD` 2 | 057 `BossChestTaken`, an open-world boss chest take (M8, see "World boss chest takes") | M7 |
| `DoneDungeonWithSameElementAvatarsEvent` | 1 | `DONE_DUNGEON_WITH_SAME_ELEMENT_AVATARS` 1 | 050 `DungeonSettled` (route) | M7 |
| `DoneTowerGadgetUnhurtEvent` | 1 | `DONE_TOWER_GADGET_UNHURT` 1 | 070 `report` | M7 |
| `DungeonEntryChangeToBeExploredEvent` | 1 | `DUNGEON_ENTRY_TO_BE_EXPLORED` 1 | 050 entry state (route) | M7 |
| `DoGachaEvent` | 55 | `GACHA_NUM` 55 | 063 `report_with` | M8+ |
| `ScenePlayBattleSettleEvent` | 33 | `MP_PLAY_GROUP_STATISTIC` 18, `MP_PLAY_BATTLE_WIN` 15 | 051 `ScenePlayBattleSettled` (route); built | M8+ |
| `OfferingLevelupEvent` | 31 | `OFFERING_LEVEL` 31 | 069 `report_with`, refresh via `set_leaf_refresh` | M8+ |
| `GCGChallengeProgressEvent` | 24 | `GCG_CHALLENGE_PROGRESS` 24 | 074 `report_with_cx` from the settle's per-controller stats; built | M8+ |
| `PlayerCookEvent` | 24 | `DO_COOK` 24 | 068 `report_with` | M8+ |
| `FinishBlossomProgressEvent` | 23 | `FINISH_SPECIFED_TYPE_BLOSSOM_NUM` 11, `FINISH_BLOSSOM_PROGRESS` 6, `FINISH_BLOSSOM_GROUP_VARIABLE_GT` 4, `FINISH_SPECIFED_TYPE_BLOSSOM_CLIMATE_METER` 2 | 069 `report` | M8+ |
| `HomeArrangementFurnitureEvent` | 18 | `ARRANGEMENT_FURNITURE_COUNT` 7, `HOME_COMFORT_LEVEL` 4, `FURNITURE_SUITE_TYPE` 3, `HOME_MODULE_COMFORT_VALUE` 3, `ARRANGEMENT_FURNITURE` 1 | 075 `report_with`, refresh via `set_leaf_refresh` | M8+ |
| `CityLevelupEvent` | 13 | `CITY_LEVEL_UP` 13 | 069 `report_with`, refresh via `set_leaf_refresh` | M8+ |
| `PlayerBuyShopEvent` | 11 | `BUY_SHOP_GOODS_COUNT` 6, `BUY_SHOP_GOODS` 3, `BUY_SHOP_GOODS_AND` 1, `BUY_SHOP_ITEM_ID` 1 | 064 `report_with`, `_AND` through `report_with_cx` | M8+ |
| `PlayerForgeEvent` | 11 | `DO_FORGE` 9, `FORGE_WEAPON` 2 | 068 `report_with` | M8+ |
| `CustomDungeonOfficialCoinEvent` | 10 | `CUSTOM_DUNGEON_OFFICIAL_COIN` 10 | 073 `report` | M8+ |
| `HomeCoinEvent` | 10 | `HOME_COIN` 10 | 075 `report` | M8+ |
| `HomeFieldGatherEvent` | 9 | `HOME_FIELD_GATHER_COUNT` 9 | 075 `report_with`; built | M8+ |
| `FishingSuccEvent` | 8 | `FISHING_SUCC_NUM` 8 | 069 `report` | M8+ |
| `FurnitureMakeEvent` | 8 | `FURNITURE_MAKE` 8 | 075 `report` | M8+ |
| `GCGCoinEvent` | 7 | `GCG_OBTAIN_COIN` 7 | 074 `report`; not built, 3.4 never raises the event | M8+ |
| `GCGLevelSettleEvent` | 7 | `GCG_WORLD_CHALLENGE_TOTAL_STAR_NUM` 4, `GCG_FINISH_HARD_CHARACTER_CHALLENGE` 1, `GCG_FINISH_NORMAL_BOSS_CHALLENGE` 1, `GCG_FINISH_HARD_BOSS_CHALLENGE` 1 | 074 `report_with_cx`, refresh via `set_leaf_refresh`; built, the hard character count stays 0 until 074's stage 2 unlocks tavern characters | M8+ |
| `HomeLevelEvent` | 7 | `HOME_LEVEL` 7 | 075 `report` | M8+ |
| `OpenBlossomChestEvent` | 7 | `OPEN_BLOSSOM_CHEST` 7 | 069 `report` | M8+ |
| `PlayerCombineEvent` | 7 | `COMBINE_ITEM` 6, `DO_COMBINE` 1 | 068 `report_with` | M8+ |
| `UnlockFurnitureEvent` | 7 | `UNLOCK_FURNITURE_COUNT` 7 | 075 `report` | M8+ |
| `GCGAddCardEvent` | 6 | `GCG_OBTAIN_CARD` 3, `GCG_OBTAIN_CHARACTER_CARD` 3 | 074 `report_with_cx`, refresh via `set_leaf_refresh`; built | M8+ |
| `HomeAvatarEventRewardGetEvent` | 6 | `HOME_AVATAR_REWARD_EVENT_ALL_COUNT` 6, `HOME_AVATAR_REWARD_EVENT_COUNT` 0 | 075 `report` | M8+ |
| `HomeAvatarTalkEvent` | 6 | `HOME_AVATAR_TALK_FINISH_ALL_COUNT` 6, `HOME_AVATAR_TALK_FINISH_COUNT` 0 | 075 `report` | M8+ |
| `OfficialCustomDungeonFinishEvent` | 6 | `FINISH_CUSTOM_DUNGEON_OFFICIAL` 6 | 073 `report` | M8+ |
| `CaptureSuccEvent` | 5 | `CAPTURE_ANIMAL` 5 | server entry on `AnimalCaptured`, fed by the game seam's capture; built on the layout the human ruled (072 Open questions) | M8+ |
| `CityReputationFinishRequest` | 5 | `CITY_REPUTATION_FINISH_REQUEST` 5 | 069 `report` | M8+ |
| `CityReputationLevelup` | 5 | `CITY_REPUTATION_LEVEL` 5 | 069 `report` | M8+ |
| `HomeGatherEvent` | 5 | `HOME_GATHER_COUNT` 5 | 075 `report_with`; built | M8+ |
| `UnlockRecipeEvent` | 5 | `UNLOCK_RECIPE` 4, `UNLOCK_SPECIFIC_RECIPE_OR` 1 | 068 `report_with`, refreshes via `set_leaf_refresh` | M8+ |
| `GalleryTimeUpEvent` | 4 | `BOUNCE_CONJURING_FINISH_COUNT` 4 | 051 `GallerySettled` (route) | M8+ |
| `EnterVehicleEvent` | 3 | `ENTER_VEHICLE` 3 | 048 `VehicleEntered` (route; 3.4 type codes only); built | M8+ |
| `HomeAvatarShowInEvent` | 3 | `HOME_AVATAR_IN_COUNT` 3, `HOME_AVATAR_IN` 0 | 075 `report` | M8+ |
| `HomeBgmUnlockEvent` | 3 | `HOME_UNLOCK_BGM_COUNT` 3 | 075 `report` | M8+ |
| `HomeLimitedShopBuyEvent` | 3 | `HOME_LIMITED_SHOP_BUY` 3 | 075 `report` | M8+ |
| `ObtainWoodEvent` | 3 | `OBTAIN_WOOD_TYPE` 2, `OBTAIN_WOOD_COUNT` 1 | 075 `report` | M8+ |
| `PlaceMiracleRingEvent` | 3 | `PLACE_MIRACLE_RING` 3 | 072's seam `report_with` (one each); built | M8+ |
| `PlayerEnterHomeEvent` | 3 | `ENTER_SELF_HOME` 3 | 075 `report` | M8+ |
| `ScenePlayBattleSettleResultEvent` | 3 | `REACH_MP_PLAY_SCORE` 2, `REACH_MP_PLAY_RECORD` 1 | 051 `ScenePlayBattleSettled` (route, a win only); built | M8+ |
| `SkilledAtRecipeEvent` | 3 | `SKILLED_AT_RECIPE` 3 | 068 `report_with`, refresh via `set_leaf_refresh` | M8+ |
| `ExitVehicleEvent` | 2 | `VEHICLE_DURATION` 2 | 048 `VehicleExited` (route; 3.4 type codes only); built | M8+ |
| `GCGAddCardProficiencyEvent` | 2 | `GCG_FULL_PROFICIENCY_CHARACTER_NUM` 2 | 074 `report_with_cx`, refresh via `set_leaf_refresh`; built | M8+ |
| `GCGFinishWeekChallengeEvent` | 2 | `GCG_FINISH_WEEK_CHALLENGE` 2 | 074 `report_with`; built | M8+ |
| `GCGUnlockCardFaceEvent` | 2 | `GCG_UNLOCK_CHARACTER_GOLD_FACE_NUM` 2, `GCG_UNLOCK_GOLD_FACE_NUM` 0 | 074 `report_with_cx`, refresh via `set_leaf_refresh`; built | M8+ |
| `HomeAvatarFetterGetEvent` | 2 | `HOME_AVATAR_FETTER_GET` 2 | 075 `report` | M8+ |
| `KillMonstersWithoutVehicleEvent` | 2 | `KILL_MONSTERS_WITHOUT_VEHICLE` 2 | 049 `BossKilledByHate` to each hater riding nothing (route); built | M8+ |
| `PlayerCompoundEvent` | 2 | `DO_COMPOUND` 2 | 068 `report_with` | M8+ |
| `CreateCustomDungeonEvent` | 1 | `CREATE_CUSTOM_DUNGEON` 1 | 073 `report` | M8+ |
| `EnterHomeRoomEvent` | 1 | `HOME_ENTER_ROOM` 1 | 075 `report` | M8+ |
| `FishingFailEvent` | 1 | `FISHING_FAIL_NUM` 1 | 069 `report` | M8+ |
| `FishingShockEvent` | 1 | `SHOCK_FISH_NUM` 1 | 069 `report` | M8+ |
| `GCGSaveDeckEvent` | 1 | `GCG_VALID_DECK_NUM` 1 | 074 `report_with_cx`, refresh via `set_leaf_refresh`; built | M8+ |
| `MiracleRingDeliverItemEvent` | 1 | `MIRACLE_RING_DELIVER_ITEM` 1 | 072's seam `report_with` (one each); built | M8+ |
| `MiracleRingTakeRewardEvent` | 1 | `MIRACLE_RING_TAKE_REWARD` 1 | 072's seam `report_with` (one each); built | M8+ |
| `MusicGameSaveUgcEvent` | 1 | `MUSIC_GAME_SAVE_UGC` 1 | 073 `report` | M8+ |
| `MusicGameSettleOthersUgcEvent` | 1 | `MUSIC_GAME_SETTLE_OTHERS_UGC` 1 | 073 `report` | M8+ |
| `PlayCustomDungeonEvent` | 1 | `PLAY_OTHER_CUSTOM_DUNGEON` 1 | 073 `report` | M8+ |
| `PublishCustomDungeonEvent` | 1 | `PUBLISH_CUSTOM_DUNGEON` 1 | 073 `report` | M8+ |
| `RoutineFinishEvent` | 1 | `FINISH_ROUTINE` 1 | 069 `report` | M8+ |
| `UnlockCodexEvent` | 1 | `UNLOCK_SPECIFIC_ANIMAL_CODEX` 1 | 067 `report` | M8+ |
| `VehicleDashEvent` | 1 | `VEHICLE_DASH` 1 | 042 `AvatarMotionChanged` leaving a skiff dash, 048 `rider_vehicle_type`, and 048 `VehicleDashEnded` from the vehicle's own move (route); built | M8+ |
| `VehicleFriendsEvent` | 1 | `VEHICLE_FRIENDS` 1 | 048 `VehicleEntered` of a swap (route); built | M8+ |
| `VehicleKilledEvent` | 1 | `VEHICLE_KILLED_BY_MONSTER` 1 | 051 vehicle (route; assumed) | M8+ |
| `FishingEmptyPoolEvent` | 0 | `EMPTY_FISH_POOL` 0 | 069 `report` | M8+ |
| `HomeDoPlantEvent` | 0 | `HOME_DO_PLANT` 0 | 075 `report`; built | M8+ |
| `RandTaskFinishEvent` | 0 | `RAND_TASK` 0 | 060 random task finish (route); built | M8+ |
| `UnlockForgeEvent` | 0 | `UNLOCK_SPECIFIC_FORGE_OR` 0 | 068 `report_with` (param 0, the one field of its param struct); built | M8+ |

#### 3.4 client triggers (963 rows, M5, through the client notifies)

`COMBAT_CONFIG_COMMON` 509, `GENERAL_GADGET_OR` 209, `NEW_MONSTER` 159, `GENERAL_GADGET` 75,
`NEW_AFFIX` 4, `ENTER_AIRFLOW` 1, `CHANGE_INPUT_DEVICE_TYPE` 1, `PAIMON_ANGRY_VOICE_EASTER_EGG` 1,
`WIND_CRYSTAL` 1, `TAKE_PHOTO` 1, `FISHING_KEEP_BONUS` 1, `GCG_SHARE_DECK` 1, `ELEMENT_VIEW` 0.

#### 3.4 activity triggers (96 official events, 1,427 rows, M8+, 062 calls `report_with`)

`ExhibitionAccumulableValueEvent` (`EXHIBITION_ACCUMULABLE_VALUE` 119);
`FleurFairMusicGameSettleEvent` (`FLEUR_FAIR_MUSIC_GAME_REACH_SCORE` 79); `SumoGallerySettleEvent`
(`SUMO_STAGE_SCORE_REACH` 72, `SUMO_TOTAL_MAX_SCORE_REACH` 5);
`ExhibitionReplaceableValueSettleNumEvent` (`EXHIBITION_REPLACEABLE_VALUE_SETTLE_NUM` 66);
`CrystalLinkDungeonSettleEvent` (`CRYSTAL_LINK_LEVEL_SCORE_REACH` 61,
`CRYSTAL_LINK_TOTAL_MAX_SCORE_REACH` 2); `GroupSummerTimeSprintBoatReachPointsEvent`
(`GROUP_SUMMER_TIME_SPRINT_BOAT_REACH_POINTS` 37); `BrickBreakerDungeonLevelFinishEvent`
(`BRICK_BREAKER_DUNGEON_LEVEL_SCORE` 28, `BRICK_BREAKER_FINISH_DUNGEON_LEVEL` 6,
`BRICK_BREAKER_DUNGEON_LEVEL_COMBO` 3, `BRICK_BREAKER_DUNGEON_LEVEL_ELEM_REACTION` 0,
`BRICK_BREAKER_DUNGEON_LEVEL_BALL_ELEM_REACTION` 0); `BrickBreakerWorldLevelFinishEvent`
(`BRICK_BREAKER_WORLD_LEVEL_SCORE` 18, `BRICK_BREAKER_FINISH_WORLD_LEVEL` 7,
`BRICK_BREAKER_WORLD_LEVEL_COMBO` 6, `BRICK_BREAKER_WORLD_LEVEL_ELEM_REACTION` 2,
`BRICK_BREAKER_WORLD_LEVEL_BALL_ELEM_REACTION` 0); `FungusFighterTrainingNewRecordScoreEvent`
(`FUNGUS_FIGHTER_TRAINING_REACH_SCORE` 32); `GalleryElectroherculesBattleSettleEvent`
(`ELECTROHERCULES_BATTLE_FINISH_LEVEL` 32); `CollectSetOfReadingsEvent` (`COLLECT_SET_OF_READINGS`
30); `EffigyChallengeV2FinishRoomEvent` (`EFFIGY_CHALLENGE_V2_FINISH_ROOM` 29);
`InstableSprayScoreEvent` (`INSTABLE_SPRAY_REACH_SCORE` 26); `DuelHeartGallerySettleEvent`
(`DUEL_HEART_FINISH_LEVEL` 25); `MechanicusDungeonSettleEvent` (`MECHANICUS_KILL_MONSTER` 7,
`MECHANICUS_BUILDING_POINT` 6, `MECHANICUS_BATTLE_DIFFICULT_ESCAPE` 6, `MECHANICUS_DIFFICULT` 3,
`MECHANICUS_DIFFICULT_EQ` 1, `MECHANICUS_BATTLE_END` 1); `ActivityScoreExceedValueEvent`
(`ACTIVITY_SCORE_EXCEED_VALUE` 23); `FinishRogueDiaryStageEvent` (`FINISH_ROGUE_DIARY_STAGE` 23);
`MuqadasPotionLevelWeaknessNumEvent` (`MUQADAS_POTION_LEVEL_WEAKNESS_NUM` 23);
`GroupFlightChallengeReachPointsEvent` (`GROUP_FLIGHT_CHALLENGE_REACH_POINTS` 22);
`FleurFairDungeonFinishEvent` (`FLEUR_FAIR_DUNGEON_FINISH_WITH_GROUP_VARIABLE` 12,
`FLEUR_FAIR_DUNGEON_FINISH_IN_LIMIT_TIME` 4, `FLEUR_FAIR_DUNGEON_FINISH_KEEP_ENERGY` 4,
`FLEUR_FAIR_DUNGEON_FINISH_WITH_BUFF_NUM` 2); `GalleryBuoyantCombatSettleEvent`
(`GALLERY_BUOYANT_COMBAT_REACH_SCORE` 21); `GalleryGravenInnocenceRaceScoreEvent`
(`GRAVEN_INNOCENCE_RACE_REACH_SCORE` 21); `MuqadasPotionLevelScoreEvent`
(`MUQADAS_POTION_LEVEL_SCORE` 21); `MuqadasPotionLevelOnceWeaknessNumEvent`
(`MUQADAS_POTION_LEVEL_ONCE_WEAKNESS_NUM` 21); `FungusFighterCultivateFungusEvent`
(`FUNGUS_FIGHTER_CULTIVATE_FUNGUS` 21); `LunaRiteSearchEvent` (`LUNA_RITE_SEARCH` 20);
`GravenInnocenceCampFinishLevelEvent` (`GRAVEN_INNOCENCE_CAMP_FINISH_LEVEL` 20);
`IslandPartyReachScoreEvent` (`ISLAND_PARTY_REACH_SCORE` 19); `IrodoriMasterLevelEvent`
(`IRODORI_FINISH_MASTER_STAGE` 18); `IrodoriChessSettleNewRecordEvent`
(`IRODORI_CHESS_STAGE_REACH_SCORE` 18); `TeamChainStageSuccessFinishEvent` (`TEAM_CHAIN_SCORE_REACH`
16, `TEAM_CHAIN_FINISH_STAGE_CNT` 1); `PotionStageLevelPassEvent` (`POTION_STAGE_OBTAIN_MEDAL_NUM`
12, `POTION_STAGE_LEVEL_PASS_NUM` 4); `SpiceMakeFormulaTimesEvent` (`SPICE_MAKE_FORMULA_TIMES` 16);
`VintageFinishCampEvent` (`VINTAGE_FINISH_CAMP` 16); `VintageMarketCoinAChangeEvent`
(`VINTAGE_MARKET_COIN_A` 16); `CoinCollectGalleryFinishEvent` (`COIN_COLLECT_RESULT_REACH` 16);
`MpPlayBattleSettleEvent` (`CRUCIBLE_ELEMENT_SCORE` 12, `CRUCIBLE_WORLD_LEVEL_SCORE` 3);
`GalleryFishSettleEvent` (`GALLERY_FISH_REACH_SCORE` 15); `SpiceMakeFormulaSuccessfulTimesEvent`
(`SPICE_MAKE_FORMULA_SUCCESSFUL_TIMES` 14); `GalleryBalloonSettleEvent`
(`GALLERY_BALLOON_REACH_SCORE` 13); `GalleryFallSettleEvent` (`GALLERY_FALL_REACH_SCORE` 13);
`BartenderChallengeModuleLevelScoreEvent` (`BARTENDER_CHALLENGE_MODULE_LEVEL_SCORE` 13);
`LanV3ShadowFinishLevelEvent` (`LAN_V3_SHADOW_FINISH_LEVEL` 13); `GalleryTriathlonScoreEvent`
(`GALLERY_TRIATHLON_REACH_SCORE` 12); `GallerySalvageSettleEvent` (`GALLERY_SALVAGE_REACH_SCORE`
12); `FinishRogueDiaryStageRoundEvent` (`FINISH_ROGUE_DIARY_STAGE_ROUND` 12);
`GravenInnocencePhotoFinishEvent` (`GRAVEN_INNOCENCE_PHOTO_COMPLETE_NUM` 12);
`FungusFighterCaptureFungusEvent` (`FUNGUS_FIGHTER_CAPTURE_FUNGUS` 11); `TakeGeneralRewardEvent`
(`TAKE_GENERAL_REWARD` 10); `CrucibleSubmitBall` (`CRUCIBLE_SUBMIT_BALL` 10);
`DeliverItemToSalesmanEvent` (`DELIVER_ITEM_TO_SALESMAN` 9); `ChessDungeonSettleEvent`
(`CHESS_DUNGEON_ADD_SCORE` 5, `CHESS_KILL_MONSTERS` 2, `CHESS_COST_BUILDING_POINTS` 2);
`RogueDungeonSettleEvent` (`ROGUE_FINISH_WITHOUT_USING_SPRING_CELL` 3,
`ROGUE_FINISH_WITH_AVATAR_NUM_LESS_THAN` 3, `ROGUE_FINISH_NO_AVATAR_DEAD` 2,
`ROGUE_FINISH_WITH_AVATAR_ELEMENT_TYPE_NUM_LESS_THAN` 1, `ROGUE_FINISH_ALL_CHALLENGE_CELL` 0);
`MechanicusLevelupGearEvent` (`MECHANICUS_LEVELUP_GEAR` 8); `MechanicusBattleEndEvent`
(`MECHANICUS_BATTLE_END_GEAR_MORE_THAN` 3, `MECHANICUS_BATTLE_DIFFICULT_GEAR_NUM` 3,
`MECHANICUS_BATTLE_END_PURE_GEAR_DAMAGE` 1, `MECHANICUS_BATTLE_DIFFICULT_GEAR_ID_NUM` 1,
`MECHANICUS_BATTLE_END_BUILD_GEAR_MORE_THAN` 0); `GalleryBounceConjuringSettleEvent`
(`BOUNCE_CONJURING_SCORE` 7); `MechanicusBattleScoreEvent` (`MECHANICUS_DIFFICULT_SCORE` 6);
`PotionStageScoreChangeEvent` (`POTION_STAGE_REACH_TOTAL_SCORE` 6); `SpiceGiveFoodTimesEvent`
(`SPICE_GIVE_FOOD_TIMES` 6); `RogueShikigamiUpgradeEvent` (`ROGUE_SHIKIGAMI_UPGRADE` 5);
`IrodoriFinishFlowerThemeEvent` (`IRODORI_FINISH_FLOWER_THEME` 5); `BlessingExchangePicEvent`
(`BLESSING_EXCHANGE_PIC_NUM` 4); `IrodoriFinishPoetryThemeEvent` (`IRODORI_FINISH_POETRY_THEME` 4);
`MechanicusUnlockGearEvent` (`MECHANICUS_UNLOCK_GEAR` 3); `PlantFlowerCommonObtainFlowerEvent`
(`PLANT_FLOWER_COMMON_OBTAIN_FLOWER_TYPE` 3); `VintageHuntingScoreEvent` (`VINTAGE_HUNTING_SCORE`
3); `VintageCollectDecorationNumEvent` (`VINTAGE_COLLECT_DECORATION_NUM` 3);
`EffigyChallengeScoreEvent` (`EFFIGY_CHALLENGE_SCORE` 2); `ActivityExpeditionFinishEvent`
(`ACTIVITY_EXPEDITION_FINISH` 2); `ChannellerSlabLoopDungeonScoreEvent`
(`ACTIVITY_CHANNELLER_SLAB_LOOP_DUNGEON_TOTAL_SCORE` 2); `TreasureMapDoneRegionEvent`
(`TREASURE_MAP_DONE_REGION` 2); `GearFinishJigsawPictureEvent` (`GEAR_FINISH_JIGSAW_PICTURE` 2);
`VintageHuntingFinishBossEvent` (`VINTAGE_HUNTING_FINISH_BOSS` 2);
`VintageHuntingFinishBossInTimeEvent` (`VINTAGE_HUNTING_FINISH_BOSS_IN_TIME` 2);
`ActivityChannellerSlabFinishAllCampEvent` (`ACTIVITY_CHANNELLER_SLAB_FINISH_ALL_CAMP` 1);
`ActivityChannellerSlabFinishAllOneoffDungeonEvent`
(`ACTIVITY_CHANNELLER_SLAB_FINISH_ALL_ONEOFF_DUNGEON` 1); `GroupVariableSetValueToEvent`
(`GROUP_VARIABLE_SET_VALUE_TO` 1); `CrucibleSubmitMaxBall` (`CRUCIBLE_MAX_BALL` 1);
`CrucibleMaxElementScore` (`CRUCIBLE_MAX_SCORE` 1); `SeaLampMiniQuestFinishEvent`
(`SEA_LAMP_MINI_QUEST` 1); `FleurFairDungeonMissionFinishEvent` (`FLEUR_FAIR_DUNGEON_MISSION_FINISH`
1); `RogueMonsterDieDieEvent` (`ROGUE_KILL_MONSTER_NUM` 1); `BuoyantCombatReachNewScoreLevelEvent`
(`BUOYANT_COMBAT_REACH_NEW_SCORE_LEVEL` 1); `PlantFlowerSetWishEvent` (`PLANT_FLOWER_SET_WISH` 1);
`PlantFlowerGiveFlowerEvent` (`PLANT_FLOWER_GIVE_FLOWER` 1); `PlantFlowerObtainFlowerEvent`
(`PLANT_FLOWER_OBTAIN_FLOWER_TYPE` 1); `BartenderFinishStoryModuleEvent`
(`BARTENDER_FINISH_STORY_MODULE` 1); `BartenderUnlockFormulaEvent` (`BARTENDER_UNLOCK_FORMULA` 1);
`MichiaeMatsuriUnlockCrystalSkillEvent` (`MICHIAE_MATSURI_UNLOCK_CRYSTAL_SKILL_REACH_NUM` 1);
`FinishActivityMichiaeDarkChallengeEvent` (`MICHIAE_MATSURI_FINISH_DARK_CHALLENGE_REACH_NUM` 1);
`TreasureSeelieDoneRegionEvent` (`TREASURE_SEELIE_DONE_REGION` 1); `VintageHuntingCaptureNumEvent`
(`VINTAGE_HUNTING_CAPTURE_NUM` 1); `VintageHuntingCaptureNoBattleNumEvent`
(`VINTAGE_HUNTING_CAPTURE_NO_BATTLE_NUM` 1); `VintageDecorationCompleteEvent`
(`VINTAGE_DECORATION_COMPLETE` 1); `VintageMarketContentFinishEvent`
(`VINTAGE_MARKET_CONTENT_FINISH` 1); `RogueTriggerCurseEvent` (`ROGUE_CURSE_NUM` 0).

Three of these are raised by core code, not an activity, and are built with their producers:
`COLLECT_SET_OF_READINGS` (player-core's item adds), `GROUP_VARIABLE_SET_VALUE_TO` (world-group's
`set_variable`) and `TAKE_GENERAL_REWARD` (048's general reward take). `TREASURE_MAP_DONE_REGION`,
`IRODORI_FINISH_FLOWER_THEME` and `IRODORI_FINISH_POETRY_THEME` are leaves 062 reports (Progress,
11-26 16:25 and 11-30).

#### 3.4 triggers with no event found (285 rows, M8+, the owning activity reports them)

The official class exists but its event is raised inside the activity code; the activity's plan
names the entry point when it transcribes the class.

`PHOTO_FINISH_POS_ID` 97, `DUNGEON_MIST_TRIAL_STAT` 28, `CHAR_AMUSEMENT_FINISH_STAGE_ID` 19,
`LANV2_FIREWORKS_CHALLENGE_REACH_SCORE` 18, `LAN_V3_RACE_REACH_SCORE` 13,
`FINISH_DUNGEON_WITH_MIST_TRIAL_STAT` 10, `FINISH_LANV2_PROJECTION_LEVEL` 9,
`FINISH_FIND_HILICHURL_LEVEL` 8,
`ROCK_BOARD_EXPLORE_FINISH_STAGE_ID` 7, `GEAR_FINISH_LEVEL_ID` 6, `WINTER_CAMP_SNOWMAN_COMPLEIET` 5,
`GRAVEN_INNOCENCE_CARVE_COMPLETE_NUM` 5, `MECHANICUS_BATTLE_END_CARD_TARGET_MORE_THAN` 4,
`MECHANICUS_BATTLE_END_GEAR_KILL_MORE_THAN` 4, `CHESS_REACH_LEVEL` 4, `HUNTING_FINISH_NUM` 4,
`LUMINANCE_STONE_CHALLENGE_SCORE_REACH` 4, `MECHANICUS_BATTLE_END_EXCAPED_LESS_THAN` 3,
`MECHANICUS_BATTLE_END_POINTS_MORE_THAN` 3, `MECHANICUS_BATTLE_END_ROUND_MORE_THAN` 3,
`MECHANICUS_BATTLE_FIN_CHALLENGE_MORE_THAN` 3, `MECHANICUS_BATTLE_INTERACT_COUNT` 3,
`ROGUE_DESTROY_GADGET_NUM` 3, `GACHA_MAKE_ROBOT_NUM` 3, `MECHANICUS_BATTLE_END_CARD_PICK_MORE_THAN`
2, `CHESS_DUNGEON_SUCC_WITH_ESCAPED_MONSTERS_LESS_THAN` 2,
`CHESS_DUNGEON_SUCC_WITH_TOWER_COUNT_LESS_OR_EQUAL` 2, `ROGUE_SELECT_CARD_NUM` 2,
`BLESSING_REDEEM_REWARD_NUM` 2, `GACHA_CONVERT_ROBOT_NUM` 2, `FINISH_DAILY_DELIVERY_NUM` 1,
`MECHANICUS_BATTLE_END_ROUND` 1, `HUNTING_FAIL_NUM` 1, `GACHA_GET_ROBOT_NUM` 1,
`GACHA_GIVE_ROBOT_NUM` 1, `VINTAGE_HUNTING_CAPTURE_TYPE` 1, `VINTAGE_HUNTING_BOSS_GO_WEAK` 1,
`MECHANICUS_BATTLE_WATCHER_FINISH_COUNT` 0, `DUNGEON_ELEMENT_REACTION_NUM` 0,
`CHESS_DUNGEON_SUCC_WITH_CARD_COUNT_LESS_OR_EQUAL` 0,
`CHESS_DUNGEON_SUCC_WITH_CARD_COUNT_GREATER_THAN` 0, `GACHA_FINISH_STAGE_ID` 0, `VINTAGE_POPULARITY`
0.

#### Types added after 3.4 (recovered from the 7.2 client)

329 types, 3,410 rows, no official source. Each is recovered where the evidence makes its meaning
unambiguous and gets an entry with `provenance: Provenance::Recovered`; until then it has no entry
and its watchers never progress. Evidence, strongest first:

1. Client-mode triggers: the 7.2 client implements these itself and only reports progress. Static
   analysis of the 7.2 client (its watcher trigger enum located by member name, then the client
   watcher classes registered for it) shows which new types the client runs; each becomes a
   `Client` entry, with nothing else to recover, since the client computes the progress.
2. The 7.2 data: the `paramList` shapes of every row of the type, which table each param's ids
   resolve in, and the goal text of the rows (achievement and activity descriptions say what is
   counted).
3. A 3.4 sibling the name extends (`ANY_RANK_LEVEL_RELIQUARY_UPGRADE_LEVEL` beside
   `RELIQUARY_UPGRADE_EQUAL_RANK_LEVEL`, `TOWER_STARS_NUM_CROSS_BP_SCHEDULE` beside
   `TOWER_STARS_NUM`): the sibling's official class is the base, changed only where the name and
   the evidence say so.

A type counts as recovered when the evidence fixes its event (or state), its param matching and
its step. If two readings fit, it stays reported, unless the orchestrator picks one: such a type is
built on that reading and marked as an assumption pending the maintainer. Built so (11-26):
`FINISH_CHAPTER` (done once chapter p0 ends, refreshed from chapters already ended),
`ANY_RANK_LEVEL_RELIQUARY_UPGRADE_LEVEL` (p0 the lowest artifact rank, each level gained adds 1)
and `TOWER_STARS_NUM_CROSS_BP_SCHEDULE` (the Spiral Abyss stars newly earned while the battle
pass schedule runs). The maintainer confirmed these three readings (human, 11-28-2026). Built so
(11-30, build-first sprint, built on the assumed answer):
the three `*_AREA_EXPLORE_PERCENT` kinds and the six activity play level kinds (Progress 11-30
15:50); the two `*_UNLOCK_ANY_SPECIFIC_AREA` kinds, `ANY_AVATAR_UPGRADE_LEVEL`,
`ANY_WEAPON_UPGRADE_LEVEL` and `BEYOND_FINISH_PLAY_CNT_REACH` (Progress 12-01). Each recovered
type gets a catalog note naming
its evidence and an in-game check on one goal that uses it.

Recovery order (agent; a work list, not a ruling on meaning): client-mode types first (one static
analysis pass covers them all); then siblings of 3.4 classes; then types fed by a core event this
crate already has (`FINISH_CHAPTER` from 058's `ChapterStateChanged`, the `*_AREA_EXPLORE_PERCENT`
types from 069's exploration); then activity-play types (`ACTIVITY_PLAY_LEVEL_*`,
`FINISH_ACTIVITY_PLAY_LEVEL`, the `*_SCORE_REACH` family, `BEYOND_*`, `GCG_PVE_*`), recovered with
the 062 kind or the leaf (074 for card game modes) that reports them, as `Leaf` entries.

Those with 15 or more uses:

`ACTIVITY_PLAY_LEVEL_SUCC_SCORE_REACH` 411, `FINISH_ACTIVITY_PLAY_LEVEL` 225,
`GCG_PVE_MODE_SCROE_REACH` 135, `GCG_PVE_INFINITE_SCROE_REACH` 132, `FINISH_CHAPTER` 90,
`ACTIVITY_PLAY_LEVEL_SUCC` 72, `ANY_RANK_LEVEL_RELIQUARY_UPGRADE_LEVEL` 60,
`MULTI_SCENE_LEVEL1_AREA_EXPLORE_PERCENT` 57, `GCG_PVE_PUZZLE_WIN` 37,
`EFFIGY_CHALLENGE_V5_FINISH_LEVEL_WITH_DIFFICULTY_AND_STAR` 34, `MULTI_AREA_EXPLORE_PERCENT` 30,
`BEYOND_FINISH_PLAY_CNT_REACH` 27, `ACTIVITY_PLAY_LEVEL_SUCC_IN_TIME` 25,
`LAN_V5_BADGET_BATTLE_SCORE_REACH` 25, `ARENA_CHALLENGE_V5_FINISH_LEVEL` 25,
`WATERGUN_LEVEL_SCORE_REACH` 25, `ACROBATICS_BATTLE_FINISH_STAGE` 25, `ARENA_CHALLENGE_FINISH_LEVEL`
25, `OBTAIN_UGC_2_OFFICIAL_SCORE` 25, `ACTIVITY_PLAY_LEVEL_SUCC_WITH_COLLECT_NUM` 25,
`MUSIC_GAME_REACH_SCORE` 24, `SHUFFLE_BOARD_SCORE_REACH` 24,
`MONSTER_VS_MONSTER_FINISH_ATTACK_LEVEL` 23, `ROLE_COMBAT_FINISH_ROUND` 22,
`MONSTER_VS_MONSTER_FINISH_DEFENCE_LEVEL` 22, `DAILY_ENTER_HALL_OR_BEYOND_SCENE_CNT` 22,
`NATLAN_ARENA_FINISH_LEVEL` 21, `TOWER_CHALLENGE_LEVEL_LAYER_REACH` 21, `GAIN_BUFF_SCORE_REACH` 21,
`GOAL_CHALLENGE_SCORE_REACH` 21, `QUICK_TIME_COMBAT_SCORE_REACH` 21,
`MULTI_CHARACTER_WITH_STAGE_AND_DIFFICULTY_AVATAR_NUM_REACH` 21, `EFFIGY_CHELLENGE_V4_LEVEL_SCORE`
21, `TOWER_DEFENSE_WAVE_REACH` 19, `NATLAN_TOUR_PARKOUR_REACH_SCORE` 19,
`RECHARGE_DISK_LEVEL_SCORE_REACH` 19, `BULLET_HELL_SCORE_REACH` 19, `FISHBLASTER_SCORE_REACH` 19,
`BEYOND_TIER_SCORE_REACH` 19, `ACTIVITY_PLAY_LEVEL_SUCC_WITH_HIT_POINT` 17,
`FAIRY_TALES_COMBAT_SCORE_REACH` 17, `AUTO_TIME_STOP_SCORE_REACH` 17,
`FUNGUS_FIGHTER_V2_FINISH_LEVEL` 17, `TOWER_STARS_NUM_CROSS_BP_SCHEDULE` 16,
`SLIME_CANNON_FINISH_WAVE` 16, `FEVER_BATTLE_SCORE_REACH` 16, `FLOAT_TOY_SCORE_REACH` 16,
`SLIME_CANNON_SCORE_REACH` 16, `LAN_V4_CARP_JUMP_SCORE_REACH` 16, `STAMINA_FIGHT_FINISH_LEVEL` 16,
`RAINBOW_PRINCE_FIGHT_DUNGEON_SCORE` 16, `PITCH_POT_SCORE_REACH` 16, `SORUSH_TRIAL_FINISH_GALLERY`
16, `BEYOND_FINISH_PLAY_IN_DIFFERENT_LEVEL_CNT_REACH` 16,
`BEYOND_RANKING_LIST_REACH_PERCENTAGE_OR_RANK` 16, `BEYOND_MULTIPLAYER_FINISH_PLAY_CNT_REACH` 15,
`THEME_PARK_SIM_FACILITY_EXPAND_REACH` 15.

The other 272 types have under 15 uses each (1,212 rows). `watcher-report` lists every trigger
type with its provenance and row count, and every unrecovered type with the rows it holds back.

## Persistence

One tag, scope `Player`: `player-watcher/watchers`, version 1, `changed_on_root::<Watchers>` or
`changed_on_root::<PushTips>`.

```proto
message WatcherCompBin {
  repeated WatcherProgressBin progress = 1;  // active and dormant, finished included
  repeated uint32 finished_global = 2;
  map<uint32, uint32> push_tips = 3;         // id -> PushTipsState
  // 4 to 6: the upgrade counters; 7: the record values (`RecordValueBin`).
}
message WatcherProgressBin { uint32 kind = 1; uint32 id = 2; uint32 cur = 3; }  // WatcherKind code
```

Load puts every entry in `dormant`; owners and the global pass re-add them at login. A dormant
entry no owner re-adds is saved again unchanged, so a feature that is switched off keeps its
players' progress. An unknown kind code fails the part (`PartError::Invalid`). As official
`init`, a saved tip the pack lost is dropped and an unknown tip state loads as `Finish`. Windows
and the index are runtime only. The messages are entered in the crate's own `proto/schema.lock` (010).

## Events and intents

- Published: `WatcherProgressed { uid, watcher_id: WatcherId, cur, total, status: WatcherStatus }`
  on every change (owners match on `watcher_id.kind`); `PushTipsChanged { uid, push_tips_id,
  state }`.
- Consumed: `PlayerEvent` directly; `feed` from 032 routes (finished quests and parent quests,
  `MonsterDied`, `EnteredScene`, `AvatarDied`); `report` and `report_with` from leaves; quest
  state through player-core's `QuestFinished` and `MainQuestFinished` conds; 045's mixin step,
  world-gadget's `WatcherProgressAdded { uid, watcher_id: u32 }`, through a 032 route to
  `add_raw`. Not yet: 060's events.
- Pushed: none. The `COMBAT_CONFIG_COMMON` ability grant writes `GrantedAbilities` under
  `AbilitySource::Watcher` (mechanism 3).

## Packets

Sent: `WatcherAllDataNotify`, `WatcherChangeNotify`, `PushTipsAllDataNotify`,
`PushTipsChangeNotify`. Handled: `WatcherEventNotify` (`on_notify`), `GetPushTipsRewardReq` with
its response, `WatcherEventTypeNotify` (`on_notify`). Burst rank 2400: `WatcherAllDataNotify`,
then `PushTipsAllDataNotify`. Built since: `WatcherEventStageNotify` (`stage.rs`) and
`PushTipsReadFinishReq` with its response (`push_tips.rs`).

## Data

| Table | Rows (7.2) | Owner | Status |
|---|---|---|---|
| `NewActivityWatcherConfigData` | 4,740 | 062 | present |
| `AchievementExcelConfigData` | 2,073 | 067 | present |
| `GlobalWatcherConfigData` | 973 | 061 | present, `predicateConfigs` named |
| `PushTipsConfigData` | 1,826 | 061 | present |
| `BattlePassMissionExcelConfigData` | 590 | 064 | present |
| `InvestigationTargetConfigData` | 254 | 069 | present |
| `H5ActivityWatcherExcelConfigData`, `ReunionWatcherExcelConfigData`, `ReunionV2WatcherExcelConfigData`, `MpPlayWatcherConfigData`, `TrialAvatarActivityDataExcelConfigData`, the `Beyond*` watcher tables | 1,005 together | 062 | present |
| `WorldWatcherConfigData` | 147 | 061 | loaded as `WatcherTables::worlds`; `condId` and `rewardID` not read |

Across these the 7.2 data uses 686 trigger types in 9,855 watcher rows: 357 types (6,445 rows)
exist in 3.4, 329 types (3,410 rows) do not. The 3.4 code defines 383 trigger names: 368 server
classes (86 of them refreshable) and 13 client ones. Row ids repeat across tables, which
`WatcherKind` keys apart; the pack validation (018) reports a bare id shared by two client-mode
rows of different kinds.

## Tests

Unit tests:

- `api.rs`: `adding_twice_keeps_progress`, `adding_a_live_id_with_another_config_is_ignored`,
  `the_same_row_id_of_two_kinds_is_two_watchers`,
  `add_raw_steps_every_kind_with_that_id_and_ignores_an_unknown_id`,
  `finish_completes_a_watcher_below_its_target`, `remove_drops_progress_and_the_index_entry`,
  `a_dormant_watcher_regains_saved_progress_on_add`,
  `re_adding_a_watcher_already_at_its_target_reports_it_finished`,
  `a_watcher_added_with_a_zero_target_reports_it_finished_at_once`,
  `an_unsupported_kind_never_progresses`.
- Step rules (`api.rs`): `progress_runs_past_the_target`,
  `max_keeps_the_larger_value`, `progressed_is_emitted_only_on_change`,
  `the_default_report_matcher_takes_an_empty_param_as_any`.
- `state.rs`: `a_kind_code_round_trips`, `params_read_as_ids`, `a_zero_target_stays_zero`.
- `input.rs`: `an_obtain_becomes_item_counts`, `a_forge_return_never_reaches_the_watchers`,
  `a_promotion_reads_as_one_level_up`.
- `table.rs`: `handler_table_is_sorted_and_unique`, `every_entry_is_an_official_3_4_type`,
  `an_unsupported_kind_has_no_handler`, `the_3_4_client_watchers_are_the_thirteen_client_entries`,
  `id_sets_read_both_separators`, `a_crossing_needs_the_target_inside_the_step`. Once a type is
  recovered: `every_post_3_4_entry_is_marked_recovered` and one test per recovered type against
  its evidence.
- `table/quest.rs`: `finish_quest_and_counts_each_listed_quest_once`,
  `finish_quest_or_finishes_on_any_listed_quest`,
  `an_and_watcher_added_after_its_quests_finished_is_done_at_once`.
- `world_watcher.rs`: `every_world_watcher_row_not_disused_is_live_from_spawn`,
  `a_finish_quest_and_world_watcher_steps_once_its_quests_finish_and_stays_live`.
- `table/item.rs`: `obtain_material_num_counts_only_the_named_materials`,
  `possess_material_num_reads_the_held_count`, `cost_material_counts_what_was_paid`,
  `obtain_reliquary_num_matches_the_rank_exactly_or_at_least`.
- `table/avatar.rs`: `player_level_steps_once_when_the_rank_is_crossed`,
  `player_level_refresh_finishes_a_watcher_added_above_the_rank`.
- `table/scene.rs`: `kill_group_monster_counts_kills_in_the_listed_groups`,
  `kill_group_specific_monster_needs_group_and_config`,
  `unlock_specific_trans_point_counts_only_its_point`,
  `unlock_specific_trans_point_refreshes_from_an_unlocked_point`,
  `entering_a_dungeon_does_not_count_as_leaving_one`.
- `client.rs`: `a_server_watcher_ignores_client_progress`,
  `a_client_report_steps_the_client_watcher_whatever_its_kind`,
  `changes_wait_for_the_login_burst_then_are_sent`,
  `the_login_burst_lists_every_live_watcher_once`,
  `a_combat_watcher_grants_its_ability_group_while_live`,
  `a_feature_tag_limits_the_grant_to_avatars_holding_it`, `an_empty_group_param_grants_nothing`.
- `global.rs`: `a_global_watcher_is_enabled_when_its_quest_predicate_holds`,
  `a_row_with_no_predicate_is_live_from_login`, `finishing_a_global_watcher_starts_its_push_tips`,
  `a_dormant_global_watcher_at_its_target_retires_on_login`,
  `a_finished_global_watcher_is_never_added_again`,
  `a_current_avatar_row_is_off_without_a_matching_current_avatar`,
  `a_current_avatar_row_is_live_at_login_while_a_bow_user_leads`,
  `switching_the_current_avatar_turns_its_rows_on_and_off`,
  `a_card_game_level_row_is_live_at_login_from_its_level`,
  `a_card_game_level_up_turns_on_the_rows_of_the_level_reached`,
  `a_level_up_past_a_level_no_row_names_stops_there`,
  `a_disabled_global_watcher_keeps_its_progress`.
- `push_tips.rs`: `a_state_code_round_trips`, `taking_a_reward_finishes_the_tips_and_grants_once`,
  `one_bad_tip_refuses_the_whole_batch`.
- `report.rs`: `the_report_counts_live_rows_and_marks_unsupported_types`,
  `the_text_report_counts_rows_that_never_progress`,
  `the_json_report_names_each_type_and_its_provenance`; the game's `watcher_report.rs`:
  `the_arguments_read_the_pack_and_json_flags`, `a_missing_pack_or_a_stray_argument_is_refused`.
- `persist.rs`: `watchers_round_trip_through_their_save_bin`,
  `loaded_progress_is_dormant_until_re_added`, `a_dormant_watcher_no_owner_re_adds_is_saved_again`,
  `an_unknown_kind_code_fails_the_part`, `a_push_tip_in_an_unknown_state_loads_finished`.
- `lib.rs`: `the_burst_rank_matches_the_game_s_watcher_rank`; `proto.rs`:
  `schema_matches_the_lock_file`.
- The game's `seam/watcher.rs`: `only_a_dungeon_entry_counts_as_a_dungeon`,
  `a_death_to_a_monster_s_gadget_counts_as_the_monster`.
- Resources: `a_creature_describe_id_is_the_animal_id_or_the_monster_type_id`, the fixture and
  real-pack monster and watcher row tests.
- Not built with their code: `read_moves_start_to_read`,
  `event_type_notify_matches_params_exactly`,
  `window_drops_entries_older_than_its_length`,
  `reaction_kill_count_triggers_at_the_threshold_inside_the_window`.

In-game checks live in `docs/CATALOGUE.md` (9, Quests, talks, commissions, watchers and
achievements) under the feature each proves:

- `global.rs` and `push_tips.rs`: QST-151, QST-152, QST-154, QST-163, QST-169.
- `client.rs` and the client types: QST-147 (the recovered types too), QST-149.
- `persist.rs`: QST-140.
- `table/equip.rs`, `table/scene.rs` and the game's `seam/watcher.rs` entries: QST-159, QST-169,
  QST-170, QST-171, QST-173.

## References

- hk4e-sources: `gameserver/src/player/watcher/player_watcher_comp.cpp` (`addWatcher`, `delWatcher`,
  `onBaseEvent`, `onWatcherProgressUpdate`, `finishGlobalWatcher`, `tryEnableGlobalWatcher`,
  `checkGlobalWatcherPredicateConfig`, `internalAddPushTips`, `onPushTipsReadFinish`,
  `onPushTipsRewardReq`, `onWatcherEventNotify`, `onWatcherEventTypeNotify`,
  `onWatcherEventStageNotify`, `processAbilityGroupOnAddWatcher`, the `trigger*` entry points),
  `gameserver/src/player/watcher/watcher.cpp` and `watcher.h` (the server, refreshable and client
  watcher classes), `gameserver/src/player/watcher/watcher_for_activity.cpp`,
  `gameserver/src/player/watcher/element_reaction_stat_collector.cpp`,
  `gameserver/src/player/watcher/skill_stat_collector.cpp`,
  `hk4e_data/src/txt_data_manual/WatcherExcelConfig.cpp` (the registry and its checks),
  `hk4e_data/src/txt_data_auto/ComponentDefines/CommonExcelConfig.gen.cpp` (trigger names).
- Grasscutter: `src/main/java/emu/grasscutter/game/props/WatcherTriggerType.java`.
- Genshin-Reverse: `versions/7.1.0-global/windows-x64/metadata/fields.csv` (7.1 trigger names,
  the starting point for locating the client's trigger enum).
- The 7.2 client: static analysis and runtime inspection for the post-3.4 types.
- animegamedata2: the tables in Data.
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_watcher.proto`.

## Tasks

- [x] Resources: `WatcherTriggerType` with every 7.2 name, the shared `TriggerConfig` row part,
  `GlobalWatcherConfigData`, `PushTipsConfigData`; ask 018 for the duplicate id check.
- [x] Crate skeleton, `PLUGIN`, workspace member, `INDEX.md`.
- [x] `state.rs`, `api.rs`: tests for add, remove, dormant, steps; then code.
- [x] `input.rs`, `table.rs`: table tests, then `feed` and `report`.
- [x] Handler groups in usage order, each transcribed from its 3.4 classes test-first: quest,
  items and scene built for the types whose events are on main (Progress lists the rest); combat
  and dungeon wait on their events.
  - [x] M5: `UNLOCK_AREA`, `OPEN_WORLD_CHEST`, the weapon and artifact level kinds with their
    upgrade counters, `SPECIFIED_WEAPON_AWAKEN` and the three challenge kinds;
    `WORLD_GATHER` and the `ANY_*_UPGRADE*` kinds stay out (Progress, 11-22).
- [x] `ELEMENT_REACTION` (29 7.2 rows): no 3.4 type and no watcher row, all 29 are
  `RoleCombatExtraLevelTargetExcelConfigData` targets; out of this crate's scope.
  Built in feature-role-combat (Progress, 11-29; QST-240): the 7.2 client reports each reaction
  through `AbilityMetaTriggerElementReaction`, already decoded into 043's
  `ElementReactionTriggered`, and 082's act counts its reaction targets from it and reports them
  in 677 (082 "Round 7: reaction targets"). Whether the 7.2 Moon and Star reactions count is 082
  open question 33.
- [x] `client.rs`: tests, then `WatcherEventNotify`, the change and all-data notifies and the
  `COMBAT_CONFIG_COMMON` ability grant under `AbilitySource::Watcher`.
- [x] `WatcherEventTypeNotify`: tests, then the handler.
- [x] `WatcherEventStageNotify`: official 3.4 `CombatMulticondConfigCommonWatcher` (the 7.2
  message is 6245, `watcher_id` 6, `stage` 12, `add_progress` 14), `stage.rs`; tests first.
- [x] `global.rs`, `push_tips.rs`: tests, then code, the burst hook and `GetPushTipsRewardReq`.
- [x] `PushTipsReadFinishReq`: base command 1796 and 7.2 cmd id 23199 recovered by 009
  (11-24-2026); the handler, tests first.
- [x] `stats.rs`: window tests, then collectors and records.
- [x] `persist.rs`: round-trip tests, then the entry.
- [x] `report.rs` and the `watcher-report` subcommand beside 058's `quest-report`.
- [ ] Recover the post-3.4 types in the work list order: evidence note, test, `Recovered` entry and
  in-game item for each; list every type found ambiguous in this plan, with why.
  - [x] The 17 post-3.4 types the 7.2 client runs and reports by code in
    `WatcherEventTypeNotify` (Progress 11-24-2026 06:30:00).
  - [ ] The server-mode post-3.4 types (`ACTIVITY_PLAY_LEVEL_SUCC_SCORE_REACH`,
    `FINISH_ACTIVITY_PLAY_LEVEL`, `GCG_PVE_*` and the rest): the 7.2 client holds their codes,
    not what the server counts for them. `FINISH_CHAPTER`,
    `ANY_RANK_LEVEL_RELIQUARY_UPGRADE_LEVEL` and `TOWER_STARS_NUM_CROSS_BP_SCHEDULE` are built on
    readings the human confirmed (11-28-2026); the `*_AREA_EXPLORE_PERCENT` and activity play
    level kinds on assumed readings (Progress 11-30 15:50), and the five Stellar Reunion V2 kinds
    (Progress 12-01). The rest
    wait on 079 "Post-3.4 quest, talk and watcher server types" (QST-145).
- [x] Ask 018 to replace its duplicate watcher id check with the client-mode bare id check.
- [ ] 032 routes into `feed` for the quest, 060 and world rows of the catalog. The quest,
  `MonsterDied`, `EnteredScene`, `AvatarDied`, `ChallengeFinished`, `ChestOpened`,
  `VehicleEntered` (with `VEHICLE_FRIENDS`) and `VehicleExited` routes are built; every other
  kind with a producer on main is routed, `FETTER_LEVEL_AVATAR_NUM` and `VEHICLE_DASH` with
  their new producers, the rest wait on theirs (Progress, 11-26). Sweep 2 adds
  `COLLECT_SET_OF_READINGS`, `GROUP_VARIABLE_SET_VALUE_TO`, `TAKE_GENERAL_REWARD` and the
  `TREASURE_MAP_DONE_REGION` and `IRODORI_FINISH_FLOWER_THEME` leaves (Progress, 11-26 16:25).
  Sweep 3 adds `FINISH_ALL_ARENA_CHALLENGE_WATCHER_IN_SCHEDULE`; the 3.4 kinds left wait on
  their owners and the post-3.4 ones on recovery (Progress, 11-27 21:10). Blocked on those
  producers (QST-146); none landed by 11-29 (Progress, 11-28 08:20 and 15:14, 11-29 01:07).
  The 12-03 sweep adds the roguelike's kill count and three of its settle kinds; every 3.4 kind
  left waits on a part of its play main lacks or on a branch in flight (Progress, 12-03).
- [x] M8 vehicle entries: `ENTER_VEHICLE` and `VEHICLE_DURATION` as `Server` entries on
  `WatcherEvent::VehicleEntered` and `VehicleExited`, fed from 048's events for the 3.4 vehicle
  types; tests first.
- [x] M8 activity entries: `EXHIBITION_ACCUMULABLE_VALUE` (refreshable) and
  `EXHIBITION_REPLACEABLE_VALUE_SETTLE_NUM` as `Leaf` entries 062 reports, and
  `BOUNCE_CONJURING_FINISH_COUNT` as a `Server` entry on `WatcherEvent::GalleryTimeUp`, which 032
  feeds from 051's `GallerySettled`; tests first.
- [x] M8 leaf entries: `UNLOCK_SPECIFIC_ANIMAL_CODEX` (067's codex reports, which a missing entry
  dropped) and `CITY_REPUTATION_LEVEL` (069, refreshable); tests first.
- [ ] M8 leaf entries with no table entry on main, each waiting on its owner: the custom
  dungeon and music game kinds (073, stubs only). Built: the miracle ring kinds (072's ring,
  FEA-372), `MP_PLAY_BATTLE_WIN`, `MP_PLAY_GROUP_STATISTIC`, `REACH_MP_PLAY_SCORE` and
  `REACH_MP_PLAY_RECORD` (server entries on 051's settle, Progress 11-30), `CAPTURE_ANIMAL` (a server entry, on 072's ruled layout), the card game, `HOME_DO_PLANT`,
  `KILL_MONSTERS_WITHOUT_VEHICLE`, the vehicle kinds, `RAND_TASK` and `UNLOCK_SPECIFIC_FORGE_OR`;
  `GCG_OBTAIN_COIN` gets no entry, as 3.4 never raises it (Progress, 11-28 08:20).
- [ ] M8 battle pass activity kinds (QST-181): the 58 3.4 activity kinds only 7.2 battle pass
  missions use, each a `Leaf` entry its 062 play reports, tests first.
  `ACTIVITY_CHANNELLER_SLAB_FINISH_ALL_CAMP` is built; `..._FINISH_ALL_ONEOFF_DUNGEON` gets no
  entry (3.4 never raises it); `FUNGUS_FIGHTER_CULTIVATE_FUNGUS` is built on the official
  reading of 062's open question, pending its confirmation (Progress, 11-26 17:29);
  `FINISH_DAILY_DELIVERY_NUM` is built (FEA-359), `ACTIVITY_SCORE_EXCEED_VALUE` (FEA-363),
  `CHESS_REACH_LEVEL` (FEA-366) and `TREASURE_SEELIE_DONE_REGION` (FEA-365); later sweeps built
  the kinds whose plays landed (Progress, 12-02), then `MECHANICUS_KILL_MONSTER`,
  `MECHANICUS_DIFFICULT_EQ` and `CHESS_DUNGEON_SUCC_WITH_TOWER_COUNT_LESS_OR_EQUAL` off 051's
  tower defense settles, `ROGUE_FINISH_WITHOUT_USING_SPRING_CELL` (Progress, 12-03) and
  `INSTABLE_SPRAY_REACH_SCORE` (FEA-401); the 19 left wait on a part of their play main lacks.
  Blocked on those plays, most on their requests' 7.2 command ids or server data (062).
- [x] M8 wood entries: `OBTAIN_WOOD_TYPE` (refreshable) and `OBTAIN_WOOD_COUNT` as `Leaf` entries
  075 reports on 032's open-world tree drops; tests first.
- [x] M8 home harvest entries: `HOME_GATHER_COUNT` and `HOME_FIELD_GATHER_COUNT` as `Leaf`
  entries 075 reports on 052's `HomePlantGathered`; tests first.
- [x] M8 fishing entries: `FISHING_SUCC_NUM`, `EMPTY_FISH_POOL`, `FISHING_FAIL_NUM` and
  `SHOCK_FISH_NUM` as `Leaf` entries 069 reports; `FISHING_KEEP_BONUS` stays a client entry.
- [x] Record the in-game items; full gate.
- [x] M8 card game entries: the ten `GCG_*` kinds 074 reports as `Leaf` entries with refreshes;
  tests first. `GCG_OBTAIN_COIN` stays without an entry, as 3.4 never raises it.
- [x] M8 card game week entries: `GCG_FINISH_WEEK_CHALLENGE` and `GCG_CHALLENGE_PROGRESS` as
  `Leaf` entries 074 reports from its week and duel settles; tests first.
- [x] M8 world leftovers (Progress, 11-24): the avatar and equipment kinds
  (`AVATAR_PROMOTE_EXCLUDING_PLAYER`, `ELEMENT_TYPE_CHANGE`, `AVATAR_EXPEDITION`, `UPGRADE_TALENT`,
  `ANY_WEAPON_UPGRADE_NUM`, `ANY_RELIQUARY_UPGRADE`, `ANY_RELIQUARY_UPGRADE_NUM`), then the world
  kinds (`ELEMENT_BALL`, `UNLOCK_GATE_TEMPLE`, `KILL_MONSTER_IN_AREA`); tests first. Five stay
  out (Progress, 11-24).
- [x] M8 coop entries: `MAIN_COOP_SAVE_POINT_AND`, `MAIN_COOP_SAVE_POINT_OR` and
  `MAIN_COOP_VAR_EQUAL` as `Leaf` entries the seam reports from 060's coop graph step; tests
  first. `MAIN_COOP_VAR_EQUAL` moves on a saved temp var since 009 mapped the 7.2 coop var maps
  (QST-239).
- [x] M8 activity play leaves: `FINISH_FIND_HILICHURL_LEVEL`, `FUNGUS_FIGHTER_CAPTURE_FUNGUS`
  and `VINTAGE_FINISH_CAMP` (062 reports), `GALLERY_BALLOON_REACH_SCORE` and
  `GALLERY_FALL_REACH_SCORE` (032 reports 051's settle scores), as designed in 062 under "Play
  watcher leaves". The other activity play kinds wait on their plays (listed there).
- [x] M8 combat reaction and ability kinds ("Stat collectors and records"): the reaction collector
  with `ELEMENT_REACTION_TIMELIMIT_NUM`, `_KILL_NUM` and `_DAMAGE_NUM` as `Leaf` entries,
  `CUR_AVATAR_HURT_BY_SPECIFIC_ABILITY` and `KILLED_BY_SPECIFIC_ABILITY` as `Server` entries, and
  the seam's routes from 043's `WatchedReaction`, `CreatureDamaged` and `AvatarDied`; tests on
  `todo!()` stubs seen failing first.
- [x] M8 mist trial leaves: `DUNGEON_MIST_TRIAL_STAT` and `FINISH_DUNGEON_WITH_MIST_TRIAL_STAT`
  as `Leaf` entries 062 reports, as designed there under "Mist trial fight statistics"; tests
  first.
- [x] M8 luminance leaf: `LUMINANCE_STONE_CHALLENGE_SCORE_REACH` as a `Leaf` entry 062 reports,
  as designed there under "Luminance stone final gallery score"; tests first.
- [x] Irodori flower theme leaf: `IRODORI_FINISH_FLOWER_THEME` as a `Leaf` entry 062 reports on
  each newly satisfied theme, as designed there under "Irodori flower themes"; tests first.
- [x] Irodori poetry theme leaf: `IRODORI_FINISH_POETRY_THEME` as a `Leaf` entry 062's
  `fill_poetry` reports (activity watchers 12012101 to 12012103, p0 the theme), as designed there
  under "Irodori poetry"; tests first.
- [x] Delivery finish leaf: `FINISH_DAILY_DELIVERY_NUM` as a `Leaf` entry 062 reports on each
  finished delivery parent quest, as designed there under "Delivery finished quests"; tests first.
- [x] M8 world leftovers 2 (Progress, 11-24, sweep E): `MONSTER_CATEGORY_DIE`,
  `STEAL_FOOD_TIMES`, `FINISH_DUNGEON_AND_CHALLENGE_REMAIN_TIME_GREATER_THAN` and
  `UPGRADE_TALENT`'s refresh, as designed there; tests first. `WORLD_BOSS_REWARD` and
  `ABILITY_STATE_PASS_TIME` stay waiting.
- [x] M8 `WORLD_BOSS_REWARD` ("World boss chest takes"): `WatcherEvent::BossChestTaken` from
  057's player event, the `Server` entry with its refresh; tests first.
- [x] M8 `ABILITY_STATE_PASS_TIME` (stats, "ABILITY_STATE_PASS_TIME"): 044's
  `AbilityStatePassed`, `ability_state_passed` with the 3 s gate, the `Server` entry, the seam's
  route and hook; tests first.
- [x] M8 watcher kinds batch (Progress, 11-25): `WORLD_GATHER`, `FINISH_BLOSSOM_GROUP_VARIABLE_GT`,
  `PLATFORM_START_MOVE`, `INTERACT_GADGET_WITH_INTERACT_ID`, `UNLOCK_SCENE_POINT`, `TALK_NUM` and
  `ENTER_CLIMATE_AREA`, with their producers; tests first.
- [x] M8 watcher kinds batch 2 (Progress, 11-25): `RELIQUARY_SET_NUM`, `WEAR_RELIQUARY`,
  `DONE_DUNGEON_WITH_SAME_ELEMENT_AVATARS` and `TELEPORT_WITH_CERTAIN_PORTAL`, with their
  producers; tests first.
- [x] M8 avatar kinds (Progress, 11-25, 22:58): `START_AVATAR_EXPEDITION`,
  `FULL_SATIATION_TEAM_AVATAR_NUM` and `SHIELD_SOURCE_NUM`, with their producers; tests first.
- [x] The 3.4 kinds that had no entry (QST-234, QST-237) and the 3.4 kinds the 7.2 rows use:
  `GADGET_INTERACTABLE`, `KILL_GADGETS_BY_SPECIFIC_SKILL` and `DUNGEON_ENTRY_TO_BE_EXPLORED`
  (Progress, 11-26 05:37), `SIT_DOWN_IN_POINT` and `CAPTURE_ENV_ANIMAL_REACH_NUM` (11-26 06:30),
  `FINISH_ALL_ARENA_CHALLENGE_WATCHER_IN_SCHEDULE` (11-27 21:10), and `OBTAIN_AVATAR` and
  `LEVEL_AVATAR_FINISH_DUNGEON_COUNT` on the slot orders of open questions 1 and 2
  (11-26 00:16 and 19:33), which the human ruled (11-28-2026).

## Open questions

1. `OBTAIN_AVATAR`: which param holds the filter type (official `AVATAR_FILTER_AVATAR_ID` 1,
   `_WEAPON_TYPE` 2, `_ELEMENT_TYPE` 3) and which the value it must equal? The 3.4 param struct
   lists the type first, as `PREDICATE_CURRENT_AVATAR`'s params do, but the parser has no body and
   no 3.4 or 7.2 row uses the kind. Recommended: p0 the type, p1 the value.
   Built on the orchestrator's assumption q153 (p0 the type, p1 the value), pending the human; the
   element filter reads the avatar's current element. Built on the assumed answer (2026-11-30):
   QST-234 and QST-254 are ticked, the human decision stays on QST-254's in-game check.
   Answered (human, 11-28-2026): keep p0 the type, p1 the value, as built, and verify with
   resources; neither the 3.4 data nor the 7.2 pack has a row of the kind, so QST-254's check
   waits on one.
2. `LEVEL_AVATAR_FINISH_DUNGEON_COUNT`: which params hold the least level, the avatar ids and the
   dungeon ids? Official `LevelAvatarFinishDungeonCountWatcher` adds 1 on a listed dungeon's
   `FinishDungeonEvent` when an avatar of the player's scene team is at that level or above and
   listed; the param struct holds the level first, but the parser has no body and no 3.4 or 7.2
   row uses the kind. Recommended: p0 the level, p1 the avatars, p2 the dungeons.
   Assumed (orchestrator, 2026-11-26), human to confirm: built with the recommended order. Built
   on the assumed answer (2026-11-30): QST-237 is ticked, the human decision stays on its in-game
   check.
   Answered (human, 11-28-2026): build with p0 the level, p1 the avatars, p2 the dungeons, as
   built.
3. World watchers: what does `condId` (1001 to 1005 on 101 of the 147 rows) gate? No 7.2 table
   holds those ids and 3.4 has no world watchers. Recommended: nothing server-side, read as the
   client's grouping, so every row not disused is live from spawn, as built.

## Progress

- [11-19-2026] (06:41:38) Built on `feat/player-watcher`:
  - Resources: `WatcherTriggerType` (729 names: the 383 of the 3.4 enum with their codes, the
    other 7.1 client names, and three 7.2 data names the 7.1 client lacks), the `Watcher` area
    with `GlobalWatcherRow`, `PushTipsRow`, `TriggerConfig`, `WatcherPredicate`.
  - The crate: `state`, `api` (`add`, `remove`, `progress`, `report`, `report_with`, `finish`,
    `finish_raw`), `input` (`WatcherEvent`, `feed`, the `PlayerEvent` translation), `table`
    (`Server`, `Client`, `Leaf`), `client` (`WatcherEventNotify`, the change and all-data
    notifies), `global`, `push_tips` (start and the all-data notify), `persist`, `report`
    (the global rows per trigger type; the `watcher-report` subcommand waits for 058's
    `quest-report` to exist).
  - Handlers: the 13 3.4 client types; `OBTAIN_MATERIAL_NUM`, `OBTAIN_ITEM_NUM`,
    `POSSESS_MATERIAL_NUM`, `OBTAIN_RELIQUARY_NUM`, `COST_MATERIAL`, `USE_ITEM`, `PLAYER_LEVEL`,
    `AVATAR_UPGRADE`, `AVATAR_PROMOTE`, `FINISH_QUEST_AND`, `FINISH_QUEST_OR`,
    `FINISH_PARENT_QUEST_AND`, `FINISH_PARENT_QUEST_OR`, `KILL_GROUP_MONSTER`,
    `KILL_GROUP_SPECIFIC_MONSTER`, `KILLED_BY_CERTAIN_MONSTER`, `ENTER_SCENE_NOT_DUNGEON`.
  - The game: `player-watcher` in the stock plugins; `seam/watcher.rs` routes
    `QuestStateChanged` and `ParentQuestStateChanged` (finished), `MonsterDied` (the killer),
    `EnteredScene` and `AvatarDied` (a monster killer's describe id) into `feed`.
- Not built, M5 types with no handler (their watchers never progress):
  - Event missing on main: `SPECIFIED_WEAPON_AWAKEN`, `ELEMENT_TYPE_CHANGE`,
    `FETTER_LEVEL_AVATAR_NUM`, `AVATAR_EXPEDITION`, `START_AVATAR_EXPEDITION`, `GROUP_NOTIFY`
    (`MarkPlayerAction` raises no event), `ELEMENT_BALL`, `GADGET_INTERACTABLE`,
    `KILLED_BY_SPECIFIC_ABILITY` (the killing ability's name), `PLATFORM_START_MOVE`,
    `TELEPORT_WITH_CERTAIN_PORTAL`, `ENTER_CLIMATE_AREA`, `CAPTURE_ENV_ANIMAL_REACH_NUM`,
    `FULL_SATIATION_TEAM_AVATAR_NUM`, `TALK_NUM`, the element reaction, skill, hurt, ability
    state, motion and record types, `SHIELD_SOURCE_NUM`, `SIT_DOWN_IN_POINT`,
    `QUEST_GLOBAL_VAR_EQUAL` (its refresh reads the var, which no cond exposes),
    `KILL_GADGETS_BY_SPECIFIC_SKILL`
    (043's hit path never fills `CreatureDied::attack_tag`).
  - State or data missing: `LOGIN` and `ACCUMULATE_DAILY_LOGIN` (official compares the last
    login time, which player-core does not keep), `WORLD_LEVEL_UP` (the world level limit),
    `WEAPON_UPGRADE`, `WEAPON_PROMOTE`, `RELIQUARY_UPGRADE`, `RELIQUARY_UPGRADE_EQUAL_RANK_LEVEL`
    and `UPGRADE_TALENT` (their refreshes read lifetime level-up counters player-core does not
    keep), `ANY_WEAPON_UPGRADE_NUM`, `ANY_RELIQUARY_UPGRADE` and `ANY_RELIQUARY_UPGRADE_NUM`
    (fire on every exp add; `WeaponUpgraded` and `RelicUpgraded` are level changes),
    `SPECIFIED_WEAPON_UPGRADE`, `AVATAR_PROMOTE_EXCLUDING_PLAYER` (the avatar's element),
    `RELIQUARY_SET_NUM` (the set count's default slot), `WEAR_RELIQUARY`, `UNLOCK_TRANS_POINT`
    (the point's city), `UNLOCK_SCENE_POINT`, `UNLOCK_AREA`,
    `OBTAIN_AVATAR` (no data row fixes the slot order), `MONSTER_DIE` and `MONSTER_CATEGORY_DIE`
    (official raises them for the drop-surround players, not `MonsterDied.owners`; the category
    is the investigation table's), `KILL_MONSTER_IN_AREA` (the group script area),
    `OPEN_WORLD_CHEST`, `OPEN_CHEST_WITH_GADGET_ID` (the gadget's city and area, the scene),
    `WORLD_GATHER` (ambiguous slot), `UNLOCK_GATE_TEMPLE`, `INTERACT_GADGET_WITH_INTERACT_ID`
    (the interact id), `FINISH_CHALLENGE`, `FINISH_CHALLENGE_LEFT_TIME`,
    `FINISH_CHALLENGE_IN_DURATION`, `FINISH_ALL_ARENA_CHALLENGE_WATCHER_IN_SCHEDULE` (slots only
    inferred from data, and the left time and dungeon id are not on `ChallengeFinished`).
  - No post-3.4 type is recovered: client-mode recovery needs the static analysis pass over the
    7.2 client, which this run did not do.
- Follow-ups outside this crate: world-ability support for the watcher ability groups; 017's
  reward table for `GetPushTipsRewardReq`; a base command id for `PushTipsReadFinishReq`; 018's
  client-mode bare id check; the 7.2 `WatcherChangeNotify` carries no fields in the dump, so the
  client receives it empty.
- [11-19-2026] (09:45:59) Review fixes on `feat/player-watcher`: a watcher added at its target
  fires `WatcherProgressed` at once and a global one retires (official `addWatcher`);
  `UNLOCK_SPECIFIC_TRANS_POINT` is built (agent: its refresh reads player-core's
  `is_point_unlocked`, which also counts a point unlocked from the start where official reads the
  saved unlocks only; no live row names such a point); `KILLED_BY_CERTAIN_MONSTER` resolves the
  killer to its top owner and reads official `getCreatureDescribeId` from the new
  `AnimalDescribeExcelConfigData` table; `WatcherConfig::param_list` is gone; the in-game checks
  target rows the 7.2 client can show; the design sections, tests and tasks match the build. Kept
  as official after review: a finished global watcher leaves the watcher map at once.
- [11-19-2026] (09:57:15) Second review fixes on `feat/player-watcher`: the `killed_by` comment
  names an owned gadget, not a bullet; the module layout lists the crate's real dependencies,
  `build.rs` and `proto/schema.lock`; the waypoint 547 check first confirms 9013 is listed.
- [11-19-2026] (11:03:08) Built `BATTLE_FOR_MONSTER_DIE_OR` and `BATTLE_FOR_MONSTER_DIE_AND`
  (official `BattleForMonsterDie*Watcher`) on `WatcherEvent::BossKilledByHate`, which the game
  seam feeds from world-gadget's `BossKilledByHate` for each uid on it. The AND watcher keeps the
  listed monsters already killed in official's `var_map_`: `WatcherState::vars` (`Vars`), saved as
  `WatcherProgressBin.vars` (field 4, lock blessed; old saves load with none) and kept while
  dormant (`Saved`), and `Step::Mark` records one; once every listed monster is in it the
  watcher's progress is set to 1 (official `tryCorrectProgress(1)`). Tests
  `battle_for_monster_die_or_counts_every_listed_kill`,
  `battle_for_monster_die_and_waits_for_every_listed_monster`,
  `battle_for_monster_die_and_keeps_its_kills_while_dormant`,
  `a_watcher_s_vars_are_saved_with_its_progress`. The 7.2 rows of both types are activity
  watchers, so they move once 062 adds them.
- [11-19-2026] (11:28:41) Correction to the line above: the 7.2 rows of both types are 14
  achievements (82053 to 82174, nearly all of them `AND`), so they move once 067 adds
  achievements; the rest are battle pass mission 75608 (064), activity watchers 1200525 to
  1200527 and H5 activity watchers 5001012 to 5001015, 5003018, 5009013 and 5009014 (062), 25
  rows in all. The game seam's in-game checks now wait on 067.
- [11-19-2026] (21:59:49) Server-side-only data this plan meets is recorded in 079 entry
  `079#post-34-quest-talk-and-watcher-server-types`.
- [11-20-2026] (11:30:16) From 009's batch 4 (`fix/proto-v72-batch-4`), recovered from the 7.2
  client: `WatcherChangeNotify` 682 carries `new_watcher_list` at 4 and `removed_watcher_list` at 12
  (AstaPS's 3 is wrong): the client adds the ids at 4 and removes the ids at 12. The design text
  and the 1026 in-game check now say so, the check split into a mid-session and a relog case; the
  11-19-2026 follow-up about the empty 7.2 notify is closed.
- [11-20-2026] (17:55:00) Design on `feat/player-quest-watcher-tooling`:
  - `COMBAT_CONFIG_COMMON` ability grant (`client.rs`), official `processAbilityGroupOnAddWatcher`
    and `processAbilityGroupOnDelWatcher`: the grant's two fields (an ability group name and an
    avatar feature tag) are `params[1]` and `params[2]`, recovered from the 7.2 data since the
    official parser is not decompiled (agent pick): of 509 rows, 10 fill `params[1]`, each an
    `AbilityGroup` name but `Watcher_Avatar_NyxState` (3 rows, which official skips as an unknown
    group), and only 3 of those carry a number in `params[2]`, `1055`, a
    `FeatureTagExcelConfigData` tag held by 26 tag groups; `params[0]` is the level ability the
    client watches. An empty `params[1]` grants nothing, as official. Every live
    watcher of the type with a group is granted while it is in `Watchers.active` (official adds on
    `addWatcher` and removes on `delWatcher`, finished or not); `refresh_ability_groups` writes
    `GrantedAbilities` under `AbilitySource::Watcher` on each formal and trial avatar of the
    player, the group's target abilities in data order, filtered by the avatar's feature tags
    when a tag is given. It runs when such a watcher enters or leaves `active` and on
    `AvatarObtained`; official applies it to the field team (`foreachMyAvatarInSceneTeam`),
    which needs no team hook here since world-ability grants only avatars in a scene. Tests:
    `a_combat_watcher_grants_its_ability_group_while_live`,
    `a_feature_tag_limits_the_grant_to_avatars_holding_it`,
    `an_empty_group_param_grants_nothing`.
  - `GetPushTipsRewardReq` (`push_tips.rs`), official `takePushTipsReward`: the response echoes
    the request's list; each id needs a row (else `NOT_FOUND_CONFIG` 5), a state (else
    `PUSH_TIPS_NOT_FOUND` 1505) and must not be `Finish` (else `FAIL`), or
    nothing changes; the non-zero reward ids are expanded with `reward::items` (an unknown one is
    `FAIL`) and checked together with `check_grant` under `PUSH_TIPS_REWARD`; then every listed tip
    is `Finish` (a `PushTipsChanged` each), the items are granted and one `PushTipsChangeNotify`
    lists the request's tips. Tests: `taking_a_reward_finishes_the_tips_and_grants_once`,
    `one_bad_tip_refuses_the_whole_batch`.
  - `watcher-report --pack <dir> [--json]` in the game binary (`watcher_report.rs` beside
    `quest_report.rs`): loads `Area::Watcher`, prints `report.rs`'s `render_text` (a summary line,
    then one line per trigger type: rows and `Official`, `Recovered` or `unsupported`) or
    `render_json`; exits 2 on bad arguments, 1 on a pack load failure. Tests: `report.rs`
    `the_text_report_counts_rows_that_never_progress`, the binary's argument parse.
- [11-20-2026] (18:14:00) Built as designed on `feat/player-quest-watcher-tooling`, each test seen
  failing on a `todo!()` stub first: the ability grant (`client::refresh_ability_groups`, run from
  `api::insert` and `api::take` for the type and on `AvatarObtained` while a grant is live),
  `GetPushTipsRewardReq` (`push_tips::on_get_reward`, codes from the protocol's `Retcode`), the
  report renders and the game's `watcher-report`. A trial avatar granted after the watcher was
  added misses the grant until the next add or remove of such a watcher, since player-core raises
  no event for it. `watcher-report` over the 7.2 pack: 853 live global watchers in 43 trigger
  types, 168 rows of types with no handler. In-game: tip 2009's reward claim, row 1001's tip, and
  the achievement grant once 067 exists, on `client.rs` and `push_tips.rs`.
- [11-20-2026] (19:19:46) Review fixes on `feat/player-quest-watcher-tooling`: the all-in-one
  `open-shen` binary dispatches `watcher-report` beside `quest-report`, and the 82003 check looks
  for the ability in the scene-entry abilities, since login adds the watcher before avatars enter.
- [11-21-2026] (02:28:59) From 063: `TRIGGER_GACHA_NUM` is a `Leaf` entry in `HANDLERS`, reported by
  the wish with its own matcher (every pull, params unread, as official). The fixtures' unsupported
  type is now `TRIGGER_FETTER_LEVEL_AVATAR_NUM`.
- [11-21-2026] (12:30:00) Design for 069's leaves, each official 3.4: `Leaf` entries for
  `TRIGGER_CITY_LEVEL_UP`, `TRIGGER_FINISH_BLOSSOM_PROGRESS`,
  `TRIGGER_FINISH_SPECIFED_TYPE_BLOSSOM_NUM`, `TRIGGER_FINISH_ROUTINE` and
  `TRIGGER_OFFERING_LEVEL`, reported by 069's `watchers.rs`. `CityLevelUpWatcher` and
  `OfferingLevelWatcher` are refreshable (`refreshProgressImpl`, `player/watcher/watcher.cpp`), and
  this crate cannot read 069, so `set_leaf_refresh(world, kind, RefreshFn)` keeps a leaf's refresh
  in a `LeafRefreshes` resource and `api::refresh` runs it on add like a server watcher's; 069
  installs both at world init. Tests: a leaf refresh runs on add, and 069's refreshes and reports
  move real watchers. In-game: the city level achievements on a statue level reached before.
- [11-21-2026] (12:38:09) Built as designed above on `feat/player-quest-watcher-exploration`, the
  leaf refresh test seen failing on a `todo!()` stub first; 069's handbook statue targets now
  finish through the leaf and its refresh. Not added: `Leaf` entries for
  `TRIGGER_OPEN_BLOSSOM_CHEST` and the climate meter and group variable blossom triggers, which
  069 does not report yet.
- [11-21-2026] (13:08:44) Review fixes: the Owner API, `TriggerMode::Leaf` and the event table name
  `set_leaf_refresh`; the city level achievement check now asks for level 10 (80032), since every
  7.2 `TRIGGER_CITY_LEVEL_UP` achievement wants it; 059's Aranara quest list is complete.
- [11-21-2026] (17:00:37) `push_tips::read_finish` (official `onPushTipsReadFinish`): a held tip not yet
  `Finish` turns `Read`, emits `PushTipsChanged` and sends a one-tip `PushTipsChangeNotify`
  once announced; an unheld tip is `PUSH_TIPS_NOT_FOUND` and a finished one `FAIL`. `start`
  and `take_reward` are public so 067's `ViewCodexReq` can read and pay tutorials.
- [11-21-2026] (17:59:29) `PushTips::iter` (every held tip and its state, ascending id) is public
  for 067's spawn tutorial backfill.
- [11-21-2026] (18:56:06) Design for `TRIGGER_UNLOCK_TRANS_POINT`, official 3.4
  `UnlockTransPointWatcher` (`player/watcher/watcher.cpp`), a refreshable `Server` entry on
  `PointUnlocked`. Params, read off the data shape since 3.4 has no parser for them: p0 the city
  (0 for any), p1 `is_normal`, p2 the level 1 areas (empty for any). A fresh unlock counts one
  when the point is a `SceneTransPoint` or derived kind whose `areaId` passes the city
  (`CityConfigData`) and area filters; `is_normal` also wants the plain `SceneTransPoint` class
  with type `NORMAL`, so statues and domains stay out. The refresh counts the recorded unlocks of
  the city scenes (a city's level 1 areas' scenes) and raises the watcher to that count; the live
  event reads no scene. Tests: each filter, both kinds kept out, the refresh and its scenes. Unlock
  wiring is unchanged (054's `unlock_point` already emits `PointUnlocked` for
  `UnlockTransPointReq`). In-game: achievement 80031 (23 Mondstadt waypoints).
- [11-21-2026] (19:18:26) Built as designed above, tests seen failing on a `todo!()` stub first. The
  `PointUnlocked` emitters are 057's `scene_progress::unlock_point` and `unlock_all`.
- [11-22-2026] (17:02:37) Design for 068's leaves on `feat/feature-craft-watcher-reports`, each
  official 3.4 (`player/watcher/watcher.cpp`): `Leaf` entries for `TRIGGER_UNLOCK_RECIPE`,
  `TRIGGER_SKILLED_AT_RECIPE`, `TRIGGER_UNLOCK_SPECIFIC_RECIPE_OR`, `TRIGGER_DO_COOK`,
  `TRIGGER_DO_FORGE`, `TRIGGER_DO_COMPOUND`, `TRIGGER_DO_COMBINE`, `TRIGGER_FORGE_WEAPON` and
  `TRIGGER_COMBINE_ITEM`, reported by 068's `watchers.rs` with the class's match (068, Watcher
  reports), the three refreshable ones through `set_leaf_refresh`. `table::id_set` turns public
  for the recipe list. `TRIGGER_UNLOCK_SPECIFIC_FORGE_OR` stays without an entry: no 7.2 row fixes
  its param slot. Tests and in-game items are 068's.
- [11-22-2026] (17:40:39) `TRIGGER_HUNTING_FINISH_NUM` (932) and `TRIGGER_HUNTING_FAIL_NUM` (933)
  are leaves, reported by 069's `watchers.rs` from `HuntingSettled`
  (`feat/feature-exploration-hunting-rest`).
- [11-22-2026] (19:50:00) On `feat/feature-activity-watcher-triggers`, transcribed from the 3.4
  classes: `EXHIBITION_ACCUMULABLE_VALUE` and `EXHIBITION_REPLACEABLE_VALUE_SETTLE_NUM` are `Leaf`
  entries reported by 062's exhibition writes (062 "Exhibitions" holds their matching and the
  accumulable refresh). `BOUNCE_CONJURING_FINISH_COUNT` is a `Server` entry on the new
  `WatcherEvent::GalleryTimeUp { gallery_id }` (official `GalleryTimeUpEvent`): p0 equal to the
  gallery adds 1. Official raises it from the gallery timer only, for the gallery's players in its
  scene, so 032's `seam/watcher.rs` feeds it from a `GallerySettled` with reason `TimeUp` to a
  player whose `ScenePresence` is that scene. Tests:
  `bounce_conjuring_finish_count_counts_only_its_gallery_timing_out`, and the seam's
  `only_a_gallery_s_time_up_reaches_its_watchers`. The 7.2 pack lists rows 1503201 to 1503204 in
  no activity, so the seam's in-game item waits on one.
- [11-22-2026] (20:18:41) On `feat/feature-home-watcher-reports`, 075 reports the
  `HomeArrangementFurnitureEvent` kinds (`ARRANGEMENT_FURNITURE_COUNT`, `HOME_COMFORT_LEVEL`,
  `FURNITURE_SUITE_TYPE`, `HOME_MODULE_COMFORT_VALUE`, `ARRANGEMENT_FURNITURE`),
  `HOME_AVATAR_IN` and `HOME_AVATAR_IN_COUNT`, `ENTER_SELF_HOME` and `HOME_ENTER_ROOM`, each a
  new `Leaf` entry (075's Events and intents has the design). Still missing from the 075 rows:
  `HOME_GATHER_COUNT` and `HOME_FIELD_GATHER_COUNT` (no 052 harvest), `OBTAIN_WOOD_TYPE` and
  `OBTAIN_WOOD_COUNT` (no tree hitting), `HOME_DO_PLANT` (no 7.2 row).
- [11-22-2026] (21:00:38) Review fixes on `feat/feature-home-watcher-reports`: 075 installs a
  `set_leaf_refresh` for each of the five `HomeArrangementFurnitureEvent` kinds, so a layout saved
  before the add counts, and `table::id_set` is now public for 075's param ids.
- [11-23-2026] (02:27:20) `WatcherEventTypeNotify` built and gated on
  `fix/world-gadget-oculus-collect` as designed in the client section: the 3.4 type code, then
  every `Client` watcher of that type whose filled params equal `param_list`. Fixes the Anemoculus
  camera lock (global 8001, `WIND_CRYSTAL`). `WatcherEventStageNotify` stays unbuilt.
- [11-22-2026] (19:35:36) Design on `feat/player-watcher-m5-triggers` for the M5 types whose events
  reached main since 11-19, each official 3.4 (`player/watcher/watcher.cpp`). The param parser
  (`rewriteAndCheckWatcherParam`) is not decompiled, so each slot is the param struct's field
  order, read off the field offsets the decompiled checks use, and it matches every 7.2 row's
  shape:
  - `SPECIFIED_WEAPON_AWAKEN` (`SpecifiedWeaponAwakenWatcher`, `table/equip.rs`): p0 the weapon
    id, p1 the awaken level (0-based, player-core's `Weapon::refinement`). `WeaponRefined`
    counts one when the refined weapon is p0 at or past p1; the refresh counts one when any
    weapon of p0 in the bag is at or past p1.
  - `UNLOCK_AREA` (`UnlockAreaWatcher`, `table/scene.rs`): p0 lists areas. `AreaUnlocked` of a
    listed area marks it in the watcher's vars (any scene, as official's event has no scene),
    and progress is set to 1 once every listed area is marked; the refresh marks each listed
    area player-core records unlocked in scene 3 (official `findMainWorldScene`).
  - Upgrade counters (`counters.rs`, official `PlayerItemComp`'s `weapon_levelup_num_map_`,
    `weapon_promote_levelup_num_map_` and `reliquary_levelup_num_map_`): `UpgradeCounters` on
    the player, saved in `WatcherCompBin` (new fields; an old save loads with none). A weapon
    level change from `a` to `b` adds one to each level in `a+1..=b` (only while `b` is at most
    100, as official), a promotion from `a` to `b` to each in `a+1..=b` (at most 10), and an
    artifact level change to each level in `a+1..=b` of its rank. Kept here, not in
    player-core, since only watchers read them (agent pick); upgrades made before this build
    were never counted.
  - `WEAPON_UPGRADE` (p0 a level), `WEAPON_PROMOTE` (p0 a promote level),
    `RELIQUARY_UPGRADE` (p0 a level, p1 the lowest rank, p2 trace back) and
    `RELIQUARY_UPGRADE_EQUAL_RANK_LEVEL` (p0 a level, p1 the exact rank, p2 trace back)
    (`table/equip.rs`): the event counts one when it crosses p0 (and the rank passes); the
    refresh raises progress to the counter (the relic ones only with trace back, summing the
    ranks from p1 up to the highest relic rank for `RELIQUARY_UPGRADE`). Trace back reads only
    `1` as true (6 rows carry `2`; agent pick, official `strToNum<bool>`).
    `SPECIFIED_WEAPON_UPGRADE` (p0 the weapon id, p1 a level): the event counts one for that
    weapon crossing p1; the refresh counts one when any weapon of p0 in the bag is at p1.
  - `FINISH_CHALLENGE` (`FinishChallengeWatcher`, official `DungeonChallengeSuccessEvent`): p0
    `dungeon,group,challenge id`, p1 the scene, p2 the challenge index. A success counts when
    the dungeon (non-zero p0[0]) or else the scene matches, the group matches, and the challenge
    id (non-zero) or else the index matches. `FINISH_CHALLENGE_IN_DURATION` and
    `FINISH_CHALLENGE_LEFT_TIME` (official `ChallengeFinishEvent`): p0 the group, p1 the challenge
    id, p2 the index, p3 the most seconds taken or the fewest seconds left; a success of the
    group within that time counts when the id (non-zero) or else the index matches.
    `ChallengeFinished` (world-group) gains `left_time_s`, the value its script event already
    carries (official `checkAndGetChallengeLeftTime`). The game seam feeds both events to the
    world owner only (official `Group::getOwnerPlayer`), the dungeon id read off the challenge
    scene's `DungeonScene`, none outside a dungeon.
  - `OPEN_WORLD_CHEST` (`OpenWorldChestWatcher`, official `ChestOpenEvent`): p0 lists gadget
    ids, p1 a city (0 any), p2 lists areas (empty any). A chest opened in a `SCENE_WORLD` scene
    counts when its gadget is listed and its area and that area's city pass. The seam feeds the
    world owner (official `Scene::getOwnPlayer`) the opener's scene, the gadget id and the area
    of the gadget's group script entry (official `Gadget::getAreaId`, 0 outside a group); the
    city is official `findAreaCityId` of that area.
  - Not built: `WORLD_GATHER` (its 9 rows name `302001005` and the like, no group of the pack
    and no gather point type, so which of the param's two sets p0 fills is unknown),
    `ANY_WEAPON_UPGRADE_NUM`, `ANY_RELIQUARY_UPGRADE` and `ANY_RELIQUARY_UPGRADE_NUM` (official
    fires them on every exp add, which no player-core event carries), and
    `UPGRADE_TALENT` (outside this scope).
  - Tests: per handler and refresh against the harness, the counters' ranges and save round
    trip, the seam's success filter; the chest's area read is in-game only. In-game: an
    achievement where one uses the type (80017 weapon promote, 80027 artifact level, 80030
    Mondstadt areas, 80061 Dragonspine chests, 81120 a timed challenge), the rest by their
    handbook rows.
- [11-23-2026] (02:29:10) Built as designed above and gated (fmt, clippy, the crate's tests).
  Two agent picks: a refresh takes one step, so `UNLOCK_AREA` counts an area recorded unlocked
  in scene 3 as marked, in its refresh and its event alike, in place of the marks official's
  refresh adds (same progress; the saved vars hold the event marks only). The specified weapon
  refreshes raise progress to 1 rather than add 1, so the re-add at each login cannot count twice.
- [11-22-2026] (16:46:28) Design for 064's shop leaves, each official 3.4 on `PlayerBuyShopEvent`
  (`player/watcher/watcher.cpp`): `Leaf` entries for `TRIGGER_BUY_SHOP_GOODS`,
  `TRIGGER_BUY_SHOP_GOODS_AND`, `TRIGGER_BUY_SHOP_ITEM_ID` and `TRIGGER_BUY_SHOP_GOODS_COUNT`,
  reported by 064's `shop/watchers.rs` (params and steps in 064's Shop: watcher reports).
  `BuyShopGoodsAndWatcher` keeps the goods bought in `var_map_`, which a `report_with` matcher
  cannot read, so `report_with_cx` hands the matcher a `Cx` (world, player, progress, vars) like a
  server step; both share one loop. `table::id_set` is public for the leaves' id lists. Tests: a
  `report_with_cx` matcher reads the vars and progress, and the four kinds are leaves.
- [11-23-2026] (02:52:42) Built as designed: `report_with` and `report_with_cx` share one loop,
  and the four shop buy kinds are `Leaf` entries in code order. fmt, clippy and the watcher tests
  pass.
- [11-23-2026] (03:58:08) `ENTER_VEHICLE` and `VEHICLE_DURATION` built on
  `feat/world-gadget-vehicle-feeds`, test-first (seen failing against `todo!()`), as official
  3.4 `EnterVehicleWatcher` (p0 equals the event's vehicle type) and `VehicleDurationWatcher` (p0
  the type, the seconds seated at least p1), each adding 1. 032 feeds 048's `VehicleEntered` and
  `VehicleExited` to the rider only for a type with a 3.4 code (`Ship` 1, `Skiff` 2): the 7.2
  rows naming type 3 (achievements 81335 and 81336, with a Sorush gadget list 3.4 never reads)
  wait on the client's codes for the post-3.4 types.
- [11-23-2026] (03:56:27) M8 batch B8 on `feat/game-ability-item-cook-routes`: `add_raw(world,
  player, id, delta)`, official `tryAddWatcherProgress`: every live watcher of any kind with that
  row id takes `Step::Add(delta)`, an unknown id logged at `debug!`. 032 routes world-gadget's
  `WatcherProgressAdded` (045's `ServerFinishWatcherMixin`) to it with 1; `finish_raw` keeps its
  test but has no caller now. Test `add_raw_steps_every_kind_with_that_id_and_ignores_an_unknown_id`,
  seen failing on a stub.
- [11-23-2026] (04:18:04) `OPEN_BLOSSOM_CHEST` and `CITY_REPUTATION_FINISH_REQUEST` are `Leaf`
  entries 069 reports (the chest claim through the seam, and `ReputationRequestFinished` when a
  request quest finishes); both take a `;` list in param 0, empty meaning any. Tests first, gated
  with 069's change. `FINISH_BLOSSOM_GROUP_VARIABLE_GT` stays out: it appears only in post-3.4
  activity rows and its params need client recovery.
- [11-23-2026] (05:21:09) `EFFIGY_CHALLENGE_V2_FINISH_ROOM` and `CHAR_AMUSEMENT_FINISH_STAGE_ID`
  are `Leaf` entries in enum order; 062 reports both through `report_with`.
- [11-23-2026] (06:10:36) M8 plan tick sweep against main: of the M8+ catalogue's trigger kinds,
  47 have no table entry on main; a task now lists them by owner. Two are buildable now:
  `UNLOCK_SPECIFIC_ANIMAL_CODEX`, which `feature-achievement`'s `codex/record.rs` already reports
  into nothing, and `CITY_REPUTATION_LEVEL`. Nothing else to tick: the other open boxes are the
  pre-M8 handler groups, the parser and command blocks, and the recovery work list.
- [11-23-2026] (05:37:02) Review of integration H, on `fix/game-integration-h-review`: `finish_raw`
  removed (no caller, and official 3.4 has no bare-id finish); `add_raw` stays the ability
  mixin's route.
  Gate on the tree merged with `main`: `cargo fmt --all --check` and `cargo clippy --workspace
  --all-targets -- -D warnings` pass; `cargo test --workspace --no-fail-fast` passes (10116
  tests, 0 failed).
- [11-23-2026] (05:29:34) `feat/feature-gcg-watcher-quest-reports`: `GCG_OBTAIN_CARD`,
  `GCG_OBTAIN_CHARACTER_CARD`, `GCG_WORLD_CHALLENGE_TOTAL_STAR_NUM`, `GCG_VALID_DECK_NUM`,
  `GCG_UNLOCK_GOLD_FACE_NUM`, `GCG_UNLOCK_CHARACTER_GOLD_FACE_NUM`,
  `GCG_FULL_PROFICIENCY_CHARACTER_NUM` and the three `GCG_FINISH_*_CHALLENGE` kinds are `Leaf`
  entries; feature-gcg reports them and sets each one's refresh, as official's refreshable GCG
  watchers. No entry for coin (3.4 never raises `GCGCoinEvent`), the week challenge (074 stage 3)
  or challenge progress (transport's `GcgSettle` lacks multi's per-controller progress).
- [11-23-2026] (06:29:42) M8 leaves on `feat/player-watcher-m8-leaves`: `Leaf` entries in code
  order for `UNLOCK_SPECIFIC_ANIMAL_CODEX` (067's matcher, official
  `UnlockSpecificAnimalCodexWatcher`: param 0 equals the new entry's count type code) and
  `CITY_REPUTATION_LEVEL` (069). Tests, seen failing first:
  `the_animal_codex_and_reputation_level_reports_are_leaves` here, and in 067
  `a_new_animal_entry_moves_only_its_count_type_watcher`. With the ten card game entries, 35 of
  the 47 kinds the sweep listed still have no entry.
- [11-23-2026] (06:27:23) `CAPTURE_ANIMAL`'s param layout, read by value from the 7.2 data,
  is recorded under 072's Open questions for a ruling; the watcher is still not built.
- [11-23-2026] (06:51:10) Review fixes of integration K: the world star and boss watchers read
  unlock sets nothing wrote; 074's `unlock.rs` now fills them as official, so they move. The hard
  character watcher still counts 0 until 074's stage 2 tavern characters.
- [11-23-2026] (11:24:23) On `feat/feature-exploration-fishing`: the four fishing kinds designed
  as `Leaf` entries over 069's reports.
- [11-23-2026] (12:19:52) On `feat/feature-exploration-fishing`: the four fishing kinds are `Leaf` entries reported by 069's `fishing`;
  `FISHING_KEEP_BONUS` stays a client entry. Test
  `the_fishing_counts_are_leaves_and_keep_bonus_stays_client`. Gate: fmt, workspace clippy with `-D warnings` and workspace tests pass.
- [11-23-2026] (19:40:00) Design on `feat/player-watcher-world-routes` for the server-event half
  of the catalog whose events are on main, each official 3.4 (`player/watcher/watcher.cpp`, the
  fire sites in `script_lib.cpp`, `player_dungeon_comp.cpp`, `monster.cpp`). The param parser is
  not decompiled, so every slot below is read off the class's field order and every 7.2 row's
  shape:
  - `GROUP_NOTIFY` (`GroupNotifyWatcher`, 619 rows): p0 `;` separated `a,b,c` action tuples, p1
    a city (0 any), p2 `,` separated areas (empty any). `MarkPlayerAction(context, p1, p2, p3)`
    (core script) emits world-group's new `PlayerActionMarked { uid, group_id, area_id, params }`
    for the scene owner (official `Scene::getOwnPlayer`), the area being the group's block entry
    `area` (official `Group::getAreaId`, 0 without one); -1 without a group or an owner, as
    official. 032 feeds it as `WatcherEvent::GroupActionMarked { area_id, params }`; the handler
    reads the area's city (official `findAreaCityId`) and adds 1 when the tuple is listed.
    `MarkGroupLuaAction` stays telemetry.
  - Dungeon kinds (`table/dungeon.rs`, official `onDungeonSucceed`): player-core's
    `DungeonFinished` gains the run's `mode`, and translates to `WatcherEvent::DungeonFinished`.
    `FINISH_DUNGEON` (p0 dungeons, empty any) adds 1; `TAKE_DUNGEON_FIRST_PASS_REWARD` (p0
    dungeons) on a first pass of a listed dungeon runs its refresh, which raises progress to 1
    once every listed dungeon is in `DungeonRecords.passed` (agent pick: raise, not add, so a
    login re-add cannot count twice, as the specified weapon refreshes); `MP_DUNGEON_TIMES` (p0
    a dungeon, 0 any) adds 1 for a co-op run; `WEEKLY_BOSS_KILL` adds 1 for a run of a weekly
    boss dungeon (official `isWeeklyBossDungeon`, player-core's `WeeklyBossRules::dungeons`).
  - `DAILY_TASK` (`DailyTaskWatcher`): 032 feeds player-quest's `DailyTaskFinished` as
    `WatcherEvent::DailyTaskFinished`; each adds 1, params unread.
  - Monster kinds (official `Monster::onDie`, both skipped for a `Disappear` death): 032 feeds
    world-gadget's `BossKilledByHate` to each listed uid as `WatcherEvent::MonsterDied {
    monster_id, in_mp }` (official `RoundMonsterDieEvent`; agent pick: the hate list stands in
    for `getDropSurroundPlayers`, whose range is unrecovered, as world-gadget's drop owners do),
    and, when it lists more than one uid, as `WatcherEvent::MpMonsterKilled { describe_id,
    monster_id }` (official `triggerMpKillMonsterNum`). `MONSTER_DIE` (p0 monsters, p1 allow
    co-op: only `可联机` holds, agent pick from the data's two values) adds 1 for a listed
    monster outside co-op or when allowed; `MP_KILL_MONSTER_NUM` (p0 describe ids) and
    `MP_KILL_MONSTER_ID_NUM` (p0 monsters) add 1 for a listed one.
  - `OPEN_CHEST_WITH_GADGET_ID` (`OpenChestWithGadgetIdWatcher`, `ChestOpenEvent`): p0 gadgets,
    p1 a city (0 any), p2 areas (empty any), any scene; its 3.4 refresh computes a count and
    applies nothing, so it has none.
  - Not built: `WEEKLY_BOSS_KILL`'s open-world half (needs the boss's config id on
    world-gadget's `BossKilledByHate`), `MONSTER_CATEGORY_DIE` (no category column read from
    `InvestigationMonsterConfigData`), `KILL_MONSTER_IN_AREA`,
    `FINISH_DUNGEON_AND_CHALLENGE_REMAIN_TIME_GREATER_THAN` (the dungeon's challenge left time
    at settle), `DAILY_TASK_VAR_EQUAL` and `QUEST_GLOBAL_VAR_EQUAL` (refreshes read player-quest
    vars no cond exposes), `MAIN_COOP_*`, `STEAL_FOOD_TIMES`, `WORLD_BOSS_REWARD`,
    `WORLD_LEVEL_UP` (player-core raises no world level limit event), `LOGIN` and
    `ACCUMULATE_DAILY_LOGIN`, `UNLOCK_GATE_TEMPLE`, `AVATAR_PROMOTE_EXCLUDING_PLAYER`,
    `AVATAR_EXPEDITION`, `ELEMENT_TYPE_CHANGE`, `UPGRADE_TALENT` and the `ANY_*_UPGRADE*` kinds.
  - Tests: each handler against the harness, the script's emit, the seam's monster split. In-game:
    a domain whose `FINISH_DUNGEON` battle pass mission is open; a group notify achievement.
- [11-23-2026] (20:30:00) Built as designed above on `feat/player-watcher-world-routes`, each test
  seen failing on a `todo!()` stub first: `table/world.rs`
  (`group_notify_counts_a_listed_action_anywhere_when_unfiltered`,
  `group_notify_filters_by_the_group_area_s_city_and_the_listed_areas`,
  `group_notify_with_a_city_skips_an_area_outside_it`,
  `open_chest_with_gadget_id_counts_listed_chests_in_any_scene`,
  `monster_die_counts_a_co_op_kill_only_when_the_row_allows_it`,
  `the_mp_kill_kinds_read_the_describe_id_and_the_monster_id`), `table/dungeon.rs` (one test per
  kind and the first pass refresh), `daily_task_counts_every_finished_commission`, the core
  script's `mark_player_action_tells_the_owner_with_the_group_s_block_area` and
  `mark_player_action_names_area_0_for_a_group_without_one`, and the seam's
  `a_co_op_kill_follows_the_hate_kill_only_when_several_fought`. About 880 7.2 rows now move
  (619 group notify, 71 monster, 61 co-op kill, 40 commission, 77 dungeon with the weekly boss
  rows in a domain only, 11 chest). In-game
  items on `table/dungeon.rs`, `table/world.rs` and the seam's `watcher.rs`.
- [11-23-2026] (21:11:08) On `feat/world-home-garden-and-ponds`: `HOME_GATHER_COUNT` and
  `HOME_FIELD_GATHER_COUNT` are `Leaf` entries, reported by 075's `watchers::plant_gathered` on
  052's `HomePlantGathered` when param 0 lists the crop's gather id or the field's furniture id.
- [11-23-2026] (23:58:00) On `feat/m8-small-leftovers`: `OBTAIN_WOOD_TYPE` and
  `OBTAIN_WOOD_COUNT` are `Leaf` entries, reported by 075's `watchers::wood_obtained` after 032's
  `seam/tree.rs` drops wood (official `triggerObtainWood`: the drop's `MATERIAL_WOOD` count, then
  the obtained tree types as the type watcher's progress, also refreshed on add). Tests
  `wood_adds_its_count_and_sets_the_types_obtained` and
  `wood_types_obtained_before_the_add_count`, seen failing on a `todo!()` first. The talent extra
  drop (3.4 `talentExtraDropId`) is not built: the 7.2 tree drop rows carry no such column.
- [11-23-2026] (23:58:00) On `feat/m8-small-leftovers`: the 018 box is done in the pack
  repository: Open-Shen-Resources `tool/src/validate.rs` reports only bare watcher ids shared by
  client-mode rows of different watcher tables (`watcher_id_clashes`, 018's validate section and
  its tests `validate_reports_a_bare_watcher_id_shared_by_two_client_mode_rows_of_different_kinds`
  and `validate_ignores_a_watcher_id_shared_with_a_server_mode_row`); ticked on that evidence.
- [11-24-2026] (00:05:00) Design on `feat/player-watcher-stat-windows` for the stat kinds and the
  leftovers of 11-23's world routes, each official 3.4 (`player/watcher/watcher.cpp`,
  `player_watcher_comp.cpp`, the fire sites in `avatar.cpp`, `skill_comp.cpp`,
  `ability_comp.cpp`, `player_basic_comp.cpp`, `monster.cpp`). Slots are read off each class's
  field order and every 7.2 row's shape, as before.
  - Stats (`stats.rs`, design section above): `USE_ENERGY_SKILL_NUM_TIMELIMIT` (p0 the count),
    `FLY`, `DASH`, `CLIMB`, `CUR_AVATAR_HURT`, `CUR_AVATAR_ABILITY_STATE` (p0 the state bit),
    `MAX_DASH_TIME`, `MAX_FLY_TIME`, `MAX_FLY_MAP_DISTANCE`. The records are saved in
    `WatcherCompBin.records` (field 7, `RecordValueBin`; old saves load with none).
  - Feeds, in the game's `seam/watcher.rs`: world-ability's `AvatarSkillStarted` (official
    `avatarSkillStartHandler` then `onSkillStart`) calls `skill_used`, energy when the skill is the
    avatar's depot `energySkill`; world-combat's `CreatureDamaged` on an avatar, and its new
    `AvatarFellHurt` (official `setMotionState` on `LAND_SPEED`, hurt above `FLT_EPSILON`), mark
    `Hurt` for the avatar's owner (official `Avatar::doHurt` with damage above 0);
    world-ability's `AbilityStateChanged` adding a state to an avatar calls `mark_ability_state`
    (official `addAbilityState`, first holder only); world-combat's new `AvatarMotionChanged`
    (emitted by `stamina::on_entity_move` for an accepted change of an owned avatar) calls
    `motion_changed` with the player's game time, the avatar's position and whether the player
    is `Entering` a scene.
  - 3.4 `AbilityState` bits: only five are fixed by official code, `Invincible` 1, `LockHP` 512,
    `ElementFrozen` 0x10000, `ElementWind` 0x400000, `NoHeal` 0x2000000 (`addAbilityState` and the
    name lookup in `ConfigElementType.cpp`); a row naming any other bit never moves, so 2 of the
    6 `CUR_AVATAR_ABILITY_STATE` rows can (32, 32768, 8388608 and 16777216 are unrecovered).
  - Not built: `MAX_CRITICAL_DAMAGE` and `ABILITY_STATE_PASS_TIME` (both skip a monster official
    `isMonsterAnimal` calls an animal, a check on a feature tag constant 3.4 keeps in a static
    this source does not show), `CUR_AVATAR_HURT_BY_SPECIFIC_ABILITY` (the hit path does not
    resolve the attack's ability name), the element reaction kinds (official counts reactions
    the server computes in `tryTriggerElementReactionByHurt` and `ByAttackTag`, which main does
    not; the client's reaction meta only reaches the challenge), and the dash modifier branch of
    the dash flag and record (world-ability keeps no dash modifier count).
  - `WEEKLY_BOSS_KILL`'s open-world half (official `Monster::onDie`): world-gadget's
    `BossKilledByHate` gains the monster's `config_id`; the kind moves on the new
    `WatcherEvent::WeeklyBossKilled`, `Dungeon` for a weekly boss domain run (fed beside
    `DungeonFinished`, as before) or `World { group_id, config_id }` for each hater, after the
    co-op kill. p0 is `group:config` entries, `;` separated (the 9 rows hold one); a world kill
    counts when the pair is listed.
  - `LOGIN` and `ACCUMULATE_DAILY_LOGIN` (`LoginWatcher`, `AccumulateDailyLoginWatcher`, official
    `PlayerLoginEvent`): player-core keeps `LoginTimes { last, cur }` (saved in `BasicCompBin`,
    fields 18 and 19); its `Login` hook moves `cur` to `last` and stamps the later of the old
    `cur` and now (official keeps the old `last` on a first login, 0), then emits
    `PlayerEventKind::LoggedIn { last, now }`, which reaches the watchers after every owner
    re-added its own. Each adds 1 when `now` is on a later reset day than `last` (official
    `isSameDay` with `next_day_clock` hours, player-core's `DailyRules`; a login at a rewound
    clock counts none), and its refresh takes a watcher at 0 to 1.
  - `WORLD_LEVEL_UP` (`WorldLevelUpWatcher`, official `PlayerWorldLevelLimitUpEvent`): player-core's
    `PropChanged` of `WorldLevelLimit` translates to `WorldLevelLimitChanged { old, new }`; p0 the
    level, crossed adds 1; the refresh at 0 adds 1 when the limit is at least p0 (agent pick: the
    stored limit, which `level::refresh` raises at login, stands in for `calcWorldLevelLimit`).
  - `QUEST_GLOBAL_VAR_EQUAL` (p0 the var, p1 the value) and `DAILY_TASK_VAR_EQUAL` (p0 the task, p1
    the var index, p2 the value): `Leaf` entries, since player-quest is a peer; the game's seam
    installs each refresh (the var equals the value: progress set to 1, official
    `tryCorrectProgress(1)`) and runs it for every such watcher on `QuestGlobalVarChanged` and
    `DailyTaskVarChanged`, as official's step is its refresh. player-quest's `daily::var` turns
    public.
  - Not built: `MAIN_COOP_*` (player-quest answers `SaveMainCoopReq` `FAIL`, the pack has no save
    point graph, so no save point is ever reached), `UPGRADE_TALENT` (out of this run).
  - Tests: each handler and refresh against the harness, the window, the interval tick, the
    record rises and the motion bookkeeping as plain functions, the records' save round trip, the
    login times rotation, the seam's weekly boss event order and energy skill read. In-game
    checks go on `stats.rs`, `table/stats.rs` and the seam.
- [11-24-2026] (00:25:19) Built as designed above on `feat/player-watcher-stat-windows`. Every
  test was written before its code, but only player-core's login tests were seen failing on their
  `todo!()` stub; the rest first ran against the code. Tests: `stats.rs`
  (`the_skill_window_keeps_15_s_behind_the_newest_cast`,
  `the_energy_watcher_steps_once_per_15_s_while_the_window_holds_its_count`,
  `the_interval_reports_each_mark_a_second_after_the_last_report_then_clears`,
  `only_the_ability_states_official_code_names_have_a_bit`,
  `a_record_keeps_only_a_strictly_larger_value`, the three motion tests and
  `a_glide_ending_in_a_transfer_keeps_the_fly_records`), `table/stats.rs`, `table/player.rs`, the
  two weekly boss tests, `the_records_round_trip_and_an_old_save_loads_none`, player-core's
  `each_login_keeps_the_one_before_as_the_last_and_tells_the_watchers`, world-combat's
  `an_accepted_motion_change_tells_the_watchers_and_a_repeat_does_not` and
  `only_a_landing_that_hurts_marks_the_owner_hurt`, and the seam's weekly boss order and
  `the_energy_skill_is_the_current_depot_s`. In-game items on `stats.rs`, `table/stats.rs`,
  `table/player.rs` and the seam's `watcher.rs`, all unrun.
- [11-24-2026] (02:53:48) On `feat/proto-v72-m8-recovery-r2`: the `AbilityState` bits are 3.4's
  `ConfigElementType` name table, which the 7.2 client's state enum matches, so 32
  (`ElementWet`), 32768 (`ElementIce`), 8388608 (`ElementElectric`) and 16777216 (`ElementFire`)
  rows now count; `ElementFrozen` was wrongly 0x10000 and is 0x80 (0x10000 is `ElementFreeze`).
  `MAX_CRITICAL_DAMAGE` is built as designed above, with `ANIMAL_FEATURE_TAG_ID` 9001 from the 7.2
  pack (the client code holds no such constant); `ABILITY_STATE_PASS_TIME` stays unbuilt. Tests
  `each_ability_state_takes_its_bit_from_the_3_4_name_table`,
  `the_critical_damage_record_keeps_only_a_larger_hit_and_its_watcher_follows`,
  `a_monster_is_an_animal_only_with_feature_tag_9001` and the seam's
  `only_a_monster_without_the_animal_tag_keeps_a_critical_record`, each seen failing on a
  `todo!()` first; the save round trip carries the record. In-game items on `stats.rs` and the
  seam's `watcher.rs`, not run.
- [11-24-2026] (09:30:00) `PushTipsReadFinishReq` handler on `feat/m8-recovered-request-handlers`:
  `push_tips::on_read_finish` (official `onPushTipsReadFinishReq`) runs `read_finish` and answers
  its retcode with the tip echoed. Test `the_read_reply_echoes_the_tip_with_the_read_result` seen
  failing on a `todo!()` stub first. In-game check on `src/INDEX.md`, not run.
- [11-24-2026] (09:23:00) On `feat/player-watcher-world-leftovers`, from the in-game report that
  battle pass mission 72001 (`LOGIN`) read 2 of 1: official 3.4 raises `PlayerLoginEvent` at the
  end of `PlayerBasicComp::onLogin` and dispatches it at once, before the later comps' `onLogin`
  (the battle pass's `tryRefreshMission`) add new watchers, so a watcher an add makes new during a
  login never sees that login's event; here the event was drained after every `Login` hook, so a
  daily mission re-added on a new-day login counted the login twice. `feed` now skips `LoggedIn`
  for a watcher added (not restored from the save) at or after the login time; `WatcherState`
  keeps that time, runtime only. Test `a_login_watcher_added_during_a_login_counts_that_login_once`
  seen failing first. The reported case itself (a session left open across the reset, then a
  relog) is official: 3.4 neither clamps `addProgress` nor the battle pass's mission progress, so
  the restored watcher reads 2. The battle pass intro replaying after a relog is the client's:
  the server saves `is_viewed` (official `BattlePassScheduleBin.is_viewed`) and the relog's
  notify carries it. The 72001 in-game check is reworded, not run.
- [11-24-2026] (09:40:00) Design on `feat/player-watcher-world-leftovers` for the world leftovers
  of 11-23's routes, each official 3.4 (`player/watcher/watcher.cpp` and the fire sites named).
  Slots come from the class's fields and every 7.2 row's shape, as before.
  - Avatar and equipment kinds, on player-core events (`table/avatar.rs`, `table/equip.rs`):
    - `AVATAR_PROMOTE_EXCLUDING_PLAYER` (25 investigation rows): p0 the promote level, p1 the
      element code (p1 runs over the seven element codes 1 to 8 but 6, p0 only 1 to 4, and an
      avatar's promote level stops at 6, so the slots cannot swap). `WatcherEvent::AvatarPromoted`
      gains `element: Option<u32>`, `None` for an `AVATAR_IDENTITY_MASTER` avatar (official skips
      it); the element is official `Avatar::getElemType`, the current depot's energy skill's
      `costElemType` (the virtual the energy item op also compares against the ball's element).
      The step adds 1 when the element is p1 and the promotion crosses p0; the refresh sets
      progress to the formal non-master avatars of element p1 at promote level p0 or more
      (official `tryCorrectProgress`).
    - `ELEMENT_TYPE_CHANGE` (6 achievements): p0 the element; player-core's `change_element`
      emits the new `PlayerEventKind::ElementChanged { guid, old, new }` (official
      `triggerElementTypeChange` after `changeSkillDepotId`), fed as
      `WatcherEvent::ElementTypeChanged { element }`; adds 1 when the new element is p0.
    - `AVATAR_EXPEDITION` (13 rows): p0 a `,` or `;` list of cities, empty any. player-core emits
      the new `PlayerEventKind::ExpeditionFinished { guid, expedition_id }` when an expedition
      reaches `FinishWaitReward` (official `finishExpedition`, on the timer and when a spawn finds
      it due); fed as `WatcherEvent::ExpeditionFinished { city_id }`, the row's `cityId` (0
      without a row, as official); adds 1 when p0 is empty or lists the city.
    - `UPGRADE_TALENT` (1 investigation row): adds 1 on `SkillUpgraded`, fed as
      `WatcherEvent::SkillUpgraded` (official `AvatarSkillOrProudSkillLevelupEvent`; main has no
      proud skill upgrade). Its refresh is not built: official sums each depot's skill levels
      less one with its core proud skill's level less one, and what 3.4 keeps as that level is
      not settled (player-core sends the talent count in `core_proud_skill_level`).
    - `ANY_WEAPON_UPGRADE_NUM`, `ANY_RELIQUARY_UPGRADE`, `ANY_RELIQUARY_UPGRADE_NUM` (18 rows):
      official `WeaponAddExpEvent` and `ReliquaryAddExpEvent` fire once per `addExp` with exp
      below the max level, level-up or not, which is once per upgrade request here, where
      `WeaponUpgraded` and `RelicUpgraded` are already emitted for every upgrade; each adds 1.
  - World kinds:
    - `ELEMENT_BALL` (41 rows, global watcher 1019 among them): official `internalUseItem` raises
      `UseElementEnergyItemEvent` once per `ITEM_USE_ADD_ELEM_ENERGY` or `ADD_ALL_ENERGY` op with
      a current avatar, for a picked orb or particle and a used dish alike. world-combat's
      team energy path emits the new `ElementEnergyItemUsed { player }` once per such gain; the
      seam feeds `WatcherEvent::ElementEnergyItemUsed`; adds 1.
    - `UNLOCK_GATE_TEMPLE` (22 achievements, 4 investigation rows): p0 the gadgets, p1 a city (0
      any), p2 the areas (empty any), the chest kinds' layout. Official
      `GadgetInteractComp::interact` (a gadget with an interact row) counts the interact in
      `PlayerSceneComp::gadget_interact_num_map_`, then raises `InteractConsumeGadgetEvent` for
      the interacting player with the gadget's script area and that area's city. world-gadget's
      `GadgetInteracted` gains `interact_id: Option<u32>`; the seam feeds
      `WatcherEvent::GadgetInteractConsumed { gadget_id, area_id }` for a finished interact with
      one, the area read off the group's gadget entry as for chests. The count is kept in
      `UpgradeCounters::gadget_interacts`, saved as `WatcherCompBin.gadget_interacts` (field 8;
      old saves load none), raised before the event is fed (only watcher refreshes read it, as
      the level-up counts). The step adds 1 for a listed gadget in the city and areas; with p1 at
      0 the refresh raises progress to the listed gadgets' summed counts.
    - `KILL_MONSTER_IN_AREA` (official `KillMonsterByTagWatcher`, 6 rows): p0 the areas, p1 the
      describe ids. `WatcherEvent::MonsterDied` gains `area_id: Option<u32>` (the monster's group
      script entry area, `None` outside a group or without a config id, which official skips) and
      `describe_id`; adds 1 when both are listed.
  - Not built: `MONSTER_CATEGORY_DIE` (resources reads no `monsterCategory` from
    `InvestigationMonsterConfigData`; 3.4's `MonsterCategory` is `Common` 1, `Elite` 2, `Boss` 3),
    `STEAL_FOOD_TIMES` (resources reads no gather `areaId`), `WORLD_BOSS_REWARD` (world boss
    chests do not open yet), `FINISH_DUNGEON_AND_CHALLENGE_REMAIN_TIME_GREATER_THAN` (official
    reads `DungeonScene::challenge_left_time_map_`, which world-dungeon does not keep),
    `ABILITY_STATE_PASS_TIME` (world-ability keeps no state start time or first source).
  - Tests: each handler and refresh against the harness, the translations, the counter's save
    round trip, player-core's two new events, world-combat's energy event, the seam's monster
    area and interact routes. In-game items go on `table/avatar.rs`, `table/equip.rs`,
    `table/world.rs` and the seam's `watcher.rs`.
- [11-24-2026] (09:55:19) Built the world leftovers on `feat/player-watcher-world-leftovers` as the
  09:40 design, tests first, with these departures:
  - `AVATAR_EXPEDITION`: only an expedition the wall timer finishes emits `ExpeditionFinished`;
    one a spawn catches up while the player was away emits nothing (official raises it from
    `ExpeditionComp::onLogin`, after the watchers are back).
  - `ELEMENT_BALL`: world-combat emits `ElementEnergyItemUsed` from the team energy path, which
    only the item paths reach with a `Ball` or `All` gain.
  - `UNLOCK_GATE_TEMPLE`: `feed` now counts every input into `UpgradeCounters`, the level-ups
    included, so a seam route counts as a player-core event does.
  - `KILL_MONSTER_IN_AREA`: the area is read in the first hater's scene, as the haters share the
    monster's. The seam's area and interact routes are in-game checks only.
  - Still not built, each waiting outside this crate: `MONSTER_CATEGORY_DIE` (resources),
    `STEAL_FOOD_TIMES` (resources' gather area and the guest check), `WORLD_BOSS_REWARD`
    (world-gadget's boss chests), `FINISH_DUNGEON_AND_CHALLENGE_REMAIN_TIME_GREATER_THAN`
    (world-dungeon's challenge left time), `ABILITY_STATE_PASS_TIME` (world-ability's state
    start), and `UPGRADE_TALENT`'s refresh (the core proud skill level).
  - The chest area lookup, the counters' call site and the team energy path changed, so their
    ticked chest, level counter and particle checks are unticked until rerun.
- [11-24-2026] (06:30:00) Post-3.4 client types and the stage watcher (`feat/m8-recovery-r3`):
  - The 7.2 client's watcher trigger enum (dump constants) agrees with every 3.4 code. Its members
    with no 3.4 code that the client itself runs (a `TRIGGER_*` the 7.2 pack lists on a watcher
    row and the client sends in `WatcherEventTypeNotify`) are 17, written in Open-Shen-Protocol's
    `v72/client_codes.toml` under `watcher_trigger_type`: `NATLAN_RELATION_COMPLETE` 18, the
    music game book kinds 19 to 22, 27 and 28, `RELIC_DUST_PAGE` 23,
    `OPEN_INSTRUMENT_WIDGET_PAGE` 24, `DUNGEON_REWIND_HINT` 29, `ADVENTURE_GLOSSARY_UNLOCK` 30,
    `ROLE_COMBAT_OPEN_SHOP` 4711, `ROLE_COMBAT_OPEN_BUILD_EVENT_DETAIL` 4714,
    `CHAR_MASTER_OPEN_DETAIL_PAGE` 4807, `OPEN_TEAM_SIDE_SELECT_DIALOG` 5031,
    `CLIENT_SUBSCRIBE_BEYOND_LEVEL` 6111, `CLIENT_OPEN_EDIT_BEYOND_PERSONAL` 6113. Each is a
    `Recovered` client entry; `client.rs` maps a type report by its 7.2 code when it is not a 3.4
    code. `MONSTER_WITH_GV` (17) and `GENERAL_GADGET_WITH_GV_OR` (25) stay out: no evidence the
    client reports them by type. Tests `a_recovered_code_names_its_post_3_4_type`,
    `a_type_report_by_its_7_2_code_steps_a_recovered_client_watcher`,
    `every_recovered_client_type_has_a_7_2_code`, seen failing first.
  - `COMBAT_MULTICOND_CONFIG_COMMON` is a `Stage` entry: `WatcherEventStageNotify` for a stage in
    `params[1]` adds `add_progress` to that stage's var, then progress is the lowest stage count
    (`params[2]` 1, AND) or the highest (2, OR); another logic keeps the count only (official
    `tryUpdateProgressImpl`). Tests in `stage.rs`, seen failing first.
  - The miracle ring kinds (1016) stay waiting: 7.2's miracle ring `$type` is now named (072), but
    the kind is `Activity`, answered and never built, so nothing reports them.
  - In-game checks on `src/INDEX.md` (`client.rs`, `stage.rs`), not run.
- [11-24-2026] (09:41:00) Five activity play leaves added: `FINISH_FIND_HILICHURL_LEVEL`,
  `FUNGUS_FIGHTER_CAPTURE_FUNGUS`, `VINTAGE_FINISH_CAMP` (062) and `GALLERY_BALLOON_REACH_SCORE`,
  `GALLERY_FALL_REACH_SCORE` (032 from 051's settle), each step transcribed from its 3.4 class
  (`feat/feature-activity-play-watchers`). The other 3.4 activity play kinds of the catalog keep no
  entry until their plays exist (062 "Play watcher leaves").
- [11-24-2026] (10:52:00) M8 combat reaction and ability kinds on
  `feat/world-combat-server-reactions`: `stats::element_reaction` with `ReactionStats` (kept only
  while the player holds one of the three reaction kinds) steps the `ELEMENT_REACTION_TIMELIMIT_*`
  leaves; `hurt_by_ability` and `KilledByAbility` move `CUR_AVATAR_HURT_BY_SPECIFIC_ABILITY` and
  `KILLED_BY_SPECIFIC_ABILITY`; the seam routes 043's `WatchedReaction`, `CreatureDamaged` and
  `AvatarDied`. Agent picks: the early-out above, and a p0 pair that fails to parse never holds.
  Not built: `ELEMENT_REACTION` (no 3.4 type, all 29 rows are RoleCombat targets). Tests seen
  failing on `todo!()` first; in-game checks on player-watcher's `stats.rs` and `table/stats.rs`.
- [11-24-2026] (12:24:02) Design, M8 world leftovers 2 (sweep E), from official 3.4
  `MonsterCategoryDieWatcher`, `MpAreaGatherTimesWatcher` with `triggerMpAreaGatherTimes` and
  `PlayerMpComp::isInOtherWorldOrScene`, `FinishDungeonAndChallengeRemainTimeGreaterWatcher` with
  `DungeonScene::getChallengeLeftTime`, and `UpgradeTalentWatcher::refreshProgressImpl`:
  - `MONSTER_CATEGORY_DIE` (12 rows, p0 the category code, p1 `可联机`): a `Server` entry on
    `MonsterDied`; official `getInvestigateionMonsterCategory` reads the monster's category off
    the handbook's enemy rows, so 017 reads `InvestigationMonsterConfigData.monsterCategory`
    (`Common` 1, `Elite` 2, `Boss` 3) and `ExplorationTables::monster_category` returns the
    first row listing the monster. Adds 1 when the category is p0 and p1 allows co-op or the
    world is single player, as `MONSTER_DIE`.
  - `STEAL_FOOD_TIMES` (3 achievements, p0 `;` areas): a `Server` entry on the new
    `WatcherEvent::MpAreaGathered { area_id }`; 017 reads `GatherExcelConfigData.areaId`,
    world-gadget's `Gathered` carries it, and the seam feeds the gatherer when the scene's owner
    (a dungeon's creator, else the world owner) or the world owner is someone else. Adds 1 when
    p0 lists the area.
  - `FINISH_DUNGEON_AND_CHALLENGE_REMAIN_TIME_GREATER_THAN` (6 rows, p0 dungeon, p1 challenge
    index, p2 seconds): a `Leaf` the seam reports to each player of a won dungeon. World-dungeon's
    `DungeonScene` keeps each finished challenge's left time by group and index
    (`challenge_left_times`, from world-group's `ChallengeFinished.left_time_s`), and
    `challenge_left_time(index)` is the least over the groups, none when no challenge of that
    index finished. The step adds 1 when the dungeon is p0 and p2 is at most that time (0 when
    none, as official). Agent pick: official also refreshes the time on each challenge timer
    tick, which only matters for a challenge still running at the win; that tick is not kept.
  - `UPGRADE_TALENT` refresh: the sum over formal avatars of every depot's skill levels less one
    and its core proud skill level less one, raising progress to it. The core proud level is the
    talent count, as player-core's avatar info sends it (agent pick); inherent proud skills stay
    at level 1, so they add nothing, as official.
  - Tests first, each against a `todo!()`: resources' row reads and `monster_category`,
    world-dungeon's `challenge_left_time`, the three steps and the refresh against the harness,
    the seam's remain time step. In-game: the seam's gather and settle routes.
- [11-24-2026] (12:38:35) Built M8 world leftovers 2 as designed (`feat/m8-sweep-e-batch-2`):
  017's `monsterCategory` and gather `areaId`, `ExplorationTables::monster_category`,
  world-gadget's `Gathered` area, world-dungeon's `ChallengeLeftTimes`, the two `Server` entries
  with `WatcherEvent::MpAreaGathered`, the seam's leaf and gather route, and `UPGRADE_TALENT`'s
  refresh. Tests seen failing on `todo!()` stubs, then passing. Still waiting outside this crate:
  `WORLD_BOSS_REWARD` (world-gadget's boss chests do not open) and `ABILITY_STATE_PASS_TIME`
  (world-ability keeps no state start time or first source). In-game checks unticked, not run.
- [11-24-2026] (20:06:00) Coop graph names (R7): the resource pack's name map now names the
  `BinOutput/Coop` keys `MAIN_COOP_*` needs (save points, `isEnd`, temp values, `isCoopVar`, every
  node class); 060's progress entry of the same day has the reading. `MAIN_COOP_*` stays unbuilt:
  no save point is reached until 060 builds the coop graph step.
- [11-24-2026] (14:15:29) M8 `WORLD_BOSS_REWARD` on `feat/m8-sweep-e-batch-3`:
  `WatcherEvent::BossChestTaken` from 057's player event, the `Server` entry adding one per take,
  and its refresh raising a p0 `is_trace_back` watcher to 057's lifetime takes (official adds
  `progress - total`, which wraps; `Step::Max` kept). Tests seen failing on `todo!()` first; the
  in-game check on player-watcher's `table/dungeon.rs`, not run.
- [11-24-2026] (14:25:52) M8 `ABILITY_STATE_PASS_TIME` on `feat/m8-sweep-e-batch-3`:
  `ability_state_passed` (above 2999 ms, with a 3.4 bit), `WatcherEvent::AbilityStatePassed`, the
  `Server` entry (p0 the bit, p1 the least ms), and the seam's route of 044's `AbilityStatePassed`
  with `is_non_animal_monster` as its timer hook. Tests seen failing on `todo!()` first; the
  in-game check on player-watcher's `table/stats.rs`, not run.
- [11-24-2026] (18:32:25) `MAIN_COOP_SAVE_POINT_AND`, `MAIN_COOP_SAVE_POINT_OR` and
  `MAIN_COOP_VAR_EQUAL` on `feat/quest-coop-graph`: `Leaf` entries the seam reports from
  player-quest's `MainCoopSaved` (the `_AND` matcher marks each listed save point and steps on
  the last) and `MainCoopVarSet`. Tests seen failing on `todo!()` first; the in-game check on the
  seam's `watcher.rs`, not run.
- [11-24-2026] (19:59:15) Tasks, human, 11-24-2026: tick the handler groups task, since only
  `ELEMENT_REACTION` remains and it is out of scope; `ELEMENT_REACTION` is now its own open task.
- [11-24-2026] (22:45:00) Glide states on `fix/world-glide-and-detector`: the 7.2 client glides
  in `FLY_IDLE`, `FLY_SLOW` and `FLY_FAST` and never sends `FLY` (seen in-game). Official 3.4 tests
  only `MOTION_FLY` in `setIsInFly`, `procStaminaInTimer` and `checkMoveSpeed`, so the three 7.2
  states count as `FLY` through one classifier, `open_shen_ecs::motion::is_gliding`, used by
  player-watcher's `MotionTimes`, world-combat's `tick_kind` and world-scene's `speed_step`. Unit
  tests on the classifier and each caller, written failing first; in-game: a 10 s glide raises
  81020/81021 and drains stamina (player-watcher's `stats.rs`, world-combat's `stamina.rs`), not
  run.
- [11-24-2026] (23:58:00) B-12 on `fix/world-combat-fall-and-aura`: "watchers 5006005 to 5006008
  never progress" is not a server fault. Activity 5006's rows are delivery watchers
  (`ActivityDeliveryWatcherDataConfigData`), which official `DeliveryActivity` keeps silent:
  progress only fails the day's delivery quests, and no `ActivityUpdateWatcherNotify` follows,
  ours neither. The 7.2 client reports the aura as official expects: an
  `ABILITY_META_MODIFIER_CHANGE` adding `ElementAbility_Ice`'s `IceModifier` (state `ElementIce`)
  on the avatar, resolved by `parent_ability_name` since its `target_id` names a 7.2 client-only
  entity. The tester's saved player then held 5006005 at 1 (its one Cryo application),
  5006006 at 18 and 5006007 at 36. No code change; the check's wording now names an observable
  (player-watcher's `stats.rs` entry and feature-activity's `delivery.rs`).
- [11-25-2026] (14:16:35) Design, M8 watcher kinds batch (`feat/player-quest-watcher-kinds`), each
  official 3.4 (`player/watcher/watcher.cpp`, the fire sites named); slots from the param
  struct's field order and every 7.2 row:
  - `WORLD_GATHER` (9 activity rows, official `WorldGatherWatcher` on `WorldGatherEvent`): p0
    the groups, p1 the gather point types (`WorldGatherWatcherParam` is `group_id_set`, then
    `point_type_set`; every row's p0, as `302001005`, is a 3.4 activity 2001 group). Adds 1 when
    both are empty, or the groups are empty and p1 lists the point type, or p0 lists the group
    and the types are empty (both filled never counts, as official). `GatherComp` raises it for
    the scene's own player: world-gadget's `Gathered` gains `point_type`, and the seam feeds
    the world owner the new `WatcherEvent::WorldGathered { group_id, point_type }`.
  - `FINISH_BLOSSOM_GROUP_VARIABLE_GT` (4 activity rows, official
    `FinishBlossomGroupVariableGTWatcher` on `FinishBlossomProgressEvent`): p0 the refresh type,
    p1 the group variable, p2 the value (the struct is `refresh_type`, `variable_value`,
    `variable_name`; the rows' only string sits in p1). Adds 1 when the refresh type is p0 and
    the camp group's variable is at least p2 (official `variable_value <= value`, so "GT" is not
    strict); a variable the group lacks counts nothing. Official reads the group at the
    `SetBlossomScheduleStateByGroupId` call, before the rest of the script runs (the bomb
    blossom's `RefreshBlossomGroup` resets its variables right after), so the script binding
    hands `set_schedule_state` the group's variables and `BlossomProgressFinished` carries them.
    A `Leaf` entry feature-exploration reports beside the other blossom kinds.
  - `PLATFORM_START_MOVE` (2 global watchers, official `PlatformStartMoveWatcher`): p0 the
    gadgets. Raised by `startMove` only for a `ByScriptLib` start of a stopped platform, to the
    scene's own player: world-gadget's `platform::start` (only `StartPlatform` calls it) emits
    the new `PlatformStarted { gadget_id }`, the seam feeds the world owner
    `WatcherEvent::PlatformStarted`.
  - `INTERACT_GADGET_WITH_INTERACT_ID` (1 achievement, official
    `InteractGadgetWithInteractIdWatcher` on `InteractConsumeGadgetEvent`): p0 the interact ids.
    `WatcherEvent::GadgetInteractConsumed` gains `interact_id`, which the seam already holds.
  - `UNLOCK_SCENE_POINT` (1 achievement, official `UnlockScenePointWatcher`, raised by
    `PlayerSceneComp::unlockPoint` beside `UnlockTransPointEvent`): p0 the scene, p1 the points.
    A `Server` entry on `PointUnlocked` adding 1 for a listed `DungeonEntry` of scene p0; the
    refresh, in the main world scene only, raises progress to the listed unlocked
    `DungeonEntry` points of type `Normal`.
  - `TALK_NUM` (1 achievement, official `TalkNumWatcher` on `CompleteTalkEvent`): adds 1 per
    finished talk; player-quest's `TalkFinished` is the event, fed as
    `WatcherEvent::TalkCompleted`.
  - `ENTER_CLIMATE_AREA` (1 global watcher, official `EnterClimateAreaWatcher`): p0 the climate
    types. `updateClimateMeter` raises it when the area's climate type changes to a nonzero one;
    world-scene's climate update emits the new `ClimateAreaTypeEntered { uid, climate_type }`,
    fed as `WatcherEvent::ClimateAreaEntered { climate_type }`.
  - Stays out: `RELIQUARY_SET_NUM` (p0 is `min_rank_level`, but the three rows leave
    `same_set_reliquary_count` empty and the parser that defaults it has no decompiled body; the
    rows' text reads "4-piece set").
  - Tests first, each against a `todo!()`: every step and refresh against the harness, the
    blossom matcher, world-gadget's gather point type and platform start event, world-scene's
    climate area event. In-game: the seam's routes.
- [11-25-2026] (14:33:23) Built the 14:16 design on `feat/player-quest-watcher-kinds`; every test
  was seen failing on its `todo!()` stub (or, for the new event fields, an emit of 0 or none)
  first. In-game checks under QST-245, QST-246 and FEA-138 in `docs/CATALOGUE.md`, not run.
  Still out, most used first, each needing more than this batch read: `RELIQUARY_SET_NUM` (the
  same-set count's default, above), `FINISH_ALL_ARENA_CHALLENGE_WATCHER_IN_SCHEDULE` (the arena
  challenge activity's watchers), `WEAR_RELIQUARY` (player-core's `EquipChanged` says neither
  wear nor take-off, and the take-off needs a subtracting step), `TELEPORT_WITH_CERTAIN_PORTAL`
  (which jumps official `jumpToScene` gives a point id), `DONE_DUNGEON_WITH_SAME_ELEMENT_AVATARS`
  (the dungeon team's elements at the win), `GADGET_INTERACTABLE` (every path that turns a
  gadget interactable), `DUNGEON_ENTRY_TO_BE_EXPLORED`, `FULL_SATIATION_TEAM_AVATAR_NUM`,
  `SHIELD_SOURCE_NUM`, `SIT_DOWN_IN_POINT`, `CAPTURE_ENV_ANIMAL_REACH_NUM` and
  `KILL_GADGETS_BY_SPECIFIC_SKILL`.
- [11-25-2026] (15:17:31) Design, watcher kinds batch 2 (`feat/player-watcher-equip-kinds`), each
  official 3.4 (`player/watcher/watcher.cpp`, the fire sites named). Human answers, 11-25-2026:
  an empty same-set count means 4 (the rows say "4-piece set"); `WEAR_RELIQUARY` follows official
  and subtracts on a take-off.
  - Player-core's `EquipChanged` becomes official `WearOrTakeOffEquipEvent`: one event per
    `internalWearEquip` or `internalTakeOffEquip`, carrying the item id and `EquipChange::Worn`
    or `TakenOff`, in official `wearEquip` order (the other wearer takes the item off, the avatar
    takes its old one off, wears the item, then the other wearer wears the old one).
  - The watcher's `WatcherEvent::RelicChanged { item_id, change, relics }` is that event for a
    formal avatar's artifact (weapons and trial avatars are dropped, as both watchers ignore
    them); `relics` are the artifacts the avatar wears once that step is done, read from its
    `Equipment` with the event's slot set to the item (worn) or emptied (taken off), so a swap's
    first steps see the state official saw. `Step::Sub` is official `subProgress`, floored at 0.
  - `WEAR_RELIQUARY` (1 investigation row, p0 the artifact count): a wear leaving the avatar at
    exactly p0 adds 1, a take-off leaving it one below p0 subtracts 1. Refresh: progress set to
    the formal avatars wearing at least p0 (official `tryCorrectProgress`, which can lower it).
  - `RELIQUARY_SET_NUM` (3 investigation rows, p0 the lowest rank, p1 the same-set count, empty
    read as 4): an avatar qualifies when one set id (0 included, as official) has at least p1
    worn artifacts of rank p0 or above. A step compares the avatar before (the worn item left
    out, or the taken-off one put back) with after, adding 1 when it starts to qualify and
    subtracting 1 when it stops. Refresh: progress set to the qualifying formal avatars.
  - `DONE_DUNGEON_WITH_SAME_ELEMENT_AVATARS` (1 achievement, p0 the count): official
    `onDungeonSucceed` counts the player's scene team avatars by `getCurElementType` (the
    current depot's energy skill element, 0 without one) after `FinishDungeonEvent`. The
    watcher feeds `WatcherEvent::DungeonTeamDone { most_of_one_element }` right after a
    `DungeonFinished`, from player-core's `FieldAvatars` owned by the player; adds 1 when that
    count is p0 or more.
  - `TELEPORT_WITH_CERTAIN_PORTAL` (1 achievement, p0 the point): official `jumpToScene` raises
    it for every jump to a scene point (the point overload sets the reason's point id) into the
    player's own world's main scene. World-scene's `begin_transfer` emits the new
    `PointJumpStarted { uid, scene_id, point_id }` when it starts a `TransferDest::Point`
    transfer in this world; the seam feeds it as `WatcherEvent::PointJumped { scene_id,
    point_id }`. Adds 1 when the scene is the main world scene (3, as every big world's) and the
    point is p0.
  - Tests first, each against a `todo!()`: player-core's event order on a swap and a take-off,
    the watcher's translation, every step and refresh against the harness, world-scene's jump
    event. In-game: the four kinds, each on its 7.2 row.
- [11-25-2026] (15:34:07) Built the 15:17 design on `feat/player-watcher-equip-kinds`; every test
  was seen failing on its `todo!()` stub first. Player-core's `EquipChanged` carries the item and
  `EquipChange` and is raised once per official take-off or wear (its only reader is this
  crate). In-game checks under QST-250, QST-251 and QST-252 in `docs/CATALOGUE.md`, not run.
  Still out, each needing a producer this batch did not build:
  - `FINISH_ALL_ARENA_CHALLENGE_WATCHER_IN_SCHEDULE`: official reads `ArenaChallengeActivity`'s
    schedule and level watchers (`watcher_for_activity.cpp`); feature-activity has no arena
    challenge activity yet.
  - `FULL_SATIATION_TEAM_AVATAR_NUM`: official `Avatar` raises `FullSatiationEvent` when its
    satiation turns full and the watcher sets progress to `foreachMyAvatarInSceneTeam`'s full
    avatars; world-combat's satiation raises no event and this crate cannot read it, so it needs
    a combat event and a seam-installed leaf refresh.
  - `SHIELD_SOURCE_NUM`: the shield source count official keeps per avatar has no counterpart in
    world-ability.
  - `SIT_DOWN_IN_POINT`: p1 names a scene dummy point (`SitPointOnStatue_ForAchievement`), which
    the param parser turns into a position; no dummy point table is loaded for watchers.
  - `CAPTURE_ENV_ANIMAL_REACH_NUM`: official `EnvAnimalEvent` comes from the gadget and monster
    env animal comps' catch; world-gadget raises no such catch.
  - `GADGET_INTERACTABLE`: official `Gadget::setEnableInteract` raises it to the gadget's owner;
    its guard and owner read were not transcribed this batch.
  - `KILL_GADGETS_BY_SPECIFIC_SKILL`: needs the killing ability's name on a gadget death, which
    043's hit path does not fill.
  - `DUNGEON_ENTRY_TO_BE_EXPLORED`: official `Scene` raises it with `DungeonEntryToBeExploreNotify`
    when a dungeon entry joins its not-explored set; no such state exists on main.
- [11-25-2026] (21:30:00) on `fix/clock-rewind-weekly-boss-and-wood`: the `LOGIN` and
  `ACCUMULATE_DAILY_LOGIN` watchers counted a login whose last login was on any other reset day, so
  a relog after `time reset` (the last login stamped at a `time shift`) counted a day again. Only a
  login on a later reset day than the last counts now. Test
  `a_login_after_a_rewind_counts_no_day_until_a_later_one`, seen failing first. In-game check
  under QST-162, not run.
- [11-25-2026] (21:33:54) on `fix/clock-rewind-keep-later-stamps`: a login at a rewound clock
  stamped `LoginTimes.cur` with the rewound now, so the next login, once real time reached the
  later day, saw a new day and counted it again. player-core's `stamp_login` keeps the later of
  the old `cur` and now. Test
  `a_login_at_a_rewound_clock_keeps_the_later_login_as_the_current_one`, seen failing first.
  In-game check under QST-162, not run.
- [11-25-2026] (22:58:11) Design, avatar and equipment kinds (`feat/player-quest-avatar-equip-watchers`),
  each official 3.4 (`player/watcher/watcher.cpp`, the fire sites named). The plan's "stay out" for
  `START_AVATAR_EXPEDITION` is lifted (QST-234 asks for it; nothing in it is guessed).
  - `START_AVATAR_EXPEDITION` (no 7.2 row): official `ExpeditionComp` raises
    `AvatarExpeditionStartEvent` once a start's timer runs; the watcher adds 1 for each. Player-core's
    `expedition::start` raises the new `PlayerEventKind::ExpeditionStarted { guid, expedition_id }`,
    translated to `WatcherEvent::ExpeditionStarted`.
  - `FULL_SATIATION_TEAM_AVATAR_NUM` (achievement 82040, no params): official `Avatar::addSatiation`
    raises `FullSatiationEvent` when an add ends with a penalty or above the bound; the watcher's
    step is its refresh, `tryCorrectProgress` to `getFullSatiationTeamAvatarNum` (the player's own
    scene team avatars with `isSatiationFull`). World-combat's `add_satiation` emits the new
    `AvatarSatiationFull { player }` per such avatar. The kind is a `Leaf`: this crate cannot read
    satiation, so the seam installs the refresh (`Step::Set` to the player's own `FieldAvatars`
    that `satiation_full` holds for) and reruns it on the event.
  - `SHIELD_SOURCE_NUM` (achievement 82062, p0 the count): official `AbilityComp::addMixins` keeps
    per avatar a count of held `GlobalSubShieldMixin`, `ElementShieldMixin` and `EliteShieldMixin`
    per ability name (`removeMixins` takes one back, erasing at 0) and, on each add, calls
    `triggerShieldSourceUpdate` with the number of names, which raises `ShieldSourceNumUpdateEvent`
    above 2. World-ability keeps `ShieldSources` (by ability hash) on the avatar in its mixin add
    and remove hooks and emits the new `ShieldSourceNumUpdated { uid, source_num }` on each add; the
    seam feeds it as `WatcherEvent::ShieldSourceNumUpdated`. The step adds 1 when the count is
    above 2 and at least p0.
  - Stays out: `OBTAIN_AVATAR` (no 7.2 row). Official compares `getAvatarFilterParam` of the
    obtained avatar under the watcher's filter type (1 avatar id, 2 weapon type, 3 element) with its
    filter param, but `rewriteAndCheckWatcherParam` has no decompiled body, so which slot holds
    the type is unknown.
  - Tests first, each against a `todo!()`: the expedition start event, world-combat's full event,
    world-ability's shield source count, every step against the harness, the seam's full team
    count. In-game: 82040 and 82062.
- [11-25-2026] (23:40:00) Built the 22:58 design on `feat/player-quest-avatar-equip-watchers`; every
  test was seen failing on its `todo!()` stub first (the expedition start test on the missing
  event). In-game checks under QST-253 in `docs/CATALOGUE.md`, not run. `OBTAIN_AVATAR` waits on
  open question 1 (QST-234).
- [11-26-2026] (00:16:48) `OBTAIN_AVATAR` on `feat/proto-v72-page-close-and-refine-batch`, built on
  the orchestrator's assumption q153 for open question 1 (p0 the filter type, p1 the value),
  pending the human. Official `PlayerAvatarComp::addAvatar` raises `ObtainAvatarEvent` for each new
  formal avatar; `ObtainAvatarWatcher` adds 1 when `getAvatarFilterParam` (1 the avatar id, 2 the
  row's weapon type, 3 an element through a virtual call this plan reads as the current element,
  any other type 0 after a log) equals the filter param. Player-core's `AvatarObtained` becomes
  `WatcherEvent::AvatarObtained` with the row's weapon type and the avatar's current element.
  Tests `obtain_avatar_counts_an_avatar_whose_filter_param_matches` and
  `obtain_avatar_reads_zero_for_an_unknown_filter_type`, seen failing on a `todo!()` first. No 7.2
  row uses the kind, so its in-game check under QST-254 waits on one.
- [11-26-2026] (00:45:53) Design, the rest of 032's routes (QST-146, `feat/game-watcher-routes-rest`).
  A sweep of every trigger type on the 7.2 achievement, battle pass, investigation, global and
  world watcher rows against `HANDLERS` and the events on main: every `Server` entry's
  `WatcherEvent` is already built from player-core or a seam route, and every `Leaf` entry has a
  reporter. One 3.4 kind has a producer on main that no route reads:
  - `VEHICLE_FRIENDS` (achievement 81076, p0 the vehicle type; the row's p1 is unread, as
    `VEHICLE_KILLED_BY_MONSTER`'s): official `enterVehicle` calls `triggerVehicleFriends` after
    `EnterVehicleEvent`. When the rider boarded a vehicle another player owns, and that owner
    rides a vehicle the rider owns (`getCurVehicle`, then that vehicle's owner), both players get
    `VehicleFriendsEvent` with the boarded vehicle's type; the watcher adds 1 when it equals p0.
    The seam's `vehicle_entered` route (world-gadget's `VehicleEntered`) feeds
    `WatcherEvent::VehicleFriends { vehicle_type }` to both after `VehicleEntered`, reading the
    seats through world-gadget's `riding`.
  - Tests first, each against a `todo!()`: the handler against the harness, the seam's swap
    check over two vehicles. In-game: 81076 in co-op, under QST-171 (held by L3-4).
  - Not routed, no producer on main: `VEHICLE_DASH` (official takes the seconds since the
    avatar's last motion state change on the scene clock and the rider's vehicle type; neither
    rides on world-combat's `AvatarMotionChanged`), `FETTER_LEVEL_AVATAR_NUM` (player-core's
    `fetter::add_exp` raises no level event), `GADGET_INTERACTABLE`, `SIT_DOWN_IN_POINT`,
    `DUNGEON_ENTRY_TO_BE_EXPLORED`, `FINISH_ALL_ARENA_CHALLENGE_WATCHER_IN_SCHEDULE` (each above,
    11-25), `MP_PLAY_BATTLE_WIN` and `REACH_MP_PLAY_SCORE` (world-play has no scene play battle
    settle).
  - Producer on main, but post-3.4 with more than one reading (recovery, not a route):
    `FINISH_CHAPTER` (52 investigation rows, p0 a chapter; player-quest's `ChapterStateChanged`;
    whether it refreshes from chapters finished before the target opens),
    `ANY_RANK_LEVEL_RELIQUARY_UPGRADE_LEVEL` (60 battle pass rows, p0 `5`; a level or a rank),
    `TOWER_STARS_NUM_CROSS_BP_SCHEDULE` (16 battle pass rows; what crossing the schedule counts).
- [11-26-2026] (01:26:00) Design, QST-146 continued (`feat/player-watcher-post34-kinds`).
  - The three post-3.4 kinds with a producer on main are built on the orchestrator's readings,
    each an assumption pending the maintainer (Types added after 3.4):
    - `FINISH_CHAPTER` (52 investigation and 38 reunion rows, p0 a chapter, progress 1): a
      `Recovered` leaf. The seam installs its refresh (`Step::Set(1)` once player-quest's
      `QuestBook` holds chapter p0 at `End`), so a target added after the chapter ended shows
      done, and reruns it on `ChapterStateChanged` to `End`.
    - `ANY_RANK_LEVEL_RELIQUARY_UPGRADE_LEVEL` (60 battle pass rows, p0 `5`): a `Recovered`
      `Server` entry on `RelicUpgraded`. An artifact of rank p0 or above adds the levels it
      gained (`new - old`); no refresh.
    - `TOWER_STARS_NUM_CROSS_BP_SCHEDULE` (16 battle pass rows, no params): a `Recovered` leaf
      feature-tower reports beside `TOWER_STARS_NUM` with the same step, the stars a pass added.
      The battle pass adds and drops the mission with its schedule, so only stars earned while
      the schedule runs count.
  - `FETTER_LEVEL_AVATAR_NUM` (achievements 80020 to 80022, p0 the friendship level), official
    `FetterMaxLevelAvatarNumWatcher`, a `RefreshableServerWatcher`: `FetterComp::addExpNumber`
    raises `FetterLevelUpdateEvent` once when an exp add moved the level. Player-core's
    `fetter::add_exp` emits `PlayerEventKind::FetterLevelUp { guid, level }` (054's name) then;
    `translate` turns it into `WatcherEvent::FetterLevelUpdated`. Step and refresh are both
    `tryCorrectProgress` to `getFetterLevelGreaterAvatarNum`: `Step::Set` to the formal avatars
    whose friendship is at p0 or above.
  - `VEHICLE_DASH` (achievement 81078, p0 the vehicle type, p1 the fewest seconds), official
    `VehicleDashWatcher`. Official `Avatar::setMotionState` keeps
    `last_motion_state_change_time_ms_` from the move's `EntityMoveInfo.scene_time` (the
    client's scene clock), and when the kept state leaves `MOTION_SKIFF_DASH` with the clock not
    run back, calls `triggerVehicleDash(getCurVehicleType(), elapsed / 1000)`; the watcher adds 1
    when the type is p0 and the seconds at least p1. World-combat's `StaminaMotion` keeps
    `changed_ms` and `AvatarMotionChanged` carries `held: Option<Duration>`, how long `from` was
    kept; world-gadget's `rider_vehicle_type` is official `getCurVehicleType`; the seam's motion
    route feeds `WatcherEvent::VehicleDashed { vehicle_type, dash_s }` before the stat collectors,
    as official runs it before `tryTriggerFlyAndDashWatcher`.
  - Tests first, each against a `todo!()`: player-core's level event, the watcher steps against
    the harness, world-combat's held time, world-gadget's rider vehicle type, the seam's dash
    seconds, feature-tower's cross schedule report. `FINISH_CHAPTER`'s refresh reads
    `QuestBook`, which the game crate cannot build in a test: a table test and an in-game check.
    In-game: investigation target 64001, battle pass missions 40101 and 40113, achievements
    80020 and 81078.
- [11-26-2026] (07:06:59) on `fix/feature-battlepass-login-mission-later-clock` (L12-5): the
  second count of mission 72001 came from no rewound login. Each run shifted the clock while the
  player was online, so the daily refresh restarted 72001 at once (its refresh counts that day),
  and the next relog at the shifted clock counted the login again, its last login being on an
  earlier day: official 3.4 `LoginWatcher` does the same for a session left open across a reset.
  The step lands after the login burst and a finished mission sends no update, so the 2 first
  showed in the `BattlePassAllDataNotify` of the relog after `time reset`. The rewound login itself
  counted nothing (`stamp_login` keeps the later login). One rewind case did count: a refresh at a
  shifted clock with no login there, then `time reset`, then a login on a later real day before
  the shifted one. `LOGIN` and `ACCUMULATE_DAILY_LOGIN` now count nothing while 054's
  `DailyReset` holds a later day. Test
  `a_login_while_the_daily_reset_holds_a_later_day_counts_nothing`, seen failing first;
  `a_relog_after_a_shift_and_a_reset_counts_no_second_day` pins the shift, login, reset, relogin
  case. Sign-in rewards are an empty stub (`SignInInfoRsp`), so no other path counts logins. The
  QST-162 checks shift while logged out now; in-game, not run. One edge stays: after a shift
  while logged out, a login, then `time reset`, a login on the real day equal to the shifted day
  counts the battle pass `LOGIN` mission once more; accepted with no per-watcher add day saved
  (human, 11-28-2026).
- [11-26-2026] (05:40:00) Design, QST-235's last two kinds (`feat/world-scene-open-leftovers`), each
  official 3.4 (`player/watcher/watcher.cpp`, the fire sites named).
  - `SIT_DOWN_IN_POINT` (1 achievement, 81005: p0 `3`, p1 `SitPointOnStatue_ForAchievement`):
    official `FightHandler::onEvtAvatarSitDownNotify`, past its scene and current avatar checks,
    calls `triggerSitDown` with the player's scene id and the notify's `position`, and the
    watcher adds 1 when the scene is p0 and that position lies within 10 (3D `getDistance`) of
    the param position. The param parser has no body; its struct keeps a scene id and a position,
    so p1 is read as the scene's dummy point of that name (the 7.2 row, like AstaPS-Resource's,
    names one of scene 3's dummy points). World-combat's `on_sit_down` emits the new
    `AvatarSatDown { player, scene_id, pos }` after seating the avatar. Player-watcher cannot read
    the scene's dummy points, so the kind is a `Leaf` the seam reports with `report_with_cx`; a
    missing dummy point never counts.
  - `CAPTURE_ENV_ANIMAL_REACH_NUM` (1 activity watcher, 12011305 under activity 2011: p0
    `28050105`): official `GadgetEnvAnimalComp::interact` and `MonsterEnvAnimalComp::interact`
    raise `EnvAnimalEvent` with the gadget or monster id to the catching player once the items
    are granted; the watcher adds 1 when p0's id set holds it. World-gadget's `interact::apply`
    emits the new `EnvAnimalCaught { uid, animal_id }` for a finished catch of either kind; the
    seam feeds it as `WatcherEvent::EnvAnimalCaught { animal_id }` to a `Server` entry.
  - Tests first, each against a `todo!()`: world-combat's sit-down event, world-gadget's catch
    event for both kinds, the capture step against the harness, the seam's sit-down step over a
    dummy point. In-game: achievement 81005; the 12011305 check waits on activity 2011.
- [11-26-2026] (06:30:00) Built the 05:40 design on `feat/world-scene-open-leftovers`. Every new
  step and event test was seen failing on its `todo!()` stub first; the `SIT_DOWN_IN_POINT`
  table entry is its own implementation, so its leaf check passed once added. In-game checks
  under QST-235 in `docs/CATALOGUE.md`, not run; the 12011305 one waits on activity 2011.
- [11-26-2026] (05:37:43) Design, the gadget and domain kinds still waiting (QST-236, QST-237,
  `feat/player-quest-gadget-and-domain-watchers`), each official 3.4 (`watcher.cpp`, the fire
  sites named).
  - `GADGET_INTERACTABLE` (achievement 80001, p0 the gadget): official `Gadget::setEnableInteract`
    raises `GadgetInteractableEvent` to the scene's own player when the flag turns on; only
    ScriptLib `SetGadgetEnableInteract` and the tower defense foundation (none on main) call it
    with `true`, and `initEnableInteract`, `fromBin` and `revertInitState` write the flag without
    it. World-gadget's `set_interactable` (the ScriptLib path) emits the new
    `InteractEnabled { gadget, gadget_id }` on a change to `Enabled`; the seam feeds the world
    owner `WatcherEvent::GadgetInteractable { gadget_id }`, as `PLATFORM_START_MOVE`. Adds 1 when
    the gadget is p0.
  - `KILL_GADGETS_BY_SPECIFIC_SKILL` (activity watcher 1200524, p0 the ability names, p1 the
    gadgets, p2 the groups, each empty for any; the slots are read off that row): official
    `Gadget::onDie` raises `KillGadgetsBySpecificSkillEvent` to every player in the scene when
    the killing change carries an ability (`ChangeHpContext::ability_wtr`).
    World-combat's `CreatureDied` gains `ability` (the killing change's, as `AvatarDied`'s);
    world-gadget's `GadgetDied` carries its name; the seam feeds `players_in_scene` each
    `WatcherEvent::GadgetKilledByAbility { ability, gadget_id, group_id }`.
  - `DUNGEON_ENTRY_TO_BE_EXPLORED` (global watcher 3009, p0 the entrance's scene point): official
    `Scene::onTriggerDungeonEntryEvent`, run on the main world scene on the owner's
    `PlayerLevelupEvent` and `FinishQuestEvent`, moves each entrance of its login-time
    `not_explored_set` (the explore types 1 to 6, `isExploreDungeonEntry`, not explorable at
    login) that `checkDungeonEntryCanBeExplore` now passes to `to_be_explored_set`, then sends
    `DungeonEntryToBeExploreNotify` and raises `DungeonEntryChangeToBeExploredEvent` with the
    point. Level and finished quests only grow, so that set is the entrances not explorable just
    before the change: world-dungeon's `entry::newly_explorable` lists the explore-type entrances
    of a scene that `is_explorable` refuses before and passes after, and the seam's dungeon entry
    crossing feeds each as `WatcherEvent::DungeonEntryToBeExplored { point_id }` on player-core's
    `LevelUp` and player-quest's finished `QuestStateChanged`, for the main world scene. Adds 1
    when the point is p0. The notify, the relock of an entrance unlocked while not explorable and
    the refused unlock stay out (the explore state, not a watcher).
  - Stays out: `FINISH_ALL_ARENA_CHALLENGE_WATCHER_IN_SCHEDULE` (official reads the open
    `ArenaChallengeActivity`, `ActivityArenaChallengeExcelConfig`'s level by challenge index and
    the activity's finished watchers; feature-activity has no arena challenge activity and the
    resources load no arena table, and the three 7.2 rows belong to battle pass schedules 1400,
    2000 and 2800, which never run) and `LEVEL_AVATAR_FINISH_DUNGEON_COUNT` (no 7.2 row, and
    which slot holds the level, the avatars and the dungeons is unknown: the parser has no body).
  - Tests first, each against a `todo!()`: every step against the harness, world-gadget's
    interact event, world-combat's killing ability, world-gadget's death name, world-dungeon's
    `newly_explorable`. In-game: 80001, 1200524 and 3009 (the seam routes).
- [11-26-2026] (06:21:31) Built the 05:37 design on
  `feat/player-quest-gadget-and-domain-watchers`; every test was seen failing first, on its
  `todo!()` stub or, for the new event fields, an emit of none. World-gadget's `set_interactable`
  now returns early on an unchanged flag. The tests that used `GADGET_INTERACTABLE` as the kind
  no handler drives use `LEVEL_AVATAR_FINISH_DUNGEON_COUNT` now. In-game checks under QST-236 and
  QST-262 in `docs/CATALOGUE.md`, not run; QST-236's two wait on content 7.2 lacks.
  `FINISH_ALL_ARENA_CHALLENGE_WATCHER_IN_SCHEDULE` and `LEVEL_AVATAR_FINISH_DUNGEON_COUNT` stay
  out (QST-237; open question 2).
- [11-26-2026] (06:26:42] on `fix/world-scene-m6-leftovers` (QST-238): the `CURRENT_AVATAR` and `GCG_LEVEL`
  global predicates are evaluated as official `checkGlobalWatcherPredicateConfig` (param counts
  included), and the rows keyed on them follow official `onChangeAvatar` and `onGCGLevelUp`
  through two new pub functions, `on_current_avatar_changed` and `on_gcg_level_up`, which the game
  seam calls on world-scene's `AvatarSwitched` and feature-gcg's new `GcgLeveledUp` (official
  `GCGLevelUpEvent`, raised from `onLevelUp` with the levels before and after).
  `an_unknown_predicate_keeps_the_row_off` is now
  `a_current_avatar_row_is_off_without_a_matching_current_avatar`; the five new tests were seen
  failing first.
  Three in-game checks on QST-238, unticked, not run.
- [11-26-2026] (06:20:55) On `feat/feature-craft-unlocks-and-env-animal-codex`:
  `TRIGGER_UNLOCK_SPECIFIC_FORGE_OR` is a refreshable `Leaf` entry, reported by 068's
  `watchers::forge_unlocked` (official `triggerUnlockForge`). No 7.2 row has the kind; its slot is
  param 0, the only field of official `UnlockSpecificForgeOrWatcherParam`. Test is 068's.
- [11-26-2026] (08:50:00) `ELEMENT_REACTION` (QST-240), static recovery on
  `feat/player-quest-unused-objectives-and-element-reaction`, blocked. The 29 rows are
  `RoleCombatExtraLevelTargetExcelConfigData` targets whose `type` is `TRIGGER_ELEMENT_REACTION`
  (a watcher-style name with no 3.4 or 7.2 `WatcherTriggerType` value). Each carries only the
  scrambled `IIMMOBMABBK` (20 on all 86 non-time targets, whatever their type) and its text
  params, `descParamList` `["{1}", "20"]`: a braced set of 1 to 3 codes from 1 to 11 (`{1,3,10}`
  the widest) and a count from 5 to 30. The table's other types (`KILL_MONSTER`, `TIME`,
  `ANNIHILATE`, `FROZEN_TIMES`, `KEEP_TEAM_HP` and the rest) read as challenge conditions of a
  Theater act, and `RoleCombatLevelExcelConfigData` lists target ids per act. Not settled: whether
  the client reports the reactions (no 7.2 message for a Theater level, target or reaction exists
  in the maintainer-supplied 7.2 version dump, which names only `RoleCombatSettleInfo` and three
  `role_combat_*` fields of the online player info) or the server counts them as a challenge,
  and whether the braced codes are 3.4 `ElementReactionType` values (their text needs the 7.2
  text map, absent from the pack). No 7.2 database was open in another session, so the client's
  target code was not read. Nothing is built: the Theater itself is FUT-11 (client recovery of its
  rules and messages), so even a recovered count would have nothing to report to. Recovery
  needs: the client class that evaluates an extra level target of this type (its event source
  and the field it compares with the count), and the request or notify, if any, that carries it.
- [11-26-2026] (09:15:39) QST-181 sweep against main (`feat/watcher-owner-leaf-kinds`), each
  official 3.4, tests seen failing first:
  - `KILL_MONSTERS_WITHOUT_VEHICLE` (official `KillMonstersWithoutVehicleWatcher`; the param
    struct's constructor order puts the monster set first, matching the two 7.2 rows' group ids
    in p1): a `Server` entry on the new `WatcherEvent::KilledWithoutVehicle`, adding 1 when p0's
    monsters and p1's groups each list the kill or are empty. Official `Monster::onDie` raises it
    to each engaged player riding no vehicle (`getCurVehicle`), after `WeeklyBossKillEvent`, so
    the seam feeds it per hater of `BossKilledByHate` when world-gadget's `riding` finds none.
    Taken as the "client-side vehicle kinds" of the task; no other 3.4 vehicle kind lacks an
    entry. In-game check QST-263.
  - `HOME_DO_PLANT` (official `HomeDoPlantWatcher`, adds 1): a `Leaf` entry 075 reports through
    `watchers::plant_sown`, which the seam's `HomePlantSeedReq` calls once after a paid sowing,
    as official `onHomePlantSeedReq` raises it once per request. No 7.2 row uses it. HOM-108.
  - Still waiting, listed in the task above and QST-181: `MP_PLAY_*` and `REACH_MP_PLAY_*`, the
    custom dungeon and music game kinds, `CAPTURE_ANIMAL`, the miracle ring kinds, `RAND_TASK`,
    `UNLOCK_SPECIFIC_FORGE_OR` (the formula unlock is on main, but the forge unlock work owns the
    kind) and `GCG_OBTAIN_COIN`.
  - `OPEN_CHEST_WITH_GADGET_ID` fix: official compares p1 with `ChestOpenEvent`'s
    `deprecated_group_city_id` and p2 with `deprecated_group_area_id`, both off the chest group's
    block entry area (`Group::getCityId`, `Group::getAreaId`), while `OPEN_WORLD_CHEST` reads the
    gadget's own. `ChestOpened` now carries `group_area_id` from the seam, and the handler reads
    it. QST-170's 80037 check is unticked until rerun. Official's refresh (the chest open counts,
    without a city or areas) is still not built.
- [11-26-2026] (09:17:46) Correction to the 11-23 (03:58:08) entry: vehicle type 3 no longer
  waits on the client's codes. Resources read the 7.2 codes since 11-23 (06:38), `Sorush` 3,
  `Natsaurus` 4 and `ParamMove` 5, and 032 feeds `VehicleEntered` and `VehicleExited` for any type
  with a code, so the type 3 rows (achievements 81335 and 81336) count a Sorush ride. Only an
  `Unrecovered` vehicle type stays unfed.
- [11-26-2026] (15:36:43) `RAND_TASK` (official `RandTaskWatcher`, a `ServerWatcher` adding 1 on
  `RandTaskFinishEvent`, params unread): a `Server` entry on the new
  `WatcherEvent::RandTaskFinished`. Official `SceneEncounterRandTask::finishRandTask` raises the
  event only for a successful task, to each paid player, after the drop and `updateRewardNum`; a
  player at the daily cap gets neither. The seam's `rand_task.rs` feeds it where
  `rand_task::reward` reports a payment. No 7.2 row uses the kind. Test seen failing first.
  QST-269; its in-game check waits on the pattern scripts (079 "Random tasks and encounter
  quests").
- [11-26-2026] (16:09:41) `IRODORI_FINISH_FLOWER_THEME` is a `Leaf` entry in enum order, on
  `feat/player-watcher-irodori-flower-theme`; 062's `finish_flower_theme_by_gm` reports it
  through `report_with` beside `IrodoriFlowerThemeFinished`, one step when `param[0]` is the
  theme (official `IrodoriFinishFlowerThemeWatcher`). The 7.2 rows 12012301 to 12012304 name
  themes 1 to 4. Test seen failing first; in-game check under FEA-357, not run.
- [11-26-2026] `FINISH_DAILY_DELIVERY_NUM` is a `Leaf` entry in enum order, on
  `feat/feature-activity-delivery`; 062's delivery kind reports it through `report_with`, one step
  per finished delivery parent quest whatever the params (official `DeliveryFinishWatcher`). 7.2's
  battle pass mission 75105 uses it. Test seen failing first; in-game check under FEA-359, not run.
- [11-26-2026] (16:25:00) Design, QST-146 sweep 2 (`feat/game-watcher-seam-routes`). Every
  trigger type on a 7.2 achievement, battle pass, investigation, global or world watcher row
  against `HANDLERS`: each `Server` entry's `WatcherEvent` has a producer, and each `Leaf` entry a
  reporter outside tests. Of the 3.4 types with no entry, five have their producer on main, each
  official 3.4 (`watcher.cpp`, `watcher_for_activity.cpp`, the fire sites named):
  - `COLLECT_SET_OF_READINGS` (30 achievements, p0 a material `setID`): official
    `PlayerItemComp::addItem` records the item in the history, then
    `triggerCollectSetOfReadings` raises `CollectSetOfReadingsEvent` with the material's set id;
    the watcher, when the set is p0 and `isOnceGotAllItemsInSet` holds (every material of the set
    in the history; a set with no material never holds), corrects its progress to 1, and its
    refresh does the same. 017's `MaterialRow` gains `set_id` (`setID`, 0 for none). A
    refreshable `Server` entry on `ItemsObtained`, which player-core raises after `mark_new`.
  - `GROUP_VARIABLE_SET_VALUE_TO` (achievement 81198: p0 the groups, p1 the variable, p2 the
    value): official `Group::setVariableValue`, on every successful set, changed or not, raises
    `GroupVariableSetValueToEvent` to the group's owner player; `changeVariableValue` raises
    none. World-group's `set_variable` (ScriptLib `SetGroupVariableValue`, its by-group form and
    the logic state setters) emits the new `GroupVariableSet { group_id, name, value }`; the seam
    feeds the world owner `WatcherEvent::GroupVariableSet`. Adds 1 when p0 lists the group, the
    name is p1 and the value p2.
  - `TAKE_GENERAL_REWARD` (battle pass 75108 and 75109, activity watchers 1200110 to 1200132, of which activity 2001 lists 1200131 and 1200132; p0
    the gadgets): official `GeneralRewardComp::interact` raises `TakeGeneralRewardEvent` (gadget,
    group) to the taker after the payment. The seam feeds world-gadget's `GeneralRewardTaken` to
    its uid as `WatcherEvent::GeneralRewardTaken { gadget_id }`; adds 1 when p0 lists the gadget.
  - `TREASURE_MAP_DONE_REGION` (battle pass 75205 and 75709): 062's `treasure_map.rs` already
    reports it (`done_region_step`), but with no entry the report was dropped. A `Leaf` entry.
  - `IRODORI_FINISH_FLOWER_THEME` (battle pass 76305, activity watchers 12012301 to 12012304, p0
    the theme): official `IrodoriActivity` raises `IrodoriFinishFlowerThemeEvent` where 062's
    `finish_flower_theme_by_gm` emits `IrodoriFlowerThemeFinished`. A `Leaf` entry that
    `irodori.rs` reports there, adding 1 when p0 is the theme (official compares the theme, so an
    empty p0 never matches).
  - Waiting on their owners: `FINISH_ALL_ARENA_CHALLENGE_WATCHER_IN_SCHEDULE` (no arena challenge
    activity), `MP_PLAY_BATTLE_WIN` and `REACH_MP_PLAY_SCORE` (no scene play battle settle),
    `FINISH_CUSTOM_DUNGEON_OFFICIAL` (073 stubs), the miracle ring kinds (072 stub widget),
    `GCG_OBTAIN_COIN` (3.4 never raises it), and 58 3.4 activity kinds only battle pass rows use
    (062's plays: `ACTIVITY_CHANNELLER_SLAB_*`, `ACTIVITY_EXPEDITION_FINISH`,
    `ACTIVITY_SCORE_EXCEED_VALUE`, `BARTENDER_CHALLENGE_MODULE_LEVEL_SCORE`, `BLESSING_*`,
    `BOUNCE_CONJURING_SCORE`, `BRICK_BREAKER_*`, `BUOYANT_COMBAT_REACH_NEW_SCORE_LEVEL`,
    `CHESS_*`, `CRUCIBLE_*`, `CRYSTAL_LINK_*`, `DELIVER_ITEM_TO_SALESMAN`,
    `DUEL_HEART_FINISH_LEVEL`, `EFFIGY_CHALLENGE_SCORE`, `ELECTROHERCULES_BATTLE_FINISH_LEVEL`,
    `FINISH_DAILY_DELIVERY_NUM`, `FINISH_ROGUE_DIARY_STAGE`, `FLEUR_FAIR_*`,
    `FUNGUS_FIGHTER_CULTIVATE_FUNGUS`, `FUNGUS_FIGHTER_TRAINING_REACH_SCORE`,
    `GACHA_MAKE_ROBOT_NUM`, `GEAR_FINISH_JIGSAW_PICTURE`, `GRAVEN_INNOCENCE_CARVE_COMPLETE_NUM`,
    `GROUP_FLIGHT_CHALLENGE_REACH_POINTS`, `GROUP_SUMMER_TIME_SPRINT_BOAT_REACH_POINTS`,
    `INSTABLE_SPRAY_REACH_SCORE`, the other three `IRODORI_*`, `ISLAND_PARTY_REACH_SCORE`,
    `LAN_V3_*`, `LUNA_RITE_SEARCH`, `MECHANICUS_*`, `MUQADAS_POTION_LEVEL_WEAKNESS_NUM`,
    `PHOTO_FINISH_POS_ID`, `POTION_STAGE_LEVEL_PASS_NUM`, `ROCK_BOARD_EXPLORE_FINISH_STAGE_ID`,
    `ROGUE_*`, `SEA_LAMP_MINI_QUEST`, `SPICE_MAKE_FORMULA_TIMES`, `SUMO_TOTAL_MAX_SCORE_REACH`,
    `TEAM_CHAIN_SCORE_REACH`, `TREASURE_SEELIE_DONE_REGION`, `VINTAGE_HUNTING_FINISH_BOSS`,
    `WINTER_CAMP_SNOWMAN_COMPLEIET`); none of these was checked here against its play on main.
    `CAPTURE_ANIMAL` awaits 072's ruling; the 132 post-3.4 types with no entry are QST-145.
  - Tests first, each against a `todo!()`: 017's `setID` read, the set check and its refresh,
    world-group's set event (also on an unchanged value, none from a change), the group variable
    and general reward steps against the harness, the two leaf entries, Irodori's report.
    In-game: achievements 80176 and 81198, activity watchers 12012301 and 1200131, battle pass
    75205.
- [11-26-2026] (17:05:00) Built the 16:25 design on `feat/game-watcher-seam-routes`. Every new
  test was seen failing first: 017's `setID` read on the serde default spelling, the step tests
  on their `todo!()` stubs, the two leaves on a missing entry, world-group's set event and
  Irodori's report on stubs. `setting_an_equal_value_raises_nothing` is now
  `setting_an_equal_value_raises_only_the_set`, as every set now raises `GroupVariableSet`. The
  seam's two routes are wiring, checked in-game. In-game checks under QST-270 and QST-271 in
  `docs/CATALOGUE.md`, not run; the activity 2001 and treasure map ones wait on content.
- [11-26-2026] (17:00:20) Design, the 3.4 activity kinds only 7.2 battle pass missions use
  (QST-181, `feat/feature-activity-battle-pass-watcher-kinds`). Of the 64 3.4 kinds on a 7.2
  `BattlePassMissionExcelConfigData` row with no entry on main, six are routed or listed
  elsewhere (`TAKE_GENERAL_REWARD`, `TREASURE_MAP_DONE_REGION`, `MP_PLAY_BATTLE_WIN`,
  `REACH_MP_PLAY_SCORE`, `FINISH_ALL_ARENA_CHALLENGE_WATCHER_IN_SCHEDULE`,
  `FINISH_CUSTOM_DUNGEON_OFFICIAL`). Each of the other 58 was read against its official class in
  `watcher.cpp` or `watcher_for_activity.cpp` and the code raising its event, then against 062's
  plays on main:
  - Built: `ACTIVITY_CHANNELLER_SLAB_FINISH_ALL_CAMP` (battle pass 75503: p0 the activity, p1
    the schedule). Official `ChannellerSlabActivity::onTakeGeneralRewardEvent`, after a camp take
    moves its round's index and before the next camp registers, calls
    `triggerChannellerSlabFinishAllCamp(activity, schedule)`; the `ServerWatcher` (no refresh on
    add), when both params match, corrects its progress to `isFinishAllCamp` of the opening
    `ChannellerSlabActivity`: 1 once every round but round 0 of every stage but stage 0 has its
    active index at or past its camp count, else 0. A `Leaf` entry in enum order that 062's
    `take_camp_reward` reports through `report_with` (`Step::Set`).
  - 3.4 never raises it: `ACTIVITY_CHANNELLER_SLAB_FINISH_ALL_ONEOFF_DUNGEON` (official
    `triggerChannellerSlabFinishAllOneoffDungeon` has no caller), so it gets no entry, as
    `GCG_OBTAIN_COIN`.
  - Open question, not built: `FUNGUS_FIGHTER_CULTIVATE_FUNGUS` (battle pass 76805, activity
    watchers 1201711 to 1201730). Official raises `FungusFighterCultivateFungusEvent` (cultivate
    row, step) from the cultivate request, which is not built, and from GM `cultivateByGm`,
    which takes a cultivate row and a step and raises it on every call, cultivated before or not;
    the watcher adds 1 when p0 is the row and p1 is 0 or at least the step. 062's
    `cultivate_by_gm` takes a fungus id and no step and does nothing for a fungus already
    cultivated, so the event's step is not there to report.
  - Waiting on a part of their play that main lacks: `ACTIVITY_EXPEDITION_FINISH` (expedition
    paths, `checkAndDealWithFinishedPath`), `ACTIVITY_CHANNELLER_SLAB_LOOP_DUNGEON_TOTAL_SCORE`
    (the loop dungeon settle score), `EFFIGY_CHALLENGE_SCORE` (the effigy loop challenge
    settle), `FINISH_DAILY_DELIVERY_NUM` (delivery's finished daily quests,
    `onFinishParentQuestEvent`), `GROUP_SUMMER_TIME_SPRINT_BOAT_REACH_POINTS` (summer time races),
    `TREASURE_SEELIE_DONE_REGION` (the region chests), `WINTER_CAMP_SNOWMAN_COMPLEIET` (snowmen),
    `VINTAGE_HUNTING_FINISH_BOSS` (vintage hunting), `FUNGUS_FIGHTER_TRAINING_REACH_SCORE` (the
    training runtime), the other three `IRODORI_*` (master stages, chess, poetry) and
    `ACTIVITY_SCORE_EXCEED_VALUE` (3.4 adds activity score only in the lan V3 boat play; the hide
    and seek play never records score).
  - Waiting on a 062 kind main does not have: `GROUP_FLIGHT_CHALLENGE_REACH_POINTS`,
    `BOUNCE_CONJURING_SCORE`, the two `CRUCIBLE_*`, `SEA_LAMP_MINI_QUEST`,
    `DELIVER_ITEM_TO_SALESMAN`, the two `MECHANICUS_*`, the two `FLEUR_FAIR_*`, the two `CHESS_*`,
    `SUMO_TOTAL_MAX_SCORE_REACH`, the three `ROGUE_*`, the two `BLESSING_*`,
    `BUOYANT_COMBAT_REACH_NEW_SCORE_LEVEL`, `LUNA_RITE_SEARCH`, `POTION_STAGE_LEVEL_PASS_NUM`,
    `BARTENDER_CHALLENGE_MODULE_LEVEL_SCORE`, `SPICE_MAKE_FORMULA_TIMES`, `PHOTO_FINISH_POS_ID`,
    the two `CRYSTAL_LINK_*`, `GACHA_MAKE_ROBOT_NUM`, `FINISH_ROGUE_DIARY_STAGE`,
    `GEAR_FINISH_JIGSAW_PICTURE`, `ISLAND_PARTY_REACH_SCORE`,
    `GRAVEN_INNOCENCE_CARVE_COMPLETE_NUM`, `INSTABLE_SPRAY_REACH_SCORE`,
    `MUQADAS_POTION_LEVEL_WEAKNESS_NUM`, `ROCK_BOARD_EXPLORE_FINISH_STAGE_ID`, the three
    `BRICK_BREAKER_*`, `DUEL_HEART_FINISH_LEVEL`, `TEAM_CHAIN_SCORE_REACH`,
    `ELECTROHERCULES_BATTLE_FINISH_LEVEL` and the two `LAN_V3_*`.
  - Tests first, each against a `todo!()` or a missing entry: the leaf entry (with the one-off
    kind's absence) in `table.rs`; in `channeller_slab.rs`, the watcher completing only on the
    last camp of the last stage, and one of another schedule staying. In-game: battle pass 75503,
    which needs a pack edit, as 2004's `levelRewardGadgetID` is not the 7.2 camps' reward gadget.
- [11-26-2026] (17:29:46) `FUNGUS_FIGHTER_CULTIVATE_FUNGUS` (QST-273,
  `feat/feature-activity-fungus-gm-and-slab-conds`), on the coordinator's official reading of
  062's open question while it awaits human confirmation: a `Leaf` entry in enum order after
  `FUNGUS_FIGHTER_CAPTURE_FUNGUS`, reported by 062's `cultivate_by_gm` (now official
  `cultivateByGm`'s cultivate row and step) on every call through `report_with`: one step when
  `param[0]` is the row and `param[1]` is 0 or at least the step (official
  `FungusFighterCultivateFungusWatcher`, a `ServerWatcher`, nothing on add). 7.2 rows: activity
  watchers 1201711 to 1201730 (rows 1 to 10, any step, then a limit of 7) and battle pass 76805
  (row 10, any step). Tests seen failing first: `fungus_cultivate_is_a_leaf_the_gm_cultivation_reports`
  here, `every_gm_cultivation_moves_the_watchers_its_row_and_step_match` in 062. In-game checks
  under QST-273, not run.
- [11-26-2026] (18:13:33) on `fix/game-coop-join-kick-world-hold` (ACC-42, 030's progress): the
  global login pass holds the `COMBAT_CONFIG_COMMON` grant refresh (`client::holding_grants`)
  and refreshes once at its end, instead of once per combat row it enables or disables. Tests
  `a_held_refresh_grants_the_group_once_the_hold_ends`,
  `a_hold_without_a_combat_change_leaves_the_avatars_untouched`, seen failing first.
- [11-26-2026] (19:27:51) QST-234 and QST-237 checked against main on
  `feat/player-watcher-avatar-and-dungeon-kinds`: every kind they name whose owner exists is built
  with its producer and tests (QST-250 to QST-254, QST-262). Nothing new is built here:
  - `FINISH_ALL_ARENA_CHALLENGE_WATCHER_IN_SCHEDULE` waits on its owner, as QST-181's kinds do:
    feature-activity's arena challenge requests are stubs (FEA-285) and no arena table is loaded.
  - `LEVEL_AVATAR_FINISH_DUNGEON_COUNT` waits on open question 2; `OBTAIN_AVATAR` stays on open
    question 1's recommended slots until the human confirms them.
  - The tasks entry for these kinds is reworded to one list, and `START_AVATAR_EXPEDITION` gets
    the in-game check QST-253 lacked, blocked like `OBTAIN_AVATAR`'s as no 7.2 row uses it.
- [11-26-2026] (19:24:51) on `fix/player-watcher-skiff-dash-from-vehicle-move` (QST-171, L18-6):
  the 7.2 client sends `SKIFF_DASH` only on the skiff's own `ENTITY_MOVE`, never on the rider's
  avatar, so official 3.4's `Avatar::setMotionState` route never fed `VEHICLE_DASH`. Design: 048's
  `Vehicle` keeps official `Entity::last_motion_state_change_time_ms_` beside its kept motion;
  `Vehicle::dash_ended(state, scene_time_ms)` (plain, unit-tested) names the driver seat's rider
  and the whole seconds when a kept change leaves `SKIFF_DASH` with the clock not run back, as
  official credits the dash to its rider and reads the type from the rider's vehicle;
  `on_vehicle_move` raises `VehicleDashEnded { uid, vehicle_type, dash_s }` from it, and the seam
  feeds it to the rider as `WatcherEvent::VehicleDashed`. The avatar route stays, so a client
  sending both counts a dash twice (only 81078, progress 1, reads the kind). Official
  `AccelerateEvent` (also on entering `SKIFF_DASH`) has no consumer on main. Tests
  `a_kept_move_off_a_skiff_dash_credits_its_driver_with_its_whole_seconds` and
  `a_driver_s_move_off_a_dash_raises_the_dash_for_the_driver` in world-gadget, seen failing first;
  in-game check under QST-171, not run.
- [11-26-2026] (19:33:49) Design, `feat/world-group-challenge-down-beaten-flight-conds` (QST-237),
  on open question 2's assumed order (p0 the least level, p1 the avatar ids, p2 the dungeon ids):
  `LEVEL_AVATAR_FINISH_DUNGEON_COUNT` is a `server` entry on `DungeonFinished`, in code order
  after `DUNGEON_MIST_TRIAL_STAT`. `dungeon::level_avatar_finish_dungeon_count`, as official
  `LevelAvatarFinishDungeonCountWatcher::tryUpdateProgressImpl`: nothing unless p2 lists the run's
  dungeon (an empty list matches none), then one step when any of the player's own field avatars
  (official `foreachMyAvatarInSceneTeam`, the `FieldAvatars` the player owns) is at level p0 or
  above and listed in p1. No refresh: official is a plain `ServerWatcher`. The tests that used it
  as the kind no handler drives use `FINISH_ALL_ARENA_CHALLENGE_WATCHER_IN_SCHEDULE` now. Unit
  test in `table/dungeon.rs`: a listed domain won with a listed avatar at the level counts; one
  below it, an unlisted avatar or an unlisted domain does not. In-game check under QST-237 on a
  pack edit, since no 7.2 row has the kind.
- [11-26-2026] (19:41:08) Built the 19:33:49 design: `LEVEL_AVATAR_FINISH_DUNGEON_COUNT` in
  `table/dungeon.rs` and its `HANDLERS` entry; the unsupported-kind tests (`api.rs`, `report.rs`,
  `testing.rs`, feature-exploration's `testing.rs`) use
  `FINISH_ALL_ARENA_CHALLENGE_WATCHER_IN_SCHEDULE`. Tests
  `a_listed_domain_won_with_a_listed_avatar_at_the_level_counts` and
  `a_listed_avatar_off_the_field_does_not_count`, seen failing first on the `todo!()` stub.
  In-game check under QST-237 in `docs/CATALOGUE.md`, on a pack edit, not run.
- [11-27-2026] (19:33:09) on `fix/world-gadget-mined-ore-watcher` (QST-168, L23-1): a co-op
  guest mined ore 70520018 (point type 1004, row area 2) and picked its drop; nothing stepped
  `STEAL_FOOD_TIMES`. Official 3.4 calls `triggerMpAreaGatherTimes` only from
  `GatherComp::interact`, the F interact on a gather point; `Gadget::onDie` of a gather gadget
  only runs `GatherComp::setGatherTime`, and its drop is a trifle without a `GatherComp`. Ours
  matches: only world-gadget's `gather::gather` emits `Gathered`, once per pick, and a broken
  point records its refresh in `death.rs`. No server change; test
  `a_gather_gadget_mined_by_an_avatar_is_no_gather` pins it (seen failing with the death routed
  through `gather`). The in-game check now presses F on point 804002 of group 133104804 (point
  type 2025, area 2).
- [11-27-2026] (21:10:00) Design, QST-146 sweep 3 (`feat/player-quest-watcher-routes-2`). Every
  trigger type on a 7.2 achievement, battle pass, investigation, global or world watcher row
  (388 types) against `HANDLERS` and main: each `Server` entry's `WatcherEvent` has a producer,
  each `Leaf` entry a reporter outside tests. 194 types have no entry: 132 post-3.4 types (237
  rows, recovery under QST-145, not routes) and 62 3.4 types (126 rows). Of those 62, one has
  its producer on main since the arena level start (DUN-113):
  - `FINISH_ALL_ARENA_CHALLENGE_WATCHER_IN_SCHEDULE` (battle pass 75708, 76509 and 75404: p0
    the arena schedule, p1 the level watchers, empty for every level of the schedule). Official
    `FinishAllArenaChallengeWatcherInScheduleWatcher` listens to `ChallengeFinishEvent`: on a
    success, with an `ArenaChallengeActivity` opening and `findLevelByChallengeIndex` naming a
    level of that activity's schedule (another schedule logs and stops), when p0 is that
    schedule and every listed watcher (or every level row of the schedule; none found logs and
    stops) is finished, it adds 1. Official walks trigger types in code order, so the level's
    own `FINISH_CHALLENGE` (601) has moved first. A `Leaf` entry; feature-activity's
    `arena_challenge::report_level_won` checks the opening arena and the level
    (`level_of_challenge`) and reports through `report_with_cx`, reading each watcher's status;
    the seam's `challenge_finished` calls it for the world owner right after its feed. The
    unsupported-kind tests use `ACTIVITY_CHANNELLER_SLAB_FINISH_ALL_ONEOFF_DUNGEON` now, which
    3.4 never raises.
  - Correction to 11-26 17:00: 3.4's hide and seek settle does add activity score
    (`settleHideAndSeek`, `addScoreWithLimit` when the play records score), and so does the lan
    V3 boat play. `ACTIVITY_SCORE_EXCEED_VALUE` (23 rows) still waits: feature-activity's
    `score::add_score` has no caller on main, so the hide and seek settle (world-play, 062) is
    its owner.
  - Still waiting on their owners, unchanged since 11-26 16:25 and 17:00: `MP_PLAY_BATTLE_WIN`
    and `REACH_MP_PLAY_SCORE` (feature-match has no mp play battle settle),
    `FINISH_CUSTOM_DUNGEON_OFFICIAL` (073), the miracle ring kinds (072), `CAPTURE_ANIMAL`
    (FEA-195), `DELIVER_ITEM_TO_SALESMAN` (official `triggerDeliverItemToSalesman`; the salesman
    is a FEA-285 stub), `ACTIVITY_EXPEDITION_FINISH` (expedition paths) and the rest of
    QST-181's battle pass activity kinds, each on its 062 play.
  - Tests first, each against a `todo!()` or a missing entry: the leaf entry in `table.rs`; in
    feature-activity's `arena_challenge.rs`, a won level completing the mission only once its
    listed watchers are finished (one of another schedule staying), an empty list waiting for
    every level row of the schedule, and a closed arena or a level of another schedule moving
    nothing. The seam call is wiring, checked in-game (QST-277).
- [11-27-2026] (20:41:11) QST-181 against main on `fix/player-quest-pattern-level-and-owner-kinds`,
  leaving `FINISH_ALL_ARENA_CHALLENGE_WATCHER_IN_SCHEDULE` and the hide and seek score to
  `feat/player-quest-watcher-routes-2`. No other kind it lists has its owner's event on main, so
  nothing new is routed:
  - `MP_PLAY_BATTLE_WIN` and `MP_PLAY_GROUP_STATISTIC` hear official
    `ScenePlayBattleSettleEvent`, `REACH_MP_PLAY_SCORE` and `REACH_MP_PLAY_RECORD`
    `ScenePlayBattleSettleResultEvent` (`BaseScenePlayBattle`). 051's mp play owner check, start
    and guest reply are on main, but world-play's scene play battle calls still answer for a
    battle no 7.2 player can start, so nothing settles.
  - The 3.4 custom dungeon kinds (create, publish, play another's, official coin and finish)
    have no custom dungeon play on main, only 073's starred and team requests; 3.4 has no music
    game kind. The miracle ring is a widget kind answered but never built, and `CAPTURE_ANIMAL`
    still awaits 072's ruling.
  - The battle pass activity kinds: no 062 play landed since 11-26 17:00 but the arena levels,
    the treasure map detail and the Irodori chess entry stub, none of which raises a listed
    kind. Spot checks: expedition paths (`checkAndDealWithFinishedPath`), snowman edits, the
    treasure seelie chests and the summer time races are still absent.
  - Stale lines fixed: `UNLOCK_SPECIFIC_FORGE_OR` is built (068, FEA-100) and
    `FINISH_DAILY_DELIVERY_NUM` too (FEA-359), so 54 battle pass kinds wait, not 55.
- [11-27-2026] (22:13:07) `ACTIVITY_SCORE_EXCEED_VALUE` on `feat/feature-activity-hide-and-seek-score`
  (QST-181, FEA-363), following sweep 3's correction (11-27 21:10). Official
  `BaseActivity::addScoreWithLimit` raises `ActivityScoreExceedValueEvent` (activity, the amount
  actually added) through `triggerActivityScoreChange`; `ActivityScoreExceedValueWatcher` adds
  that amount when p0 is the activity and the player's record of it is opening, and is
  refreshable: a watcher with no progress takes the opening activity's held score. A `Leaf`
  entry; feature-activity's `add_score` reports it with what it added, and its refresh is
  installed beside the exhibition one. 23 battle pass rows use it (p0 the activity); 53 battle
  pass kinds wait, not 54. Its producer still has no caller: 062 Progress 11-27 22:13 says why
  the hide and seek settle does not add score on main. Test (table) seen failing with no entry:
  `activity_score_exceed_value_is_a_leaf_the_score_add_reports`; the matcher's are in
  feature-activity's `watcher.rs`.
- [11-28-2026] (00:02:17) QST-181 on `feat/watcher-battle-pass-activity-kinds-2`: the 53 battle
  pass activity kinds left, each against its official class and the code raising its event, then
  against main. Two owners raise theirs cheaply, so two are built as `Leaf` entries in code order:
  - `CHESS_REACH_LEVEL` (battle pass 75703, p0 6). Official `ChessLevelWatcher`, a
    `ServerWatcher` on `ChessLevelUpEvent`, adds 1 when the new level is at least p0;
    `ChessActivity::addExp` raises it on a level change, and `addVirtualItem` hands item 129 to
    `addExp` capped by `getRemainExp`. GM `SET_LEVEL` raises nothing. 062's chess kind gains the
    exp (062 "Chess exp and level"); player-core's `AppliedVirtual` gains `ChessExp`.
  - `TREASURE_SEELIE_DONE_REGION` (battle pass 76608: p0 5091, p1 5091001, p2 6). Official
    `TreasureSeelieDoneRegionWatcher` sets progress 1 when all three match;
    `TreasureSeelieActivity::onChestOpenEvent` raises it once the active region's listed chests
    are all open. 062's treasure seelie kind gains the chests (062 "Treasure seelie region
    chests"), fed from world-gadget's `ChestOpened` by the game seam.
  - Still waiting on a part of their play main lacks: `ACTIVITY_EXPEDITION_FINISH` (expedition
    paths), `ACTIVITY_CHANNELLER_SLAB_LOOP_DUNGEON_TOTAL_SCORE` (the loop dungeon challenge
    settle), `EFFIGY_CHALLENGE_SCORE` (no `EFFIGY` kind or settle, only its start check),
    `GROUP_SUMMER_TIME_SPRINT_BOAT_REACH_POINTS` (world-group's `ChallengeMarked` raises the
    sprint boat marks, but official finds the race by group through its medal watchers' p0,
    1200501 to 1200518, which the 7.2 activity watcher table lacks: FEA-342),
    `WINTER_CAMP_SNOWMAN_COMPLEIET` (snowman edits), `VINTAGE_HUNTING_FINISH_BOSS` (hunting),
    `FUNGUS_FIGHTER_TRAINING_REACH_SCORE` (the training runtime),
    `IRODORI_CHESS_STAGE_REACH_SCORE` (the Irodori chess settle; GM `setChessScoreByGm` raises
    nothing) and
    `CHESS_DUNGEON_SUCC_WITH_TOWER_COUNT_LESS_OR_EQUAL` (the chess play's settle, WLD-388).
  - Still waiting on a 062 kind main does not have: `GROUP_FLIGHT_CHALLENGE_REACH_POINTS` (the
    `FLIGHT` kind's daily records; world-group raises the flight marks), `BOUNCE_CONJURING_SCORE`
    (the bounce conjuring gallery), the two `CRUCIBLE_*` (mp play battles),
    `SEA_LAMP_MINI_QUEST`, `DELIVER_ITEM_TO_SALESMAN` (the 7.2 dump has
    `SalesmanDeliverItemRsp` but no request), the two `MECHANICUS_*`, the two `FLEUR_FAIR_*`,
    `SUMO_TOTAL_MAX_SCORE_REACH`, the three `ROGUE_*`, the two `BLESSING_*`,
    `BUOYANT_COMBAT_REACH_NEW_SCORE_LEVEL`, `LUNA_RITE_SEARCH`, `POTION_STAGE_LEVEL_PASS_NUM`,
    `BARTENDER_CHALLENGE_MODULE_LEVEL_SCORE`, `SPICE_MAKE_FORMULA_TIMES`, `PHOTO_FINISH_POS_ID`,
    the two `CRYSTAL_LINK_*`, `GACHA_MAKE_ROBOT_NUM` (FEA-346), `FINISH_ROGUE_DIARY_STAGE`,
    `GEAR_FINISH_JIGSAW_PICTURE` (FEA-286), `ISLAND_PARTY_REACH_SCORE`,
    `GRAVEN_INNOCENCE_CARVE_COMPLETE_NUM`, `INSTABLE_SPRAY_REACH_SCORE`,
    `MUQADAS_POTION_LEVEL_WEAKNESS_NUM`, `ROCK_BOARD_EXPLORE_FINISH_STAGE_ID`, the three
    `BRICK_BREAKER_*`, `DUEL_HEART_FINISH_LEVEL`, `TEAM_CHAIN_SCORE_REACH`,
    `ELECTROHERCULES_BATTLE_FINISH_LEVEL` and the two `LAN_V3_*`.
  - Tests first, each against a `todo!()` or a missing entry: the leaf entries in `table.rs`;
    062's chess and treasure seelie tests. In-game checks under FEA-366 and FEA-365, not run.
- [11-28-2026] (01:58:16) on `fix/player-quest-runtime-side-findings`: `WatcherProgressed`
  carries `before`, official `fireWatcherProgressUpdateEvent`'s `old_progress` (equal to `cur`
  when a re-add of an already finished watcher fires it), so an owner that official deletes at
  the first finish (062's activity watchers) can ignore the steps after it. Progress still runs
  past the target in the engine, as official. Tests
  `progressed_carries_the_progress_before_its_step` and
  `re_adding_a_finished_watcher_reports_no_progress_made`, seen failing first.
- [11-28-2026] Review fix on `fix/player-quest-runtime-side-findings`: 062 now gates on its own
  finished set (official `finished_watcher_id_set_`), so `WatcherProgressed.before` had no reader
  and is gone again with its two tests. `saved_progress` reads a dormant watcher's saved progress
  before its owner re-adds it (062's restore of saves made before its finished set).
- [11-28-2026] On `fix/player-watcher-zero-total`: `WatcherConfig::new` no longer floors a total
  at 1. Official 3.4 has no floor (`getTotalProgress` returns the row's `progress`, `isFinished`
  compares `progress_ >= total`), and `addWatcher` fires `fireWatcherProgressUpdateEvent` for a
  watcher finished at add, so a total of 0 finishes there through each owner's usual finish:
  activity (`onWatcherProgressUpdate` on `is_finished`: the finished set, the auto claim, the
  notify; 1517701 of activity 5177), achievement (`progress <= cur_progress`), battle pass,
  investigation and global (`is_finished`, a global retiring with its push tips). Quests own no
  watcher, official or here. In the 7.2 pack only 1517701 (activity), 12049401 (activity,
  disused) and 20 disused globals have no `progress`. No reader divides by a total or reads 0 as
  unset. Tests `a_zero_target_stays_zero`,
  `a_watcher_added_with_a_zero_target_reports_it_finished_at_once` and
  `a_global_watcher_with_no_progress_retires_when_enabled` here, and per owner 062's two add
  tests (now on 1517701's shape), feature-achievement
  `an_achievement_with_no_progress_finishes_at_spawn`, feature-shop
  `a_mission_with_no_progress_starts_finished` and feature-exploration
  `an_investigation_target_with_no_progress_finishes_at_login`, each seen failing first.
- [11-28-2026] Review fix on `fix/player-watcher-zero-total`: enabling a global with no
  `progress` sent two `WatcherChangeNotify` removing it, `finish` inside the add and then the
  caller's announce of the enabled list. `enable` now reports only a row still live after its
  add. Official `internalEnableGlobalWatcher` reports success and `onFinishQuest` announces it
  new, then the queued `WatcherProgressUpdateEvent` retires it; ours finishes inside the add, so
  one removal is what is left. The catalog notify at login stays as is: official
  `PlayerAranaraCollectionComp::onWatcherProgressUpdate` sends
  `CataLogNewFinishedGlobalWatcherNotify` on every finish, at login too, and its `notifyAllData`
  lists it again. Test
  `a_global_watcher_with_no_progress_retires_when_enabled` now enables the row through a quest
  finish after the burst (pack row 7006 on quest 35102) and asserts the one notify, seen failing
  first.
- [11-28-2026] On `fix/feature-activity-watcher-finish-like-official`: `delete` is official
  `delWatcher`, for an owner that drops a watcher at its finish (062's activity watchers): the
  live watcher goes as with `remove`, combat grants redone, but no `WatcherChangeNotify` is sent,
  and a dormant save of the id goes too. Tests
  `delete_drops_a_live_watcher_and_a_dormant_save_with_no_change_notify` and
  `deleting_a_combat_watcher_takes_its_grant_back`, seen failing first.
- [11-28-2026] (08:20:31) Coverage sweep of the 23 open items against main
  (`docs/plan-sweep-062-068-075-061-043`). No small GAP, so no code changed.
  - DONE, the two 3.4 kinds items (now one): every kind they list has its entry. Tests in
    `table/world.rs` (`gadget_interactable_counts_its_gadget_turning_interactable`,
    `kill_gadgets_by_specific_skill_counts_a_kill_every_filled_param_lists`,
    `capture_env_animal_reach_num_counts_a_listed_animal`), `table/dungeon.rs`
    (`dungeon_entry_to_be_explored_counts_its_entrance`,
    `a_listed_domain_won_with_a_listed_avatar_at_the_level_counts`), `table/avatar.rs`
    (`obtain_avatar_counts_an_avatar_whose_filter_param_matches`) and `table.rs`
    (`sit_down_in_point_is_a_leaf_the_seam_reports`,
    `finish_all_arena_challenge_is_a_leaf_the_arena_reports`). Open questions 1 and 2 stay for
    the human.
  - STALE, the second "M8 leaf entries" item: a copy of the first with newer notes. The two are
    one item naming only what still waits; the card game, vehicle, `HOME_DO_PLANT`,
    `KILL_MONSTERS_WITHOUT_VEHICLE`, `RAND_TASK` and `UNLOCK_SPECIFIC_FORGE_OR` kinds are built.
  - STALE, the 14 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under QST-140 to QST-173, where their state lives (most are ticked there, none here, as
    none was run in this task). The list now names the catalogue features per file.
  - BLOCKED, kept open: `ELEMENT_REACTION` (QST-240, client recovery; 082's Theater acts give it
    a place to report, not a rule); the server-mode post-3.4 types (QST-145, 079 "Post-3.4
    quest, talk and watcher server types"); the routes and leaves waiting on their producers
    (QST-146: mp play settles, 073's custom dungeons, 072's `CAPTURE_ANIMAL` question and miracle
    ring) and the 51 battle pass activity kinds waiting on their 062 plays (QST-181). The commits
    since sweep 3 (11-27 21:10) add no producer for a 3.4 kind without an entry: the Stygian
    Onslaught and Theater work raise only post-3.4 kinds, if any.
- [11-28-2026] (09:32:35) Coverage sweep of the 6 open items against main
  (`docs/plan-sweep-022-018-065-013-061-030-014-008`). No GAP, so no code changed.
  - BLOCKED, kept open as the 08:20 sweep left them: `ELEMENT_REACTION` (QST-240), the
    server-mode post-3.4 types and their parent item (QST-145), the routes and leaves waiting on
    their producers (QST-146) and the 51 battle pass activity kinds (QST-181). The commits merged
    since 08:20 (the Theater, mist trial, tower and dungeon settle fixes, the home galleries) add
    no producer for a kind still without an entry or route.
- [11-28-2026] (15:14:00) QST-146 sweep 4 (`feat/game-watcher-remaining-routes`), with QST-181.
  Every trigger type on a 7.2 achievement, battle pass, investigation, global or world watcher
  row against `HANDLERS` and main, as sweep 3 (11-27 21:10). 191 types have no entry: the 132
  post-3.4 types (recovery, QST-145) and 59 3.4 types, sweep 3's 62 less the arena,
  `CHESS_REACH_LEVEL` and `TREASURE_SEELIE_DONE_REGION`. Every `Server` entry's `WatcherEvent`
  has a producer (the player event translation or a crate outside this one) and every `Leaf`
  entry a reporter outside tests. No route is built, as none of the 59 has its official event's
  source on main:
  - Not battle pass: `CAPTURE_ANIMAL` (FEA-195, 072 Q1), `GCG_OBTAIN_COIN` (3.4 never raises
    it) and the two miracle ring kinds (the widget is still stub-only).
  - Battle pass, outside QST-181: `MP_PLAY_BATTLE_WIN` and `REACH_MP_PLAY_SCORE` (feature-match
    still settles no scene play battle) and `FINISH_CUSTOM_DUNGEON_OFFICIAL` (073 answers the
    starred and team requests only).
  - QST-181: `ACTIVITY_CHANNELLER_SLAB_FINISH_ALL_ONEOFF_DUNGEON` needs no entry; the other 51
    wait as 11-28 00:02 lists them. Since then feature-activity gained only the Stygian
    Onslaught kind and the activity watcher finish fixes, world-play the gallery revive,
    world-home the home galleries and world-group `GroupEventHooks`; mechanicus still refuses
    its build and kill stages, so `MECHANICUS_KILL_MONSTER` and `MECHANICUS_DIFFICULT_EQ` stay.
  - `ACTIVITY_SCORE_EXCEED_VALUE`: `add_score` still has no caller (062 Progress 11-27 22:13).
- [11-28-2026] (20:17:08) QST-181 on `feat/player-watcher-owner-kinds`: each kind whose owner is
  built, read against its official watcher class and every official call raising its event, then
  against its reporter on main. All seven already report as official, so no code changed:
  - `ACTIVITY_SCORE_EXCEED_VALUE` (FEA-363): `addScoreWithLimit` raises the amount actually added
    below the limit, `addProgress` of 0 does nothing, and the refreshable watcher takes the held
    score only at 0 progress, as `add_score` and its refresh do. Its producers, the hide and seek
    and lan V3 boat settles (official's only two `addScoreWithLimit` callers), are still not on
    main (062 Progress 11-27 22:13), so it waits on them.
  - `CHESS_REACH_LEVEL` (FEA-366): `addExp`, from `addVirtualItem` alone, raises one
    `ChessLevelUpEvent` with the new level per add that changed it, as `add_exp` does.
  - `TREASURE_SEELIE_DONE_REGION` (FEA-365): `onChestOpenEvent` raises it once the active
    region's last listed chest opens, then rechecks the conds; its only other caller is GM
    `finishRegionByGm`, not built. `closeContent` at settle raises nothing.
  - `HOME_DO_PLANT` (HOM-108): once per paid `HomePlantSeedReq`; its only other caller is the
    test GM `TEST_TRIGGER_WATCHER`, not built.
  - `KILL_MONSTERS_WITHOUT_VEHICLE` (QST-263): `Monster::onDie` raises it to each hate list player
    with no current vehicle after its weekly boss event; p0 the monsters, p1 the groups (row
    1200522 fills only p1).
  - `RAND_TASK` (QST-269): `finishRandTask` raises `RandTaskFinishEvent` to each player paid under
    the cap, after the drop and the reward count.
  - `UNLOCK_SPECIFIC_FORGE_OR` (FEA-100): `unlockForgeByFormula` and `unlockForgeByQuest` raise it;
    the refreshable watcher recounts its listed forges. No 7.2 forge row unlocks by quest (43
    `FORGE_UNLOCK_FORMULA`, 18 `FORGE_UNLOCK_NONE`).
  - The 51 battle pass activity kinds: feature-activity's commits since 15:14 add only the score
    reward claims and the card game PvE type, neither of which raises one, so all 51 still wait as
    11-28 00:02 lists them. QST-181 now names only what waits and on what.
- [11-29-2026] (00:58:43) QST-146 sweep 5 (`chore/unbuilt-sweep-plt282-pro148-qst146`), with
  QST-181, as sweep 4 (11-28 15:14): every trigger type on a 7.2 achievement, battle pass,
  investigation, global or world watcher row of the live pack (392 types) against `HANDLERS`
  and main. No route is built, as none is missing:
  - Each of the 66 events a `Server` entry hears has a producer outside the watcher crate or in
    its player event translation, and each of the 112 `Leaf` entries a reporter outside tests.
  - 191 types have no entry, as at 15:14: the 132 post-3.4 types (recovery, QST-145) and 59 3.4
    types. None has its official event's source on main; the commits since 15:14 (item output
    caps, mail limit types, score reward claims, the card game PvE start, the mp play owner
    check and invite answers, the rename audit) add none.
  - The 59 and their owners: `CAPTURE_ANIMAL` (FEA-195, 072 question 1), `GCG_OBTAIN_COIN` (3.4
    never raises it), `MIRACLE_RING_DELIVER_ITEM` and `MIRACLE_RING_TAKE_REWARD` (the widget is
    stub-only), `MP_PLAY_BATTLE_WIN` and `REACH_MP_PLAY_SCORE` (no scene play battle settle),
    `FINISH_CUSTOM_DUNGEON_OFFICIAL` (073 has no custom dungeon play),
    `ACTIVITY_CHANNELLER_SLAB_FINISH_ALL_ONEOFF_DUNGEON` (3.4 never raises it, so it needs no
    entry) and QST-181's 51 battle pass activity kinds, each on its 062 play as 11-28 00:02
    lists them.
  - `ACTIVITY_SCORE_EXCEED_VALUE` is built, but `add_score` still has no caller outside tests.
- [11-29-2026] (01:07:20) QST-146 batch (`feat/player-watcher-3-4-kinds-batch`): the 59 3.4 kinds
  with no entry, ranked by their rows on the live pack's achievement, battle pass,
  investigation, global and world watcher tables, each against the official call raising its
  event and the owner on main. No owner of any of them is built, so no route is added:
  - `DELIVER_ITEM_TO_SALESMAN` (9 battle pass rows): `SalesmanActivity::deliverItemToSalesman`
    and `SalesmanMpActivity::deliverItemToSalesman` raise it with the deliver count; the 7.2
    dump names `SalesmanDeliverItemRsp` and no request.
  - `PHOTO_FINISH_POS_ID` (7): `PhotoActivity::finishPhotoByPosId` from
    `PhotoActivityFinishReq`, which the 7.2 dump does not name; no photo kind.
  - `GCG_OBTAIN_COIN` (3 achievement, 4 investigation): nothing in 3.4 raises `GCGCoinEvent`.
  - `CAPTURE_ANIMAL` (5 achievement): FEA-195, its param layout waits on 072 question 1.
  - `FLEUR_FAIR_MUSIC_GAME_REACH_SCORE` (4): the fleur fair music game settle and
    `MusicGameActivity::settleMusicGame`; neither kind is built (`fleur_fair.rs` holds only the
    section read, 073 answers the music game with stubs).
  - `FINISH_ROGUE_DIARY_STAGE` (4): the rogue diary runtime's stage finish (stage, difficulty,
    time); no diary play can start.
  - `BLESSING_EXCHANGE_PIC_NUM` (4) and `BLESSING_REDEEM_REWARD_NUM` (2):
    `BlessingActivity::onRecvFriendPic`, `onSendOfflineMsgRspEvent` and `tryRedeemReward`; no
    blessing kind.
  - `SUMO_TOTAL_MAX_SCORE_REACH` (3), `BRICK_BREAKER_FINISH_DUNGEON_LEVEL` (3),
    `MUQADAS_POTION_LEVEL_WEAKNESS_NUM` (2): each activity's gallery settle handler
    (`onGallerySumoCombatSettleEvent`, `onGalleryBrickBreakerSettleEvent`,
    `onGalleryMuqadasPotionSettleEvent`); world-play runs those gallery types on the base and
    062 has no such kind.
  - `ELECTROHERCULES_BATTLE_FINISH_LEVEL` (2): `ElectroherculesBattleGallery::onStop` on a Lua
    success, with the stage and level the unbuilt activity's start hands the gallery.
  - `LUNA_RITE_SEARCH` (3): `LunaRiteActivity::onSearchingUpdate`, from the searched area's
    bundle finish, gather or chest; no Luna Rite kind.
  - `INSTABLE_SPRAY_REACH_SCORE` (2) and `CRYSTAL_LINK_TOTAL_MAX_SCORE_REACH` (2): each
    activity's `onDungeonSettle`; neither kind is built, and crystal link's dungeon needs the
    unbuilt `CrystalLinkEnterDungeonReq`.
  - `SPICE_MAKE_FORMULA_TIMES` (2): `SpiceActivity::onSpiceActivityFinishMakeSpiceReq`, a stub.
  - `EFFIGY_CHALLENGE_SCORE` (2) and `ACTIVITY_CHANNELLER_SLAB_LOOP_DUNGEON_TOTAL_SCORE` (2):
    `EffigyActivity::onSettleLoopDungeonChallenge` and its slab twin, on a won challenge beating
    the day's best; main starts both dungeons but keeps no day records and settles neither.
  - `FUNGUS_FIGHTER_TRAINING_REACH_SCORE` (2): `FungusFighterActivity::recordFinalScore` on a new
    record; the training runtime and round settle are not built.
  - `ACTIVITY_EXPEDITION_FINISH` (2): `ExpeditionActivity::checkAndDealWithFinishedPath`; paths
    are not built.
  - The 39 one-row kinds wait as 11-28 00:02 and 15:14 list them.
  - `ACTIVITY_SCORE_EXCEED_VALUE`: `add_score` still has no caller. Of official's two
    `addScoreWithLimit` callers, the hide and seek settle adds only with `is_record_score`,
    which `initHideAndSeekPlay` always leaves false, and the lan V3 boat play is not built.
- [11-29-2026] Two of the 51 battle pass activity kinds are built with their settles
  (`feat/feature-activity-effigy-slab-settle`, 062): `EFFIGY_CHALLENGE_SCORE` (no params, set to
  the summed daily bests) and `ACTIVITY_CHANNELLER_SLAB_LOOP_DUNGEON_TOTAL_SCORE` (p0 the
  activity, p1 its schedule, set to the summed loop dungeon bests), both leaves. The slab's
  waits on the pack seed of `finishChallengeId` (062) to move on the 7.2 pack. 49 remain.
- [11-29-2026] `ELEMENT_REACTION` (QST-240) on `feat/feature-role-combat-reaction-targets`: no
  watcher entry, as all 29 rows are Theater act targets. Static recovery on the 7.2 client: the
  ability meta `AbilityMetaTriggerElementReaction` is sent for every reaction the client
  resolves (one sender, 0x14D63DA10, behind the generic reaction path 0x14D6461A0, no Theater
  gate), with its `ElementReactionType` at 11; 043 decodes it into `ElementReactionTriggered`.
  082 counts an act's reaction targets from it and reports them in 677's target list.
- [11-30-2026] (02:50:00) On `feat/watcher-kinds-assumed-answers`, `CAPTURE_ANIMAL` (FEA-195)
  is a server entry on `AnimalCaptured` (official `CaptureSuccEvent`, which the game seam's
  capture feeds with the widget's match tags and the monster row's describe id), built on the
  assumed answer to 072's open question: p0 the material (0 any), p2 the capture tags (any one
  among the match tags), p3 the monsters, p1 the describe ids (the slot left over, empty on every
  7.2 row; a monster with no row then never counts, as official's -1). Official checks run in
  order: material, monsters, tags, describe ids. Tests written first and seen failing on a
  `todo!()` stub. In-game checks recorded under FEA-195, not run.
- [11-30-2026] (03:10:00) On `feat/watcher-kinds-assumed-answers`, QST-234 and QST-237 are
  ticked as built on the assumed answers to open questions 1 and 2: every kind they list already
  had its entry on main (`OBTAIN_AVATAR` with p0 the filter type and p1 the value,
  `LEVEL_AVATAR_FINISH_DUNGEON_COUNT` with p0 the least level, p1 the avatars, p2 the dungeons),
  so no code changed. The human decision moved to the in-game checks of QST-254 and QST-237, and
  QST-237's unit tests and in-game check, filed under QST-262, moved back under it. Not run.
- [11-30-2026] `VINTAGE_DECORATION_COMPLETE` (FEA-263), `GEAR_FINISH_LEVEL_ID` and
  `GEAR_FINISH_JIGSAW_PICTURE` (FEA-286) on `feat/activity-kinds-a`: leaves, reported by 062's
  booth decoration and gear kind ("Vintage booth decorating, the activity half", "Gear"). None
  moves from the 7.2 client: the requests behind them have no 7.2 command id.
- [11-30-2026] `ACTIVITY_EXPEDITION_FINISH` on `feat/activity-kinds-c` (FEA-259): a leaf, set by
  062's expedition paths to the opening expedition's saved finish count when a path finishes,
  with the same count as its refresh (official `ActivityExpeditionFinishWatcher`). The two 7.2
  battle pass missions on it move only from the console's path start, as the 7.2 client has no
  path request.
- [11-30-2026] `GROUP_SUMMER_TIME_SPRINT_BOAT_REACH_POINTS` (FEA-342) on `feat/activity-kinds-d`:
  a leaf, reported by 062's summer time races ("Summer time sprint boat races") with the race's
  score as `Step::Max` when `param[0]` is the race's group. The medal watchers' groups are in the
  7.2 watcher rows after all, and the race groups' Lua sets the marks. Not run.
- [11-30-2026] `GRAVEN_INNOCENCE_CAMP_FINISH_LEVEL` (FEA-284) on `feat/activity-kinds-d`: a leaf,
  reported by 062's Graven Innocence camps ("Graven Innocence") as one step when `param[0]` is the
  finished camp level (official `GravenInnocenceCampFinishLevelWatcher`), so 12015101 to 12015120
  pay their rewards. Test `the_graven_camp_finish_level_kind_is_a_leaf_the_camps_report`, seen
  failing first. Not run.
- [11-30-2026] QST-181 and QST-146 on `feat/world-play-scene-play-battles`: the four mp play
  kinds as official 3.4 watchers, server entries in `table/scene.rs`, fed by the game seam from
  051's `ScenePlayBattleSettled` to every world player: `MP_PLAY_BATTLE_WIN` (a won battle of
  play type p0), `MP_PLAY_GROUP_STATISTIC` (the player's battle uid value p0 against p1 by the
  ordering p2: 0 less, 1 equal, 2 greater, 3 at most, 4 at least; won or lost), and on a win
  only `REACH_MP_PLAY_SCORE` (score at least p1, the player's own world level no higher than the
  battle world's; p1 as the score is built on the assumed reading of the 7.2 rows, which carry
  the play type in p0) and `REACH_MP_PLAY_RECORD` (mp play watcher p1 finished at the win; no mp
  play watcher is owned yet, so its finished set is empty). Tests seen failing on `todo!()`
  first; in-game checks under WLD-352, not run.
- [11-30-2026] (15:50:33) On `feat/player-watcher-activity-kinds` (QST-145, QST-181, FEA-281),
  build-first sprint. Built on the assumed answer: the readings below are the orchestrator's,
  pending the maintainer; 079 "Post-3.4 quest, talk and watcher server types" names what settles
  them.
  - `*_AREA_EXPLORE_PERCENT` (QST-145): `Recovered` leaves feature-exploration re-reads on every
    explore points add (official `Area::addExplorePoint`'s single entry), with the same read as
    their refresh. `MULTI_AREA_EXPLORE_PERCENT` (30 7.2 activity watcher rows, p0 the areas, the
    progress a percent): `Step::Max` of the listed areas' points over their totals pooled, as the
    goal text's "total" reads and as a city with no ratios reads (a subset of a sectional city never
    adds up to 100). `LEVEL1_AREA_EXPLORE_PERCENT` (13 7.2 reunion watcher rows, p0 the scene,
    unread as area ids are unique across scenes, p1 the areas, p2 the percent) and
    `MULTI_SCENE_LEVEL1_AREA_EXPLORE_PERCENT` (57 7.2 reunion watcher rows, p0 the areas, p1 the
    percent): done once any listed area alone reaches the percent, as the goal texts' "A, B or C".
  - The activity play level kinds (QST-145): `FINISH_ACTIVITY_PLAY_LEVEL`,
    `ACTIVITY_PLAY_LEVEL_SUCC`, `_IN_TIME`, `_SCORE_REACH`, `_WITH_COLLECT_NUM` and
    `_WITH_HIT_POINT` are `Recovered` leaves 062's `play_level_finished` reports: p0 the play key,
    p1 the level, then success and a least score, collect count or hit points, or a most time in
    seconds (p2); `FINISH_ACTIVITY_PLAY_LEVEL`'s p2 is a cond expression of `&&`-joined `==` and
    `>=` terms over `IS_SUCC`, `SCORE`, `COLLECT_NUM`, `HIT_POINT`, `DIFFICULTY` and `SUB_SCORE1` to
    `3`, a `{paramN}` operand the row's param N counted from 1 (the goal texts count so), empty for
    any finish; each passing finish adds one. No play on main reports a level finish (the post-3.4
    activity play runtime is not built), so they wait on it.
  - `FLEUR_FAIR_DUNGEON_MISSION_FINISH` (QST-181, battle pass 76409): a leaf adding one per fleur
    fair dungeon watcher finished (`TRIGGER_FLEUR_FAIR_DUNGEON_FINISH_*` four kinds), as official
    `FleurFairDungeonMissionFinishWatcher` on the event `FleurFairActivity::onWatcherFinish` raises;
    062's new kind hook `on_watcher_finished` runs it. The section watchers it counts are FEA-281's;
    their own kinds wait on WLD-349's play.
  - QST-181's other battle pass kinds still wait: `ACTIVITY_EXPEDITION_FINISH` and the sprint boat
    reach points are built (11-30 above); the snowman, vintage hunting boss, fungus training,
    Irodori master and chess, and chess tower kinds wait on their plays, none on main yet. The
    `GCG_PVE_*` kinds and the two mp play kinds are other branches'.
  - Tests seen failing first on `todo!()` stubs and missing entries. In-game checks under QST-145
    and FEA-281, not run.
- [11-30-2026] The four `TRIGGER_FLEUR_FAIR_DUNGEON_FINISH_*` kinds (WLD-349) on
  `feat/world-play-fleur-fair-finish-irodori-settle`: leaves, reported by 062's fleur fair
  `dungeon_finished` from 051's play end (official `FleurFairDungeonFinishEvent` and its four
  watchers, "Fleur fair kind"). Test
  `the_fleur_fair_dungeon_finish_kinds_are_leaves_the_play_end_reports`, written with the
  entries; 062's watcher tests were seen failing on `todo!()` first. Not run.
- [11-30-2026] `GACHA_FINISH_STAGE_ID`, `GACHA_MAKE_ROBOT_NUM`, `GACHA_GET_ROBOT_NUM` and
  `GACHA_CONVERT_ROBOT_NUM` (FEA-346) on `feat/feature-activity-gacha-robots`: leaves, reported by
  062's gacha activity ("Gacha activity"; official `GachaFinishStageWatcher` on `param[0]` the
  stage left, the others adding the event's count). `GACHA_GIVE_ROBOT_NUM` waits on the gifts.
  Test `the_gacha_kinds_are_leaves_the_gacha_activity_reports` seen failing on the missing
  entries first. Not run.
- [11-30-2026] FEA-285 on `feat/feature-activity-stub-kinds-1`: `SPICE_MAKE_FORMULA_TIMES` and
  `SPICE_MAKE_FORMULA_SUCCESSFUL_TIMES` (062's spice makes, one step when `param[0]` is the
  stage) and `GRAVEN_INNOCENCE_PHOTO_COMPLETE_NUM` (062's Graven Innocence photos, one step when
  `param[0]`'s id list holds the object, official `GravenInnocencePhotoFinishWatcher`) are
  leaves; the photo kind moves from "no event found" to the activity triggers. Tests
  `the_spice_make_kinds_are_leaves_the_spice_reports` and
  `the_graven_photo_complete_num_kind_is_a_leaf_the_photos_report`. Not run.
- [11-30-2026] `VINTAGE_MARKET_CONTENT_FINISH` (FEA-341) on
  `feat/feature-activity-vintage-market-store`: a leaf, reported once by 062's market store when
  its store content finishes ("Vintage market store"). Not run.
- [12-01-2026] (02:29:46) `BARTENDER_CHALLENGE_MODULE_LEVEL_SCORE` (FEA-285) on
  `feat/feature-activity-aster-bartender-runtime`: no longer waiting on its owner. A leaf,
  reported by 062's bartender level settle ("Stubbed kinds, part 4") with the level and its run's
  score, one step when `param[0]` is the level and `param[1]` at most the score (official
  `BartenderChallengeModuleLevelScoreWatcher`). The level requests have no command id, so it
  moves only once something starts a level. Not run.
- [12-01-2026] `IRODORI_FINISH_MASTER_STAGE` (FEA-358) on `feat/feature-activity-kinds-rest`: a
  leaf, reported by 062's master gallery settle ("Irodori master galleries"). Not run.
- [12-01-2026] (13:33:20) World watchers on `fix/player-watcher-world-watchers` (QST-291): an
  audit of main found `WorldWatcherConfigData` never loaded and `WatcherKind::World` never
  added, so QST-139's "world watchers run on the engine" did not hold. Resources load the table
  (017, same date); `world_watcher.rs` owns it ("World watchers"): every row not disused is
  added at `Spawned` and steps through the existing handlers (`FINISH_DIFF_GALLERY` has none, so
  its one row never moves), a finished one stays live. 3.4 has no world watchers, so the owner
  and the live-from-spawn rule follow the 7.2 data; `condId` is open question 3, built on the
  assumed answer (every row live). The reward take and the world watcher notifies (QST-292) are
  not built: the v65, v66 and v70 name translations name their messages, but their 7.2 command
  ids are not recovered. Tests seen failing on a `todo!()` stub first. Not run.
- [12-01-2026] `WatcherKind::ReunionV2` gets its owner on `feat/feature-reunion-v2-watchers`:
  feature-reunion adds the V2 schedule's watcher group while a reunion runs and drops every
  `ReunionV2` watcher at the settle with the new `delete_kind` (084 "V2 watchers"), so the
  explore percent kinds and `FINISH_CHAPTER` move those rows. Its unlock area, avatar and weapon
  level and Beyond kinds still have no route (QST-145). Not run.
- [12-01-2026] The five kinds the Stellar Reunion V2 rows use and no code moved (QST-145), on
  `feat/player-watcher-area-level-kinds`, build-first sprint. All are post-3.4, so no official
  class exists; built on the assumed answer, each reading taken from the 7.2 rows' params and goal
  texts and the nearest 3.4 class (agent picks, pending the maintainer; 079 "Post-3.4 quest, talk
  and watcher server types" names what settles them). The four with an event on main are
  `Recovered` server entries on the events player-core already raises, so no new reporter:
  - `UNLOCK_ANY_SPECIFIC_AREA` (5 7.2 reunion rows, p0 the scene, p1 the areas, progress 1) and
    `MULTI_SCENE_UNLOCK_ANY_SPECIFIC_AREA` (12 rows, p0 the areas): official `UnlockAreaWatcher`
    with "any" for "all", as the goal texts' "any Statue of The Seven in A, B or C" read, on
    `AreaUnlocked`. The watcher event carries player-core's scene, which only
    `UNLOCK_ANY_SPECIFIC_AREA` reads (p0); the multi-scene kind matches the area alone, as level 1
    area ids are unique across scenes in the 7.2 data. The refreshes count an area unlocked
    before the add, in scene p0 or in the scene its `WorldAreaConfigData` level 1 row names, as
    `UNLOCK_AREA`'s does.
  - `ANY_AVATAR_UPGRADE_LEVEL` and `ANY_WEAPON_UPGRADE_LEVEL` (3 rows each, no params, progress 20
    to 60): every level a character or weapon gains adds one, as "level up any characters a total
    of N levels" reads and as `ANY_RANK_LEVEL_RELIQUARY_UPGRADE_LEVEL` counts; on `AvatarLevelUp`
    and `WeaponUpgraded`, an upgrade that gains no level adding nothing. No refresh: levels gained
    before the add do not count.
  - `BEYOND_FINISH_PLAY_CNT_REACH` (27 rows over the Beyond and reunion tables, no params): a
    `Recovered` leaf, one per Miliastra Wonderland play finished ("Play N Wonderland stages"),
    through `report` with param 0 and delta 1; the nearest 3.4 shape is `HUNTING_FINISH_NUM`'s
    param-free count per finish. Nothing on main runs a Wonderland play and main lacks its 7.2
    messages, so its check keeps a prerequisite and client recovery.
  - Tests seen failing first on `todo!()` stubs and, for the leaf, on the missing entry. In-game
    checks under QST-145, not run.
- [12-01-2026] `VINTAGE_HUNTING_FINISH_BOSS` (FEA-340) and `FUNGUS_FIGHTER_TRAINING_REACH_SCORE`
  (FEA-267) on `feat/feature-activity-vintage-fungus-runtime`: both QST-181 kinds now have their
  play. The boss kind was already reported by 062's hunting settle on the third stage's success;
  the training score kind is reported by 062's new training runtime from the last round's settle,
  its end-to-end test failing on `todo!()` first. Not run.
- [12-01-2026] `IRODORI_CHESS_STAGE_REACH_SCORE` (FEA-358) and `WINTER_CAMP_SNOWMAN_COMPLEIET`
  (FEA-343) on `feat/feature-activity-snowman-chess-gallery`: no longer waiting on a part of their
  play. Both are leaves with a refresh their owner installs, as both official classes are
  refreshable. The chess kind is reported by 062's `chess_dungeon_settled` on a new best (official
  `IrodoriChessStageReachScoreWatcher`: 1 once the best of level p0's map, hard when p1 is 1,
  reaches p2), which 051's Irodori chess settle runs. The snowman kind is reported by 062's
  snowman edit (official `WinterCampSnowmanCompleteWatcher`: the snowmen of at least p0 parts,
  never lowered); `WinterCampEditSnowmanCombinationReq` has no 7.2 command id, so only the
  console's `wintercamp snowman` runs it. Tests
  `irodori_chess_stage_reach_score_is_a_leaf_the_chess_settle_reports` and
  `winter_camp_snowman_compleiet_is_a_leaf_the_snowman_edit_reports`; 062's settle and edit
  tests failed on the dropped report first. Not run.
- [12-01-2026] (17:36:52) The miracle ring kinds get their owner on
  `feat/feature-activity-miracle-ring`: `PLACE_MIRACLE_RING`, `MIRACLE_RING_DELIVER_ITEM` and
  `MIRACLE_RING_TAKE_REWARD` are `Leaf` entries, and 072's ring (FEA-372) reports each with one,
  as official 3.4's watchers add 1 on every place, delivery and taken reward. Test
  `the_miracle_ring_kinds_are_leaves_the_ring_reports`. In-game checks under FEA-372, not run.
- [12-01-2026] The world watcher take (QST-292) on `fix/proto-v72-world-watcher-ugc-fields`
  follows official `onActivityTakeWatcherRewardBatchReq` and `takeWatcherReward` ("World
  watchers" item 3): the batch takes each row on its own and skips one that fails instead of all
  or nothing, a missing row is `FAIL`. Tests seen failing on `todo!()` stubs first. Not run.
- [12-01-2026] `MpPlay` watchers have an owner: a scene play battle's join adds the play's
  `MpPlayWatcherConfigData` rows and its exit deletes them (051 "Scene play battle joins",
  WLD-413), so `REACH_MP_PLAY_RECORD` reads the set the player held finished at the win.
- [12-01-2026] `add_from` on `feat/feature-activity-h5-events`: official `addWatcher`'s initial
  progress, for 062's web events, which keep each watcher's progress in their records. Its test
  failed on a `todo!()` stub first.
- [12-02-2026] QST-181 on `feat/player-quest-owner-watcher-kinds`: every battle pass kind with no
  table entry, checked against main. Two owners landed, so two `Leaf` entries:
  - `ROGUE_FINISH_WITH_AVATAR_NUM_LESS_THAN` (75905: p0 6, p1 3): official
    `RogueFinishWithAvatarNumLessThanWatcher` adds 1 when stage p1 passes with at most p0 avatars
    (the param struct holds the count first, and the 7.2 data has no stage 6). 062's level settle
    reports it on the stage pass, for a stage in combat, with the team size stored at its entry
    (official `avatar_count` from `selectAvatarAndEnterInitDungeon`, read by `buildSettleEvent`
    from `onRogueDungeonSuccess`).
  - `ROGUE_SHIKIGAMI_UPGRADE` (75903: p0 1, progress 10): official
    `RogueShikigamiUpgradeWatcher` sets the progress to the new level of shikigami group p0, which
    062's `upgrade_shikigami` reports after the save.
  - Still waiting on a part of their play main lacks: `ROGUE_FINISH_WITHOUT_USING_SPRING_CELL`
    (the spring room's heal, official `healOnstageAvatars`, sets the used flag),
    `CHESS_DUNGEON_SUCC_WITH_TOWER_COUNT_LESS_OR_EQUAL` (the chess settle's tower count),
    the two `BLESSING_*` (picture exchange and redeem), `PHOTO_FINISH_POS_ID` (the photo finish
    request), `SUMO_TOTAL_MAX_SCORE_REACH` (the sumo galleries),
    `GRAVEN_INNOCENCE_CARVE_COMPLETE_NUM` (the carve edits), and the two `MECHANICUS_*` (the
    multistage play's dungeon settle with its kill count and difficulty).
  - Still waiting on a 062 kind main does not have: `GROUP_FLIGHT_CHALLENGE_REACH_POINTS`,
    `SEA_LAMP_MINI_QUEST`, `LUNA_RITE_SEARCH`, `POTION_STAGE_LEVEL_PASS_NUM`,
    `ISLAND_PARTY_REACH_SCORE`, `INSTABLE_SPRAY_REACH_SCORE`,
    `MUQADAS_POTION_LEVEL_WEAKNESS_NUM`, `ROCK_BOARD_EXPLORE_FINISH_STAGE_ID`, the three
    `BRICK_BREAKER_*`, `DUEL_HEART_FINISH_LEVEL`, `TEAM_CHAIN_SCORE_REACH` and the two `LAN_V3_*`.
    `FINISH_CUSTOM_DUNGEON_OFFICIAL` waits with the other custom dungeon kinds on 073.
  - Tests seen failing first on `todo!()` stubs and the missing entries. In-game checks under
    QST-181, not run.
- [12-03-2026] QST-181 on `feat/world-play-tower-defense-settles`, as 051 "Tower defense
  settles" designs, read against official 3.4 `MechanicusKillMonsterWatcher`,
  `MechanicusDifficultEqWatcher` and `ChessDungeonTowerCountWatcher` and the settles raising
  their events:
  - `MECHANICUS_KILL_MONSTER` (battle pass 73311: no params, progress 1500) adds the play's kill
    count, and `MECHANICUS_DIFFICULT_EQ` (73310: p0 7) adds 1 on a win whose dungeon is of
    difficulty level p0; neither moves on the teach level. Both are leaves 062's
    `mechanicus::dungeon_settled` reports from 051's `MechanicusDungeonSettled`.
  - `CHESS_DUNGEON_SUCC_WITH_TOWER_COUNT_LESS_OR_EQUAL` (75704: p0 5, p1 12) adds 1 on a won
    map past the teach one whose id is at least p0, with at most p1 towers standing; a leaf
    062's chess settle reports from the count 051's `ChessDungeonSettled` now carries.
  - The other `MechanicusDungeonSettleEvent` kinds (`MECHANICUS_BUILDING_POINT`,
    `MECHANICUS_DIFFICULT`, `MECHANICUS_BATTLE_END`) have 7.2 rows only in the Theatre
    Mechanicus activity's own watchers, outside this item; they are not built.
  - 21 battle pass kinds are left. Tests seen failing first on `todo!()` stubs and the missing
    entries. In-game checks under QST-181, not run.
- [12-03-2026] QST-146 sweep on `feat/player-watcher-route-sweep-4`: every 3.4 kind with no
  `HANDLERS` entry (96 with `NONE`) against its official watcher class, the call raising its
  event and main. The roguelike runtime landed since 11-29, so four of its kinds get `Leaf`
  entries 062's roguelike reports, as official `RogueStageData` and its settle event:
  - `ROGUE_FINISH_WITH_AVATAR_ELEMENT_TYPE_NUM_LESS_THAN` (row 2008014: p0 3, p1 3): adds 1 when
    stage p1 passes with at most p0 distinct current elements among the run's onstage and
    backstage avatars, counted at the run's entry (official `avatar_element_count` from
    `selectAvatarAndEnterInitDungeon`; the param struct holds the count first, as the avatar num
    kind's).
  - `ROGUE_FINISH_NO_AVATAR_DEAD` (rows 2008012 and 2008013: p0 the stage): adds 1 when stage p0
    passes with no avatar of the run dead (official `is_avatar_dead`, set by the runtime's
    `onAvatarDieEvent` for a fielded copy in the run's level; the level's team holds only the
    run's copies).
  - `ROGUE_FINISH_ALL_CHALLENGE_CELL` (no 7.2 row; p0 the stage): adds 1 when stage p0 passes and
    every level's won or lost settle found all its normal, elite and boss rooms finished (official
    `level_finish_all_challenge_map` and `isAllChallengeCellFinish`).
  - `ROGUE_KILL_MONSTER_NUM` (row 2008001: p0 the stage, 0 any; p1 1 accumulates): official
    `DungeonScene::onMonsterDie` counts each monster dying in an unsettled level of a stage in
    combat and raises it with 1; the run's last settle (the last level won, a loss or a give up)
    raises it with the run's count. An accumulating watcher adds the single kills, the other is
    corrected to the run's count at its end (official `tryCorrectProgress`).
  - Still waiting, each on a part main lacks: `ROGUE_DESTROY_GADGET_NUM` (the runtime's
    `onGadgetDieEvent` sorting the rooms' blast, breakage, trap and ball gadgets),
    `ROGUE_FINISH_WITHOUT_USING_SPRING_CELL` (the spring heal); the mechanicus and chess kinds
    (in flight on the tower defense branch), `INSTABLE_SPRAY_REACH_SCORE` (in flight with its
    play), the Michiae Matsuri kinds (in flight with the regional plays); the custom dungeon and
    music game kinds (073); and the other activity kinds, whose plays or the parts raising them
    are not on main: the blessing exchange and redeem, Luna Rite search, the fish, triathlon
    (`race_settled` has no caller), salvage, sumo, brick breaker, duel heart, team chain, lan V3,
    island party, Muqadas potion and Graven Innocence race galleries, the carve edits, the plant
    flower kinds, the lantern projection and fireworks challenge settles, the potion stages, the
    spice food giving, the photo finish, the gacha robot gift, the rock board, sea lamp mini
    quests and group flight challenge. `ACTIVITY_CHANNELLER_SLAB_FINISH_ALL_ONEOFF_DUNGEON` and
    `GCG_OBTAIN_COIN` need no entry (3.4 never raises them), nor do
    `DUNGEON_ELEMENT_REACTION_NUM` and `VINTAGE_POPULARITY` (3.4 has no watcher class for them).
  - Tests seen failing first on `todo!()` stubs and the missing entries. In-game checks under
    FEA-283, not run (blocked with its other run checks: no 7.2 client sends 9347).
- [12-03-2026] (02:45:00) On `feat/feature-activity-instable-spray`: `INSTABLE_SPRAY_REACH_SCORE`
  is a `Leaf` entry 062's instable spray settle reports, adding 1 when `param[0]` is the stage
  and the summed score reaches `param[1]`, as official `InstableSprayReachScoreWatcher` (FEA-401).
  The table test failed on the missing entry first; the in-game check is not run.
- [12-03-2026] QST-181 on `feat/feature-activity-roguelike-spring-rooms`:
  `ROGUE_FINISH_WITHOUT_USING_SPRING_CELL` (75904: p0 1) is a `Leaf` entry. Official
  `RogueFinishWithoutUsingSpringCellWatcher` adds 1 when stage p0 passes and its run used no
  spring; 062's run end reports it with the passed stage's other settle kinds, reading the run's
  `is_used_spring`, which 062's spring heal sets. Tests seen failing first. In-game check under
  QST-181, not run.
