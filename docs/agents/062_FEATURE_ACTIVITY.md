# Human - Activity Framework

"UGC / custom dungeons, Limited-time activities, Recharge / payment"

"`multi` should emulate the `multiserver`. You will need to add your own `nodeserver`."

"World / player / features"

"Pure logic, outbox + events"

"Own resource pack repo"

"World first"

---

# Agent - Activity Framework

## Scope

Builds `crates/open-shen-feature-activity` (plugin name `feature-activity`): the per-world copy of
the activity calendar, per-player activity records and their lifecycle, cond groups, activity
watchers and their reward claims, scores and score rewards, a table of activity kinds that all
share one base behaviour, the joins to world-side play (galleries, dungeons) through events and
intents, the builder hook through which a compose-your-own server adds its own kinds, the sign-in
and op activity schedules from the pack with the player's sign-in records and op activity bonus
counts, and stubs for the rest of the operation activities (bonus activities, login rewards).
Every official activity type is listed under Data. None gets its own logic here, as the human
ruled for limited-time activities, except where a `ScriptLib` binding needs it (human,
2026-11-21: every `ScriptLib` function; the priority overrides this scope for calendar batches;
see "Effigy, effigy challenge V2 and slab dungeons" and "Expedition challenges", the expedition
being the first entry of `KINDS`). Any other listed activity that is scheduled behaves as the
base kind: it shows in the menu with its conds, watchers and score rewards, and its own requests
get a stub answer (below) so its menus do not hang.

Left to other plans: the global calendar service and its operator entries
(`036_MULTI_SERVICES`); watcher progress itself (`061_WATCHER`); gallery and multistage runtime
(`051_WORLD_PLAY`); dungeon entry and settle (`050_WORLD_DUNGEON`); the battle pass
(`064_FEATURE_SHOP`, although 031's burst table lists it under 062); activity shops
(`064_FEATURE_SHOP`); the seam routes and executors (`032_GAME_SEAM`, rows listed below for it
to add).

## Depends on

- 020_ECS_CORE, 021_ECS_PERSIST_MOVE: `Plugin`, `Registrar` (`on_request`, `on_event`,
  `on_player`, `persist`, `init_world`), `HandlerCtx`, `Outbox`, `Recipient`, `Event`, `Intent`,
  `emit`, `request`, `WallClock`, `Timers`, `TimerSpec`, `Clock::Wall`, `Repeat`, `PlayerIndex`,
  `PlayerUid`, `GameData`, `PlayerPhase`, `PersistEntry`, `changed_on_root`, `SaveCx`, `LoadCx`,
  `PartError`. Tags are strings `<crate short name>/<component>` per the wave 1 ruling.
- 031_GAME_LOGIN_SAVE: `LoginRank`, `Registrar::login_notify`, rank 2300 for this crate.
- 003_TYPES: `Uid`, `QuestId`, `MainQuestId`, `DungeonId`, `RewardId`, `ItemCount`,
  `UnixMillis`, `Retcode`.
- 017_RESOURCES_TABLES: `Table`, `Row`, `reward::items`; this plan adds rows to `Area::Activity`.
- 036_MULTI_SERVICES: `CalendarEntry { kind, id, ref_id, begin, end, conditions:
  Vec<EntryCondition { kind, params }>, payload, origin }` with `CalendarKind::Activity` (`id` the
  schedule id, `ref_id` the activity id), set by operators through `activity.calendar.set`;
  `R.multi.activity.global.get`, `R.game.activity.changed`; the name
  `feature_activity::ActivityCalendar` is 036's. This plan defines the `Activity` entry's
  condition kinds and evaluates them (below).
- 022_SERVER_FACADE, 030_GAME_RUNTIME: `GameBuilder`, `BuildError`, the process-wide `Arc`
  resource inserted into every world (030).
- 007_PROTOBUF_COMPILER, 009_PROTO_V72: `open_shen_proto::client_codes(version) -> &'static
  [ClientCode]` and `ClientCode { family, name, code }`, read with `"v72"` for the recovered
  activity type (`"activity_type"`) and cond type (`"activity_cond_type"`) codes.
- 032_GAME_SEAM: the activity crossing (crossing 5). 032 names
  `feature_activity::on_gallery_settled(world, player, gallery_id, &GalleryResult)`; a leaf cannot
  name a world-play type, so this plan replaces it with `on_play_settled(world, player,
  &PlaySettle)`, a type this crate owns, and the seam translates.
- 054_PLAYER_BASIC: `PlayerEvent { uid, player, kind }` with `PlayerEventKind::LevelUp { old,
  new }` and `DailyRefresh { boundaries }`; the `PlayerLevel` component (020); `DailyRules` and
  `next_boundary(now, rules)`, from which this crate derives the reset day start as the boundary
  24 hours before `next_boundary` (agent); `basic::register_time(&World, Entity) -> UnixMillis`;
  intent `player_core::intent::EnterDungeon { uid, dungeon_id, point_id }`.
- 055_PLAYER_ITEM: `item::grant(&mut World, Entity, &[ItemCount], ActionReason) -> GrantReport`
  with `ActionReason::{ACTIVITY_WATCHER, ACTIVITY_SCORE}`.
- 056_PLAYER_AVATAR: `SnapshotKind`, `mirror::snapshot(&mut World, Entity, source: Guid,
  SnapshotKind) -> Result<Guid, Retcode>`, `mirror::remove_kind(&mut World, Entity, SnapshotKind)
  -> u32`, for activities that lend avatars.
- 057_PLAYER_TEAM_PROGRESS: `team::specified::set_scene_team(&mut World, Entity, &[Guid])`, the
  scene team a kind fields its lent avatars in.
- 058_QUEST_CORE: `is_quest_finished(&World, Entity, QuestId) -> bool`,
  `quest_global_var(&World, Entity, u32) -> i32`, event `QuestStateChanged { uid, quest_id,
  state }`.
- 059_QUEST_HANDLERS: intent `SetActivityCondState { uid, cond_id, state: CondActive }`, executed
  by 032 through `set_cond_state` (below).
- 061_WATCHER: `WatcherId { kind, id }` with `WatcherKind::{Activity, World, H5Activity, Reunion,
  ReunionV2, MpPlay, TrialAvatar, Beyond}`, `WatcherConfig` (the shared `triggerConfig` row with
  `progress`), `add(&mut World, Entity, WatcherId, &WatcherConfig)` (idempotent),
  `remove(&mut World, Entity, WatcherId)`, `progress(&World, Entity, WatcherId) ->
  Option<WatcherProgress { cur, total, status }>`, event `WatcherProgressed { uid, watcher_id,
  cur, total, status: WatcherStatus }`.

Crate dependencies: `open-shen-player-core`, `open-shen-player-quest`, `open-shen-player-watcher`,
`open-shen-ecs`, `open-shen-resources`, `open-shen-proto`, `bevy_ecs`, `thiserror`, `tracing`.

## Design

### Module layout

```
crates/open-shen-feature-activity/
  Cargo.toml
  proto/save.proto     ActivitiesCompBin
  build.rs             InternalBuild over proto/ (010)
  src/lib.rs           PLUGIN, build
  src/ids.rs           ActivityId, ActivityScheduleId, ActivityCondId
  src/calendar.rs      ActivityCalendar, ActivityEntry, RawActivityEntry, apply_calendar, the
                       calendar timer
  src/record.rs        Activities, ActivityRecord, ActivityPhase, CondState
  src/lifecycle.rs     refresh, refresh_all, open_activity, settle_activity
  src/cond.rs          CondCtx, eval_item, eval_group, update_conds
  src/watcher.rs       watcher registration, WatcherProgressed subscriber, take_watcher_reward
  src/score.rs         add_score, take_score_reward
  src/kind.rs          ActivityKind, KINDS, ActivityKinds, kind_of
  src/play.rs          PlaySettle, PlaySource, PlayOutcome, on_play_settled, StartGallery
  src/info.rs          ActivityInfo and ActivityScheduleInfo builders
  src/handlers.rs      request handlers
  src/op.rs            op activity schedules, bonus counts, the refresh timer, bonus activity stubs
  src/sign_in.rs       sign-in schedules, records, auto sign-in and claims
  src/stubs.rs         stub answers for the requests of undesigned activity kinds
  src/save.rs          ACTIVITIES PersistEntry
  src/exhibition.rs    Exhibitions over 018's 3.4 exhibition tables, PendingExhibition,
                       the EXHIBITIONS PersistEntry
```

### Ids

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ActivityId(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ActivityScheduleId(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ActivityCondId(pub u32);
```

Local to this crate (agent); they move to 003 the day a second crate needs them.

### Calendar

One copy per world task, kept current by the game (036 game side): at world creation and on
every `ActivityChangedNotify`, the game fetches `activity.global.get` once per process, keeps the
entries whose `kind` is `Activity` (the same calendar carries 063's `GachaBanner` and 064's
`BattlePassSeason` entries, each handed to its own crate), and calls `apply_calendar` on each
world with their fields as `RawActivityEntry`.

```rust
/// 036's `Activity` entry fields, as the glue hands them over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawActivityEntry { pub id: u32, pub ref_id: u32, pub begin: UnixMillis,
    pub end: UnixMillis, pub conditions: Vec<(u32, Vec<u32>)>, pub payload: Vec<u8> }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityEntry {
    pub activity_id: ActivityId,
    pub schedule_id: ActivityScheduleId,
    pub begin: UnixMillis,
    pub end: UnixMillis,
    /// Operator-set; empty opens the entry for everyone. Every item must hold (LOGIC_AND).
    pub open_conds: Vec<ActivityCondItem>,
}

#[derive(Resource, Debug, Default)]
pub struct ActivityCalendar { revision: u64, entries: Vec<ActivityEntry>, timer: Option<TimerId> }

impl ActivityCalendar {
    pub fn revision(&self) -> u64;
    /// The open entry of `activity` at `now`: begin <= now < end.
    pub fn current(&self, activity: ActivityId, now: UnixMillis) -> Option<&ActivityEntry>;
    pub fn open_at(&self, now: UnixMillis) -> impl Iterator<Item = &ActivityEntry>;
    /// Entries whose end is after `now`, for GetActivityScheduleRsp.
    pub fn now_and_future(&self, now: UnixMillis) -> impl Iterator<Item = &ActivityEntry>;
    /// The earliest begin or end strictly after `now`.
    pub fn next_change(&self, now: UnixMillis) -> Option<UnixMillis>;
}

/// Replaces the copy when `revision` is newer, then refreshes every player of the world.
pub fn apply_calendar(world: &mut World, revision: u64, entries: Vec<RawActivityEntry>);
pub(crate) fn normalise(entries: Vec<RawActivityEntry>, pack: &ActivityTables)
    -> (Vec<ActivityEntry>, Vec<CalendarReject>);

#[derive(Debug, PartialEq, Eq)]
pub enum CalendarReject {
    UnknownActivity(ActivityId),
    NoClientCode(ActivityId),        // its type has no numeric code (Data)
    EmptyWindow(ActivityScheduleId), // end <= begin
    BadCondition(ActivityScheduleId), // a kind with no 3.4 or recovered code, or a payload
    Overlap { kept: ActivityScheduleId, dropped: ActivityScheduleId },
}
```

Rules (agent):

- An entry maps `id` to `schedule_id` and `ref_id` to `activity_id`. Each `EntryCondition` becomes
  one `ActivityCondItem`: `kind` is a `NewActivityCondType` code (017, the 3.4 numbering of
  `NewActivityExcelConfig.gen.cpp`) and `params` its param list. These are the condition kinds of
  an `Activity` entry; the ones `eval_item` answers without a record are the useful ones for an
  open condition (`PLAYER_LEVEL_GREAT_EQUAL`, `PLAYER_LEVEL_GREATER`, `QUEST_FINISH`,
  `QUEST_GLOBAL_VAR_EQUAL`, `TIME_GREATER`). A post-3.4 type such as `REGISTER_DAYS_LESS_EQUAL`
  has no 3.4 code: its code is recovered from the 7.2 client's cond type enum, written in
  `v72/client_codes.toml` under family `"activity_cond_type"` (009) and read from
  `open_shen_proto::client_codes("v72")` as the activity type codes are (Data); until then it
  cannot be set. A code that is neither a 3.4 code nor a recovered one, or a non-empty payload
  (the `Activity` kind has none), rejects the entry with `BadCondition`.
- `normalise` drops rejected entries with one `warn!` each, sorts by `(activity_id, begin)`, and
  where two entries of one activity overlap keeps the one that begins later.
- A revision not newer than the held one is ignored, so a late reply cannot roll the copy back.
- After replacing, `apply_calendar` cancels the old timer, schedules one `Clock::Wall`,
  `Repeat::Once` timer at `next_change(now)` whose callback calls `refresh_all` and reschedules,
  and runs `refresh_all` itself. A world with no future change holds no timer.

### Per-player state

```rust
#[derive(Component, Debug, Default)]
pub struct Activities { records: BTreeMap<ActivityId, ActivityRecord> }

#[derive(Clone, Debug, PartialEq)]
pub struct ActivityRecord {
    pub schedule_id: ActivityScheduleId,
    pub phase: ActivityPhase,
    pub begin: UnixMillis,                    // copied from the entry at open
    pub end: UnixMillis,
    pub conds: BTreeMap<ActivityCondId, CondState>,
    pub taken_watchers: BTreeSet<WatcherId>,
    pub score: u32,
    pub taken_score_rewards: BTreeSet<u32>,   // NewActivityScoreReward ids
    pub open_anim: OpenAnim,
    pub banner: BannerState,
    pub start_world_level: u32,
    pub selected_avatar_reward: Option<u32>,
    pub detail: Vec<u8>,                      // the kind's own bytes, opaque here
    pub cond_overrides: BTreeMap<ActivityCondId, CondActive>,  // official cond_state_map_
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivityPhase { Open, Settled }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CondState { Unmet, Met, Expired }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenAnim { Pending, Played }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BannerState { Shown, Cleared }
```

### Lifecycle

```
            entry opens (new schedule id)          entry closes or leaves the calendar
 (no record) ----------------------------> Open ------------------------------------> Settled
     ^                                       ^                                          |
     |   schedule id gone, at the next login |   a newer schedule of the same activity  |
     +---------------------------------------+------------------------------------------+
```

```rust
/// Brings one player's records in line with the calendar at `now`; returns what changed.
pub fn refresh(world: &mut World, player: Entity, now: UnixMillis) -> Refreshed;
pub fn refresh_all(world: &mut World);

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Refreshed { pub opened: Vec<ActivityId>, pub moved: Vec<ActivityId>,
                       pub settled: Vec<ActivityId>, pub removed: Vec<ActivityId> }
```

`refresh`, in this order:

1. For each `open_at(now)` entry whose `open_conds` hold for the player (`eval_item` over the
   player's `CondCtx` with an empty record; an item the base cannot evaluate is false): no record,
   or a record with another schedule id, means `open_activity`: drop the old record (expiring its
   met conds when its schedule ended and calling its kind's `on_settle` when it is still open,
   removing its watchers and releasing its lent avatars, below, and, when it is still open,
   emitting its `ActivitySettled` after the removal, as official `processIsOngoingActivity` settles
   the replaced schedule: 069 drops that schedule's group link bundles and finished set, and until
   that queued settle runs, the seam's `GroupBundleReads` treats them as gone, so the new start
   registers its own), create a record from the entry with `phase = Open`, `open_anim = Pending`,
   `start_world_level` from the seam's `WorldLevel`, add every watcher of the activity (below),
   evaluate every cond, call the kind's `on_start`, emit `ActivityStarted`.
2. For each `Open` record whose activity has no open entry: `settle_activity`: expire every met
   cond (official `internalUpdateAllConds` with the activity finished, under "Cond expiry at
   settle"), call the kind's `on_settle`, remove its watchers, release its lent avatars, set
   `Settled`, emit `ActivitySettled`.
3. At login only, remove each `Settled` record whose schedule id is absent from the calendar.
   A live refresh keeps it, so a player held for reconnect when the entry went still learns at
   the rebind that it finished (official keeps settled records until `checkAndClearActivity`).
   A record settled before its own `end` was cut short by a removal; when its schedule id opens
   again, step 1 treats it as absent and opens it afresh. A record an edit settled while its
   schedule stayed (a begin moved past now) ends at now, and when the schedule opens again with
   a `begin` after that end, step 1 opens it afresh too. A window extended over a record that
   ended, naturally or by an edit, keeps it settled.

A record whose schedule id matches its open entry takes the entry's `begin` and `end`, so an
operator's edit of a live window reaches `ActivityInfo` and the `DAYS_*` conds (official
`toClient` reads the live schedule): `refresh` re-evaluates that record's conds and, outside
login, sends its `ActivityInfoNotify`. Until the world's first calendar arrives (`revision` is
`None`), `refresh` changes nothing: the fetch from multi lands after the login, and settling
against an empty calendar would drop every record's progress. A record past its own `end` can
stay `Open` that long, so the claim paths check the window as official `isOpening` does (below).
The kinds' `on_login` hooks wait for it too, since a hook reading the calendar (a schedule's day
index) would find no schedule: a login with no calendar runs none, and the first `apply_calendar`
runs them for every player of the world after its refresh, past the records that refresh opened
(their `on_start` just ran). Official reads its schedule config before any login.

Runs: on `PlayerPhase::Login` (silent stage, no notifies), from `apply_calendar` and the calendar
timer (notifies go out), and on 054's `DailyRefresh` event for the cond pass. When it runs
outside login it sends one `ActivityInfoNotify` per settled activity, then
`ActivityScheduleInfoNotify` once, then one `ActivityInfoNotify` per opened or moved activity,
each in activity id order (agent; official login sends the settled infos ahead of its schedule
notify). At login the infos of the records it settled or removed are held for the burst, which
sends them ahead of the schedule. An entry with no `open_conds`
opens for every player in its window. An entry with conditions opens for a player once they hold, so
`refresh` also runs on the events that move `update_conds` (`QuestStateChanged`,
`QuestGlobalVarChanged`, `LevelUp`); a record already open stays open when its entry's conditions
later stop holding, as in official 3.4 `refreshActivity`, where a failing
`checkScheduleCondVecIsMeet` skips the schedule rather than settling its activity. Those official
schedule conds use their own `NewActivityScheduleCondType` numbering
(`PLAYER_LEVEL_GREATER` 1, `QUEST_FINISH` 2, `OPEN_STATE_OPENED` 3); entry conditions here
deliberately take `NewActivityCondType` codes instead (agent), so a code copied from an official
schedule row means something else (1 is `TIME_GREATER`, 2 `TIME_LESS`). Operators set the
conditions on the entry through admin with `activity.calendar.set` (036, 035); the official
database schedule rows held only the id and the window.

### Cond groups

`NewActivityExcelConfigData.condGroupId` lists cond group ids (7.2's 5049 names `[504901]`); each
`NewActivityCondExcelConfigData` row is a list of `{ type, param }` items combined by `condComb`.
`ActivityIndex::activity_conds` holds each activity's evaluated cond set, as official
`rewriteNewActivityExcelConfig` builds `activity_cond_set_map`: every group's `condIds` from 017's
optional, server-only `Server/NewActivityCondGroupExcelConfigData.json` (`{"condGroupId": u32,
"condIds": [u32]}`, `079#activity-schedules-and-conditions`), keeping only ids with a cond row,
each once. A group the table lacks reads as a cond id itself, the behaviour before the table (4
of 247 7.2 rows name a cond directly). An activity none of whose groups the table holds also
takes the conds a blossom refresh row pairs with it (the L3-3 stand-in, 2005041 for 2005); once
the table holds one of its groups, the table alone decides. `evaluate` and the cond reverse
lookup behind `set_cond_state` (official `isActivityContainsCondId`) both read that set.

```rust
pub struct CondCtx<'a> {
    pub now: UnixMillis,
    pub day_index: u32,           // 1 on the record's first reset day, as getDayIndexAfterStart
    pub calendar_begin: UnixMillis,
    pub register_time: UnixMillis,
    pub player_level: u32,
    pub record: &'a ActivityRecord,
    pub watcher_finished: &'a dyn Fn(WatcherId) -> bool,
    pub all_watchers_taken: bool,
    pub all_score_rewards_taken: bool,
    pub quest_finished: &'a dyn Fn(QuestId) -> bool,
    pub quest_var: &'a dyn Fn(u32) -> i32,
}

/// None when the base does not know the cond type; the kind's hook is asked next.
pub fn eval_item(item: &ActivityCondItem, ctx: &CondCtx) -> Option<bool>;
pub fn eval_group(row: &ActivityCondRow, ctx: &CondCtx, kind_hook: &dyn Fn(&ActivityCondItem)
    -> Option<bool>) -> bool;
/// Re-evaluates every cond of every open record; sends ActivityCondStateChangeNotify on change.
pub fn update_conds(world: &mut World, player: Entity, now: UnixMillis);
```

Base cond types (by row count in the 7.2 table): `DAYS_GREAT_EQUAL` (2923), `QUEST_FINISH`
(2212), `DAYS_LESS` (759), `FINISH_WATCHER` (84), `NOT_TAKE_ALL_WATCHER` (74),
`QUEST_GLOBAL_VAR_EQUAL` (52), `QUEST_FINISH_ALLOW_QUICK_OPEN` (47, read as `QUEST_FINISH`),
`PLAYER_LEVEL_GREAT_EQUAL` (38), `NOT_TAKE_ALL_SCORE_REWARD` (13),
`DAYS_GREAT_EQUAL_GLOBAL_UNITY` (12, days counted from `calendar_begin`), `PLAYER_LEVEL_GREATER`
(7), `SCORE_REACH` (5), `TIME_GREATER` (5), `REGISTER_DAYS_LESS_EQUAL` (2),
`GROUP_BUNDLE_FINISHED` (2, under "Group link bundles"), `SCENE_MP_PLAY_ACTIVATED` (2, under
"Scene mp play activated cond"), `FINISH_REGION_SEARCH` and
`FINISH_REGION_SEARCH_LOGIC` (1 each, under "Region search plays"). Every other type is
activity-specific: the kind's hook answers, and the base kind answers `None`, which evaluates
false with one `debug!` per type per process. `condComb` absent means `LOGIC_AND`.

The group value, as the official `BaseActivity::checkCondVecIsMeet`: a `Settled` record holds
nothing; otherwise the group's state is item 0 and the row's items follow, all combined by
`condComb`. The state is the record's override, set by quest execs
`ACTIVE_ACTIVITY_COND_STATE` and `INACTIVE_ACTIVITY_COND_STATE` through `set_cond_state` (official
`cond_state_map_`), else the row's `defaultState` (official `getCondDefaultState`). The 7.2 rows
carry only `condId`, `cond` and `condComb`, so an absent `defaultState` reads as active, except on
`LOGIC_OR` rows (22 in 7.2), where it reads inactive since an active state would meet them
whatever their items say (agent, `079#activity-schedules-and-conditions`); an absent
`isOnlyMeetOnce` reads as false and absent `meetExec` and `expireExec` lists as empty.

```rust
/// Quest exec ACTIVE/INACTIVE_ACTIVITY_COND_STATE; finds the record through ActivityIndex.
pub fn set_cond_state(world: &mut World, player: Entity, cond: ActivityCondId, state: CondActive);
```

State transitions, as the official `BaseActivity::updateCond`:

- The group holds: if the row is `isOnlyMeetOnce` and the cond is `Expired`, nothing changes
  (logged at `debug!`). Otherwise a cond not yet `Met` becomes `Met`, runs the row's `meetExec`
  and emits `ActivityCondChanged`; an `Expired` cond that holds again returns to `Met`.
- The group does not hold: a `Met` cond becomes `Expired`, runs the row's `expireExec` and emits
  `ActivityCondChanged`. An `Unmet` cond stays `Unmet`; a cond is only `Expired` after it was
  `Met`. The execs come from the pack's server cond rows; "Cond execs" below runs them.

`update_conds` runs on `QuestStateChanged`, `QuestGlobalVarChanged` (official
`onQuestGlobalVarUpdateEvent`), `LevelUp`, `WatcherProgressed` for an activity watcher, score
changes, `set_cond_state` and the daily refresh. `ActivityCondChanged` is written by the seam into
`QuestFacts.activity_conds` (032 mechanism 6), since player-quest sits below this crate and cannot
subscribe.

### Cond execs (`cond_exec.rs`, agent, L10-4 fix)

Official `BaseActivity::updateCond` runs `execActionVec(meet_exec)` when a cond enters the met set
(from `Unmet` or back from `Expired`) and `execActionVec(expire_exec)` when it leaves it; nothing
runs while the state stands, so the persisted `conds` map keeps a relog from running them again,
and a new schedule's fresh record runs them afresh. `update_record_conds` writes the new states
and emits `ActivityCondChanged`, then runs each change's list in row order, then sends the notify.
The quest's `ACTIVITY_COND` accept cond reads the record directly, so an `ACCEPT_QUEST` whose step
waits on the very cond passes.

```rust
pub(crate) enum CondAction {
    AcceptQuests(Vec<QuestId>),              // ACCEPT_QUEST: acceptQuest(id, not forced)
    CancelQuests(Vec<MainQuestId>),          // CANCEL_QUEST: cancelParentQuest
    LoadGroups(Vec<GroupId>),                // LOAD_DYNAMIC_GROUP: revise 0, suite kept
    UnloadGroups(Vec<GroupId>, GroupUnload), // UNLOAD_ (Now) and DELAY_UNLOAD_ (WhenOutOfRange)
    Point { scene: SceneId, point: PointId, lock: PointLock }, // UNLOCK_/LOCK_POINT, scene 3
    SceneTag { scene: SceneId, tag: u32, op: TagOp },          // ADD_/DEL_SCENE_TAG
    WeatherArea { area: u32, state: AreaState },               // OPEN_/CLOSE_WEATHER_AREA
    RegisterBundles(Vec<u32>),               // REGISTER_GROUP_BUNDLE under the activity
    Nothing,                                 // FORBID_GROUP, ACTIVE_GROUP: official only logs
}

pub(crate) enum ExecError { Unsupported, BadParams }
pub(crate) enum Pass { Change, Refresh }

pub(crate) fn parse(exec: &ActivityCondExec) -> Result<CondAction, ExecError>;
/// The actions `state` runs: Met the meet list, Expired the expire list; Refresh keeps groups only.
pub(crate) fn planned(row: &ActivityCondRow, state: CondState, pass: Pass) -> Vec<CondAction>;
```

The base runs those through the paths already here: player-quest's `api::accept` (source
`Exec`) and `api::cancel_parent`, `vintage::register` and `vintage::unregister` (the
`RegisterDynamicGroup`/`UnregisterDynamicGroup` intents), player-core's `unlock_point` and
`lock_point`, the `SetSceneTag` and `SetWeatherArea` intents, and `group_bundle::register`. A
refused accept or cancel is logged at `debug!` and the list carries on, as official logs and
continues. Any other type is logged once per type at `debug!`, a param a type cannot read at
`warn!`; neither stops the list.

`FORBID_GROUP` still runs nothing here: official reads it at group load instead (046's validity
rule 8), through `ActivityGroupGate`, which the game seam fills from the meet execs and answers
with this crate's met conds. `ACTIVE_GROUP` never changes that verdict in 3.4. The seam builds
the gate's map once per world at init, like the other world-init readers here, so a pack swap
reaches it only at the next world init (a restart).

Dynamic groups are runtime only (046), so official `onRefresh` replays the `refreshAction` types
(`LOAD_`, `UNLOAD_` and `DELAY_UNLOAD_DYNAMIC_GROUP` here) of every met cond, then every expired
one, on each `processIsOngoingActivity`. Here the login does it for each opening record after its
refresh, and the first calendar for the records it did not just open; the quest accepts and every
other type stay done.

Not run, logged and left to their plans: the game time and business-info group types and every
kind's own `OPEN_*`/`CLOSE_*` type that no kind wires (each kind stands in for its own, see the
kinds above). `MODIFY_ACTIVITY_COND_DEFAULT`, the scene point, world scene, bundle unregister,
giving, scene tag list, banner and transfer point types run since "More base execs" below.

`OPEN_REGION_SEARCH` and `CLOSE_REGION_SEARCH` (the play id at 0) run on every activity, as
official `BaseActivity::execAction`: `region_search.rs` asks `OpenRegionSearch { uid, play_id,
activity_id, schedule_id, replaces }` (the record's schedule, official's `RegionSearchSource`; the
activity names the reward limit type; `replaces` under "Region search plays") or
`CloseRegionSearch { uid, play_id }`, which the game seam runs as 069's `change` on the asking
player (FEA-173).

`OPEN_MP_PLAY` and `CLOSE_MP_PLAY` (the mp play id at 0) run on every activity too, official
`execAction`'s `openMpPlay` and `closeMpPlay`: `cond_exec.rs` asks `ToggleMpPlay { uid, play_id,
change }` (`mp_play.rs`, `MpPlayChange::{Open, Close}`), which the game seam runs on 071's mp
play records and their groups and only logs when refused (FEA-380). In 7.2 only Crucible 5001's
cond 500102 carries them, on mp play 1.

#### Sales and the notify mail (`sale.rs`, `cond_exec.rs`)

```rust
pub(crate) enum CondAction {
    // ... the types above, and:
    ActivateSale(u32),   // ACTIVATE_SALE: params[0], a NewActivitySaleExcelConfigData id
    DeactivateSale(u32), // DEACTIVATE_SALE
    SendMail(u32),       // SEND_MAIL: params[0], a MailExcelConfigData id
    SetScoreLimit(u32),  // SET_SCORE_LIMIT: params[0], a score limit row ("Score")
}
```

- **Sale set.** `ActivityRecord::activated_sales: BTreeSet<u32>` (official
  `activated_activity_sale_set_`), saved as `ActivityRecordBin` field 18, starting empty on each
  new schedule's fresh record (official `clear`). `ACTIVATE_SALE` inserts the id and
  `DEACTIVATE_SALE` removes it, each then sending `ActivitySaleChangeNotify { sale_id, is_close }`
  (false, true), whether or not the set changed, as official. A sale id the pack's
  `NewActivitySaleExcelConfigData` (017's `ActivityTables::sales`) lacks is logged at `warn!` and
  changes nothing. A saved id the pack lost is kept and has no effect.
- **Where the set is shown.** `ActivityCondStateChangeNotify.activated_sale_id_list` is the
  record's set after the change's execs ran (official `notifyCondIdLists` follows
  `internalUpdateAllConds`); `GetActivityInfoRsp.activated_sale_id_list` is the union of the sets
  of every requested record that is opening (official `onGetActivityInfoReq`).
- **Weapon upgrade.** Official `getActivitySaleWeaponUpgradeRatio`: over every opening record,
  each activated `WEAPON_UPGRADE` sale naming the weapon's item id, the largest ratio; a largest
  ratio of 1 or below is no sale. `sale::weapon_upgrade_ratio(&World, Entity, ItemId) -> f32`
  answers 1.0 for no sale, and the plugin installs it as player-core's `WeaponSaleRatio`
  resource (a fn pointer, absent reads 1.0), the `CondTable` pattern. 055's weapon upgrade
  multiplies each food weapon's and each ore's exp by it, unrounded, before summing, refuses a
  wasted food on the multiplied largest feed, and returns ores for the leftover divided by it, as
  official `getWeaponUpgradeExp`; the Mora cost stays on the plain exp. The operator feature
  switch `isActivitySaleClosed` is not built (no switch closes a sale).
- **Notify mail.** `ActivityRecord::notify_mail_sent: bool` (official `is_notify_mail_sent_`),
  saved as field 19, false on a fresh record. `SEND_MAIL` with the flag set logs at `debug!` and
  does nothing. Otherwise it runs 055's `check_and_record_mail_reward` on the template's
  `rewardId` under `ACTIVITY_CONDITION_MAIL_REWARD` (official
  `addExcelMailAndTryAttachRewardWhenAvailable`'s `checkAndRecordBeforeReward`); a refused or
  unknown reward sends nothing and leaves the flag unset, so the exec's next run tries again, as
  official sets `is_notify_mail_sent_` only on success. A kept one pushes player-core's `SendMail`
  intent with `MailContent::Template { config_id, arguments: [end] }`, `end` being the record's
  end as official `getStrByTime` writes it (`YYYY-MM-DD HH:MM:SS` on the region's zone, types'
  `TimeZone::wall_clock_text`), the template's expiry and normal importance, then sets the flag.
  The game's mail executor attaches the template's `rewardId` items (065).

#### Conds at login and every refresh

Official `processIsOngoingActivity` runs `updateAllConds` on an ongoing record of the same
schedule on every `refreshActivity`, the login's included. `lifecycle::refresh` re-evaluates each
open record whose window did not move as it does a moved one (notify silent at login, sent
otherwise), so a cond that crossed a day or time edge while the player was away changes, and runs
its execs, at the login rather than at the next player event.

Tests: `parse` for each supported type and its refusals, `planned` over a 2016020-shaped row
(meet, expire, unmet, refresh), the 2012011-shaped cond meeting only from day 3 with 4005610
finished, and a harness cond whose meet loads a group and adds a scene tag once, a relog loading
the group again without the tag, and its expiry unloading the group. In-game: FEA-348's checks
and its relog check; the two talk checks need the step's accept conds, quest 4005610 (or 4007813)
finished and, for 2012011, day 3 of the schedule.

Sale, mail and login tests: `parse` of the three types; the harness cond's meet activating a sale
with its `ActivitySaleChangeNotify` and the cond notify listing it, its expiry deactivating it, an
unknown sale changing nothing; `GetActivityInfoRsp` listing the sales of opening requested records
only; `weapon_upgrade_ratio` taking the largest ratio of an opening record's sale for that weapon
and 1.0 otherwise (another weapon, a settled record, a ratio of 1); the mail sent once with the
end text, not again after an expiry and a second meet, nor after a relog, and again on a new
schedule's record; the save round trip of both fields; a DAYS_LESS cond expiring at a login past
its day with no event in between. Player-core: the sale ratio multiplying food weapon and ore exp,
the leftover divided by it, and an upgrade under a registered `WeaponSaleRatio` levelling further
at the same Mora. Resources: the sale rows, an unreadable weapon upgrade param refused at load, and
the real pack's sale 8 (weapon 13419, 1.5). Types: `wall_clock_text` on a zone. In-game: FEA-349's
sale and mail checks.

#### More base execs (`cond_exec.rs`, agent, FEA-391 and FEA-392, build-first sprint)

Read against official 3.4 `BaseActivity::execAction`, `setCondDefaultState`,
`execOperateSceneTagVec`, `tryNotifyBanner` and `onGetActivityInfoReq`. Every one runs on any
activity, as official's base switch.

```rust
pub(crate) enum CondAction {
    // ... the types above, and:
    // NEW_ACTIVIYT_ACTION_REFRESH_GROUP_SUITE
    RefreshSuite { scene: SceneId, group: GroupId, suite: u32 },
    // HIDE_/SHOW_SCENE_POINT
    PointsHidden { scene: SceneId, points: Vec<PointId>, visibility: PointVisibility },
    WorldScene { scene: SceneId, lock: PointLock }, // LOCK_/UNLOCK_PLAYER_WORLD_SCENE
    // UNREGISTER_ (WhenOutOfRange) and UNLOAD_GROUP_BUNDLE (Now)
    UnregisterBundles(Vec<u32>, GroupUnload),
    UnregisterActivityBundles(GroupUnload),        // UNREGISTER_ALL_GROUP_BUNDLE
    ActivateGivings(Vec<u32>),                     // ACTIVE_ITEM_GIVING
    DeactivateGivings(Vec<u32>),                   // DEACTIVE_ITEM_GIVING
    // MODIFY_ACTIVITY_COND_DEFAULT
    CondDefault { cond: ActivityCondId, state: CondActive },
    SceneTags(Vec<(Option<TagOp>, u32)>),          // OPERATE_SCENE_TAG_VEC
    NotifyBanner,                                  // ACTIVITY_BANNER_NOTIFY
    // DISABLE_/ENABLE_TRANSFER_POINT_INTERACTION
    TransferPoint { scene: SceneId, point: PointId, interaction: Interaction },
}

/// Per scene ascending, its adds then its deletes; `None` when a tag has no `SceneTagConfig` row.
pub(crate) fn scene_tag_changes(ops: &[(Option<TagOp>, u32)],
    scene_of: impl Fn(u32) -> Option<SceneId>) -> Option<Vec<(SceneId, u32, TagOp)>>;
```

- `REFRESH_GROUP_SUITE` (official's misspelt `NEW_ACTIVIYT_` name, which 017 reads as is):
  `[group, suite]` on the main world scene, or `[group, suite, scene]`; fewer than two params or
  one that does not read refuses it. The scene must be a world or room scene (official
  `isPlayerScene`), else it is refused here, since the shared quest seam would also take a dungeon
  the player stands in. Then it asks player-quest's `RefreshGroupSuite` intent, which the game
  seam runs as the quest exec's: the player's own world or room, the group loaded when missing
  (official `Scene::findGroup`).
- `HIDE_SCENE_POINT` and `SHOW_SCENE_POINT`: `[scene, point, ...]`, every param a number and at
  least one point, else refused. They run player-core's `set_points_hidden` (official `hidePoint`
  and `unhidePoint` with the notify), one `ScenePointUnlockNotify` per list.
- `LOCK_PLAYER_WORLD_SCENE` and `UNLOCK_PLAYER_WORLD_SCENE`: `[scene]`, player-core's
  `lock_scene` and `unlock_scene` (official `lockPlayerWorldScene` and `unlockPlayerWorldScene`);
  a refused one is logged.
- `UNREGISTER_GROUP_BUNDLE` and `UNLOAD_GROUP_BUNDLE`: a non-empty id list; each bundle 069
  holds (official `isGroupBundleRegistered`) goes through `UnregisterGroupBundle`, `force` false
  for the first and true for the second. `UNREGISTER_ALL_GROUP_BUNDLE`: `[force]`, non-zero
  forcing; `UnregisterActivityBundles { uid, activity_id, schedule_id, force }`, which the game
  seam runs as 069's `unregister_by_activity`, every bundle registered under the record's activity
  and schedule (official `unregisterGroupBundleByActivity`).
- `ACTIVE_ITEM_GIVING` and `DEACTIVE_ITEM_GIVING`: a non-empty list of `GivingExcelConfigData` ids,
  each through player-quest's `giving::activate` (a refusal logged) or `giving::deactivate`
  (official `activeItemGiving` and `deactiveItemGiving`).
- `MODIFY_ACTIVITY_COND_DEFAULT`: `[cond, state]`, the state one of the two names official's
  `enumStrToVal` takes for `NewActivityCondDefaultStateType` (`是` true, `否` false; any other
  refuses). `set_cond_default`: a cond the activity does not list, or a record that is missing,
  changes nothing; a state equal to the current one (the override, else the row's default)
  changes nothing; otherwise the record's `cond_overrides` takes it and the record's conds are
  re-read at once without a notify (official `updateCond`), so the edited cond meets or expires
  inside the exec list that changed it. The pass running the exec reads its cond lists after
  every exec ran and sends the one notify (official `internalUpdateAllConds` diffing after its
  loop). Known deviation: official updates conds one by one, each running its execs before the
  next is read, while here a pass reads every change first and then runs them. A cond whose
  default an earlier cond of the same pass turns off still runs its stale meet execs after the
  nested expire. No 7.2 row hits it: every one targets a lower cond id, read earlier in the pass.
  The override is saved with the record (field 15) and gone
  with the next schedule's fresh record, as official's `cond_state_map_`.
- `OPERATE_SCENE_TAG_VEC`: each param `op:tag[:tag...]`, op 1 adding and 2 deleting; another
  op's tags (`None`) are only looked up, as official files them under their op and its
  `processSceneTag` reads only those two; a param with no tag or a part that does not read refuses
  the list. At run time each tag's `SceneTagConfig` row names its scene;
  one tag without a row refuses the whole list before any change, as official fills its map
  first. Then per scene ascending, its adds and then its deletes, each a `SetSceneTag` intent.
- `ACTIVITY_BANNER_NOTIFY`: official `tryNotifyBanner`, `ActivityBannerNotify { activity_id,
  schedule_id }` unless the record's banner is cleared. Official `checkAndTryNotifyBanner` at
  login sends it again ("Login banner and the rerun kinds").
- Transfer point interaction (FEA-392): `DISABLE_` and `ENABLE_TRANSFER_POINT_INTERACTION`,
  `[point]` on the main world scene or `[point, scene]`. `ActivityRecord::disabled_transfer_points:
  BTreeSet<(SceneId, PointId)>` (official `disable_transfer_point_interaction_set_`), saved as
  `ActivityRecordBin` field 23 (`repeated ScenePointBin`, ascending), empty on each fresh
  record. Disable inserts the pair, enable removes it, each then sending
  `ActivityDisableTransferPointInteractionNotify { scene_point_pair: { key: scene, value: point },
  is_disable }` whether or not the set changed. `ActivityCondStateChangeNotify` lists the
  record's pairs after the change's execs ran, and `GetActivityInfoRsp` the union over the
  requested opening records, both as `disable_transfer_point_interaction_list`, as official
  `notifyCondIdLists` and `onGetActivityInfoReq` do for the sales.
- Not built, logged as unsupported: `LOAD_` and `UNLOAD_SPECIFY_BUSINESSINFO_DYNAMIC_GROUP`
  (official `findDynamicGroupMapByDetailType` keys the block scripts' groups by `business.type`
  and a sub type the Lua loader does not read; 7.2 rows only on Echo shell 5084, a one-off),
  `OPEN_` and `CLOSE_CUSTOM_DUNGEON`, `OPEN_UGC`, `UNLOCK_OFFICIAL_CUSTOM_DUNGEON`, `OPEN_` and
  `CLOSE_MUSIC_GAME_UGC` (the UGC crate keeps no per-player custom dungeon or UGC state to switch;
  UGC 5065 and music game 5072), and `OPEN_MECHANICUS`, `CLOSE_MECHANICUS` and
  `OPEN_MECHANICUS_SEQUENCE` (Lantern Rite 2002, a one-off that never reruns).
- Tests (`cond_exec.rs`): the new rows of `each_run_exec_reads_its_params` and
  `an_exec_the_base_cannot_run_or_read_is_refused`;
  `a_suite_exec_asks_the_seam_to_refresh_the_group`,
  `a_suite_exec_refuses_a_scene_that_is_no_player_scene`,
  `the_bundle_execs_drop_only_held_bundles_and_unload_forces`,
  `the_unregister_all_exec_asks_for_the_records_schedule`,
  `a_cond_default_exec_switches_its_cond_off_and_expires_it`,
  `a_cond_default_exec_in_a_pass_leaves_one_notify_with_the_final_lists`,
  `a_cond_default_exec_on_a_cond_of_another_activity_changes_nothing`,
  `scene_tag_ops_go_per_scene_adds_first_and_a_rowless_tag_stops_them_all`,
  `the_banner_exec_sends_the_banner_until_it_is_cleared`; transfer points
  `a_disabled_transfer_point_is_notified_kept_and_listed_until_enabled`,
  `activity_info_lists_the_disabled_transfer_points_of_the_opening_records_asked_for`, and the
  save round trip; exploration `unregister_by_activity_drops_only_that_schedules_bundles`;
  resources' name test. In-game: FEA-391's and FEA-392's checks.

#### Kind execs from the 7.2 cond rows (agent, b140 triage, build-first sprint)

The 7.2 pack's `NewActivityCondExcelConfigData` meet and expire lists and `NewActivityExec` day
rows name 87 exec types that no arm here read before this change. Seventeen are the base types
above. The rest, by activity, with what happens to each:

| Exec types | Activity (kind) | State |
|---|---|---|
| `OPEN_MIST_TRIAL_DUNGEON_CHALLENGE` | Mist trial 5022, 5054, 5114 (reruns) | built, "Mist trial level execs" below |
| `OPEN_`/`CLOSE_HIDE_AND_SEEK`, `UNLOCK_HIDE_AND_SEEK_MAP` | Hide and seek 5023, 5111 (reruns) | not wired: its kind keeps no open or map state to switch |
| `OPEN_`/`CLOSE_CHANNELLER_SLAB_STAGE`, `OPEN_`/`CLOSE_CHANNELLER_SLAB_LOOP_DUNGEON_STAGE`, `OPEN_CHANNELLER_SLAB_LOOP_DUNGEON` | Channeller slab 2004, 5053 (reruns) | not wired: open days stand in ("Slab detail") |
| `CLOSE_EXPEDITION_CONTENT` | Expedition 5017, 5044 (reruns) | not wired: the client's close time stands in |
| `OPEN_BOUNCE_CONJURING_STAGE`, `CLOSE_BOUNCE_CONJURING_CONTENT` | Bounce conjuring 5032 | not wired: open days stand in |
| `OPEN_CHAR_AMUSEMENT_STAGE` | Char amusement 5099 | not wired: open days stand in |
| `OPEN_EFFIGY_CHALLENGE_V2_STAGE` | Effigy challenge V2 5107 (post-3.4 name) | not wired: open days stand in |
| `OPEN_FUNGUS_FIGHTER_FUNGUS_CAMP`, `_PLOT`, `_TRAINING` | Fungus fighter 2017 | not wired: unlock days stand in |
| `OPEN_IRODORI_FLOWER_STAGE`, `OPEN_IRODORI_POETRY_STAGE` | Irodori 2012 | not wired: open days stand in |
| `OPEN_TREASURE_SEELIE_REGION` | Treasure seelie 5091 | not wired: open days stand in |
| `OPEN_VINTAGE_CAMP_STAGE`, `OPEN_VINTAGE_PRESENT_STAGE` | Vintage 2016 | not wired: open days stand in |
| `OPEN_SUMMER_TIME_STAGE`, `CLOSE_SUMMER_TIME_CONTENT`, `CLOSE_SEA_MIST` | Summer time 2005 | not wired |
| `LANV2_OPEN_SALVAGE_STAGE`, `LANV2_OPEN_FIREWORKS_STAGE`, `LANV2_OPEN_PROJECTION_STAGE`, `LANV2_CLOSE_PROJECTION_CONTENT`, `OPEN_MINI_ELDRITCH` | Lantern Rite 2010 (post-3.4 names but `OPEN_MINI_ELDRITCH`) | not wired: open days stand in |
| `ACTIVATE_BLESSING`, `CLOSE_BLESSING_CONTENT` | Blessing 5016 | not wired: no kind |
| `OPEN_SUMO_STAGE` | Sumo 5040, 5076, 5094 (reruns) | built, "Login banner and the rerun kinds" below |
| `OPEN_PHOTO_POS_ID`, `CLOSE_PHOTO_POS_ID` | Photo 5068, 5108 (reruns) | built, "Login banner and the rerun kinds" below |
| `UNLOCK_MUSIC_BY_MUSIC_GAME_ACTIVITY` | Music game 5050, 5072 (reruns) | built, "Login banner and the rerun kinds" below |
| `OPEN_DRAGON_SPINE_PHASE`, `CLOSE_DRAGON_SPINE_CONTENT` | Dragonspine 3001 | one-off, never reruns: skipped |
| `OPEN_BLITZ_RUSH_STAGE`, `OPEN_BLITZ_RUSH_DUNGEON`, `CLOSE_BLITZ_RUSH_CONTENT` | Blitz rush 2006 | one-off: skipped |
| `BRICK_OPEN_STAGE`, `_DUNGEON`, `_WORLD` | Brick breaker 2018 | one-off: skipped |
| `SEA_LAMP_OPEN_PHASE`, `SEA_LAMP_CLOSE` | Lantern Rite 2002 | one-off: skipped |
| `OPEN_SEA_LAMP_V3_RACE_LEVEL` | Lantern Rite 2019 | one-off: skipped |
| `OPEN_MICHIAE_STAGE` | Michiae matsuri 2011 | one-off: skipped |
| `OPEN_SUMMER_V2_BOAT_STAGE`, `OPEN_SUMMER_V2_DUNGEON_STAGE` | Summer time 2014 | one-off: skipped |
| `OPEN_HACHI_STAGE` | Hachi 5051 | one-off: skipped |
| `OPEN_INSTABLE_SPRAY_STAGE` | Instable spray 5087 | one-off: skipped |
| `OPEN_ISLAND_PARTY_STAGE` | Island party 5083 | one-off: skipped |
| `OPEN_MUQADAS_POTION_LEVEL` | Muqadas potion 5090 | one-off: skipped |
| `OPEN_POTION_STAGE` | Potion 5058 | one-off: skipped |
| `OPEN_ROCK_BOARD_EXPLORE_STAGE` | Rock board explore 5096 | one-off: skipped |
| `TEAM_CHAIN_OPEN_STAGE` | Team chain 5116 | one-off: skipped |
| `OPEN_WIND_FIELD_STAGE` | Wind field 5095 | one-off: skipped |
| `DUEL_HEART_OPEN_LEVEL` | Duel heart 5117 | one-off: skipped |
| `CLOSE_PLANT_FLOWER_CONTENT` | Plant flower 5047 | one-off: skipped |
| `CLOSE_TANUKI_TRAVEL` | Tanuki travel 5055 | one-off: skipped |

Every other type here stays an unsupported exec (one `debug!` per type) until its kind reads it.

#### Mist trial level execs (`mist_trial.rs`, agent, FEA-250, build-first sprint)

Read against official 3.4 `MistTrialActivity::execAction`, `openLevel` and `isTrialLevelOpen`.

```rust
// cond_exec.rs
CondAction::OpenMistTrialLevels(Vec<u32>), // ActivityMistTrialLevelDataExcelConfigData ids
// mist_trial.rs
/// Each `openLevel`, then the info; a level not of the schedule stops the list there, unsent.
pub(crate) fn open_levels(world: &mut World, player: Entity, activity: ActivityId, levels: &[u32]);
message MistTrialDetailBin { ..; repeated uint32 opened_levels = 2; } // ascending
```

- Parse: the params as official's `strToNum` loop reads them, one that does not read skipped, none
  at all refused (`readable`).
- `open_levels`: each level row must be of the record's schedule (official's `level_data_map_`),
  else a `warn!` and the list stops there with no info, keeping the levels opened before it, as
  official returns -1 mid-loop. An open level stays open; the rest join `opened_levels`. Then the
  info goes out (official `notifyClientData`). The level watchers official adds at `openLevel`
  are the activity's own list in 7.2, which the base registers already.
- Openness (`is_open`): when a cond of the activity carries the exec in its meet or expire list,
  a level is open only once its exec ran (`opened_levels`); otherwise the row's `openDay` stands
  in as before. The 7.2 pack's rows carry the exec for 5022, 5054 and 5114; 5167 has none.
  Start, settle and detail all read it.
- Login catch-up (`on_login`): a record whose level conds were met before the exec ran (a save
  from before it was built) opens the levels of its met conds' execs through `met_actions`, as
  coin collect and aster do, with the same stop at a foreign level, and no info of its own.
- Tests: `a_level_opens_by_its_exec_where_the_activity_has_one_else_from_its_day`,
  `only_a_cond_carrying_the_level_exec_makes_the_levels_wait_for_it`,
  `the_level_exec_opens_the_schedules_levels_and_stops_at_a_foreign_one`,
  `a_record_whose_level_conds_met_before_their_exec_ran_opens_them_on_login`, and the parse rows.
  In-game: FEA-250's.

### Watchers

At open, every id in the activity's `watcherId` list whose `NewActivityWatcherConfigData` row is
not `isDisuse` is added through `player_watcher::add` as `WatcherId::new(WatcherKind::Activity,
id)` (rows of the other watcher tables with their own kind); at settle or drop it is removed. An
`ActivityIndex` resource built at `init_world` maps watcher id to activity id, dungeon id to
activity id and activity id to score reward rows.

- `WatcherProgressed` whose `watcher_id` has one of this crate's kinds and an indexed id of an
  `Open` record sends `ActivityUpdateWatcherNotify` (the wire carries `watcher_id.id`). An id
  with no `NewActivityWatcherConfigData` row is ignored, as official
  `PlayerActivityComp::onWatcherProgressUpdate`, and no list or notify ever carries one.
  A watcher's first finish (official `onWatcherProgressUpdate`) joins `finished_watchers`, is
  deleted from 061 (`player_watcher::delete`, no change notify), updates the conds, is claimed
  at once when its row is `isAutoGrant` (the checks and grant below, without their notify and
  cond update, as official `takeWatcherReward`), and only then sends its one notify. A finished
  or taken watcher is never added again (official `tryRegisterWatcher`).
- `ActivityTakeWatcherRewardReq { activity_id, watcher_id }` checks, in order: record `Open`
  and `begin <= now < end` (`ActivityRecord::is_opening`, `ACTIVITY_CLOSE`), watcher belongs to
  it (`ACTIVITY_CLOSE`), finished (`ACTIVITY_WATCHER_REWARD_NOT_FINISHED`), not taken
  (`ACTIVITY_WATCHER_REWARD_TAKEN`). Then the strict bag check of `reward::items(rewardID)`
  under `ActionReason::limited(ACTIVITY_WATCHER, limit)`, the limit the activity type's reward
  limit type as for score rewards (official `checkGrantReward`, its retcode answered and nothing
  taken), `grant` under the same reason, insert into `taken_watchers`, `update_conds`, respond. No
  `ActivityUpdateWatcherNotify`, as official: the 7.2 client's reply handler marks the watcher
  taken itself (Progress 11-28).
- `ActivityTakeWatcherRewardBatchReq { activity_id, watcher_id_list }` (official
  `onActivityTakeWatcherRewardBatchReq`): a closed record is `ACTIVITY_CLOSE`; otherwise each id
  is claimed as above under `ActionReason::ACTIVITY_WATCHER_BATCH`, a refused one is skipped, and
  the response lists the taken ids and the granted items merged (materials summed by id, as
  `getMergedItemParamVec`). An empty id list answers `FAIL`.

Watcher progress is 061's saved state; this crate saves only which rewards were taken.

### Score

```rust
/// Official `addScoreWithLimit`: nothing past the limit, 0 before one is set; returns the add.
pub fn add_score(world: &mut World, player: Entity, activity: ActivityId, amount: u32) -> u32;
/// Official `SET_SCORE_LIMIT`: the limit row's value; an unknown row changes nothing.
pub(crate) fn set_score_limit(world: &mut World, player: Entity, activity: ActivityId, row: u32);
/// Our GM `activity score`: `add_score` on an opening record, answering what it added.
pub fn add_score_by_gm(world: &mut World, player: Entity, activity: ActivityId, amount: u32)
    -> Result<u32, Retcode>;
/// Official GM `SETSCORELIMIT` (`setScoreLimitByGm`): the raw limit on an opening record.
pub fn set_score_limit_by_gm(world: &mut World, player: Entity, activity: ActivityId, limit: u32)
    -> Result<(), Retcode>;
pub(crate) fn claimable_score_rewards<'a>(rows: &'a [ScoreRewardRow], record: &ActivityRecord)
    -> impl Iterator<Item = &'a ScoreRewardRow>;
```

`ActivityTakeScoreRewardReq` grants one row (`score <= record.score`, not taken);
`ActivityTakeAllScoreRewardReq` grants every claimable row in id order and answers every row
taken so far in claim order (official `taken_score_reward_vec_`), as official
`getTakenScoreRewardVec` does; an activity without score rows `FAIL`. Both run the bag check
(official `checkGrantRewards`, an unknown reward `FAIL`) over every row's items first and answer
its code, paying and marking nothing; a paid claim resends the info (official
`notifyClientData`). Grants use `ActionReason::limited(ACTIVITY_SCORE, limit)`, the limit the
activity type's reward limit type (official `getRewardItemLimitType` in `takeScoreReward` and
`takeAllScoreRewards`: `NewActivityItemLimitExcelConfig`'s `reward_item_limit_type`, `NONE` for
a type without a row), so a reward past twice its cap answers `ITEM_EXCEED_OUTPUT_LIMIT` (055).
The rows are server-only: the pack's optional `Server/NewActivityItemLimit` (`activityType`,
`rewardItemLimitType`, with official's `dropItemLimitType` and `avatarLimitType` unread), seeded
with official 3.4's 89 rows since pack format 2.23 (079 "Activity schedules and conditions").
Errors: closed or outside the window (`is_opening`)
`ACTIVITY_CLOSE`, taken `REWARD_HAS_TAKEN`, score short `FAIL` (agent; no specific code exists
in retcode.proto).

The limit (official `score_limit_`) is 0 until a cond's `SET_SCORE_LIMIT` exec sets it to its
row's `limit_value`, and the info carries it. `add_score` adds at most the room left, reports
`ACTIVITY_SCORE_EXCEED_VALUE` (061) with what it added and resends the info (Progress
11-27 22:13).

### Activity kinds

A kind is a plain value of function pointers, like `Plugin` (020), not a trait (agent).

```rust
#[derive(Clone, Copy)]
pub struct ActivityKind {
    pub activity_type: NewActivityType,
    pub on_start: fn(&mut World, Entity, ActivityId),
    pub on_settle: fn(&mut World, Entity, ActivityId),
    /// Official `onLogin` of an opening record, after the login's refresh.
    pub on_login: fn(&mut World, Entity, ActivityId),
    /// Official `onContentClosed`: `commonCloseContent` closed the record, before its info goes out.
    pub on_content_closed: fn(&mut World, Entity, ActivityId),
    /// Official `onDailyRefresh` of an opening record, after the day's refresh.
    pub on_daily_refresh: fn(&mut World, Entity, ActivityId),
    pub cond: fn(&World, Entity, ActivityId, &ActivityCondItem) -> Option<bool>,
    pub on_play: fn(&mut World, Entity, ActivityId, &PlaySettle),
    pub detail: fn(&World, Entity, ActivityId) -> Option<activity_info::Detail>,
    /// The snapshot kind of the avatars this kind lends; released by the base at settle and drop.
    pub lends: Option<SnapshotKind>,
}

impl ActivityKind {
    /// No-op hooks: base behaviour only.
    pub const fn base(activity_type: NewActivityType) -> Self;
}

/// Designed kinds of this crate; a plan that designs one adds its module and its entry here.
pub(crate) const KINDS: &[ActivityKind] = &[crate::expedition::KIND];

/// Kinds a server builder registered, inserted into every world as 030's process resource.
#[derive(Resource, Clone, Debug, Default)]
pub struct ActivityKinds(Arc<BTreeMap<NewActivityType, ActivityKind>>);
/// A registered kind first, then `KINDS`, else `ActivityKind::base`.
pub(crate) fn kind_of(world: &World, activity_type: NewActivityType) -> ActivityKind;
```

A compose-your-own server adds a kind without forking this crate through the game builder:

```rust
// src/open-shen-game builder.rs (022), behind the feature-activity Cargo feature
impl GameBuilder {
    pub fn activity_kind(mut self, kind: feature_activity::ActivityKind) -> Self;
}
// BuildError::DuplicateActivityKind(NewActivityType): the type is in KINDS or registered twice.
```

`build` collects the registered kinds into `ActivityKinds`. A kind owns `ActivityRecord.detail`;
a kind of this crate keeps its message in this crate's `save.proto`, a registered kind in its own
crate, and the base never reads the bytes. A registered kind's requests are handled by its own
plugin; the stubs below are fallbacks, so a request some plugin handles never reaches its stub.
`ActivityKind` is part of the plugin interface and is versioned with it (022).

### Lent avatars

An activity that lends avatars (the official rogue, mist trial and team chain activities) does it
in its kind's hooks: it takes a frozen copy of each formal avatar with 056's
`mirror::snapshot(world, player, source, kind.lends)` and fields the mirrors as the scene's team
with 057's `team::specified::set_scene_team`, as official mist trial and team chain hand them to
the dungeon's enter list and the rogue calls `setSceneTeamAndAddToScene`, so the player's own
teams are untouched and the next scene entry replaces that team. When the record settles or is
dropped and `lends` is set, the base calls `mirror::remove_kind(world, player, kind)`, which
takes the mirrors off the team, so no lent avatar outlives its activity; there is no team
override to pop, as official 3.4 keeps none. A
kind whose mirrors must outlive settle (official `isMirrorAvatarOrSnapshotNeedToKeep`, team chain
mirrors while their dungeon runs) leaves `lends` empty and releases them itself. `base` has no
lent avatars.

### World halves

```rust
#[derive(Clone, Debug, PartialEq)]
pub struct PlaySettle {
    pub source: PlaySource,
    pub outcome: PlayOutcome,
    pub score: u32,
    pub elapsed: Duration,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaySource { Gallery(u32), Dungeon(DungeonId), MultistagePlay(u32) }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayOutcome { Success, Fail, Abort }

/// Called by the seam after world-play or world-dungeon settles.
pub fn on_play_settled(world: &mut World, player: Entity, settle: &PlaySettle);

#[derive(Clone, Debug)]
pub struct StartGallery { pub uid: Uid, pub gallery_id: u32 }   // Intent, executed by the seam
```

`on_play_settled` finds the activity through `ActivityIndex` (dungeons from `dungeonIdList`;
galleries and multistage plays through the kind, since no 7.2 activity table names them), calls
that kind's `on_play`, and emits `ActivityPlaySettled { uid, activity_id, outcome, score }`. A
settle no open activity owns is dropped at `trace!`. Going into a world-side play is always an
intent: `StartGallery` here, `EnterDungeon` from player-core. Nothing in the base pushes either;
kinds do.

### Operation activities (`op.rs`, `sign_in.rs`)

Sign-in, bonus activities, op activities (`OpActivityExcelConfigData`, double drops) and login
rewards have client tables; their schedules were official database tables (079). Sign-in and op
activity schedules come from two optional pack overlay tables (018), seeded empty, which the game
reads itself, as each official gameserver loaded `t_sign_in_schedule_config` and
`t_op_activity_schedule_config` (agent). They are no multi calendar kind, so no operator entry
overrides them (Open questions).

```json
// Server/SignInSchedule.json, key scheduleId; configId is the SignInPeriodExcelConfigData row
{ "scheduleId": 1001001, "configId": 1001,
  "beginTime": "2026-01-01T00:00:00Z", "endTime": "2026-02-01T00:00:00Z" }
// Server/OpActivitySchedule.json, key scheduleId; activityId is the opActivityId
{ "scheduleId": 201001, "activityId": 201,
  "beginTime": "2026-01-01T00:00:00Z", "endTime": "2026-02-01T00:00:00Z" }
// Server/BonusActivitySchedule.json, key bonusActivityId, a BonusActivityExcelConfigData id
{ "bonusActivityId": 50001,
  "beginTime": "2026-01-01T00:00:00Z", "endTime": "2026-02-01T00:00:00Z" }
```

```rust
// open-shen-resources excel/op_activity.rs, ActivityTables::op
pub struct OpActivityTables {
    pub sign_in_schedules: Table<SignInScheduleRow>,
    pub op_activity_schedules: Table<ActivityScheduleRow>, // activityId is the opActivityId
    pub sign_in_conds: Table<SignInCondRow>,      // SignInCondExcelConfigData
    pub sign_in_days: MultiTable<SignInDayRow>,   // SignInDayExcelConfigData by ConfigId
    pub op_activities: Table<OpActivityRow>,      // OpActivityExcelConfigData, bonusValue
    pub bonus_activity_schedules: Table<BonusActivityScheduleRow>, // read behind the switch
    pub bonus_activities: Table<BonusActivityRow>, // BonusActivityExcelConfigData, condList
}
// feature-activity bonus.rs: official BonusActivityRecord, saved
pub(crate) enum BonusState { Unstarted = 1, Unfinished = 2, Unrewarded = 3, Rewarded = 4 }
#[derive(Component)] pub(crate) struct BonusActivities(BTreeMap<u32, BonusState>);
pub(crate) fn refresh(world: &mut World, player: Entity) -> bool;
// the tags, then the rewarded ids
pub(crate) fn bonus_tags(world: &World, player: Entity) -> (Vec<OpActivityTagBriefInfo>, Vec<u32>);
// feature-activity sign_in.rs: official SignInRecord, by schedule id
pub(crate) struct SignInRecord { sign_in_count: u32, last_sign_in: UnixMillis, reward_days: Vec<u32> }
#[derive(Component)] pub(crate) struct SignIns(BTreeMap<u32, SignInRecord>);
pub(crate) fn refresh_and_notify(world: &mut World, player: Entity);   // checkRefreshScheduleAndTryNotify
// feature-activity op.rs: official OpActivityRecord, by schedule id
pub(crate) struct OpActivityRecord { use_bonus_count: u32, last_refresh: UnixMillis, bonus_drops: u32 }
#[derive(Component)] pub(crate) struct OpActivities(BTreeMap<u32, OpActivityRecord>);
pub enum OpBonusSource { Dungeon(DungeonId), Blossom(u32) }
pub struct OpBonus { pub schedule_id: u32, pub drop_count: u32 }
pub fn pick_op_bonus(world: &mut World, player: Entity, source: OpBonusSource)
    -> Result<OpBonus, Retcode>;                                       // tryGetMaxDropCountIn*
pub fn over_double_limit(world: &World, player: Entity, bonus: OpBonus) -> bool; // checkDropBonus 698
pub fn use_op_bonus(world: &mut World, player: Entity, bonus: OpBonus); // addUseBonusCount, recordDropBonus
```

Rules (official 3.4, agent reading):

- Load (official `load`, `rewriteDb*Config` and `checkDb*Config`): a schedule id given twice
  (reported as a duplicate) or an end not after its begin fails the pack load on any row. Rows
  whose end has passed at load (the system clock, so a later admin offset brings none back) are
  then dropped, and only the rest are checked: a sign-in `configId` with no
  `SignInCondExcelConfigData` row, an op `activityId` with no `OpActivityExcelConfigData` row, or
  two op schedules of one activity whose windows overlap fail the load.
- Open means `begin <= now < end` (official `findActive*Schedules`), on the world's wall clock.
- Sign-in records (official `PlayerSignInComp`, agent reading): `checkRefreshSchedule` drops the
  record of a schedule no longer open and adds an empty one for each open schedule, conds
  unchecked, then auto signs in every record. It runs at login (no notify; the burst sends the
  tags), at the daily refresh, before a claim and on the 60 s timer; the last three send
  `OpActivityStateNotify` when anything changed. A level up, a quest or parent quest finish, an
  avatar level up and a new avatar run the auto sign-in and the bonus activity check (official
  `checkIsAnyOpActivityCanOpenAndNotify`) and notify on a change.
- Auto sign-in (official `tryAutoSignIn`): nothing when no reset lies between the last sign-in
  and now (official `isSameDay` with the time offset; here player-core's `DailyRules`, one way as
  everywhere else in the repository, `boundaries_crossed(last, now) == 0`, q270); else the next
  day count
  needs its `SignInDayExcelConfigData` row and the conds; then the count grows by one and the
  last sign-in is now. A new record (last sign-in 0) signs at once.
- `OpActivityStateNotify` (20380) in the login burst at rank 2700, sent even when empty: one tag
  `{config_id, op_activity_type: 1, has_reward}` per record whose schedule row exists and whose
  conds hold, `has_reward` while fewer days are claimed than signed, then one bonus activity tag
  `{config_id: id, op_activity_type: 2, has_reward}` per unfinished or unrewarded bonus
  activity, and the rewarded ones in `finished_bonus_activity_id_list`.
- Bonus activities (`bonus.rs`, official `BonusActivityRecord` and `checkAndAddNewBonusActivity`,
  `checkAndOpenBonusActivity`, `checkRevertBonusActivity`): each `BonusActivityExcelConfigData`
  row gets a saved record (`feature-activity/bonus-activities`, official `BonusActivityState`:
  unstarted, unfinished, unrewarded, rewarded). An unstarted record whose conds hold (the sign-in
  cond rules above) becomes unfinished and adds the row itself as its watcher (player-watcher kind
  `BonusActivity`, keyed by the row id with its `triggerConfig` and `progress`, as official
  `rewriteBonusActivityConfig` registers it); an unfinished one whose conds stop holding goes back
  to unstarted and deletes the watcher. Each check re-adds every unfinished record's watcher, so
  a relog brings back its saved progress. Official opens a row only when `addWatcher` succeeds,
  which fails only for a config its watcher factory cannot build; player-watcher takes every
  config. The checks run at login (no notify; the burst sends the tags) and on the events above,
  which resend the tags on a change. A finished watcher (official `onWatcherProgressUpdate`)
  makes its record unrewarded, sends `BonusActivityUpdateNotify` (21856) with it, resends the
  tags and deletes the watcher; a finish for a record not unfinished only deletes the watcher.
  The tags list unfinished and unrewarded records (`has_reward` on unrewarded), and
  `finished_bonus_activity_id_list` the rewarded ones. `BonusActivityInfoReq` and
  `GetBonusActivityRewardReq` (official `PlayerHandler`) first run the revert check alone and
  resend the tags on a change; the info lists every record with its state; the claim answers
  `FAIL` without a record, `BONUS_ACTIVITY_NOT_UNREWARDED` (1509) unless unrewarded,
  `NOT_FOUND_CONFIG` without the row, the bag check's code, else marks it rewarded, adds the
  row's `rewardItemList` under `BONUS_ACTIVITY_REWARD` and limit type 43, resends the tags and
  answers the record. The 7.2 client sends them on 27856 and 4668. Official 3.4 gives bonus
  activities no window
  and its 60 s timer checks none; `[game.activity] bonus_activity_windows`, off by default as
  stricter than official, also requires an open `Server/BonusActivitySchedule.json` row (018) and
  re-checks on the timer. The rows load as the op activity schedules less the overlap check,
  except that a window ending at its begin loads as empty and a row whose id has no excel row
  (the stripped 7.2 table) is dropped with a warning.
- `SignInInfoReq` (official `getCurOrNextSignInInfo`, records as they stand): with any record,
  each whose conds hold (official `scheduleRecordToClient`: the record's count, last sign-in in
  seconds and claimed days, the window, the days, `is_cond_satisfied`); with none, every schedule
  open at the next begin or end after now, conds unchecked, `is_cond_satisfied` false
  (`scheduleConfigToClient`). Each lists one `SignInData` per day row of the config in
  `DayCount` order with its non-empty rewards.
- `GetSignInRewardReq` (official `doGetSignInReward`, after `checkRefreshScheduleAndTryNotify`),
  in order: no record `SIGN_IN_RECORD_NOT_FOUND` (1506); no schedule or no day row of the
  config `NOT_FOUND_CONFIG` (5); a day past the count signed `FAIL`; a claimed day
  `SIGN_IN_REWARDED` (1510); the bag check's code (`check_grant`). Conds are not checked, as
  official. Then the day is recorded, the rewards granted under `SIGN_IN_REWARD`, and the tags
  sent once every signed day is claimed; the response carries the record's `SignInInfo`.
- Conds (official `isOpenCondSatisfied`): `SIGN_IN_COND_PLAYER_LEVEL` holds at player level >=
  param 1; padding entries are dropped at load and a typed entry without params is unmet (and
  fails the whole list, official "cond.param_list is empty"); any other 3.4 type (quest, parent
  quest, avatar level, avatar count; no 7.2 row uses one) is unmet. Every 7.2 row has one typed
  entry, so official's cond combination (`evaluateLogicComb`) is not read.
- Op activity records (official `PlayerOpActivityComp::checkRefreshScheduleAndBonusCount`): the
  record of a schedule no longer open goes, each open schedule whose activity has an
  `OpActivityExcelConfigData` row gets one, and a record with a reset between its last refresh
  and now has its spent count and extra rolls zeroed. It runs at login, the daily refresh, on the 60 s timer and before a
  bonus pick; the timer, the pick and the daily refresh send `OpActivityDataNotify` on a change,
  a level up always (official `notifyAllData`). Official's `onDailyRefresh` sends it always; here
  player-core's refresh at spawn is handled after `on_login` has refreshed, and the burst (or,
  for a new player, the burst after born) already carries it, so a refresh with nothing to change
  sends nothing. A live reset always changes an open record, so only an empty list is not resent.
- `OpActivityDataNotify` (1348) in the login burst at rank 4900, sent even when empty: one
  `OpActivityInfo` per record (activity id, schedule id, begin, end) with
  `bonus_info.left_bonus_count` the activity's `bonusValue` less today's spent count, 0 at most.
- Double drops (official `tryGetMaxDropCountInDungeon` and `tryGetMaxDropCountInBlossom`), for
  the game seam's reward statue and blossom chest claims at `OP_ACTIVITY` cost after their cost
  check: the bonuses covering the dungeon (`SOURCE_TYPE_DUNGEON`) or the chest's refresh id
  (`SOURCE_TYPE_BLOSSOM`), none `FAIL`; over the records with bonus left today, each covering
  bonus in the activity's `bonusList` (a dungeon one only at player level >= `openLevel`) with
  the highest `bonusRatio`, the earliest schedule end on a tie. Its ratio is the claim's drop
  rolls; with none, `OP_ACTIVITY_BONUS_NOT_FOUND` (9301) if any record had bonus left, else
  `OP_ACTIVITY_NOT_OPEN`. After the grant and its item notifies the seam spends it
  (`addUseBonusCount`), and `OpActivityUpdateNotify` (4670) carries that schedule's info, not
  sent when the schedule or activity row is gone (official `notifyScheduleUpdate`). 7.2's
  `SOURCE_TYPE_RELIQUARY_DUNGEON` rows (artifact domains), absent from 3.4, go into the dungeon
  map like `SOURCE_TYPE_DUNGEON` ones, open level included, as the 7.2 client's dungeon pick
  takes both.
- Daily double limit (official `PlayerItemComp::checkDropBonus` with `buildDropBonusParam`, source
  op activity, config the schedule's activity): the extra rolls taken today by the activity's
  records (`bonus_drops`, official `SingleBonusRecord.bonus_count` per activity, kept here per
  schedule and summed) plus this claim's ratio less one; past twice the day cap
  (`LIMIT_CONST_VALUE_DAY_BONUS_COUNT`, 3 in official 3.4 data, a constant here since the pack has
  no `ItemLimitConstValueData`, 079 "Item output limits") or twice the activity's `bonusValue`, the claim answers 698
  internally: it still pays, rolls once and spends no bonus (official `if (is_use_bonus && ret !=
  698)`). Both official forbid switches (`BONUS_OUTPUT_SWITCH_ONE` and `_TWO`) are on in 3.4 data
  and are not modelled; between the cap and twice the cap official only raises an alarm. With the
  7.2 rows (every ratio 2, every `bonusValue` 3) it never triggers. A claim with a single roll
  skips it.
- Without feature-activity the seam answers an `OP_ACTIVITY` claim `FAIL` for a dungeon or refresh
  id no bonus row covers and `OP_ACTIVITY_NOT_OPEN` otherwise, as before this change.
- The refresh timer: one 60 s wall timer per player from its first login in the world (official
  `refresh_op_activity_timer_` and `op_activity_timer`, both 60 s), so a window edge reaches an
  online player within a minute.
- `BonusActivityInfoReq` lists every bonus record with its state; `GetBonusActivityRewardReq`
  claims an unrewarded record (`src/bonus.rs`, Bonus activities above).
- `GetOpActivityInfoReq` (base command 1927, no 7.2 cmd id) answers the data notify's list
  without a refresh first, as official `getCurOpActivityInfo`.
- Not built: login reward mails,
  official's item limit on sign-in rewards (`ITEM_LIMIT_SIGN_IN`; player-core has no item limit
  for it), the cond events beyond a level up, and the GM's `clearUseBonusCountByGm`.
- Departure from official: official `isSameDay` is symmetric, so a clock moved back across a
  reset signs a day and refills the bonuses again; here neither happens until the clock passes
  the last sign-in's or refresh's reset day. Only an admin clock move (`time shift`, then `time
  reset`) or a host clock step tells the two apart.
- Client recovery: the 7.2 `SignInInfo` carries `is_cond_satisfied` at 13, and the 7.2
  client's `SignInInfoRsp` handler keeps only the infos with it set; its bool at 3 stays
  unmapped. The 7.2 `OpActivityInfo` has a `repeated uint32` at 4 with no 3.4 counterpart, which
  the client copies into its bonus activity model next to the left count; left empty, since the
  double drop claim does not read it. Static analysis of the 7.2 client: the model's list is read
  in one place, the row builder of the operation bonus artifact domain page (0x14BE58690), which
  takes each bonus dungeon's first entry point and, with that point still locked, shows a second
  marker when the point is in the list (scene point ids; with the point unlocked or not listed,
  the list changes nothing). The claim paths read only the activity id and left count off the
  model, and the bonus rows from `OpActivityBonusExcelConfigData`: the dungeon pick (0x14A753FF0,
  `SOURCE_TYPE_DUNGEON` and `SOURCE_TYPE_RELIQUARY_DUNGEON` rows listing the dungeon) and the
  blossom pick (0x14A7545B0, `SOURCE_TYPE_BLOSSOM` rows), each taking the highest ratio among
  records with bonus left; the event pages read the left count, end time and change flag. The 7.2
  `SignInDayExcelConfigData` has no rows for configs 10014 to 10019, so their infos carry no
  days; official also caps the days at `SignInCondExcelConfigData`'s total day count, a
  scrambled 7.2 key (`JCDDGMCHOIN`, 7 on every row) that is not read.

### Undesigned activity requests (`stubs.rs`)

Every request of the base schema's `cmd_activity.proto` (285 `*Req` messages) that no designed
handler covers (this plan's handlers above, and those of any plan that designs a kind) gets a stub
(agent):

```rust
/// One row per stubbed request: its response is built default with `retcode` set.
macro_rules! activity_stubs {
    ($($req:ty => $rsp:ty),* $(,)?) => { /* r.on_request_fallback per pair */ }
}
pub(crate) fn register_stubs(r: &mut Registrar);
```

Stubs register through `Registrar::on_request_fallback` (asked of 020): a fallback answers a
message only when no plugin registered a handler for it, so a kind registered through the builder
needs no change here.

- The answer is the matching `*Rsp` with every field default and `retcode = ACTIVITY_CLOSE`, so a
  button shows the client's "activity closed" toast instead of waiting. A request whose response
  has no `retcode` field gets the default response.
- The pair list is written by a task from the base schema (request name to the response of the
  same stem) and checked by a test against `cmd_activity.proto`; a later plan that designs a kind
  of this crate removes its rows from the list in the same change.
- Stubs log the request name once per process at `debug!`.

### Schedule reads and push tips (`calendar.rs`, `push_tips.rs`)

For 053's activity bindings (human, 2026-11-21: every `ScriptLib` function, building what each
needs). Both are base behaviour, so 062's no-per-activity-logic scope is untouched.

```rust
impl ActivityCalendar {
    /// The entry of `schedule`, open, ended or still to come.
    pub fn schedule(&self, schedule: ActivityScheduleId) -> Option<&ActivityEntry>;
    /// Past its end; a schedule the calendar lacks has ended once a calendar arrived.
    pub fn schedule_ended(&self, schedule: ActivityScheduleId, now: UnixMillis) -> bool;
}
/// Reset days since the schedule's begin, from 1; 0 before it, `None` without the entry.
pub fn schedule_day_index(world: &World, schedule: ActivityScheduleId) -> Option<u32>;

// push_tips.rs, official `PlayerActivityComp::tryRecordActivityPushTips`
pub enum PushTipsRefusal { UnknownTip(u32), NotOpening(ActivityId), Recorded(u32) }
pub fn record(world: &mut World, player: Entity, push_tips_id: u32) -> Result<(), PushTipsRefusal>;
```

- `schedule_ended` is the read behind 059's `ACTIVITY_END` (official `getScheduleEndTime` against
  now). A schedule missing from the operator calendar counts as ended (human, 2026-11-22; not
  official, whose excel never lacked a row), so the 7.2 accepts waiting on schedules nobody
  entered (2013001 for 101907, 102901 and 103001; 2005001 for 200001; 2003001 for 800001) are
  accepted without an operator entry. Before the world's first calendar arrives, nothing is
  known to be missing, so it reads not ended (agent).
- `schedule_day_index` is official `getTimeDay(now) - getTimeDay(begin) + 1`, its offset and
  `gmtoff` being 054's `DailyRules`: `boundaries_crossed(begin, now) + 1`, 0 while `now` is
  before the begin. Official does not stop at the end, nor does this.
- `record` finds the `NewActivityPushTipsConfigData` row (017), then the row's activity record,
  which must be opening and not settled (official `isOpening` and `isSettled`); a tip already recorded is
  refused (official's duplicate `emplace`). A new tip goes on `ActivityRecord::push_tips` and
  the player gets the activity's `ActivityInfoNotify`, whose info lists every recorded tip in
  `activity_push_tips_data_list` with state `START`. Official sends `ActivityPushTipsInfoNotify`
  instead; 7.2 has no command id for it, nor for `ActivityReadPushTipsReq`, so no tip turns
  `READ` and only the ids are kept. A record opened afresh starts with none, as official clears
  the map with the activity.
- Not built: official also starts a tip when its row's watcher finishes (`watcherId`, scrambled
  in 7.2 and absent from 3.4's 7.2 rows); nothing calls it here.

### Effigy, effigy challenge V2 and slab dungeons (`dungeon_context.rs`)

For 053's effigy and channeller slab bindings (human, 2026-11-21: every `ScriptLib` function; the
orchestrator's answer lets calendar batches add per-activity logic). Official keeps the player's
picks on the dungeon, not on the activity: `DungeonScene::setDungeonExtraData` with one context
per kind, read back by the scripts. Here that is one component on the dungeon's scene entity.

```rust
/// Official `getDungeonExtraData<T>`: the activity dungeon context, on the dungeon's scene.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub enum ActivityDungeon {
    /// Official `EffigyActivity::EffigyDungeonContext`.
    Effigy { challenge_id: u32, difficulty: u32, conditions: Vec<u32> },
    /// Official `EffigyChallengeV2DungeonContext`; difficulty 0 is the normal mode.
    EffigyV2 { level_id: u32, difficulty: u32, skill_no: u32 },
    /// Official `ChannellerSlabActivity::LoopDungeonContext`.
    SlabLoop { dungeon_index: u32, difficulty: u32, conditions: Vec<u32> },
}

pub struct DungeonStart { pub dungeon_id: DungeonId, pub context: ActivityDungeon,
    /// Official `EffigyActivity::initLevel`'s `setReviseLevel`, for the seam to put on the scene.
    pub revise_level: Option<u32> }

/// Official `findOpenningActivity<T>`: the player's opening record of that type.
pub fn opening_of_type(world: &World, player: Entity, activity_type: NewActivityType)
    -> Option<(ActivityId, ActivityScheduleId)>;

pub fn start_effigy(world: &World, player: Entity, challenge_id: u32, difficulty: u32,
    conditions: Vec<u32>) -> Result<DungeonStart, Retcode>;
pub fn start_effigy_v2(world: &World, player: Entity, level_id: u32, difficulty: u32,
    skill_no: u32) -> Result<DungeonStart, Retcode>;
pub fn start_slab_loop(world: &World, player: Entity, dungeon_index: u32, difficulty: u32,
    conditions: Vec<u32>) -> Result<DungeonStart, Retcode>;

// What the scripts read, official `script_lib.cpp` past its scene and activity checks.
pub fn effigy_limit_time(tables: &ActivityTables, conditions: &[u32]) -> i64;
pub fn effigy_monster_level(tables: &ActivityTables, challenge_id: u32, difficulty: u32)
    -> Option<u32>;
pub fn effigy_affixes(tables: &ActivityTables, conditions: &[u32]) -> BTreeMap<u32, Vec<u32>>;
pub fn effigy_v2_difficulty(tables: &ActivityTables, dungeon_id: DungeonId, difficulty: u32)
    -> Option<u32>;
pub fn slab_loop_limit_time(tables: &ActivityTables, conditions: &[u32]) -> i64;
pub fn slab_camp_reward(tables: &ActivityTables, oneoff_dungeon: Option<DungeonId>,
    group_id: GroupId) -> Option<RewardId>;
```

- `opening_of_type` walks the player's records in id order for one whose row is of that type and
  is opening (`ActivityRecord::is_opening`); official keeps one activity per type.
- `start_effigy` is official `EffigyActivity::startEffigyChallenge`'s checks: an opening `EFFIGY`
  activity (else `ACTIVITY_CLOSE`), then each of these or `FAIL`: the challenge row, its
  `dayIndex` reached (062's `schedule_day_index` of the record's schedule, official
  `getBeginTimeByOpenDay`), every condition a row in the challenge's `limitingConditionVec`, none
  picked twice (official `isConditionValid`) and no two sharing a nonzero `exclusiveId`, and an
  `EffigyDifficultyExcelConfigData` row of `(challengeId, monsterDifficulty)`. The dungeon is the
  challenge's `dungeonId`, the revise level that row's `monsterLevel`.
- `start_effigy_v2` is official `enterEffigyChallengeDungeon`: an opening `EFFIGY_CHALLENGE_V2`
  activity (else `ACTIVITY_CLOSE`), then `FAIL` for a difficulty past the highest, for a skill
  with difficulty 0, for no level row, a difficulty whose skill is not in the level's
  `challengeSkillIdList`, or a level whose `dayIndex` is not reached. Difficulty 0 enters
  `normalDungeonId`, any other `challengeDungeonId` with the scene revise level of
  `EffigyChallengeV2DifficultyExcelConfigData`'s `reviseLevel` for that difficulty (official
  `getChllangeModeDungeonLevelByDifficulty`; 0 or no row keeps the dungeon's own).
- `start_slab_loop` is official `enterLoopDungeon` and `checkLoopDungeonCondition`: an opening
  `CHANNELER_SLAB` activity (else `ACTIVITY_CLOSE`), then `FAIL` for no
  `ChannellerSlabLoopDungeonExcelConfigData` row, a condition out of its `limitingConditionVec`,
  picked twice or sharing an `exclusiveId`, or no difficulty row of
  `(stageId = dungeon_index, difficulty)`. The dungeon is that row's `dungeonId`. Official never
  reads `openDay` here; only the client's stage info does.
- Difficulties are the 3.4 enum codes: `NONE` 0, `PRIMER` 1, `NORMAL` 2, `HARD` 3, `EXPERT` 4.
- `effigy_limit_time` and `slab_loop_limit_time`: the `conditionParam1` of the first selected
  condition of type `EFFIGY_CONDITION_TIME_LIMIT` or `CHANNELLER_SLAB_CONDITION_LIMIT`, 0 when none
  is, -1 when a selected id has no row before one is found (official's loop order).
- `effigy_affixes` is official `EffigyDungeonContext::getAffixConditionMap`: each selected
  `EFFIGY_CONDITION_MONSTER_CONFIG` row adds its `conditionParam1` (an affix) to every pool id of
  its `conditionParam2`; an unknown id is skipped.
- `effigy_v2_difficulty`: the dungeon must be some level's `challengeDungeonId`, and the
  difficulty nonzero and at most the highest, else `None`.
- `slab_camp_reward`: in a one-off dungeon (`DUNGEON_CHANNELLER_SLAB_ONE_OFF`) its
  `ChannellerSlabDungeonExcelConfigData` `rewardID`, anywhere else the camp row
  (`ChannellerSlabLevelExcelConfigData`) of the group.
- The context goes on the scene at entry (032, below) and lives as long as the scene; a restart
  keeps it, as official's restart re-enters with the same picks.
- Entry: `StartEffigyChallengeReq`, `EffigyChallengeV2EnterDungeonReq` and
  `ChannellerSlabEnterLoopDungeonReq` leave `stubs.rs` for the game seam (032), which calls the
  `start_*` check, 050's `enter` from where the player stands (the request's point id the
  entrance; the slab request's point must be a `DungeonEntry` of the current scene listing the
  dungeon, as official), then puts `ActivityDungeon` and the revise level on the returned scene.
  None of the three has a 7.2 command id, so the client never sends them; 034's `actdungeon`
  console command runs the same path.
- Not built (the details, and effigy's and the slab loop's scores and settles, are built since,
  under "Effigy and slab loop settles"): first pass and score rewards,
  `SelectEffigyChallengeConditionReq` and the slab buffs, camps and assist; the V2 skill's
  ability and level gating (`isLevelOpen`); effigy's `EFFIGY_CONDITION_LEVEL_CONFIG` init level
  configs; 051's stage B `EFFIGY_CHALLENGE_V2` gallery. Each waits on its 7.2 command ids, and
  the 1.x and 2.x pages are gone from 7.2.

### The candidate team's activity check (`dungeon_context.rs`, for 050)

```rust
/// Official `PlayerActivityComp::checkEnterActivityDungeon` for the kinds 050's team asks about.
pub fn check_enter_activity_dungeon(world: &World, player: Entity, dungeon_id: DungeonId)
    -> Result<(), Retcode>;
```

- No dungeon row, or a `dungeonType` outside the eight 050's candidate team asks about, `FAIL`
  (official's default).
- The dungeon type picks the activity type, as official's activity factory pairs them:
  `FLEUR_FAIR` 1400, `CHANNELLER_SLAB_LOOP` `CHANNELER_SLAB` 1502, `BLITZ_RUSH` 2001, `CHESS`
  2002, `HACHI` 2302, `SUMMER_V2` `SUMMER_TIME_2_8` 2801, `WIND_FIELD` 3101,
  `EFFIGY_CHALLENGE_V2` 3203. No opening record of that type, `FAIL` (official
  `internalCheckEnterActivityDungeon`'s `findOpenningActivity`).
- `EFFIGY_CHALLENGE_V2`: no level row whose normal or challenge dungeon it is, or a level whose
  `dayIndex` the schedule has not reached, `FAIL` (official `checkEnterDungeon` and `isLevelOpen`,
  with `start_effigy_v2`'s `dayIndex` stand-in for the level record).
- Not built, as this crate keeps none of the state they read: each other kind's own
  `checkEnterDungeon` (blitz rush, chess and hachi stages and maps, the slab loop stage, summer
  time V2 and wind field stages, the fleur fair dungeon unlock). Fleur fair's section check also
  needs the section row's `dungeonId`, which the 7.2 row does not carry. An opening activity of
  those kinds passes.
- Called by the game seam, which registers it in 050's `CandidateChecks::activity`.
- Tests: `an_activity_dungeon_needs_its_activity_open`,
  `an_effigy_v2_dungeon_needs_a_level_whose_day_is_reached`,
  `a_dungeon_of_no_candidate_activity_kind_is_refused`.

### Char amusement dungeons (`dungeon_context.rs`, 053 batch 12)

For 053's char amusement names. Official enters the dungeon from a draft
(`PlayerDraftComp::onDraftProgressFinish`, `DRAFT_EXEC_CHAR_AMUSEMENT`, the draft row's `param`
the stage id) through `CharAmusementActivity::createActivityDungeon`, then puts a
`CharAmusementDungeonContext` on the dungeon. The context is world-play's (051), since its
multistage play reads it; this crate checks the start and names the dungeon.

```rust
pub enum ActivityDungeon { /* .. */ CharAmusement { stage_id: u32 } }

/// Official `createActivityDungeon`'s and the draft's checks.
pub fn start_char_amusement(world: &World, player: Entity, stage_id: u32)
    -> Result<DungeonStart, Retcode>;
```

- An opening `CHAR_AMUSEMENT` activity, else `ACTIVITY_CLOSE`; then `FAIL` for no overall row of
  its schedule, no stage row, a stage whose `dayIndex` the schedule has not reached (official
  `isOpenByStageId` on the stage data its daily refresh opens), a stage with no `levelList`
  (a random stage, whose pool is server-only), or one whose first level has no
  `trialAvatarList` (official `onDraftProgressFinish` refuses when `randomAssignTrialAvatar`
  fails).
- The dungeon is the overall row's `dungeon_id` in official, a server-only field
  (079#char-amusement-overall-server-fields). Here it is the `DUNGEON_CHAR_AMUSEMENT` dungeon on
  the scene of the stage's first level's gallery (`FAIL` without one): 5311 on 51008 for schedule
  5099's stages, 5312 on 47608 for 5141's, 5313 on 47609 for 5232's. Scenes 47608 and 47609
  hold only `scene<id>.lua` in the pack, no block or group
  (079#server-group-block-and-scene-lua), so 5312 and 5313 load no char amusement main group and
  no play starts there; in-game checks use 5311.
- The seam enters it like the effigy starts, then calls 051's `insert_context`, which reads the
  instance's team. Entry is 034's `actdungeon amusement <stage_id>`; the draft route is not
  built (`RunDraftExec` has no consumer, and the draft refuses activity execs).
- Not built: the activity's detail info, stage records and `CharAmusementSettleNotify` (no 7.2
  command id), and the finish stage watcher event. The trial avatars are lent by the game seam
  (051, "Batch 12 review fixes"), not by this crate's activity.

### Char amusement stage records and effigy V2 rooms (agent, M8 sweep)

Read against official 3.4 `CharAmusementActivity` (`onPreStart`, `toClient`, `onDailyRefresh`,
`onMultistagePlayEnd`), `CharAmusementFinishStageWatcher`,
`EffigyChallengeV2Activity::onGallerySettleEvent` and `EffigyChallengeV2FinishRoomWatcher`. 051's
char amusement play ends with `CharAmusementEnded`, and 051's effigy V2 kind (game seam) ends a
room on a Lua success. Replaces the "Not built" lines of "Char amusement dungeons" and "Effigy,
effigy challenge V2 and slab dungeons" where they differ.

```rust
// char_amusement.rs, a `KINDS` entry for `NEW_ACTIVITY_CHAR_AMUSEMENT`
/// Official `onMultistagePlayEnd` on a win; a loss only sends the notify 7.2 cannot carry.
pub fn finish_stage(world: &mut World, player: Entity, stage_id: u32, finish_time_s: u32);

// effigy_v2.rs
/// Official `onGallerySettleEvent`: the room's finish watchers, its difficulty and below.
pub fn room_finished(world: &mut World, player: Entity, dungeon: DungeonId, difficulty: u32,
    gallery_id: u32);
```

```proto
// `ActivityRecordBin.detail` of a char amusement; official `CharAmusementScheduleBin`'s stages.
message CharAmusementDetailBin {
  // Stage id to its best finish time in seconds.
  map<uint32, uint32> finish_times = 1;
}
```

- `finish_stage`: the player's opening `CHAR_AMUSEMENT` record, then the stage open (official
  `isOpenByStageId`): a stage row whose `dayIndex` the schedule has reached, as
  `start_char_amusement` checks, standing in for official's server-only
  `NEW_ACTIVITY_ACTION_OPEN_CHAR_AMUSEMENT_STAGE` execs (079#activity-schedules-and-conditions).
  Otherwise nothing happens. A time below the record, or any time without one, is the new
  record, so a 0 replaces a record, as official. Then a `TRIGGER_CHAR_AMUSEMENT_FINISH_STAGE_ID`
  report (`param[0]` the stage, one step) and `ActivityInfoNotify`.
- The detail, official `toClient`: `CharAmusementDetailInfo` with every stage row in id order,
  each with its id, open as above, and its record or 0. A daily refresh resends the info, as
  official.
- The game seam's `char_amusement.rs` calls `finish_stage` for each `CharAmusementEnded` that
  won.
- `room_finished`: the player's opening `EFFIGY_CHALLENGE_V2` record (official registers the
  observer only then) and `dungeon` some level's normal or challenge dungeon; then a
  `TRIGGER_EFFIGY_CHALLENGE_V2_FINISH_ROOM` report: `param[0]` the gallery id, `param[1]` at most
  the difficulty, one step. 7.2's watchers 1510701 to 1510728 name each room with difficulties 0
  to 3.
- 061's `HANDLERS` gains both triggers as leaves.
- 017's `EffigyTables`, for 051's kind: the level row's `normalGalleryIdList` and
  `normalSkillIdList`, the difficulty row's `skillUseTimeLimit` (7.2's scrambled `MIGOGNBFAFD`,
  the row's only unnamed key) with key 0 kept, `v2_skills`
  (`EffigyChallengeV2SkillExcelConfigData`'s `id` and `abilityName`) and `v2_overall`
  (`EffigyChallengeV2OverallExcelConfigData`'s T skill key, 7.2's scrambled `BMFGCNKNDGK`, its
  only string); `v2_level_of_dungeon`, `v2_normal_skill` and `v2_t_skill_key` (row 1's, as
  official reads). Test `effigy.rs`
  `the_v2_rows_read_the_scrambled_t_skill_columns_and_pair_normal_rooms_with_skills`.
- Not built: `CharAmusementSettleNotify` (base 237, no 7.2 command id), the in-dungeon avatar
  guid list (051's lending covers it); the V2 level data, detail info, dungeon settle and skill
  choice, which wait on 7.2 command ids as before.
- Tests: `char_amusement.rs` `a_won_stage_keeps_its_best_time_through_a_relog`,
  `the_detail_lists_every_stage_open_from_its_day_with_its_record`,
  `a_stage_not_yet_open_or_a_closed_activity_records_nothing`,
  `a_won_stage_moves_its_finish_stage_watcher`; `effigy_v2.rs`
  `a_finished_room_moves_its_watchers_up_to_its_difficulty`,
  `a_room_off_a_v2_level_dungeon_moves_nothing`.
- In-game, unticked on the crate index: winning char amusement stage 1 (`actdungeon amusement
  1`) shows its finish time on the event page and its stage watcher's progress; a won effigy V2
  room moves its room watcher.

### Effigy V2 level list (agent, R12 in-game fix)

Read against official 3.4 `EffigyChallengeV2Activity` (`onPreStart`, `toClient`). The 7.2 Events
Overview page for 5107 stayed blank while the info carried no detail. Replaces the "detail info"
part of the "Not built" line above.

- `effigy_v2.rs` gains a `KINDS` entry for `NEW_ACTIVITY_EFFIGY_CHALLENGE_V2`. Its detail is
  official `toClient` before any level record (official `onPreStart` makes a zeroed entry per
  `EffigyChallengeV2LevelExcelConfigData` row): `EffigyChallengeV2DetailInfo` (7.2 field 1504) with
  every level row in id order, `level_id` the row's id, `is_level_open` once the schedule reached
  the row's `dayIndex` (standing in for official's server-only
  `NEW_ACTIVITY_ACTION_OPEN_EFFIGY_CHALLENGE_V2_STAGE` execs,
  079#activity-schedules-and-conditions), `best_cost_time` 0. A daily refresh resends the info.
- Not built: level records (best time, challenge mode score, difficulty, skill), which need the
  dungeon settle; 7.2's `EffigyChallengeV2LevelData` fields 4 to 6 stay unmapped.
- Test: `effigy_v2.rs` `the_detail_lists_every_level_open_from_its_day`.
- In-game, unticked in the catalogue (FEA-246): `GetActivityInfoRsp`'s 5107 entry lists its
  levels. The 7.2 client draws no page for 5107 (progress, 11-26 entry).

### Effigy and slab loop settles (`effigy.rs`, `slab_loop.rs`, agent, 061 gap)

Read against official 3.4 `EffigyActivity` (`onPreStart`, `toClient`, `getCurScore`,
`getChallengeScore`, `onSettleLoopDungeon`, `onSettleLoopDungeonChallenge`),
`ChannellerSlabActivity` (`getLoopDungeonChallengeScore`, `getLoopDungeonTotalScore`, the same
two settles, the loop part of `toClient`), `EffigyChallengeScoreWatcher`,
`ActivityChannellerSlabLoopDungeonTotalScoreWatcher` and `ChallengeComp::finishChallenge`.
Replaces the "scores" and "settle notifies" parts of the "Not built" line of "Effigy, effigy
challenge V2 and slab dungeons".

```rust
// dungeon_context.rs
/// What official's challenge settle callbacks read off the finished challenge and its group.
pub struct ChallengeEnd { pub index: u32, pub success: bool,
    /// The group's `IS_IN_LIMIT_TIME`, 0 when it has none.
    pub in_limit_time: i64 }
/// Official `getDungeonResult` as the dungeon settle callbacks read it.
pub enum DungeonEnd { Cancelled, Settled }
pub fn challenge_settle_detail(world: &mut World, player: Entity, context: &ActivityDungeon,
    end: ChallengeEnd) -> Option<dungeon_challenge_finish_notify::Detail>;
pub fn dungeon_settle_detail(world: &World, player: Entity, context: &ActivityDungeon,
    end: DungeonEnd) -> Option<dungeon_settle_notify::Detail>;

// effigy.rs, a `KINDS` entry for `NEW_ACTIVITY_EFFIGY`
pub fn challenge_score(tables: &EffigyTables, challenge_id: u32, difficulty: u32,
    conditions: &[u32], time_limit: TimeLimit) -> u32;
// slab_loop.rs
pub fn loop_score(tables: &SlabTables, dungeon_index: u32, difficulty: u32,
    conditions: &[u32]) -> u32;
```

```proto
// `ActivityRecordBin.detail` of an effigy; official `EffigyScheduleBin`'s daily records.
message EffigyDetailBin {
  // Challenge day index to that day's best challenge score.
  map<uint32, uint32> max_scores = 1;
}
// ChannellerSlabDetailBin gains: loop dungeon index to its best score.
  map<uint32, uint32> loop_scores = 2;
```

- Scores: effigy is `ceil((baseScore + each picked row's score) * scoreRatio)` of the
  `(challengeId, difficulty)` row, in doubles, a `TIME_LIMIT` pick counted only when asked; the
  slab loop the same over the `(stageId, difficulty)` row in floats. 0 without the difficulty (or
  effigy challenge) row; unknown pick ids are skipped. A pick's `score` is signed (official
  int32; 7.2's effigy level picks score -100), and a negative total clamps to 0. 017's rows gain
  `baseScore`, `scoreRatio`, `score`, effigy's `finishChallengeIndex` and the slab's
  `finishChallengeId`.
- The challenge settle, per viewer with an opening activity of the context's kind (else no
  detail): the result is empty unless the challenge index is the difficulty row's
  `finishChallengeIndex` (effigy) or `finishChallengeId` (slab). Effigy: the score with the time
  limit; on a win with `IS_IN_LIMIT_TIME` 0, the score without it; a win above the day's best
  (the challenge row's `dayIndex`) records it and reports `TRIGGER_EFFIGY_CHALLENGE_SCORE`, set
  to the summed bests (no params). The result carries the challenge, success, that score and the
  best. Slab: a win scores the picks, less the `LIMIT` ones (and any unknown id) when a `LIMIT`
  was picked and `IS_IN_LIMIT_TIME` is at most 0; above the dungeon's best it records it and
  reports `TRIGGER_ACTIVITY_CHANNELLER_SLAB_LOOP_DUNGEON_TOTAL_SCORE` set to the summed bests to
  watchers whose p0 and p1 are the activity and its schedule. The result carries the index,
  success and, on a win, the score, the best and whether it was in time. Both resend the activity
  info once the index matches.
- The dungeon settle, for the dungeon's creator: an empty result, filled only on a cancel:
  effigy's challenge, the score with the time limit and the day's best; the slab's index.
- The details: effigy lists each challenge row by day with its best and the day's begin time,
  and `cur_score` the summed bests; the slab loop dungeons carry their best.
- 047's `ChallengeSettleHook` (`world-group`): official sends each group viewer its own copy of
  `DungeonChallengeFinishNotify` whenever the dungeon has a settle callback. The hook runs per
  viewer; when it fills no viewer's detail, the one notify goes to all as before. The game seam
  sets it to `challenge_settle_detail` on the scene's `ActivityDungeon`, with the group's
  `IS_IN_LIMIT_TIME`; its dungeon settle adds `dungeon_settle_detail`.
- 7.2: `DungeonChallengeFinishNotify` carries the effigy result at 1006 and the slab result at
  990, `DungeonSettleNotify` at 71 and 663 (009, the last two mapped here with golden tests).
- Pack seed: the 7.2 slab difficulty rows lack `finishChallengeId`. The pack seeds it from
  official 3.4 rows (101 on ids 17 to 28, the father challenge the pack's loop group Lua
  creates); until it does, no slab loop challenge settles.
- Not built: the slab's first pass and score rewards, `last_difficulty_id` and the slab's last
  picks (set at entry), the effigy start's score above 0 check and refreshing either watcher at
  its add. The effigy first pass reward and condition pick are built under "Stubbed requests,
  part 5".
- Tests: `effigy.rs` `the_challenge_score_is_base_and_picks_times_the_ratio_rounded_up`,
  `a_won_challenge_keeps_the_days_best_and_moves_the_score_watcher`,
  `a_win_out_of_time_scores_without_its_time_limit`,
  `a_loss_or_a_lower_score_keeps_the_best_and_moves_nothing`,
  `a_challenge_other_than_the_finish_index_fills_an_empty_result`,
  `the_detail_lists_each_challenge_day_with_its_best_and_the_total`,
  `a_cancelled_run_reports_the_score_with_its_time_limit_and_the_best`; `slab_loop.rs`
  `the_loop_score_is_base_and_picks_times_the_ratio_rounded_up`,
  `a_won_loop_challenge_keeps_the_best_and_moves_its_schedules_total_watcher`,
  `a_win_out_of_time_drops_the_limit_picks`, `a_loss_resends_the_info_and_scores_nothing`,
  `the_detail_shows_each_loop_dungeons_best`, `a_cancelled_loop_run_names_its_dungeon`; 061's
  leaf test; 047's `a_settle_hook_fills_each_viewers_own_finish_notify` and
  `a_settle_hook_filling_no_viewer_keeps_one_notify_to_all`; 017's score column test, with a
  negative pick. The settles against a client are in-game checks (FEA-367, FEA-368).

### Slab loop picks, first pass rewards, buffs and tokens (`slab_loop.rs`, agent, FEA-248)

Read against official 3.4 `ChannellerSlabActivity` (`enterLoopDungeon`'s saves,
`selectLoopDungeonCondition`, `fillLoopDungeonChallengeInfoNotify`,
`takeLoopDungeonFirstPassReward`, `addBuff`, `addToken`, `checkAddToken`, `fillActivityCoinInfo`,
`toClient`'s buff and loop parts) and `PlayerItemComp` (`ITEM_USE_ADD_CHANNELLER_SLAB_BUFF`,
virtual item 122). None of the requests has a 7.2 command id, so the handlers sit on the base
schema's `ChannellerSlab*` family, as the entry does (the maintainer-supplied 7.2 version dump
names its first pass pair with that spelling; 009); `actdungeon slab` reaches the entry saves.

```proto
// ChannellerSlabDetailBin gains (official ChannellerSlabScheduleBin's buff, token and loop parts)
  repeated uint32 buff_ids = 3;          // ascending
  uint32 tokens = 4;
  repeated uint32 first_pass_taken = 5;  // loop dungeon indexes, ascending
  repeated SlabLoopPicksBin last_picks = 6;
  uint32 last_difficulty = 7;
message SlabLoopPicksBin { uint32 dungeon_index = 1; repeated uint32 condition_ids = 2; }
```

```rust
// dungeon_context.rs, called by the seam's `enter_activity_dungeon` once the scene holds it
pub fn entered(world: &mut World, player: Entity, context: &ActivityDungeon);
// slab_loop.rs
/// Official `enterLoopDungeon` after the entry: the difficulty and the dungeon's picks kept.
pub(crate) fn remember_entry(world: &mut World, player: Entity, run: LoopRun);
pub(crate) fn on_select_condition(world: &mut World, ctx: &HandlerCtx,
    req: ChannellerSlabLoopDungeonSelectConditionReq)
    -> ChannellerSlabLoopDungeonSelectConditionRsp;
pub(crate) fn on_take_first_pass_reward(world: &mut World, ctx: &HandlerCtx,
    req: ChannellerSlabLoopDungeonTakeFirstPassRewardReq)
    -> ChannellerSlabLoopDungeonTakeFirstPassRewardRsp;
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent);  // buffs and tokens
pub(crate) fn coins(world: &World, player: Entity, activity: ActivityId) -> BTreeMap<u32, u32>;
```

- Entry: once the seam's `enter_activity_dungeon` put a `SlabLoop` context on the scene, the
  slab's `last_difficulty` becomes the run's and the dungeon's `last_picks` its conditions, then
  the info goes out, as official. A slab not opening keeps nothing.
- Condition pick, official order: no opening `CHANNELER_SLAB` answers `ACTIVITY_CLOSE` (the
  handler's wrapper); out of the player's own world `FAIL`; `start_slab_loop`'s condition checks
  (the loop dungeon row, every pick offered once, no shared `exclusiveId`, a `loop_score` above
  0 as official `checkLoopDungeonCondition`, the difficulty row) `FAIL`. Then every player of the world gets `ChannellerSlabLoopDungeonChallengeInfoNotify` with
  the index, difficulty, picks, `loop_score` of them and the co-op scheme's worn buff ids
  (`slab_buff.rs`, below; no 7.2 command id, so the gate drops it). Nothing is saved. The reply echoes the request.
- First pass reward, official order: `ACTIVITY_CLOSE` without an opening slab; `FAIL` without a
  loop dungeon row; 9132 (`..._FIRST_PASS_REWARD_HAS_TAKEN`) when taken; `FAIL` while the
  dungeon's best score is 0; the grant check's retcode; then the row's `firstPassRewardId` (017's
  `SlabLoopDungeonRow` gains it) is granted with `CHANNELLER_SLAB_LOOP_DUNGEON_FIRST_PASS_REWARD`
  under limit `ACTIVITY_CHANNELLER_SLAB`, the index joins `first_pass_taken` and the info goes
  out. `open-shen-types` gains retcodes 9132 and 9137.
- Buffs: a gained material whose use op is `ITEM_USE_ADD_CHANNELLER_SLAB_BUFF` (59 7.2 rows,
  all `useOnGain`; 017's `ItemUseOp` gains it and player-core's on-gain ops list it) adds param
  0 to `buff_ids` while a slab is open; a buff already held only logs, as official; no open slab
  uses the material up for nothing, as official `internalUseItem`. As official
  `checkItemUseConfig`, a material whose buff has no `ChannellerSlabBuffExcelConfigData` row
  (017's `SlabTables::buffs`, 22 7.2 rows, ids 38 to 59) is not used: player-core classifies it
  a plain material and the bag keeps it. The info goes out on a new buff.
- Tokens: virtual item 122 (player-core's `AppliedVirtual::SlabToken`, never stored) adds to
  `tokens` while a slab is open; the kind's `coins` hook shows them at 122, and the info goes
  out. As official `checkAddVirtualItem`, player-core's `check_grant` refuses the whole grant up
  front through `SlabTokenCheck`, which `check_tokens` fills: `ACTIVITY_CLOSE` with no opening
  slab, 9137 (`CHANNELLER_SLAB_TOKEN_EXCEED_LIMIT`) past `u32::MAX`. A grant nobody checked
  (`give`) still drops what the check would refuse, with a log. Official's `onClear` takes them back; the
  record's detail goes with the record here.
- The detail: `buff_info.buff_id_list` the held buffs; each loop dungeon's
  `last_condition_id_list` and `is_first_pass_reward_taken`; the loop stage's
  `last_difficulty_id`.
- Wearing and taking off buffs, the energy, the schemes' ability groups, the assist save, the
  score rewards and token spending: "Slab buff schemes, assists, score rewards and token
  spending" below.
- Tests (`slab_loop.rs`): `an_entry_keeps_the_difficulty_and_the_dungeons_picks`,
  `a_condition_pick_tells_the_world_its_score_and_saves_nothing`,
  `a_condition_pick_out_of_the_offer_or_without_a_slab_is_refused`,
  `the_first_pass_reward_pays_once_after_a_scored_run`,
  `the_first_pass_reward_refuses_an_unscored_or_unknown_dungeon`,
  `a_gained_buff_material_adds_its_buff_once`, `slab_tokens_add_while_a_slab_is_open`,
  `a_token_grant_is_refused_up_front_without_a_slab_or_past_the_limit`,
  `a_buff_material_without_a_slab_is_used_up_for_nothing`,
  `a_buff_material_without_its_buff_row_stays_in_the_bag`,
  `a_condition_pick_out_of_the_own_big_world_is_refused`,
  `a_condition_pick_scoring_nothing_is_refused`,
  `the_detail_shows_the_buffs_picks_and_first_pass`; player-core
  `a_slab_buff_material_without_its_buff_row_goes_to_the_bag`,
  `check_grant_refuses_the_whole_batch_on_the_slab_token_check`; 017's loop dungeon row reads
  `firstPassRewardId` and the use op, and the real pack test counts the buff rows. In-game checks
  under FEA-248.

### Slab buff schemes, assists, score rewards and token spending (`slab_buff.rs`, agent, FEA-248)

[11-30-2026] Read against official 3.4 `ChannellerSlabActivity` (`wearBuff`, `takeoffBuff`,
`getSelfBuffEnergy`, `getAssistBuffEnergy`, `getTotalBuffEnergy`, `getBuffEnergyCost`,
`doAdjustBuffScheme`, `saveAssistInfo`, `takeLoopDungeonScoreReward`, `checkSubToken`,
`subToken`, `fillSchemeBuffIdSet`, `fillSchemeAbilityGroupVec`, `onPostEnterSceneEvent`,
`onObtainAvatarEvent`, `onAvatarLevelUpEvent`, `toClient`'s buff part). The protocol repository
gives the base `ChannellerSlab*` wear (1970/1971), takeoff (1972/1973) and score reward
(1974/1975) pairs commands; the assist save keeps base's 234/235. None has a 7.2 command id.

```proto
// ChannellerSlabDetailBin gains
  map<uint32, uint32> single_slots = 8;  // slot to worn buff, official single_buff_scheme
  map<uint32, uint32> mp_slots = 9;
  repeated SlabAssistBin assists = 10;
  repeated uint32 taken_score_rewards = 11;  // ascending
message SlabAssistBin { uint32 uid = 1; uint32 avatar_id = 2; uint32 avatar_level = 3; }
```

```rust
// assist.rs: a friend's brief as an assist reads it, fetched by the game from multi
pub struct FriendBrief { pub uid: Uid, pub nickname: String, pub avatars: Vec<ShownAvatar> }
pub struct FetchFriendBriefs { pub ctx: HandlerCtx, pub uids: Vec<Uid>, pub ask: AssistAsk }
pub fn on_friend_briefs(world: &mut World, fetch: FetchFriendBriefs,
    briefs: Result<Vec<FriendBrief>, Retcode>);
// slab_buff.rs
pub enum SchemeMode { Single, Mp }
pub struct SlabLoopScheme { pub buffs: Vec<u32>, pub ability_groups: Vec<String>,
    pub granted: BTreeSet<Uid> }  // on the loop dungeon's scene
pub fn loop_scheme(world: &World, player: Entity, multi_player: bool) -> SlabLoopScheme;
pub fn on_loop_scene_entered(world: &mut World, player: Entity, scene: Entity) -> Vec<String>;
pub fn scheme_buffs(world: &World, player: Entity, mode: SchemeMode) -> Vec<u32>;
pub fn scheme_ability_groups(world: &World, player: Entity, mode: SchemeMode) -> Vec<String>;
```

- 017 reads `ChannellerSlabBuffEnergyExcelConfigData` (`avatarLevel`, `singleEnergy`,
  `mpEnergy`), `ChannellerSlabBuffCostExcelConfigData` (`buffQualityType`, `buffCost`) and
  `ChannellerSlabLoopDungeonRewardExcelConfigData` (`rewardID`, `scoreGrade`, keyed by the index
  the client sends), and the buff row's `buffQualityType` and `abilityName` (the live pack's
  rows carry it, a key of the 7.2 activity ability groups; `079#slab-buff-ability-names`).
- Energy: self energy sums, over every formal avatar, the single or co-op energy of the lowest
  energy band whose `avatarLevel` the avatar's level does not pass (none past the top band).
  Assist energy sums each saved assist's single band at its saved level, in either mode. The
  total is the two capped at `CONST_VALUE_CHANNELLER_SLAB_SINGLE_BUFF_ENERGY_LIMIT` or `..._MP_...`
  (0 without the const). A buff's cost is its quality's cost row, 0 without one.
- Wear, official order: `ACTIVITY_CLOSE` without an opening slab, then `FAIL` for: no buff row;
  a buff not held; the buff already worn in that scheme; a slot of 0 or past 11; a purple buff
  out of slot 1 or another quality in it; an occupied slot other than 1. An occupied slot 1 is a
  purple swap and skips the energy check; otherwise a cost of 0, or a total energy under the cost
  plus the scheme's worn cost, fails. Then the slot holds the buff and the info goes out.
- Takeoff: `FAIL` when the buff is not held or the slot does not hold it; else the slot empties
  and the info goes out. Both replies echo the request.
- Assist save (`ChannellerSlabSaveAssistInfoReq`, an `on_notify` handler, as the reply waits on
  multi): `ACTIVITY_CLOSE` without an opening slab, answered at once; `FAIL` at once for more
  than four distinct uids (a team's size; official has no cap, own-infrastructure security, so on
  by default: each hundred uids would cost a multi call). Otherwise the feature asks
  the game (`FetchFriendBriefs`) for the named uids' briefs, friends only; the game's
  `multi/social.rs` reads them with multi's `brief.get` and calls `on_friend_briefs`. A build
  without feature-social has no briefs, so the game fails the waiting request at once. Each entry
  then needs its friend's brief and that avatar in the brief's showcase at a level above 0, and
  a (uid, avatar) named twice fails; every refusal is `FAIL` and a failed fetch answers its
  retcode. The list replaces the saved assists at the showcase level, both schemes refit (co-op
  first: while the worn cost passes the energy, the cheapest worn buffs go until the freed cost
  covers the excess, as official `doAdjustBuffScheme`), the info goes out and the reply echoes the
  request.
- The detail's `buff_info`: both schemes (slot map, total and self energy), the assists (uid,
  avatar, level) and the held buffs; the loop stage's `taken_reward_index_list`. An obtained or
  levelled avatar resends the info, as official.
- Score reward, official order: `ACTIVITY_CLOSE` without an opening slab; 9133
  (`..._SCORE_REWARD_HAS_TAKEN`) when taken; `FAIL` without a reward row or while the summed loop
  bests are under its `scoreGrade`; the grant check's retcode; then the reward is granted with
  `CHANNELLER_SLAB_LOOP_DUNGEON_SCORE_REWARD` under `ACTIVITY_CHANNELLER_SLAB`, the index is kept
  and the info goes out. `open-shen-types` gains 9133 and 9138.
- Token spending: player-core's `check_cost` and `pay` take item 122 through the
  `SlabTokenSpend` resource the kind installs: `FAIL` without an opening slab, 9138
  (`CHANNELLER_SLAB_TOKEN_NOT_ENOUGH`) past the held tokens; paying takes them and sends the info.
  No 7.2 path spends item 122 yet, so only a shop or exchange cost reaches it.
- Scheme ability groups: the game's slab loop entry keeps `loop_scheme` of the entering player
  for the made dungeon's mode (`DungeonScene.multi_player`, official `isMpDungeonMode`) on the
  scene. Each player's `SceneInitFinished` there with an opening slab runs
  `on_loop_scene_entered`: the groups the first time that uid enters (none-filter avatar groups;
  those not already held from elsewhere are taken off on `LeftScene` or `Leaving`), and every time
  `ChannellerSlabLoopDungeonChallengeInfoNotify` with the scheme's buffs to that player. The
  condition pick's notify lists the co-op scheme's buffs, as official.
- Not built: the GM energy add and the stat logs.
- Tests (`slab_buff.rs`): `self_energy_sums_each_avatars_level_band_in_either_mode`,
  `wearing_takes_the_energy_and_the_purple_buff_keeps_slot_one`,
  `a_wear_is_refused_past_the_energy_or_for_a_buff_not_held_or_worn`,
  `taking_off_needs_the_slot_to_hold_that_buff`,
  `the_total_energy_adds_the_assists_single_band_and_caps_at_the_const`,
  `an_assist_needs_a_friends_shown_avatar_named_once`,
  `a_save_naming_more_friends_than_a_team_fails_without_a_fetch`,
  `fewer_assists_take_off_the_cheapest_buffs_past_the_energy`,
  `the_scheme_lists_its_worn_buffs_and_their_ability_groups`,
  `a_loop_dungeon_takes_the_scheme_of_its_mode`,
  `entering_the_loop_scene_grants_the_groups_once_and_always_tells_the_scheme`,
  `an_avatar_level_up_resends_the_energy`; (`slab_loop.rs`) `slab_tokens_spend_only_what_is_held`,
  `the_score_reward_pays_once_the_bests_reach_its_grade`,
  `a_condition_pick_lists_the_co_op_schemes_buffs`; player-core
  `slab_tokens_are_checked_and_paid_through_the_installed_spend`; game
  `an_assist_reads_only_a_friends_showcase`,
  `without_social_an_assist_fetch_fails_its_request_at_once`; 017 reads the three tables. In-game
  checks under FEA-248.

### Play watcher leaves (agent, M8 sweep)

Read against official 3.4 `watcher_for_activity.cpp` (`FindHilichurlFinishLevelWatcher`,
`FungusFighterCaptureFungusWatcher`, `VintageFinishCampWatcher`,
`GalleryBalloonReachScoreWatcher`, `GalleryFallReachScoreWatcher`) and the places that raise
their events: `FindHilichurlActivity::finishLevel`, `FungusFighterActivity::fungusCapture` and
`captureFungusByGm`, `VintageActivity::onGroupBundleFinishEvent`, `BalloonGallery::onStop` and
`FallGallery::onStop`. Replaces the watcher event parts of the "Not built" lines under "Fungus
fighter" and the vintage camp challenges. Each kind reports only where its play's settle already
exists here. 061's `HANDLERS` gains the five triggers as leaves. Slots are read off the 7.2 rows,
which agree with the official param fields.

```rust
// find_hilichurl.rs
/// Official `FindHilichurlFinishLevelWatcher`: `param[0]` the day index, 0 or empty for any.
fn finish_level_step(config: &WatcherConfig, day_index: &u32) -> Option<Step>;

// fungus_fighter.rs
/// Official `FungusFighterCaptureFungusWatcher`: `param[0]` the fungus.
fn capture_step(config: &WatcherConfig, fungus_id: &u32) -> Option<Step>;

// vintage_camp.rs
/// Official `VintageFinishCampWatcher`: `param[0]` the camp row id.
fn finish_camp_step(config: &WatcherConfig, camp_id: &u32) -> Option<Step>;
```

- `FINISH_FIND_HILICHURL_LEVEL`: `finish_level`, once the finished day index moved, reports the
  new index before the conds are rechecked, as official raises `FindHilichurlFinishLevelEvent`
  before `updateAllConds`. One step when `param[0]` is 0, empty (battle pass 75507) or the
  index (7.2's 1502401 to 1502407 name days 1 to 7).
- `FUNGUS_FIGHTER_CAPTURE_FUNGUS`: the fungus a capture or a GM capture newly holds, one step
  when `param[0]` is its id (7.2's 1201701 to 1201710); a fungus already held raises nothing,
  as official returns before the event.
- `VINTAGE_FINISH_CAMP`: each camp `on_bundle_finished` accepts, the camp row id, one step when
  `param[0]` is it (7.2's 12016018 to 12016032 name camps 1 to 15). A camp finished again passes
  official's order check and reports again, as here.
- `GALLERY_BALLOON_REACH_SCORE` and `GALLERY_FALL_REACH_SCORE` are 051's settle scores, reported
  by the game seam: designed in 051 under "Stage A settle scores". `COIN_COLLECT_RESULT_REACH`
  likewise, under 051's "Coin collect result" (M8); the activity's best record stays unbuilt.
- `DUNGEON_MIST_TRIAL_STAT` and `FINISH_DUNGEON_WITH_MIST_TRIAL_STAT` are designed under "Mist
  trial fight statistics", `LUMINANCE_STONE_CHALLENGE_SCORE_REACH` under "Luminance stone final
  gallery score".
- `GROUP_SUMMER_TIME_SPRINT_BOAT_REACH_POINTS` is designed under "Summer time sprint boat races".
- Not built, each because its play or settle is not here:
  `FUNGUS_FIGHTER_TRAINING_REACH_SCORE` (the training runtime and its round settle) and the
  vintage market kinds. `INSTABLE_SPRAY_REACH_SCORE` is under "Instable spray kind".
  `VINTAGE_DECORATION_COMPLETE` is under "Vintage booth decorating, the activity half",
  the hunting kinds under "Vintage hunting, the gallery and the request" and
  `VINTAGE_COLLECT_DECORATION_NUM` under "Vintage booth decorations". `VINTAGE_POPULARITY` has no
  7.2 row.
- Tests (each against a `todo!()` step first): `find_hilichurl.rs`
  `a_finished_level_moves_the_watchers_of_its_day_and_of_any_day`; `fungus_fighter.rs`
  `a_new_capture_moves_its_fungus_watcher_once`; `vintage_camp.rs`
  `a_finished_camp_moves_its_finish_camp_watcher`.
- In-game, unticked on the crate index: finishing find hilichurl day 1 ticks watcher 1502401;
  a GM capture of fungus 1 ticks watcher 1201701; clearing vintage camp 1 ticks watcher
  12016018.

### Vintage booth decorations (agent, M8 sweep F)

`VINTAGE_COLLECT_DECORATION_NUM` (2 rows, 12016016 and 12016017, `param[0]` 9 and 14), from
official 3.4 `VintageActivity::onObtainItemEvent` and `VintageCollectDecorationNumWatcher`.

```rust
// open-shen-resources, ActivityTables::vintage_decos, keyed by `id`, the schedule id
pub struct VintageDecoRow { pub id: u32, pub furniture_ids: Vec<ItemId> }
// vintage_booth.rs
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent);
fn collect_step(config: &WatcherConfig, collected: &u32) -> Option<Step>;
```

- 017 reads `ActivityVintageDecoExcelConfigData` (`id`, `furnitureIds`; 7.2 has one row, 2016001,
  14 booth furniture ids). The other columns (`editGroupIdList`, `banConfig`, tutorials,
  `openQuestID`, `watcherIds`) serve the booth edit, which waits on `VintageDecorateBoothReq`.
- On `ItemsObtained` (any reason, as official's `ObtainItemEvent`), with a `VINTAGE` record opening
  (official `isOpening && !isSettled`): the row keyed by the record's schedule id; each obtained
  item it lists with a non-zero count adds that count to `VintageDetailBin.collected_item_num`
  (field 7, official `collected_item_num_`), then reports the new total to
  `VINTAGE_COLLECT_DECORATION_NUM`. No row for the schedule: nothing, logged at `debug!`.
- The step adds 1 when the total is at least `param[0]`, as official; the 7.2 rows have progress
  1. 061's `HANDLERS` gains the trigger as a leaf.
- Tests (each against a `todo!()` first): resources
  `the_real_pack_vintage_deco_row_matches_the_7_2_data`; `vintage_booth.rs`
  `booth_furniture_obtained_while_open_adds_up_and_moves_the_watcher`,
  `other_items_and_a_closed_vintage_add_nothing`.
- In-game, unticked on the crate index: with vintage 2016 scheduled, obtain booth furniture
  374702 nine times (`give 374702 9`); watcher 12016016 completes.

### Vintage booth opening and camp rewards (agent, FEA-263)

Read against official 3.4 `VintageActivity` (`execAction`'s
`NEW_ACTIVITY_ACTION_OPEN_VINTAGE_OPEN_BOOTH`, `onVintageDecorateBoothReq`,
`updateBoothUsedItemInfo`, `checkUsedItemNumLimit`, `VintageBoothUsedItemData::toClient`,
`onGroupBundleFinishEvent`, `tryRegisterCampNextGroupBundleAndSendNotify`) and the camp row loader.

```rust
// open-shen-resources, server/activity_exec.rs
pub enum NewActivityActionType { .., OpenVintageOpenBooth }
// cond_exec.rs
pub(crate) enum CondAction { .., OpenVintageBooth }
// vintage_booth.rs
/// Official `execAction`'s `OPEN_VINTAGE_OPEN_BOOTH`: the booth opens, the info goes out.
pub(crate) fn open_booth(world: &mut World, player: Entity, activity: ActivityId);
pub(crate) fn booth_data(detail: &VintageDetailBin) -> VintageBoothUsedItemData;
```

```proto
message VintageDetailBin { ..; bool booth_open = 8; }
```

- The booth opens through the server cond overlay: 3.4's cond 2016014 (day 3 on, quest 7368101
  finished) meets with `NEW_ACTIVITY_ACTION_OPEN_VINTAGE_OPEN_BOOTH`. The exec sets `booth_open`
  on the record's `VintageDetailBin` and sends the record's `ActivityInfoNotify`, every time it
  runs, as official; its param is unread, as official. It is no refresh exec.
- `detail` always carries `booth_data` (official `mutable_booth_data`): `is_open` from
  `booth_open`, `gadget_id` 0 until a decoration is stored.
- `VintageDecorateBoothReq`'s activity half (the stored booth gadget and
  `VINTAGE_DECORATION_COMPLETE`, official raises it only from that request, with the tree's node
  count) is under "Vintage booth decorating, the activity half", its world half under "Vintage
  booth decorating, the world half". The request has no 7.2 command id: the maintainer-supplied 7.2 version dump has one
  unnamed `{CustomGadgetTreeInfo, entity id}` message without a command id that may be it, or
  one of the snowman, Irodori flower or carving edit requests of the same shape (client
  recovery). Official's checks for when it lands: content open, the player in their own scene
  (`512`), the entity a gadget (`504`) with a custom gadget part, the schedule's deco row, the
  gadget's group in `editGroupIdList`, 052's tree check (`831`), each used item owned in the
  count used (`609`), the booth open; then the booth's gadget is the entity's config id, the
  info goes out, the gadget's tree is stored and `VINTAGE_DECORATION_COMPLETE` reports the
  node count.
- Camp rewards: official's game server never reads a camp row's `RewardID`; the camp pays
  through its watcher. Every 7.2 camp row's `rewardId` is the `rewardID` of the watcher in its
  `watcherIds` (camp 1: 3057201 on watcher 12016018), and `VINTAGE_FINISH_CAMP` (under "Play
  watcher leaves") with `TakeActivityWatcherRewardReq` pays it. Nothing is built for it.
- Sent on the base schema: `VintageCampGroupBundleRegisterNotify` (1588) with the next camp's
  bundle, only once 069's `register` takes it (official sends it when `registerGroupBundle`
  answers 0): `RegisterGroupBundle` carries `told: BundleTold::VintageCamp` and the game seam
  sends the notify after a register that succeeded. Not sent: `VintageCampStageFinishNotify`,
  which has no command id in either schema. Neither has a 7.2 command id (client recovery).
  Tests `only_the_next_camps_register_asks_the_seam_to_tell_the_client`, game
  `a_vintage_camp_bundle_is_told_only_once_it_registers`.
- Tests (each against a `todo!()` first): resources
  `the_cond_exec_names_read_as_their_actions` gains the booth name; `cond_exec.rs`
  `each_run_exec_reads_its_params` gains the booth exec; `vintage_booth.rs`
  `the_open_booth_exec_opens_the_booth_and_resends_the_info`,
  `a_booth_never_opened_shows_closed_in_the_detail`.
- In-game, unticked in the catalogue (FEA-263): with vintage 2016 scheduled from at least two
  days ago, `quest finish 7368101`; the gate trace shows an `ActivityInfoNotify` whose vintage
  detail has `booth_data.is_open`. Clear camp 1; the event page offers watcher 12016018's reward
  and claiming it grants reward 3057201.

### Vintage booth decorating, the activity half (`vintage_booth.rs`, agent, FEA-263)

Official 3.4 `onVintageDecorateBoothReq`, `checkUsedItemNumLimit`, `updateBoothUsedItemInfo` and
`VintageDecorationCompleteWatcher`, cut to what this crate owns. The request has no command id
in either schema (client recovery, above), and its world half has no designed home: the
gadget's `CustomGadgetComp` (the stored tree), official `JsonConfigMgr::convertCustomTreeInfo`
and `checkCustomTreeInfo` (the custom gadget node configs, the slot check, `831`) belong to 048
and 052, which design neither. So the activity half is built as a call that world half will make.

```rust
// open-shen-resources: VintageDecoRow gains
pub edit_group_id_list: Vec<GroupId>,
// vintage_booth.rs
/// What official's request has checked and counted before the activity's own checks.
pub struct BoothDecoration {
    pub group_id: GroupId,
    pub gadget_config_id: u32,
    /// `checkCustomTreeInfo`'s used item counts.
    pub used_items: BTreeMap<ItemId, u32>,
    pub node_count: u32,
}
/// Official `onVintageDecorateBoothReq`'s activity checks and effects.
pub fn decorate_booth(world: &mut World, player: Entity, decoration: &BoothDecoration)
    -> Result<(), Retcode>;
```

```proto
message VintageDetailBin { ..; uint32 booth_gadget_id = 11; } // official `booth_data_.gadget_id`
```

- Checks in official order: no opening `VINTAGE` `ACTIVITY_CLOSE`; the content closed, no deco
  row for the schedule or the gadget's group not in its `editGroupIdList` `FAIL`; any used item
  held below its count `ITEM_COUNT_NOT_ENOUGH` (609); the booth not open `FAIL`.
- Then the booth's gadget is the config id, the record's info goes out (`booth_data.gadget_id`)
  and `TRIGGER_VINTAGE_DECORATION_COMPLETE` reports the node count: official's watcher adds 1
  when the count is at least `param[0]` (7.2: watcher 12016015, 5 nodes). 061's table gains the
  trigger as a leaf. Official takes no item: the tree only has to be affordable.
- Tests (each against a `todo!()` first): resources
  `the_real_pack_vintage_deco_row_matches_the_7_2_data` gains the edit group;
  `vintage_booth.rs` `a_decoration_of_an_open_booth_keeps_its_gadget_and_moves_the_watcher`,
  `a_decoration_is_refused_by_its_checks_in_order`; player-watcher
  `vintage_decoration_complete_is_a_leaf_the_booth_reports`.
- In-game, unticked under FEA-263 with `blocked: prerequisite`: nothing in the 7.2 client sends
  the request.

### Vintage hunting, the activity half (`vintage_hunting.rs`, agent, FEA-340)

Official 3.4 `VintageActivity::openHuntingStage`, `onVintageHuntingStartGalleryReq` and
`onPostEnterSceneEvent`, cut to what this crate owns. `VintageHuntingStartGalleryReq` has no
command id in either schema (client recovery), and the world half has no designed home: the
transfer with enter reason 87 (`ENTER_REASON_VINTAGE_HUNTING_TRANSFER`), the three hunting
gallery kinds (051 designs none) and their settle events, which keep `record_value` and
`is_finish` and send `SceneGalleryVintageHuntingSettleNotify`. So the stages open and show, the
start's activity checks run, and the quest content counts from a call the world half makes. The
world half is under "Vintage hunting, the gallery and the request".

```rust
// open-shen-resources: ActivityTables::vintage_hunts, `ActivityVintageHuntingExcelConfigData`
pub struct VintageHuntingRow { pub id: u32, pub gallery_id: u32, pub point_id: PointId,
    pub quest_trigger_id: u32, pub open_day: u32 }
// NewActivityActionType gains OpenVintageHuntingStage
// cond_exec.rs: CondAction gains
OpenVintageHuntingStages(Vec<u32>),
// vintage_hunting.rs
/// Official `execAction`'s `OPEN_VINTAGE_HUNTING_STAGE`: each `openHuntingStage`, then the info.
pub(crate) fn open_stages(world: &mut World, player: Entity, activity: ActivityId, stages: &[u32]);
/// What the world half needs to transfer the player and start the stage's gallery.
pub struct HuntingStart { pub stage_id: u32, pub gallery_id: u32, pub point_id: PointId }
/// Official `onVintageHuntingStartGalleryReq`'s activity checks.
pub fn start_hunting(world: &World, player: Entity, stage_id: u32) -> Result<HuntingStart, Retcode>;
/// Official `onPostEnterSceneEvent` after its gallery started: the stage's quest content counts.
pub fn hunting_gallery_started(world: &mut World, player: Entity, stage_id: u32);
pub(crate) fn stage_map(data: &ResourcePack, detail: &VintageDetailBin, begin: UnixMillis,
    rules: DailyRules) -> BTreeMap<u32, VintageHuntingStageData>;
```

```proto
message VintageDetailBin { ..; repeated uint32 open_hunting_stages = 12; } // ascending
```

- `open_stages`: the overlay's `NEW_ACTIVITY_ACTION_OPEN_VINTAGE_HUNTING_STAGE` (conds 2016015
  to 2016017, stages 1 to 3), official's loop over every param: one that does not read is
  skipped, each stage opens in turn, and a stage with no row is logged and stops the exec
  without the info (the ones before it stay open); else the record's info goes out once. An
  exec with no param is refused at parse.
- `start_hunting`: no opening `VINTAGE` `ACTIVITY_CLOSE`; the content closed, no row or the stage
  not open `FAIL`. The caller checks the player's own world, scene 3 and the gallery, then
  transfers to the row's `pointId` (official `getVintageHuntingTransferPosAndRot`).
- `hunting_gallery_started`: with the vintage opening and a row for the stage, counts its
  `questTriggerId` with `update_quest_content` (7.2: 101 to 103), on every start as official.
- `detail`'s `hunting_stage_map`: every row by id with `is_open`, `open_time` the begin of its
  `openDay` (official `getBeginTimeByOpenDay`), `record_value` 0 and `is_finish` false until the
  settles land.
- Tests (each against a `todo!()` first): resources
  `the_real_pack_vintage_hunting_rows_match_the_7_2_data`; `cond_exec.rs`
  `each_run_exec_reads_its_params` gains the exec; `vintage_hunting.rs`
  `the_open_exec_opens_each_listed_stage_and_resends_the_info`,
  `the_open_exec_stops_at_a_stage_without_a_row_and_sends_nothing`,
  `start_hunting_names_the_gallery_and_point_of_an_open_stage`,
  `start_hunting_is_refused_closed_or_unopened`,
  `a_started_hunting_gallery_counts_its_quest_trigger_each_time`,
  `the_detail_lists_every_hunting_stage`.
- In-game, unticked under FEA-340 with `blocked: client recovery`: nothing in the 7.2 client
  sends the request.

### Vintage booth decorating, the world half (agent, FEA-263)

Official 3.4 `onVintageDecorateBoothReq`'s scene, entity and tree checks, `CustomGadgetComp`
(`initCustomGadgetInfo`, `updateCustomGadgetInfo`, `toClient`, `toBin`) and the tree check
moved to world-gadget's `custom_tree.rs` (world-home's furniture edit reads it there). The
request has no command id in either schema (client recovery), so the console's `vintage booth`
drives the handler; nothing in the 7.2 client sends it.

```rust
// open-shen-resources: CustomSlotRow gains
pub init_parts_id: u32, // 7.2 `initPartsId`
// world-gadget custom_tree.rs gains
/// Official `convertCustomTreeInfo` alone: each node's parent is the root or an earlier node.
pub fn converts(nodes: &[TreeNode]) -> bool;
// world-gadget custom_gadget.rs
/// Official `CustomGadgetComp`, on every `CustomGadget` gadget.
#[derive(Component)] pub struct CustomGadgetTree(pub Vec<TreeNode>);
/// Official `initCustomGadgetInfo`: each slot's `initPartsId`, breadth first from the gadget.
pub fn default_tree(home: &HomeTables, gadgets: &GadgetTables, root: GadgetId) -> Vec<TreeNode>;
/// Official `updateCustomGadgetInfo`: the tree replaced, `GadgetCustomTreeInfoNotify` to viewers.
pub fn update_tree(world: &mut World, gadget: Entity, nodes: Vec<TreeNode>);
// feature-activity vintage_booth.rs gains, split out of `decorate_booth`
pub fn check_content_open(world: &World, player: Entity) -> Result<(), Retcode>;
pub fn check_edit_group(world: &World, player: Entity, group_id: GroupId) -> Result<(), Retcode>;
// open-shen-types: Retcode::GADGET_CUSTOM_COMBINATION_INVALID (831)
// game seam vintage.rs
/// Official `onVintageDecorateBoothReq`, every check in its order.
fn decorate(world: &mut World, player: Entity, req: &VintageDecorateBoothReq) -> Result<(), Retcode>;
/// The conversion, the slot named twice and `check_tree`, in official order.
fn check_booth_tree(home, gadgets, max_parts, root, nodes) -> Result<TreeParts, Retcode>;
```

```proto
message GadgetPartBin { ..; CustomTreePartBin custom_tree = 109; }  // world-gadget save
```

- A `CustomGadget` (63) gadget spawns with its saved tree, else the default: for each slot of
  the gadget config with an `initPartsId`, a node `{parent, initPartsId, slot}`; a part whose
  gadget is a `CustomGadget` has its own slots walked next. A slot row missing stops the walk.
  The appear's `SceneGadgetInfo.custom_gadget_tree_info` carries it; a persistent gadget saves it.
- Checks in official order: no opening `VINTAGE` `ACTIVITY_CLOSE`; content closed `FAIL`; no
  scene `555`, another's scene `512`; the entity no gadget `504`; no `CustomGadgetTree` `FAIL`;
  no deco row or the gadget's group not in `editGroupIdList` `FAIL`; the tree does not convert
  `FAIL`; two nodes with one slot identifier `FAIL`; `check_tree` refuses `831`
  (`CONST_VALUE_CUSTOM_GADGET_PARTS_MAX_NUM` parts); then 062's `decorate_booth` (items `609`,
  the booth closed `FAIL`); on success the gadget's tree is replaced and the node count reported.
- Tests (each against a `todo!()` first): resources `the_real_pack_custom_slot_rows_read_their_init_part`;
  world-gadget `custom_gadget.rs` `the_default_tree_walks_each_custom_part_breadth_first`,
  `a_custom_gadget_spawns_with_its_default_tree_and_shows_it`,
  `an_updated_tree_is_kept_and_shown_to_its_viewers`, `persist.rs`
  `a_custom_tree_part_round_trips_its_nodes_in_order`, `custom_tree.rs`
  `converts_needs_every_parent_earlier`, `a_node_reads_from_and_back_to_the_client_shape`;
  feature-activity `the_split_checks_refuse_a_closed_vintage_and_another_group`; game seam
  `vintage.rs` `a_booth_tree_is_refused_by_the_tree_checks_in_order`,
  `the_console_line_reads_the_booth_entity_and_its_nodes`. The scene and entity checks around
  them only run against a world with the booth loaded, so they stay with the in-game check.
- In-game, unticked under FEA-263: `vintage booth` on the booth gadget with five parts; the
  gadget shows them, `booth_data.gadget_id` is set and watcher 12016015 finishes.

### Vintage hunting, the gallery and the request (agent, FEA-340)

Official 3.4 `onVintageHuntingStartGalleryReq`, `onEnterScene`, `onPostEnterSceneEvent`,
`VintageHuntingGallery` (its three stage infos, `updatePlayerScore`, `onAvatarDie`, `onStop`,
`recycleGalleryResource`) and the three `onGalleryVintageHuntingStage*SettleEvent`s. The request
has no command id in either schema (client recovery), so the console's `vintage hunt` drives it.

```rust
// open-shen-resources: VintageHuntingRow gains
pub trial_avatar_id_list: Vec<u32>, pub group_bundle_id_list: Vec<u32>,
pub boar_score_list: Vec<u32>, pub watcher_ids: Vec<u32>,
// ActivityTables::vintage_hunting_monsters, `ActivityVintageHuntingMonsterExcelConfigData`
pub struct VintageHuntingMonsterRow { pub id: u32, pub monster_id_list: Vec<MonsterId> }
// world-scene: TransferReason::VintageHunting (87, ENTER_REASON_VINTAGE_HUNTING_TRANSFER)
// player-core: TrialGrant::VintageHunting (official grant reason 12, never saved)
// world-play gallery/vintage_hunting.rs, the GALLERY_TYPE_VINTAGE_HUNTING kind
pub enum HuntingStage { First(FirstStage), Second(SecondStage), Third(ThirdStage) }
#[derive(Component)] pub struct VintageHunting { pub stage_id: u32, pub stage: HuntingStage, end_s: u32 }
pub enum HuntingSettle { First(FirstStage),
    Second { capture_animal_num, total_num, animal_count_map, capture_no_battle_num, capture_type_num },
    Third { left_time_s, boss_weak_times, is_success } }
// SettleDetail gains VintageHunting { stage_id, settle: HuntingSettle }
// feature-activity vintage_hunting.rs gains (it does not link world-play, so its own shape)
pub struct HuntingSettled { pub stage_id: u32, pub info: scene_gallery_vintage_hunting_settle_notify::Info,
    pub capture_no_battle_num: u32, pub capture_type_num: u32, pub boss_weak_times: u32 }
/// Official `onGalleryVintageHuntingStage*SettleEvent`: watchers, the notify, then the record.
pub fn hunting_settled(world: &mut World, player: Entity, settled: &HuntingSettled);
// feature-activity group_bundle.rs: UnregisterGroupBundle gains `force` (official's second arg)
// game seam vintage.rs
/// Official `onVintageHuntingStartGalleryReq` after the activity checks: scene 3, the transfer.
fn start_hunting_gallery(world: &mut World, player: Entity, stage_id: u32) -> Result<(), Retcode>;
```

```proto
message VintageDetailBin { ..; map<uint32, VintageHuntingRecordBin> hunting_records = 13;
  uint32 boss_weak_times = 14; }
message VintageHuntingRecordBin { uint32 record_value = 1; bool is_finish = 2; }
```

- Request: `start_hunting`'s checks, the player's own world, scene 3, then official
  `checkCanStartGallery` for `GALLERY_TYPE_VINTAGE_HUNTING`: the stage's gallery row exists, no
  running gallery of the scene holds the player (world-play's `in_running_gallery`), and the
  Irodori master seam's `check_can_start` (the world's owner alone, no quest trial, no quest team
  lock, no scene team held). Every refusal answers `FAIL`: official collapses
  `checkCanStartGallery`'s 160, 159 and 171 here. Then a transfer to the row's `pointId` with
  reason 87; the stage waits on the player (official `transfer_context_`). On that transfer's
  `TransferFinished`, a waiting stage is taken: in scene 3 with reason 87 `check_can_start` runs
  again (official `initGallery`), and only when it passes does the gallery start for the player
  and the stage's `questTriggerId` count; with another reason the stage's gallery stops with
  `OWNER_LEAVE_SCENE`, interrupted.
- Not built, as official 3.4 does neither: a stop when another player enters
  (`VintageHuntingGallery` keeps `BaseGallery`'s empty `onPlayerEnter`, so the kind's
  `on_player_enter` stays `None`), and unregistering the bundles of an owner already gone at the
  settle (official `recycleGalleryResource` looks the owner up first and does nothing without
  one; the next login's `tryUnregisterHuntingGroupBundle` clears them, as below).
- The kind: the stage by the row whose `galleryId` is the gallery's (no row or a stage past 3
  refuses the start); stage 1 scores `add_timid_cnt`, `add_brutal_cnt` and `add_elite_cnt` times
  stage 1's `boarScoreList` (timid, brutal, elite) and counts them; stage 2 counts a
  `monster_id` (its first capture adds the monster's `ActivityVintageHuntingMonsterExcelConfig`
  type), `sneak_count` no-battle captures, and keeps `left_num` and `total_num` when sent;
  stage 3 adds `go_weak`. Every update resends the info; a non-zero `is_finish` stops it
  `FINISHED`. An avatar death of its player stops it `AVATAR_DIE`. The info oneof carries the
  stage's counts.
- Start and stop in the seam (official `onStart`, `recycleGalleryResource`): the trial in the
  row's `trialAvatarIdList` of the player's chosen avatar (official `getChooseAvatarGuid`, the
  traveller) is lent with reason 12 and is the scene team alone, and the row's bundles register
  under the activity; no opening vintage, no trial or a refused grant stops the gallery
  `INIT_FAILED`, interrupted. On the settle the bundles unregister forced, the team comes back
  and the trial goes, then the settle reaches 062.
- Official's team lock survives a scene entry, so a jump inside the gallery's scene while the
  trial is lent (a same-scene teleport or script jump) lends it again as the scene team, as the
  other lending features' joining hooks do.
- Login (official `VintageActivity::onLogin`'s `tryUnregisterHuntingGroupBundle`, skipped on a
  relogin): every hunting row's bundle still registered unregisters forced, so a gallery left by
  a logout, disconnect or crash keeps no stage group loaded. `GroupBundleReads` gains
  `is_relogin`, which the seam answers from the login kind.
- One departure: a hunting gallery whose id no stage row names is refused at `init`; official
  starts it and stops it `INIT_FAILED` at once, with no settle either way.
- Settle (any stop reason, the owner only, an opening unsettled vintage with an open stage):
  stage 1 moves `VINTAGE_HUNTING_SCORE` by the score; stage 2 `..._CAPTURE_NUM`,
  `..._CAPTURE_NO_BATTLE_NUM` and `..._CAPTURE_TYPE`; stage 3 adds the weak times to the
  activity's total, moves `..._FINISH_BOSS` and `..._FINISH_BOSS_IN_TIME` (the left seconds) on
  a success and `..._BOSS_GO_WEAK` by the total. The notify's `is_new_record` compares the
  settle's value (score, captures, left seconds) with the record; `has_new_watcher` with
  `finished_watcher_num` and `total_watcher_num` when a row watcher finished on this settle;
  then the record keeps the max, the stage is finished and the info goes out.
- Watcher steps (061 leaves): score, capture number, no-battle number and type number: `Add(1)`
  once the value is at least `param[0]`; finish boss `Add(1)`; in time `Add(1)` with at least
  `param[0]` seconds left; go weak: at least `param[0]` weak times.
- Tests (each against a `todo!()` first): resources
  `the_real_pack_vintage_hunting_rows_match_the_7_2_data` gains the lists and monster rows;
  world-play `vintage_hunting.rs` `the_first_stage_scores_each_boar_kind`,
  `the_second_stage_counts_captures_types_and_sneaks`, `the_third_stage_adds_weak_times`,
  `is_finish_stops_the_gallery_finished_with_its_settle`,
  `an_avatar_death_stops_it_and_settles_the_counts`,
  `a_hunting_gallery_without_a_stage_row_does_not_start`; feature-activity
  `a_first_stage_settle_keeps_the_best_score_and_notifies_a_new_record`,
  `a_settle_finishing_a_row_watcher_reports_the_watcher_counts`,
  `a_third_stage_settle_adds_weak_times_and_counts_a_success`,
  `a_second_stage_settle_records_its_captures`,
  `a_settle_of_an_unopened_stage_or_closed_vintage_does_nothing`,
  `the_detail_shows_each_stage_record`,
  `a_login_forces_out_every_held_hunting_bundle_and_a_relogin_keeps_them`,
  `a_login_leaves_a_hunting_bundle_nobody_holds`; player-watcher
  `the_vintage_hunting_triggers_are_leaves_the_activity_reports`; player-core
  `a_vintage_hunting_grant_claims_reason_12_and_is_never_saved`; world-scene
  `reason_codes_match_the_enter_reason_values`; game seam
  `the_lent_trial_is_the_listed_one_of_the_chosen_avatar`,
  `each_stage_settle_reaches_the_activity_in_its_notify_shape`,
  `the_console_line_reads_the_booth_entity_and_its_nodes`,
  `a_jump_inside_the_hunting_scene_lends_the_trial_again_and_one_out_does_not`,
  `a_hunting_start_outside_scene_3_or_the_owners_solo_world_or_with_a_team_held_fails`,
  `a_hunting_start_by_a_guest_in_a_running_gallery_or_without_its_gallery_row_fails`,
  `a_hunting_arrival_the_checks_refuse_starts_nothing_and_one_they_pass_starts_it`. The
  transfer and the stop on another jump need a loaded scene 3 and stay with the in-game check.
- In-game, unticked under FEA-340 with `blocked: client recovery`: nothing in the 7.2 client
  sends the request.

### Vintage market (`vintage_market.rs`, agent, FEA-341)

Official 3.4 `VintageActivity`'s market, cut to what the 7.2 client can reach. The store play
(`VintageMarketStartStorePlayReq`, `VintageMarketFinishStorePlayReq`), the trader delivery
(`VintageMarketDeliverItemReq`) and the store strategy and slot requests
(`VintageMarketStoreChooseStrategyReq`, `VintageMarketStoreViewStrategyReq`,
`VintageMarketStoreUnlockSlotReq`) have no 7.2 command id (PRO-175, client recovery); they are
built on the base schema under "Vintage market store" with everything only they change (store
rounds, attributes, strategies, env and npc events, help skills, dividends, coins B and C), and
this section keeps the bargain half. The 7.2 `VintageMarketInfo` maps
three fields only: `open_store_list` (7), `deal_info` (2) and `bargain_info_map` (4); the content
flags, rounds and lists the base schema carries are client recovery too. What the client can
reach is the bargain half: the market's bargain quests (058's bargains, `BargainOfferPriceReq`
mapped) pay coin A, which meets `NEW_ACTIVITY_COND_VINTAGE_MARKET_COIN_A` (2016024, 32000, the
"raise money" cond of market stage 1) and moves the `TRIGGER_VINTAGE_MARKET_COIN_A` watchers.

```rust
// open-shen-resources, ActivityTables::vintage_bargains, keyed by `bargain_id`
pub struct VintageBargainRow { pub bargain_id: u32, pub quest_id: MainQuestId,
    pub quest_item_id: ItemId, pub fail_coin_num: u32 }
// open-shen-resources, ActivityTables::vintage_deals, keyed by `item_id`
pub struct VintageDealRow { pub item_id: ItemId, pub trader_config: Vec<VintageTraderDemand> }
pub struct VintageTraderDemand { pub id: u32, pub num: u32 }
// kind.rs, ActivityKind
/// Official `fillActivityCoinInfo`: the record's activity coins by virtual item id.
pub coins: fn(&World, Entity, ActivityId) -> BTreeMap<u32, u32>,
// info.rs
/// Official `notifyActivityCoinInfo`.
pub(crate) fn send_coin_info(world: &mut World, player: Entity, activity: ActivityId);
// vintage_market.rs
pub(crate) fn on_bargain_finished(world: &mut World, event: &BargainFinished);
pub(crate) fn on_parent_quest(world: &mut World, event: &ParentQuestStateChanged);
pub(crate) fn coins(world: &World, player: Entity, activity: ActivityId) -> BTreeMap<u32, u32>;
pub(crate) fn coin_a_met(detail: &VintageDetailBin, item: &ActivityCondItem) -> bool;
pub(crate) fn market_info(data: &ResourcePack, detail: &VintageDetailBin) -> VintageMarketInfo;
```

State in `VintageDetailBin`: `coins` (field 8, official `activity_coin_map_`, by virtual item
id) and `bargains` (field 9, official `bargain_price_map_`, by bargain id:
`VintageBargainBin { price, rewarded }`).

- 017 reads `VintageMarketBargainExcelConfigData` (3 rows) and `VintageMarketDealExcelConfigData`
  (11 rows). The bargain table's columns are scrambled in 7.2; hk4e-sources'
  `VintageMarketBargainExcelConfig` gives the 3.4 names `bargain_id`, `quest_id`,
  `quest_item_id` and `fail_coin_num`, placed by value against `BargainExcelConfigData`: the
  `OEOGFELFNOD` values 7 to 9 are bargain ids whose own `questId` matches the row's `questId` and
  whose `itemId` matches `HEIFLGOBHPF`; `HMAMKCBOLJC` (3000, 7000, 6000) is the fail coin. The
  deal table is named (`itemId`, `traderConfig` of `id`, `num`, `price`); an empty trader slot
  (no `id`) is dropped. `price` serves the delivery only, so it is not read.
- On 058's `BargainFinished`, with a `VINTAGE` record opening (official registers its observers
  only then) and a bargain row of that id: official `onBargainFinishEvent` records the price, the
  player's bag count of the row's `quest_item_id` on a win (058 pays the bargain's item before the
  event) and `fail_coin_num` on a loss, not rewarded. A bargain already recorded keeps its first
  price, logged at `debug!`. No row: nothing.
- On 058's `ParentQuestStateChanged` to `Finished`, with a `VINTAGE` record opening: official
  `onFinishParentQuestEvent`. The bargain row whose `quest_id` is the parent quest; its recorded
  bargain not yet rewarded adds the price to coin A (148, official
  `ITEM_VIRTUAL_VINTAGE_MARKET_COIN_A`, `addActivityCoin`), refused on overflow as official
  `checkAddActivityCoin` (logged at `warn!`, nothing marked). Then the bargain is rewarded, the
  new coin A total is reported to `TRIGGER_VINTAGE_MARKET_COIN_A` (061 leaf; the step adds 1 when
  the total is at least `param[0]`, official `VintageMarketCoinAWatcher`), the record's conds
  update, its `ActivityInfoNotify` and its `ActivityCoinInfoNotify` go out. A bargain not
  recorded or already rewarded logs at `debug!` and pays nothing. Official skips random parent
  quests; no bargain row names one. The coin is the activity's, not a bag item, so no item hint
  is sent (agent pick: official's `addItem` path for a virtual coin is not built here).
- `cond`: `NEW_ACTIVITY_COND_VINTAGE_MARKET_COIN_A` holds when `param[0]` is at most coin A; no
  param is unmet. `VINTAGE_STORE_ROUND` (`param[0]` below the store round) and
  `VINTAGE_STORE_ROUND_SETTLE` (inside a store settle) stay on the base's unknown reading, false,
  which is official's answer at store round 0.
- `ActivityInfo.activity_coin_map` (7.2 field 1208) is the owned `ActivityCoins` coins ("Activity
  coin map") overlaid by the kind's `coins` hook; the base hook is empty. `ActivityCoinInfoNotify` (7.2 command 2175) carries the activity, its schedule and the
  same map.
- `detail`'s `market_info`, official `marketToClient`: `deal_info.trader_item_info_map` by trader
  id, each trader's `available_item_list` its demands in item order with `count` the row's `num`
  less what was delivered; `bargain_info_map` each recorded bargain's `rewarded`; the store
  fields under "Vintage market store". The 7.2 message keeps three of them.
- Official opens the market and its stores with `NEW_ACTIVITY_ACTION_VINTAGE_OPEN_MARKET_CONTENT`,
  `VINTAGE_OPEN_MARKET_SHOP` and `VINTAGE_OPEN_MARKET_SHOP_CONTENT` `meetExec`s
  (`079#activity-schedules-and-conditions`); the pack's cond overlay carries them for conds
  2016023 to 2016033, and "Vintage market store" runs them.
- Tests (each against a `todo!()` first): resources
  `a_vintage_bargain_row_reads_its_scrambled_keys`,
  `a_vintage_deal_row_drops_its_empty_trader_slot`,
  `the_real_pack_vintage_market_rows_match_the_7_2_data`; `vintage_market.rs`
  `a_won_bargain_pays_its_leftover_coin_when_its_parent_quest_finishes`,
  `a_lost_bargain_pays_its_fail_coin`, `a_parent_quest_pays_only_a_recorded_bargain_and_only_once`,
  `a_bargain_finished_twice_keeps_its_first_price`,
  `a_bargain_without_a_row_or_an_open_vintage_records_nothing`,
  `the_coin_a_cond_meets_once_coin_a_reaches_it`,
  `a_coin_a_watcher_moves_once_the_total_reaches_it`,
  `the_detail_lists_trader_demands_and_recorded_bargains`,
  `coin_a_is_virtual_item_148_in_the_base_schema`; the save round trip rides on a relog in the
  first test.
- In-game, unticked under FEA-356: the gate trace shows the coin and the cond after the three
  bargain quests (70518, 70522, 70523). The 7.2 Events Overview draws no `VINTAGE` page (R12-1),
  so the checks read packets.

### Vintage market store (`vintage_store.rs`, agent, FEA-341)

Official 3.4 `VintageActivity`'s store play, trader delivery, npc events, help skills and
dividends (`marketStartStorePlay`, `marketFinishStorePlay` with `calcStoreEffect` and the four
`doEffectOn*`, `updateStoreRound`, `calcStoreRoundAimAttr`, `updateEnvEventData`,
`updateNpcEventData`, `marketStoreUnlockSlot`, `marketStoreChooseStrategy`,
`marketStoreViewStrategy`, `internalOpenStore`, `initStoreHelpSkill`, `marketDeliverItem`,
`onCompleteTalkEvent`, `onOfflineOpExec`, `sendDividendByOfflineOp`, the market `execAction`
cases and conds), on the base schema: none of the six requests has a 7.2 command id (PRO-175,
banked q368, built on the assumed answer).

```rust
// open-shen-resources, excel/vintage_market.rs: ActivityTables::vintage_market
pub struct VintageMarketTables { stores, rounds, attr_upgrades, attr_templates, attr_factors,
    events, env_events, npc_events, skills, help_skills, consts }
impl VintageMarketTables {
    pub fn max_round(&self) -> u32;                       // consecutive rounds from 1
    pub fn round_store(&self, round: u32, store: u32) -> Option<&VintageRoundStore>;
    pub fn attr_cost(&self, store: u32, attr: usize, level: u32) -> Option<u32>; // cumulative
    pub fn template_pool(&self, template: u32) -> Vec<u32>;
    pub fn attr_factor(&self, attr: u32) -> f32;          // the last row at or below, else 1
    pub fn round_events(&self, round: u32, kind: VintageEventKind) -> Vec<u32>;
    pub fn talk_event(&self, talk: TalkId) -> Option<(u32, RewardId)>;
}
pub enum VintageMarketEffectType { AttrAddFixed, AttrSubFixed, AimAttrAddFixed, .. }
// feature-activity, vintage_store_effect.rs: pure effect math over one store's settle
pub(crate) struct Buffed { pub base: u32, pub buff: i32 }   // an attr or aim and its effects
pub(crate) struct ReturnCoinB { pub returned: u32, pub displayed: u32 }
pub(crate) struct Income { pub fixed: u32, pub factor: f32 }
// vintage_store.rs
struct StoreSettle { store_id: u32, adds: Vec<u32>, attrs: Vec<u32>, cost: u32,
    reward_factor: f32, fixed_income: u32 }                 // attrs clamped to their max
pub(crate) enum VintageExec { CloseContent, OpenMarketContent, CloseMarketContent,
    FinishMarketContent, OpenStore(u32), OpenStoreContent, InterruptStoreContent(u32),
    FinishStoreContent, UnlockStrategyModule, UnlockHelpModule, RefreshHelpCd }
// vintage_market.rs
pub struct SendVintageDividend { pub from: Uid, pub to: Uid, pub schedule_id: u32, pub max_length: u32 }
pub fn receive_dividend(world: &mut World, player: Entity, from: Uid, schedule_id: u32);
pub(crate) fn check_coins(world: &World, player: Entity, item: ItemId, count: u32)
    -> Result<(), Retcode>;                                 // installed as player-core's check
// open-shen-player-core, item/grant.rs
pub struct VintageCoinCheck(pub fn(&World, Entity, ItemId, u32) -> Result<(), Retcode>);
```

```proto
message VintageDetailBin { ..; VintageMarketBin market = 13; }
message VintageMarketBin { content open and finish, trader deliveries, store content finish and
  interrupt, stores (attrs, aims, slots, strategies, random pools), round, round incomes, the
  previous coins B and C, round tips viewed, env events (last round), npc events (last round,
  finished), unlocked and viewed strategies, the strategy and help module flags, next help round,
  help skill, dividends (uid, result), dividend id, dividend reward count }
```

- Data: 017 reads the 7.2 market tables (the client carries all of them): stores, rounds, attr
  upgrade costs, random templates, attr factors, events, env and npc events, strategies, help
  skills and the const row. Scrambled keys, placed by value against official 3.4's
  `VintageMarket*` and `Market*` tables: template `ILHLPLCGKPH` (template id) and `EPDODKCPCPH`
  (attr adds), factor `PNMPILIKCEH` (attr value), event `AGNAJFOOLMF` (trigger param),
  `KFOGGEMLJFE` (effect type) and `HCKBELDPEND` (effect param); `attrLowLimitFacotrList` is
  spelled so. The upgrade row with no `id` is level 0; official's cost of level L is the sum of
  the single costs below L, and level 0 has no cost entry. Effect params read as `;` numbers at
  load. The deal row's `price` is now read.
- Coins: popularity (147) and A (148), B (149) and C (150) are the activity's (`coins` in the
  detail), official `isCoinTypeValid`; coin A's total reports `TRIGGER_VINTAGE_MARKET_COIN_A` on
  every add. Player-core classifies the four as applied virtual items, so a reward or watcher
  paying them lands on the opening vintage through `ItemsObtained`. Official
  `checkAddVirtualItem` refuses the whole grant up front: 860 (`ACTIVITY_CLOSE`) with no vintage
  opening, `FAIL` when an add would pass `u32` (`checkAddActivityCoin`); player-core's
  `check_grant` runs `check_coins` through `VintageCoinCheck`, as main's slab token check. A
  grant nobody checked still drops such coins at `debug!` or `warn!`.
- Execs (the 2016 conds' `meetExec`s): open and close market content and finish it set their
  flags; `OPEN_MARKET_SHOP` is `internalOpenStore` (row, not open twice, its `defaultCoin` of
  coin B, attrs and aims its defaults, slots 0, its aims rolled when the round is past 0);
  `OPEN_MARKET_SHOP_CONTENT` at round 0 moves to round 1 and rolls one help skill, else logs;
  `INTERRUPT_MARKET_SHOP_CONTENT` sets interrupt to `param == 0`, as official; finishing the store
  content reports `TRIGGER_VINTAGE_MARKET_CONTENT_FINISH` (061 leaf) the first time; the two
  module unlocks and `REFRESH_HELP_CD` (next help round 0). `CLOSE_VINTAGE_CONTENT` runs
  `closeContent`. Each sends the info; an opened store's coin B first sends
  `ActivityCoinInfoNotify`, as official `addActivityCoin`. A missing param fails the exec at parse.
- Checks: market play `VINTAGE_CONTENT_CLOSED` (10396), market content not open `FAIL`, away from
  the own world `MP_IN_MP_MODE` (1202); store play adds store content finished (10397),
  interrupted (10400), no open store `FAIL`.
- Rounds: the round ends past `max_round`; a round below it moves on and rolls every open store's
  aims: per store its round config's template pool (the saved remainder, else the template's
  rows shuffled), the first id taken and its adds summed onto the aims, any failure aborting all.
- Start: the round must be the current one and not past `max_round`; marks the round tips viewed,
  answers the round (only on success, as official) and previous coins, sends the info.
- Finish: official order. One op per open store, each open and named once; strategies within the
  store's slots, non-zero, unlocked and used once across stores; at most one help op, whose help
  skill has a row and whose round is at least the next help round (official only logs a
  non-friend). Per store: each attr's new level is its attr plus the add, cost the cumulative
  cost difference (both levels in the table, never negative), summed into the coin B cost;
  the effects (help skill, strategies, then active env events) on the actual attrs, then on the
  aims; an aim plus buff below 0 `FAIL`, an attr plus buff below 0 10402; an attr under
  `floor(aim * low factor)` lists the store as low (the request then fails 10398 with
  `low_attr_store_list`); else clamped to the max and finished when at least the unbuffed aim;
  then the return coin B and income effects; the reward factor is the income factor plus the
  round's `rewardFactor` when all three attrs finished, else 1. Income per store: the sum of
  each attr times its factor, times the reward factor, plus the fixed income; coin B income the
  round's `fixedIncome` plus that times `incomeFactor`; floored. Coin B cost checked, the adds
  checked, the cost paid, the previous B and C kept, the adds applied to the attrs, coins A and B
  (income plus the returned coin B) added, the round moved, the income kept, the help cooldown set
  and a dividend sent to the helper, the finished round's env and npc events opened
  (`VINTAGE_MARKET_EVENT_TRIGGER_ROUND` rows whose param is the finished round), the conds updated
  inside the settle (`VINTAGE_STORE_ROUND_SETTLE` holds), coin C's delta answered, the info sent.
  Official's delta includes the coin C the auto-grant coin A watchers pay in the same settle;
  here their grant lands after the reply (queued signals), so the delta adds the coin C of each
  auto-grant watcher that is finished but not yet marked (`coin_c_owed`).
- Env events last `duration` rounds from the round they open, dropped once past; npc events list
  while the round is at most their last round and not finished.
- Npc events (058's `TalkFinished`): a branch talk of an open, current, unfinished npc event pays
  the branch reward (its coins onto the activity, the rest granted), unlocks the event's
  strategies and finishes the event. `VintageMarketNpcEventFinishNotify` has no command id in the
  base schema, so it is not sent.
- Slots: one more slot costs the next `slotCost` of coin C. Strategies: the chosen ones replace
  each store's (a store not named clears); viewing adds unlocked ones to the viewed set.
- Delivery: market play checks, the trader's demands, each item named once, a positive count
  within the demand less what was delivered and held; pays `count * price` coin A, records the
  delivery, updates the conds, sends the info and the coins.
- Dividends: the helper's world gets `SendVintageDividend` (official `sendOfflineOp` with
  `max_length` the const row's `helpRewardCountLimit`); the game seam owns the friend check, the
  offline op and its delivery. The seam (`seam/activity.rs`) drops a dividend whose `to` is not a
  friend of `from`: official `sendDividendByOfflineOp` logs and sends nothing for a non-friend
  (the settle itself still succeeds; `checkUseHelpModule` only logs). The settling player's own
  uid is no friend, and neither is the server contact, so both are dropped; without this a client
  farms `helpReward` coin A. A friend gets the `VintageDividend` offline op (field 10), queued
  through multi as any other, and its handler runs `receive_dividend`. Not built: official's
  `max_length` queue cap, which `AddOfflineOpReq` has no field for. Tests
  `a_dividend_to_anyone_but_a_friend_of_a_player_here_is_dropped`,
  `a_dividend_handler_refuses_any_other_op`. `receive_dividend` is official `onOfflineOpExec`: settled or closed
  logs; another schedule logs; the result is 2 when the store content finished, 3 with
  `helpReward` coin A while under `helpRewardCountLimit`, else 1; the entry joins the list, the
  oldest dropped past `helpDisplayCountLimit`; conds and info. `VintageMarketDividendFinishNotify`
  has no command id in the base schema.
- Conds: `VINTAGE_STORE_ROUND` holds when `param[0]` is below the round, `VINTAGE_STORE_ROUND_SETTLE`
  inside a settle or once the store content finished.
- Info: every `VintageMarketInfo` field from the record, `is_help_in_cd` as official computes it
  (true when no help round is set or it is not above the round). The 7.2 message maps three
  fields, the rest is client recovery.
- Not built: the help skill's gift wish (`fillActivitySocialData`, `setGiftWish`,
  `getRecvGiftUids`, `sendHaveRecvGiftNotify`), stat logs and server log notifies, GM commands.
- Tests (the first build's feature-activity tests were written with the code, not seen failing
  first): resources `the_market_store_rows_read_their_scrambled_keys`,
  `the_attr_cost_of_a_level_sums_the_single_costs_below_it`,
  `the_attr_factor_is_the_last_row_at_or_below_the_attr`,
  `the_real_pack_vintage_market_store_tables_match_the_7_2_data`; `vintage_store_effect.rs` per effect
  type; `vintage_store.rs` exec, round, aim roll, start, finish (income, cost, low store, help,
  events), slot, strategy, view, conds; `vintage_market.rs` deliver, talk, dividend, coin items;
  player-watcher `vintage_market_content_finish_is_a_leaf_the_store_reports`. Review fixes:
  `a_coin_grant_is_refused_up_front_without_a_vintage_or_past_u32`,
  `the_coin_c_delta_counts_what_the_coin_a_watchers_pay_in_the_settle`,
  `the_content_finish_watcher_s_popularity_reward_can_be_claimed`,
  `opening_a_store_sends_its_coin_b_once` and the start's round, seen failing first; the settle
  tests `an_attr_under_its_aim_settles_without_the_round_reward_factor`,
  `a_raised_attr_settles_clamped_to_its_max_and_keeps_the_raw_level`,
  `a_help_skill_s_aim_buff_never_finishes_an_attr_under_its_base_aim`,
  `an_open_env_event_raises_its_attr_in_every_store_s_settle` and
  `a_return_strategy_pays_a_finished_attr_s_raise_back_in_coin_b`, each seen failing against a
  deliberately broken settle (reward factor always, no clamp, buffed aim, no env effects, no
  returned coin B) before it was restored.
- In-game, unticked under FEA-341 with `blocked: client recovery` (none of the six requests has a
  7.2 command id): the store opens through the cond execs and its info, the round play, slots,
  strategies, delivery, npc events and dividends.

### Exhibitions (`exhibition.rs`)

Official 3.4 `PlayerExhibitionComp`, for 053's exhibition bindings (human, 2026-11-21: every
`ScriptLib` function; orchestrator, pending human review: the component lives here). Exhibition
values are per-player counters that activity and dungeon settles show and activity watchers
read; scripts write them by Lua key and read them by id.

```rust
pub struct ExhibitionId(pub u32);          // ids.rs
pub struct ExhibitionSeriesId(pub u32);    // ids.rs; an id's series is its row's, never id / 1000
#[derive(Component)]
pub struct Exhibitions(BTreeMap<ExhibitionId, ExhibitionValue>);   // on the player root
pub struct ExhibitionValue { pub replaceable: u32, pub accumulable: u32 }
pub enum ExhibitionField { Replaceable, Accumulable }
pub enum SeriesKind { Permanent, Activity(ActivityId), Dungeon(DungeonId) }
pub enum ExhibitionRefusal { UnknownKey(String), NotWriter(String), UnknownSeries(ExhibitionSeriesId),
    NotPermanent(ExhibitionSeriesId), PendingFull }
/// Installed by 053's binding crate; until then no player stands in a dungeon.
#[derive(Resource)]
pub struct ExhibitionReads { pub cur_dungeon: fn(&World, Entity) -> Option<DungeonId> }

pub fn series_kind(world: &World, id: ExhibitionId) -> Option<SeriesKind>;
pub fn check_lua_write(world: &World, key: &str, group: GroupId, group_tags: &[u32]) -> Result<(), ExhibitionRefusal>;
pub fn value(world: &World, player: Entity, id: ExhibitionId) -> ExhibitionValue;
pub fn add(world: &mut World, player: Entity, id: ExhibitionId, field: ExhibitionField, value: u32) -> bool;
pub fn add_by_key(world: &mut World, player: Entity, key: &str, field: ExhibitionField, value: u32) -> Result<(), ExhibitionRefusal>;
pub fn clear_replaceable(world: &mut World, player: Entity, id: ExhibitionId);
pub fn clear_replaceable_by_key(world: &mut World, player: Entity, key: &str) -> Result<(), ExhibitionRefusal>;
pub fn clear_permanent_series(world: &mut World, player: Entity, series: ExhibitionSeriesId) -> Result<(), ExhibitionRefusal>;
pub(crate) fn on_activity_started(world: &mut World, player: Entity, activity: ActivityId);
pub fn on_dungeon_entered(world: &mut World, player: Entity, dungeon: DungeonId);

/// Official `ExhibitionTemporaryData`: writes per uid and key, held until a play succeeds.
pub struct PendingExhibition(BTreeMap<Uid, BTreeMap<String, ExhibitionValue>>);
impl PendingExhibition {
    pub fn add(&mut self, uid: Uid, key: &str, field: ExhibitionField, value: u32) -> Result<(), ExhibitionRefusal>;
    pub fn flush(&mut self, world: &mut World, uid: Uid, player: Entity);
    pub fn is_empty(&self) -> bool;
}
```

- Both fields add (official `SAFE_ADD`, saturating). Replaceable is the per-run value scripts
  and refreshes clear; accumulable only grows, and only a whole series clear erases it. A read of
  an id never written is 0.
- The tables are official 3.4's, through 018's `ActivityTables::exhibition` (below). An id's
  series is its `PlayerExhibition` row's `seriesId` (official `getSeriesIdByExhibitionId`;
  10201041 is in series 10301, so `id / 1000` is wrong).
- A write lands only on an id of an active series (official `isInActiveSeries`): `PERMANENT`
  always, `ACTIVITY` while the activity `openParam` names has an opening record (`is_opening`),
  `DUNGEON` while the player stands in the dungeon `openParam` names (`ExhibitionReads`), an id
  with no row or a series with no row never. The call still succeeds, as official's does.
- A Lua key names every id whose `EXHIBITION_KEY_LUA` row carries it (official
  `getLuaKeyExhibitionSet`; `is_hunter` is 10101036 and 10102036). `add_by_key` and
  `clear_replaceable_by_key` work on each id of the key, each checked for an active series, and
  refuse a key with no id (`UnknownKey`). Server keys (`EXHIBITION_KEY_SERVER`) are not Lua keys.
- `check_lua_write` is official `checkLuaWriteExhibition`: the key's `ExhibitionLuaStorage` row
  must exist, and list the writing group in `groupIds` or share a tag with the group's
  `group_tag_list` (`groupTags`); otherwise `NotWriter`. 053's bindings call it with the frame's
  group before a key write, clear or held write. A storage row whose key names no exhibition
  passes the check; the write then finds no id.
- Series refresh (official `clearLastScheduleExhibitionData` from `BaseActivity::start` via
  `clear`): when a record opens (`open_activity`, before the kind's `on_start`), every
  `ACTIVITY` series of that activity with `refreshEachTime` loses all its values; a series
  without it keeps them across schedules. Official `onEnterScene` of a dungeon scene, not a
  re-enter: the dungeon's first `DUNGEON` series (`getSeriesIdByDungeonId`) has every held
  replaceable value zeroed (`clearSeriesExhibitionReplaceableData`). Official's restart builds a
  new scene, so it clears too. 053's crate calls `on_dungeon_entered` for each player
  world-dungeon's `DungeonStarted` lists (a new instance or a restart in place, before the
  groups load) and on world-scene's `EnteredScene` (also a player joining a running instance).
  Gap: the `EnteredScene` call runs at `PostEnterScene`, after the groups loaded, where official
  clears at `playerEnterScene`, before; a replaceable write from a group's load in between is
  zeroed here and kept by official. No 7.2 script writes one there.
- `clear_permanent_series` refuses a series with no row (`UnknownSeries`), one not
  `PERMANENT` (`NotPermanent`) or one no exhibition row names (`EmptySeries`, official's -1 for
  a series missing from `series_exhibition_map`), else erases every value of the series' ids
  (official `clearSeriesExhibitionData`).
- `PendingExhibition` holds keys, as official, and resolves them at the flush. `flush` adds the
  uid's held writes to that player, `add` on each id the key names (official
  `addValueByTemporaryData`), replaceable then accumulable, a zero skipped, and forgets them; a
  key with no id lands nothing. `add` refuses any write once 1000 uids are held, even for a held
  uid (`PendingFull`, official's `size <= 999` check before the insert). 053's binding crate
  keys one per challenge or gallery run; the play's end (official `flushTemporaryData`) flushes,
  on success, the play's players standing in its scene.
- Watcher triggers (official `triggerExhibition*ValueIncrease`, `watcher.rs`): every write that
  lands (an active series), `flush` included, reports to 061 through `report_with`, both kinds
  `Leaf` entries there. An accumulable write reports `ExhibitionChange { id, field, before,
  after }` to `TRIGGER_EXHIBITION_ACCUMULABLE_VALUE`, whose watcher with p0 equal to the id adds
  `after - before` (what the saturating add really added). A replaceable write reports to
  `TRIGGER_EXHIBITION_REPLACEABLE_VALUE_SETTLE_NUM`, whose watcher with p0 equal to the id adds 1
  when the write crossed p1 (`before < p1 <= after`); an empty p1 never counts. A clear reports
  nothing, as official. The accumulable kind is refreshable (official `refreshProgressImpl`): on
  add, a watcher with no progress takes the id's held accumulable value, installed with 061's
  `set_leaf_refresh` at world init. Tests: an accumulable write steps its watcher by what it
  added, a replaceable watcher counts each crossing, a late watcher starts from the held value.
- Not built: the server-side writes (`ExhibitionServerTriggerType`, monster damage, element
  reactions; the mist trial settle's server keys are built under "Mist trial settle
  exhibitions") and settle scores, cards and lists:
  the score rows' display link and post-3.4 rows are still server-only
  (`079#exhibition-keys-series-and-displays`), and no 7.2 caller reaches the rest.
  `isDisuse` is loaded and unread, as official never reads it.

018's tables (`open-shen-resources` `server/exhibition.rs`, inside `ActivityTables` as
`exhibition: ExhibitionTables`), each optional, from the pack's official 3.4 rows:

```rust
pub enum ExhibitionKeyType { Server, Lua }            // EXHIBITION_KEY_*
pub struct PlayerExhibitionRow { pub id: u32, pub series_id: u32, pub key_type: ExhibitionKeyType,
    pub trigger_key: String, pub replaceable: u32, pub accumulable: u32, pub is_disuse: bool,
    pub param: Vec<String> }                          // Server/PlayerExhibition.json
pub enum ExhibitionSeriesType { Activity, Dungeon, Permanent }   // EXHIBITION_SERIES_*
pub struct ExhibitionSeriesRow { pub series_id: u32, pub series_type: ExhibitionSeriesType,
    pub open_param: u32, pub refresh_each_time: bool }   // Server/ExhibitionSeries.json
pub struct ExhibitionLuaStorageRow { pub id: u32, pub key: String, pub scene_ids: Vec<SceneId>,
    pub group_ids: Vec<GroupId>, pub group_tags: Vec<u32> }  // Server/ExhibitionLuaStorage.json
pub struct ExhibitionDisplayRow { pub display_id: u32, pub series_id: u32,
    pub cond_type: ExhibitionDisplayCond, pub params: Vec<ExhibitionDisplayParam> }
                                                      // Server/ExhibitionDisplay.json
pub struct ExhibitionTables { pub exhibitions, pub series, pub lua_storage, pub displays, .. }
impl ExhibitionTables {
    pub fn new(exhibitions, series, lua_storage, displays) -> Result<Self, PackError>;
    pub fn lua_key_exhibitions(&self, key: &str) -> &[u32];
    pub fn series_exhibitions(&self, series_id: u32) -> &[u32];
    pub fn lua_storage_of(&self, key: &str) -> Option<&ExhibitionLuaStorageRow>;
}
```

- Load refuses what official's `rewrite*` refuses: a non-zero `replaceable` or `accumulable`
  (official keeps both as initial values that must be 0), and a repeated id, series or display.
  A storage key listed twice is refused too (official `lua_trigger_key_map`). Lua trigger keys
  are trimmed (official `StringUtils::trim`); `groupTags` are number strings in the pack.
- Display rows (`EXHIBITION_DISPLAY_COND_*` with `EXHIBITION_DISPLAY_COND_PARAM_*` params) are
  loaded and typed for official `getDisplayValue`; nothing evaluates them until the score rows'
  display link is recovered (079).
- 7.2 constants: none kept. Every one of the 29 recovered key pairs and 7 series has its 3.4 row.
- Tests: resources `server/exhibition.rs` (rows read, a non-zero initial value refused, a
  repeated storage key refused, a key naming two ids, the write check by group, by tag and
  refused, the series lookup) and the real pack test (row counts, `is_hunter`'s two ids, series
  11601 permanent and 10401 a dungeon series). Feature-activity `exhibition.rs`: a key write lands
  on each id of the key whose series is active, a dungeon series takes writes only inside its
  dungeon, opening an activity record clears its `refreshEachTime` series and keeps the others,
  a dungeon entry zeroes its series' replaceable values only, the series is the row's, a pending
  key with no id lands nothing, a held key naming two ids lands on both, a permanent series no
  row names is `EmptySeries`. Script `exhibition.rs`: a key write, clear or held write from a
  group the storage row lacks is -1 and writes nothing; one from a listed tag lands; an
  `EnteredScene` into a dungeon scene and a `DungeonStarted` with no scene entry both zero the
  dungeon series' replaceable values.
- In-game: FEA-287's nursery check reruns on the rows (group 133301110 is a writer of
  `Permanent_SumeruNurseryPlay_LevelCount`), a check that series 11401 starts over with a new
  schedule of its activity, and one that a restart of dungeon 7301 zeroes series 10401's
  replaceable values. FEA-288's check runs on the 3.1 Wind Maze galleries, the only 7.2
  `AfterSuccess` callers.

### Expedition challenges (`expedition.rs`)

For 053's `ExpeditionChallengeEnterRegion` and `FinishExpeditionChallenge` (human, 2026-11-21:
every `ScriptLib` function, building what each needs; the orchestrator's banked answer lets that
priority override this plan's no-per-activity-logic scope for calendar batches). The first entry
of `KINDS`: `NEW_ACTIVITY_EXPEDITION` (1301, activities 5017 and 5044 in 7.2), official
`ExpeditionActivity`'s daily challenge half. Its expedition paths (official `startExpedition`,
`recallExpedition`, `takeExpeditionReward`) are under "Expedition paths"; assists are not built.

`ActivityKind` gains two hooks, both no-ops in `base`:

```rust
/// Official `onLogin` of an opening, unsettled record, run after the login refresh.
pub on_login: fn(&mut World, Entity, ActivityId),
/// Official `onDailyRefresh`, run after the daily refresh's record refresh.
pub on_daily_refresh: fn(&mut World, Entity, ActivityId),
```

```rust
// expedition.rs
pub(crate) const KIND: ActivityKind;
/// Official `findOpenningActivity<ExpeditionActivity>`: the opening record of that kind.
pub fn opening_expedition(world: &World, player: Entity) -> Option<ActivityId>;
/// Official `onExpeditionChallengeEnterRegion`; never fails once the activity is found.
pub fn enter_region(world: &mut World, player: Entity, activity: ActivityId, group: GroupId,
    is_puzzle_finished: bool);
pub enum FinishRefusal { NoChallenge(GroupId), NotStarted(u32), Finished(u32), Grant(Retcode) }
/// Official `onExpeditionChallengeFinished`.
pub fn finish_challenge(world: &mut World, player: Entity, activity: ActivityId, group: GroupId)
    -> Result<(), FinishRefusal>;
```

State, in `ActivityRecord.detail` as `ExpeditionDetailBin` (this crate's `save.proto`):

```proto
message ExpeditionDetailBin {
  repeated ExpeditionChallengeBin challenges = 1;   // ascending id
  uint32 cur_challenge_id = 2;
  uint32 cur_challenge_group_id = 3;
  bool is_content_closed = 4;
}
message ExpeditionChallengeBin { uint32 id = 1; bool is_finished = 2; bool is_group_load = 3; }
```

- `on_start` is official `onPreStart` then `onStart`'s `tryRefresh`: one unfinished challenge per
  017 `ExpeditionChallengeExcelConfigData` row, then the challenge refresh.
- The challenge refresh is official `tryRefreshChallengeGroup`, skipped once the content closed
  or before the begin: today's row is the one whose `unlockTime / 24` equals the reset days
  crossed since the record's begin (054's `boundaries_crossed`; official counts from the
  server-only schedule row's begin, the calendar entry's begin here). Same group as the current
  one: nothing. Else today's challenge, if any, registers its group once (`is_group_load`) through
  058's `RegisterDynamicGroup` intent (`InitSuite::Keep`, revise level 0, scene 3, official
  `getMainWorldScene`), and becomes current. Past the last row nothing changes: the last
  challenge stays current, as official, which returns before touching it. Official looks the old
  group up by group id in a map keyed by challenge id, so it never unregisters a past day's group;
  past groups stay loaded until the content closes, as official.
- The content closes once `now` reaches the close time (below), checked first by the challenge
  refresh and by `on_login`. Official closes it through a server-only schedule exec
  (`NEW_ACTIVITY_ACTION_CLOSE_EXPEDITION_CONTENT`); the client's close time stands in.
- `on_login`: the close check, then every challenge with `is_group_load` registers again (046's registrations are world
  runtime state, official keeps them in the scene's save), then the challenge refresh, silent.
- `on_daily_refresh`: the challenge refresh, then the record's `ActivityInfoNotify`, as official.
- `on_settle` is official `closeExpeditionContent`, which the close check also runs: the content
  closes and every loaded challenge's group goes through `UnregisterDynamicGroup` with
  `GroupUnload::Now` (official `unregisterGroups(.., true)`). Official also sends the info there;
  every caller's own info follows (the settle's, the daily refresh's, the opened record's, the
  login's `GetActivityInfoRsp`), so the kind sends none. A record a new schedule replaces runs it
  too, so its groups do not stay registered.
- `detail`: `ExpeditionActivityDetailInfo` with each challenge by id (`open_time` is the begin
  plus `unlockTime` hours, official `getExpeditionChallengeOpenTime`), `cur_challenge_id`,
  `is_content_closed` and `content_close_time`, plus "Expedition paths"' list and count. The close time
  is official `calExpeditionContentCloseTime`, the reset that starts day `duration + 1` of the
  record's begin (`last_boundary` of the begin, then `duration` resets on), with `duration` the
  7.2 client's `CONST_VALUE_ACTIVITY_EXPEDITION_CONTENT_DURATION` (7) from 017's const values
  (client recovery, not 079). A pack without the const sends 0 and never closes early.
- `enter_region`: no row for the group, no challenge or a finished one only log; else the player
  gets `ExpeditionChallengeEnterRegionNotify { id, is_puzzle_finished }` (7.2: unmapped, so the
  gate drops it).
- `finish_challenge`: no row for the group, no challenge, or a finished one is refused. The
  challenge is then finished, before any reward check, as official. Past its open day (now at or
  after `open_time` and not on its reset day, official `isChallengeExpired`) it pays nothing and
  succeeds. A `rewardId` with no reward row refuses with `Grant(FAIL)`, the challenge kept
  finished, as official `checkGrantRewards`. Else 055's `check_grant` of the row's `rewardId` with `EXPEDITION_REWARD` (a refusal
  keeps the challenge finished), `grant`, then the record's `ActivityInfoNotify`. Not built:
  official's `ExpeditionChallengeFinishedNotify { id }` after it (the base schema gives it no
  command), the stat log. `unlockTopExpeditionPath` is under "Expedition paths".
- Tests (`expedition.rs`):
  `opening_an_expedition_lists_every_challenge_and_loads_the_first_days_group`,
  `no_expedition_opens_without_its_schedule`,
  `each_reset_day_loads_its_own_challenge_and_keeps_the_past_groups`,
  `login_registers_every_loaded_group_again`, `settling_unloads_every_loaded_group_now`,
  `entering_a_challenge_region_notifies_until_it_is_finished`,
  `finishing_a_challenge_pays_its_reward_once`,
  `finishing_past_the_open_day_pays_nothing_but_finishes`,
  `a_refused_grant_still_finishes_the_challenge`,
  `an_unknown_reward_refuses_the_grant_but_finishes`,
  `the_content_closes_on_the_reset_after_its_last_day`,
  `a_new_schedule_unloads_the_replaced_records_groups`, `the_detail_survives_a_relog`. In-game checks
  on `expedition.rs` (unticked).

### Expedition paths (`expedition_path.rs`, agent, FEA-259)

Read against official 3.4 `ExpeditionActivity` (`tryRefresh`, `removeExpiredExpeditionPath`,
`tryGenerateCandidatePathPool`, `tryFetchCandidatePath`, `checkAndDealWithFinishedPath`,
`startExpedition`, `recallExpedition`, `takeExpeditionReward`, `unlockTopExpeditionPath`,
`calcRewardLevel`) and `ActivityExpeditionExcelConfigMgr`. The 7.2 client has none of the four
requests. Base gives `ExpeditionStartReq` a command (488), so it leaves `stubs.rs` for a handler;
the recall, reward and assist list requests have one since FEA-259's assists (below), and 034's
`expedition start|recall|reward` console command reaches the first three.

017 reads four more 7.2 tables into `ActivityTables`: `ExpeditionPathRow` (`id`, `difficultyId`,
`superElement` as element codes, `levelRewardList`), `ExpeditionDifficultyRow` (`id`,
`needHours`, `minPlayer`, `maxPlayer`, `coef`, and the scrambled `GGFGHDCGOND` as the refresh
count: 7.2 scrambles both refresh counts and every 3.4 and 7.2 row holds them equal),
`ExpeditionBonusRow` (`avatarLevel`, `probability`) and `ExpeditionMarkRow`
(`ExpeditionActivityMarkerExcelConfigData`, ids only). The consts are the 7.2 client's:
`..._DAILY_COUNT_LIMIT` (4), `..._SUPER_ELEM_COEF` (2) and `..._2_PARAMS` slot 1 (`60,80`, official
`getActivityExpeditionRewardLevelVec`).

```proto
// ExpeditionDetailBin gains (official ExpeditionScheduleBin's path half)
  uint64 last_refresh_ms = 5;
  repeated uint32 candidates = 6;      // official candidate_path_id_list, in draw order
  repeated ExpeditionPathBin paths = 7;  // ascending path id
  uint32 expedition_count = 8;
  repeated uint32 history = 9;         // ascending; official history_path_id_list
  uint32 finish_count = 10;            // official expedition_finish_count
message ExpeditionPathBin {
  uint32 path_id = 1; uint32 mark_id = 2; uint64 refresh_ms = 3;
  int32 state = 4;  // the client's ExpeditionState
  uint64 start_ms = 5; repeated uint32 avatar_ids = 6; float bonus_probability = 7;
  uint32 challenge_id = 8;
}
```

```rust
// expedition_path.rs
/// Official `tryRefresh`'s path half, run by the kind's start, login and daily refresh.
pub(crate) fn refresh(world: &mut World, player: Entity, activity: ActivityId);
/// Official `startExpeditionTimer`: a 3 second wall timer running `finish_due`.
pub(crate) fn start_timer(world: &mut World, player: Entity);
/// Official `checkAndDealWithFinishedPath`.
pub(crate) fn finish_due(world: &mut World, player: Entity, activity: ActivityId);
/// Official `unlockTopExpeditionPath`, run by an in-time challenge finish.
pub(crate) fn unlock_locked(detail: &mut ExpeditionDetailBin);
pub(crate) fn path_infos(detail: &ExpeditionDetailBin) -> Vec<ExpeditionPathInfo>;
pub struct PathStart { pub path_id: u32, pub avatar_ids: Vec<AvatarId>, pub assist_uid: u32,
    pub assist_avatar_id: u32 }
pub fn start(world: &mut World, player: Entity, start: &PathStart) -> Result<(), Retcode>;
pub fn recall(world: &mut World, player: Entity, path_id: u32) -> Result<(), Retcode>;
/// The reward level paid.
pub fn take_reward(world: &mut World, player: Entity, path_id: u32) -> Result<u32, Retcode>;
pub(crate) fn on_start_req(world: &mut World, ctx: &HandlerCtx, req: ExpeditionStartReq)
    -> ExpeditionStartRsp;
```

- Refresh, official order: once `last_refresh_ms` is unset or on another reset day than now, it
  becomes now, `expedition_count` 0, every path refreshed on another day and still `NONE` or
  `LOCKED` goes, the candidates are drawn again and fetched. Started and finished paths stay.
- Candidate draw, skipped once the content closed: for each difficulty row, its refresh count of
  distinct random paths of that difficulty (difficulty 1 only from paths never drawn before, its
  history; none left only logs), all drawn paths join the history, then the candidates shuffle.
- Fetch: the marks no path holds, shuffled; each candidate not already a path takes the last free
  mark and leaves the candidates, as a `NONE` path refreshed now; a difficulty 1 path is `LOCKED`
  unless the current challenge is finished, and carries the current challenge id. It stops when
  the candidates or the marks run out.
- Timer and finish: login (and the kind's start) starts one 3 second wall timer per player, a
  runtime marker holding its id keeping it single; the kind's settle cancels it, as official
  `onSettle`. Each tick, and the login, finish every `STARTED` path whose start plus its
  difficulty's `needHours` has passed (no row or 0 hours: never); each finished path adds one to
  `finish_count`, as official `checkAndDealWithFinishedPath`. If any finished,
  `ACTIVITY_EXPEDITION_FINISH` watchers (061's leaf, no params) are set to the count, then the
  info goes out once. The leaf's refresh reads the opening expedition's count, as official
  `refreshProgressImpl`.
- Start, official order, every refusal `FAIL` (the handler's `ACTIVITY_CLOSE` without an opening
  expedition first): the content closed; the assist uid the player's own; no such path or not
  `NONE`; `expedition_count` at the daily limit; an avatar listed twice; no path or difficulty
  row; fewer avatars than `minPlayer` or more than `maxPlayer`; an avatar not owned, away on an
  avatar expedition (player-core's `AvatarExpedition`) or on another path; then an assist (uid
  and avatar both set), "Expedition assists" below. Then the path is `STARTED` now with the avatars, and its bonus probability is the
  difficulty's `coef` times the sum, per avatar, of the bonus row's probability at its level (the
  last row whose `avatarLevel` it reaches) times the super element coef when the avatar's
  element (its avatar row's depot's energy skill's `costElemType`, official
  `getAvatarInitElemType`) is one of the path's, else 1. `expedition_count` rises, the info goes
  out.
- Recall: `FAIL` when the content closed, no such path, not `STARTED`, or no path row. A start
  on today's reset day gives its count back. The path is `NONE` again, cleared; the info goes
  out.
- Reward: `FAIL` without the path, unless `FINISHED`, or without a path row. The level is the
  number of `60,80` thresholds the bonus probability times 100 (clamped to 0..=100, truncated)
  reaches; within `levelRewardList` that reward is checked (a refusal keeps the path) and granted
  with `EXPEDITION_REWARD` under `ACTIVITY_EXPEDITION_REWARD`. The path then goes, even with a
  level past the list (official pays nothing then), the candidates fetch again and the info goes
  out. No content close check, as official.
- An in-time challenge finish turns every `LOCKED` path `NONE` before its reward.
- Avatar expeditions: as official `onAvatarExpeditionStartReq`, player-core's `check_start`
  refuses (`FAIL`) an avatar any path of the opening expedition lists, right after the main
  avatar check. player-core cannot name this crate, so the kind installs
  `ExpeditionPathAvatars(holds_avatar)`, a world resource holding a plain function.
- The detail's `path_info_list` (path, mark, state, start in seconds, avatars, bonus probability,
  challenge) and `expedition_count`.
- Not built: the stat logs, the GM helpers.
- Tests (`expedition_path.rs`): `opening_draws_the_days_paths_onto_free_marks`,
  `a_difficulty_one_path_waits_for_the_days_challenge`,
  `a_new_day_keeps_started_paths_and_draws_again`,
  `a_start_takes_the_avatars_and_counts_against_the_day`, `a_start_is_refused_in_a_fixed_check_order`,
  `the_bonus_probability_weighs_level_and_element`,
  `a_started_path_finishes_after_its_hours`, `a_recall_frees_the_path_and_the_count`,
  `the_reward_pays_the_level_and_fetches_a_new_path`,
  `a_candidate_already_a_path_stays_a_candidate_and_takes_no_mark`,
  `the_reward_level_follows_the_thresholds`,
  `the_detail_lists_the_paths_and_the_count`,
  `each_finished_path_counts_and_moves_the_finish_watcher`,
  `a_settled_expedition_stops_its_timer_and_finishes_no_path`,
  `an_avatar_on_any_path_is_held_until_the_path_lets_it_go`; player-core
  `an_avatar_on_an_expedition_path_cannot_go_on_an_expedition`; 017 reads the four rows. In-game
  checks under FEA-259.

### Expedition assists (`expedition_path.rs`, agent, FEA-259)

[11-30-2026] Read against official 3.4 `ExpeditionActivity` (`startExpedition`'s assist part,
`isAssistAvatarInExpedition`, `checkAndDealWithFinishedPath`'s offline message,
`onExpeditionAssist`, `getExpeditionAssistInfoList`, `ExpeditionAssistRecordInfo`). The protocol
repository gives `ExpeditionRecallReq` (1976), `ExpeditionTakeRewardReq` (1977) and
`GetExpeditionAssistInfoListReq` (1978) base commands; their replies already had 487, 490 and
703. None has a 7.2 command id.

```proto
// ExpeditionPathBin gains
  uint32 assist_uid = 9; uint32 assist_avatar_id = 10; uint32 assist_costume_id = 11;
// ExpeditionDetailBin gains (official ExpeditionScheduleBin.assist_record_list)
  repeated ExpeditionAssistRecordBin assist_records = 11;  // oldest first, at most 100
message ExpeditionAssistRecordBin { uint32 avatar_id = 1; uint32 assist_time = 2;
  uint32 target_uid = 3; string target_nick_name = 4; string online_id = 5; }
// transport's OfflineOp gains
  ExpeditionAssist expedition_assist = 9;  // the record's fields
```

```rust
pub struct PathStart { /* as before */ pub assist_brief: Option<FriendBrief> }
pub struct SendExpeditionAssist { pub to: Uid, pub record: ExpeditionAssistRecordBin }
pub fn add_assist_record(world: &mut World, player: Entity, record: ExpeditionAssistRecordBin);
```

- Start with an assist (uid and avatar both set): `ExpeditionStartReq` becomes an `on_notify`
  handler that asks the game for the friend's brief (`FetchFriendBriefs`, as the slab assist
  save; a failed fetch counts as no brief, as official reads the friend list's copy), then runs
  `start` with it. After the avatar checks, `FAIL` without the friend's brief, without that
  avatar in its showcase at a level above 0, or with that friend's avatar already on any path.
  The assist's showcase level joins the bonus sum like an own avatar's, its costume comes from the
  showcase, and the path keeps the assist uid and avatar. Deviation from official, which keeps the
  request's uid even without an avatar: only a checked assist is kept, so a start naming a
  stranger's uid alone pushes no record into the stranger's list (own-infrastructure security,
  on by default).
- A path finishing with an assist uid sends `SendExpeditionAssist`: the assist's avatar, the
  path's start in seconds, the player's uid and nickname, and an empty online id (a console
  account's, which no player here has). The game's `seam/activity.rs` queues it on the friend as
  the `ExpeditionAssist` offline op through multi's `offline.add`, so an offline friend gets it at
  the next login; the game's handler adds the record to the friend's opening expedition (none:
  dropped with a log), dropping the oldest past 100.
- `GetExpeditionAssistInfoListReq`: `ACTIVITY_CLOSE` without an opening expedition, else the
  records (avatar, time, nickname, online id). `ExpeditionRecallReq` and
  `ExpeditionTakeRewardReq` answer `recall` and `take_reward` (the reward level on success).
- Tests (`expedition_path.rs`): `an_assisted_start_lends_the_friends_shown_avatar_to_the_bonus`,
  `an_assist_needs_a_friends_shown_avatar_not_already_out`,
  `a_finished_assisted_path_tells_the_friend`,
  `an_assist_uid_without_its_avatar_is_neither_kept_nor_told`,
  `the_assist_list_keeps_the_newest_hundred`, `the_recall_and_reward_requests_answer_their_path`,
  `a_taken_reward_answers_the_level_paid`; game
  `offline_op_kind_numbers_match_the_oneof_field_numbers` and multi
  `op_kinds_are_the_oneof_field_numbers` cover op 9. In-game checks under FEA-259.

### Crystal link kind (`crystal_link.rs`, agent, FEA-255)

[11-30-2026] Read against official 3.4 `CrystalLinkActivity` (`onPreStart`, `execAction`,
`openLevel`, `enterCrystalLinkDungeon`, `verifyClientTeamInfo`, `createLevelDungeonAvatar`,
`initCrystalLinkEnterSceneAvatar`, `forceSetUpDungeonTeam`, `fillAbilityGroupVec`, the event
observers and `onDungeonSettle`) and `CrystalLinkGallery`. `CrystalLinkEnterDungeonReq` has base
command 304; the 7.2 client has none, and its `CrystalLinkBuffInfo` is empty, so the entry and the
dungeon notifies work for a base client only. Resources read the 7.2 level, difficulty, cond and
effect buff tables (`CrystalLinkTables`; difficulties by schedule and id; a buff row's group and
ability names) and the `OPEN_CRYSTAL_LINK_LEVEL` exec type.

```proto
// save.proto: ActivityRecordBin.detail of a crystal link (official CrystalLinkScheduleBin)
message CrystalLinkDetailBin { repeated CrystalLinkLevelBin levels = 1; uint32 difficulty_id = 2; }
message CrystalLinkLevelBin { uint32 level_id = 1; bool is_open = 2; uint32 best_score = 3;
  repeated CrystalLinkTeamBin teams = 4; }
message CrystalLinkTeamBin { repeated CrystalLinkAvatarBin avatars = 1;
  repeated CrystalLinkBuffBin buffs = 2; }
message CrystalLinkAvatarBin { uint64 avatar_id = 1; bool is_trial = 2; }
message CrystalLinkBuffBin { uint32 cond_buff_id = 1; uint32 effect_buff_id = 2; }
```

```rust
pub struct CrystalLinkRun { level_id, schedule_id, difficulty_id, upper_part,
    init_gallery_progress, teams: Vec<CrystalLinkTeam>, buffs_added: [bool; 2],
    scores: [u32; 2], normal_kills: [u32; 2], elite_kills: [u32; 2] }  // ActivityDungeon::CrystalLink
pub fn start_crystal_link(world: &World, player: Entity, req: &CrystalLinkEnterDungeonReq)
    -> Result<DungeonStart, Retcode>;
pub struct TeamBuffs { pub groups: Vec<String>, pub abilities: Vec<String> }
pub fn team_buffs(tables: &CrystalLinkTables, team: &CrystalLinkTeam,
    is_group: impl Fn(&str) -> bool) -> TeamBuffs;
pub fn alive_guids(world: &World, player: Entity, team: &CrystalLinkTeam) -> Vec<Guid>;
pub fn kill_score(param: &[String], ratio: f32, monster_id: u32) -> Option<(u32, bool)>;
pub fn kill(world: &mut World, scene: Entity, param: &[String], monster_id: u32)
    -> Result<Option<u32>, Retcode>;
pub fn settle_dungeon(world: &mut World, player: Entity, run: &CrystalLinkRun)
    -> Option<SettleDetail>;
pub fn team_set_up_check(world: &World, owner: Entity, scene: Entity, team_id: u32)
    -> Result<(), Retcode>;
pub struct SetUpCrystalLinkTeam { player, scene, team_id, init_gallery_progress }  // intent
```

- Start: a closed record of each of the schedule's levels; a level opens on the day of an exec
  naming it, else from its row's `openDay` (079 "Crystal link level opens and difficulties"),
  checked at the start, each login and each daily refresh (the info resent when one opened).
  The login also recalls copies a logout left (official `checkAndRecallDungeonAvatars`).
- Entry (`seam/crystal_link.rs`, official order): `ACTIVITY_CLOSE` without an opening crystal link
  (no level echoed), then `NOT_IN_SELF_SCENE` outside the own world, `MP_IN_MP_MODE` in co-op,
  `FAIL` inside a dungeon; `FAIL` for a level with no open record, a difficulty the schedule has no
  row for, or teams `verifyClientTeamInfo` refuses: not exactly two, a team of none or more than
  four, a trial the level does not lend or with no trial row, a formal guid the player lacks, an
  avatar in both teams, a cond picked twice in a team, or a cond or effect the level does not offer.
  The entry goes through `enter_activity_dungeon` at the difficulty's dungeon level, upper part
  first; once in, the teams and difficulty are saved and the info resent. Official `delAllBuffs` is
  not built.
- Copies: on joining the dungeon, every team avatar gets its dungeon-only copy once (a trial of
  grant reason 7, `TrialGrant::CrystalLink`, or a formal avatar's snapshot of
  `SnapshotKind::CRYSTAL_LINK`, official `AVATAR_SNAPSHOT_TYPE_NONE`), kept on the run; the
  fighting team's live copies are the entry team. Failing that, the copies go and the player's
  own team stays. Leaving the scene or logging out recalls them and drops the team groups. The
  activity's end recalls nothing, as official `onClear` only clears the levels; the kind does not
  set `lends`, which would sweep every `AVATAR_SNAPSHOT_TYPE_NONE` copy, other kinds' included.
  Official's full energy for the trial copies is not built.
- Team groups: a crystal link gallery's start adds the fighting team's groups to the player's
  avatars once per team: each buff's cond group, each effect group once. A group the pack lacks
  (the V3 buffs 37 to 54, 079 "Crystal link level opens and difficulties") adds its row's
  `abilityName`, the same name, as one ability on every copy (`AbilitySource::ActivityBuff`, the
  equal fallback), taken off with the groups.
- Team switch: Lua's `CrystalLinkDungeonTeamSetUp(team_id, {init_gallery_progress})` checks the
  run, the open level, the team index and a live copy of the team (-1 otherwise, as official, so
  the level's Lua fails the dungeon) and requests `SetUpCrystalLinkTeam`; the game drops the old
  team's groups, sends `CrystalLinkDungeonInfoNotify`, fields the new team's live copies led by
  the first, moves it to the scene's born point and switches the run.
  Official's `COMBAT_END_CRYSTAL_LINK_HALF_LEVEL_END` is not built (world-dungeon's
  `CombatEnd` lacks it).
- Gallery: a kill scores the normal map (param 0) or the elite map (param 1) times the
  difficulty's ratio for the fighting team and sends `GalleryCrystalLinkKillMonsterNotify` with
  the run's total; a buff id sends `GalleryCrystalLinkBuffInfoNotify` (`FAIL` without
  `is_buff_valid`); the gallery info carries the total. `CrystalLinkDungeonInfoNotify` goes out
  at each scene init finish.
- Settle (any result, the creator): the total score, a new record when above the best (kept),
  both kill counts; `TRIGGER_CRYSTAL_LINK_LEVEL_SCORE_REACH` adds 1 when the level's best reaches
  `param[1]`, `TRIGGER_CRYSTAL_LINK_TOTAL_MAX_SCORE_REACH` is set to the levels' summed bests;
  the info is resent.
- Not built: `CrystalLinkRestartDungeonReq` (no base command id) and official `restartDungeon`'s
  fresh run. The die prompt's replay is refused for the dungeon type (official
  `isSpecialReplayDungeon`), and world-dungeon refuses a reenter of a special replay dungeon too,
  so a reset in place never keeps a stale run's scores, team or buffs.
- Tests (`crystal_link.rs`): `two_teams_of_lent_trials_formal_avatars_and_offered_buffs_pass`,
  `a_team_count_size_or_unknown_avatar_is_refused`,
  `an_avatar_in_both_teams_or_a_repeated_or_unoffered_buff_is_refused`,
  `a_team_adds_each_cond_group_and_each_effect_group_once`,
  `a_group_the_pack_lacks_adds_its_rows_ability_instead`,
  `only_a_made_living_copy_counts_as_alive`, `a_team_set_up_refuses_an_all_dead_team`,
  `the_login_recalls_only_the_crystal_link_copies`,
  `the_crystal_link_ending_leaves_another_kinds_shared_kind_copy_alone`,
  `a_kill_scores_from_the_normal_then_the_elite_map_times_the_ratio`,
  `kills_count_for_the_fighting_team_and_a_switch_moves_to_the_other`,
  `a_level_opens_by_its_exec_day_or_else_its_open_day`,
  `the_start_lists_the_schedules_levels_open_from_their_day`,
  `an_entry_needs_an_open_level_and_the_schedules_difficulty`,
  `the_settle_keeps_the_best_moves_the_watchers_and_lists_the_kills`; resources
  `the_rows_read_their_7_2_shapes`, `a_schedule_lists_its_own_levels_and_difficulties`;
  script-feature-activity `team_set_up_needs_the_owners_open_level_run_and_a_live_team`;
  player-watcher `the_crystal_link_score_kinds_are_leaves_its_settle_reports` (both kinds are
  leaves the settle reports); world-dungeon
  `a_special_replay_dungeon_refuses_a_replay_and_a_reenter`; game
  `an_update_reads_a_kill_before_a_buff_and_the_table_uid_after_the_events`,
  `a_buff_update_needs_its_flag_as_a_boolean_or_a_number`. In-game checks under FEA-255. Without
  world-play the entry falls back to the `ACTIVITY_CLOSE` stub.

### Instable spray kind (`instable_spray.rs`, agent, FEA-401)

[12-03-2026] Read against official 3.4 `InstableSprayActivity` (`onPreStart`, `onLogin`,
`execAction`, `checkCondIsMeet`, `enterInstableSprayDungeon`, `internalEnterDungeon`,
`checkCanEnterDungeon`, `checkPlayerStatus`, `checkHasDuplicatedAvatar`, `createAvatars`,
`recordSelectedTeamInfo`, `onPostEnterSceneEvent`, `onDungeonSettle`), `InstableSprayGallery`
(`onStart`, `onStop`, `updatePlayerScore`, `updateCacheParams`, `initBuffState`, `updateBuff`,
`getMonsterScore`, `buffIdVecToAbilityGroupVec`, `notifyNextLevelInfo`, `toClient`) and
`InstableSprayReachScoreWatcher`. `InstableSprayEnterDungeonReq` has base command 915; the 7.2
client names the message but gives it no command id, its reply has neither, and
`InstableSprayLevelFinishNotify` (base 917) has no 7.2 name, so the entry, its answer and the
round notifies work for a base client only. `InstableSprayGalleryInfoNotify` has 7.2 id 23863.
Resources read the 7.2 stage and difficulty tables, the level's trial list and the buff's group
name, and the `OPEN_INSTABLE_SPRAY_STAGE` exec type.

```proto
// save.proto: ActivityRecordBin.detail of an instable spray (official InstableSprayScheduleBin)
message InstableSprayDetailBin { repeated InstableSprayStageBin stages = 1; }
message InstableSprayStageBin { uint32 stage_id = 1; bool is_open = 2; bool is_finished = 3;
  uint32 max_score = 4; repeated InstableSprayTeamBin teams = 5; }
message InstableSprayTeamBin { repeated InstableSprayAvatarBin avatars = 1; }
message InstableSprayAvatarBin { uint64 avatar_id = 1; bool is_trial = 2; }
```

```rust
pub struct InstableSprayRun { stage_id, difficulty, avatars: Vec<InstableSprayMember>,
    round: u32, scores: Vec<u32>, need_switch_team: bool }  // ActivityDungeon::InstableSpray
pub fn start_instable_spray(world: &World, player: Entity, req: &InstableSprayEnterDungeonReq)
    -> Result<DungeonStart, Retcode>;
#[derive(Component)] pub struct InstableSprayLevel { level_id, prev_score, score,
    score_ratio: f32, buffs: Vec<(u32, InstableSprayBuffTime)> }  // the gallery's cache
pub fn start_level(data: &ResourcePack, run: &InstableSprayRun) -> Option<InstableSprayLevel>;
impl InstableSprayLevel {
    pub fn add_kill(&mut self, param: &[String], monster_id: u32) -> Option<u32>;
    pub fn update_buff(&mut self, rolled: &[u32], buff_id: u32, time_s: u32, now_ms: u64) -> bool;
}
pub fn team_groups(data: &ResourcePack, level_id: u32) -> Vec<String>;
pub enum RoundEnd { Settle, Next(InstableSprayLevelFinishNotify) }
pub fn finish_round(data: &ResourcePack, run: &mut InstableSprayRun, score: u32) -> Option<RoundEnd>;
pub fn entry_notify(data: &ResourcePack, run: &InstableSprayRun)
    -> Option<InstableSprayLevelFinishNotify>;
pub fn settle_dungeon(world: &mut World, player: Entity, run: &InstableSprayRun, success: bool)
    -> Option<SettleDetail>;
```

- Start: a closed record of each stage row. A stage opens on the day of an
  `OPEN_INSTABLE_SPRAY_STAGE` exec naming it, else from its row's `openDay` (the 7.2 activity
  has no exec rows, `079#instable-spray-stage-opens`), checked at the start, each login and each daily refresh (the info resent
  when one opened); a cond's `OPEN_INSTABLE_SPRAY_STAGE` exec opens its stage too. The login
  also recalls copies a logout left. `FINISH_ANY_INSTABLE_SPRAY_CHALLENGE_STAGE` holds once any
  stage is finished. The detail lists every stage with its best, finished flag and teams.
- Entry (`seam/instable_spray.rs`, official order): no reply goes out, as the reply has no
  command. Refused without an opening instable spray (`ACTIVITY_CLOSE`), for no avatar or more
  than four, outside the own world (`NOT_IN_SELF_SCENE`), in co-op (`MP_IN_MP_MODE`), on a
  settled record or a stage not open, inside a dungeon, for an avatar twice (a trial by its base
  avatar, a formal one by its guid, an unknown trial or guid refused), then for a stage,
  difficulty or first level with no row, or an avatar the first level does not take (a formal
  guid the player lacks, a trial outside its `trailAvatarList`). The entry goes through
  `enter_activity_dungeon` into the stage's dungeon at the difficulty's `initialDungeonLevel`;
  once in, the team is kept as the stage's round 0 team and the info resent. Official
  `delAllBuffs` is not built.
- Copies: on joining the dungeon, each picked avatar gets its dungeon-only copy once (a trial of
  grant reason 10, `TrialGrant::InstableSpray`, or a formal avatar's snapshot of
  `SnapshotKind::INSTABLE_SPRAY`, official `AVATAR_SNAPSHOT_TYPE_NONE` like the crystal link's)
  and the live copies are the entry team; failing that the copies go and the player's team
  stays. Leaving the scene or logging out recalls them; the activity's end does not, as the
  crystal link's copies share the snapshot kind (official recalls by its own guid list). Each
  scene init finish sends the
  round's `InstableSprayLevelFinishNotify` (black screen skipped, the run's switch flag).
- Gallery (`GALLERY_TYPE_INSTABLE_SPRAY`): the start caches the round's level (the stage's
  `levelIdList[round]`), the earlier rounds' summed score, the difficulty's score ratio and the
  level's buffs at no time, and adds the level's buff groups to the player's team (none when a
  buff has no row, as official). A kill scores the normal map (param 0), else the special map
  (param 1), times the ratio, truncated; a 0 score is refused (-1), else the score grows and
  `InstableSprayGalleryInfoNotify` sends it plus the earlier rounds' to the gallery's players.
  A `buff_id` with `buff_max_time` sets a buff the last roll drew and the level lists to end that
  many seconds from now and resends the gallery info, which carries the shown score and each
  level buff's end and max times in ms. The stop drops the team groups; a Lua success or time up
  keeps the score as the round's, then the last round settles the dungeon as a success and any
  other sends the next level's notify (switch flag set) to the gallery's players.
- Settle (any result, the creator): the stage, difficulty and each round's score; on a success
  the stage is finished, a sum above its best is kept as a new record,
  `TRIGGER_INSTABLE_SPRAY_REACH_SCORE` adds 1 when `param[0]` is the stage and the sum reaches
  `param[1]`, and the conds are rechecked; the info is resent either way.
- Not built: `InstableSpraySwitchTeamReq`, `InstableSprayRestartDungeonReq` and
  `InstableSprayRestartDungeonRoundReq` (no base or 7.2 command id), so rounds after the first
  keep the round 0 team; official full energy and health of the copies; the GM stage calls.
- Tests (`instable_spray.rs`): `a_stage_opens_by_its_exec_day_or_else_its_open_day`,
  `the_start_lists_every_stage_and_opens_the_first_days`,
  `the_spray_ending_leaves_a_crystal_link_copy_alone`, `a_cond_exec_opens_its_stage_once`,
  `an_entry_needs_an_open_stage_a_difficulty_and_avatars_the_level_takes`,
  `an_avatar_picked_twice_or_unknown_is_refused`,
  `the_level_caches_the_rounds_level_ratio_and_earlier_scores`,
  `a_kill_scores_the_normal_then_the_special_map_and_refuses_zero`,
  `only_a_rolled_level_buff_takes_its_time`,
  `team_groups_need_every_buff_row`,
  `a_round_end_moves_to_the_next_level_and_the_last_settles`,
  `the_settle_finishes_the_stage_keeps_the_best_and_moves_the_watcher`,
  `a_failed_settle_lists_the_scores_and_finishes_nothing`,
  `any_finished_stage_meets_the_finish_cond`; resources `the_instable_spray_rows_read_their_7_2_shapes`;
  player-watcher `instable_spray_reach_score_is_a_leaf_the_settle_reports`. In-game checks under
  FEA-401.

### Mist trial reads (`mist_trial.rs`, agent, 053 batch 8)

For 053's `FailMistTrialDungeonChallenge` and `SetMistTrialServerGlobalValue` (the
every-`ScriptLib` priority overrides this plan's no-per-activity-logic scope for calendar batches,
orchestrator pick pending human review). No `MISTTRIAL` kind: both names read the record only.

```rust
/// Official `findOpenningActivity<MistTrialActivity>`: an opening `MISTTRIAL` record's schedule.
pub fn opening_schedule(world: &World, player: Entity) -> Option<ActivityScheduleId>;
/// Official `findLevelIdByScheduleIdAndDungeonId`, then the level row by its id.
pub fn level(data: &ResourcePack, schedule: ActivityScheduleId, dungeon: u32)
    -> Option<&ActivityMistTrialLevelRow>;
```

- `opening_schedule` walks the player's records in activity id order (official walks an unordered
  map) and takes the first opening one (`is_opening`) whose `NewActivityExcelConfigData` type is
  `NEW_ACTIVITY_MISTTRIAL`.
- `level` is the `ActivityMistTrialLevelDataExcelConfigData` row (017) with that `scheduleId` and
  `dungeonId`; official keys the pair at load and refuses a repeat, the 7.2 table has none.
- The rest of official `MistTrialActivity` (the kind, the entry request, its lending and the
  settle) is designed under "Mist trial kind and entry".
- Tests (`mist_trial.rs`): `opening_schedule_finds_an_opening_mist_trial_record_only`,
  `level_reads_the_row_of_the_schedule_and_dungeon`.

The floor level at the gallery start (official `MistTrialGallery::onStart`) needs world-play's
gallery and this crate's record, so the game seam (`seam/mist_trial.rs`) registers 051's
`GALLERY_TYPE_MIST_TRIAL` kind with an `init` that accepts and an `on_start`:

```rust
/// Official `MistTrialGallery::onStart`: the level row's key at 1 on the owner's team entity.
fn start_floor_level(world: &mut World, owner: Uid, scene: Entity) -> bool;
```

- The owner's opening schedule (`opening_schedule`), the gallery scene's `DungeonScene` dungeon
  and their `level` row; then the row's `serverGlobalValueKey` set to 1 on the owner's team
  entity in that scene through 044's `set_server_global_value`, which sends
  `ServerGlobalValueChangeNotify`. False, with nothing set, without the owner, off a dungeon,
  without the activity, the row or the team entity, as official logs and returns. It runs after
  the start lists' ability groups and before the `GalleryStart` group event, so the scripts'
  `SetMistTrialServerGlobalValue` overwrites it.
- Not built: official's `gallery_start_time` in the dungeon's mist trial context and its
  `GalleryMistTrialStartEvent` (watchers), which nothing reads here.
- Tests (`seam/mist_trial.rs`): `the_start_sets_the_floor_level_on_the_owners_team`,
  `the_start_sets_nothing_without_the_activity_or_off_a_dungeon`.

### Mist trial kind and entry (`mist_trial.rs`, agent, M8 sweep)

Read against official 3.4 `MistTrialActivity` (`toClient`, `isTrialLevelOpen`,
`onMistTrialSelectAvatarAndEnterDungeonReq`, `checkGrantDungeonAvatars`,
`createMistTrialMirrorAvatar`, `checkRecallDungeonAvatars`, `onLeaveSceneEvent`,
`onGallerySettleEvent`, `settleExhibitonData`, `sendMistTrialSettleNotify`) and its config
manager's `rewriteMistTrialData`. Replaces the "Not built" line of "Mist trial reads" where they
differ. 009 maps the reply, `MistTrialSelectAvatarAndEnterDungeonRsp`, at 7.2 26643 (base 1799).

```rust
// mist_trial.rs (feature-activity)
pub(crate) const KIND: ActivityKind; // detail, on_daily_refresh: send_info, lends MIST_TRIAL_ACTIVITY

/// Official `MistTrialSelectAvatarIndex`, in request order.
pub enum MistTrialPick { Trial(u32), Formal(Guid) }
/// Official `onMistTrialSelectAvatarAndEnterDungeonReq`'s checks; `owner` is the world's.
pub fn start_mist_trial(world: &World, player: Entity, owner: Uid,
    req: &MistTrialSelectAvatarAndEnterDungeonReq) -> Result<DungeonStart, Retcode>;
/// The picks' checks after the level's, over the held formal avatars and other trial avatars.
pub(crate) fn check_picks(data: &ResourcePack, level: &ActivityMistTrialLevelRow,
    picks: &[MistTrialPick], held: &Held) -> Result<Vec<MistTrialLend>, Retcode>;
/// Official `settleExhibitonData`'s level record, then `sendMistTrialSettleNotify`.
pub fn gallery_settled(world: &mut World, player: Entity, dungeon: DungeonId,
    settle: &MistTrialSettle);
pub struct MistTrialSettle { pub success: bool, pub duration_s: u32,
    pub team: Vec<MistTrialBestAvatar> }

// dungeon_context.rs
ActivityDungeon::MistTrial { level_id: u32, lends: Vec<MistTrialLend> }
pub enum MistTrialLend { Trial(TrialId), Formal(Guid) }
```

- `start_mist_trial`, in official order: no opening `MISTTRIAL` record is `ACTIVITY_CLOSE`; a
  player who is not `owner` is `NOT_IN_SELF_SCENE`; a level (`trial_id`, the level row's `id`)
  not of the record's schedule or not open is `FAIL`. The picks are
  `select_trial_avatar_id_list` when it is not empty, else `select_avatar_index_list` (a slot with
  no `detail` is `FAIL`); none or more than four is `FAIL`. A trial pick must be in the level's
  `trialAvatarIdList`, its `ActivityMistTrialAvatarDataExcelConfigData` row of the same schedule
  and that row's trial avatar row present (official's load map), else `FAIL`; a held trial avatar
  of the same avatar lent for another reason is `MIST_TRIAL_ALREADY_USING_TRIAL_AVATAR`. A formal
  pick of guid 0 is `FAIL`, one not held `CAN_NOT_FIND_AVATAR`, one whose avatar id no trial pick
  of the level stands for `FAIL`. A second pick of an avatar id is `FAIL`. The start is the
  level's dungeon with the context, no revise level.
- A level is open from its row's `openDay` of the schedule, standing in for official's
  `NEW_ACTIVITY_ACTION_OPEN_MIST_TRIAL_DUNGEON_CHALLENGE` execs (`079#mist-trial-level-execs`),
  unless the activity's conds carry that exec ("Mist trial level execs" under "Cond execs").
- The detail (official `toClient`): every level row of the record's schedule by id, with
  `level_id` the row id, `is_open`, `open_time` (the begin of its `openDay`), `first_pass_time`,
  `best_avatar_list` and an empty `best_hit_avatar`; resent at the daily refresh.
- The record (`MistTrialDetailBin`): per level, `first_pass_time`, the shortest success in
  seconds and the best avatars. Official keeps the shortest in exhibition
  `MIST_TRIAL_SHORTEST_SUCCESS_TIME`; the record keeps it too (see "Mist trial settle
  exhibitions").
- `gallery_settled`: with the record opening and the level of the schedule and dungeon, a
  success sets `first_pass_time` (now, once) and, when it is the first success or shorter than
  the shortest, the shortest and the best avatars (`team`); then `MistTrialSettleNotify`
  (`dungeon_scene_id` the level's dungeon id, as official, `first_pass_time`, `best_avatar_list`,
  an empty `best_hit_avatar`) whatever the outcome.
- Game seam: the request (`seam/activity_dungeon.rs`), answered with `trial_id` echoed, calls
  `start_mist_trial` with `WorldState.owner`, then `dungeon.rs`'s `enter_activity_dungeon` at
  `enter_point_id`. In `seam/mist_trial.rs`, on joining a scene whose context is `MistTrial` (after 057's
  `specified::enter_scene`), official `checkGrantDungeonAvatars`: the lent avatars again when any
  are held, else each pick in order, a trial one through player-core's `trial::grant` with
  `TrialGrant::MistTrial` (reason 4, never saved) and `GrantMode::Force`, a formal one through
  056's `mirror::snapshot` of kind `MIST_TRIAL_ACTIVITY`; then `set_scene_team` with them. One
  that cannot be lent takes the others back and leaves the player's team. Official
  `onLeaveSceneEvent`: leaving any scene with lent avatars takes every `MistTrial` trial avatar
  and `MIST_TRIAL_ACTIVITY` mirror back and drops the scene team. World-play's `GallerySettled`
  of a `GALLERY_TYPE_MIST_TRIAL` gallery to the dungeon's creator goes to `gallery_settled`, a
  success being `LuaSuccess` (official `GALLERY_STOP_LUA_INTERRUPT_SUCCESS`), with the
  creator's lent avatars as `team`.
- Player-core: `by_guid_with_trials` also finds the player's mirrors, so `set_scene_team` fields
  them and the team can switch to one, as 057 asks of the first kind that fields mirrors.
- Not built: the exhibition server keys of the settle (the best hit avatar, `try_times` and
  `FinishMistTrialDungeonEvent` are built under "Mist trial fight statistics"); the revive of a
  dead current avatar on a request made inside a mist trial dungeon; `delAllBuffs` at the start;
  `MistTrialFloorLevelNotify` on entry (no 7.2 command). The level watchers official adds at `openLevel` are the activity's
  own `watcherId` list in 7.2, which the base already registers.
- Tests (`mist_trial.rs`): `the_detail_lists_the_schedules_levels_open_from_their_day`,
  `a_start_refuses_a_closed_activity_another_world_and_a_shut_level`,
  `a_start_takes_trial_picks_of_the_level_and_formal_picks_they_stand_for`,
  `a_start_refuses_bad_counts_repeats_and_a_trial_held_for_another_reason`,
  `a_won_gallery_records_the_first_pass_and_the_fastest_team`,
  `a_lost_gallery_records_nothing_but_still_notifies`; 017's row test reads the new columns;
  player-core `a_mist_trial_grant_is_reason_4_and_never_saved`,
  `a_mirror_on_the_scene_team_is_fielded`. In-game checks on the seam's
  entry; the lending and recall are in-game only (testing.md).

### Mist trial fight statistics (`mist_trial.rs`, agent, M8 sweep E)

Read against official 3.4 `MistTrialDungeonStatProxy` (`init`, `onCreatureHurt`, `onMonsterDie`,
`onMonsterTriggerElementReaction`, `onGagdetStateChange`, `onChallengeFinish`,
`triggerEnergySkillEvent`, `updatePlayerStat`), `Avatar::onChangeHp`,
`MistTrialActivity::onMistTrialDungeonSettle`, `settleExhibitonData` and the two watchers
`MistTrialDungeonStatWatcher` and `FinishDungeonMistTrialStatWatcher`. Replaces the "Not built"
line of "Mist trial kind and entry" for the best hit avatar, `try_times` and
`FinishMistTrialDungeonEvent`, and that rule under "Stub rule for world-side activity play".

```rust
// world-combat mist_trial.rs: on the dungeon's scene entity
pub struct MistTrialStats { pub dungeon, pub owner, pub values: BTreeMap<Uid, BTreeMap<u32, u32>>,
    pub damage_borne: u32, pub reaction_counts: BTreeMap<u32, u32>, pub burst_count: u32,
    pub strongest_blow: u32, pub strongest_blow_avatar: Guid, pub settled: bool, .. }
pub struct MistTrialStatRaised { pub scene: Entity, pub uid: Uid, pub dungeon: DungeonId,
    pub stat_id: u32, pub delta: u32 }   // official updatePlayerStat's watcher trigger
pub fn enable(world: &mut World, scene: Entity, dungeon: DungeonId, owner: Uid, stat_ids: &[u32]);
pub fn settle(world: &mut World, scene: Entity);
pub(crate) fn on_reaction(world: &mut World, triggered: &ElementReactionTriggered); // world-combat's own event
pub fn on_gadget_state(world: &mut World, scene: Entity, gadget_id: u32, state: u32);
pub fn on_challenge_finished(world: &mut World, scene: Entity, index: u32, success: bool);

// feature-activity mist_trial.rs
pub struct StatDelta { pub dungeon: DungeonId, pub stat_id: u32, pub delta: u32 }
pub struct FinishedWithStats { pub dungeon: DungeonId, pub stats: BTreeMap<u32, u32> }
pub fn report_stat(world: &mut World, player: Entity, delta: StatDelta);
pub fn dungeon_settled(world: &mut World, player: Entity, level_id: u32, success: bool,
    stats: BTreeMap<u32, u32>);
pub struct MistTrialSettle { .., pub strongest_blow: u32,
    pub best_hit: Option<MistTrialBestAvatar> }
```

- 017 reads `ActivityMistTrialStatisticsListExcelConfigData` (`id`, `statName`, `param`) and the
  level row's `statisticsIdList`. A stat whose type 3.4 lacks (7.2's
  `HIT_MONSTER_BY_ATTACK_TAG`), or whose `param[0]` list is missing or fails to parse for a keyed
  type, is left out, as official `init` drops it. Keyed types: finish challenge (challenge
  indexes), kill by attack tag (tags), disable gear (gadget ids), reaction type num and reaction
  count (reaction codes; both also mark the reaction related).
- Counting, each through official `updatePlayerStat` (add to the player's value, then
  `MistTrialStatRaised`):
  - An avatar hurt (`SUB_AVATAR`, `SUB_MONSTER`, `SUB_GEAR`): a gear hurt whose attacker no
    monster tops counts attack by gear; a hurt of 0 or more counts be hurt; a monster or gadget
    attacker adds the damage to `damage_borne` (official's truncating `SAFE_ADD`). Counted after
    settle too.
  - A monster hurt by an avatar, or a gadget an avatar tops: a hit over the kept whole blow (a
    float compare) keeps the truncated hit and the avatar's guid.
  - A monster death: kill count for the scene owner, kill by attack tag for the killing avatar's
    player. World-combat's client-hit kills now carry the hit's attack tag, as official's.
  - A client-reported reaction on a monster (`ElementReactionTriggered`, from the
    `AbilityMetaTriggerElementReaction` meta, whose type 7.2 maps), as official only
    `metaHandleUpdateElementReaction` calls `onMonsterTriggerElementReaction`: a trigger whose top
    owner (or itself) is not an avatar counts nothing; else every reaction counts in
    `reaction_counts`, and a related one counts a type num stat once per reaction per player and a
    count stat every time. The server's own hit and freeze modifier reactions (`WatchedReaction`)
    feed only the watchers; that no reaction counts from both is CMB-85's in-game check.
    The 6.5, 6.6 and 7.0 clients leave the type unmapped, so their reactions count nothing
    (accepted: official relies on the reported type too, and 7.2 is the target client).
    An avatar trigger with no player counts nothing, where official still counts the stat by
    `Avatar::getUid`; left as is, unreachable in practice.
  - An owned avatar's HP rising (world-combat `write_hp`): recover HP by the truncated rise.
  - A gadget going to `GEAR_STOP` (202): its disable gear stats for every player in the scene.
  - A won challenge: its finish challenge stats for every player in the scene.
  - A cast of the caster's depot `energySkill`: element burst, and `burst_count`. Counted after
    settle too.
  - Everything but hurts and bursts stops once the dungeon settles.
- Game seam (`seam/mist_trial.rs`): the first joining of a `MistTrial` context scene enables the
  stats with the dungeon's creator as owner. `MistTrialStatRaised` for a player still in the scene
  reports `DUNGEON_MIST_TRIAL_STAT`; world-gadget's `GadgetStateChanged`
  (which now names the gadget entity) and world-group's `ChallengeFinished` feed the counts;
  `DungeonSettled` settles them, then calls `dungeon_settled` per settled player with their
  values; the gallery settle passes the strongest blow and the avatar that dealt it (when the
  player still holds it).
- `dungeon_settled` (official `onMistTrialDungeonSettle`): for a level of the opening schedule that
  is open, `try_times` + 1, saved; a success then reports `FinishedWithStats` to
  `FINISH_DUNGEON_WITH_MIST_TRIAL_STAT`.
- `gallery_settled` on a success also counts `success_times`; the first success, or a blow over
  the kept one, keeps `strongest_blow` and `best_hit_avatar`. The notify and the detail show the
  kept `best_hit_avatar`, an empty one before.
- Watchers (061 leaves): `DUNGEON_MIST_TRIAL_STAT` adds the delta when `param[0]` is the dungeon
  and `param[1]` the stat. `FINISH_DUNGEON_WITH_MIST_TRIAL_STAT` adds 1 when `param[0]` is the
  dungeon and the stat `param[1]` (0 when never moved) stands to `param[2]` as official
  `OrderingType` `param[3]` says (0 less, 1 equal, 2 greater, 3 less or equal, 4 greater or
  equal; any other never).
- Not built: kill shield count (official counts a monster weapon gadget's death; weapons have no
  life here), kill monster with shield (no avatar shield model), and the settle exhibition maps
  (7.2's settle notify has none). The exhibition server keys are built under "Mist trial settle
  exhibitions".
- Tests: world-combat `mist_trial.rs` (init keys and drops, avatar hurt, strongest blow, monster
  death, reaction kinds and counts, a reported reaction by an avatar's trigger only, burst, hits
  and a kill through the hit pipeline, settled gating, gear, challenge and heal), world-ability
  `reaction_source.rs` (a reported freeze reaches the stats through world-combat's registration),
  feature-activity `mist_trial.rs` (each ordering, the two watcher steps, try counts, the
  strongest blow record), 017's stat row and real-pack asserts.
  The seam wiring is in-game only.

### Mist trial settle exhibitions (`mist_trial.rs`, `exhibition.rs`, agent, FEA-253)

Read against official 3.4 `MistTrialActivity::settleExhibitonData`, `PlayerExhibitionComp`'s
`*WithParam` and `internalSet*` functions, and `rewritePlayerExhibitionExcelConfig`'s server
trigger cases. Replaces the exhibition parts of the "Not built" lines of "Exhibitions", "Mist
trial kind and entry" and "Mist trial fight statistics".

```rust
// resources server/exhibition.rs
pub enum ExhibitionServerTrigger { MistTrialShortestSuccessTime, MistTrialStrongestBlow,
    MistTrialLeastTakeDamage, MistTrialElementReactionCount, MistTrialElementBurstCount,
    MistTrialSuccess }
impl ExhibitionServerTrigger { pub fn from_key(key: &str) -> Option<Self>; }
impl PlayerExhibitionRow { fn trigger_params(&self) -> &[String]; }
impl ExhibitionTables {
    pub fn server_key_exhibitions(&self, param: u32, trigger: ExhibitionServerTrigger) -> &[u32];
    pub fn reaction_set(&self, id: u32) -> Option<&BTreeSet<u32>>;
}

// feature-activity exhibition.rs
pub(crate) fn server_replaceable(world: &World, player: Entity, param: u32,
    trigger: ExhibitionServerTrigger) -> Option<u32>;
pub(crate) fn server_accumulable_unset(/* as server_replaceable */) -> bool;
pub(crate) fn set_server_replaceable(world: &mut World, player: Entity, param: u32,
    trigger: ExhibitionServerTrigger, value: u32);
pub(crate) fn set_server_max_replaceable(/* as set_server_replaceable */);
pub(crate) fn add_server_accumulable(/* as set_server_replaceable */);
pub(crate) fn set_server_max_reactions(world: &mut World, player: Entity, param: u32,
    counts: &BTreeMap<u32, u32>);

// feature-activity mist_trial.rs
pub struct MistTrialSettle { .., pub damage_borne: u32, pub burst_count: u32,
    pub reaction_counts: BTreeMap<u32, u32> }
```

- The six triggers are a server row's trimmed `triggerKey`, their 3.4 excel names; any other
  server key is not built and its rows are skipped. A row's trigger list is `param[1..]`
  (official `trigger_param_list`; `param[0]` is the separate `trigger_param` column). Its first
  entry is the dungeon; the reaction count trigger's second, comma separated reaction codes
  (world-combat's `reaction_counts` codes), is the id's reaction set.
  Load refuses what official refuses: no dungeon or one that is not a number, a reaction count
  row with no reactions or a code that is not a number. The 3.4 rows key series 10701 (activity
  5054, dungeons 7106 to 7112) and 11801 (activity 5114, dungeons 8301 to 8307).
- `server_replaceable` (official `getReplaceableValueWithParam`): the replaceable value of the
  one id the key names; 0 when it names several, none when it names no id (official reads 0
  there too; the settle falls back to the record on none). No series check, as official.
  `server_accumulable_unset`: the key names an id and every one holds accumulable 0.
- `set_server_replaceable` sets the replaceable value, `set_server_max_replaceable` keeps the
  higher of it and the value; both only on an id of an active series, each reported to 061 as a
  replaceable write (before, after). `add_server_accumulable` is `add` of the accumulable field
  on each id (official `addSuccessTimesWithParam`); `add` returns whether the write landed.
- `set_server_max_reactions` (official `setMaxReplaceableDataByMapWithParam`): on each reaction
  count id of an active series, the sum of the counts of its reaction set replaces the value when
  higher. No watcher hears it, as official.
- `gallery_settled` on a success, after `success_times` + 1, with `first` meaning `Win::First`
  (the first success, or see the older record below), on the dungeon's keys in official order:
  shortest time set to `duration_s` when `first` or the held value is greater; least damage set
  to `damage_borne` when `first` or greater; strongest blow set to the higher when `first` or the
  held value is smaller; the reaction sums; the bursts set to the higher; success + 1
  accumulable. A loss writes nothing.
- The best team and best hit follow official: the team when the shortest time test passed
  (`is_shortest_duration`), the best hit when the strongest blow test passed, both read from the
  exhibition values. A key naming several ids reads 0, so there the team stays the first win's,
  as official. Where the dungeon's key names no id (a mist trial without rows, 079) the record's
  own shortest time and strongest blow stand in for the held value. A first win of 0 s stays the
  fastest either way. The record keeps both values in step with the team and the hit.
- A record that counted wins before its dungeon's exhibitions were written (a save from before
  the settle wrote them) would never pass the shortest or least damage test until a new
  schedule. When every success id of the dungeon still holds 0 the win counts as `Win::First`:
  each held best, the team and the best hit take that win, even when it is slower than the
  record's old best. Seeding from the record was not picked: it holds no least damage, bursts or
  reactions. In step, the success ids hold 0 only before the first win, so official play is
  unchanged.
- Game seam: `on_gallery_settled` fills the three new fields from the scene's `MistTrialStats`
  (`damage_borne`, `burst_count`, `reaction_counts`), 0 and empty without them.
- Each landed server write logs a debug line (id, before and after, or the accumulable add).
  7.2's `MistTrialSettleNotify` carries no exhibition and no 7.2 watcher names an id of series
  10701 or 11801, so the server log is where the values show.
- Not built: official's checks before the writes that the player stands in the gallery's dungeon
  and that the dungeon `isSettledAndSuccess` (the record skipped them before this too); the level
  row's `battleStatisticsData` and the rows of mist trials after 3.4
  (`079#mist-trial-exhibition-server-keys`).
- Tests: resources `server/exhibition.rs` (each trigger's name, a key's ids by dungeon and trigger
  with the reaction sets, a row without a numeric dungeon or reactions refused) and the real pack
  test (7106's shortest, 8307's two success ids, 10701012's reactions); feature-activity
  `exhibition.rs` (set and set max, a read needing exactly one id, writes only while the series'
  activity opens, the accumulable add, the reaction sum kept when higher and heard by no watcher,
  a set reported to the watchers) and `mist_trial.rs` (a won gallery's writes as official, a loss
  writes none, a first win of 0 s stays the fastest, the team from the held exhibition and the
  best hit from the record without rows, an older record's next win counted first). The seam
  wiring is a server log check (FEA-253).

### Lantern Rite, vintage presents and luminance stone stages

For 053's activity bundle play bindings (human, 2026-11-21: every `ScriptLib` function; the
orchestrator's banked answer lets that priority override this plan's no-per-activity-logic scope
for calendar batches). Three `KINDS` entries, each official's class cut to what 053 calls:

- `NEW_ACTIVITY_SEA_LAMP_2_4` (2402, official `LanternRiteActivity`, activity 2010 in 7.2):
  `lantern_rite.rs`, its Lua-use value.
- `NEW_ACTIVITY_VINTAGE` (3103, official `VintageActivity`, activity 2016): `vintage.rs`, the
  present half (seek presents), and `vintage_camp.rs`, the camp challenges' bundles (under "Group
  link bundles"). Hunting, the booth edit and market are not built and stay stubbed; the booth
  opening is under "Vintage booth opening and camp rewards".
  link bundles"). Hunting's and the booth edit's activity halves are under "Vintage hunting, the
  activity half" and "Vintage booth decorating, the activity half", their world halves not
  built; the market's bargain half is under
  "Vintage market", its store requests stay stubbed.
- `NEW_ACTIVITY_LUMINANCE_STONE_CHALLENGE` (2702, official `LuminanceStoneChallengeActivity`,
  activity 5079): `luminance.rs`, the stage track; the final gallery's best score is designed
  under "Luminance stone final gallery score".

`GetLunaRiteSacrificeNum` needs no kind: official counts the area's sacrifices, which only
`LunaRiteSacrificeReq` adds, and 7.2 gives that request no command id (and drops
`sacrifice_list` from `LunaRiteAreaInfo`), so every 7.2 answer is official's 0 (053). The 7.2
command id of `LunaRiteSacrificeReq`, if the client has one, is client recovery (009).

```rust
// lantern_rite.rs
pub(crate) const KIND: ActivityKind;
/// Official `LanternRiteActivity::lua_use_val_`: runtime only, 0 when the activity object is made.
#[derive(Component, Clone, Debug, Default)]
pub struct LuaUseValues(BTreeMap<ActivityId, u32>);
pub fn opening_lantern_rite(world: &World, player: Entity) -> Option<ActivityId>;
pub fn lua_use_value(world: &World, player: Entity, activity: ActivityId) -> u32;
pub fn set_lua_use_value(world: &mut World, player: Entity, activity: ActivityId, value: u32);

// vintage.rs
pub(crate) const KIND: ActivityKind;
pub fn opening_vintage(world: &World, player: Entity) -> Option<ActivityId>;
pub enum PresentRefusal { NoPresent(u32), NotOpen(u32), Taken(u32), Grant(Retcode) }
/// Official `VintageActivity::finishGroupsByPresentId`.
pub fn finish_present(world: &mut World, player: Entity, activity: ActivityId, present_id: u32)
    -> Result<(), PresentRefusal>;

// luminance.rs
pub(crate) const KIND: ActivityKind;
pub fn opening_luminance(world: &World, player: Entity) -> Option<ActivityId>;
pub enum StageRefusal { Closed, NotCurrent { current: u32, stage: Option<u32> } }
/// Official `LuminanceStoneChallengeActivity::finishStage`, the bundle already looked up.
pub fn finish_stage(world: &mut World, player: Entity, activity: ActivityId, bundle_id: u32)
    -> Result<(), StageRefusal>;
```

The three `opening_*` are `opening_of_type` of their type (official `findOpenningActivity`).

Lantern Rite:

- The value lives on the player as `LuaUseValues`, never saved: official keeps
  `lua_use_val_` on the activity object only (no `toScheduleBin` field), so a relog or a new
  schedule reads 0 again. `on_start` and `on_settle` forget the activity's value; a player
  without the component reads 0.
- No 7.2 script calls `SetLanternRiteValue`, so in 7.2 the value is always 0.
- Not built: projection, fireworks and every Lantern Rite request (stubbed). The salvage
  stages and their bundles are designed under "Lantern Rite salvage stages".

Vintage presents, state in `ActivityRecord.detail` as `VintageDetailBin` (this crate's
`save.proto`):

```proto
message VintageDetailBin {
  repeated uint32 open_stages = 1;      // ascending openOrder
  repeated uint32 taken_presents = 2;   // ascending presentId
  bool is_content_closed = 3;
}
```

- A present's stage is its 017 row's `openOrder`. Official opens a stage through the server-only
  exec `NEW_ACTIVITY_ACTION_OPEN_VINTAGE_PRESENT_STAGE` (`079#activity-schedules-and-conditions`);
  here a stage opens once the record's day index (1 on the begin's reset day) reaches the
  smallest `openDay` of its rows, the day the 7.2 client shows (agent pick). The stage refresh
  runs on `on_start`, `on_login` and `on_daily_refresh` (the last sends the record's
  `ActivityInfoNotify` when a stage opened), skipped once the content closed.
- Opening a stage registers the groups of each of its presents not taken through 058's
  `RegisterDynamicGroup` (revise level 0, `InitSuite::Keep`, official
  `registerGroups(groups, 0, 0)`), each in its own scene: 058's `WorldReads::group_scene`
  (official `getGroupSceneMap` through `getSceneIdByGroupId`), scene 3 when it knows none. Every
  7.2 present group is in scene 3 except present 14's second group 201004010 (scene 1004).
  `on_login` registers the open stages' untaken presents again, as the expedition does.
- `finish_present`: no row, a stage not open, or a present taken is refused. Then 055's
  `check_grant` of the row's `rewardId` with `VINTAGE_PRESENT` (`Grant(retcode)` keeps the
  present open, as official checks before it marks anything; an unresolved reward is
  `Grant(FAIL)`), `grant`, the present taken, the record's conds updated when its stage is now
  all taken (official `updateAllConds`), the record's `ActivityInfoNotify`, then its groups
  through `UnregisterDynamicGroup` with `GroupUnload::WhenOutOfRange`, one per scene (official
  `unregisterGroups(groups, false)`). Not sent: official's `VintagePresentFinishNotify`, which
  the base schema gives no command.
- `on_settle` is official `closeContent`: the content closes and every open stage's untaken
  presents' groups go through `UnregisterDynamicGroup` with `GroupUnload::Now`, one per scene.
- `cond`: `NEW_ACTIVITY_COND_FINISH_SEEK_PRESENT_STAGE` (57) holds when every param names a
  stage with rows whose presents are all taken; no params, a param that is no stage id, or a
  stage without rows is unmet (official walks every param); other types fall to the base.
- `detail`: `VintageActivityDetailInfo` with `present_stage_map` (every stage of the rows, keyed
  by `openOrder`: `stage_id`, `is_open`, `is_finish`, and `present_level_map` keyed by the
  present's place in its stage, 1 up by present id, official's `present_index`, each with
  `present_id`, `stage_id`, `is_open`, `is_finish`) and `is_content_closed`; each stage's
  `open_time` is official `getBeginTimeByOpenDay` of the lowest `openDay` of its rows, in
  seconds: the record's begin for day 1, else the reset starting that day (the begin's reset
  day, then `openDay - 1` resets on). The other maps are empty.

Luminance stone stages, state in `ActivityRecord.detail` as `LuminanceDetailBin`:

```proto
message LuminanceDetailBin {
  uint32 current_stage_id = 1;
  bool is_final_gallery_complete = 2;
  bool is_content_closed = 3;
}
```

- `on_start` is official `onPreStart`: the current stage is the lowest 017 stage id
  (`getInitialStageConfig`), 1 without rows.
- `finish_stage`: refused once the content closed or outside the window (`Closed`). The stage
  whose `bundleID` is the bundle must be the current one, else `NotCurrent` (a bundle no stage
  names compares as none). Then official `tryUpdateLuminanceStage`: at the final stage the final
  gallery completes once, below it the next stage id becomes current; on a change the record's
  conds update and its `ActivityInfoNotify` goes out. Official reads the final stage from the
  overall row's scrambled 7.2 field (`CNHGHCHNFJL`, 5); the highest stage id stands in, equal on
  the 7.2 rows (agent pick, no client field read).
- `on_login`, and `on_daily_refresh` before it sends: a record still at stage 0 (opened before
  this kind existed, or its detail unreadable) while its content is open gets the lowest stage,
  as `on_start` gives it; otherwise every finish would be refused as `NotCurrent`.
- `on_settle`: the content closes. `on_daily_refresh`: the record's `ActivityInfoNotify`, as
  official.
- `cond`: `CURRENT_LUMINANCE_STONE_CHALLENGE_STAGE` (49, current equals the first param),
  `LUMINANCE_STONE_CHALLENGE_STAGE_GREAT_EQUAL` (52, current at or above it),
  `LUMINANCE_STONE_CHALLENGE_FINAL_GALLERY_COMPLETE` (50).
- `detail`: `LuminanceStoneChallengeActivityDetailInfo` with `current_stage_id`,
  `is_final_gallery_complete`, `is_content_closed`, `best_score` 0.
- Official registers each stage's bundle through server-only execs
  (`079#activity-schedules-and-conditions`); here the current stage's bundle registers as
  designed under "Group link bundles".

Tests:

- `lantern_rite.rs`: `the_lua_use_value_reads_zero_until_set_and_is_never_saved`,
  `a_new_schedule_starts_the_lua_use_value_at_zero`.
- `vintage.rs`: `a_present_stage_opens_on_its_open_day_and_loads_its_groups`,
  `login_registers_the_open_untaken_presents_again`,
  `finishing_a_present_pays_it_once_and_unloads_its_groups`,
  `a_present_of_a_closed_stage_or_no_row_is_refused`,
  `a_full_bag_refuses_the_present_and_keeps_it_open`,
  `the_last_present_of_a_stage_meets_its_seek_cond`,
  `the_seek_cond_needs_every_stage_it_names_taken`,
  `settling_closes_the_content_and_unloads_the_open_presents_now`,
  `a_present_group_of_another_scene_registers_and_unloads_in_that_scene`,
  `the_detail_lists_every_stage_and_present`.
- `luminance.rs`: `a_started_record_is_at_the_lowest_stage`,
  `finishing_the_current_stages_bundle_moves_to_the_next_stage`,
  `a_bundle_of_another_stage_or_no_stage_is_refused`,
  `the_final_stage_completes_the_final_gallery_once`,
  `a_settled_record_refuses_the_finish`, `the_stage_conds_read_the_current_stage`,
  `a_record_without_a_stage_gets_the_lowest_at_login`,
  `a_record_without_a_stage_gets_the_lowest_at_the_daily_refresh`.

### Luminance stone final gallery score (`luminance.rs`, agent, M8 sweep E)

Read against official 3.4 `LuminanceStoneChallengeActivity`
(`onLuminanceStoneChallengeGallerySettleEvent`, `isFinalGalleryStartOrSettleValid`,
`tryRecordGalleryScore`) and
`LuminanceStoneChallengeReachScoreWatcher`. Replaces "The final gallery and its score are not
built" above for the score.

```rust
// luminance.rs
pub struct FinalGallerySettle { pub gallery_id: u32, pub final_score: u32,
    pub interrupted: bool, pub in_own_world: bool }
/// Official `onLuminanceStoneChallengeGallerySettleEvent`.
pub fn final_gallery_settled(world: &mut World, player: Entity, settle: &FinalGallerySettle);
```

```proto
message LuminanceDetailBin { ..; uint32 best_score = 4; }
```

- 017 reads `LuminanceStoneChallengeOverallExcelConfigData` (`id`, `activityId`,
  `finalGalleryId`); its scrambled final stage field stays unread, the highest stage id standing
  in as for `finish_stage`.
- `final_gallery_settled` keeps a score only when official's check passes: the record is opening
  and its content open, the activity's overall row exists, the current stage is the final one,
  the gallery is the row's `finalGalleryId`, the player is in their own world, and the settle is
  not a client quit before the final gallery completed. A score above `best_score` becomes it
  and reports `LUMINANCE_STONE_CHALLENGE_SCORE_REACH` (official
  `LuminanceStoneChallengeReachNewScoreEvent`); a valid settle then sends the record's
  `ActivityInfoNotify` (official `notifyClientData`), with or without a new best.
- The detail shows `best_score`.
- `LUMINANCE_STONE_CHALLENGE_SCORE_REACH` (061 leaf, 3 rows): adds 1 when the new best is at
  least `param[0]`.
- Game seam (`seam/luminance.rs`): world-play's `GallerySettled` carrying a luminance stone
  settle goes to `final_gallery_settled` for its player, `interrupted` on official
  `GALLERY_STOP_CLIENT_INTERRUPT`, `in_own_world` when the world's owner is that player.
- Not built: official `LuminanceStoneChallengeSettleNotify` (no command in the maintainer-supplied
  7.2 version dump).
- Tests: the score is kept only on a valid final settle, a lower score keeps the best, the step;
  017's row read and real-pack row. The seam route is in-game only.

### Group link bundles

For 069's `group_link` follow-ups: kinds register their own bundles from their own excel
(orchestrator answer, banked pending review), hear a bundle finish, and the base reads
`GROUP_BUNDLE_FINISHED`. This crate does not depend on 069; 032's `seam/exploration.rs` carries
each crossing.

```rust
// group_bundle.rs
/// Official `registerGroupBundle(bundle_id, activity_id)`; the seam runs 069's `register`.
pub struct RegisterGroupBundle { pub uid: Uid, pub bundle_id: u32, pub activity_id: u32,
    pub told: BundleTold }
/// The notify the seam sends once 069 takes it (official: `registerGroupBundle` answered 0).
pub enum BundleTold { Nobody, VintageCamp }
/// Mechanism 8; until the seam installs it no bundle is held or finished.
#[derive(Resource, Clone, Copy)]
pub struct GroupBundleReads {
    pub is_registered: fn(&World, Entity, u32) -> bool,
    /// Official `isGroupBundleFinish`: activity id, then bundle id.
    pub is_finished: fn(&World, Entity, u32, u32) -> bool,
}
/// Skips a bundle held or already finished under the activity, as official's kinds check first.
pub(crate) fn register(world: &mut World, player: Entity, activity: ActivityId, bundle_id: u32);
/// `register`, its intent carrying `told`.
pub(crate) fn register_telling(world: &mut World, player: Entity, activity: ActivityId,
    bundle_id: u32, told: BundleTold) -> bool;

// kind.rs: a new hook, a no-op in `base`
/// Official `GroupBundleFinishEvent` of an opening record, before the refresh.
pub on_group_bundle_finished: fn(&mut World, Entity, ActivityId, u32),

// lifecycle.rs
/// Official `GroupBundleFinishEvent`: every opening record's kind, then `onGroupBundleFinish`.
pub fn on_group_bundle_finished(world: &mut World, uid: Uid, bundle_id: u32);

// vintage_camp.rs
pub(crate) fn open_due_camps(world: &mut World, player: Entity, activity: ActivityId) -> bool;
pub(crate) fn on_bundle_finished(world: &mut World, player: Entity, activity: ActivityId,
    bundle_id: u32);
pub(crate) fn stage_map(data: &ResourcePack, detail: &VintageDetailBin, begin: UnixMillis,
    rules: DailyRules) -> BTreeMap<u32, VintageCampChallengeStageData>;
```

- `GROUP_BUNDLE_FINISHED` (34, 2 rows in 7.2) joins the base cond types: its first param is a
  bundle finished under the record's activity, whatever the schedule (069's finished set), read
  through `CondCtx::bundle_finished`; no param reads false, as official.
- `on_group_bundle_finished` runs on 069's `GroupBundleFinished`, which the seam routes here:
  each opening record's kind hook with the bundle id (official's per-activity observers), then
  official `PlayerActivityComp::onGroupBundleFinish`, the refresh and every cond, as a quest
  change does.
- `register` is the check official's kinds make before `registerGroupBundle` (Lantern Rite's
  `isGroupBundleRegistered` or `isGroupBundleFinish`): a bundle held, or finished under the
  activity, is skipped; otherwise `RegisterGroupBundle` goes out, and 069's own checks (the row,
  an open activity, not held) apply when the seam runs it.
- Luminance: the current stage's `bundleID` registers once the record's day index reaches the
  stage's `dayIndex` (the day the 7.2 client unlocks the stage; agent pick standing in for
  official's server-only execs), at `on_start`, `on_login`, `on_daily_refresh` and after
  `finish_stage` moves the stage, skipped once the content closed. The scripts finish the bundle
  themselves (`FinishGroupLinkBundle` beside `TryFinishLuminanceStoneChallengeStage`), and a
  finished bundle never registers again.
- Vintage camps, official `VintageActivity`'s camp challenges cut to their bundles:
  `ActivityVintageCampChallengeExcelConfigData` (017's `vintage_camps`) rows are camps, grouped
  into stages by `openStageId`, each a level keyed by `openOrder`. State in `VintageDetailBin`:
  `open_camp_stages`, `open_camps` and `finished_camps`, ascending ids. Official opens a stage
  and its first level with the server-only `NEW_ACTIVITY_ACTION_OPEN_VINTAGE_CAMP_STAGE` and
  registers that level's bundle with `NEW_ACTIVITY_ACTION_REGISTER_GROUP_BUNDLE`; here both run
  once the day index reaches the stage's lowest `openDay` (agent pick, as the present stages;
  every 7.2 stage's camps share one `openDay`), at `on_start`, `on_login` and
  `on_daily_refresh` (the last sends the info when a stage opened), skipped once the content
  closed. A stage without an `openOrder` 1 camp never opens, as official.
- `on_bundle_finished`, the kind's hook, is official `onGroupBundleFinishEvent`: a bundle no camp
  names, a camp of a stage not open, a camp not open, or a camp past the stage's highest finished
  `openOrder` plus one is ignored (logged). Otherwise the camp finishes, the stage's next camp
  (`openOrder` plus one, official's next row id in the same stage) opens and its bundle
  registers, told by `VintageCampGroupBundleRegisterNotify` once the register succeeds, and the
  record's `ActivityInfoNotify` goes out. Not sent: `VintageCampStageFinishNotify` (no command id
  in either schema), and official's `VintageFinishCampEvent` (its watchers are 061's). The camp's
  reward is its watcher's (under "Vintage booth opening and camp rewards").
- `detail`'s `camp_stage_map`, official `VintageCampChallengeStageData::toClient`: every stage of
  the rows by `openStageId` with `is_open`, `is_finish` (every camp of the stage finished),
  `max_finished_level` (the highest finished `openOrder`), `open_time` (official
  `getBeginTimeByOpenDay` of the stage's `openDay`, as the present stages) and `camp_level_map`
  by `openOrder`, each with `level_id` (the camp id), `stage_id`, `is_open` and `is_finish`.
- Lantern Rite: designed under "Lantern Rite salvage stages".

Tests:

- `cond.rs`: `group_bundle_finished_reads_the_activitys_finished_bundles`.
- `group_bundle.rs`: `a_held_or_finished_bundle_is_not_registered_again`,
  `a_finished_bundle_meets_its_cond_through_the_refresh`,
  `a_cond_resolved_through_its_group_meets_on_the_bundle_finish`.
- `luminance.rs`: `the_current_stage_registers_its_bundle_from_its_day`.
- `vintage_camp.rs`: `a_camp_stage_opens_on_its_open_day_with_its_first_camp_registered`,
  `finishing_a_camp_opens_and_registers_the_next_one`,
  `a_camp_out_of_turn_or_of_a_closed_stage_is_ignored`,
  `the_detail_lists_every_camp_stage_and_level`.

### Lantern Rite salvage stages (`lantern_rite.rs`, agent, M8 sweep)

Official `LanternRiteActivity`'s salvage half (`initSalvageInfoOnStart`, `openSalvageStage`,
`tryRegisterSalvageStageBundle`, `onGroupBundleFinishEvent`, `updateSalvageChallengeUnlock`,
`checkCondIsMeet`, `LanternSalvageStage::toClient`), cut to the stages, their group link bundles
and the detail. Rows from 017's `salvage` tables (`SalvageStageDataExcelConfigData`,
`SalvageChallengeDataExcelConfigData`).

7.2 ids, checked in the v72 mapping first: `LanternRiteActivityDetailInfo` reaches the client
inside `ActivityInfo` (7.2 field 365), with `stage_info_list` (field 2) and the
`SalvageStageInfo`, `SalvageChallengeInfo`, `SalvageBundleChallengeInfo` and
`SalvageScoreChallengeInfo` messages. `UpdateSalvageBundleMarkReq` and its response have no 7.2
command id, so official `clientRequestUpdateSalvageBundleMark` is unreachable and stays stubbed.

```rust
// lantern_rite.rs, beside the Lua-use value
pub(crate) const KIND: ActivityKind = ActivityKind {
    on_start,                       // forget the Lua-use value, open due stages
    on_settle: forget,
    on_login,                       // open due stages, no info sent, as the vintage kind
    on_daily_refresh: open_and_send,
    on_conds_rechecked: open_and_send,
    on_group_bundle_finished: on_bundle_finished,
    cond,                           // NEW_ACTIVITY_COND_FINISH_SALVAGE_STAGE
    detail,
    ..ActivityKind::base(NewActivityType::SeaLamp24)
};

// kind.rs: a new hook, a no-op in `base`
/// Official `updateAllConds` after a quest, quest var, bundle or reward change, conds first.
pub on_conds_rechecked: fn(&mut World, Entity, ActivityId),
```

`lifecycle.rs`'s `recheck` (quest state, quest global var, bundle finish, general reward take)
runs each opening record's `on_conds_rechecked` after `update_conds`.

State in `ActivityRecord.detail` as `LanternRiteDetailBin` (this crate's `save.proto`):

```proto
message LanternRiteDetailBin {
  repeated uint32 open_salvage_stages = 1;       // ascending stage id
  repeated uint32 finished_salvage_bundles = 2;  // ascending; land and sea, stage open
}
```

- Stages: one per `SalvageStageDataExcelConfigData` row. Each holds a land bundle challenge (if
  `landGroupLinkList` is not empty), a sea one (if `seaGroupLinkList` is not empty) and one
  challenge per `salvageChallengeIdList` id (7.2 key `BNEMHKEDABE`), by its row's `playType`:
  `CARRIAGE` and `ESCORT` are score challenges, `BOSS` a boss challenge. Official's challenge
  map is ordered by play type (`LAND` 1, `SEA` 2, `CARRIAGE` 3, `ESCORT` 4, `BOSS` 5), list order
  within a type; registration and the detail follow that order.
- A stage is finished once every bundle of its land and sea lists is in
  `finished_salvage_bundles` (official `updateSalvageChallengeUnlock`, which checks only those
  two). Derived, not stored: official sets `is_finished` lazily on the next bundle finish or
  `FINISH_SALVAGE_STAGE` check and never clears it, so the two agree; a stage with no land or sea
  bundle (7.2 stage 3) reads finished, as official's first check makes it.
- Unlocks, derived: land, sea and boss challenges are unlocked from the start; score challenges
  once their stage is finished (official unlocks every challenge of the stage then).
- Opening (agent pick, standing in for the server-only exec
  `NEW_ACTIVITY_ACTION_LANV2_OPEN_SALVAGE_STAGE`, `079#activity-schedules-and-conditions`): a stage
  not yet open opens once its row's `unlockCondId` cond row holds, evaluated directly with
  `eval_group` (7.2's `condGroupId` 201001 names a cond group, so the base evaluates 2010402 to
  2010404 only when the cond group table lists them). In 7.2: stage 1 on quest 4003912 finished, stage 2 from day 3 with stage 1
  finished, stage 3 from day 7 with stage 2 finished, each before day 19. A stage whose cond row is
  missing never opens. Checked at `on_start`, `on_login`, `on_daily_refresh` and
  `on_conds_rechecked`; the last two send the record's `ActivityInfoNotify` when a stage opened
  (official `notifyClientData`).
- Registering a stage (official `tryRegisterSalvageStageBundle`, at open and at its finish):
  every land, then sea bundle, then each unlocked challenge's `groupLinkId`, through
  `group_bundle::register`, which skips a bundle held or finished under the activity.
- `on_bundle_finished`, official `onGroupBundleFinishEvent`: a bundle of no stage's land or sea
  list, of a stage not open, or already recorded is ignored (logged). Otherwise it is recorded;
  when that finishes the stage, the stage registers again (its score challenges now unlocked)
  and the next stage opens there when its cond now holds, so the one info sent next carries it
  and the recheck after the hook (moving the conds) finds nothing to open or send (official
  `onGroupBundleFinishEvent` notifies once).
- `cond`: `FINISH_SALVAGE_STAGE` with param 0 a stage id reads that stage's finish; a stage
  without a row, or no param, reads false.
- `detail`, official `LanternRiteActivity::toClient`'s salvage half: every stage by id with
  `stage_id`, `is_open` and its challenges: `challenge_type` (the play type's code),
  `is_unlock`, then `bundle_info` (the stage's land or sea bundles in
  `finished_salvage_bundles`, ascending), `score_challenge_info` (the challenge id, `max_score`
  0) or `boss_challenge_id`. `projection_info` and `fireworks_info` go empty, as official always
  sets them. `is_content_closed` false.
- Not built: the tracking marks (`updateSalveBundleTrackingMark`, the nearest land or sea bundle's
  mark shown from the player's position and the bundle's hint group, through 069's
  `set_mark_shown`; 7.2's land and sea rows carry no `isDefaultShowMark`, so those bundles show no
  mark), the score challenges' galleries and `max_score` (`onGallerySalvage*SettleEvent`), the
  boss dungeon, vehicles, `closeContent` and its unregistering (server-only exec), projection,
  fireworks and the skin reward.

Tests (`lantern_rite.rs`, against a three-stage fixture):
`a_salvage_stage_opens_once_its_unlock_cond_holds_with_its_bundles_registered`,
`finishing_a_stages_land_and_sea_bundles_registers_its_challenges_and_opens_the_next`,
`a_bundle_of_a_closed_stage_or_finished_twice_is_ignored`,
`the_detail_lists_every_salvage_stage_with_its_challenges`. 017: `salvage.rs`'s
`the_7_2_salvage_rows_read_their_scrambled_challenge_list`, and the real pack's rows.

In-game, on `crates/open-shen-feature-activity/INDEX.md`: with a 2010 entry begun within the
last 18 days, finishing quest 4003912 registers stage 1's land and sea bundles.

### Fungus fighter (`fungus_fighter.rs`, agent, 053 batch 16)

For 053's five fungus fighter names (the every-`ScriptLib` priority overrides this plan's
no-per-activity-logic scope for calendar batches, orchestrator pick pending human review). A
`KINDS` entry for `NEW_ACTIVITY_FUNGUS_FIGHTER` (3201; activities 2017 and 5098 in 7.2, only 2017
has a `FungusBaseExcelConfigData` row), official `FungusFighterActivity` reduced to what the
bindings read and what can write it. The maintainer-supplied 7.2 version dump has no command id
for any fungus fighter request, only `EnterFungusFighterTrainingDungeonRsp` (8054), so official
GM `FUNGUS_FIGHTER` and the training and plot entries become console commands (034), as for the
effigy. The ids are unrecovered, not absent: 8054 means the 7.2 client sends
`EnterFungusFighterTrainingDungeonReq`. Client recovery (009): verify from the 7.2 client binary
the command ids of `EnterFungusFighterTrainingDungeonReq` (paired with Rsp 8054),
`EnterFungusFighterPlotDungeonReq`, `FungusCultivateReq`, `FungusRenameReq` and
`FungusFighterTrainingSelectFungusReq`; each one recovered moves its entry or runtime off the
console.

```rust
// dungeon_context.rs: ActivityDungeon gains
FungusFighter(FungusFighterDungeon),

// fungus_fighter.rs
/// Official `FungusFighterDungeonContext`, for both the training and the plot dungeons.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FungusFighterDungeon {
    pub fungus_ids: Vec<u32>,
    pub fungus_config_ids: Vec<u32>,
    pub candidates: BTreeSet<u32>,
    pub rand_index: u32,
    pub monster_pool: Vec<u32>,
    pub cur_round: u32,
}
pub(crate) const KIND: ActivityKind; // start, login, daily refresh, settle, detail
/// Official `isFungusCaptured`: `None` when no fungus row captures as `monster_id`.
pub fn is_captured(world: &World, player: Entity, activity: ActivityId, monster_id: MonsterId)
    -> Option<bool>;
/// Official `fungusCapture`, from the capture gallery's score update.
pub fn capture(world: &mut World, player: Entity, monster_id: MonsterId) -> Result<(), Retcode>;
/// Official GM `FUNGUS_FIGHTER CAPTURE` and `CULTIVATE` (a cultivate row and a step).
pub fn capture_by_gm(world: &mut World, player: Entity, fungus_id: u32) -> Result<(), Retcode>;
pub fn cultivate_by_gm(world: &mut World, player: Entity, cultivate_id: u32, step: u32)
    -> Result<(), Retcode>;
/// Official `enterFungusFighterTrainingDungeon`'s checks and `fillTrainingDungeonContext`.
pub fn start_training(world: &World, player: Entity, dungeon_id: DungeonId)
    -> Result<DungeonStart, Retcode>;
/// Official `enterFungusFighterPlotDungeon`'s checks and context.
pub fn start_plot(world: &World, player: Entity, dungeon_id: DungeonId, fungus_ids: Vec<u32>)
    -> Result<DungeonStart, Retcode>;
```

State, in `ActivityRecord.detail` as `FungusFighterDetailBin` (this crate's `save.proto`), official
`fungus_id_data_map_` and `capture_order_`:

```proto
message FungusFighterDetailBin {
  repeated FungusBin fungus = 1;   // ascending id
  uint32 capture_order = 2;
}
message FungusBin { uint32 id = 1; bool is_cultivate = 2; uint32 capture_order = 3; }
```

- Opening: `opening_of_type(.., FungusFighter)`. A camp, training stage or plot stage is open when
  its row's `unlockDay` is at most the schedule's `schedule_day_index` (agent pick): official
  opens them through `NEW_ACTIVITY_ACTION_OPEN_FUNGUS_FIGHTER_*` execs, server-only
  (`079#fungus-fighter-opening-execs`).
- Camp groups: each open camp's `groupLinkId` names a `GroupLinksBundleExcelConfigData` row (069's
  `group_link_bundles`); its `groupList` is registered as dynamic groups at the bundle's
  `reviseLevel`, `InitSuite::Keep`, each in its own scene (`WorldReads::group_scene`, scene 3 when
  unknown), as the vintage kind does. Official registers the bundle through a server-only
  `NEW_ACTIVITY_ACTION_REGISTER_GROUP_BUNDLE` exec and `PlayerGroupLinkComp::registerGroupBundle`,
  which registers the same groups per scene; the camp's `unlockDay` stands in for the exec (agent
  pick, as above). Registration is world runtime state, so `on_start`, `on_login` and
  `on_daily_refresh` register every open camp again (046 skips a duplicate);
  `on_settle` unregisters every camp's groups at once. Not built: the bundle itself (its map mark
  and `GroupLinkChangeNotify`), left to the "Group link bundles" item under Tasks.
- `on_daily_refresh` also sends the record's `ActivityInfoNotify`, as official `onDailyRefresh`'s
  `notifyClientData`, so an online player sees the stages the new day opens.
- `is_captured`: the `FungusExcelConfigData` row whose `captureMonsterId` is the monster, then
  whether the record holds its id.
- `capture`: no opening activity is `ACTIVITY_CLOSE`; no row for the monster, a camp not open or
  no camp row is `FAIL`; a fungus already held is `SUCC` with nothing changed. Else the fungus is
  held with the next capture order, then the record's `ActivityInfoNotify`. Not built: the
  `FungusFighterCaptureFungusEvent` watcher event, the camp finish (its group link bundle, the
  `FUNGUS_FIGHTER_FINISH_CAMP` cond, the camp's initial names).
- `capture_by_gm`: as official, no camp check: an unknown fungus id is `FAIL`, a held one `SUCC`.
  `cultivate_by_gm` takes official `cultivateByGm`'s `FungusCultivateExcelConfigData` id and
  step: no such row, a step under the row's `minStep` or the row's fungus not held is `FAIL`.
  Else the fungus is `is_cultivate`, and the first cultivation counts the row's `taskId` with
  `update_quest_content` and sends the record's `ActivityInfoNotify` (7.2: rows 1 to 4,
  `4008120`, `4008121`, `4008102`, `4008104`; a row without one counts nothing). The count
  reaches a waiting step as the real cultivation's does, but 058 moves no content of a
  `PLAY_MODE_SINGLE` main (40081 is one) while the world is multiplayer, as official
  `updateQuestContentProgress`, and the count is kept either way (12-06). Every call,
  cultivated before or not, then reports 061's `TRIGGER_FUNGUS_FIGHTER_CULTIVATE_FUNGUS` leaf
  with (row, step), as official raises `FungusFighterCultivateFungusEvent`: official
  `FungusFighterCultivateFungusWatcher` adds 1 when `param[0]` is the row and `param[1]` is 0
  (any step) or at least the step (7.2: activity watchers 1201711 to 1201720 any step, 1201721
  to 1201730 a limit of 7; battle pass 76805 row 10, any step). 017 reads the rows as
  `FungusCultivateRow` (`cultivateId`, `fungusId`, `minStep`, `taskId`) into
  `FungusTables.cultivates`. Not built: official's `min_cultivate_step` (the least step
  cultivated, `FungusDetail.min_cultivate_step`), neither saved nor sent.
- `start_training`: no opening activity `ACTIVITY_CLOSE`; no `FungusTrainingDungeonExcelConfigData`
  row `FAIL`; a stage not open `FUNGUS_FIGHTER_TRAINING_DUNGEON_NOT_OPEN` (10414). The context's
  `candidates` are the row's `validFungusIdList` entries held and cultivated (official
  `isFungusValidForDungeon`), `cur_round` 1 when there is one, else 0; born at the dungeon's born
  point. A dungeon with a snapshot fills the context from it instead (under "Fungus training
  runtime").
- `start_plot`: no opening activity `ACTIVITY_CLOSE`; no base row for the activity id, a list
  whose length is not the base row's `fungusFighterTeamNum`, or no
  `FungusPlotDungeonExcelConfigData` row `FAIL`; a stage not open
  `FUNGUS_FIGHTER_PLOT_STAGE_NOT_OPEN` (10411). Each id in order: not in `validFungusIdList`
  `FUNGUS_FIGHTER_FUNGUS_ID_CONFIG_NOT_VALID` (10412), no fungus row or a repeated id or
  `configId` `FAIL`, neither cultivated nor in `lockedFungusIdList`
  `FUNGUS_FIGHTER_FUNGUS_NOT_CULTIVATED` (10413). Every locked id must be picked, else `FAIL`. The
  context keeps the ids and their `configId`s in the request's order.
- `detail`: `FungusFighterDetailInfo` with every held fungus (`fungus_id`, `is_cultivate`,
  `name_id` 0), every plot stage and training dungeon with its open state; the progress list is
  under "Fungus training runtime".
- Not built: coins and the capture gallery's settle notify. Cultivation and renaming by request
  are under "Fungus cultivation and renaming", the training runtime under "Fungus training
  runtime".
- Tests (`fungus_fighter.rs`): `capture_holds_a_fungus_of_an_open_camp_once`,
  `capture_refuses_a_closed_camp_an_unknown_monster_or_no_activity`,
  `is_captured_reads_the_record_by_capture_monster`, `gm_capture_skips_the_camp_and_cultivate_needs_a_held_fungus`,
  `gm_cultivation_counts_the_cultivate_task_once`,
  `gm_cultivation_refuses_an_unknown_row_or_a_step_under_its_min`,
  `every_gm_cultivation_moves_the_watchers_its_row_and_step_match`,
  `start_training_takes_the_held_cultivated_valid_fungus_as_candidates`,
  `start_training_refuses_no_activity_an_unknown_dungeon_or_a_closed_stage`,
  `start_plot_keeps_the_picked_fungus_and_their_config_ids`,
  `start_plot_refuses_each_bad_pick_with_its_own_retcode`, `the_detail_lists_held_fungus_and_stages`,
  `the_open_camps_register_their_bundle_groups_until_settle`,
  `the_daily_refresh_sends_the_newly_open_stages`.

The capture gallery's score update needs world-play's gallery, world-group's members and this
crate, so the game seam (`seam/fungus_fighter.rs`) registers 051's
`GALLERY_TYPE_FUNGUS_FIGHTING_CAPTURE` kind with an `init` that accepts and an `update_score`,
official `FungusFighterCaptureGallery::updatePlayerScore`: the update's `group_id` and
`config_id` (either missing `FAIL`), the active group in the gallery's scene and its monster of
that config (else `FAIL`), then `capture` for the gallery owner with the monster's id. Official
also refuses a caller other than the scene owner; the score update carries no caller, and the
capture Lua starts the gallery for the owner only. Tests (`seam/fungus_fighter.rs`, the group
and member lookups need a loaded group and stay an in-game check):
`the_owner_captures_the_monster_while_the_activity_is_open`,
`a_score_update_names_its_group_and_config_or_nothing`.

### Fungus cultivation and renaming (`fungus_fighter.rs`, agent, FEA-267 and FEA-347)

Official 3.4 `FungusFighterActivity::fungusCultivate`, `fungusRename` and
`unlockCultivateFungus`. `FungusCultivateReq` and `FungusRenameReq` have no 7.2 command id
(PRO-176), so they are handled on the base schema and wait on client recovery to be reached.

```rust
// open-shen-resources: NewActivityActionType gains
OpenFungusFighterFungusCaltivate, // "NEW_ACTIVITY_ACTION_OPEN_FUNGUS_FIGHTER_FUNGUS_CALTIVATE"
// FungusRow gains
pub name_id_list: Vec<u32>,
// cond_exec.rs: CondAction gains
OpenFungusCultivate(u32),
// fungus_fighter.rs
/// Official `unlockCultivateFungus`: the id joins the unlocked set, the info goes out.
pub(crate) fn unlock_cultivate(world: &mut World, player: Entity, activity: ActivityId, id: u32);
/// Official `fungusCultivate`; `Ok(true)` is the reply's `is_new_record`.
pub fn cultivate(world: &mut World, player: Entity, cultivate_id: u32, step: u32)
    -> Result<bool, Retcode>;
/// Official `fungusRename`.
pub fn rename(world: &mut World, player: Entity, fungus_id: u32, name_id: u32)
    -> Result<(), Retcode>;
pub(crate) fn on_cultivate(world: &mut World, ctx: &HandlerCtx, req: FungusCultivateReq)
    -> FungusCultivateRsp;
pub(crate) fn on_rename(world: &mut World, ctx: &HandlerCtx, req: FungusRenameReq)
    -> FungusRenameRsp;
```

```proto
message FungusFighterDetailBin { ..; repeated uint32 unlocked_cultivates = 3; } // ascending
message FungusBin { ..; uint32 name_id = 4; uint32 min_cultivate_step = 5; }
```

- Unlock: the pack's server cond overlay carries official 3.4's cultivate execs (2017301 to
  2017310, params 1 to 10). The exec adds its id once and sends the record's info every time,
  as official. A bad param is refused at parse.
- `cultivate`: no opening activity `ACTIVITY_CLOSE`; the content closed
  `FUNGUS_FIGHTER_CONTENT_CLOSED` (10410, official's `isContentClosed`: the record's
  `content_closed`, below); no cultivate row, an id not unlocked, a step under `minStep` or the row's fungus not
  held `FAIL`. Else a first cultivation sets `is_cultivate` and counts the row's `taskId` with
  `update_quest_content` (FEA-347; 0 counts nothing, as the GM path); a step below the held
  `min_cultivate_step`, or the first one, keeps it, answers `is_new_record` and sends the info.
  Every accepted call then reports `TRIGGER_FUNGUS_FIGHTER_CULTIVATE_FUNGUS` with (row, step),
  as `cultivate_by_gm` does. Official sends no info for a first cultivation that is not a new
  record; one cannot happen, since the first step always is one.
- `rename`: no opening activity `ACTIVITY_CLOSE`; the content closed 10410; no fungus row, a `name_id` not in its row's
  `nameIdList` or the fungus not held `FAIL`; else the name is kept and the info goes out. The
  reply echoes `fungus_id` and, on success, `name_id`.
- `detail`'s `FungusDetail` gains `name_id`, `capture_order` and `min_cultivate_step`, and the
  info gains `unlock_cultivate_id_list`; 7.2 maps only `name_id` of these.
- `cultivate_by_gm` keeps the least step too (official `cultivateByGm`), so a later request's
  `is_new_record` compares against it.
- Content close: the base runs `NEW_ACTIVITY_ACTION_COMMON_CLOSE_CONTENT` (official
  `commonCloseContent`; 7.2's only row is cond 2017501, day 19 of 2017): once per schedule it
  sets `ActivityRecord::content_closed` (`ActivityRecordBin` 22) and resends the info, whose
  `is_common_content_closed` carries it (7.2 maps no such field). Between the two, the kind's
  `ActivityKind::on_content_closed` hook runs (official `onContentClosed`); the fungus fighter's
  clears the training runtime and every snapshot ("Fungus training runtime"). The training and
  plot entries' content close checks are not built.
- The training runtime (fungus select, backups, monster rounds, round settle and the
  per-dungeon snapshot) is under "Fungus training runtime"; the final score and best score are
  built (below).
- Tests (each against a `todo!()` first): resources `the_cond_exec_names_read_as_their_actions`
  gains the cultivate name; `cond_exec.rs` `each_run_exec_reads_its_params` gains the exec;
  `fungus_fighter.rs` `the_cultivate_exec_unlocks_its_id_once_and_resends_the_info`,
  `cultivate_needs_an_unlocked_row_its_min_step_and_a_held_fungus`,
  `the_first_cultivation_counts_the_task_once_and_a_lower_step_is_a_new_record`,
  `every_cultivation_moves_the_watchers_its_row_and_step_match`,
  `rename_keeps_a_listed_name_of_a_held_fungus`, `the_detail_shows_names_steps_and_unlocks`,
  `the_cultivate_and_rename_requests_answer_with_the_outcome`,
  `cultivate_and_rename_are_refused_once_the_content_closes`,
  `gm_cultivation_keeps_the_least_step`; `cond_exec.rs`
  `the_close_content_exec_closes_the_record_once_and_resends_the_info`.
- In-game, unticked under FEA-267 and FEA-347 with `blocked: prerequisite`: the 7.2 client
  lacks both requests (PRO-176).

### Fungus training final score (`fungus_fighter.rs`, agent, FEA-267, build-first sprint)

Official `FungusFighterRuntimeMgr::calAndRecordFinalScore` and
`FungusFighterActivity::recordFinalScore`, for the runtime's training gallery settle.

```rust
// 017: FungusTrainingDungeonRow gains base_score, base_time_score, time_param, defend_param,
// die_param (f32, as official's columns)
pub struct TrainingRun { pub used_time: u32, pub gadget_life_percentage: u32,
    pub dead_fungus_num: u32 }
pub fn settle_training(world: &mut World, player: Entity, dungeon_id: DungeonId,
    run: TrainingRun) -> Option<(u32, bool)>;
```

- Score (official's floats): `baseScore`, plus `baseTimeScore - used_time * timeParam` when
  positive, plus `gadget_life_percentage * defendParam`, less `dead_fungus_num * dieParam`,
  floored at 0 and truncated. No training row answers `None`.
- Record: an opening fungus fighter whose content is not closed, the dungeon open by its
  `unlockDay`, and a score above the dungeon's best: the best is kept
  (`FungusFighterDetailBin.training_best_scores`, `map<uint32, uint32> = 4`), the
  `TRIGGER_FUNGUS_FIGHTER_TRAINING_REACH_SCORE` watchers step once where `param[0]` is the
  dungeon and the score reaches `param[1]` (official `FungusFighterTrainingNewRecordScoreEvent`;
  061 gains the leaf for 7.2's activity watchers from 1201731 and battle pass mission 76803),
  and the info goes out. Answers the score and whether it was a new best.
- Detail: each training dungeon's `best_score`.
- The caller is the last round's settle under "Fungus training runtime" (12-01).
- Tests (each against a `todo!()` first): `fungus_fighter.rs`
  `the_training_score_sums_base_time_defence_and_death_terms`,
  `a_new_best_training_score_is_kept_and_moves_its_reach_score_watcher_once`,
  `a_score_of_an_unopened_or_rowless_dungeon_or_a_closed_activity_is_not_kept`; resources
  `the_7_2_dungeon_and_camp_rows_read_their_named_fields`; player-watcher
  `fungus_training_reach_score_is_a_leaf_the_training_settle_reports`. In-game: FEA-267.

### Fungus training runtime (`fungus_training.rs`, agent, FEA-267, build-first sprint)

Official 3.4 `FungusFighterRuntimeMgr` and `FungusFighterTrainingGallery`: the fungus a player
picks for a training dungeon, the backup, the rounds and the per-dungeon snapshot, closing with the
final score above. The select, backup and clear requests have no 7.2 command id, so they run on
the base schema from the console's `fungustrain` verbs; built on the assumed answer (q368).

```rust
// 017: FungusBaseRow gains skill_name, initial_skill_count; FungusTrainingDungeonRow gains
// training_type (FungusTrainingType: Attack, Defend, Unknown), round_count, gallery_id,
// fungus_group_id, point_config_id_list, transfer_point_config_id, backup_fungus_num,
// defend_config_id
// fungus_training.rs
#[derive(Component)] pub struct TrainingRuntime { .. } // on the player while running
pub struct FungusSpawn { pub fungus_id: u32, pub group: GroupId, pub config_id: ConfigId,
    pub point: u32, pub hp_percentage: f32 }
pub type Spawner<'a> = dyn FnMut(&mut World, &FungusSpawn) -> Option<EntityId> + 'a;
pub struct SkillCount { pub key: String, pub count: u32 }
pub fn training_entered(world: &mut World, player: Entity, scene: Entity, dungeon_id: DungeonId)
    -> Option<SkillCount>;
pub fn training_left(world: &mut World, player: Entity);
pub fn select_fungus(world: &mut World, player: Entity, dungeon_id: DungeonId, fight: &[u32],
    backup: &[u32], spawn: &mut Spawner) -> Result<Option<u32>, Retcode>;
pub fn use_backup(world: &mut World, player: Entity, backup: &[u32], spawn: &mut Spawner)
    -> Result<(), Retcode>;
pub fn valid_backup_fungus(world: &World, player: Entity) -> Vec<u32>;
pub fn alive_fungus(world: &World, player: Entity) -> Vec<EntityId>;
pub fn fungus_died(world: &mut World, player: Entity, entity: EntityId) -> Option<u32>;
pub struct RoundEnd { pub gallery_id: u32, pub used_time: u32, pub reason: GalleryStopReason,
    pub dungeon_settled: bool, pub skill_count: Option<u32>, pub gadget_life_percentage: u32,
    pub hp_percentages: BTreeMap<EntityId, f32> }
pub enum RoundOutcome { Unsettled, Won(FungusFighterTrainingGallerySettleNotify),
    NextRound { group: GroupId, point: u32 }, Lost }
pub struct RoundSettled { pub outcome: RoundOutcome, pub removed: Vec<EntityId> }
pub fn training_gallery_settled(world: &mut World, player: Entity, scene: Entity,
    dungeon_id: DungeonId, end: &RoundEnd) -> Option<RoundSettled>;
pub fn clear_snapshot(world: &mut World, player: Entity, dungeon_id: DungeonId)
    -> Result<(), Retcode>;
```

```proto
message FungusFighterDetailBin { ..; map<uint32, FungusTrainingSnapshotBin> training_snapshots = 5; }
message FungusTrainingSnapshotBin { uint32 dungeon_id = 1; uint32 skill_count = 2;
  uint32 cur_round = 3; repeated FungusFighterMonsterBin monsters = 4; repeated uint32 chosen = 5;
  repeated uint32 backup = 6; uint32 total_used_time = 7; uint32 rand_index = 8;
  repeated uint32 monster_pool = 9; }
message FungusFighterMonsterBin { uint32 fungus_id = 1; float cur_hp_percentage = 2;
  bool is_alive = 3; }
```

- Entry (`training_entered`, official `onPostEnterSceneEvent` and `init`): an opening fungus
  fighter whose content is not closed (official unregisters the entry's observer on the close)
  and the scene's `FungusFighter` context. Not running: the dungeon's snapshot, else a
  fresh run (the base row's `initialSkillCount`, round 1, every candidate alive at 100, no picks,
  the context's rand index and pool); no snapshot and no candidate starts nothing. A fresh or
  restored run answers the base row's `skillName` and the run's skill count, which the seam sets
  on the team entity (official `setServerGlobalValue`). Running in another dungeon does nothing;
  in the same one it only resends. Every start or resend sends `FungusFighterRuntimeDataNotify`.
- `training_left` (official `onLeaveSceneEvent`): a running runtime clears and sends the empty
  runtime data.
- `select_fungus` (official `onFungusFighterTrainingSelectFungusReq`): the content closed 10410;
  not running or already picked answers 0 and does nothing, as official; the current dungeon not
  the run's, no training or base row, more fighters than `fungusFighterTeamNum`, more backups
  than `backupFungusNum`, a fungus not alive in the run, a repeat across both lists or no fighter
  `FAIL`. Then the picks are kept, the fighters spawn (below), the run is picked, and the answer
  names the training row's gallery, whose control group the seam raises
  `EVENT_TRAINING_FUNGUS_SELECT_DONE` (3202) on; the runtime data goes out.
- Spawning (official `createFungusMonsters`): more fungus than the row's points `FAIL`; the i-th
  fungus takes the i-th point; no fungus row `NOT_FOUND_CONFIG` (5); a fungus not alive in the
  run `FAIL`; the seam spawns the fungus row's `configId` from the row's `fungusGroupId` on that
  group point at the run's hp percentage, else `FAIL`. Each spawned entity joins the alive map.
- `use_backup` (official `onFungusFighterUseBackupFungusReq`): the content closed 10410; not
  running, no pick yet or a backup already used answers 0 and does nothing; no training or base
  row, or a list not exactly one long `FAIL`. The backup must be in the backup list and alive,
  and swaps places with the first dead fighter (none `FAIL`); it spawns on the first point, then
  the lists are kept, the backup used and the runtime data sent.
- `valid_backup_fungus` (Lua `GetCurFungusFighterTrainingValidBackupFungusIdList`): the backup
  list's alive fungus.
- `fungus_died` (official `onFungusTrainingDungeonMonsterDie`, the content open, so after the
  close a death stops nothing, as official): a spawned
  fungus is marked dead (hp 0), leaves the alive map and the runtime data goes out; the last one
  answers the row's gallery, which the seam force-stops with `GALLERY_STOP_FUNGUS_ALL_DIE`.
- `training_gallery_settled` (official `onFungusFighterTrainingGallerySettleEvent`): the current
  dungeon the run's, its training row and the row's gallery, else `None`. A dungeon already
  settled only removes the fungus. Else on `GALLERY_STOP_LUA_INTERRUPT_SUCCESS`: an attack
  round adds the gallery's used time to `total_used_time`, a defend one sets it and keeps the
  defended gadget's life percentage. The last round (`roundCount`) counts the dead fungus,
  scores through `settle_training`'s path, drops the snapshot and answers `Won` with
  `FungusFighterTrainingGallerySettleNotify` (`is_final_settle`, score, new record, time, dead,
  life, reason); the seam settles the dungeon a success first and sends the notify after, in
  official's order. An earlier round steps `cur_round` (the scene's context too), an attack
  dungeon snapshots the run (skill count and each alive fungus's hp, capped at 100, then the
  info, as official `saveShapshot`) and answers `NextRound` with the row's fungus group and
  transfer point, which the seam jumps the player to with `ENTER_REASON_FUNGUS_FIGHTER_TRANSFER`
  (88), the entry resending the runtime data; a row with no point resends it at once. The round
  state clears. Any other stop answers `Lost` (the seam settles the dungeon a failure). Every
  answered settle removes the spawned fungus.
- `clear_snapshot` (official `onFungusFighterClearTrainingRuntimeDataReq`): the content closed
  10410, running `FAIL`, else the dungeon's snapshot goes and the info is resent if there was
  one.
- `start_training` fills the context from the dungeon's snapshot when there is one (rand index,
  pool, round), as official `fillTrainingDungeonContext`.
- Detail: `training_dungeon_progress_detail_list`, one per snapshot (official
  `FungusTrainingShapshotData::toClient`), the running run standing in for its dungeon's
  snapshot (7.2, under "Client recovery" below), without the pool previews.
- Content close (`ActivityKind::on_content_closed`, official `onContentClosed`'s `clearAll`):
  the runtime clears with the empty runtime data sent, every snapshot goes and the info is sent;
  the spawned fungus stay, as official.
- Seam (`seam/fungus_training.rs`): the `GALLERY_TYPE_FUNGUS_FIGHTING_TRAINING` kind (official
  `FungusFighterTrainingGallery`: `updatePlayerScore` keeps `killed_monster_count`,
  `buff_last_time` with `buff_id` and the scene time as `buff_start_time` (no last time clears
  both), `max_monster_count`, `rest_skill_count` and `max_skill_count`, then
  `FungusFighterTrainingInfoNotify` to the gallery's players; `fill_info` the same fields), the
  entry on `SceneEnterDone` in a `DUNGEON_FUNGUS_FIGHTER_TRAINING` scene, `LeftScene`,
  `MonsterDied`, `GallerySettled` (used time the gallery's duration, reason its stop), the spawner
  (the group's script monster at the point's position and rotation, its hp ratio set) and the
  console `fungustrain select`, `fungustrain backup` and `fungustrain clear` verbs. The select
  finds the gallery's control group before anything spawns; none refuses `FAIL` with no fungus
  up.
- Client recovery: neither `FungusFighterRuntimeDataNotify` nor `FungusFighterTrainingInfoNotify`
  has a 7.2 command id, so the gate drops both for a 7.2 session (older clients still get them);
  the training info reaches the 7.2 client only in `SceneGalleryInfoNotify`'s
  `fungus_fighter_training_info`. The 7.2 export (12-03) carries `FungusTrainingProgressDetail`,
  the runtime data's only body, in one place: `FungusFighterDetailInfo`'s
  `training_dungeon_progress_detail_list` (7.2 field 7), which reaches the client only as
  `ActivityInfo.fungus_fighter_info` (1343). No 7.2 message wraps it alone, so the 7.2 client can
  learn the fighters, backups and round only from the activity info. A runtime read (12-03) showed
  the 7.2 client's list empty through a whole run in 8101 and no training HUD, so the detail lists
  the running run over its dungeon's snapshot, and every runtime data send (entry, select, backup,
  death, round, leave, close) also sends the activity info (agent pick on the coordinator's
  direction, 12-04; 3.4 lists only snapshots and sends no info with the runtime data). The info
  the snapshot save sends reads the run already moved to its next round.
- Not built: `FungusFighterRestartTrainingDungeonReq` (050's dungeon restart is a stub), the
  snapshot re-entry at the transfer point (official `getTrainingDungeonEnterOpt`; the entry uses
  the born point), the pool previews (official `findMonsterPoolPreviewByPoolId`), the lone
  entering avatar (official `initEnterSceneAvatar`) and the plot dungeon's
  `FungusFighterPlotInfoNotify`. The 7.2 training rows lack `transferPointConfigId`; the pack
  tool seeds official 3.4's value (2006 on 8101 to 8105, a point of group 247101002's 7.2 Lua),
  and a pack without it ends a round in place with the runtime resent.
- Tests (each against a `todo!()` first, `fungus_training.rs`):
  `a_fresh_entry_starts_every_candidate_alive_and_answers_the_skill_count`,
  `an_entry_restores_the_dungeons_snapshot_and_a_second_one_only_resends`,
  `select_spawns_the_fighters_on_their_points_and_names_the_gallery`,
  `select_refuses_bad_picks_and_ignores_a_second_pick`,
  `a_backup_takes_the_first_dead_fighters_place_once`,
  `the_last_fungus_death_names_the_gallery_to_stop`,
  `an_attack_round_won_snapshots_the_run_and_moves_to_the_next_round`,
  `the_last_round_won_scores_the_run_and_steps_its_reach_score_watcher`,
  `a_round_with_no_transfer_point_resends_the_runtime_and_one_with_a_point_waits`,
  `closing_the_content_clears_the_run_and_every_snapshot`,
  `a_round_lost_or_after_the_dungeon_settled_only_removes_the_fungus`,
  `a_defend_round_won_keeps_the_gadget_life_and_ends_the_run`,
  `clear_snapshot_is_refused_while_running`, `start_training_resumes_from_the_snapshot`,
  `the_detail_lists_each_snapshot_as_progress`,
  `every_runtime_change_resends_the_activity_info_listing_the_running_run`; game seam
  `a_score_update_keeps_named_fields_and_times_a_buff_from_the_scene_clock` and
  `the_console_parses_each_request_and_refuses_a_bad_line`; script-feature-activity
  `valid_backup_fungus_lists_the_running_picks_alive_backups`; resources `the_7_2_dungeon_and_camp_rows_read_their_named_fields` gains the runtime columns.
- In-game, unticked under FEA-267; the console stands in for the three requests.

### Treasure seelie regions, slab camps and summer time groups (agent, M8 sweep)

For 053's treasure seelie, float signal and slab camp bindings, whose groups are `dynamic_load`
and load only through their activity (orchestrator task from the M8 coverage sweep). Three
`KINDS` entries that register and unregister groups and nothing else, each through
`vintage::register` (058's `RegisterDynamicGroup`, revise level 0, `InitSuite::Keep`, each group
in its own scene) and `vintage::unregister` (`GroupUnload::Now`). Official loads all three sets
through server-only `NewActivityExec` rows (`NEW_ACTIVITY_ACTION_OPEN_TREASURE_SEELIE_REGION`,
`..._OPEN_CHANNELLER_SLAB_STAGE` and the base's `..._LOAD_DYNAMIC_GROUP` or
`..._REGISTER_GROUP_BUNDLE`), so a client day or table stands in for each, agent picks recorded
in `079#activity-group-loading-execs`. Registration is world runtime state, so the hooks below run
again at each login (046 skips a duplicate).

```rust
// treasure_seelie.rs, channeller_slab.rs, summer_time.rs
pub(crate) const KIND: ActivityKind;
// treasure_seelie.rs
fn region_groups(tables: &ActivityTables, schedule: ActivityScheduleId, day: u32) -> Vec<GroupId>;
// channeller_slab.rs
fn active_camp_groups(slab: &SlabTables, day: u32) -> Vec<GroupId>;
// summer_time.rs
fn signal_groups(tables: &ActivityTables) -> Vec<GroupId>;
```

- `TREASURE_SEELIE` (`treasure_seelie.rs`, official `TreasureSeelieActivity`): `on_start`,
  `on_login` and `on_daily_refresh` register the `chestGroupId` of each
  `TreasureSeelieRegionExcelConfigData` row whose `scheduleId` is the record's schedule and whose
  `openDay` is at most the schedule's `schedule_day_index` (official
  `findRegionConfigByScheduleIdAndOpenDay`); in 7.2 each region's group link bundle (50910101 to
  50910106) lists that one group. `on_settle` unregisters every region's group of the schedule.
  Not built: coins, chests, orbs, the region state and the detail.
- `CHANNELER_SLAB` (`channeller_slab.rs`, official `ChannellerSlabActivity`): official
  `openLevelStage` registers `getStageActiveCampGroups`, one camp per round (`waveID`, round 0
  skipped) of the stage; before any camp is done that is the round's first camp by id. A stage
  is open when the `ChannellerSlabChapterExcelConfigData` row whose `chapterId` is the stage's
  `stageID` has an `openDay` at most the schedule's day (7.2: stages 1 to 3 on days 1, 3 and 5).
  `on_start`, `on_login` and `on_daily_refresh` register the open stages' first camps;
  `on_settle` unregisters every stage's active camp. The camp rotation is under "Slab camp
  rotation" below, with its `TRIGGER_ACTIVITY_CHANNELLER_SLAB_FINISH_ALL_CAMP` report. Not
  built: `ChannelerSlabStageActiveChallengeIndexNotify` (no 7.2 command id), the camp done log,
  buffs and tokens; the detail is under "Slab detail".
- `SUMMER_TIME` (`summer_time.rs`, official `SummerTimeActivity`): `on_start` and `on_login`
  register each `ActivitySummerTimeFloatSignalExcelConfigData` row's `groupId` once (60 signals,
  60 scene 4 groups in 7.2); `on_settle` unregisters them. These are the only groups the
  activity's client tables name; the other scene 4 event groups official may load with it stay
  unloaded. The float signals are under "Summer time float signals" below. Not built: stages,
  watchers and the rest of the detail (races are FEA-342).
- 017 gains `TreasureSeelieRegionRow::schedule_id`, `SlabCampRow::stage_id` and `wave_id`,
  `SlabChapterRow` (`SlabTables::chapters`) and `SummerTimeFloatSignalRow`
  (`ActivityTables::summer_time_float_signals`); every field is named in 7.2.
- Tests: `treasure_seelie.rs`: `region_groups_keep_the_schedules_regions_open_by_the_day`,
  `the_open_regions_register_their_groups_until_settle`; `channeller_slab.rs`:
  `active_camp_groups_take_each_open_rounds_first_camp`,
  `the_open_stages_register_their_first_camps_until_settle`; `summer_time.rs`:
  `signal_groups_list_each_float_signal_group_once`,
  `the_signal_groups_register_while_the_activity_is_open`. Whether a registered group loads and
  its Lua runs is an in-game check on each file's index entry.

### Graven Innocence (`graven_innocence.rs`, agent, FEA-284)

Official 3.4 `GravenInnocenceActivity`, cut to what the 7.2 client can reach. The pack carries
2015's official cond rows, whose meet execs open the camp, race, photo and carve stages.

- 017: `GravenInnocenceCampStageRow`, `GravenInnocenceCampLevelRow`,
  `GravenInnocenceRaceLevelRow`, `GravenInnocencePhotoStageRow` and
  `GravenInnocenceCarveStageRow` as the optional `graven_*` tables; the four
  `OPEN_GRAVEN_INNOCENCE_*` actions and `CLOSE_GRAVEN_INNOCENCE_CONTENT` (the base's close).
- Save: `GravenInnocenceDetailBin`: open camp stages with their current level and finished flag,
  open race levels with their best score, open photo and carve stages.
- `run_exec(GravenExec)`: a stage with no row, or one already open, does nothing. A camp stage
  opens on its first level and registers that level's bundle; a race level registers its bundle;
  photo and carve stages only open. Each opening resends the info.
- `on_challenge_finished`, the game seam's `ChallengeFinished` for the world owner only: a won
  challenge whose group is a camp level bundle's single group, with the level's challenge index,
  finishes that level when it is its open stage's current one (official `finishCampLevel`):
  its bundle unregisters, `GRAVEN_INNOCENCE_CAMP_FINISH_LEVEL` (061's leaf, `param[0]` the
  finished level, one step, official `GravenInnocenceCampFinishLevelWatcher`) is reported, and the
  next level of the stage's list becomes current and registers. Official has no content closed
  check here, so a closed content still finishes its level.
- Detail: every camp stage (its level, the first while closed), race level, photo and carve
  stage with its open state; `is_content_closed`.
- Not built: race scores (no race gallery settle), carve edits and coins. The photo objects are
  under "Stubbed requests, part 2", their tracking marks under "Stubbed kinds, part 7".
- Tests: `the_execs_open_each_stage_once_and_register_its_bundle`,
  `a_stage_without_a_row_opens_nothing`, `a_won_camp_challenge_finishes_its_level_and_opens_the_next`,
  `a_finished_camp_level_moves_its_own_watcher_only`,
  `a_closed_content_still_finishes_a_won_camp_level`,
  `a_lost_wrong_or_unopened_camp_challenge_finishes_nothing`,
  `the_detail_lists_every_stage_with_its_state`; 017's
  `the_graven_innocence_rows_read_their_7_2_shapes`; 061's
  `the_graven_camp_finish_level_kind_is_a_leaf_the_camps_report`. In-game: FEA-284.

### Summer time float signals (`summer_time.rs`, agent, FEA-268)

Official `SummerTimeActivity::unlockFloatSignal` and `findNextFloatSignal`, run by 053's
`UnlockFloatSignal` on the group owner's opening `SUMMER_TIME`:

```rust
pub enum FloatSignalRefusal { Closed, NoSignal, NoOrder }
pub fn unlock_float_signal(world: &mut World, owner: Entity, group_id: GroupId,
    config_id: ConfigId) -> Result<(), FloatSignalRefusal>;
```

- The row's `relative_order` is official 3.4's server-only column, which the 7.2 excel lacks;
  the pack carries it in `ExcelBinOutput/ActivitySummerTimeFloatSignalExcelConfigData.json`
  from `7.2.0-wave96` on (3.4 has the same 60 signals, ids, groups, configs and zones as 7.2).
  017's `SummerTimeFloatSignalRow` gains `config_id`, `mist_zone_id`, `is_transfer_anchor` and
  `relative_order` (0 without it).
- Refused (-1): no opening summer time or its content closed (`Closed`), no row for the group
  and config (`NoSignal`), a row without its order (`NoOrder`, every row of a 7.2-only pack;
  nothing changes, where official would change its state before failing).
- A signal not yet disabled is disabled; an anchor first disables its whole zone and marks the
  zone unlocked. An anchor already disabled re-enables every signal of the zones after its own.
  A plain signal already disabled changes nothing (0). Otherwise `last` is the signal, and the
  zone's signals before it by order are disabled, unless fewer than two are, as official's
  `prev == begin` check leaves the zone's first open beside its second. When every signal is
  disabled, `last` and `next` are 0; else `next` is the zone's next by order, else the next
  zone's first, else 0.
- State in `SummerTimeDetailBin` (official `SummerTimeScheduleBin`'s four fields): disabled
  signals, unlocked zones, last and next.
- Not built: `SummerTimeFloatSignalUpdateNotify` and `SummerTimeFloatSignalPositionNotify`,
  which official sends with the next signal, have no 7.2 command id, so `next` is only stored
  and logged; the sea mist close (official answers 0 once it is closed), the nearest-signal
  `findNextFloatSignal` overload at scene entry and the scene checks (official answers -1 while
  the owner is not in a world scene, and 0 for a guest).
- Tests: `the_next_signal_follows_the_zone_order_then_the_next_zone_s_first`,
  `a_signal_disables_those_before_it_once_two_or_more_are`,
  `an_anchor_disables_its_zone_and_again_reopens_the_later_zones`,
  `the_last_signal_clears_both_ids_and_a_passed_one_changes_nothing`,
  `an_unknown_signal_or_a_closed_summer_time_is_refused`,
  `a_signal_without_its_3_4_order_is_refused_and_changes_nothing`.

### Summer time sprint boat races (`summer_time.rs`, agent, FEA-342)

Official 3.4 `SummerTimeActivity::onMarkedChallengeEvent`, `notifySprintBoatSettle` and
`ActivitySummerTimeExcelConfigMgr::rewriteRaceConfig`. The race's group is no excel column:
official takes it from the race's medal watchers, whose `TRIGGER_GROUP_SUMMER_TIME_SPRINT_BOAT_REACH_POINTS`
`param[0]` is the group (7.2 client data), and the race's open day from its `activityCondId`
cond's first `DAYS_GREAT_EQUAL` param. So 079's "Summer time sprint boat race groups" is client
data after all, and the race groups' own Lua is in the pack: each requires the common
`V1_6/BoatRace` module, whose start sets both sprint boat marks (`SetChallengeEventMark` 2011 and
2013), and the pack's official 2005 conds load the groups.

- 017: `SummerTimeRaceRow` (`Id`, `activityCondId`, `medalWatcher`, `goldFactor`,
  `timeFactor`) as `summer_time_races`, optional.
- Save: `SummerTimeDetailBin` on the record's detail, `sprint_boats` by race id:
  `SprintBoatBin` (`is_touched`, `best_score`, `left_time_s`, `gather_points`, `gather_limit`,
  `new_score`), official `SprintBoatData`.
- `sprint_boat_marked(world, player, &SprintBoatMark)`, from the game seam's world-group
  `ChallengeMarked` of a sprint boat mark, to the world owner with an opening `SUMMER_TIME`:
  no race for the group, nothing. A gather mark keeps the count and limit. A time mark that
  failed only settles; one that won marks the race touched, keeps the seconds left, scores
  `left * timeFactor + gathered * goldFactor` and reports
  `GROUP_SUMMER_TIME_SPRINT_BOAT_REACH_POINTS` (the group in `param[0]`, progress raised to the
  score, official `tryCorrectProgress`), then settles. The settle keeps the higher of the best
  and the new score and resends the info; 7.2 has no `SummerTimeSprintBoatSettleNotify`.
- Detail: `SummerTimeDetailInfo` with `sprint_boat_info`: every race with its group, medal
  watchers, start time (`getBeginTimeByOpenDay` of its open day), touched flag and best score;
  `is_content_closed` from the record and `content_close_time` from the open day of 017's
  `summer_time_previews` row's `contentDuration` (`ActivitySummerTimeExcelConfigData`, official
  `findSummerTimePreviewData`). Stages, signals and coins are not built.
- Tests: `a_won_race_scores_its_time_and_gathers_and_keeps_the_best`,
  `a_won_race_raises_its_reach_points_watchers_to_the_score`,
  `a_lost_race_or_a_group_of_no_race_scores_nothing`,
  `the_detail_lists_every_race_with_its_group_watchers_and_start_time`,
  `the_detail_carries_the_content_close_day_and_flag`; 017's
  `a_summer_time_race_reads_its_7_2_shape`, `a_summer_time_preview_reads_its_content_duration`.
  In-game: FEA-342.

### Treasure seelie region chests (`treasure_seelie.rs`, agent, QST-181)

Official `TreasureSeelieActivity::onChestOpenEvent`, for battle pass mission 76608
(`TRIGGER_TREASURE_SEELIE_DONE_REGION` `5091`, `5091001`, `6`); no 7.2 activity watcher uses the
kind.

```rust
// resources: TreasureSeelieRegionRow gains, read through 018's `FLCEHMHBBLC` alias
pub chest_config_id_list: Vec<ConfigId>,
// treasure_seelie.rs
pub fn on_chest_opened(world: &mut World, player: Entity, group_id: GroupId, config_id: ConfigId);
```

- Save: `TreasureSeelieDetailBin { map<uint32, TreasureSeelieRegionBin> regions = 1; }` keyed by
  region id, `TreasureSeelieRegionBin { repeated uint32 opened_chests = 1; bool is_done = 2; }`
  (official `RegionData`'s opened chest set and done flag).
- The active region (official `getActiveRegion`): the lowest `openDay` region of the record's
  schedule that is open and not done. Open is official's server-only
  `OPEN_TREASURE_SEELIE_REGION` exec; `openDay` at most the schedule's day stands in, as for the
  region groups above (`079#activity-group-loading-execs`).
- `on_chest_opened`, with the player's opening `TREASURE_SEELIE` record: a chest of the active
  region's `chestGroupId` whose config id is in its `chestConfigIdList` joins the opened set;
  the region is done once every listed chest is in it, which reports the leaf with (activity,
  schedule, region) and rechecks the conds (official `updateAllConds`). Any other chest, or no
  active region, changes nothing. Official also resends the info, which has no detail here.
- `TRIGGER_TREASURE_SEELIE_DONE_REGION` (official `TreasureSeelieDoneRegionWatcher`, a
  `ServerWatcher`): p0 the activity, p1 the schedule, p2 the region, all equal, sets progress 1.
  061's `HANDLERS` gains its `Leaf` entry.
- The seam's `ChestOpened` (world-gadget) goes to the world owner's `on_chest_opened`, the
  player official's chest open event reaches (as the watcher seam's).
- Tests (`treasure_seelie.rs`): `opening_every_chest_of_the_active_region_moves_its_mission_once`,
  `a_chest_of_another_region_or_group_moves_nothing`,
  `the_next_region_is_active_once_the_first_is_done`, `a_closed_treasure_seelie_counts_no_chest`;
  resources
  `a_treasure_seelie_region_reads_the_scrambled_chest_group_key` reads the list; player-watcher's
  leaf test. The seam route is wiring, checked in-game (FEA-365).

### Treasure hunt V4 regions (`treasure_hunt_v4.rs`, agent, FEA-377)

Activity 5174 (`NEW_ACTIVITY_TREASURE_HUNT_V4`, 7.2 client code 4302) keeps which of its six
regions are done, for 064's `SHOP_PRECONDITION_DONE_TEASURE_HUNT_V4_REGION` (7.2's pick-one
group 1003001, goods 1003105 to 1003110, behind region 6). Official 3.4 has no V4 class; its twin
`TreasureSeelieActivity` (above) is the model, so every rule here is an agent pick on that twin.

```rust
// resources: `TreasureHuntV4ExcelCongfigData` (7.2's spelling), `ActivityTables::treasure_hunt_v4_regions`
pub struct TreasureHuntV4RegionRow {
    pub id: u32,
    pub open_day: u32,
    pub chest_group_id: GroupId,           // `KCIFJKDMCMF`
    pub chest_config_id_list: Vec<ConfigId>, // `NAPIHAHBOPC`
}
// treasure_hunt_v4.rs
pub(crate) const KIND: ActivityKind;
pub fn on_chest_opened(world: &mut World, player: Entity, group_id: GroupId, config_id: ConfigId);
pub(crate) fn region_done(world: &World, player: Entity, params: [u32; 2]) -> bool;
```

- Keys, read by shape (agent): the 7.2 seelie row keeps its group, chest list and lone
  `playRegionConfigId` in three scrambled slots, and the V4 row has the same three: one group,
  a list of one or two config ids and one more config id, every id carrying its row's group
  suffix (713030 in 133403713). Group link bundles 51740101 to 51740106 each list one row's group
  alone. `BLKLKAKAKPG` (the twin's `playRegionConfigId`), `galleryId` and `LDKNILHGAME` are not
  read. The rows carry no schedule; an opening V4 record reads all of them.
- Kind: `on_start`, `on_login` and `on_daily_refresh` register each region's group whose
  `openDay` is at most the schedule's day; `on_settle` unregisters every region's group, as the
  twin (`079#activity-group-loading-execs`).
- `on_chest_opened`, with the player's opening `TREASURE_HUNT_V4` record: the twin's rule on the
  earliest open region not yet done; a listed chest of its group joins the opened set, the last
  finishes the region and reruns `update_conds`. The save reuses `TreasureSeelieDetailBin`, the
  same shape as official's `RegionData` map.
- `CondKind::TreasureHuntV4RegionDone`, registered at init: the opening V4 record's region
  `params[0]` is done (the twin's `isRegionDoneByOpenDay`); no opening record, or no saved region,
  reads false. The shop reads it at the buy (064).
- The seam's `ChestOpened` also goes to the world owner's `on_chest_opened`, as the twin's.
- Not built: `TRIGGER_TREASURE_HUNT_V4_DONE_REGION` (battle pass mission 77807, param 6) and
  `NEW_ACTIVITY_COND_TREASURE_HUNT_V4_FINISH_REGION` (conds 5174010 to 5174016), post-3.4 server
  types with no recovered reading (`079#post-34-quest-talk-and-watcher-server-types`); the detail,
  since the protocol has no 7.2 `TreasureHuntV4DetailInfo`; the gallery and the coins.
- The six region groups (133403713, 133401538, 133408623, 133408933, 133402378, 133412190) are
  not in the pack (`079#server-group-block-and-scene-lua`), so no region finishes in-game until
  they are.
- Tests (`treasure_hunt_v4.rs`): `opening_every_listed_chest_of_the_active_region_finishes_it`,
  `a_chest_of_an_unopened_region_or_another_group_finishes_nothing`,
  `the_region_done_cond_reads_the_opening_records_region`,
  `a_closed_treasure_hunt_reads_no_region_done`,
  `the_open_regions_register_their_groups_until_settle`; resources
  `a_treasure_hunt_v4_region_reads_its_scrambled_group_and_chests` and the real pack's six rows;
  kind's `a_post_3_4_type_carries_the_code_the_7_2_client_recovery_gives` gains the type.

### Slab camp rotation (`channeller_slab.rs`)

Official `ChannellerSlabActivity::onTakeGeneralRewardEvent`, fed by 048's `GeneralRewardTaken`
through the game seam (032). `ActivityKind` gains a hook, run for each opening record of the
taker as `on_group_bundle_finished` is, then the same refresh and cond update:

```rust
pub on_general_reward_taken: fn(&mut World, Entity, ActivityId, GroupId, GadgetId),
pub fn lifecycle::on_general_reward_taken(world: &mut World, uid: Uid, group_id: GroupId,
    gadget_id: GadgetId);
// channeller_slab.rs
fn active_camp_groups(slab: &SlabTables, detail: &ChannellerSlabDetailBin, day: u32)
    -> Vec<GroupId>;
fn take_camp(slab: &SlabTables, detail: &mut ChannellerSlabDetailBin, camp: &SlabCampRow)
    -> Option<GroupId>;
```

- A round's camps are its `ChannellerSlabLevelExcelConfigData` rows of that `stageID` and
  `waveID` in id order (official `stage_rounds_level_config_map`), and its active camp index
  starts at 0. `ChannellerSlabDetailBin` (save, record detail) holds official `StageData`'s
  `active_camp_vec` as `SlabRoundBin { stage_id, round_id, active_camp_index }`, a missing round
  at 0.
- `active_camp_groups` is official `getStageActiveCampGroups` for each open stage: each round
  but round 0 gives the camp at its active index, none once the index passes its camps. Start,
  login and daily refresh register them, settle unregisters every stage's (as before, now by
  the index).
- The hook, official order: the taken group must be a camp (`findCampGroupInfoByGroupID`) with
  a nonzero stage and round, and the gadget the activity's `levelRewardGadgetID`
  (`ChannellerSlabPreviewExcelConfigData` by `activityId`, 017 loads it as `SlabPreviewRow`);
  anything else is ignored. Then the taken group is unregistered `WhenOutOfRange` (official
  passes no force), `take_camp` moves the round's index one past it and hands back the camp now
  at the index, which is registered; none means the round's camps are all done.
- Official advances the index whichever camp of the round was taken; so does `take_camp`.
- After the index is saved, the take re-evaluates the activity's conds (`update_record_conds`,
  sent), as official `onTakeGeneralRewardEvent` calls `updateAllConds` there, so a changed cond
  and its execs land before the finish all camp report, the next camp and the info; the base's
  recheck after every kind's hook then finds the slab unchanged. Test:
  `a_camp_take_rechecks_the_slab_conds_before_its_info`.
- After the conds and before the next camp registers, the take reports 061's
  `TRIGGER_ACTIVITY_CHANNELLER_SLAB_FINISH_ALL_CAMP` leaf, as official
  `triggerChannellerSlabFinishAllCamp(activity, schedule)`: a watcher whose p0 is the activity
  and p1 its schedule is set to 1 when official `isFinishAllCamp` holds for the opening slab
  (every round but round 0 of every stage but stage 0 at or past its camp count), else to 0
  (official `ActivityChannellerSlabFinishAllCampWatcher`, a `ServerWatcher`, so nothing on add).
  Battle pass 75503 names 2004, which rotates nothing in 7.2 (below). Test:
  `the_finish_all_camp_watcher_completes_only_on_the_last_camp_of_the_last_stage` (061 Progress
  11-26 17:00).
- In 7.2 the camp groups (133104674 and the rest) make reward gadget 70210114, which is activity
  5053's `levelRewardGadgetID`; activity 2004's is 70360163, so under 2004 official rotates
  nothing, and neither does this.
- Not built: official's two other `TakeGeneralRewardEvent` observers. `AsterActivity` counts a
  take of an Aster mid camp's reward (`++aster_mid_.collect_count`, then `notifyAsterMidInfo`);
  no `ASTER` kind exists, so 053's `CreateAsterMidGeneralRewardGadget` gives a takeable reward
  whose collect count never moves. `TreasureMapActivity` treats a spot take as found (bonus
  challenge, `done_group_map`, the spot group unregistered, region progress); `TREASURE_MAP`
  registers none of its drawn spot groups yet, and the kind that does must add this hook, or a
  spot's reward stays takeable each time the group loads.
- Tests (`channeller_slab.rs`): `active_camp_groups_take_each_open_rounds_active_camp`,
  `taking_a_camp_reward_moves_the_round_to_its_next_camp`,
  `the_last_camp_of_a_round_registers_nothing_and_stays_done_after_a_relog`,
  `another_gadget_or_a_group_that_is_no_camp_moves_nothing`; 017's
  `a_slab_preview_is_keyed_by_its_activity_and_reads_its_reward_gadget`. That the next camp's
  group loads in the world is an in-game check.

### Slab detail (`channeller_slab.rs`)

Official `ChannellerSlabActivity::toClient`, for the blank Energy Amplifier Initiation tab
(activity 2004). The 7.2 client reads it at `ActivityInfo` field 89 (official and the
maintainer-supplied 7.2 version dump spell it `challneler_slab_info`) with buff info at 3 and loop
dungeon stage info at 4, both of the dump's `ChannellerSlab*` types; the protocol repository's v72
overrides pair base's `ChannelerSlab*` family with them (base's unused `ChannellerSlab*` copy drops
out of v72).

```rust
pub(crate) const KIND: ActivityKind = ActivityKind { detail, on_daily_refresh: open_due_stages, .. };
struct ScheduleDays { begin: UnixMillis, day: u32, rules: DailyRules }
impl ScheduleDays { fn open_time(&self, open_day: u32) -> u32; fn is_open(&self, open_day: u32) -> bool; }
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail>;
fn detail_info(slab: &SlabTables, saved: &ChannellerSlabDetailBin, activity: ActivityId,
    days: &ScheduleDays, group_pos: impl Fn(GroupId) -> Option<Vec3>)
    -> Option<ChannelerSlabActivityDetailInfo>;
// 058's WorldReads, installed by the game seam from the scene block's group list:
pub group_pos: fn(&World, GroupId) -> Option<Vec3>,
```

- No `ChannellerSlabPreviewExcelConfigData` row for the activity: no detail, as official fails
  `toClient`.
- `play_end_time`: official `getBeginTimeByOpenDay` (`begin_secs_by_open_day` of the record's
  begin) of the preview's `activityStayTime` plus 1.
- `stage_list`: official `stage_rounds_level_config_map`, each stage of the camp rows with a
  chapter row (official logs and skips the rest), in stage order: `stage_id`, `open_time` from the
  chapter's `openDay`, `is_open` from the same day stand-in as the camps (official's
  `active_stage_set_` is filled by `OPEN_CHANNELLER_SLAB_STAGE` execs,
  `079#activity-group-loading-execs`), the day counted from the record's begin, not the calendar
  entry, so an opened stage stays open once the calendar drops the entry, as official's saved set
  does; one challenge per round in round order, its camps in id
  order (`group_id`, `reward_id`, `pos` from the group's scene block entry, left out when no block
  lists it) and the saved active camp index. `buff_num` is not sent: the 7.2 rows carry no
  `buffNum`. `dungeon_info` stays unset, as official's `toClient` leaves it.
- `buff_info`: present and empty, as official with no buff tokens; buffs, schemes and assists are
  not built, and 7.2 maps no scheme or energy field (obfuscated in the dump, parked by AstaPS).
- `loop_dungeon_stage_info`, only with a `ChannellerSlabLoopDungeonPreviewExcelConfigData` row
  for the activity (017 loads it as `SlabLoopPreviewRow`, `openDay`): `open_time` from its
  `openDay`; one dungeon per loop dungeon index a difficulty row names that has a loop dungeon
  row (official `onPreStart` and `loop_dungeon_map`; 5 to 7 in 7.2), at score 0, no conditions,
  first pass not taken, `open_time` from its own `openDay`. Official opens the stage and each
  dungeon by server-only execs (`OPEN_CHANNELLER_SLAB_LOOP_DUNGEON_STAGE` and `..._LOOP_DUNGEON`,
  `079#activity-group-loading-execs`); their `openDay` stands in (agent pick, as the stages).
  Nothing changes the loop data (no 7.2 command enters, settles or rewards a loop dungeon), so it
  is built, not saved.
- Sending: official's opening execs send `notifyClientData`, so the daily refresh registers the
  open camps and resends the info only when a listed stage, the loop stage or a loop dungeon
  opened on a day since the last registration (`opens_between`): the start, the login or the last
  refresh, kept unsaved per player in `SlabDays` (a stalled day timer crosses several days in one
  refresh); a camp take resends it too, since official's
  `ChannelerSlabStageActiveChallengeIndexNotify` has no 7.2 command id (agent pick, as
  `vintage_camp.rs`).
- Tests (`channeller_slab.rs`): `the_detail_lists_each_stage_with_its_rounds_camps_and_active_index`,
  `stages_and_loop_dungeons_open_from_their_open_day`,
  `open_times_and_the_play_end_fall_on_the_begin_of_their_days`,
  `an_activity_without_a_slab_preview_row_has_no_detail`,
  `taking_a_camp_reward_resends_the_detail_at_the_rounds_next_camp`,
  `days_open_something_only_when_a_listed_stage_or_loop_dungeon_opens_in_them`,
  `a_daily_refresh_resends_the_slab_only_on_a_day_something_opens`,
  `a_refresh_crossing_several_days_resends_the_slab_when_a_skipped_day_opened_something`,
  `a_slab_whose_calendar_entry_is_removed_keeps_its_opened_stages_open`; 017's
  `slab_previews_read_the_stay_time_and_the_loop_dungeon_open_day`; the protocol's golden
  `v72_activity_info_reads_the_channeler_slab_detail_at_89`. That `GetActivityInfoRsp` carries
  the stages is an in-game check; the 7.2 client draws no page for 2004 (progress, 11-26 entry).

### Roguelike dungeon and rogue diary (not built)

For 053's eleven roguelike and rogue diary names (batch 17; human, 2026-11-21: every `ScriptLib`
function; the orchestrator's banked answer lets calendar batches add per-activity logic). Neither
kind is built and neither gets a `KINDS` entry: each official runtime stops on data no source
holds or on requests 7.2 cannot send, so 053 binds the names on official's no-runtime path with
`opening_of_type` alone (agent pick, pending review: no runtime nothing could construct).

- `NEW_ACTIVITY_ROGUELIKE_DUNGEON` (2201, activity 2008, official `RoguelikeDungeonActivity`
  with `RogueLikeDungeonRuntimeMgr` and `RoguelikeMiscMgr`). Its entry,
  `RoguelikeSelectAvatarAndEnterDungeonReq` (7.2 command 9347), picks each level's dungeon with
  `randomDungeonIdByStageAndLevel` from `RoguelikeDungeonWeightExcelConfig`, and
  `constructDungeon` refuses without that row; the card pools, the curse pool and the trap and
  guard counts come from the same table (`079#roguelike-dungeon-weights`). So no dungeon is ever
  entered by the activity (official `DungeonScene::isEnterByRoguelikeActivity`, its
  `RogueDungeonContext`) and the runtime is never valid. The readable 7.2 rows
  (`RogueDungeonCellExcelConfigData`'s cells, `adjacencyCellList`, `mapCoordinate`,
  `specialType` and `isInitCell`; `RogueStageExcelConfigData`; `RoguelikeCardExcelConfigData`'s
  effect keys) stay unloaded until a runtime reads them (017). `RogueSequenceExcelConfigData`'s
  cell type ranges and `RogueMonsterPoolExcelConfigData`'s pools are scrambled in 7.2 (client
  recovery, 017). The request has no base response command, so it is not in `stubs.rs` either
  and the 7.2 client gets no answer. Lent avatars (official `enterInitDungeonLevel`'s mirror
  snapshots) wait on the entry.
- `NEW_ACTIVITY_ROGUE_DIARY` (2704, activity 2013, official `RogueDiaryActivity` with
  `RogueDiaryRuntimeMgr`). A play starts only through `StartRogueDiaryPlayReq` and
  `EnterRogueDiaryDungeonReq`, neither with a 7.2 command id (009), and its rooms come from
  `RogueDiaryRoundRoomExcelConfigData`'s room pools, scrambled in 7.2 (`CECKCOGFKKI`, client
  recovery, 017). So no runtime ever runs: official `getIsRunning` is false, `getStageId` 0.
- Not built, for both: their detail infos, stage records, coins, cards, runes, shikigami and
  curses, the diary's rounds, rooms, tiredness, repair and revive, and every request (stubbed,
  or unanswered where the base schema gives no response command).

Both kinds are built past this since 11-30: "Stubbed kinds, part 3" and "Roguelike runs and the
rogue diary start".

### Treasure map, winter camp and find hilichurl kinds (reduced)

For 053's batch 21 (human, 2026-11-21: every `ScriptLib` function; the orchestrator's banked
answer lets calendar batches add per-activity logic). Each kind keeps only the state its
`ScriptLib` names read, in its record's `detail`; no 7.2 script calls them.

- `TREASURE_MAP` (1204, official `TreasureMapActivity`, `treasure_map.rs`,
  `TreasureMapDetailBin`). At start, official `initAllRegionGroups` reduced: for each
  `TreasureMapRegionExcelConfigData` row by id, `sum(spotNumList)` distinct groups of its
  `groupList` drawn with `WorldRng` in random order, the first `spotNumList[0]` holding
  `tokenNumList[0]` tokens, the next `spotNumList[1]` `tokenNumList[1]`, and so on; and one
  `BonusTreasureSolutionExcelConfigData` id per `TreasureMapBonusRegionExcelConfigData` row by
  id, distinct, drawn at random, keyed by the row's `groupId` (official: more bonus spots than
  solutions leaves the rest without one). `bonus_solution` reads the drawn row's `solution`;
  `spot_reward` returns the group's tokens and the misc drop: for the tier whose token count
  equals the group's, `miscDropId` when a roll in 1..=10000 is at most `miscDropProbList` of
  that tier (official `queryGeneralRewardAddTokens`). `treasure_map_row` is the activity's
  `TreasureMapExcelConfigData` row. Built past this under "Treasure map regions, detector and
  bonus spots".
- `WINTER_CAMP` (2301, official `WinterCampActivity`, `winter_camp.rs`, `WinterCampDetailBin`).
  At start `drop_gen_index` is a `WorldRng` draw. At start, login and each daily refresh, official
  `tryStartNextExplore` and `tryStartNextBattle`: while the content is open and the current stage
  is finished (stage 0 counts as finished), the next `WinterCampExploreExcelConfigData` (or
  `WinterCampBattleExcelConfigData`) row after the current by `(priority, id)` starts once the
  day index after start reaches its `openDay`; an explore stage starts with no drifts taken and
  `drop_group_index = drop_gen_index % dropGroups.len()` (a row with no drop group does not
  start). `snow_drift(config_id, drift_count)` is official `onSnowDriftInteract`'s state part:
  refused for a drift already taken or once `drift_count` are taken; else with `remaining =
  drift_count - taken`, `r` a `WorldRng` draw below `remaining`, and the stage drop group's ids
  not yet given (ascending), the drop is the `r`th of them, or none past their end; it is
  recorded, and the stage finishes when `drift_count` are taken, starting the next. The settle
  closes the content. Not built: registering the stage bundles with 069 (official
  `registerGroupBundle`; no seam lets this crate reach 069), the battle finish (a challenge
  finish event), `WinterCampStageInfoChangeNotify` (no 7.2 command), races, snowmen, gifts,
  rewards and the detail info.
- `FIND_HILICHURL` (1505, official `FindHilichurlActivity`, `find_hilichurl.rs`,
  `FindHilichurlDetailBin`): `finished_day_index`, 0 at start. `finish_level(group)` is official
  `tryFinishLevel`: the next level is the activity's `FindHilichurlExcelConfigData`
  `HiliWeiIdList` row of `FindHilichurlHiliWeiExcelConfigData` whose `dayIndex` is
  `finished_day_index + 1` (no open day check, as official); its `groupId` must be `group`.
  A finish raises the index and updates the conds; the cond hook answers
  `FINISH_FIND_HILICHURL_LEVEL_EQUAL` (index equals param 1) and `_LESS` (index below it). The
  settle closes the content, refusing later finishes. Not built: assignments, the finish event,
  and the detail info.
  `TreasureMapExcelConfigData` row. Not built: regions and their unlock, the detector, fragments,
  the mp groups (none drawn, so official's mp branch never runs), the bonus challenge, tokens as
  currency, quests and the detail info.
- `WINTER_CAMP` (2301, official `WinterCampActivity`, `winter_camp.rs`) and `FIND_HILICHURL`
  (1505, official `FindHilichurlActivity`, `find_hilichurl.rs`): built past this reduced state,
  under "Winter camp and find hilichurl kinds".
- `DIG` gets no kind. `CRYSTAL_LINK` is built under "Crystal link kind".

### Treasure map regions, detector and bonus spots (`treasure_map.rs`, agent, FEA-273)

Official `TreasureMapActivity` past its draws, read in full from hk4e-sources. Official redraws
the groups at every load from a seed of uid, activity and schedule; the saved draw stands in.

```rust
// save.proto, TreasureMapDetailBin 3..=6 (official TreasureMapScheduleBin without the mp fields)
message TreasureMapRegionBin { region_id = 1; current_progress = 2; repeated done_groups = 3;
    is_region_detected = 4; fragment_share = 5; }
message TreasureMapBonusBin { config_id = 1; is_active = 2; is_done = 3; is_challenge_open = 4;
    map<uint32, uint32> fragments = 5; }    // fragment index to the region that gave it
// treasure_map.rs
pub struct TreasureReads { pub worktop_pos: fn(&mut World, GroupId, GadgetId) -> Option<Vec3> }
pub fn add_tokens(world: &mut World, player: Entity, count: u32);
pub fn detect(world: &mut World, player: Entity, from: Vec3, probe: Probe)
    -> Result<TreasureMapDetectorData, Retcode>;
pub struct Probe { pub radius: u32, pub range: u32 }    // the widget's radiusSucc, detectRange
pub fn on_challenge_finished(world: &mut World, player: Entity, group: GroupId, index: u32,
    success: bool);
```

- Start (official `compatibleInit`): one region bin per `TreasureMapRegionExcelConfigData` row
  by id, one bonus bin per `TreasureMapBonusRegionExcelConfigData` row by id. Each region's
  `fragment_share` is official `randomSelectRegionBonusFragments`: a bonus's `fragmentNum` split
  evenly over the regions whose `fragmentBonusId` names it, the remainder to that many of them
  drawn with `WorldRng`.
- The active region (official `getActiveRegion`): the region at `active_region_index`, while now
  lies from the begin of its `unlockDay` to the begin of day `treasureDays + 1` (official
  `getBeginTimeByOpenDay` from the record's begin). The guide quest only logs, as official.
- Start, login and each daily refresh (official `tryRegisterActiveRegionGroups` and `doRefresh`):
  while the treasure lasts, the active region's drawn groups not yet done are registered at the
  region's `reviseLevel`; once it is over, every region and bonus group is unregistered at once.
  Start, login, a region finished and every cond recheck (standing in for official's guide quest
  finish, which the recheck follows) run official `tryUnlockBonusRegions`: a bonus whose
  `unlockRegionId` is 0 once the guide quest is finished, or whose region is done (official
  `isRegionDone`: `active_region_index` at or past the region's index), and that is neither
  active nor done, has its group registered at level 0 and turns active.
- Tokens (official `addToken`, the virtual item 114 of `PlayerItemComp::addVirtualItem`): player
  core reports item 114 obtained as `AppliedVirtual::TreasureMapToken`, and the kind's
  `ItemsObtained` reader adds them. With an active region, its progress grows by at most what
  is left of its `tokenNum` and the currency by the same; with the region full, the whole count
  goes to the currency; with no active region nothing is added (official 860).
- A reward take (official `onTakeGeneralRewardEvent`), after the grant that added its tokens:
  a bonus group opens that bonus's challenge and broadcasts `TreasureMapDetectorDataNotify` with
  region id `regions + bonus id`; a group of the active region is unregistered when out of range
  and recorded done; then, with progress at `tokenNum`, the region's groups are unregistered at
  once, the detector notify is broadcast with `is_region_detected` false, the active index moves
  on, `TRIGGER_TREASURE_MAP_DONE_REGION` reports (params activity, schedule, region; official
  `tryCorrectProgress(1)`), bonuses unlock and the next region's groups register. Fragments
  (official `tryGrantRandomFragments`) are granted when the region finishes: what is left of
  its share, at free indices drawn with `WorldRng`, resending the detail. Last the detector
  notify of the active region is broadcast.
- `queryGeneralRewardAddTokens`: a bonus group pays no tokens.
- The detector (official `WidgetTreasureMapDetector::onQuickUse`, then `detectTreasureSpot`):
  the widget's refusals as before, `ACTIVITY_CLOSE` without an opening treasure map; then each
  active bonus neither done nor open whose group's reward worktop gadget (the activity's
  `rewardWorktopGadgetId`, its first in config id order) lies within `range` answers that spot;
  else no active region is 1584, the avatar past `regionRadius + radius` on the plane 1583 and in
  3D 1581; else every undone group's worktop is a spot, and one within `range` marks the region
  detected (saved), else 1581. A success broadcasts `TreasureMapDetectorDataNotify` (9329) to
  the world; the widget's cooldown group starts on success or failure.
- Bonus challenge (official `onChallengeFinishEvent`): a successful challenge of index
  `bonusChallengeIndex` in a bonus group whose bonus is not done grants the bonus's `rewardId`
  drop, marks it done and unregisters the group; official's `TreasureMapBonusChallengeNotify`
  has no 7.2 command, so the detail is resent (agent pick, as `channeller_slab.rs`).
- Cond `TREASURE_MAP_BONUS_SPOT_GOT_ANY_FRAGMENT`: param 1's bonus holds a fragment.
- The detail (official `toClient`): the record's regions with id, start time (the begin of
  `unlockDay`), centre and radius; the bonuses with id, active, done, fragment indices and the
  drawn solution; `treasure_close_time` (day `treasureDays + 1`), `preview_reward_id`,
  `min_open_player_level` (a schedule's `PLAYER_LEVEL_GREATER` param plus 1, read from the
  activity's open conds) and `is_mp_challenge_touched` false.
- Not built: the mp groups (the 7.2 region rows carry no `mpGroupId`, so official's mp branch
  never runs on 7.2 data), the fragment drawn mid-region (its probability is lost in the
  hk4e-sources decompile), the detector's play team entity and its timer, the detector's removal
  once the treasure ends (official `checkAndRemoveDetector`, which clears the widget slot), the
  token spend (shop costs, 064), and the currency, region active, pre and guide task notifies
  (no 7.2 command). The detail's progress, goal, currency and active index are built since
  11-27 (progress); the mp spot flags and `total_mp_spot_num` stay unset with the mp groups.
- Tests (`treasure_map.rs`): `regions_and_bonuses_get_their_bins_and_fragment_shares_at_start`,
  `fragments_split_evenly_with_the_remainder_drawn`,
  `the_active_region_is_the_indexed_one_inside_its_days`,
  `the_start_registers_the_active_regions_undone_groups_at_its_revise_level`,
  `tokens_fill_the_active_region_and_the_currency`,
  `a_full_region_keeps_its_tokens_as_currency_only`, `obtained_token_items_are_added`,
  `taking_a_spot_records_it_done_and_unregisters_it`,
  `the_last_spot_finishes_the_region_grants_its_fragments_and_registers_the_next`,
  `a_bonus_unlocks_once_its_region_is_reached`, `the_bonus_gate_needs_the_guide_quest_or_its_region`,
  `taking_a_bonus_reward_opens_its_challenge`,
  `a_won_bonus_challenge_pays_once_and_unregisters_its_group`,
  `the_detector_finds_a_spot_in_range_and_marks_the_region`,
  `the_detector_answers_far_away_not_found_and_finished_today`,
  `the_detail_lists_regions_bonuses_and_the_close_time`,
  `the_fragment_cond_reads_the_bonus_fragments`; 017's rows read their 7.2 fields; player core's
  `classify` knows item 114. In-game: the detector shows the region and a spot, a dug spot adds
  tokens, finishing a region opens the next.

### Dig search targets

Official `DigActivity::searching_target_map_`, runtime only: `DigTargets` (a component on the
player, never saved), bundle id to `{group, config_id, pos, center}`. `set_target` answers
whether it changed; `clear_searching_gadgets` is official `clearSearchingGadget` with no dig
scanner gadget to destroy (072 builds no `DigScanner` widget). Nothing else reads them yet.

Tests (`treasure_map.rs`, `winter_camp.rs`, `find_hilichurl.rs`, `dig.rs`, on the crate's
harness): `spot_tokens_split_by_tier_over_distinct_groups`,
`bonus_solutions_are_distinct_and_keyed_by_group`, `a_spot_rolls_its_tier_misc_drop`,
`the_start_draws_the_tokens_and_solutions_a_spot_then_reads`,
`the_open_exec_starts_the_first_stages_on_their_open_day`, `a_snow_drift_drop_comes_from_the_stage_group`,
`the_last_snow_drift_finishes_the_stage_and_starts_the_next`,
`pick_drop_skips_given_drops_and_answers_none_past_them`,
`a_level_finishes_from_its_group_and_updates_the_conds`,
`a_settled_find_hilichurl_refuses_its_levels`, `the_dig_target_changes_once_per_bundle`.
In-game, on the three kind files in the crate's `INDEX.md`: scheduling each kind's 7.2 activity
(5011, 2009, 5024) lists it and its detail reads back after a relog; nothing else is reachable.

### Winter camp and find hilichurl kinds (`winter_camp.rs`, `find_hilichurl.rs`, agent)

Read against official 3.4 `winter_camp_activity.cpp`, `find_hilichurl_activity.cpp`,
`ActivityWinterCampExcelConfig.cpp` and `ActivityMimiTomoExcelConfig.cpp`. Replaces the reduced
bullets above.

```rust
// kind.rs: a new hook, false in `base`
/// Official `execAction` override: a cond exec only the kind runs; false when it has none.
pub on_exec: fn(&mut World, Entity, ActivityId, NewActivityActionType) -> bool,

// group_bundle.rs
/// Official `unregisterGroupBundle(bundle_id, false)`; the seam runs 069's `unregister`.
pub struct UnregisterGroupBundle { pub uid: Uid, pub bundle_id: u32 }

// winter_camp.rs
pub struct WinterCampReads { pub group_gadgets: fn(&mut World, GroupId) -> Option<u32> }
pub fn battle_challenge_succeeded(world: &mut World, player: Entity, activity: ActivityId,
    bundle_id: u32, challenge_index: u32) -> bool;
pub fn race_settled(world: &mut World, player: Entity, activity: ActivityId, gallery_id: u32,
    score: u32) -> bool;
fn detail_info(tables: &WinterCampTables, saved: &WinterCampDetailBin)
    -> WinterCampActivityDetailInfo;

// find_hilichurl.rs
fn close_content(world: &mut World, player: Entity, activity: ActivityId);
fn assignment_quests(tables: &ActivityTables, activity: ActivityId) -> Vec<MainQuestId>;
fn detail_info(tables: &ActivityTables, activity: ActivityId, saved: &FindHilichurlDetailBin,
    content_days: Option<u32>, cx: &DetailCx) -> Option<FindHilichurlDetailInfo>;
```

- Kind execs: 017's `NewActivityActionType` gains `OPEN_WINTER_CAMP_EXPLORE`, `_BATTLE`,
  `_RACE`, `CLOSE_WINTER_CAMP_CONTENT` and `CLOSE_FIND_HILICHURL_STAGE`; `cond_exec.rs` parses
  them as `CondAction::Kind` and runs them through the record's kind `on_exec` (official
  per-kind `execAction`). They are server cond columns (`079#activity-schedules-and-conditions`):
  official 3.4 puts the three opens on 2009005 and the closes on 2009014 and 5024003.
- Winter camp stages start as official: nothing at `on_start` but the drop seed (`onStart` runs
  after the conds, so the first explore's drop group is `0 % len`, as official). The explore and
  battle opens mark a stage-0 kind finished and run `tryStartNextExplore` or `tryStartNextBattle`;
  the race open sets `is_race_started` and runs `tryStartNextRace`. `on_login` and
  `on_daily_refresh` run all three. A started explore saves `total_progress`, its group's gadget
  count from `WinterCampReads` (the seam reads the group's script); a stage of a closed content
  never starts. The close exec sets `is_content_closed` and resends the info; the settle no longer
  closes it, as official `onSettle` does not.
- Races, official `tryStartNextRace`: once started, every `WinterCampRaceExcelConfigData` row whose
  `openDay` the day index reached and not yet held joins `races` (ascending id) with its
  `groupLinkID` bundle registered; any new race resends the info. `race_settled` is official
  `onGalleryFinishEvent`: the race of the gallery, held, a score above its best keeps it. Its
  caller, the triathlon gallery's settle (official `TriathlonGallery::onStop`), is 051's and not
  built, so no 7.2 race reaches it yet.
- Battle finish, official `onChallengeFinishEvent`: a successful challenge whose group's bundle
  (069's `bundle_of_group`) and index match the current unfinished battle row's `groupLinkID`
  and `challengeIndex` finishes it (`finishBattle`). The seam routes world-group's
  `ChallengeFinished` of the scene owner. A finished explore (last drift) or battle unregisters
  its bundle (`UnregisterGroupBundle`) and starts the next stage.
- Detail, official `toClient`: `is_content_closed`; `explore_info` with `id`, `is_finished` and,
  for a stage with a row, `cur_progress` (drifts taken) and `total_progress`; `battle_info` with
  `cur_progress` 0 or 1 of 1; `race_info_list` with `id` and `max_score`. 7.2's detail has no
  taken reward or wish lists; `used_item_list` sums the snowmen's parts (below).
- Not sent: `WinterCampStageInfoChangeNotify` (official `sendStageInfoNotify` after every stage
  change and daily refresh) and `WinterCampRaceScoreNotify`, neither with a 7.2 command.
- Snowmen, official `onEditSnowmanCombinationReq` ("Winter camp snowmen" below). Not built,
  each because the 7.2 client has no command for its request: gifts and
  wishes (`WinterCampGiveFriendItemReq`, `WinterCampAcceptGiveItemReq`,
  `WinterCampAcceptAllGiveItemReq`, `WinterCampSetWishListReq`, `WinterCampGetFriendWishListReq`,
  `WinterCampGetCanGiveFriendItemReq`, `WinterCampGetRecvItemListReq`), the explore and battle
  rewards (`WinterCampTakeExploreRewardReq`, `WinterCampTakeBattleRewardReq`) and
  `WinterCampTriathlonRestartReq`. The activity coins go with them, as does the home furniture
  snowman count (official `onHomeCustomFurnitureChangeEvent`), which only the gifts read.

### Winter camp snowmen (`winter_camp.rs`, game seam `winter_camp.rs`, agent)

Official 3.4 `WinterCampActivity::onEditSnowmanCombinationReq`, `checkUsedItemNumLimit`,
`updateActivityUsedItemInfo`, `getSnowmanCompleteNum` and `WinterCampSnowmanCompleteWatcher`.

```rust
// winter_camp.rs
pub fn check_snowman_group(world: &World, player: Entity, group_id: GroupId)
    -> Result<(), Retcode>;
pub fn edit_snowman(world: &mut World, player: Entity, gadget_id: GadgetId,
    used_items: &BTreeMap<ItemId, u32>) -> Result<(), Retcode>;
pub fn report_snowman_edit(world: &mut World, player: Entity);
```

- 017 reads `WinterCampSnowmanExcelConfigData` (`WinterCampSnowmanRow`, keyed by schedule: its
  `groupIdList` and `itemIdList`); the 7.2 client holds the row.
- The request, in official order (game seam, console `wintercamp snowman`, as the 7.2 client has
  no command id for it): no opening winter camp `ACTIVITY_CLOSE`; no scene
  `CUR_SCENE_IS_NULL`; not the world owner `NOT_IN_SELF_SCENE`; no gadget of the entity id
  `ENTITY_NOT_EXIST`; a gadget with no custom tree, or whose group the schedule's snowman row
  does not list (`check_snowman_group`), `WINTER_CAMP_GADGET_INVALID`; a tree world-gadget's
  `check_tree` refuses `GADGET_CUSTOM_COMBINATION_INVALID`; then `edit_snowman`, then the
  gadget's tree is replaced (`update_tree`, its `GadgetCustomTreeInfoNotify`), then
  `report_snowman_edit` (official `triggerWinterCampSnowmanEdit` comes last).
- `edit_snowman`: the edited snowman's counted parts plus every other snowman's must all be held
  (`ITEM_COUNT_NOT_ENOUGH`); then the snowman's parts replace its old ones in
  `WinterCampDetailBin.snowmen` (gadget id to `WinterCampSnowmanBin.used_items`) and the info is
  resent. `report_snowman_edit` reports `TRIGGER_WINTER_CAMP_SNOWMAN_COMPLEIET`. Pass parts are not checked,
  as official. The settle and the content close do not refuse an edit, as official.
- The watcher is set to the number of snowmen whose part counts sum to at least p0, never
  lowered, on each edit and when added (refreshable).
- The detail's `used_item_list` is every snowman's parts summed by item, ascending.
- Tests (`winter_camp.rs`): `a_snowman_needs_the_opening_camp_and_a_group_its_schedule_lists`,
  `every_snowmans_parts_must_be_held_at_once`, `the_detail_sums_every_snowmans_parts_by_item`,
  `the_snowman_watcher_counts_the_snowmen_of_at_least_its_parts`,
  `a_snowman_watcher_counts_the_snowmen_built_before_it_was_added`; 017
  `a_snowman_row_reads_its_schedule_groups_and_items`; the seam
  `the_console_line_reads_the_snowman_entity_and_its_nodes`. In-game under FEA-343, blocked on
  client recovery for the request itself.
- Find hilichurl assignments, official `FindHilichurlLevelInfo.quest_id_vec`: 017's
  `FindHilichurlAssignmentExcelConfigData` rows (`dayIndex`, `index`, `questID`) the activity's
  `assignmentIdList` names. Their quests are accepted by the base `ACCEPT_QUEST` cond execs;
  `FindHilichurlAcceptQuestNotify` and `FindHilichurlFinishSecondQuestNotify` (official's
  `ACCEPT_QUEST` and `LOAD_DYNAMIC_GROUP` overrides) have no 7.2 command, so they are not sent.
- `close_content`, official `closeFindHilichurlContent`: run by the close exec and by the settle
  when the exec has not: closed, every assignment's main quest cancelled by day then `index`
  (official `clearAllQuests`), the info resent. Official also clears the base's game time groups,
  which this crate does not hold. `on_daily_refresh` resends the info, as official.
- The finish event is the `FINISH_FIND_HILICHURL_LEVEL` watcher report ("Play watcher leaves").
  `SetGameTimeEvent`'s group event on the next level's group (official `onSetGameTimeEvent`)
  is not built: no game time event reaches this crate.
- Find hilichurl detail, official `toClient`: `day_index` (the record's day), `player_day_index`
  (the smaller of `finished_day_index + 1` and the day), one `day_content_info_list` entry per
  level day ascending with `start_time` its open time (`begin_secs_by_open_day`),
  `is_content_closed`, `content_close_time` (the open time of the `DAYS_GREAT_EQUAL` day of the
  activity cond whose meet closes the stage, official `content_duration`; 0 without one),
  `is_end_quest_accept` (the `endQuestId` parent quest held), `min_open_player_level` (the
  schedule's `PLAYER_LEVEL_GREATER` param plus one, 0 without one). No level, no detail.

Tests:

- `winter_camp.rs`: `the_open_exec_starts_the_first_stages_on_their_open_day`,
  `the_last_snow_drift_finishes_the_stage_and_starts_the_next`,
  `each_started_stage_registers_its_group_link_bundle`,
  `its_battle_challenge_finishes_the_stage_and_starts_the_next`,
  `races_open_by_their_day_once_the_race_exec_ran`, `a_race_keeps_its_best_score_from_its_gallery`,
  `the_close_exec_closes_the_content_on_its_day`, `the_detail_reports_each_stage_and_race`.
- `find_hilichurl.rs`: `the_close_exec_closes_the_content_on_its_day`,
  `the_assignment_quests_go_by_day_then_index`, `the_detail_lists_each_day_from_its_open_time`.
- 017: `a_race_row_reads_its_gallery_bundle_and_day`,
  `a_battle_row_reads_its_bundle_and_challenge_index`,
  `a_find_hilichurl_assignment_reads_its_day_order_and_quest`.
- In-game, unticked in the catalogue (FEA-343, FEA-344): the 7.2 client draws no page for 2009 or
  5024 (R12-1), so the checks read the packets and the server log.

### Hide and seek (`hide_and_seek.rs`, agent, 053 batch 14)

For 053's hide and seek names (batch 14; human, 2026-11-21: every `ScriptLib` function), read
against official 3.4 `HideAndSeekActivity` and `ActivityHideAndSeekExcelConfigMgr`. The
`HIDEANDSEEK` kind (1504) keeps the play counter and in-play state its scripts and its start
read; 051 runs the play itself.

```rust
pub(crate) const KIND: ActivityKind;   // HIDEANDSEEK: on_start and on_settle clear the state

/// Official `play_index_`, `cur_map_id_` and `is_in_play_`: runtime only, as official.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HideAndSeekState { pub play_index: u32, pub cur_map_id: u32, pub in_play: bool }

pub fn opening_hide_and_seek(world: &World, player: Entity) -> Option<ActivityId>;
pub fn state(world: &World, player: Entity, activity: ActivityId) -> HideAndSeekState;
/// Official `initHideAndSeekPlay`'s counter: refused in play, else the next play index.
pub fn next_play_index(world: &mut World, player: Entity, activity: ActivityId) -> Result<u32, Retcode>;
pub fn set_in_play(world: &mut World, player: Entity, activity: ActivityId, map_id: u32);
/// Official `onHideAndSeekEnd` on the opening activity.
pub fn end_play(world: &mut World, player: Entity);
/// Official `getPersonal{Hunter,Hider}SkillGalleryIndexVec` over the camp's v4 `picked` slots;
/// `None` when a slot's skill has no gallery index (079).
pub fn skill_gallery_indexes(data: &ResourcePack, activity: ActivityId, camp: HideAndSeekCamp,
    picked: &[Option<u32>; 3]) -> Option<Vec<u32>>;
```

- `next_play_index` refuses (`FAIL`) while `in_play` or `cur_map_id` is set, else adds 1 and
  answers it; official counts a play whose start then fails, so the seam calls it after its own
  checks and before 051's `start`.
- The personal skills are, per slot `COMMON`, `SKILL1`, `SKILL2`, the activity's default: the
  first skill of its `ActivityHideAndSeekBasicConfigData.skillList` that is `isDefault` with that
  camp and slot (official `getDefaultSkillConfigId`). Official prefers a selected skill
  (`getSelectedOrDefault*Skill`); the picks are 051's v4 ids held in the play (q207), so a picked
  slot takes the index of the 3.4 skill row with the pick's `skillID` and camp, and a pick
  without one keeps the slot default's (agent, WLD-386). The indexes are the pack's seeded
  `galleryAbilityGroupIndex` (079#hide-and-seek-skill-gallery-indexes).
- Hider counts (H26-3, 051's "Hide and seek roles and single avatar"): `hider_count`,
  `count_identity` and `choose_hunter`, the count in the record's `HideAndSeekDetailBin`.
- Not built: map unlocks and choices, skill selection, avatar selection, ready, disappear times, the
  detail info's map and skill lists, the draft and match starts (071 refuses activity draft execs),
  and the GM sub-commands other than 034's `hideandseek`.
- Tests: the counter, its refusal in play, the clear on a new schedule; the defaults of 5111's
  skill list per camp; `None` for a skill without an index.

### Chess (`chess.rs`, agent, FEA-345)

Official 3.4 `ChessActivity` (type `CHESS` 2002; 7.2's activity 5037, whose 12 `DUNGEON_CHESS`
dungeons 7400 to 7411 are maps 9999 (the teach map), 1 to 10 and 10000 (dungeon 7411)). The
rounds, card picks, building and settle belong to official `ChessMultistagePlay` (051's type 5
play), which the group module `TowerDefense_Challenge` starts and drives; no source holds its
body (`079#tower-defense-controller-scripts`), and every chess dungeon passes on
`DUNGEON_COND_END_MULTISTAGE_PLAY` of its main group's play 999, so none can settle. The 7.2
client also lacks `EnterChessDungeonReq`'s command id (009, PRO-159) and every chess play request
and notify (`ChessPickCardReq`, `ChessManualRefreshCardsReq`, `ChessPlayerInfoNotify`,
`ChessSelectedCardsNotify`, the left and escaped monster notifies). The client holds the entry
and the notifies as classes without a command id, so none can reach it (client recovery, 009
12-01). The kind is built down to what official's activity half does without the play (agent):

```rust
// resources excel/chess.rs, as `ActivityTables::chess`; all three optional
/// `ActivityChessMapExcelConfigData`, keyed by `chessMapID`.
pub struct ChessMapRow {
    pub chess_map_id: u32,
    pub dungeon_id: u32,
    pub unlock_day: u32,
    pub is_teach_map: bool,
    pub prev_map_id: u32,
}
/// `ActivityChessLevelExcelConfigData`, keyed by `level`.
pub struct ChessLevelRow { pub level: u32 }
/// `ActivityChessScheduleExcelConfigData`, keyed by `day`.
pub struct ChessScheduleRow { pub day: u32 }
pub struct ChessTables {
    pub maps: Table<ChessMapRow>,
    pub levels: Table<ChessLevelRow>,
    pub schedules: Table<ChessScheduleRow>,
}
impl ChessTables {
    /// Official `getMapConfigByDungeonId`.
    pub fn map_of_dungeon(&self, dungeon_id: u32) -> Option<&ChessMapRow>;
    /// Official `getMaxChessLevel`, 0 without rows.
    pub fn max_level(&self) -> u32;
    /// Official `getMaxDayIndex`, 0 without rows.
    pub fn max_day(&self) -> u32;
}

// feature-activity chess.rs; `KINDS` gains crate::chess::KIND
pub(crate) const KIND: ActivityKind; // on_start, on_login, on_daily_refresh, on_exec, detail
/// Official `checkEnterDungeon`, for an opening record.
pub(crate) fn check_enter_dungeon(world: &World, player: Entity, activity: ActivityId,
    schedule: ActivityScheduleId, dungeon_id: DungeonId) -> Result<(), Retcode>;
/// Official `onEnterChessDungeonReq` and `enterChessDungeon`'s checks.
pub fn start_chess(world: &World, player: Entity, map_id: u32) -> Result<DungeonStart, Retcode>;
/// Official GM `CHESS FINISH_MAP`, `CLEAR_FINISHED_MAP` and `SET_LEVEL`.
pub fn finish_map_by_gm(world: &mut World, player: Entity, map_id: u32) -> Result<(), Retcode>;
pub fn clear_finished_maps_by_gm(world: &mut World, player: Entity) -> Result<(), Retcode>;
pub fn set_level_by_gm(world: &mut World, player: Entity, level: u32) -> Result<(), Retcode>;

// dungeon_context.rs
pub enum ActivityDungeon { /* .. */ Chess { map_id: u32 } }
```

- Save: `ChessDetailBin { uint32 level = 1; repeated uint32 finished_maps = 2;
  bool is_teach_dungeon_finished = 3; bool is_content_closed = 4; }` in `save.proto`, the
  finished maps ascending (official's `std::set`); the exp and daily obtained exp are under
  "Chess exp and level" below; the coin and punish end under "Chess coins and punish window".
- `on_start`: level 1 on the detail the opening execs left, so a record opened on or after the
  close day stays closed (official `onStart`). A new schedule starts a fresh record, which stands
  in for official `onClear`.
- `on_login` (agent): a record opened before this kind existed has an empty detail and its close
  exec ran as a no-op on the base kind, so a level 0 becomes 1, and an open content whose met cond
  carries `CLOSE_CHESS_CONTENT` is closed.
- `on_exec`: `NEW_ACTIVITY_ACTION_CLOSE_CHESS_CONTENT` (the 7.2 pack's cond 50370104) sets
  `is_content_closed` once and resends the info (official `execAction` and `closeContent`); 017's
  `NewActivityActionType` gains `CloseChessContent`. Other actions fall to the base.
- `on_daily_refresh`: resends the info (official `onDailyRefresh`).
- `detail`: `chess_info` with the level, the exp, the finished maps, the teach flag,
  `content_close_time` the begin of day `max_day + 1` from the record's begin (official
  `getContentCloseTime`; day 15 on 7.2 data) and `is_content_closed`. 7.2's
  `ChessActivityDetailInfo` has no `obtained_exp`, `available_exp` or `punish_over_time`.
- `check_enter_dungeon`, in official's order: no map row for the dungeon `FAIL`; content closed
  `ACTIVITY_CLOSE`; the schedule's day index below the map's `unlockDay` `CHESS_MAP_LOCKED`; a
  teach map already finished (the flag, or its id in the set) `CHESS_TEACH_MAP_FINISHED`, else
  a teach map passes; any other map before the teach map is finished
  `CHESS_TEACH_MAP_UNFINISHED`, then its `prevMapID` not finished `CHESS_PREV_MAP_UNFINISHED`.
  `check_enter_activity_dungeon` runs it for `DUNGEON_CHESS` after finding the opening record, so
  050's candidate team refuses as official `checkEnterActivityDungeon` does. A dungeon match asks
  `check_match_dungeon` instead (below).
- `start_chess`: no opening `CHESS` record `ACTIVITY_CLOSE`; no map row `FAIL`; then
  `check_enter_dungeon` of the map's dungeon (official runs it in `enterDungeon`'s
  `checkEnterSpecialDungeon`, which the seam's solo entry does not ask). The start is the map's
  dungeon, no revise level, context `ActivityDungeon::Chess { map_id }`: official sets no dungeon
  extra data, the variant only carries 034's request (agent). Official hands the map's
  `entryPointId` to `enterDungeon` as the return point of the scene the player leaves; 034's
  `actdungeon` enters every kind at point 0, so it is not read.
- 034: `actdungeon chess <map_id>`, the stand-in for `EnterChessDungeonReq` while its command id
  is unrecovered. The request itself is handled on its base schema shape (7.2 types it with no
  command id): 032's `activity_dungeon.rs` runs `start_chess` and enters with the map's
  `entryPointId` (017's `ChessMapRow::entry_point_id`) as the return point, or point 0 (where
  the player stands) when the current scene has no such point, answering the map id and the
  retcode;
  its stub row is gone (FEA-285). Stock `chess finishmap <map_id> | chess clearmap |
  chess level <level>` (node `command.chess`, Online, custom, with `feature-activity`), replying
  `finished chess map <id>`, `cleared the finished chess maps`, `chess level set to <level>`,
  else `... refused: <retcode>`. Each needs the opening record (`FAIL`, official GM's -1). `finishmap`:
  no map row `FAIL`, else the map joins the set, a teach map sets the flag, and the info is
  resent. `clearmap`: empties the set and the flag, resends. `level`: 0 or above `max_level`
  `FAIL`, else sets the level, zeroes the exp and resends. The GM's play
  subcommands (`POINTS`, `FORCE_CARD_EFFECT`, `GET_CARD_NUM`) wait on the play.
- Retcodes: types gains `CHESS_TEACH_MAP_FINISHED` 9183, `CHESS_TEACH_MAP_UNFINISHED` 9184,
  `CHESS_PREV_MAP_UNFINISHED` 9188 and `CHESS_MAP_LOCKED` 9189.
- `on_dungeon_settle` (official `ChessActivity::onDungeonSettle`, from 051's chess play through
  the seam's `ChessDungeonSettled`): a dungeon with no map row logs and changes nothing; a won one
  joins its map to the finished set and a teach map sets the flag; any settle resends the info.
  `opening_level` answers the opening chess's level for 051's `ChessReads`.
- Card picks: 051 "Chess cards" (WLD-388's card half), on `ChessPickCardReq`'s base schema
  shape (q368, built on the assumed answer).
- Not built: the settle's exp, which official sums from the exhibition settle scores
  (079#exhibition-keys-series-and-displays). `addExp`, the coin and `dealPunish` are built
  (below).
- Tests (`chess.rs`): `a_started_record_is_level_one_and_its_detail_shows_the_close_day`,
  `the_teach_map_opens_first_and_only_once`, `a_later_map_needs_its_unlock_day_and_previous_map`,
  `the_close_exec_closes_the_content_and_every_map`,
  `a_record_opened_on_the_close_day_starts_closed_at_level_one`,
  `a_record_opened_before_the_kind_logs_in_at_level_one_and_closed_once_due`,
  `start_chess_needs_the_opening_activity_and_a_map_row`,
  `gm_finish_and_clear_keep_the_finished_maps_and_teach_flag`,
  `gm_level_is_refused_at_zero_and_above_the_highest_row`,
  `a_won_chess_dungeon_finishes_its_map_and_a_lost_one_only_resends`; resources
  `the_chess_rows_read_their_7_2_shapes`, `a_chess_dungeon_finds_its_map_and_the_maxima_read`;
  034's `chess_parses_each_action_and_refuses_a_bad_line` and the `actdungeon` parser's chess line.
  In-game: FEA-345.

### Chess coins and punish window (`chess.rs`, agent, FEA-345, build-first sprint)

Official `ChessActivity::addCoin`, `fillActivityCoinInfo`, `dealPunish` and `checkMatchDungeon`,
with `ChessMultistagePlay::onLeaveScene` and `PlayerMatchComp`'s `DUNGEON_CHESS` case.

```rust
// player-core: AppliedVirtual gains ChessCoin (item 130), obtained like the chess exp
// resources: ChessTables gains previews (`ActivityChessPreviewExcelConfigData`, `punishTime`)
// world-play multistage/chess.rs: official `onLeaveScene`'s punish case, asked inside the leave
pub fn leaves_running_play(world: &World, player: Entity) -> bool;
// feature-match request.rs: the game sets it, as `CardGameCheck`
pub struct ChessMatchCheck { pub check: Option<fn(&World, Entity, DungeonId) -> Result<(), Retcode>> }
// chess.rs
pub fn deal_punish(world: &mut World, player: Entity);
pub fn check_match_dungeon(world: &World, player: Entity, dungeon_id: DungeonId)
    -> Result<(), Retcode>;
```

- Save: `ChessDetailBin` gains `uint32 coin = 7; uint32 punish_over_time = 8;` (unix seconds).
- Coin: item 130 obtained with an opening chess adds to `coin` and sends
  `ActivityCoinInfoNotify`; no opening chess loses it, and an overflow (official
  `CHESS_COIN_EXCEED_LIMIT`) is dropped with a warning. The kind's `coins` fills
  `activity_coin_map` with `{130: coin}`. Only the play's rewards grant item 130 in official,
  and the reward rows are 051's play settle, so a grant is its only source on main.
- `dealPunish`: official runs `onLeaveScene` inline in every leave (a guest's move, logout,
  kick, a disconnect past its grace, a move to another world, the last player leaving). The game
  seam's `player_leaving` hook asks world-play's `leaves_running_play` (a running chess play
  whose dungeon has not settled, phase `Created` or `Running`, official `DUNGEON_RESULT_NONE`)
  and runs `deal_punish` there, while the player and the scene still exist and before a logout's
  save snapshot; an event would land after both are gone. `deal_punish` sets `punish_over_time`
  to now plus the activity's preview `punishTime` (600 s on 7.2) and resends the info. No opening
  chess or no preview row does nothing. A solo quit settles the run first, so neither punishes.
  The leaver's offer goes back to the standby pools there too (official `tryUpdateStandbyPool`,
  051 "Chess cards").
- `check_match_dungeon` (official `PlayerMatchComp`'s chess case, then `checkMatchDungeon`): no
  opening chess `ACTIVITY_CLOSE`; before `punish_over_time` `CHESS_IN_PUNISH_TIME` (9187, types
  gains it); else `check_enter_dungeon`. 071's `check_dungeon` asks `ChessMatchCheck` for a
  `DUNGEON_CHESS` dungeon (none set stays `ACTIVITY_CLOSE`); the game seam's `chess.rs` sets it.
- The detail's `punish_over_time` carries the end; 7.2's detail has no such field.
- Tests (each against a `todo!()` first): `chess.rs`
  `chess_coins_obtained_while_open_show_as_item_130`,
  `chess_coins_without_an_opening_chess_are_lost`,
  `leaving_a_running_play_refuses_a_chess_match_for_the_punish_time`,
  `a_chess_match_without_an_opening_chess_is_closed_and_punishes_nobody`; world-play
  `a_guest_moving_out_of_a_running_chess_play_is_punished`,
  `the_last_player_leaving_the_world_mid_play_is_punished_before_the_scene_goes`,
  `leaving_after_the_settle_or_without_a_chess_play_punishes_nobody`; feature-match
  `a_chess_dungeon_start_asks_the_chess_check`; resources `the_chess_rows_read_their_7_2_shapes`
  reads the preview; player-core's classify test. In-game: FEA-345.

### Chess exp and level (`chess.rs`, agent, QST-181)

Official `addVirtualItem`'s item 129 and `ChessActivity::addExp`, for battle pass mission 75703
(`TRIGGER_CHESS_REACH_LEVEL` `6`). Only the play's rewards grant item 129 in official, so on main
a grant (`give 129 <n>`) is its only source.

```rust
// player-core: AppliedVirtual gains ChessExp (item 129), obtained like the treasure map token
// resources: ChessLevelRow gains exp_to_next, ChessScheduleRow exp_up_limit (both named in 7.2)
// chess.rs
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent);
fn add_exp(world: &mut World, player: Entity, count: u32);
/// Official `getRemainExp`: every day's `expUpLimit` up to today, less what those days took.
fn remain_exp(tables: &ChessTables, detail: &ChessDetailBin, day: u32) -> u32;
```

- Save: `ChessDetailBin` gains `uint32 exp = 5; map<uint32, uint32> daily_obtained_exp = 6;`
  (official `exp_` and `daily_obtained_exp_map_`, keyed by day index from 1).
- `on_player_event`: item 129 obtained goes to `add_exp` with the player's opening `CHESS`; none
  open loses it (official logs and stops). The count is capped at `remain_exp` of the schedule's
  day (day 0, before the begin, has none); nothing past the cap is added. Official reports only
  the capped count as obtained; the grant here reports what it was given, as the token does.
- `add_exp` (official, in order): exp grows by the count; a level with no row stops there; while
  exp reaches the level's `expToNext`, at the highest level exp is clamped to `expToNext` and the
  loop ends, else the level rises and exp drops by the old level's `expToNext` (a missing next row
  ends it). The day's obtained exp then grows by the count, a changed level reports the leaf with
  the new level, and the info is resent.
- `TRIGGER_CHESS_REACH_LEVEL` (official `ChessLevelWatcher`, a `ServerWatcher` on
  `ChessLevelUpEvent`): adds 1 when the new level is at least p0. 061's `HANDLERS` gains its
  `Leaf` entry; no refresh, so a level held before the mission is added does not count.
- The detail's `exp` reads the saved exp; GM `chess level` now zeroes it, as official.
- Tests (`chess.rs`): `chess_exp_levels_up_and_moves_the_reach_level_mission_once_past_p0`,
  `chess_exp_is_capped_at_the_days_limits_so_far`,
  `chess_exp_at_the_highest_level_stops_at_its_exp_to_next_and_a_gm_level_clears_it`,
  `chess_exp_without_an_opening_chess_is_lost`; resources `the_chess_rows_read_their_7_2_shapes`
  reads the two columns; player-core's classify test; player-watcher's leaf test. In-game: FEA-366.

### Fleur fair and Irodori (not built, 053 batch 20)

For 053's fleur fair and Irodori chess names. `FLEUR_FAIR` (activity 2003) has a `KINDS` entry
since FEA-279 ("Fleur fair kind" below); `IRODORI` (2012) has one since QST-58 (below).

- `GetFleurFairDungeonSectionId` is official `FleurFairActivity::getLastestDungeonSectionId`
  of the first player in a dungeon scene: the GM override, else the highest section whose
  `is_open` is set. Only the activity's `NEW_ACTIVITY_ACTION_FLEUR_FAIR_OPEN_DUNGEON_SECTION`
  execs set it, and the exec table is server-only
  (079#fleur-fair-dungeon-params-and-section-execs). Built without a kind as `fleur_fair.rs`'s
  `latest_dungeon_section`: the highest section with a `FleurFairDungeonExcelConfigData` row
  that the activity's cond execs opened (FEA-279; the day exec rows open nothing), 0 without
  one; the GM override is not built. The unlock exec, the dungeon entry gate and the
  `fleur_fair_info` detail are the `FLEUR_FAIR` kind's, designed under "Fleur fair kind"
  (FEA-279). Its `initDungeonParam` for 051's fleur fair play needs the same entry's columns,
  which 017 now loads.
- Irodori's chess state (equipped cards, map scores, `IrodoriChessDungeonContext`) is set
  through `IrodoriChessEquipCardReq` and `EnterIrodoriChessDungeonReq`; neither has a 7.2 command
  id (22129, once taken for the second, is a puzzle fighter request, 009 11-27 third pass; no
  other 7.2 command pair has either one's fields, 009 12-01), so the 7.2 client never inits 051's
  Irodori chess play. Its flowers, poetry and master galleries
  are out of this batch; the flowers are designed under "Irodori flower themes".
- Since WLD-389, `irodori.rs`'s `start_irodori_chess(world, player, level_id, is_hard_map,
  card_ids)` stands in for `enterChessDungeon` behind 034's `actdungeon irodori <level_id>
  [--hard] [card_id...]`: the opening Irodori activity (else `RET_ACTIVITY_CLOSE`), the level row
  and its normal or hard map row (else `RET_FAIL`), then `ActivityDungeon::IrodoriChess` with the
  given cards in place of the equipped set. The level open check and card points cap are not
  made. Test `start_irodori_chess_needs_the_opening_activity_and_plays_the_levels_map`.
- Chess settle record (official `onChessDungeonSettle`, for 051's Irodori chess settle through
  the game seam): `chess_dungeon_settled(world, player, level_id, is_hard_map, settle_score) ->
  Option<bool>`, `None` without an opening Irodori (the settle's `is_activity_end`); else the
  level's normal or hard best score (`IrodoriDetailBin.chess_levels`, an
  `IrodoriChessLevelBin` per level) takes a higher score, resends the info and answers
  `Some(true)`; an equal or lower one `Some(false)`. The detail's maps show these bests and a hard
  map opens against the normal one (below). A new best reports
  `TRIGGER_IRODORI_CHESS_STAGE_REACH_SCORE` before the info, as official
  `triggerIrodoriChessSettleNewRecord`; the watcher (p0 the level, p1 1 for the hard map, p2 the
  score) goes to 1 once that map's best reaches p2, and as a refreshable watcher reads the best
  held when added. Tests
  `a_chess_settle_keeps_each_maps_best_and_says_when_it_is_new`,
  `a_chess_settle_with_the_irodori_closed_records_nothing`,
  `a_new_chess_record_moves_the_score_watchers_of_its_map_once_it_reaches_theirs`,
  `a_chess_score_watcher_counts_a_best_already_held_when_it_is_added`.

### Fleur fair kind (`fleur_fair.rs`, agent, FEA-279)

Official 3.4 `FleurFairActivity` without its credit, tokens, music game and GM overrides. The live
pack carries activity 2003's official cond rows, whose meet execs open everything below. Official
runs `execAction` only from cond meet and expire execs, so the day exec overlay
(`Server/NewActivityExec.json`) opens nothing here: its day 1 unlock row has no quest gate, while
cond 2003401 waits on quest 7065601.

- 017: `NewActivityActionType` gains `FleurFairOpenMinigame` and `CloseFleurFairContent`;
  `FleurFairDungeonRow` gains `dungeonId`, `openDay` and `watcherIdList`; new
  `FleurFairChapterRow` (`chapterId`, `openDay`), `FleurFairMiniGameRow` (`id`, `miniGameType`,
  `configId`, `openDay`) and `FleurFairPreviewRow` (`activityId`, `activityStayTime`), loaded as
  `fleur_fair_chapters`, `fleur_fair_minigames` and `fleur_fair_previews` (optional).
- Save: `FleurFairDetailBin` on the record's detail: `dungeon_unlocked`, `open_sections`,
  `open_minigames`, `best_scores` (minigame id to best score).
- Execs (`cond_exec.rs`, official `execAction`): `UNLOCK_FLEUR_FAIR_DUNGEON` sets the flag;
  `FLEUR_FAIR_OPEN_DUNGEON_SECTION` (param 0) opens a section with a row of this activity, a
  locked dungeon only logged as official; `FLEUR_FAIR_OPEN_MINIGAME` (param 0) opens a minigame
  with a row; each resends the info. `CLOSE_FLEUR_FAIR_CONTENT` is the base's content close (its
  terrain reload is not built). A missing or unreadable param refuses the exec; an unknown
  section or minigame is logged. The section open also adds the section's `watcherIdList`
  (official `addWatcherIdList`: a watcher with no row, finished or taken is skipped); their four
  `TRIGGER_FLEUR_FAIR_DUNGEON_FINISH_*` kinds are fed by the dungeon finish below.
- Section watchers (FEA-281, official `isContainsWatcher`, `fillWatcherProtoList` and
  `onWatcherFinish`): `ActivityIndex` maps every section row's watchers to its fleur fair; the
  info lists each open section's watchers before the row's; login adds them back (this crate's
  watchers load dormant, official's persist); the settle leaves them, as official's
  `delWatchers` takes only the row's. A finished section watcher of the four dungeon kinds
  reports `FLEUR_FAIR_DUNGEON_MISSION_FINISH` (061) through the kind's `on_watcher_finished`
  hook, run after the finished set takes the watcher and before the conds, as official.
- `latest_dungeon_section`, the detail and the entry gate read the saved state alone.
- Entry gate (`check_enter_activity_dungeon`, official `checkEnterDungeon`): not unlocked
  `FLEUR_FAIR_DUNGEON_LOCKED` (9117); the latest section's row names another dungeon, or no
  section is open, `FAIL`. 050 asks it of a candidate team's members and of a lone entry alike
  (official `PlayerDungeonComp::checkEnterSpecialDungeon`, through `CandidateChecks::activity`).
- Detail (official `toClient`): every chapter with its open time (`getBeginTimeByOpenDay` of its
  `openDay`), the content closed flag and close time (the preview's `activityStayTime` as an
  open day), every minigame row with its open time, open flag and the balloon or fall best
  score, every section row of the activity with its open time and flag, and the unlock flag.
  Music records are built under "Stubbed requests, part 5".
- Minigame settles (official `onGalleryBalloonSettleEvent` and `onGalleryFallSettleEvent`): the
  game seam hands the owner's balloon or fall settle, co-op ones too, to `minigame_settled` as a
  `MinigameSettle` (minigame, gallery, single flag, every player's final score). With the activity
  open and its content not closed, the minigame whose `configId` is the gallery (7.2's and 3.4's
  `galleryId` reads 1001 on every row) settles once its open time has passed: a single run keeps
  the owner's higher score as the best; `FleurFairBalloonSettleNotify` or
  `FleurFairFallSettleNotify` (every player's uid and final score, `is_new_record` on the owner's
  new best) goes to each settled player still in the world, and the owner's info is resent. The
  settle infos carry no combo, shoot or catch counts (051's settle keeps final scores only), and
  no 7.2 command id is known for either notify, so a 7.2 client receives only the info.
- Dungeon finish (official `FleurFairDungeonFinishEvent`, from 051's play end through the game
  seam): `DungeonFinish` and `dungeon_finished` report the four section watcher kinds, all only
  on a success, each one step: `IN_LIMIT_TIME` (`param[0]` 1 both stages' cost, 2 the boss
  stage's, at most `param[1]` seconds), `KEEP_ENERGY` (least energy at least `param[0]`),
  `WITH_BUFF_NUM` (`buff_num` at least `param[0]`) and `WITH_GROUP_VARIABLE` (`param[0]`
  `name:gallery`, a gallery the run did not draw failing; the uid value of `name`, 0 when unset,
  against `param[1]` by official `OrderingType` `param[2]`: 0 less, 1 equal, 2 greater, 3 less
  or equal, 4 greater or equal). The split at the last `:` is read from the pack's rows
  (`watcher_catch_flora_count:6004`); official's param rewrite was not found.
- Success reward (official `onDungeonSettle` on a win): `dungeon_won` grants the section's
  `successRewardId` under `ACTION_REASON_FLEUR_FAIR_DUNGEON_REWARD` with the activity's reward
  item limit, only with the player's fleur fair open; a failed bag check grants nothing, as
  official. The 7.2 reward (3011401) is 200 of item 119, the fleur fair token. The stage settle
  notify and its token count are not built.
- Tokens (official `addToken` and `addVirtualItem`'s item 119): player core reports item 119
  obtained as `AppliedVirtual::FleurFairToken`, and the kind's `ItemsObtained` reader adds them
  to the record's `token` and `obtained_token`, cut to what the latest open section's
  `obtainCoinLimit` leaves of `obtained_token` (official `getAvailableObtainCoinNum`); none left,
  or no fleur fair open, adds nothing. Each add resends the info. The activity coin map carries
  the tokens (official `fillActivityCoinInfo`, item 119) and the detail `obtained_token`. Not
  built: the credit (item 118), spending tokens, `checkAddVirtualItem`'s up-front refusal with
  no fleur fair open (the only reward holding it is `dungeon_won`'s, which checks first) and the
  obtain hint, which shows the uncut count.
- Tests: `the_execs_unlock_open_sections_and_minigames_and_resend_the_info`,
  `a_section_or_minigame_without_a_row_opens_nothing`,
  `the_entry_needs_the_unlock_and_the_latest_sections_dungeon`,
  `the_detail_lists_chapters_minigames_and_sections_with_their_open_times`,
  `a_single_owner_balloon_settle_keeps_the_best_score_of_its_minigame`,
  `the_packs_day_rows_open_nothing_the_cond_execs_have_not`,
  `a_settle_notify_marks_only_the_single_owners_new_best`,
  `a_co_op_settle_tells_every_player_in_the_world_and_keeps_no_best`,
  `a_co_op_settle_still_resends_the_owners_info`,
  `a_won_finish_moves_each_section_watcher_whose_params_it_meets`,
  `a_lost_finish_moves_no_section_watcher`,
  `a_won_dungeon_adds_its_tokens_up_to_the_latest_sections_limit`; 050's
  `a_lone_entry_runs_the_activity_check_of_an_activity_kind_only`; 017's
  `the_fleur_fair_rows_read_their_7_2_shapes`. In-game: FEA-279.

### Irodori flower themes (`irodori.rs`, agent, QST-58)

Official `IrodoriActivity` (type `IRODORI` 2600) raises 059's three `IRODORI_*` contents through
three player events, each carrying the theme id the content matches on `params[0]` and sets to 1
(official `updateQuestContentProgress(.., UPDATE_SET, 1)`). The 7.2 pack uses them on 10 steps of
mains 72687 to 72693 (themes 1 to 4 for the flowers, 1 to 3 for the poetry).

| Official event | Raised by | Content |
|---|---|---|
| `IrodoriFinishFlowerThemeEvent` | `onEditFlowerCombinationReq` on a theme newly satisfied; GM `IRODORI FLOWER_FINISH` (`finishFlowerThemeByGm`) | `IRODORI_FINISH_FLOWER_COMBINATION` |
| `IrodoriPoetryReachMinProgressEvent` | `onScanEntityReq`, when the theme's scanned index count reaches its `minInspiration` | `IRODORI_POETRY_REACH_MIN_PROGRESS` |
| `IrodoriFinishPoetryThemeEvent` | `onFillPoetryReq` on a filled poem | `IRODORI_POETRY_FINISH_FILL_POETRY` |

`IrodoriEditFlowerCombinationReq`, `IrodoriScanEntityReq` and `IrodoriFillPoetryReq` have no 7.2
command id (009 lists them as not recovered; only the flower reply, 27629, is mapped), so the
three requests and their checks (the combination match, the used flower counts, the scanned
index, the poetry lines and the quest var the fill writes) are not built: client recovery of the
three command ids and their field numbers. The poetry contents can therefore not be raised on
7.2, and the official GM is the only flower path. Built:

```rust
// kind.rs KINDS gains crate::irodori::KIND: detail only.

// event.rs
/// Official `IrodoriFinishFlowerThemeEvent`, once per theme a player satisfies.
pub struct IrodoriFlowerThemeFinished { pub uid: Uid, pub theme_id: u32 }

// irodori.rs
/// Official GM `IRODORI FLOWER_FINISH` (`finishFlowerThemeByGm`).
pub fn finish_flower_theme_by_gm(
    world: &mut World,
    player: Entity,
    theme_id: u32,
) -> Result<(), Retcode>;

/// Official `IrodoriFinishFlowerThemeWatcher`: `param[0]` the theme.
fn flower_theme_step(config: &WatcherConfig, theme_id: &u32) -> Option<Step>;
```

- No opening `IRODORI` record: `ACTIVITY_CLOSE` (official's "activity is not open").
- A theme with no `IrodoriFlowerThemeExcelConfigData` row changes nothing, as official; the
  function answers `FAIL` so the console does not claim a finish (agent).
- A theme already satisfied changes nothing and answers `Ok`, as official.
- Else `IrodoriFlowerThemeFinished` and a `TRIGGER_IRODORI_FINISH_FLOWER_THEME` report (one
  step when `param[0]` is the theme; the same event drives both in official), the theme appended
  to the record's `IrodoriDetailBin.satisfied_themes` (official `satisfied_theme_id_vec`, in
  finish order), and an `ActivityInfoNotify` (official `notifyClientData`).
- `detail`: `irodori_info` with `flower_data.finished_theme_list` the satisfied themes. The
  poetry half is under "Irodori poetry"; `used_flower_list` and the chess and master halves under
  "Irodori chess cards, flower arranging and master levels".
- Save: `IrodoriDetailBin { repeated uint32 satisfied_themes = 1; }` in `save.proto`.
- 017: `ActivityTables::irodori_flower_themes`, `IrodoriFlowerThemeExcelConfigData` keyed by
  `themeId`, optional.
- 032 seam: `IrodoriFlowerThemeFinished` to 059's
  `QuestTrigger::Irodori { kind: IrodoriKind::FlowerCombination, theme_id }`.
- 034: stock `irodori flowerfinish <theme_id>` (node `command.irodori`, Online, custom, with
  `feature-activity`), replying `finished flower theme <id>`, else
  `flower theme <id> refused: <retcode>`.
- 061: `HANDLERS` gains `IRODORI_FINISH_FLOWER_THEME` as a leaf. Each theme row's `watcherId`
  names the watcher whose `param[0]` is that theme (7.2's 12012301 to 12012304, themes 1 to 4),
  so the step matches on the param and 017 loads no `watcherId` (agent: official's param rewrite
  for the kind has no body in the 3.4 source).
- Not built: the GM's `CLEAR`, `MASTER` and `RESET_CG`, and `IRODORI_CHESS`.
- 061's `TRIGGER_IRODORI_FINISH_FLOWER_THEME` leaf, reported beside the event (official
  `IrodoriFinishFlowerThemeWatcher`: one step when `param[0]` is the theme; 061 Progress 11-26
  16:25).
- Not built: the GM's `CLEAR`, `MASTER` and `RESET_CG`, and `IRODORI_CHESS`.
- Tests: `irodori.rs` (a finish publishes and records once; an unknown theme and a closed
  activity change nothing; the detail lists the satisfied themes; a newly satisfied theme moves
  its flower theme watcher once); 017's row; 059's three contents; 034's parser. In-game: QST-58,
  FEA-357.

### Irodori poetry (`irodori.rs`, agent, FEA-358, build-first sprint)

Official `onScanEntityReq` and `onFillPoetryReq` over `IrodoriPoetryExcelConfigData` and
`IrodoriPoetryLineExcelConfigData`. Neither request has a command id in the base schema or the
7.2 client (client recovery), so the game seam has no handler yet; the two calls, the detail's
poetry half and both quest events are built for it.

```rust
// 017: excel/irodori.rs, `ActivityTables::irodori_poetry`
pub enum IrodoriPoetryEntityType { None, Gather, Monster, Unknown }
pub struct IrodoriPoetryScanConfig { pub index_id_list: Vec<u32>, pub line_id: u32 }
pub struct IrodoriPoetryRow {
    pub id: u32,
    pub unlock_day: u32,
    pub entity_type: IrodoriPoetryEntityType,
    pub scan_config_list: Vec<IrodoriPoetryScanConfig>,
    pub main_quest_id: MainQuestId,
    pub min_inspiration: u32,
    pub inspiration_limit: u32,
}
impl IrodoriPoetryRow {
    /// Official `isIndexIdInThemeIndexIdList`.
    pub fn lists_index(&self, index_id: u32) -> bool;
    /// `(minInspiration, inspirationLimit)`, official 3.4's values where the pack lacks them.
    pub fn inspiration(&self) -> (u32, u32);
}
pub struct IrodoriPoetryLineRow { pub id: u32, pub var: i32 }
pub struct IrodoriPoetryTables { pub themes: Table<..>, pub lines: Table<..> }

// irodori.rs
/// What the scanned entity is, official `findIndexIdByEntityInCurTheme`'s casts.
pub enum PoetryEntity { Gadget(u32), Monster(u32), Other }
pub fn scan_entity(world: &mut World, player: Entity, entity: PoetryEntity)
    -> Result<IrodoriPoetryThemeData, Retcode>;
pub fn fill_poetry(world: &mut World, player: Entity, theme_id: u32, line_id: u32)
    -> Result<IrodoriPoetryThemeData, Retcode>;

// event.rs: official `IrodoriPoetryReachMinProgressEvent` and `IrodoriFinishPoetryThemeEvent`
pub struct IrodoriPoetryMinReached { pub uid: Uid, pub theme_id: u32 }
pub struct IrodoriPoetryFilled { pub uid: Uid, pub theme_id: u32 }
```

- No opening `IRODORI` record: `ACTIVITY_CLOSE`.
- The current theme: official's `cur_theme_id` is 1 from `onPreStart`, one up per fill and 0
  past the row count. Fills only land on the current theme, so it is one past the filled themes
  and the save keeps no field for it (agent).
- Progress is the theme's scanned index count. Available lines are the line of each scan config
  one of whose index ids is scanned (official `updateAvaliablePoetryLineIdSet`), derived on read.
- Scan, in official order: no row for the current theme -1; the record's day index below its
  `unlockDay` -1; progress at the limit 10123; the entity's index (gadget id for a `GATHER`
  theme, monster id for a `MONSTER` one) on none of the theme's scan configs -1; already scanned
  10124. Else the index is recorded, progress reaching the minimum raises
  `IrodoriPoetryMinReached`, an `ActivityInfoNotify` goes out and the theme's data comes back
  (the reply's `is_get_inspiration` set).
- Fill, in official order: a theme other than the current 10121; no row 10121; day index below
  `unlockDay` -1; progress under the minimum 10122; a line not available 10120; no line row
  10120; player-quest's `write_quest_vars` of var 1 of the theme's `mainQuestID` to the line's
  `var` refused (official `updateQuestVarByServer`) -1. Official's "line already chosen" -1 is
  not built: the derived current theme never has a line. Else the line is chosen,
  `IrodoriPoetryFilled`, the `TRIGGER_IRODORI_FINISH_POETRY_THEME` watchers whose `param[0]` is
  the theme step by 1 (official `IrodoriFinishPoetryThemeWatcher`; 7.2's 12012101 to 12012103),
  an `ActivityInfoNotify` and the theme's data.
- Theme data (official `poetryThemeToClient`): id, the progress bounds, the scanned indexes in
  order, progress, the chosen line and the available lines. The detail's `poetry_data` carries
  the current theme and one entry per row by id; a theme with no record shows only its id and
  bounds, as official (official's order is its hash map's; agent).
- Save: `IrodoriDetailBin.poetry_themes`, each an `IrodoriPoetryThemeBin { theme_id,
  scanned_indexes, selected_line }` (official `IrodoriPoetryThemeBin`).
- The 7.2 pack lacks `minInspiration` and `inspirationLimit`. Official 3.4 has 4 and the theme's
  index count on all three rows, so a row without them reads those (079 "Irodori poetry
  inspiration").
- 032 seam: `IrodoriPoetryMinReached` and `IrodoriPoetryFilled` to 059's
  `QuestTrigger::Irodori` with `PoetryMinProgress` and `PoetryFilled`. The request handlers wait
  on the command ids. Official's handler answers a closed Irodori 860 first, then the scene
  checks (no scene -1, a scene the player does not own 512, MP mode 1202, an entity not in the
  scene 504), so a handler checks for the open Irodori before the scene.
- Tests: `irodori.rs` (a scan records its index once and raises the minimum once; each scan and
  fill refusal; a fill writes the quest var, chooses the line and moves to the next theme; a
  fill steps its theme's watcher; the detail's themes), 017's rows and fallback.

### Irodori chess cards, flower arranging and master levels (`irodori.rs`, agent, FEA-358, build-first sprint)

Official `IrodoriActivity`'s `equipCardForMap`, `unequipCardForMap`, `enterChessDungeon`,
`onEditFlowerCombinationReq` past its scene checks, `execAction`'s `OPEN_IRODORI_CHESS_STAGE`
and `OPEN_IRODORI_MASTER_STAGE`, and `toClient`'s chess, flower and master halves.

```rust
// 017: IrodoriChessMapRow gains card_pool, total_card_points; IrodoriChessLevelRow gains
// unlock_hard_score, open_days (`open_day()`, `map_id(is_hard_map)`); IrodoriChessTables gains
// cards (`IrodoriChessCardExcelConfigData`, `id` and `costPoints`) and `map_of_level`;
// IrodoriFlowerThemeRow gains gadget_id, unlock_day, flower_group_id (`group_id()`);
// ActivityTables gains irodori_flower_groups (`IrodoriFlowerGroupRow { group_id, flower_list }`,
// each an `IrodoriFlowerSlot { slot_identifier, config_id }`) and irodori_master_levels
// (`IrodoriMasterLevelRow { id }`, `IrodoriMasterLevelExcelConfigData`).
// resources server/activity_exec.rs: OpenIrodoriChessStage, OpenIrodoriMasterStage.

// irodori.rs
pub fn equip_card(world: &mut World, player: Entity, card_id: u32, level_id: u32,
    is_hard_map: bool) -> Result<(), Retcode>;
pub fn unequip_card(world: &mut World, player: Entity, card_id: u32, level_id: u32,
    is_hard_map: bool) -> Result<(), Retcode>;
pub fn enter_irodori_chess(world: &World, player: Entity, level_id: u32, is_hard_map: bool)
    -> Result<DungeonStart, Retcode>;
pub struct FlowerArrangement {
    pub used: BTreeMap<u32, u32>,
    pub pass: BTreeMap<u32, u32>,
    pub slots: Vec<(String, u32)>,
}
pub struct FlowerEdit { pub is_already_finished: bool, pub is_can_take_reward: bool }
pub fn edit_flower_combination(world: &mut World, player: Entity, gadget_id: u32,
    arrangement: &FlowerArrangement) -> Result<FlowerEdit, Retcode>;
pub(crate) fn open_master_levels(world: &mut World, player: Entity, activity: ActivityId,
    level_ids: &[u32]);
```

- Save: `IrodoriDetailBin` gains, after `chess_levels = 3`, `bool chess_open = 4`,
  `repeated IrodoriChessMapBin chess_maps = 5` (`level_id`, `is_hard_map`, the equipped cards
  ascending), `repeated IrodoriFlowerShelfBin flower_shelves = 6` (`gadget_id` ascending,
  `map<uint32, uint32> used_flowers`) and `repeated IrodoriMasterDetailBin master_details = 7`
  (`level_id`, `difficulty`, `is_have_try`, `is_finish`, `min_finish_time`). The map bests are
  `chess_levels`, which `chess_dungeon_settled` writes; a detail saved with fields 1 to 3 only
  reads unchanged.
- Chess open: the kind's `on_exec` takes `OPEN_IRODORI_CHESS_STAGE` (cond 2012104 on 7.2), sets
  `chess_open` once and resends the info. The chess's open day is the `DAYS_GREAT_EQUAL` param
  of the activity's cond (through `ActivityIndex`) whose meet exec opens it (official
  `getIrodoriChessOpenDayByActivityId`; 3 on 7.2), 0 without one.
- Login: a record whose chess or master open cond (2012104, 2012108 to 2012111) was met while
  those execs were unknown never ran them, and a met cond's meet execs do not run again. The
  kind's `on_login` opens the chess and each master level its met conds' execs name, as
  `chess.rs`'s `on_login` does for the close exec.
- Level open (official `checkLevelMapOpen`): chess not open 10301; now before the begin of open
  day `openDays + chess open day - 1` (official `getBeginTimeByOpenDay`) 10302; a hard map whose
  level's `unlockHardScore` is above the normal map's best score in `chess_levels` 10303. 7.2 strips `openDays`;
  official 3.4's rows hold each level's id, so a row without it reads that (079 "Irodori flower
  answers and chess level days").
- Equip, in official order: no opening Irodori `ACTIVITY_CLOSE`; no card row, level row or map 5;
  the level open check; a card outside the map's `cardPool` 5; already equipped 10304; the
  pooled cards with a row plus the new one past `totalCardPoints` 10305. Else the card joins the
  map's set and the info goes out.
- Unequip: the level, map and open checks, then card 0 clears the set (an empty set 10306), any
  other card needs its row (5) and to be equipped (10306). The info goes out.
- Enter: the same checks, then the equipped cards filtered by row and pool (official
  `filterValidChessCards`) past `totalCardPoints` 10307. Else the map's dungeon with
  `ActivityDungeon::IrodoriChess` and those cards. The game seam's `EnterIrodoriChessDungeonReq`
  (base command 1868; no 7.2 command id) enters it with the map's `entryPointId` as the return
  point where the current scene has it, as `EnterChessDungeonReq` does; the dungeon entry checks
  (MP mode among them) are `enter_activity_dungeon`'s. The console's `actdungeon irodori` keeps its explicit cards.
- The chess settle's best scores and its `IRODORI_CHESS_STAGE_REACH_SCORE` report are
  `chess_dungeon_settled`'s ("Fleur fair and Irodori").
- Flower edit, the activity half (official past the handler's scene, entity and world-home
  `check_tree` checks, which wait on the request's command id): no opening Irodori
  `ACTIVITY_CLOSE`; no theme with the shelf's gadget id or a day index below its `unlockDay` -1;
  the other shelves' flowers plus this arrangement's past the held counts, or a pass part item
  not held, 609 (official `checkUsedCount`). Else the shelf's usage is saved; a satisfied theme
  answers `is_already_finished`; a theme whose group has no row answers -1 with the shelf saved
  and no info, as official; otherwise an arrangement whose slots match the theme group's
  `flowerList` exactly (same size, each slot once, each its config id) satisfies the theme as
  the GM does and answers `is_can_take_reward`. The info goes out.
- Deliberate deviation: an empty `flowerList` satisfies nothing. Official compares sizes first,
  so an empty arrangement would satisfy a group with no slots; 7.2's stripped rows are all empty,
  and the guard keeps an empty shelf from finishing every theme.
- 7.2 strips the group answers (`IrodoriFlowerGroupExcelConfigData` rows hold only `groupId`),
  so no arrangement satisfies a theme until the pack carries official 3.4's rows (079 "Irodori
  flower answers and chess level days"). The theme's group id falls back to the theme id, as
  every official 3.4 row has it.
- Master open: cond execs' `OPEN_IRODORI_MASTER_STAGE` (conds 2012108 to 2012111) parse every
  param as a level id (one bad param refuses the exec); each level not yet open with an
  `IrodoriMasterLevelExcelConfigData` row gets difficulties 1, 2 and 3, as official
  `IrodoriMasterLevelData::init`; a level with no row is skipped with a warning. The info goes
  out.
- The master galleries are under "Irodori master galleries" below.
- Detail (official `toClient`): `used_flower_list` sums every shelf; `chess_data` is open flag
  and one entry per level row (open time, both maps' ids, best scores and filtered equipped
  cards); `master_level_list` one entry per open level with its difficulties.
- Tests (each against a `todo!()` first): `irodori.rs`
  `the_chess_opens_on_its_cond_day_and_each_level_a_day_after_the_last`,
  `equipping_needs_the_chess_the_levels_day_the_pool_and_the_points`,
  `a_hard_map_needs_its_normal_maps_unlock_score`,
  `unequipping_takes_one_card_or_every_card_off`,
  `entering_plays_the_maps_dungeon_with_its_pooled_cards_within_the_points`,
  `the_master_exec_opens_each_difficulty_of_its_level_once`,
  `a_record_whose_open_execs_were_skipped_opens_the_chess_and_masters_on_login`,
  `a_detail_main_saved_reads_its_themes_and_chess_bests`,
  `an_arrangement_matching_its_group_satisfies_the_theme_once`,
  `a_doubled_slot_a_short_arrangement_or_a_stripped_group_satisfies_nothing`,
  `a_theme_without_its_group_row_keeps_the_shelf_and_fails_unless_satisfied`,
  `every_shelfs_flowers_must_be_held_at_once_and_the_detail_sums_them`,
  `an_unknown_shelf_a_locked_theme_or_a_closed_activity_is_refused`; `cond_exec.rs`'s parse
  tests; resources' row tests. In-game: FEA-358.

### Irodori master galleries (`irodori_master.rs`, world-play, game seam, agent, FEA-358, build-first sprint)

Official 3.4 `IrodoriMasterGallery` (`initDetailInfo`, `onStart`, `onPlayerEnter`,
`updatePlayerScore`, `onCgEnd`, `onStop`, `getSettleReason`, `recycleGalleryResource`,
`getIrodoriMasterTrialAvatarId`, `onAvatarDie`), `IrodoriActivity`'s
`startIrodoriMasterGallery`, `isIrodoriMasterDetailLevelCanStart`,
`onIrodoriMasterGalleryCgEnd`, `clearCurrentIrodoriMasterGallery` and
`recordIrodoriMasterFinishData`, and `IrodoriFinishMasterStageWatcher`. The galleries are
`GALLERY_TYPE_SWORD_WAY` (17001 to 17004); each level's group runs `Common/V2_6/IrodoriMaster`.

```rust
// 017: IrodoriMasterLevelRow gains scene_id, group_id, point_id, gallery_id, trial_avatar_list
// (7.2 names; official 3.4's empty `GalleryAbilityGroupIndex` is not read)
// feature-activity irodori_master.rs
#[derive(Component)] pub struct CurrentMasterGallery { pub gallery_id: u32, pub level_id: u32 }
pub struct MasterStart { pub gallery_id: u32, pub scene_id: SceneId, pub group_id: GroupId,
    pub point_id: PointId, pub trial_avatar_list: Vec<u32>, pub is_cg_viewed: bool }
pub fn start_master(world: &World, player: Entity, level_id: u32, difficulty: u32)
    -> Result<MasterStart, Retcode>;
pub fn master_gallery_started(world: &mut World, player: Entity, level_id: u32,
    difficulty: u32, gallery_id: u32);
pub fn is_current_master(world: &World, player: Entity, gallery_id: u32, level_id: u32) -> bool;
pub fn mark_master_cg_viewed(world: &mut World, player: Entity, level_id: u32);
pub struct MasterSettled { pub gallery_id: u32, pub level_id: u32, pub difficulty: u32,
    pub is_finish: bool, pub finish_time_s: u32, pub is_attempt: bool }
pub fn master_settled(world: &mut World, player: Entity, settled: &MasterSettled);
// world-play gallery/irodori_master.rs, kind `SwordWay`
#[derive(Component)] pub struct IrodoriMaster { pub level_id, pub difficulty, pub is_cg_viewed, .. }
pub enum MasterSettleReason { Finish = 1, Fail = 2, AvatarDie = 3, Timeout = 4 }
pub fn init_detail(world: &mut World, gallery: Entity, level_id: u32, difficulty: u32,
    is_cg_viewed: bool);
pub fn cg_end(world: &mut World, gallery: Entity) -> bool;
// SettleDetail gains IrodoriMaster(MasterSettle)
// player-core TrialGrant gains IrodoriMaster (official grant reason 8)
// world-scene TransferReason gains IrodoriMaster (ENTER_REASON_IRODORI_MASTER_TRANSFER, 82)
```

- Save: `IrodoriDetailBin` gains `repeated uint32 cg_viewed_levels = 8;` (official
  `IrodoriMasterLevelData.is_cg_viewed`, ascending). The running gallery is runtime only.
- `start_master`, in official order: no opening Irodori `ACTIVITY_CLOSE` (official's handler
  answers 860); no level row, a difficulty outside 1 to 3, a level not open or a difficulty it
  does not hold `FAIL`; `isIrodoriMasterDetailLevelCanStart` (difficulties 1 and 2 always,
  difficulty 3 once 2 is finished) `FAIL`; a running master gallery `FAIL`.
- The game seam's `IrodoriMasterStartGalleryReq` (base command 1795, 7.2 2142; its reply has no
  command id in either schema, so a refusal is only logged, as `GCGPVEStartGameReq`): `start_master`, the current
  scene the level's `sceneId` (else `FAIL`), official `checkCanStartGallery`'s
  `GALLERY_TYPE_SWORD_WAY` branch (the player is the world's owner and the world is not in co-op,
  else `FAIL`; a quest's trial avatar held `IS_USING_TRIAL_AVATAR` (160); a quest team lock
  `IS_IN_LOCK_AVATAR_QUEST` (159); a scene team held `IS_IN_LOCK_AVATAR` (171)), world-play's
  `start_for` with the player alone, `init_detail` (official `initDetailInfo`), then official
  `onStart`'s jump with reason 82 to the level's `pointId`, a point of the level group's script
  (official `getIrodoriMasterLevelTransferPosAndRot`: `findGroupScriptConfig(groupId)`, then
  `findPointConfig(pointId)`; the scene's point table does not hold it). A point not found or a
  refused jump stops the gallery `INIT_FAILED`; only a jump begun runs `master_gallery_started`
  (the running gallery kept, the difficulty's `is_have_try` set, the info sent).
- On the jump's arrival (official `onPlayerEnter` with reason 82): the level's group
  registered (world-group's `register_dynamic_group`) and loaded at once (official `findGroup`
  loads a registered group, so no player position has to reach it first), the listed trial of
  the chosen avatar's id lent (`TrialGrant::IrodoriMaster`, force) and made the scene team,
  every buff dropped (`del_all_buffs`, official `delAllBuffs`), then `EVENT_SELECT_DIFFICULTY`
  raised on the group (param1 the gallery, param2 the level, param3 the difficulty, param4 the
  cutscene flag, the owner's uid). Any failure stops it `INIT_FAILED`; another transfer reason
  stops it `OWNER_LEAVE_SCENE`; any other player entering the scene stops it
  `OTHER_PLAYER_ENTER` (world-play's kind). Not built: official's closing `notifyGalleryInfo`
  and its empty 3.4 `attachAbilityGroup`.
- `IrodoriMasterGalleryCgEndNotify` (base 927, no 7.2 command id): no opening Irodori is dropped; a gallery and level
  that are not the running ones are dropped; else, with the level's group found (loaded if
  registered, as official `findGroup`), `cg_end` (once) keeps the scene clock as the start and
  the seam raises `EVENT_IRODORI_MASTER_READY` on the group with param1 to param3 and the uid
  (official `onCgEnd` sets no param4), then `mark_master_cg_viewed`. No info goes out, as
  official.
- `UpdatePlayerGalleryScore` (official `updatePlayerScore`): both `is_finish` and `timeout` must
  be booleans (else -1); the finish time is the seconds since the cutscene ended, rounded up
  (0 when the clock did not move); then the gallery stops `FINISHED`. An avatar death stops it
  `AVATAR_DIE`. The gallery's own duration (420 s) times it out through the base timer.
- Settle (official `onStop`): the group unregistered for the settle's uid before the player is
  looked up, then the trial removed and the team back (`recycleGalleryResource`),
  `IrodoriMasterGallerySettleNotify` (base 928, no 7.2 command id) to the owner with the
  gallery id, level, difficulty, `is_finish`, finish time and stop reason, then
  `master_settled`: a finish records `is_finish` and the least finish time, reports the watcher
  with the finish and its time and sends the info; the running gallery is cleared; a settle
  reason of finish, death or timeout (official `getSettleReason`: 1, 3, 4) also reports the
  watcher unfinished with time 0.
- `TRIGGER_IRODORI_FINISH_MASTER_STAGE` (061 leaf, official `IrodoriFinishMasterStageWatcher`):
  `param[0]` the level and the difficulty at least `param[1]`; with `param[2]` set, a finish
  within `param[3]` seconds (0 any) steps it, else an unfinished report does.
- Tests (each against a `todo!()` first): resources
  `the_irodori_flower_group_and_master_level_rows_read_their_shapes` gains the new columns;
  `irodori_master.rs` `a_master_start_needs_the_opening_level_its_difficulty_and_no_running_gallery`,
  `the_third_difficulty_needs_the_second_finished`,
  `a_started_master_gallery_is_running_and_tried`,
  `a_finished_settle_keeps_the_least_time_and_clears_the_running_gallery`,
  `a_master_settle_reports_its_watchers`, `a_viewed_cutscene_is_kept_per_level`;
  world-play `irodori_master.rs` `a_score_update_needs_both_flags_and_stops_finished`,
  `the_finish_time_counts_whole_seconds_from_the_cutscene_end`,
  `the_cutscene_ends_once`, `each_stop_reason_settles_with_its_reason`,
  `another_player_entering_stops_it_and_the_owner_does_not`,
  `the_info_carries_the_level_difficulty_and_cutscene_flag`; player-watcher's leaf test; game
  `seam/irodori_master.rs`
  `only_the_world_owner_alone_with_no_quest_avatar_or_held_team_may_start`,
  `the_jump_lands_on_the_level_groups_own_point`,
  `the_level_group_loads_on_arrival_with_no_player_near_it`,
  `a_settle_unregisters_the_level_group_of_an_owner_already_gone`,
  `only_the_difficulty_event_carries_the_cutscene_flag`. The transfer, the trial and the
  events reaching the group's Lua stay with the in-game checks. In-game: FEA-358.

### Sea Lamp, Lantern Rite fireworks and bartender requests (not built, FEA-285 batch 1)

Three of the stubbed request groups, each read against official 3.4 and the 7.2 schema. None gets
a kind or a handler: the 7.2 client has no command id for any of their requests, so it cannot
send them, and their rows in `stubs.rs` stay. Client recovery, not server data.

- Sea Lamp contributions (`NEW_ACTIVITY_SEA_LAMP`, 1, one 7.2 row): official 3.4's
  gameserver handles none of `SeaLampContributeItemReq`, `SeaLampTakeContributionRewardReq` or
  `SeaLampTakePhaseRewardReq`, and its `SeaLampActivity` keeps no phase or contribution, only
  popularity, the lamp coin and its sections. 7.2 pairs no type with the three requests or their
  responses (the phase reward's two shape candidates belong elsewhere, 009 11-27 second pass),
  and its `SeaLampActivityDetailInfo` keeps only `progress` and `days` (PRO-174). Only
  `SeaLampFlyLampReq` is official 3.4 logic, and 7.2 maps only its response (2966).
- Lantern Rite fireworks reform (`NEW_ACTIVITY_SEA_LAMP_2_4`, 2402, activity 2010; the `Do`
  request is built under "Stubbed requests, part 5"): official
  `LanternRiteActivity::startFireworksReform`, `doFireworksReform` and `endFireworksReform` answer
  `LanternRiteStartFireworksReformReq`, `LanternRiteDoFireworksReformReq` and
  `LanternRiteEndFireworksReformReq`. 7.2 pairs no type with any of the six messages (PRO-177
  names the `Do` one); only the detail's `LanternRiteFireworksInfo` stages and challenges remain,
  which `lantern_rite.rs` sends empty, as without a reform no challenge can score. Not to be
  confused with feature-widget's fireworks (`ReformFireworksReq`, FEA-203), a different system.
- Bartender orders and formula (`NEW_ACTIVITY_BARTENDER`, 2502): official `BartenderActivity`'s
  `completeOrder`, `getFormulaAndAffix`, `startLevel`, `finishLevel` and `cancelLevel`. 7.2 maps
  `BartenderCompleteOrderRsp` (22650), keeps `BartenderGetFormulaReq`, `BartenderCancelOrderRsp`
  and `BartenderLevelProgressNotify` as types with no command id, and pairs nothing with
  `BartenderGetFormulaRsp` (3364, once taken for it, is the tower defense enter reply, 009 11-27
  third pass), `BartenderCompleteOrderReq`, `BartenderCancelOrderReq` or the level requests
  (PRO-173). Its `bartender_info` detail (7.2 field 162) is left to the kind that builds the
  orders, since its unlocks only matter to them.

When those ids are recovered (009), each becomes a `KINDS` entry built from the official class
above, and its rows leave `stubs.rs` in the same change. The bartender cancel is built on the base
schema under "Stubbed kinds, part 1" (build-first sprint).

### Stubbed kinds, part 1 (`salesman.rs`, `echo_shell.rs`, `spice.rs`, `bartender.rs`, agent, FEA-285)

Build-first sprint, on the banked answer (q368): a request with no 7.2 command id is built on the
base schema and its in-game check stays blocked on client recovery. Each part is official 3.4's
class cut to its stubbed request and the state that request reads; the rows leave `stubs.rs`.

- Salesman (`NEW_ACTIVITY_SALESMAN`, 3): official `onSalesmanTakeRewardReq` returns 0 at once,
  no check, no grant, nothing echoed. `salesman::on_take_reward` answers the default response.
  7.2 maps both messages (23930, 28712).
- Echo shell (`NEW_ACTIVITY_ECHO_SHELL`, 1602; 5033 and 5084): `EchoShellDetailBin` keeps the
  taken rewards, the taken shells, each summer time dungeon's taken chests and shells and the
  passed dungeons. `take_reward` (official `takeReward`): no opening echo shell is
  `ACTIVITY_CLOSE` (the reply then echoes no id); no reward row, fewer taken shells than its
  `shellCount`, or a reward taken is `FAIL`; then `check_grant` of the row's reward
  (`ECHO_SHELL_REWARD`, limit 1602), grant, record, info. `take_shell` (official `addVoice`,
  for the shell gadget, part 7): no row is `FAIL`, a taken shell is `Ok` with nothing done,
  else it is recorded, counted in its summer time dungeon when the player is in one, and
  `EchoShellUpdateNotify` (403) goes out, then the info. `on_chest_opened` and
  `on_dungeon_finished` (official `onChestOpenEvent`, `onFinishDungeonEvent`): a chest in a
  summer time dungeon row, and a pass of a dungeon some shell names (`relatedDungeonID`), are
  recorded and the info sent. The detail lists every summer time dungeon row (7.2 scrambles its
  counts: `GDLGGMDMIOO` the chests, `NNDJLCLCJPD` the shells, read against official 3.4's
  table). The game seam calls the three entry points under "Stubbed kinds, part 7". Not
  built: official `initEventObserver`'s `ClimateMeterFullEvent` half (`onClimateMeterFullEvent`:
  `triggerHeroCourseTransfer`, `triggerSeaMistSurroundTransfer`).
- Spice (`NEW_ACTIVITY_SPICE`, 2602; 5066 and 5125): `SpiceDetailBin` keeps the open stages,
  each stage's successful makes and the fetter limit. A stage opens through the server-only
  `OPEN_SPICE_STAGE` cond exec (official `openStage`: each id in turn, a rowless one stopping
  the rest, the limit raised to the stage's `fetterIncCntLimit`, then the info). An activity
  whose conds carry no such exec (5125: 079 "Spice stage opens") opens a stage once the
  record's day index reaches the row's `openDayIndex`, at start, login and the daily refresh,
  the last sending the info (agent pick). `finish_make_spice` (official
  `onSpiceActivityFinishMakeSpiceReq`): no opening spice is `ACTIVITY_CLOSE` (no echo); no stage
  row or a closed stage is `FAIL`; a failed make moves `SPICE_MAKE_FORMULA_TIMES` only; a
  success checks the stage's materials (any shortfall `ITEM_COUNT_NOT_ENOUGH`, as official
  answers 609), the activity's spice row (`FAIL` without one), the bag for one spice
  (`SPICE_ACTIVITY_MAKE_SPICE`, limit 2602), then pays, grants, counts the stage and moves
  `SPICE_MAKE_FORMULA_TIMES` and `SPICE_MAKE_FORMULA_SUCCESSFUL_TIMES` (both `param[0]` the
  stage, new 061 leaves). No info after a make, as official. The food giving half
  (`SpiceActivityProcessFoodReq`, the giving event, `current_increase_avatar_fetter_times`) is
  not built: neither request has a base command id.
- Bartender (`NEW_ACTIVITY_BARTENDER`, 2502; 5062): only `onBartenderCancelOrderReq`, which
  undoes nothing: no opening bartender is `ACTIVITY_CLOSE`, a closed content `FAIL`, else 0,
  the quest echoed once opening. `CLOSE_BARTENDER_CONTENT` is the kind's own exec (part 4: the
  content closed, a running level settled, then the info; its room scene lock is part 7).
  Not built: the formula table and order matching behind
  `BartenderGetFormulaReq` and `BartenderCompleteOrderReq` (official
  `internalGetFormulaAndAffix`, the material-to-formula map with its affix expansion,
  `chooseMeetOrderFromTask`), the material, story, level and develop unlock execs and the
  detail; their stubs stay.
- Not built in part 1: the blessing picture (`BlessingAcceptGivePicReq` reads received records
  only `BlessingGiveFriendPicReq` fills, which has no base command id), the Lantern Rite
  fireworks reform (`LanternRiteDoFireworksReformReq` needs a reform started by
  `LanternRiteStartFireworksReformReq`, no base command id), the rhythm festival
  (`AkaFesRhythmFinishPlayReq`: official 3.4 has no AkaFes logic) and the Sea Lamp
  contributions (no 3.4 logic, retire-only). Part 2 covers the arena, buoyant combat,
  electrohercules, sumo, coin collect skill, Aster mid difficulty, Graven photo, gacha reward
  and the roguelike runes and shikigami.

Tests: `salesman.rs` `the_reward_request_answers_success_with_nothing_granted_or_echoed`;
`echo_shell.rs` `a_reward_pays_once_its_shell_count_is_taken_and_only_once`,
`a_reward_without_a_row_or_the_activity_closed_is_refused`,
`a_shell_is_taken_once_notified_and_counted_in_its_summer_time_dungeon`,
`a_taken_shell_resends_the_info_listing_it`,
`chests_count_only_in_summer_time_dungeons_and_only_related_dungeons_pass`; `spice.rs`
`without_an_open_exec_a_stage_opens_on_its_day_and_raises_the_fetter_limit`,
`an_open_exec_opens_its_stages_and_no_day_does`,
`a_successful_make_pays_the_materials_for_one_spice_and_moves_both_watchers`,
`a_failed_make_pays_nothing_and_moves_only_the_make_watcher`,
`a_closed_stage_a_rowless_stage_or_a_closed_activity_is_refused`; `bartender.rs`
`a_cancel_answers_success_while_the_content_is_open_and_fail_once_closed`,
`a_cancel_without_the_opening_activity_answers_activity_close`; 017 `echo_shell.rs` and
`spice.rs` row reads. In-game checks under FEA-285.

### Stubbed requests, part 2 (agent, FEA-285 batch 2, build-first sprint)

Requests of the stub list read against official 3.4 and built on their base schema shapes. None
has a 7.2 command id, so each in-game check stays blocked on client recovery (human banked q368,
assumed). Each built request leaves `stubs.rs` in its own hunk.

- Graven Innocence photos (`graven_innocence.rs`, seam `graven_innocence.rs`): official
  `finishPhoto`. `finish_photo(scene, object_id, param)`: an opening 2015 with its content open
  (else `ACTIVITY_CLOSE`), a current scene (else `AVATAR_NOT_ON_SCENE`) that is the big world 3
  (else official's 531, `SCENE_GROUP_NOT_MATCH`), the first photo stage row listing the object,
  open, with fewer kept objects of that stage than its `objectLimitNum` and the object not kept
  yet (each else `FAIL`). The object keeps its param and finish time (`photo_objects` in
  `GravenInnocenceDetailBin`), `GRAVEN_INNOCENCE_PHOTO_COMPLETE_NUM` (061's leaf, official
  `GravenInnocencePhotoFinishWatcher`: one step when `param[0]`'s id list holds the object) is
  reported and the info resent; the detail lists every kept object. Official never sets a photo
  stage finished, so `is_finished` stays false. The tracking marks are under "Stubbed kinds,
  part 7".
  Tests: `a_photo_of_an_open_stage_is_kept_once_and_moves_its_watcher`,
  `a_stage_takes_photos_up_to_its_object_limit`,
  `a_photo_of_an_unknown_object_or_an_unopened_stage_fails`,
  `a_photo_is_refused_outside_the_big_world_and_without_a_scene`,
  `a_photo_needs_the_opening_activity_with_its_content_open`,
  `the_detail_lists_each_photographed_object`; 061's
  `the_graven_photo_complete_num_kind_is_a_leaf_the_photos_report`. In-game: FEA-285.

### Stubbed kinds, part 3 (agent, FEA-285 and FEA-283, build-first sprint)

Built from official 3.4 on the base schema, each request with its kind where official has one. No
request here has a 7.2 command id, so each in-game check stays blocked on client recovery (human
banked q368 and q369, assumed). The game seam answers those that need a scene or a gallery; their
`stubs.rs` rows stay as the answer of builds without world-play, as `CrystalLinkEnterDungeonReq`'s
does. `EquipRoguelikeRuneReq`, answered here, leaves `stubs.rs`. A record whose open or close
conds were met before these execs were read (they parsed as unsupported, the conds still met)
catches up at login: each kind reads its met conds' execs (`cond_exec::met_actions`) and applies
the ones not yet applied, as Irodori's and chess's logins do.

- Coin collect (`coin_collect.rs`, `NEW_ACTIVITY_COIN_COLLECT`, 5112): `CoinCollectDetailBin`
  keeps each level's open flag and skill choice; a level the record never touched reads as
  official `onPreStart` seeds it (closed, its row's first skill). `OPEN_COIN_COLLECT_LEVEL`
  (official `execAction`): a level with a row opens, then the info (a reopen resends it); the
  login opens those of met conds. The
  detail lists every level row with both; the single and double bests are not kept (the coin
  collect gallery's settle records none). `CoinCollectChooseSkillReq` (seam `coin_collect.rs`,
  official `chooseCoinCollectSkill`): no opening coin collect is `ACTIVITY_CLOSE` with nothing
  echoed; a closed content, no scene or a running coin collect gallery holding the player is
  `FAIL`; then the reply echoes the level and skill, a closed level is `FAIL`, a rowless one
  `NOT_FOUND_CONFIG`, an unlisted skill `FAIL`, and a changed choice is kept and the info sent.
  The gallery reads the choice through `chosen_skill`; official's multistage play is not built.
- Electrohercules battle (`electrohercules.rs`, `NEW_ACTIVITY_ELECTROHERCULES_BATTLE`, 3402):
  017 loads `ElectroherculesBattleStageExcelConfigData` and `...LevelExcelConfigData`
  (`level_of`, official `findLevelConfigByStageAndDifficulty`: the stage's first listed level of
  the difficulty, `ElectroherculesBattleLevelDifficulty` in declaration order).
  `ElectroherculesDetailBin` keeps the open stages. `ELECTROHERCULES_BATTLE_OPEN_LEVEL` opens
  its stage when both a level and a stage row carry the id (official looks the param up as a
  level first), then the info; the daily refresh resends it; the login opens those of met conds. The detail lists every stage with
  its levels unfinished (`min_finish_time` `u32::MAX`, as `onPreStart` seeds it): no
  electrohercules gallery settles here, so no finish is kept.
  `ElectroherculesBattleSelectDifficultyReq` (seam `electrohercules.rs`, official
  `selectGalleryDifficulty`): the stage check (`ACTIVITY_CLOSE`, `NOT_FOUND_CONFIG` for no stage,
  `FAIL` for a closed one), the own big world out of co-op, the level of the difficulty, the
  scene, then the level's gallery prepared for the scene's players (051's `prepare_for`,
  official `initGallery`) and `EVENT_SELECT_DIFFICULTY` on its control group (param1 the
  gallery, param2 the difficulty). As official, the pick does not start the gallery: it waits,
  unstarted and unannounced, for the control group's Lua `StartGallery`, which raises
  `EVENT_GALLERY_START` after the difficulty event. Without the level groups (079 below) a
  prepared gallery never starts, as official. Official `initGallery` also records the players in
  the scene's gallery uid set, which refuses them any other gallery while it waits; here a
  prepared gallery holds no player (coordinator's ruling, open question), and the same stage
  picked again is refused, as official (`initGallery` on an existing gallery). Official's Lua
  `StartGallery` also runs `initGallery` first and so refuses the prepared gallery; here it starts
  it (051, same open question).
  The reply always echoes the stage and difficulty, the gallery on success.
  The level groups are not in the pack: server data, 079 "Server group, block and scene Lua".
- Buoyant combat (`buoyant_combat.rs`, `NEW_ACTIVITY_BUOYANT_COMBAT`, 1601): 017 loads
  `BuoyantCombatExcelConfigData` and `BuoyantCombatLevelExcelConfigData` (`levels_of`, official
  `findLevelInfoMapByActivityId`: the activity's levels by day index, the first of a day kept).
  The detail lists each day's level with its start (`getBeginTimeByOpenDay`) and best 0; the
  daily refresh resends it. `StartBuoyantCombatGalleryReq` (seam `buoyant_combat.rs`, official
  `startBuoyantCombatGallery`): the gallery check (`ACTIVITY_CLOSE`, `NOT_FOUND_CONFIG` for a
  gallery none of the activity's levels names, `FAIL` before the level's day), the own big world
  out of co-op, the scene, a level below the gallery's level count (official
  `BuoyantCombatParam`: params 2 and 3, lists of the same length; checked before the start, not
  after the init), then the gallery for the player. The reply echoes the gallery and level
  whenever the activity is opening (official echoes once `findOpenningActivity` succeeds, a
  closed content's `ACTIVITY_CLOSE` included), none otherwise. Official `trySetDifficultLevel`
  keeps the level on its `BuoyantCombatGallery`; world-play's gallery has no buoyant combat kind
  to hold it, so the level is only checked and nothing reads it until that kind is built. The activity's settle stops the player's
  running level galleries (official `stopAllBuoyantCombatGallery`). Not built: the buoyant
  combat gallery itself (its kills, score levels and settle), so no best is kept.
- 3.4 arena start (seam `arena_challenge.rs`): `StartArenaChallengeLevelReq` runs the 7.2
  enter's checks without the preview centre, finds the selector by the request's
  `gadget_entity_id` (`ENTITY_NOT_EXIST` without a group gadget of that id) and starts the level
  as the 7.2 enter does. The preview centre now only finds the 7.2 requests' selector.
- Arena detail (`arena_challenge.rs`, `ARENA_CHALLENGE` kind, A-20 on DUN-113): the arena
  selector (gadget 70360146, `uiInteract` `UI/open_activity_arena_challenge_page`) opens the
  activity's page from its `ActivityInfo`, so the kind fills official `toClient`'s
  `arena_challenge_info`: `world_level` the record's start world level, `level_list` the
  schedule's normal levels by arena then level, `level_open_time_map` each arena id of the
  schedule (extra levels included) to `getLevelOpenTime`, and `is_finish_any_level`.
  `ArenaChallengeDetailBin` keeps official `ArenaChallengeSchduleBin`'s flag; `level_won`, called
  by the game seam on a won level of the opening arena (official `onChallengeFinishEvent`), sets
  it once and sends the info (`notifyClientData`). Tests: the detail's rows, open times and
  world level; the first won level of the opening arena only; the flag across a relog. That the
  7.2 page opens once the detail is there is an in-game check (the client copy that reads it was
  not recovered).
- Roguelike dungeon (`roguelike.rs`, `NEW_ACTIVITY_ROGUELIKE_DUNGEON`, 2201, FEA-283), without
  the dungeon runtime: 017 loads `RogueStageExcelConfigData`, `RoguelikeRuneExcelConfigData`
  (`default_runes`, official `getDefaultUnlockRuneVec`: the `isDefaultUnlock` rows) and
  `NewActivityEntryConfigData` (`content_days`, official `getActivityContentStayDayCount`: the
  entry's `duration`, 0 without a row). `RoguelikeDetailBin` keeps official
  `RoguelikeDungeonScheduleBin`'s open stages, unlocked runes and equipped runes. The start and
  each login unlock the default runes (official `onStart` and `onLogin`'s `updateUnlockRuneVec`);
  the start also sends the info. `OPEN_ROGUELIKE_DUNGEON_STAGE` opens a stage with a row once,
  then the info. `CLOSE_ROGUELIKE_DUNGEON_CONTENT` is the kind's own exec (official
  `execAction`), not the common close: it sets `RoguelikeDetailBin.is_content_closed` (official
  `is_content_closed_`) and sends the info on every close, a repeat included; the record's common
  flag stays off, so `ActivityInfo.is_common_content_closed` stays false, as official. The login
  catches up both execs of met conds. The detail (official `toClient`) lists the unlocked and
  equipped runes, every stage row with its open flag, its own content close flag and its close
  time (the start of the day after the content stay).
  `EquipRoguelikeRuneReq` (official `equipRoguelikeRune`): no opening roguelike is
  `ACTIVITY_CLOSE`, its own closed content `ROGUELIKE_ACTIVITY_CONTENT_CLOSED`; then more than three
  runes, a rune not unlocked or one listed twice is `FAIL`, else the list is kept in its order,
  echoed and the info sent. Not built, each waiting on the dungeon runtime (its cells, levels,
  coins and settle): the stage's pass, combat, coin and explore fields, the revise monster level,
  the shikigami (`UpgradeRoguelikeShikigamiReq` checks a stage in combat and the shikigami
  unlock conds), `TriggerRoguelikeRuneReq`, `RogueSwitchAvatarReq` and the in-combat refusal of
  the rune equip (`ROGUELIKE_DUNGEON_HAVE_UNFINISHED_PROGRESS`, never met without a run).
- Rogue diary (FEA-283): `StartRogueDiaryPlayReq` not built. It starts a run of the rogue diary
  dungeon runtime (its rooms, rounds and cards), which does not exist here.
- The roguelike runs and the diary start are built since under "Roguelike runs and the rogue
  diary start".
- Not built here: sumo's `SumoSwitchTeamReq` (it edits the team of a running sumo stage, whose
  runtime does not exist), Aster's `SelectAsterMidDifficultyReq` (the Aster kind's mid phase and
  its gallery), and the bartender's formula and order (`bartender.rs` holds only its 7.2 rows; the
  orders need the material-to-formula map and the order matching). Each stays in `stubs.rs`.

### Roguelike runs and the rogue diary start (agent, FEA-283, build-first sprint)

Read against official 3.4 `RoguelikeDungeonActivity`, `RogueLikeDungeonRuntimeMgr`,
`RogueStageData`, `RogueDiaryActivity` and their `ActivityHandler` requests. The requests with no
7.2 command id (`UpgradeRoguelikeShikigamiReq`, `TriggerRoguelikeRuneReq`,
`StartRogueDiaryPlayReq`) are built on the base schema (q368, built on the assumed answer).
The 7.2 client has no `StartRogueDiaryPlayReq` or reply at all (client recovery, 009 12-01), so
the diary start is reachable only on the base schema.

- Client recovery (static read of the 7.2 client, 12-03 r101):
  - No 7.2 code reads the roguelike detail. The class of `RoguelikeDungeonActivityDetailInfo`
    (`HAADMHIINMI`) is referenced only by its own methods and by `ActivityInfo`'s codec (copy,
    size, merge, write, clear), and only that codec tests `ActivityInfo`'s detail case 1468. So
    no page reads a stage's coins, runes or combat flag, the v72 fields left unnamed (the
    detail's uint32 lists at 1 and 4, `RogueStageInfo`'s bools at 5 and 14) cannot be named from
    the client, and nothing on the 7.2 client depends on them.
  - The roguelike pages run no logic. No class holds the view of the activity detail page or of
    the shikigami page, and no code calls their methods (the coin row `TryAppendCoinNumPanelRow`
    0x150D32260, the upgrade button and cost getters 0x150E13400 and 0x150E129C0), while a live
    page's methods, such as the card game PvE hard mode page's, have their callers. So the 7.2
    client shows no coin A, B or C on a roguelike page and sends no shikigami upgrade (coin B).
  - The virtual item lookup takes coins A to C (132 to 134) from the held items ("Handlers",
    avatar selection); the one spend left priced in one is 2008001's avatar pick, for 134, and
    no 7.2 page sends it ("Handlers", 12-03 r102).

- Rows (017, `excel/roguelike.rs`): `RogueStageExcelConfigData` gains `maxLevel`, `maxCoin`,
  `reviseLevelId`, `preQuestId` and `unlockRuneList`; `RoguelikeRuneExcelConfigData`
  `defaultUseCount`; `RoguelikeShikigamiExcelConfigData` (one level of a group, level 0 its
  unlock, with its cost and unlock conds); `RogueDiaryStageExcelConfigData` (each difficulty's
  dungeon list); and the optional server-only `Server/RoguelikeDungeonWeight.json` (official
  `RogueDungeonWeightData`: `id`, `stage`, `level`, `dungeonId`, `weight`;
  `079#roguelike-dungeon-weights`).
- Run state: `RoguelikeDetailBin` gains official `RogueStageData` per stage
  (`RoguelikeStageBin`: pass, max passed level, coin C, explore and combat flags, the current
  level, cached coins B and C, the next level and temporary leave flags, the team and its size
  at entry (official `avatar_count`), the rune counts, the weight row and dungeon), the
  shikigami levels and coins B and C (the kind's `coins` hook answers 132 to 134 from them).
- Entry (`roguelike_run.rs` `start_stage`, game seam `roguelike.rs`):
  `RoguelikeSelectAvatarAndEnterDungeonReq` (9347, no reply command, so a refusal only logs) runs
  official `selectAvatarAndEnterInitDungeon`: own world and not in co-op, then no opening
  roguelike `ACTIVITY_CLOSE`, its closed content `ROGUELIKE_ACTIVITY_CONTENT_CLOSED`, no stage
  row `FAIL`, a stage not open `ROGUELIKE_DUNGEON_NOT_OPEN`, any other stage in combat
  `ROGUELIKE_DUNGEON_HAVE_UNFINISHED_PROGRESS` (the stage's own run resumes, below), an earlier
  stage not passed `ROGUELIKE_DUNGEON_PRE_STAGE_NOT_FINISHED`, an unfinished pre-quest
  `ROGUELIKE_DUNGEON_PRE_QUEST_NOT_FINISHED`, then one to four formal avatars onstage and up to
  four backstage, each once, else `FAIL`. Level 1's dungeon is a weighted pick of the stage
  level's rows; none is `FAIL`. The revise monster level is official `findReviseLevel`: the
  stage's `reviseLevelId` grade at the world level (`start_world_level`, standing in for
  official `calcWorldLevelLimit`), else its last grade; with no grow row the dungeon row's own
  level stays and the detail shows 0. The dungeon scene keeps the run as
  `ActivityDungeon::Roguelike`.
- The v72 `RoguelikeSelectAvatarAndEnterDungeonReq` maps no field, only its command id 9347, so a
  7.2 client's entry reads as stage 0 and is refused (`FAIL`, no stage row). The 7.2 message holds
  an unnamed uint32 at 7 (likely the stage) and two uint64 lists at 12 and 8 (009 12-01); which
  list is onstage is client recovery, and until v72 maps them no run starts from a 7.2 client.
- Left run (q378, banked and assumed; agent pick): official keeps a cancelled level's stage in
  combat for `RogueResumeDungeonReq` or `RoguelikeGiveUpReq`, and neither has a 7.2 command id.
  A 9347 for that stage resumes it instead of refusing it, as official `resumeRoguelikeDungeon`
  does: the saved level's dungeon, or a fresh pick of the next level when it stopped between two,
  with the run's team, coins and rune counts. A player still inside a level gets `FAIL`. The
  rune equip and shikigami refusal holds only while the player stands inside a level of the run,
  not for a left run's stage still in combat.
- Team: on joining a level, the seam mirrors the onstage then the backstage avatars (official
  `addMirrorAvatars`), reusing the run's copies, fields the onstage ones and marks the player as
  inside a level (`InRoguelikeLevel`). The copies carry their HP and deaths from one level to the
  next, as official `clearWhenLeaveScene` skips `recallAllAvatars` while the next level is
  entered. Leaving for any scene that is not a level of the run, a logout
  (`PlayerPhase::Leaving`) and the activity's settle or drop (the kind lends `ROGUE_ACTIVITY`)
  take them back. Official passes `AVATAR_SNAPSHOT_TYPE_NONE`, the crystal link's kind here, so
  runs take `ROGUE_ACTIVITY` (agent pick).
- Entering a level sets the stage in combat and explored with the team and the equipped runes at
  their `defaultUseCount` (a fresh run; a resumed or next level keeps them), the level, weight
  row and dungeon, and sends the info. With
  player-quest it raises `QuestTrigger::EnterRogueDungeon` (official `PostEnterRogueDungeonEvent`,
  QST-260).
- Settle (game seam `dungeon.rs` settle chain): a cancel is official's temporary leave and keeps
  the run. A win before `maxLevel` marks the next level; the last level's win or any loss ends the
  run: the settle info is filled, coin B is flushed whole and coin C up to `maxCoin`, the runtime
  is cleared, and a win passes the stage and unlocks its `unlockRuneList`.
  `EnterRogueDungeonNextLevel` (053) settles the level won once and asks the seam for the next
  level's dungeon, entered from inside the settled level through world-dungeon's `enter_from`
  (the player leaves the old instance first; its quits lead out, not back to the level left) and
  keeping the stage's return point; a passed stage just leaves.
- Watcher counts (061 Progress 12-03): the entry keeps the team's distinct current elements
  (official `avatar_element_count`); a monster dying in an unsettled level of the run counts
  (official `kill_monster_num`, `ROGUE_KILL_MONSTER_NUM` per kill), an avatar dying there marks
  the run (`is_avatar_dead`), and each won or lost level settle records whether its normal,
  elite and boss rooms all finished (`level_finish_all_challenge_map`). The run's last settle or
  give up reports the kill count, and a pass the settle event's kinds; the runtime clear drops
  them all.
- `TriggerRoguelikeRuneReq` needs the player in the run's level; a chosen rune with uses left
  loses one, at 0 `ROGUELIKE_RUNE_COUNT_NOT_ENOUGH`, else `FAIL`; the reply always echoes the rune
  and its uses left.
- `UpgradeRoguelikeShikigamiReq` (official `upgradeRoguelikeShikigami`): closed content, then the
  player inside a level (also refusing `EquipRoguelikeRuneReq`; q378 above), then only the held
  level plus one up to the group's last, with its unlock conds met (activity day, stage passed,
  another shikigami's level), paid in coin B from the detail (`ROGUELIKE_COIN_B_NOT_ENOUGH`) or any
  other item through the item store.
- The detail adds each stage's records, revise monster level and, in combat, its level, rune
  counts and team (the mirrors' life state), and the shikigami list.
- Rogue diary (`rogue_diary.rs`, `NEW_ACTIVITY_ROGUE_DIARY`, 2704): `OPEN_ROGUE_DIARY_STAGE`
  lists a stage with a row once; `CLOSE_ROGUE_DIARY_CONTENT` is the kind's own close; login
  catches up both and drops a held progress once the content is closed. `StartRogueDiaryPlayReq`
  (official `startRogueDiaryPlay`): no opening diary `ACTIVITY_CLOSE`, its closed content
  `ROGUE_DIARY_CONTENT_CLOSED`, no stage row, a difficulty outside 1 to 3 or a stage not open
  `FAIL`; a held progress answers success again for its own stage before its dungeon is entered
  and `FAIL` otherwise; else a progress on the difficulty's first dungeon. The detail lists the
  stages, the progress and its cards before the dungeon is entered.
- Not built here: the cell runtime, `RogueSwitchAvatarReq`, give-up, resume and the first pass
  reward (built since, next section); the diary dungeon
  runtime (`EnterRogueDiaryDungeonReq`, rooms, rounds, card draws, tiredness and
  `RogueDiaryRepairInfoNotify`) and `ResetRogueDiaryPlayReq`. Each is logic, not data. The diary
  dungeon runtime is built since 12-01: "Rogue diary dungeon runtime".
- Tests: resources `a_stage_and_a_rune_read_their_7_2_run_columns`,
  `the_weights_list_a_stage_levels_rows_and_none_for_another_level`,
  `a_shikigami_group_reads_its_levels_costs_and_unlock_conds`,
  `a_diary_stages_first_dungeon_is_the_head_of_its_difficultys_list`; feature-activity
  `roguelike_run.rs` (10), `roguelike.rs` (4) and `rogue_diary.rs` (5); script-feature-activity
  `enter_rogue_dungeon_next_level_settles_a_runs_level_won_once`; game seam `roguelike.rs`
  `a_won_level_hands_over_to_the_next_from_inside_it_with_the_same_copies`,
  `leaving_the_run_by_its_way_out_takes_back_the_copies` and
  `a_logout_inside_a_level_saves_no_copies`. The entry, team, settle,
  requests and quest trigger are in-game checks under FEA-283 and QST-260.

### Roguelike cells, give-up and the first pass reward (agent, FEA-283, build-first sprint)

Read against official 3.4 `RogueLikeDungeonRuntimeMgr` (`constructDungeon`, `assignCell`,
`onPostEnterSceneEvent`, `setCellStateByScript`, `internalChangeCellState`,
`afterChangeCellState`, `enterCell`, `isAllCellFinishedBeforeBoss`, `onChallengeSettle`,
`onClientStartNormalChallenge`, `onClientStartEliteChallenge`, `switchAvatar`, `notifyAllData`),
`RoguelikeDungeonActivity` (`giveUpRoguelikeDungeon`, `resumeRoguelikeDungeon`,
`takeStageFirstPassReward`, `clearCoinA`), `RogueStageData` and the roguelike `ScriptLib` calls.
Requests with no 7.2 command id are functions the seam can call, on the base schema (q368, built
on the assumed answer); the 9347 resume (q378) stays.

```rust
// roguelike_cell.rs
pub struct CellStateEvent { pub group_id: u32, pub state: u32, pub pool: u32 }
pub struct CellConstructed { pub group_id: u32, pub cell_id: u32, pub cell_type: u32 }
pub fn constructed_cells(world: &World, player: Entity) -> Vec<CellConstructed>;
pub fn cell_state(world: &World, player: Entity, group_id: u32) -> Option<u32>;
pub fn script_state_event(world: &World, player: Entity, group_id: u32, state: u32)
    -> Result<Option<CellStateEvent>, Retcode>;
pub fn challenge_event(world: &World, player: Entity, cell_id: u32, elite_hard: Option<bool>)
    -> Result<CellStateEvent, Retcode>;
pub fn change_cell_state(world: &mut World, player: Entity, event: CellStateEvent,
    elite_hard: Option<bool>) -> Result<(), Retcode>;
pub fn enter_cell(world: &mut World, player: Entity, group_id: u32) -> Result<(), Retcode>;
pub fn boss_prev_cells_finished(world: &World, player: Entity) -> bool;
pub fn settle_challenge(world: &mut World, player: Entity, group_id: u32);
pub fn switch_avatar(world: &mut World, player: Entity, dungeon_id: u32, cell_id: u32,
    onstage: &[Guid], cur: Guid) -> Result<Vec<Guid>, Retcode>;
pub fn enter_notify(world: &World, player: Entity, revise_monster_level: u32)
    -> Option<EnterRoguelikeDungeonNotify>;
// roguelike_run.rs
pub fn give_up(world: &mut World, player: Entity, stage_id: u32) -> Result<GiveUp, Retcode>;
pub fn resume_stage(world: &mut World, player: Entity, stage_id: u32)
    -> Result<DungeonStart, Retcode>;
// roguelike.rs
pub fn take_first_pass_reward(world: &mut World, player: Entity, stage_id: u32)
    -> Result<(), Retcode>;
```

- Rows (017, `excel/roguelike.rs`): the 7.2 client's `RogueDungeonCellExcelConfigData`,
  `RogueSequenceExcelConfigData`, `RogueCellWeightExcelConfigData`,
  `RogueMonsterPoolExcelConfigData` and `RogueTokenExcelConfigData`, and the stage row's
  `firstPassRewardId`. The scrambled sequence, cell weight and monster pool columns are client
  recovery, matched against official 3.4's rows; the cell weight column order is unrecovered, but
  every 7.2 row repeats one value, so it does not change a pick.
- Rooms: a fresh run or a new level builds the level's rooms into `RoguelikeStageBin.cells`
  (official `constructDungeon`): each room with a `specialType` takes it, then each sequence in
  `sequence_id` order rolls each type's count in its range and, when that is below the rooms
  still free in its list (each once), picks that many by the cell weight row, else takes them
  all; what is left is a normal room. A normal room draws a normal monster pool, an elite room
  an easy and a hard one, each uniformly from the dungeon's list minus the pools this level
  already drew (the whole list once those run out). A resumed level keeps its rooms; one saved
  without any builds them. A temporary leave puts each elite, normal or boss room in `BATTLE`
  back to `NONE` (official `clearWhenTempLeave`). The effect params that move a spring before
  the boss or force stores are not built; the doors and operators are in "Roguelike spring heal
  and room gadgets", and the guards, traps, breakages, balls, screens and blast buckets are not
  built.
- Entry (game seam `roguelike.rs`, `EnteredScene`): each loaded room's group hears
  `EVENT_ROGUE_CELL_CONSTRUCT` (param1 the room, param2 its type), then
  `EnterRoguelikeDungeonNotify` goes out with the copies' guids, rooms, explored rooms, the
  player's room, level, stage, weight row, dungeon, revise level and rune records. Official
  raises the construct events once per level instance; here every arrival in a level raises them.
  The 7.2 client has no such notify (client recovery, 009 12-01: no 7.2 class holds its guid
  lists and room map, and it has no room state enum), so the notify reaches no 7.2 client.
- States: `SetRogueCellState` refuses the init room, raises `EVENT_ROGUE_CELL_STATE_CHANGE` on the
  room's group (param1 the state, param2 a normal room's pool) unless the state is the same, then
  applies official `afterChangeCellState`: `BATTLE` only on an elite, normal or boss room,
  `TAKEN_CHEST` only on a chest, and sends `RogueCellUpdateNotify`. A Lua call's event is queued
  behind the call, so the change lands first. `GetRogueCellState` reads it, 0 for any failure.
  The challenge starts (`challenge_event`, then the seam raises and calls `change_cell_state`)
  need the room's type, `ROGUELIKE_CELL_NOT_FOUND` otherwise, a fresh room,
  `ROGUELIKE_CELL_ALREADY_FINISHED` otherwise, and the player in the level,
  `ROGUELIKE_NOT_IN_ROGUE_DUNGEON` otherwise; an elite keeps its difficulty for the settle. Their
  requests have no 7.2 command id, and the base `StartRogueEliteCellChallengeRsp` has none
  either, so no handler is registered.
- `EnterRogueCell` moves the player's room (`RogueDungeonPlayerCellChangeNotify` when it
  changes), adds it to the explored rooms and sends the info; it also works between two levels.
  `IsRogueBossCellPrevCellFinish` walks the passed rooms from the `isInitCell` room (none in the
  level: true) and is true once one borders the single boss room; an adjacent room missing from
  the level, not exactly one boss, or a level with room rows but no rooms built is false.
- Coins: a won challenge in an elite, normal or boss room's group (`ChallengeSettleHook`; any
  other room pays nothing, as official `onChallengeSettle`) rolls the token row of the
  stage, level and difficulty (normal, the elite's started one, boss): coin A goes to the detail
  (official item 132, times one plus the run's resource bonus, "Roguelike cards and curses"),
  coin B to the cached coins, coin C to them up to the stage's `maxCoin`, and the difficulty's
  count and uncapped coins to the settle info's `finished_challenge_cell_num_map`. Coin A is
  emptied when a run starts, passes or fails (official `clearCoinA`).
- `RogueSwitchAvatarReq` (1246, base schema; the 7.2 client has no command for it, 1365 being
  `UgcSetUpAvatarTeamReq`, 009 12-04): a spring room of the running level, one to four copies onstage, the current one among them
  (`CAN_NOT_FIND_AVATAR`), each a fielded or waiting copy (`FAIL`), a waiting one alive
  (`AVATAR_NOT_ALIVE`), none twice (`DUPLICATE_AVATAR`). The listed copies field with the
  current one leading, the waiting ones that came on leave the backstage list and the fielded
  ones that left join its end. The card SGVs official sets after it are not built. The spring's
  ban and heal are in "Roguelike spring heal and room gadgets".
- Give-up (`give_up`, official `giveUpRoguelikeDungeon`): inside the running level it asks the
  seam to settle the level failed; a left run, or one between two levels, ends at once with its
  settle info (the request's stage, the level), its coins flushed and the runtime cleared.
  Resume (`resume_stage`): closed content, the player inside a level, a stage not open, not in
  combat or without a row refuse; the saved level, or the next one picked. Neither request has a 7.2
  command id; the 9347 resume stands in for players (q378).
- First pass reward (`take_first_pass_reward`): no opening activity `ACTIVITY_CLOSE`, a stage
  not open `FAIL`, not passed `ROGUELIKE_STAGE_NOT_FINISHED`, taken
  `ROGUELIKE_STAGE_FIRST_PASS_REWARD_HAS_TAKEN`; it pays `firstPassRewardId` under
  `ROGUE_TAKE_FIRST_PASS_REWARD` and limit 2200 and marks the stage. Its request has no 7.2
  command id.
- The cards, curses and trap disable are built in "Roguelike cards and curses", the spring ban,
  heal and room gadgets in "Roguelike spring heal and room gadgets".
- Tests: resources `the_cell_tables_read_their_7_2_rows_and_recovered_columns`; feature-activity
  `roguelike_cell.rs` (15), `roguelike_run.rs` give-up and resume (8), `roguelike.rs` first pass
  reward (2); script-feature-activity
  `the_rogue_cell_calls_find_no_room_in_a_level_without_a_run` and
  `entering_and_setting_a_rogue_cell_answer_0_without_the_scene_owner`. The construct events,
  room states, coins, switch and notifies are in-game checks under FEA-283.

### Roguelike cards and curses (agent, FEA-283, build-first sprint)

Read against official 3.4 `RoguelikeMiscMgr` (`doRoguelikeDungeonCardByLua`, `doRoguelikeGacha`,
`randRoguelikeCardVec`, `getRandRoguelikeCard`, `initRoguelikeCardData`,
`modifyBySelectCardMap`, `refreshRoguelikeCard`, `selectRoguelikeCard`, `afterSelectCard`,
`giveUpRoguelikeCard`, `triggerRoguelikeCurseByLua`, `triggetRoguelikeCurse`,
`doRoguelikeEffectAndGetParamVec`, `clearRoguelikeEffect`, `clearLevelRelatedData`,
`notifyRoguelikeEffectData`, `onTeamServerGlobalValueChangeEvent`, `onRoguelikeEffectViewReq`,
`onRoguelikeDungeonSettle`), `RogueLikeDungeonRuntimeMgr::afterDrawCard` and
`ActivityRogueExcelConfigMgr`. Requests with no 7.2 command id are functions only, on the base
schema (q368, built on the assumed answer).

```rust
// roguelike_card.rs
pub enum TeamValue { Set(f32), Add(f32) }
pub struct RoguelikeValues { pub team: Vec<(String, TeamValue)>, pub avatars: Vec<(Guid, String, f32)> }
pub struct CardRoomDone { pub cell_id: u32, pub group_id: u32, pub state: Option<CellStateEvent> }
pub struct CardsDrawn { pub cards: Option<Vec<u32>>, pub replaced: Option<CardRoomDone> }
pub struct CardPicked { pub room: CardRoomDone, pub values: RoguelikeValues }
pub fn draw_cards(world: &mut World, player: Entity, group_id: u32) -> Result<CardsDrawn, Retcode>;
pub fn refresh_cards(world: &mut World, player: Entity) -> Result<Vec<u32>, Retcode>;
pub fn select_card(world: &mut World, player: Entity, card_id: u32) -> Result<CardPicked, Retcode>;
pub fn give_up_cards(world: &mut World, player: Entity) -> Result<CardRoomDone, Retcode>;
pub fn trigger_curse(world: &mut World, player: Entity) -> Result<RoguelikeValues, Retcode>;
pub fn entered_level(world: &World, player: Entity) -> RoguelikeValues;
pub fn notify_entered_level(world: &mut World, player: Entity);
pub fn team_value_changed(world: &mut World, player: Entity, key: &str, value: f32);
pub fn view_effects(world: &mut World, player: Entity, cards: &[u32], curses: &[u32]) -> Result<(), Retcode>;
// world-ability values.rs
pub struct TeamServerGlobalValueChanged { pub uid: Uid, pub key: String, pub value: f32 }
```

- Rows (017, `excel/roguelike.rs`): the 7.2 client's `RoguelikeCardExcelConfigData`,
  `RoguelikeCurseExcelConfigData` and `RoguelikeCursePoolExcelConfigData`, plus official 3.4's
  server-only columns, all optional: the card's `stackLimit`, `exclusiveGroupId`,
  `relatedGroupId` and `relatedAddWeight`, the curse pool's `weight`, the stage's
  `ssrMaxRandCount`, the weight row's card pools, `cursePoolId`, `shopCurseProb` and
  `refreshCardCost`, and `Server/RoguelikeCardPool.json` (official `RogueCardPoolData`). Without
  them no depot has cards, so draws answer -1, and curses trigger nothing (079 "Roguelike dungeon
  weights").
- Saved run state (`RoguelikeStageBin` 22 to 36): picked cards and curses with their counts, the
  open offer (cards, depot, refreshable, room), the refresh count, the rooms that drew, the draws
  since the last SSR, the level's free refreshes, the no-heal marks, official
  `dynamic_team_sgv_map_` (each dynamic combat value as the team last held it), the viewed cards
  and curses, and official `chosen_card_type_count_map_` (the run's picks by card type). The
  other effect sums (static team values, rune free percent, resource bonus, card type weights,
  refresh and curse reductions, free refresh percent, cleared mist) are rebuilt from the picks,
  as official recovers them, so a resumed run keeps them.
- Draw (`DoRoguelikeCardGachaByLua`): the frame group's room of the running level, won
  (`SUCCESS`), with a depot (normal, elite or the hard elite's by its fought difficulty, store,
  boss; any other room -1). An open offer of the same room comes back as is and is sent again;
  another room's offer refuses unless it is a store offer this room has not replaced, which
  finishes the store room before the roll, so a failed roll still closes it (and answers -1). Three distinct cards come from the depot: its plain cards, the chosen runes' and
  the team elements' cards, minus picked cards at their stack limit and their exclusive groups,
  plus each picked card's related weight. Type odds are the pool's plus the type weight effects
  (and the room-first ones on a store's first draw); official adds the R odds to themselves, kept.
  The stage's `ssrMaxRandCount` forces an SSR once that many draws went without one.
  `RoguelikeCardGachaNotify` carries the cards. The 7.2 client has no such message, and 29382 is
  the quest reply `QuestMutualContinueRsp`, so no 7.2 message is known to carry a draw (client
  recovery, 009 12-01 and 12-03).
- Refresh (`refresh_cards`, no 7.2 command id): only a store offer; the cost is
  `refreshCardCost` less the reduction effects, rounded up, coin A only
  (`ROGUELIKE_COIN_A_NOT_ENOUGH`); a free refresh rolls the free percent up to the effect's
  count per level. The spend comes first, as official's, so a failed roll keeps it and the old
  offer. The cards are drawn again without the room-first weights.
- Pick (`select_card`, no 7.2 command id) and give-up (`give_up_cards`): a card of the offer
  applies its effect once, counts, adds to its type's picks and sends the effect notify; a store
  pick then rolls `shopCurseProb` less the curse reduction for a curse. Official
  `RogueSelectCardWatcher`: param 0 the card type, param 1 `1` for a replaceable watcher; a pick
  adds to the others, and a lost or given-up run's settle sets the replaceable ones to the run's
  picks of their type (a passed stage reports nothing, as official).
  Both close the offer and finish the room (`CardRoomDone`: elite and normal rooms only once won,
  store and boss always): the caller raises `EVENT_ROGUE_CELL_STATE_CHANGE`, applies `FINISH`, then
  raises `EVENT_ROGUE_CELL_FINISH_SELECT_CARD` with the room id.
- Curses (`TriggerRoguelikeCurseByLua`): a weighted curse of the dungeon's pool below its
  `level` stack limit; official discards the activity's answer, so past the scene and activity
  lookups the call is 0, without a pool, a running level or a curse left too. Each curse caught,
  by trap or store pick, moves `TRIGGER_ROGUE_CURSE_NUM` by one. Official reads
  `trapCurseProb` nowhere, so a trap curse always triggers. `TriggerRoguelikeCurseNotify` has no
  command id in either schema, and no 7.2 command has its fields (009 12-01), so it only logs.
- Effects: combat cards and curses add their float to the team entity's value (`TeamValue::Add`,
  official `addOrCreateServerGlobalValue`), a dynamic one also to the saved live value. A clear
  sets the value to what is left, floored at 0 (`TeamValue::Set`). An add to a held team key
  raises world-ability's `TeamServerGlobalValueChanged` (official raises it from
  `addDynamicFloatWithRange`), and the seam hands it to `team_value_changed`, which saves a
  dynamic key's new value in a running level and resends the effect notify, so a used trap
  block charge stays used across picks and levels. Rune cards raise, refill or top up every chosen rune
  (`RoguelikeRuneRecordUpdateNotify`); the rune free percent skips a trigger's use; the resource
  bonus raises coin A (`RoguelikeResourceBonusPropUpdateNotify`); clear cards clear one weighted
  curse or all (`ClearRoguelikeCurseNotify`); the no-heal curse marks a fielded copy (else a
  waiting one) and sets its value on fielded copies. The gadget kinds (traps, guards, gadget
  counts; the spring ban is in "Roguelike spring heal and room gadgets"), the mist clear notify and `ADD_TALENT` are not built.
- Level entry (game seam): `EnterRoguelikeDungeonNotify` gains the mist flag, resource bonus and
  refresh cost; the team values (static sums and the saved live dynamic ones) and no-heal values
  are set, then `RoguelikeEffectDataNotify` (a dynamic card's extra param the live value plus its
  display offset) and the open offer (with `is_can_refresh`) follow, official's order. A record
  is new until `view_effects` (official `onRoguelikeEffectViewReq`, no base or 7.2 command id)
  lists it; a pick or curse makes it new again. The 7.2 client has no
  `RoguelikeEffectDataNotify` (no 7.2 class lists two records of its effect record's shape, 009
  12-01).
  The next level drops the offer, the drawn rooms, the free refreshes and the cards and curses
  marked `isClearAtNextLevel`.
- `DisableRoguelikeTrapBySgv`: official sends `DisableRoguelikeTrapNotify` with the key's combat
  card, which has no command id in either schema, so it only logs the card. Its one-uint32
  shape, like the pick's and `RoguelikeRefreshCardCostUpdateNotify`'s two uint32s, is too common
  to place in 7.2 (009 12-01).
- Tests: feature-activity `roguelike_card.rs` (20); resources `roguelike.rs` card table tests;
  player-watcher `the_rogue_curse_and_card_pick_kinds_are_leaves_the_roguelike_reports`;
  world-ability `only_an_add_to_a_teams_held_key_raises_the_team_change`. The draws, picks,
  curses and values are in-game checks under FEA-283.
- [12-01-2026] built on official 3.4 logic; the card pools, curse pool weights, pool and cost
  columns and the SSR guarantee are server-only (079 "Roguelike dungeon weights"). Built on the
  assumed answer to q368 for the requests without a 7.2 command id.
- [12-01-2026] the pack carries those columns and `Server/RoguelikeCardPool.json`, all official
  3.4, so the FEA-283 checks no longer wait on server data.
- [12-01-2026] client recovery (009 12-01, `docs/roguelike-v72-message-recovery`): the 7.2 client
  has no `RoguelikeCardGachaNotify`, `RoguelikeEffectDataNotify`, `EnterRoguelikeDungeonNotify`
  or `StartRogueDiaryPlayReq`, and no command of `TriggerRoguelikeCurseNotify`'s fields; the
  pick, view, trap and refresh cost messages stay unplaced. The FEA-283 checks that wait on the
  four are now blocked as a prerequisite. A builder could send a draw as an unrequested
  `DoRoguelikeDungeonCardGachaRsp` (29382), the one roguelike reply the 7.2 client reads (agent
  pick, not built; whether its page is the card pick needs an in-game check). Withdrawn 12-03:
  29382 is the quest reply `QuestMutualContinueRsp` (009 12-03), so no builder sends a draw on it.

### Roguelike spring heal and room gadgets (agent, FEA-283, build-first sprint)

Read against official 3.4 `RogueLikeDungeonRuntimeMgr` (`healOnstageAvatars`,
`buildCellEntities`, `afterChangeCellState`, `banSpring`, `recoverSpring`,
`getCellGadgetStateByCellState`), `RoguelikeMiscMgr`'s effect cell params,
`onRogueHealAvatarsReq` and `RogueFinishWithoutUsingSpringCellWatcher`.

```rust
// roguelike_cell.rs
pub struct SpringHeal { pub copies: Vec<Guid>, pub ratio: f32, pub state: CellStateEvent }
pub fn heal_spring(world: &mut World, player: Entity, dungeon_id: u32, cell_id: u32)
    -> Result<SpringHeal, Retcode>;
// roguelike_gadget.rs
pub struct RoguelikeRoomsChanged { pub uid: Uid }  // Event
pub struct RoomGadget { pub cell_id: u32, pub kind: RogueGadgetType,
    pub dir: Option<RogueGadgetDir>, pub gadget_id: u32, pub pos: Vec3, pub rot: Vec3,
    pub state: u32, pub operator: Option<RoomOperator> }
pub struct RoomOperator { pub cell_config_id: u32, pub cell_id: u32, pub cell_type: u32,
    pub cell_state: u32 }
pub fn room_gadgets(world: &World, player: Entity) -> Vec<RoomGadget>;
```

- Spring ban: a held curse or card whose effect is `ROGUELIKE_EFFECT_DISABLE_SPRING_CELL`
  (curse group 1, cleared at the next level) bans springs while held, rebuilt from the run's
  picks like the other effect sums (official sets `is_ban_spring` on the add and clears it on the
  curse's clear).
- Heal (`heal_spring`, official `onRogueHealAvatarsReq` then `healOnstageAvatars`): no opening
  roguelike `ACTIVITY_CLOSE`, the player outside the level `ROGUELIKE_NOT_IN_ROGUE_DUNGEON`, no
  running level or another dungeon `FAIL`, springs banned `ROGUELIKE_SPRINT_IS_BANNED` (10049),
  then a room of the level that is a spring and not `FINISH`, else `FAIL`. It returns the
  copies, onstage then backstage, less those the no-heal curse marked, the room's `FINISH`
  event, and the share of max HP, and saves `is_used_spring` (field 42, cleared with the
  runtime). Official's ratio comes from `getRogueRecoverCellHpRatio`, inlined in the 3.4 build;
  it is read here as `CONST_VALUE_ROGUELIKE_ACTIVITY_PARAMS` slot 0 (100 in the 7.2 data) over
  100 (agent pick). The game seam's `heal_spring_room` revives a dead copy with no HP change
  (official `setLifeAlive`), then heals every copy by that share (`changeCurHpPercent`,
  `CHANGE_HP_REASON_ADD_ROGUELIKE_SPRING`, 109), then raises the state change and applies the
  `FINISH`. `RogueHealAvatarsReq` has no command id in the base or
  the 7.2 schema, so nothing calls it yet (q368, built on the assumed answer).
- Watcher: the run end's settle event (`report_run_end`, a stage passed in combat) that reports
  `ROGUE_FINISH_WITH_AVATAR_NUM_LESS_THAN` also reports `ROGUE_FINISH_WITHOUT_USING_SPRING_CELL`
  (061), stage p0 passed with `is_used_spring` unset.
- Rows (017, `excel/roguelike.rs`): the 7.2 client's `RogueGadgetExcelConfigData` (gadget id,
  type and each room state's gadget state; scrambled columns recovered against official 3.4's
  `RogueDungeonGadgetData`, whose values the 7.2 rows repeat), `RogueGadgetRotConfigData` (a
  side's door yaw: up 90, down 270, left 0, right 180) and the cell rows' `cellCenterPos`,
  `doorOffset`, `doorDeltaY` and `mapCoordinate`. `neighbour` is official `findCellAjdMap`: an
  adjacent room one step right (`x` up), left, up (`y` down) or down on the map grid.
- Room gadgets (`room_gadgets`, official `buildCellEntities`): init, boss and chest rooms get
  none. Every other built room gets a door on each side at its centre moved `doorOffset` (right
  `z` up, left `z` down, up `x` down, down `x` up) and raised `doorDeltaY`, turned by the side's
  yaw: a side with no room gets a shut door turned a further 180, a side whose room is not built
  none, a side toward the init room an open one; else an elite or normal room's door is shut in
  `BATTLE` or `SUCCESS`, open in any later state, and in `NONE` shut unless the room beyond is
  finished; a store or spring's door is open once the room is finished, else shut unless the
  room beyond is (official `isCellFinish`: a combat room at `FINISH`, any other at `SUCCESS` or
  later). Operators stand at the centre: a spring's reveal and switch, a normal or elite room's
  operator, a store's; each takes official `getCellGadgetStateByCellState`'s state through its
  row, a spring's reveal `OPERATOR_FORBID` while springs are banned and it is not used.
  Operators carry the room (official `RoguelikeOperatorComp`), which world-gadget's
  `RoguelikeOperator` sends as `roguelike_gadget_info` (61 in both schemas; the 7.2 schema does
  not list its inner fields, but the 7.2 client keeps the base numbers, Progress 12-06).
- Game seam: each arrival in a level spawns the level's gadgets once (level: the scene's revise
  level plus one, as official), tagged with their room and side. A room's state change (any
  `change_cell_state`) and every card pick or curse (`send_applied`, where the ban can start or
  end) emit `RoguelikeRoomsChanged`; the seam then sets each placed gadget to the state the
  layout now gives and refreshes the operators' room state. Official instead changes the doors
  room by room in `afterChangeCellState` (closing a fought room, opening a finished room's doors
  and its neighbours' doors toward it); the two differ only for a neighbour fought at the same
  time (agent pick).
- Not built: the guards (and the guard ban card, `ROGUELIKE_EFFECT_BAN_GUARD`), traps,
  breakages, blast buckets, screens and balls, whose counts and group ids are server-only
  weight row columns the pack lacks (079 "Roguelike dungeon weights", 12-03).
- Tests: feature-activity `roguelike_cell.rs` spring heal (4), `roguelike_run.rs`
  `a_stage_passed_without_a_spring_moves_the_spring_watcher`, `roguelike_gadget.rs` (3);
  player-watcher `the_rogue_settle_and_kill_kinds_are_leaves_the_roguelike_reports`;
  resources `the_room_gadget_tables_read_their_7_2_rows_and_recovered_columns`; world-gadget
  `scene_gadget_info_fills_a_roguelike_operators_room`. Each failed on a `todo!()` stub or the
  missing report first. The heal and the gadgets are in-game checks under FEA-283.
- [12-03-2026] built on official 3.4 logic and the assumed answer to q368.

### Rogue diary dungeon runtime (agent, FEA-283 part 2, build-first sprint)

Read against official 3.4 `RogueDiaryActivity`, `RogueDiaryRuntimeMgr` and
`ActivityRogueDiaryExcelConfigMgr`. `EnterRogueDiaryDungeonReq`, `ResetRogueDiaryPlayReq`,
`GetRogueDairyRepairInfoReq`, `RogueFinishRepairReq` and `StartRogueDiaryRoomReq` have no command
id in the base schema or in 7.2, and the replies of `ReserveRogueDiaryAvatarReq` (1230) have none
either, so none gets a handler: each is a `pub fn` in `rogue_diary_run.rs` that a handler calls
once the protocol gives it an id (q368, built on the assumed answer). Its checks are client
recovery.

- Rows (`excel/rogue_diary.rs`): `RogueDiaryDungeonExcelConfigData` (each dungeon's `groupList`
  and rounds: `roomCount`, `roundRoomConfigList`); `RogueDiaryRoundRoomExcelConfigData`, its 7.2
  keys named from official 3.4's `RogueDiaryRoundData` (`MGAPGMFEDEO` the hard room count,
  `CECKCOGFKKI` the rooms, each with `FLKNKLONLNO` its normal pool and `FNMJEGAOOBA` its
  hard-capable pool); `RogueDiaryRoomExcelConfigData` (coins by difficulty, `isBoss`);
  `RogueDiaryCardWeightExcelConfigData` (`ILKHEKIIBOB` the SR card count, `JNFMNDBBKEA` the
  reselect weight); `RogueDiaryResourceExcelConfigData` (the coin costs by type); the stage row
  gains `chosenCardCount`, `optionalCardCount`, `tiredType`, `tiredReserveAvatarCount`,
  `tiredRoundCount`, `trialAvatarList` and the server column `cardDepotId`; the server-only
  `Server/RogueDiaryCardPool.json` (official `RogueDiaryCardDepotExcelConfig`: `id`, `depotId`,
  `buffId`, `buffType` 1 R or 2 SR, `weight`; 079 "Rogue diary card pools"). Navigation is
  official's config manager: rounds and rooms count from 1, (0, 0) steps to (1, 1), a round's
  last room steps to the next round's first, the dungeon's last room has no next; a dungeon's
  rounds are its leading rounds with rooms (stage 4's trailing empty round is none); the round
  count correction is the summed round counts of the difficulty's earlier dungeons.
- Card draw (`randNextRoundCardInfo`): the SR count is a weighted pick of the weight rows
  (reselect weights on a retry); SR then R cards are weighted picks without repeats from the
  stage's depot, minus the held cards, up to `optionalCardCount` in all.
- Rooms (`randNextRoundRoomInfo`): one round room config picked from the round's list; of its
  rooms with a hard pool, `hard room count` are picked to be hard-capable; a hard-capable room is
  one pick from its hard pool, any other from its normal and hard pools together, sorted and
  without repeats. After a dungeon's last room (not the stage's), the rooms are the next
  dungeon's first round's.
- Start: a new progress draws the cards and the first round's rooms and sends
  `RogueDiaryRepairInfoNotify` (the stage's trial avatars, the player's formal avatars, the drawn
  and held cards, the rooms); a held progress not yet in its dungeon sends it again.
- Enter (`enterRogueDiaryDungeon`): closed content `ROGUE_DIARY_CONTENT_CLOSED`, no progress, a
  running run, an entered progress, more cards than `chosenCardCount`, a repeated or undrawn card,
  0 or more than 4 avatars, an unknown or repeated trial or formal avatar, or two of one avatar,
  are `FAIL`. Then the cards are held, the drawn ones dropped, the team kept and every stage trial
  and formal avatar listed untired; the dungeon id goes back to the caller. Official's scene
  checks (the world or room scene, not in co-op) and the dungeon creation are the seam's, not
  built (no command id reaches it).
- Run (`loadRogueDungeon`, `on_dungeon_loaded`): running, the dungeon's groups, the first step
  to round 1 room 1, `RogueDiaryDungeonInfoNotify`. Runtime state (the group index, the room,
  fighting, hard, the round's coin and seconds, settled) lives in a `RogueDiaryRuntime` component
  and is not saved, as official's `clearRuntimeData`.
- Rooms (`startSingleRoom`, `finishSingleRoom` through `FinishRogueDiaryDungeonSingleRoom`): a
  started room needs a running run, no room fighting, the round not finished and a hard pick only
  where hard-capable. A finish needs the current room's group fighting; a fail only stops the
  room. A win adds the room's normal or hard coins (`RogueDiaryCoinAddNotify`) and its wall-clock
  seconds; the stage's last room settles, a round's last room ends the round
  (`TRIGGER_FINISH_ROGUE_DIARY_STAGE_ROUND`), any other steps to the next room on the next group.
- Round end (`onRoundFightFinish`): the round's coins and seconds are banked and each tired count
  drops by one.
- Repair (`getRepairInfo`, `reserveRogueDiaryAvatar`, `finishRepair`): only after a round's last
  room, before its repair. The first ask (a saved flag; official keys on the drawn cards, which
  stay empty without a card pool) draws the next round's rooms and cards and tires the team
  by `tiredType` (all: the whole team; random: `tiredReserveAvatarCount` of it; select: the player
  keeps that many through the reserve, the rest tire), `tiredRoundCount` rounds or for good at 0,
  with `RogueDiaryTiredAvatarNotify`. The finish needs the reserve done, at most
  `chosenCardCount` distinct cards each drawn or held, `ROGUE_DIARY_GET_BUYCARD` coins per held
  card kept (`ROGUE_DIARY_COIN_NOT_ENOUGH` short), and 1 to 4 known, untired avatars of distinct
  avatar ids; it steps to the next round, which updates the unfinished record and resends the
  info, as each new round does.
- Settle (`settle`): `RogueDiaryDungeonSettleNotify`; a finish updates the stage's record (a
  higher difficulty, or the same one faster; unfinished: more rounds, or as many on a higher
  difficulty) and raises `TRIGGER_FINISH_ROGUE_DIARY_STAGE`; no dungeon info follows it. Both
  diary triggers are leaves in the player watcher's handler table. Leaving the dungeon after a
  settle drops the progress; the settle is runtime only, so the seam must call `on_dungeon_left`
  on logout and disconnect too, as official `onLeaveScene` runs on every exit.
- `ResetRogueDiaryPlayReq` (`resetRogueDiaryPlay`): closed content
  `ROGUE_DIARY_CONTENT_CLOSED`; no stage row, a running run, no progress or another stage's
  progress `FAIL`; else the progress goes and the info is resent.
- Agent picks: avatars are kept by avatar id or trial id, not by copies; their HP, energy, death
  and revive (`RogueDiaryReviveAvatarReq`) are the seam's and not built. A room's seconds are
  wall clock, not scene time.
- Not built: `RefreshRogueDiaryCardReq`, `ResumeRogueDiaryDungeonReq`,
  `TryInterruptRogueDiaryDungeonReq`, `RetryCurRogueDiaryDungeonReq` and
  `TryEnterNextRogueDiaryDungeonReq` (stage 4's later dungeons). The scene side is built since
  12-03: "Rogue diary scene side".
- Tests: resources (rows and navigation); feature-activity `rogue_diary_run.rs` (draws, enter,
  rooms, rounds, tiredness, repair, settle, reset); script-feature-activity (the two room calls).
  The requests, notifies and scene steps are in-game checks under FEA-283.

### Rogue diary scene side (agent, FEA-283 part 3, build-first sprint)

Read against official 3.4 `enterRogueDiaryDungeon`, `checkCanEnterRogueDiaryDungeon`,
`RogueDiaryRuntimeMgr::onPostEnterScene`, `loadRogueDungeon`, `triggerGroupEvent`, `addBuff`,
`clearBuff` and `fillRogueDiaryRoomInfo`. The entry request still has no command id, so the
entry stays a `pub fn` (q368, built on the assumed answer); the five later requests stay client
recovery.

- Rows (`excel/rogue_diary.rs`): the room row gains `normalTideId`, `hardTideId` and
  `challengeId`; the round gains `hpCorrection` (official `getRogueDungeonHpCorrection`: a round
  of the dungeon's rounds, else 0); `RogueDiaryBuffDataExcelConfigData` (`id`, `effectType`, the
  server column `abilityGroup`, from official 3.4's rows, `079#rogue-diary-card-abilities`);
  `RogueDiaryPreviewExcelConfigData`
  (`activityId`, `worldSceneId`, `roomSceneId`).
- Entry (`enter_dungeon`, now given the player's scene): official `checkCanEnterRogueDiaryDungeon`
  first refuses an activity with no preview row and a scene other than its world or room scene
  (`FAIL`), then the checks above. It returns a `DungeonStart` on the progress's dungeon with
  `ActivityDungeon::RogueDiary { stage_id }` (official `RogueDiaryDungeonContext`; its
  `is_enter_by_resume` is the resume's, not built). Official refuses co-op (`MP_IN_MP_MODE`, 1202)
  before the scene check, so the entry's handler must refuse it before calling `enter_dungeon`;
  a transfer is refused by the seam's `enter_activity_dungeon`.
- Load (`on_dungeon_loaded`, now given the scene's dungeon): another dungeon than the progress's
  is `FAIL`. After the step, a round both fought and repaired is `FAIL` and drops the progress
  (official `loadRogueDungeon`'s -1, then `clearAll`); a round fought but not repaired raises
  `EVENT_ROGUE_CREAGE_REPAIR_GADGET` and an unfought round `EVENT_ROGUE_CREAGE_FIGHT_GADGET`, then
  the held cards' buffs attach.
- Group events (`RaiseRogueDiaryEvent`, official `triggerGroupEvent`): on the current room's
  group, which the seam finds in the player's scene. `EVENT_ROGUE_START_FIGHT` (a started room):
  param1 the room's tide (hard: `hardTideId`, or `normalTideId` when it has none; else
  `normalTideId`), param2 its `challengeId` on hard only, param3 the round's `hpCorrection`.
  `EVENT_ROGUE_CREAGE_FIGHT_GADGET`: param1 1 for a hard-capable room, param2 1 for a boss room.
  `EVENT_ROGUE_OPEN_ACCESS`: param1 1 in a dungeon's last room that is not the stage's.
  `EVENT_ROGUE_CREAGE_REPAIR_GADGET` has none. A room without its pair or row raises nothing.
- When: a failed room raises the fight gadget again; a won round's last room the repair gadget; any
  other won room opens access, steps, then raises the next group's fight gadget; a finished repair
  opens access and, outside a dungeon's last room, steps and raises the fight gadget.
- Card buffs (`ChangeRogueDiaryBuffs`, official `addBuff` and `clearBuff`): each held card whose
  buff row is `ROGUE_DIARY_BUFF_EFFECT_ABILITY` with a group the pack holds, team groups on the
  team filter and avatar groups on the none filter (world-ability's `GroupTarget::Avatars`).
  They attach on load and after a finished repair (whose old cards detach first), and detach on
  the settle and on leaving, also once the activity or its content has closed (official
  `onLeaveScene`'s `clearBuff`).
- Room monster lists (official `fillRogueDiaryRoomInfo`): each room with its row and a main world
  scene pool of its id carries its id, boss flag and monsters, in config id order, one per monster
  id and per non-zero describe id, at the display dungeon's `levelRevise` plus the pool level. The
  display dungeon is the next one in a dungeon's last room (not the stage's) once its cards are
  drawn or its repair is done; without its row the list is empty. The pools come from
  `PoolMonsters`, which the game's world preset builds once from world-group's `MonsterPools`.
- Seam (`seam/rogue_diary.rs`): `EnteredScene` into a diary scene runs the load, any `LeftScene`
  and a logout run the leave (a no-op without a loaded run), and the two intents' executors raise
  the event on the group in the player's scene or change the ability groups.
- Not built: official `delAllBuffs` at load (server buffs), the resume's repair gadget and card
  refund, the repair's scene team change, and the reconnect resend.
- Tests: resources (columns, buff and preview rows, the hp correction); feature-activity
  `rogue_diary_run.rs` (entry checks and context, load events and buffs, room and repair events,
  settle and leave detach, monster lists). The seam is wiring; its steps are in-game checks under
  FEA-283.

### Stubbed kinds, part 4 (agent, FEA-285, build-first sprint)

Read against official 3.4 `BartenderActivity` and `ActivityBartenderExcelConfigMgr`,
`BuoyantCombatGallery` and `BuoyantCombatActivity`'s settle, `ElectroherculesBattleGallery` and
`ElectroherculesBattleActivity`'s settle, `AsterActivity` with `ActivityAsterExcelConfigMgr`, and
`SumoActivity`. Requests the 7.2 client has no command id for are built on the base schema.

```rust
// resources excel/bartender.rs, ActivityTables::bartender
impl BartenderTables {
    pub fn formula_of(&self, mix: &BartenderMix) -> Vec<u32>;   // official DFS over the affixes
    pub fn meet_order(&self, orders: &[u32], affixes: &[u32], cup: u32) -> u32;
    pub fn default_fail_formula(&self) -> Option<u32>;
    pub fn default_unlocks(&self) -> Vec<u32>;                  // isDefaultUnlock rows
    pub fn quest_unlocks(&self, quest_id: u32) -> Vec<u32>;     // unlockQuest rows
}
// resources excel/buoyant_combat.rs
impl BuoyantCombatLevelRow {
    pub fn score_level(&self, score: u32) -> u32;               // leading watcherScore reached
}
// resources excel/aster.rs, ActivityTables::aster
impl AsterTables {
    pub fn camp_of_group(&self, group_id: u32) -> Option<u32>;  // its group or a battle group
    pub fn phase_open_day(&self, activity_id: u32, phase: u32) -> u32; // the stage of that chapter
    pub fn first_little_stage(&self) -> Option<u32>;        // the one stage no stage leads to
    pub fn next_little_stage(&self, stage_id: u32) -> u32;  // its first next stage, else 0
    pub fn is_last_little_stage(&self, stage_id: u32) -> bool;
    pub fn little_stage_watchers(&self, stage_id: u32) -> Vec<u32>; // its missions' watchers
    pub fn phase_watchers(&self, phase: u32) -> Vec<u32>;
    pub fn phase_of_watcher(&self, watcher_id: u32) -> u32;
    pub fn watchers(&self) -> Vec<u32>;                     // every mission's watcher
    pub fn activity_watchers(&self, activity_id: u32) -> Vec<u32>; // its stage rows' phases'
}
// world-play gallery/buoyant_combat.rs, gallery/electrohercules.rs
pub fn set_level(world: &mut World, gallery: Entity, level: u32) -> Result<(), Retcode>;
pub fn init_detail(world: &mut World, gallery: Entity, stage: u32, level: u32, difficulty: u32)
    -> Result<(), Retcode>;
// world-play gallery/mod.rs
pub fn discard_prepared(world: &mut World, gallery: Entity);   // a gallery still in `Init` only
// SettleDetail::BuoyantCombat(BuoyantCombatGallerySettleInfo), ::Electrohercules(ElectroherculesSettle)
// feature-activity
pub fn buoyant_combat::gallery_settled(world, player, &BuoyantCombatGallerySettleInfo, world_check);
pub fn electrohercules::gallery_settled(world, player, stage, level, finish_time, world_check);
pub fn aster::select_mid_difficulty(world, player, group: GroupId, difficulty: u32)
    -> Result<u32, Retcode>;                                   // the monster level to raise
pub fn aster::take_special_reward(world, player, schedule_id: u32) -> Result<(), Retcode>;
pub fn bartender::start_level(world, player, level_id: u32) -> Result<(u32, Vec<u32>), Retcode>;
pub fn bartender::cancel_level(world, player, level_id: u32) -> Result<(), Retcode>;
pub fn bartender::finish_level(world, player, level_id: u32) -> Result<(), Retcode>;
// player-core item: AsterCurrencyCheck and AsterCurrencySpend, installed by feature-activity
```

- Tests: the tables' lookups, the kinds' execs, settles, records and refusals, the gallery kinds'
  scores and settles, and the watcher leaves are unit tests. The requests' wiring, the group
  events and the camp notify's positions are in-game checks.
- Bartender (`bartender.rs`, `BARTENDER`): the material unlock, story module, level and develop
  module execs, the formula a mix makes and the order it meets. `BartenderGetFormulaReq` answers
  the formula without unlocking it; `BartenderCompleteOrderReq` unlocks it (the default fail
  formula moves no watcher) and echoes the order only for a quest's order. The start and every
  login unlock the `isDefaultUnlock` formulas (official `updateDefaultUnlockFormula`), and a sub
  quest's start (`QUEST_STATE_UNFINISHED`, not its finish) unlocks the formulas naming it in
  `unlockQuest`; each new one but the default fail formula moves the formula watcher. Both
  columns are official 3.4 server values the pack carries, read as optional; 1023 and 1024 have
  none (079 "Bartender formula unlocks"). A parent quest naming
  tasks rechecks the conds after finishing them, as official `updateAllConds`. The level runtime
  is kept in memory as official keeps it: `start_level` takes an unlocked level with a
  `BartenderLevelExcelConfigData` row, shuffles its orders and starts a timer of its
  `levelDuration`; inside a level `BartenderCompleteOrderReq` matches the offered orders (each
  once, all the level's) and an order's first delivery adds its `score`, the last one settling
  the level. A settle by the timer, `finish_level` or `CLOSE_BARTENDER_CONTENT` marks the level
  finished with the best score, sends `BartenderLevelProgressNotify` (base 148) and the info,
  reports `BARTENDER_CHALLENGE_MODULE_LEVEL_SCORE` and rechecks the conds; a login drops the
  level, and so does a settle whose record lost the level. `CLOSE_BARTENDER_CONTENT` is the
  kind's own exec, as official: the content closed with no info, a running level settled, then
  the info, so the client hears the progress, the info and the info again. `cancel_level` and
  `finish_level` take the handlers' checks first, as `start_level` does: no opening bartender
  is `ACTIVITY_CLOSE` (860), a closed content `FAIL`. `BartenderStartLevelReq`,
  `BartenderCancelLevelReq` and `BartenderFinishLevelReq` have no command id in either schema,
  so no handler calls the three functions yet. The room's scene lock is part 7. Not built: the
  stat logs (no stat log sink).
- Buoyant combat: world-play's gallery keeps the row's kill scores and levels; the seam prepares
  the gallery, sets the request's level, then starts it. Every stop settles (official `onStop`);
  the owner's activity reports the reach score watcher, then keeps the day's best and sends
  `BuoyantCombatSettleNotify` when its checks pass. A new best whose score level (the level row's
  leading `watcherScore` entries reached) rises raises `BUOYANT_COMBAT_REACH_NEW_SCORE_LEVEL`
  with the old and new levels. A start refused after the prepare takes the prepared gallery away
  again. The start sets the control group's revise level to the level's first param (official
  `Group::setReviseLevel` on the loaded group); world-group's monster level reads it at each
  creation, so the monsters created after the start take it.
- Electrohercules battle: the seam's difficulty pick also writes the level into the prepared
  gallery; only a Lua success settles, its time rounded up to the second. The owner's activity
  reports the finish level watcher, keeps each level's fastest finish and sends
  `ElectroherculesBattleSettleNotify`. A prepared gallery Lua never starts keeps refusing a new
  pick of that gallery, as official `SceneGalleryComp::initGallery` refuses any existing gallery
  whatever its stage.
- Aster (`aster.rs`, `ASTER`): `OPEN_ASTER_PHASE` and `CLOSE_ASTER_CONTENT`, the detail, the
  mid NPC's talk (`CONST_VALUE_ASTER_MIDDLE_NPC_TALK_ID`) laying out a random refresh's camps and
  loading their groups, `ASTER_MID_CAMP_REFRESHABLE`, a camp reward taken counting toward the
  collect count, and `SelectAsterMidDifficultyReq` (seam `aster.rs`: the own world, the schedule,
  the open mid, the gadget in the main scene, then `EVENT_SELECT_DIFFICULTY` on its group with
  the gadget's config id, the difficulty and its monster level; an entity that is no gadget
  answers 504, a gadget outside a group -1). A camp is valid while its refresh lists it unfinished
  (official `isAsterMidCampValid`), whatever the camps before it. The battle is held in memory
  until an energy charge seal of its camp ends; official raises that end on the scene's owner,
  so a guest's seal clears the owner's battle. The settle closes the content as
  `CLOSE_ASTER_CONTENT` does. The little phase takes its first stage when it opens; a stage
  starts on its open day, else a timer waits for that day plus up to five seconds, and finishes
  once each of its missions' watchers is taken, the next stage accepted unless it was the last.
  Each opened phase adds its missions' watchers (finished or taken ones skipped) and lists them
  before the row's; a login, unless the content is closed, adds them again and restarts an unstarted
  stage, the settle deletes them and the content close stops the stage timer. Credit (109) and token
  (110) live in the detail: a grant is refused with 860 while no Aster is open and past `u32` with
  874 or 875 (the token's check reads the credit, as official's does); a payment short of them is
  refused with 876 or 877. No Aster mission reward in the pack pays either (079 "Aster mission
  rewards"), so a GM grant is their only source. `take_special_reward` pays the preview row's reward
  once all its watchers are finished, then 878. `TakeAsterSpecialRewardReq` and
  `AsterMiscInfoNotify` have no command id in either schema: no handler calls the reward, and a
  credit or token change reaches the client with the next activity info. The ability groups are
  the base's ("Activity ability groups", FEA-369). Not built: the seal battle stat logs.
  `mid_reward_destroyed` (official
  `onGeneralRewardDestroy`) finishes a camp and says so; world-gadget's `GeneralRewardDestroyed`
  (official `GeneralRewardDestroyEvent`, every general reward destroy, on the scene owner) reaches
  it through the seam, which then broadcasts `AsterMidCampInfoNotify` at once, so both come before
  the gadget's `EVENT_ANY_GADGET_DIE` and `EVENT_GENERAL_REWARD_DIE` Lua, as official's synchronous
  event does. A refresh's camps finish and the mid NPC lays out the next. The activity index maps a
  mission's watcher only to the Aster rows with a stage row of its phase (`activity_watchers`);
  official's `isContainsWatcher` takes every mission, which the index's one activity per watcher
  cannot hold for two Aster rows.
- Sumo: not built. `SumoSwitchTeamReq` switches the team of a running sumo stage dungeon, which
  is entered only through `SumoSelectTeamAndEnterDungeonReq` after `SumoSaveTeamReq`. Neither
  the 7.2 client nor the base schema carries a command for those two, so no stage can be entered
  and the request stays in `stubs.rs`.
- [11-30-2026] The requests without a 7.2 command id are built on the base schema, on q369's
  assumed answer; the electrohercules gallery stays prepared, not started, per q375 and q376.

### Stubbed requests, part 5 (agent, FEA-285, build-first sprint)

Read against official 3.4 `EffigyChallengeActivity`, `EffigyChallengeV2Activity`,
`FleurFairActivity` with its `ActivityHandler` requests, `LanternRiteActivity` and
`BlessingActivity`, with the 3.4 handler list searched for `AkaFesRhythmFinishPlayReq`. None of
these requests has a 7.2 command id; each is built on the base schema (q369, assumed) and its
check stays blocked on client recovery.

```rust
// resources excel/fleur_fair.rs, ActivityTables::{music_game_basics, music_infos}
pub struct MusicGameBasicRow { pub id: u32, pub music_id: u32, pub music_level: u32,
    pub score_level_list: Vec<u32> }
pub struct MusicInfoRow { pub music_id: u32, pub level_id: Vec<u32> }
// feature-activity fleur_fair.rs, for the seam
pub fn replay_point(world: &World, player: Entity, minigame_id: u32)
    -> Result<(GroupId, ConfigId), Retcode>;
// feature-activity group_bundle.rs
pub struct ShowGroupBundleMark { pub uid: Uid, pub bundle_id: u32, pub shown: bool } // intent
// GroupBundleReads gains hint_pos: fn(&World, u32) -> Option<Vec3>,
//                         player_pos: fn(&World, Entity) -> Option<Vec3>
// world-scene: TransferReason::Gallery (ENTER_REASON_GALLERY, 67)
```

- Tests: each request's checks, records and rewards are unit tests; the seam's two requests and
  every reply's wiring are in-game checks.
- Effigy (`effigy.rs`): `SelectEffigyChallengeConditionReq` in the player's own big world tells
  the world `EffigyChallengeInfoNotify` with the picks' score (official answers no other field);
  `TakeEffigyFirstPassRewardReq` pays the challenge row's `firstPassRewardId` once (reason
  `EFFIGY_FIRST_PASS_REWARD`, limit `ACTIVITY_EFFIGY_REWARD`, 91) after a day best above 0, saved
  as `EffigyDetailBin.first_pass_taken`; a second answers `EFFIGY_FIRST_PASS_REWARD_HAS_TAKEN`.
- Effigy V2 (`effigy_v2.rs`): `EffigyChallengeV2ChooseSkillReq` keeps an open level's skill from
  its `challengeSkillIdList` as its last (`EffigyV2DetailBin.last_skills`) and resends the info.
- Fleur fair: `FleurFairMusicGameSettleReq` keeps the level's best score and best combo (official
  takes the larger of the best score and the combo), unlocks the next level once the first score
  level is reached, reports `FLEUR_FAIR_MUSIC_GAME_REACH_SCORE` and resends the info; opening a
  music minigame unlocks its first level (`FleurFairDetailBin.musics`), and a login gives an open
  music minigame without records the ones its open would (saves from before this part). The
  game seam answers
  `FleurFairMusicGameStartReq` (`ANY_GALLERY_STARTED` while a gallery of the scene runs) and
  `FleurFairReplayMiniGameReq` (an open balloon or fall minigame; only the scene's owner jumps to
  its gallery's revive point, reason `GALLERY`); both keep their stubs for builds without
  world-play.
- Lantern Rite (`lantern_rite.rs`): `LanternRiteStartFireworksReformReq` has no base command id,
  so no reform starts; `LanternRiteDoFireworksReformReq` answers official's check on the reset
  reform: `LANTERN_RITE_FIREWORKS_REFORM_SKILL_LOCK` for stage 0 and challenge 0, else
  `LANTERN_RITE_FIREWORKS_REFORM_PARAM_ERROR`. Salvage marks (official
  `updateSalveBundleTrackingMark`): an opened stage marks its nearest held, unfinished land and
  sea bundles by plane distance from the player, a finished bundle moves its type's mark, a
  finished stage hides them all (`clearSalvageBundleMark`), and `UpdateSalvageBundleMarkReq`
  moves a land or sea mark (any other type answers -1). The marks are saved as
  `LanternRiteDetailBin.tracking_bundles`; 069's `set_mark_shown` shows them through the seam.
  As official `getMainWorldScene` and `getPlayerLocation`, they measure from the player in a big
  world scene, else from the owner's saved place in the main world scene (a login before any
  scene, a dungeon), else from the origin. Nothing else moves a mark: official has no login
  refresh, and an edited window of the same schedule keeps the record and its saved marks; only
  a new schedule id starts afresh, its stage opening marking from where the player is (12-06).
  The `CLOSE_LANTERN_RITE_CONTENT` exec closes the content once
  (`LanternRiteDetailBin.is_content_closed`, shown in the detail): each held salvage bundle is
  unregistered by force and the info resent. After it the reform answers
  `LANTERN_RITE_FIREWORKS_CONTENT_CLOSED` (10101) with no echo, the mark request answers
  `ACTIVITY_CLOSE` with its echo and moves nothing, and a finished bundle is ignored. Official's
  vehicle recycle at the close is not built.
- Blessing (`blessing.rs`): official fills received pictures only through
  `BlessingGiveFriendPicReq`, which has no base command id, so `BlessingAcceptGivePicReq` finds
  none and answers -1, echoing the sender and index.
- Not built: Sea Lamp's three requests and `AkaFesRhythmFinishPlayReq`, which official 3.4
  handles nowhere (no handler, no activity logic) and no reference builds; their rows stay in
  `stubs.rs`. `SumoSwitchTeamReq` stays as part 4 says. Official `openMinigame` adding the
  minigame row's `watcherIdList` is not built (FEA-279).

### Stubbed kinds, part 7 (agent, FEA-285, build-first sprint)

The world hooks parts 1, 2 and 4 left out, read against official 3.4 `EchoShellComp`,
`EchoShellActivity::onChestOpenEvent` and `onFinishDungeonEvent`,
`GravenInnocenceActivity::updatePhotoBundleTrackingMark` and `invaildGravenPhotoBundleMark`,
`PlayerGroupLinkComp::broadcastActiveGroupLuaEvent`, `BartenderActivity::unlockRoomSceneOnStart`
and `lockRoomSceneWhenContentClosed`, `PlayerSceneComp::lockPlayerRoomScene` and
`unlockPlayerRoomScene`, and `PlayerRoomScene::onTimer`.

```rust
// resources excel/echo_shell.rs
pub enum EchoShellType { SpecialEcho = 1, NormalImage = 2, SpecialImage = 3,
    NormalInteract = 4, NormalEcho = 0 }                  // a row without one is NormalEcho
pub struct EchoShellRow { .., pub echo_shell_type: EchoShellType, pub reminder_list: Vec<u32> }
// world-gadget echo_shell.rs
#[derive(Component)] pub struct EchoShell { pub voice_id: u32 }  // the script's first argument
pub enum ShellAct { Picked, Played { shell_type: u32, reminder: u32 } }
// InteractKind::EchoShell (INTERACT_TYPE_ECHO_SHELL), InteractEffect::EchoShell(ShellAct)
// feature-activity echo_shell.rs
pub struct ShellInteract { pub shell_type: EchoShellType, pub reminder: u32 }
pub fn check_shell_interact(world: &World, player: Entity) -> Result<(), Retcode>;
pub fn interact_shell(world: &mut World, player: Entity, shell_id: u32,
    dungeon: Option<DungeonId>) -> Result<ShellInteract, Retcode>;
// resources excel/graven_innocence.rs, excel/bartender.rs
pub struct GravenInnocenceRow { pub activity_id: u32, pub photo_succ_reminder_id: u32,
    pub photo_fail_reminder_id: u32, pub photo_group_var_name: String }
pub struct GravenInnocencePhotoObjectRow { pub id: u32, pub group_bundle_id: u32 }
pub struct BartenderBasicRow { .., pub scene_id: u32 }
// feature-activity group_bundle.rs, graven_innocence.rs, bartender.rs
pub struct ActivateGroupBundle { pub uid: Uid, pub bundle_id: u32, pub activated: bool }
// GroupBundleReads gains hint_group_var: fn(&World, Entity, u32, &str) -> Option<i64>
pub struct RefreshPhotoGroups { pub uid: Uid, pub bundle_id: u32 }
pub fn invalid_photo_bundle(world: &mut World, player: Entity, bundle_id: u32);
pub struct LockRoomScene { pub uid: Uid, pub scene_id: SceneId, pub locked: bool }
// world-scene room_lock.rs; OwnedScene gains room_locked (save field 8)
pub fn set_room_locked(world: &mut World, player: Entity, scene_id: SceneId, locked: bool)
    -> bool;
// TransferReason::ForceQuitScene (ENTER_REASON_FORCE_QUIT_SCENE, 71)
```

- Tests: the row reads, the gadget's shell id, its owner check and both acts, the activity's
  interact, the photo marks, the bartender's lock requests and the room lock and its expulsion
  are unit tests; the seam's routing is an in-game check.
- Echo shell gadget: an `EchoShell` gadget (excel type 56) without an interact row carries
  `EchoShell` with the script's first argument (official `modifyGadgetParamByArgs`, 0 without
  one) and shows it as `SceneGadgetInfo.shell_info`. `GadgetInteractReq` on it answers
  `INTERACT_TYPE_ECHO_SHELL`: past the interactable check (802), a guest is refused with -1
  (official: only the scene's owner), then the seam asks the activity on both ops (no opening
  echo shell is 860). On a Finish a gadget outside a group is -1, then `interact_shell`: no
  shell row is -1, no opening echo shell 860, a shell of any type but `NORMAL_INTERACT` is taken
  (`take_shell`, official `addVoice`, counted in the player's summer time dungeon). A
  `NORMAL_ECHO` shell then dies out of its group (`ANY_GADGET_DIE`, dead, `VISION_DIE`); any
  other type raises `EVENT_ECHO_SHELL_INTERACT` on its group with the gadget's config id, the
  type, the row's first reminder (0 without one) and the player's uid, and stays. Official
  raises one more group event after a `NORMAL_ECHO` death whose type the 3.4 binary does not
  name; it is not raised until that type is recovered.
- Chests and passes: world-gadget's `ChestOpened` reaches the world owner's `on_chest_opened`
  with the opener's current dungeon (official `ChestOpenEvent` to the scene's own player, its
  `dungeon_id` from the chest's dungeon scene; a chest outside a dungeon counts nothing), and a
  won `DungeonSettled` reaches each settled player's `on_dungeon_finished` (official
  `FinishDungeonEvent` of a win).
- Photo tracking marks: opening a photo stage marks its bundles once the cond's queued
  registers have run (`MarkPhotoStage`, as lantern rite's salvage marks), a kept photo marks
  again, and `InvaildGravenPhotoBundleMark` marks for the scene's own player with that bundle
  invalid (its smallest object's stage). The stage's bundles are its objects' nonzero
  `groupBundleID`s in id order. A held bundle unregisters when the stage holds its
  `objectLimitNum` photos, or when every object of the bundle is kept. Otherwise its hint group
  is found in the player's own main world scene, loaded there when it is not (official
  `Scene::findGroup`): a bundle without one, or whose group is not found, is left alone; a group
  lacking the `photoGroupVarName` variable reads 0. The first
  bundle neither cleared (the variable nonzero, or the invalid one) nor following a target is
  the target; every later one, and a cleared one in the player's own world, has its mark hidden
  and is deactivated. With no target the first held bundle left is the target and
  `EVENT_GRAVEN_PHOTO_REFRESH_GROUP` (3001) is raised with the player's uid on each of its groups
  active in its scene. The target's mark shows and it activates. A guest's hint groups are not
  in this world, so they read as not found. `GravenInnocencePhotoReminderNotify` has no
  command id in either schema, so the success and fail reminders are not sent.
  `photoGroupVarName` is an official 3.4 server column the pack lacks (079 "Group link bundle
  server fields").
- Bartender room lock: the kind's start unlocks the basic row's `sceneId`, and
  `CLOSE_BARTENDER_CONTENT` locks it after the level settles, before the info. The seam runs
  world-scene's `set_room_locked` on the player's own world from wherever it stands, as
  official `getMyPlayerWorld` does. It refuses (official -1, logged) the main scene, a scene
  that is not a room, a scene never entered (official has no scene object for it) and a second
  lock; a refusal leaves the save untouched. A guest in another's world keeps the lock with its
  presence (`PendingRoomLocks`, saved), and it lands, with the same refusals, on the next second
  the player holds its own world. The flag is saved with the scene. Every second a locked room
  holding its owner, not in a transfer, sends the owner to the main scene at its last valid
  place there, else the scene's born point (official `getPlayerLocation`, then `jumpToScene`
  with `ENTER_REASON_FORCE_QUIT_SCENE`). Official's
  guest branch (`backMyWorld`) is not built: the bar's room 1068 is a single player scene, so no
  guest stands in it. `sceneId` is an official 3.4 server column the pack lacks (079 "Bartender
  formula unlocks").
- Not built: the stat logs (log output), the climate meter half (part 1), the photo reminders
  (no command id) and official base activity's skipped suite refresh in a locked room.

### Salesman MP kind (`salesman_mp.rs`, agent, FEA-285 and QST-181, build-first sprint)

Read against official 3.4 `SalesmanMpActivity` (`toClient`, `onLogin`, `onStart`, `onRefresh`,
`checkCondIsMeet`, `recordSalesmanTalkOnTalkFinish`, `deliverItemToSalesman`,
`takeSpecialReward`, `getDayIndexByCurrentTime`, `refreshDayIndexByCurrentTime`,
`updateNormalReward`, `randNewNormalReward`, `getOwnerCurRewardId`, `getCurRewardId`,
`tryUpdateStatus`), `ActivityHandler`'s `onSalesmanDeliverItemReq`,
`onSalesmanTakeSpecialRewardReq` and `onGetAuthSalesmanInfoReq`,
`PlayerActivityComp::onCompleteTalkEvent`, `ActivitySalesmanExcelConfigMgr::findDailyConfig`
and `PlayerWatcherComp::triggerDeliverItemToSalesman`. The 7.2 client sends the three requests
on 4540, 9914 and 7738 (009, 12-01 third pass); all three leave `stubs.rs`. Activity 5012
(`NEW_ACTIVITY_SALESMAN_MP`) is the one 7.2 kind row; `SalesmanTakeRewardReq` keeps its
official empty answer.

```rust
// excel/salesman.rs (resources), in ActivityTables::salesman
pub struct SalesmanRow { pub schedule_id: u32, pub daily_config_id_list: Vec<u32>,
    pub normal_reward_id_list: Vec<u32>, pub special_reward: SalesmanSpecialReward } // by schedule
pub struct SalesmanSpecialReward { pub id: u32, pub obtain_method: SalesmanObtainMethod,
    pub obtain_param: String, pub preview_id: u32, pub reward_type: SalesmanRewardType }
pub enum SalesmanObtainMethod { DayProbability /* default */, DayAccumulation }
pub enum SalesmanRewardType { Reward /* default */, Material, Drop }
pub struct SalesmanDailyRow { pub daily_config_id: u32, pub cost_item_list: Vec<ItemCount> }
impl SalesmanTables {
    /// Official `findDailyConfig`: the `day_index`th (from 1) daily id of the schedule's row.
    pub fn daily(&self, schedule_id: u32, day_index: u32) -> Option<&SalesmanDailyRow>;
}
impl SalesmanSpecialReward {
    /// Official `strToNum` of `obtain_param`: the delivered days the reward needs.
    pub fn day_count(&self) -> Option<u32>;
}

// salesman_mp.rs (feature-activity)
pub(crate) const KIND: ActivityKind; // on_start, on_login, on_daily_refresh, cond, detail
fn pick_normal_reward(listed: &[u32], drawn: &[u32], below: &mut dyn FnMut(u32) -> u32)
    -> Option<u32>;                    // official randNewNormalReward
pub fn deliver_item(world: &mut World, player: Entity, schedule_id: u32) -> Result<(), Retcode>;
pub fn take_special_reward(world: &mut World, player: Entity, schedule_id: u32)
    -> Result<(), Retcode>;
pub fn auth_reward(world: &mut World, player: Entity, schedule_id: u32) -> Result<u32, Retcode>;
pub(crate) fn on_talk_finished(world: &mut World, event: &TalkFinished);
```

- State: `SalesmanMpDetailBin`, official `SalesmanMpScheduleBin` (status, day index, last
  delivered day, the special reward flag, the drawn normal rewards, the obtained normal, special
  material, special reward and special drop lists, finished talks, the delivered days); the
  deliver count is the delivered days' length, as official `fromScheduleBin`.
- Day: the schedule's reset days from its begin, from 1, and 0 past the row's daily ids
  (`getDayIndexByCurrentTime`). On start, login and the daily refresh a later day sets status
  `UNSTARTED`, puts the opening animation back to pending and draws one more normal reward, at
  random among the row's not yet drawn (`randNewNormalReward`; none left draws nothing). The
  daily refresh then rechecks the conds and sends the info, as official `onRefresh`. Official
  `beforeGetActivityInfoReq` is empty for this kind, so `GetActivityInfoReq` refreshes nothing.
- Requests: the schedule's activity must be a salesman MP record the player holds (else
  `NOT_FOUND_CONFIG`) and opening (else `ACTIVITY_CLOSE`); the reply echoes the schedule always.
  - Deliver: day 0 is `ACTIVITY_CLOSE`, a day already delivered `SALESMAN_ALREADY_DELIVERED`,
    as many deliveries as days `FAIL`; the owner's current reward (below; 0 is `FAIL`), the
    day's daily row (none is `NOT_FOUND_CONFIG`), the cost check and the reward's grant check,
    in that order; then the cost is paid, the reward granted (the kind's item limit), the day
    added to the delivered days, status `DELIVERED`, the reward kept as obtained, the info sent,
    the conds rechecked and `DELIVER_ITEM_TO_SALESMAN` adds 1 (a player-watcher leaf).
  - Special reward: no row answers 0 with nothing done (official); day 0 is `ACTIVITY_CLOSE`;
    more deliveries than days, an obtain method other than day accumulation, an unreadable
    param, fewer deliveries than it, the flag already set, and a guest whose world owner lacks
    the opening activity all answer `FAIL`. Official swaps the reward types: `Material` grants
    the id as a reward id, `Reward` adds one item of the id, `Drop` rolls the drop at the
    player's level, each checked first and kept in its obtained list; the flag is set and the
    info sent. The drop's check is player-core's `check_drop_loose` (official
    `checkFrontLooseGrantDropItems`, every item it could give), so a full store refuses before
    the roll counts against the drop's limits.
  - Auth info: the current reward (`day_reward_id`) of the world owner's opening record of the
    activity, else the player's own; a guest whose world owner is not in the world is `FAIL`.
    Either way the player's own status goes from `UNSTARTED` to `STARTED` with its info and
    conds (`tryUpdateStatus`).
- Conds (the kind hook): `SALESMAN_CAN_DELIVER` while the last delivered day is below today,
  `SALESMAN_CAN_GET_REWARD` while fewer normal rewards were obtained than deliveries,
  `FINISH_TALK` and `NOT_FINISH_TALK` on the record's finished talks (an empty param holds
  nothing). A finished talk is kept by every opening salesman MP record, at most 100, and
  rechecks its conds. As official `start`, the start checks the conds before `onStart` draws
  the first day, so they hold from the next check (a login, a refresh, a request).
- Detail: status, day index, deliver count, the last drawn normal reward as `day_reward_id`, the
  special reward's preview id, its day count as `cond_day_count`, the flag, and
  `is_today_has_delivered` while the last delivered day is today. No row, an unreadable param or
  no drawn reward leaves the detail out (official `toClient` fails).
- 7.2: the client's detail maps only the reward map, `day_index` and `status` (protocol);
  the deliver count, day reward, preview, day count and both flags it reads (009, 12-01 third
  pass) are not mapped, so the page sees them unset until the protocol maps them.
- Tests (unit): the table reads and `daily`, `day_count`; the day draw (`pick_normal_reward`),
  the day refresh, every refusal of the three requests in official order, a delivery's pay,
  grant, state and watcher, the special reward per type, the auth reward from the owner and the
  player, the conds and the talk record. In-game (FEA-285, QST-181): the page's delivery, the
  special reward after five days, the auth reward as a guest, the battle pass mission.
- Not built: the stat logs (log output) and official `logGetActivityReward`.

### Trial avatar activity (`trial_avatar.rs`, agent, FEA-362)

Read against official 3.4 `TrialAvatarActivity` (`toClient`, `onStart`, `receiveFirstPassReward`,
`onTrialDungeonSucceed`, `isTrialAvatarActivityDungeon`), `ActivityHandler`'s
`onEnterTrialAvatarActivityDungeonReq` (its settle callback) and
`onReceivedTrialAvatarActivityRewardReq`, `PlayerTrialAvatarComp`'s `initEnterSceneAvatar` and
`onLeaveScene`, and `TrialAvatarActivityExcelConfigMgr`'s `rewriteTrialConfig` and
`rewriteTrialAvatarConfig`. 7.2 maps both requests (`EnterTrialAvatarActivityDungeonReq` 20741,
`ReceivedTrialAvatarActivityRewardReq` 20742) and their replies; both rows leave `stubs.rs`.

```rust
// excel/trial_avatar_activity.rs (resources), in ActivityTables::trial_avatar
pub struct TrialAvatarActivityRow { pub schedule_id: u32, pub avatar_index_id_list: Vec<u32>,
    pub reward_id_list: Vec<RewardId> }            // keyed by schedule; PascalCase keys in 7.2
pub struct TrialAvatarActivityDataRow { pub trial_avatar_index_id: u32, pub dungeon_id: DungeonId,
    pub trial_avatar_id: u32, pub battle_avatars_list: String } // keyed by index
impl TrialAvatarActivityTables {
    /// Official `schedule_trial_reward_map`: the reward at the index's first nonzero place.
    pub fn reward(&self, schedule_id: u32, index: u32) -> Option<RewardId>;
    /// Official `dungeon_to_trial_map`.
    pub fn index_of_dungeon(&self, dungeon: DungeonId) -> Option<u32>;
}
impl TrialAvatarActivityDataRow {
    /// `"1022,1123"`: `TrialAvatarExcelConfigData` ids; `None` when one does not parse.
    pub fn battle_avatars(&self) -> Option<Vec<u32>>;
}

// trial_avatar.rs (feature-activity)
pub(crate) const KIND: ActivityKind; // detail
pub fn start_trial_avatar(world: &World, player: Entity, owner: Uid, activity: ActivityId,
    index: u32) -> Result<DungeonStart, Retcode>;
pub fn first_pass(world: &mut World, player: Entity, dungeon: DungeonId)
    -> Option<TrialAvatarFirstPassDungeonNotify>;
pub fn receive_reward(world: &mut World, player: Entity, owner: Uid, index: u32)
    -> Result<ActivityId, Retcode>;
/// The lent team of the dungeon: the row's battle trial ids, its `trial_avatar_id` leading.
pub fn lent_trials(data: &ResourcePack, index: u32) -> Option<Vec<TrialId>>;

// dungeon_context.rs
ActivityDungeon::TrialAvatar { index: u32 }

// save.proto: `ActivityRecordBin.detail` of a trial avatar activity
message TrialAvatarDetailBin { repeated uint32 passed = 1; repeated uint32 received = 2; }
```

- The index map (official `receive_reward_map_`, filled at `onStart`) is the schedule row's
  nonzero `AvatarIndexIdList` entries; the record keeps only the passed and received indexes.
- The detail (official `toClient`): each nonzero index of the schedule row in row order, with the
  `RewardIdList` entry at the same place (none past its end), `passed_dungeon` and
  `received_reward` from the record. 7.2 numbers neither bool, nor the post-3.4
  `is_can_take_reward`, so the 7.2 wire carries only the index and the reward (PRO-308).
- `start_trial_avatar`, official order: no opening record of `activity` is `ACTIVITY_CLOSE`; a
  player who is not `owner` is `NOT_IN_SELF_SCENE`; an activity of another type (official's
  schedule reward map holds trial schedules only), a schedule with no reward row for the index,
  an index with no data row or with a battle list that does not parse is `FAIL`. So is a lent
  trial whose avatar another trial, such as a quest's, holds (player-core `taken_by_another`):
  official `addTrialAvatar` refuses it and the scene entry fails. The start is the data row's dungeon, no
  revise level. Official also refuses in scene 0, which a player in a world never is.
- `first_pass`, official's settle callback: `None` without an opening `TRIAL_AVATAR` record; else
  a notify, its index set only when the dungeon (a `DUNGEON_ACTIVITY` row of play type
  `DUNGEON_PLAY_TYPE_TRIAL_AVATAR`) maps to an index of the schedule not yet passed, which is
  then recorded as passed. Official never resends the info here; the settle notify carries it.
- `receive_reward`, official order: not `owner` is `NOT_IN_SELF_SCENE`; no opening
  `TRIAL_AVATAR` record is `ACTIVITY_CLOSE`; an index outside the map, not passed or already
  received is `FAIL`, as is one with no reward; the grant check's refusal is its retcode; else
  the reward is granted (`TRIAL_AVATAR_ACTIVITY_FIRST_PASS_REWARD`), the index recorded as
  received and the activity id returned for the reply, which echoes the index only on success.
- Game seam (`seam/activity_dungeon.rs`, `seam/trial_avatar.rs`): the enter request calls
  `start_trial_avatar` with `WorldState.owner`, then `enter_activity_dungeon` at
  `enter_point_id`, answering `activity_id` and `trial_avatar_index_id` whatever the retcode. On
  joining a scene whose context is `TrialAvatar` (after 057's `specified::enter_scene`), official
  `initEnterSceneAvatar`: each trial id is this activity's own lent trial of the id when held
  (official `getOrCreateTrialAvatar`), else lent through player-core's `trial::grant` with the new
  `TrialGrant::TrialAvatarActivity` (reason 2, never saved) and `GrantMode::Force`, then
  `set_entry_team`; one that cannot be lent takes the others back, leaves the player's team and
  drops the scene's `TrialAvatar` context, so the win marks no first pass (official
  `resetDungeonAndRecallTrialAvatars`). After the entry, a dungeon that is no trial dungeon
  (`is_trial_dungeon`) answers `FAIL` and drops the context too, official's check after
  `enterDungeon`; the 7.2 rows all name trial dungeons. Switching to a lent trial in the dungeon
  leaves the preset's `last_current` alone (official's temp set holds quest trials only), so the
  recall gives the lead from before the entry back (057, 11-27). `lent_trials` moves the row's
  `trialAvatarId` to the front, so
  the lead is official's appearing avatar. Leaving the scene takes every reason 2 trial avatar back and drops
  the scene team (official `onLeaveScene`'s `recallTrialAvatars`). A won dungeon with the context
  puts `first_pass` for its creator into `DungeonSettleNotify.trial_avatar_first_pass_dungeon_notify`
  (7.2 963). The reward request (`seam/trial_avatar.rs`) calls `receive_reward` with the owner;
  it is registered with feature-activity alone, no dungeon plugin needed. The settle keys the
  index on the dungeon (official `dungeon_to_trial_map`), not on the context's index: the 7.2
  rows give each index its own dungeon, so both agree.
- `TrialAvatarInDungeonIndexNotify` (7.2 27918), official `PlayerTrialAvatarComp::onLogin`: a
  login burst hook of the game seam (`seam/trial_avatar.rs`, rank 3200, the component's
  construction index; L28-3: a login hook's send lands before `PlayerDataNotify` on a relog and
  is dropped on a fresh login) sends it to a player whose current scene
  still holds the `TrialAvatar` context, with that context's index. Only a relogin to a held
  player can stand in such a scene (a fresh login has no scene yet); the entry that follows
  resumes outside the dungeon, as 041's `Resume` does. Official sends it nowhere else, so a plain
  dungeon entry sends none. Neither the 7.2 nor the 7.0 client handles the notify (009 11-28).
  Test: the login sends the index inside the trial scene and nothing elsewhere.
- Not built: the 100% revive of a trial avatar in the dungeon (`tryReviveTrialAvatars`); the data
  rows' own `triggerConfig` watchers, which no 7.2 activity lists; the post-3.4 training steps.
  The trial loadouts follow 056's reduced build (`079#trial-avatar-loadouts`); schedules are the
  operator's calendar (`079#activity-schedules-and-conditions`).
- Tests (`trial_avatar.rs`): `the_detail_lists_each_index_with_its_reward_and_state`,
  `a_start_needs_the_opening_activity_the_owners_world_and_a_known_index`,
  `a_won_dungeon_marks_its_index_passed_once`, `a_dungeon_of_no_index_or_a_closed_activity_marks_nothing`,
  `a_passed_index_pays_its_reward_once`, `a_wrong_or_unpassed_index_is_refused`,
  `the_lent_team_leads_with_the_rows_trial_avatar`,
  `a_start_refuses_an_index_whose_lent_team_cannot_be_read`,
  `a_start_refuses_an_opening_activity_of_another_type`; resources
  `the_trial_avatar_tables_map_rewards_and_dungeons_to_indexes`,
  `a_trial_row_reads_its_dungeon_and_battle_avatars`,
  `the_real_pack_trial_avatar_activity_rows_match_the_7_2_data`; player-core `a_trial_avatar_activity_grant_is_reason_2_and_never_saved`,
  `a_saved_trial_avatar_activity_grant_is_dropped_on_load`,
  `an_avatar_another_trial_holds_is_taken_but_the_same_lending_is_not`,
  `leading_with_a_dungeon_lent_trial_keeps_the_preset_lead_for_the_recall`; game
  (`seam/trial_avatar.rs`) `the_entry_lends_the_index_team_and_the_recall_gives_the_players_team_back`,
  `a_won_trial_dungeon_marks_its_index_for_its_creator_and_a_lost_one_nothing`,
  `a_quest_trial_of_a_lent_avatar_refuses_the_start`,
  `a_failed_lend_drops_the_trial_context_so_a_win_marks_nothing`,
  `an_entered_dungeon_that_is_no_trial_dungeon_loses_the_trial_context`. The client side of the
  lending, recall and settle are in-game checks (FEA-362).

### Card game festival detail (`gcg_festival.rs`, agent, GCG-106)

Official 3.4 has no Heated Battle Mode, so the block follows the 7.2 client (074 "Heated Battle
Mode", client recovery). The `GCG_FESTIVAL` kind (7.2 client code 3404) fills
`ActivityInfo.gcg_festival_info` (7.2 1632, `GCGFestivalDetailInfo`):
`is_gcg_festival_mode_open` (14) is true while the record's schedule names an
`ActivityGCGFestivalExcelConfigData` row (keyed by schedule id, as the 7.2 client looks it up)
and the schedule's day index (`schedule_day_index`, reset days from 1) has reached the row's
`openDay` (agent, as the other kinds' `openDay`), and the row's mode is built
(`GcgFestivalMode::is_built`; agent pick, official opens every mode). The 7.2
page shows its match buttons only while it is true. `open_mode_schedule(world, player)` gives
that schedule to the game seam (`seam/gcg_festival.rs`), which hands it to feature-gcg's
festival match check as `GcgFestivalReads`. Every 7.2 row opens on day 1, so no timer resends the
record at the open day (agent); `closeDay` is not read.

The `GCG_AUTO_BATTLE_CARD` kind (activity 5230, 7.2 client code 5201, Automatic Artistry; agent,
GCG-65) lives beside it as `gcg_festival::AUTO_BATTLE_CARD_KIND`. Its detail selects
`ActivityInfo.gcg_auto_battle_card_detail_info` (7.2 1700, `GCGAutoBattleCardDetailInfo`):
`is_mode_open` (7.2 1) is true while the record's schedule opens its mode, by the same rule as
`is_gcg_festival_mode_open` (the 7.2 page's open check reads both flags alike). The message's
other 7.2 fields (a list at 6, three messages at 9, 10 and 13) are not mapped and stay client
recovery. The block goes out on every record of the kind, open day or not, as the PvE kinds'
do. Its watchers are the row's 1523001 to 1523003, registered by the base and stepped by
feature-gcg from an Automatic Artistry duel's settle (074 "Heated Battle Mode",
`watchers::report_settle`). Test: `automatic_artistry_s_mode_stays_closed_until_its_open_day`.

### Card game PvE detail (`gcg_pve.rs`, agent, GCG-103)

Official 3.4 has no card game PvE activity, so the block follows the 7.2 client (074 "PvE
activity", client recovery) and 074's design. The `GCG_PVE` kind (7.2 client code 3705) fills
`ActivityInfo.gcg_pve_info` (7.2 1744, `GCGPVEDetailInfo`): `level_data_list` (5) holds one
`GCGPVELevelDataInfo` per won challenge of the record's schedule, `level_id` (8) the challenge
id, `game_id` (11) the game of the best win, `max_score` (10) its total and `affix_list` (14) the
start's affix slots as sent, 0 for an empty slot. The bests live in feature-gcg (074 "Save"), so
the kind reads them through a seam resource, as `WinterCampReads` does:

```rust
// gcg_pve.rs; the game seam (seam/gcg_pve.rs) installs it from feature-gcg's `pve::level_data`
pub struct GcgPveReads {
    pub level_data: fn(&World, Entity, ActivityScheduleId) -> Vec<GCGPVELevelDataInfo>,
}
pub fn best_kept(world: &mut World, player: Entity); // resends the opening GCG_PVE record
```

- The block is always sent, with no level without a best or without the seam; a challenge of another
  schedule, or without a row, is left out (agent: each challenge belongs to one schedule).
- A win that keeps a new best calls feature-gcg's `GcgPveHooks::best_kept` from the settle,
  which the seam fills with `best_kept`, so the opening record's `ActivityInfoNotify` goes out
  before the settle's `GCGSettleNotify`, as official 3.4 sends its state notifies (a level
  challenge's `notifyChallengeFinish`) before the settle notify. The settle page labels its rows
  from that entry, so a record's page is labelled by the record itself. A relog reads the saved
  bests.
- `is_gcg_pve_mode_open` (3) is sent true (agent): the 7.2 activity page (0x150484AC0) reads it
  through 0x1517A1450 (true when the block is present and the flag is false) and passes that to
  0x1519D4CC0, whose native body ignores its argument; only a hotfix path would read it. True
  keeps the value the client derived before the block was sent, and 3.4's PvE switch
  (`isGCGPveClosed`) is open by default. What the flag gates is not recovered; a live trace of
  that method's patched body would tell.
- Tests: `the_detail_lists_the_bests_the_seam_reads_for_the_record_s_schedule`,
  `without_the_seam_the_detail_is_sent_open_with_no_level`,
  `a_kept_best_resends_the_opening_record_and_nothing_without_one`; feature-gcg
  `the_level_data_lists_each_best_of_the_schedule_with_its_game_and_affixes`,
  `only_a_win_that_keeps_a_new_best_resends_the_detail` and
  `a_new_record_s_detail_reaches_the_client_before_its_settle`. The page itself is an in-game
  check (GCG-103).

### Gear (`gear.rs`, agent, FEA-286)

Official 3.4 `GearActivity` (`NEW_ACTIVITY_GEAR`, activity 5082 in 7.2): gear levels and the
jigsaw picture that counts the quest content. `GearActivityFinishPlayPictureReq` and its reply
and `GearActivityFinishPlayGearReq` (658, its reply has none) carry a base command id;
`GearActivityStartPlayGearReq` and `GearActivityStartPlayPictureReq` carry none in either
schema, so the starts are functions a handler will call once the 7.2 client's ids are recovered
(it has none of the four: 009's 11-27 entry). Both finishes are handled on the base schema. No
7.2 session reaches a level or the picture: without a start, every finish answers `FAIL`.

```rust
// open-shen-resources, excel/gear.rs: ActivityTables::gear
pub struct GearTables { pub levels: Table<GearLevelRow>, pub jigsaws: Table<GearJigsawRow>,
    pub gears: Table<GearGadgetRow> }
/// `ActivityGearLevelExcelConfigData`; 3.4 names placed by value against the 3.4 table.
pub struct GearLevelRow { pub id: u32, #[serde(rename = "OBCPKHGLCPF")] pub gear_ids: Vec<u32>,
    #[serde(rename = "EFNAEIDIBLM")] pub open_day_index: u32 }
/// `ActivityGearJigsawExcelConfigData`.
pub struct GearJigsawRow { pub id: u32, #[serde(rename = "AMOFJLKKIAC")] pub main_quest_id: u32,
    #[serde(rename = "IKOPGAFOPDK")] pub quest_state_trigger_id: u32 }
/// `ActivityGearGadgetGearExcelConfigData`, read for its ids.
pub struct GearGadgetRow { pub id: u32 }
impl GearTables {
    /// Official `findGearCntByLevelIdAndGearId`.
    pub fn gear_count(&self, level_id: u32, gear_id: u32) -> u32;
    /// Official `getJigsawQuestStateTriggerId`: the jigsaw row's; 0 without one.
    pub fn quest_state_trigger_id(&self) -> u32;
}
// cond_exec.rs: CondAction gains
OpenGearStages(Vec<u32>),
// gear.rs
pub(crate) const KIND: ActivityKind; // on_daily_refresh, detail
pub(crate) fn open_stages(world: &mut World, player: Entity, activity: ActivityId, levels: &[u32]);
pub fn start_play_gear(world: &mut World, player: Entity, level_id: u32) -> Result<(), Retcode>;
pub fn finish_play_gear(world: &mut World, player: Entity, finish: &GearFinish) -> Result<(), Retcode>;
pub fn start_play_picture(world: &mut World, player: Entity) -> Result<(), Retcode>;
pub fn finish_play_picture(world: &mut World, player: Entity, is_success: bool)
    -> Result<(), Retcode>;
pub(crate) fn on_finish_play_picture(world: &mut World, ctx: &HandlerCtx,
    req: GearActivityFinishPlayPictureReq) -> GearActivityFinishPlayPictureRsp;
/// An `on_notify`: the reply has no command id, so the outcome is only logged.
pub(crate) fn on_finish_play_gear(world: &mut World, ctx: &HandlerCtx,
    req: GearActivityFinishPlayGearReq);
pub struct GearFinish { pub level_id: u32, pub is_success: bool,
    /// Each column of the request's `gear_column_info_list`, its gear when `has_gear` holds.
    pub columns: Vec<Option<u32>> }
```

```proto
// ActivityRecordBin.detail of a gear, official `GearScheduleBin`.
message GearDetailBin { repeated GearLevelBin levels = 1; uint32 finished_level = 2;
  GearPlayBin picture = 3; }
message GearLevelBin { uint32 level_id = 1; bool is_open = 2; bool is_finished = 3;
  uint32 shortest_time = 4; uint32 last_duration = 5; } // ascending level id
message GearPlayBin { bool is_open = 1; bool is_finished = 2; uint32 shortest_time = 3;
  uint32 last_duration = 4; }
```

- Levels: every level row starts closed (official `onPreStart`); the saved list holds the
  levels with state. The play's start and last finish times are runtime only, as official's
  `play_start_time_` and `last_finish_time_` (a `GearPlay` component, one per player).
- `open_stages`, the overlay's `NEW_ACTIVITY_ACTION_OPEN_GEAR_STAGE` (conds 5082102 to 5082107,
  levels 1 to 6), official `tryopenStage` per level: no row `FAIL` and the exec stops there; an
  open level stays; a level opens once the schedule day reaches its `open_day_index` and the
  finished level is the one before it, otherwise it stays closed. Then the info goes out. A
  param that does not read is skipped, as official's `strToNum` loop; no param at all is
  refused at parse.
- No opening gear answers `ACTIVITY_CLOSE` (860) on every play call, as official's handlers.
- `start_play_gear`: no row or a closed level `FAIL`; else the play starts now.
- `finish_play_gear`, official `onGearActivityFinishPlayGearReq`: the same activity and level
  checks; no play started `FAIL`; more than 15 columns `FAIL`; a placed gear with no gear row,
  or more of a gear than the level's list holds, `FAIL`; a start after now or a finish in the
  same second as the last `FAIL`. Then the level keeps the play's duration as `last_duration`;
  a success keeps the shortest time (the first finish always), finishes the level, reports
  `TRIGGER_GEAR_FINISH_LEVEL_ID` (official `GearFinishStageWatcher`: `param[0]` the level), opens
  the picture once every level is finished, raises the finished level to the highest, tries
  the next level, and sends the info. Success or not, the play ends and the finish time is kept.
- `on_finish_play_gear` (658): each `gear_column_info_list` entry is a column, its `gear_id`
  placed when `has_gear` holds; then `finish_play_gear`.
- `start_play_picture`: the picture not open `FAIL`; else the play starts.
- `finish_play_picture`, official `onGearActivityFinishPlayPictureReq`: the picture not open, no
  play started or a start after now `FAIL`. The picture keeps the duration; a success with no
  trigger id `FAIL` and the play keeps running (official returns before clearing it); else it
  keeps the shortest time, counts the jigsaw row's `quest_state_trigger_id` with
  `update_quest_content` on its first finish (7.2: key 101, which quest 7051502 waits on),
  reports `TRIGGER_GEAR_FINISH_JIGSAW_PICTURE`, finishes and sends the info, and the play ends.
  The reply echoes `is_success` once a gear is opening; on 860 it is false, as official sets it
  only after finding the activity.
- `detail`: `GearActivityDetailInfo` with every level row in id order (open, finished, shortest
  time, last duration, `open_time` the begin of its open day as official
  `getBeginTimeByOpenDay`) and the picture. `on_daily_refresh` sends the info, as official.
- 061's table gains `TRIGGER_GEAR_FINISH_LEVEL_ID` and `TRIGGER_GEAR_FINISH_JIGSAW_PICTURE` as
  leaves.
- Tests (each against a `todo!()` first): resources `the_gear_rows_read_their_scrambled_keys`;
  `gear.rs` `the_open_stage_exec_opens_a_reached_level_after_the_finished_one`,
  `a_finished_level_keeps_its_best_opens_the_next_and_moves_its_watcher`,
  `finishing_a_level_is_refused_by_the_play_checks`,
  `the_last_level_opens_the_picture_and_its_first_finish_counts_the_quest_content`,
  `the_picture_is_refused_closed_or_unstarted`, `the_detail_lists_every_level_and_the_picture`,
  `the_picture_request_answers_with_the_outcome`,
  `a_picture_finish_without_a_trigger_id_fails_and_keeps_the_play_running`,
  `the_level_finish_request_finishes_the_started_level`; player-watcher
  `the_gear_kinds_are_leaves_the_gear_reports`.
- In-game, unticked under FEA-286: the detail check runs today; the play check carries
  `blocked: client recovery`, since no start request has a command id and 7.2 has neither
  finish.

### Gacha activity (`gacha_activity.rs`, agent, FEA-346)

Official 3.4 `GachaActivity` (`NEW_ACTIVITY_GACHA`, 2703; activity 5080 in 7.2): the player
gathers, attunes elements and defeats monsters with the activity's widget slotted, stage by
stage; a finished stage builds a robot, and robots convert to furniture. Of its requests only
`GachaActivityTakeRewardReq` (621) and `GachaActivityPercentNotify` (620) carry a base command
id; `GachaActivityCreateRobotReq`, `GachaActivityResetReq`, `GachaActivityNextStageReq` and
`GachaActivityUpdateElemNotify` carry none in either schema, and the 7.2 client has none of them
(009's 11-27 census). So creation, reset, next stage and the element update are functions a
handler will call once the ids are recovered (q369), the take-reward request is handled on the
base schema, and the gift requests (`ActivityGiveFriendGiftReq` and the wish) are not built.

```rust
// open-shen-resources, excel/gacha_activity.rs: ActivityTables::gacha_activity
pub struct GachaActivityTables { pub bases: Table<GachaBaseRow>, pub robots: Table<GachaRobotRow>,
    pub stages: Table<GachaStageRow>, pub targets: Table<GachaTargetRow> }
/// `ActivityGachaBaseExcelConfigData`, by `activityId`; scrambled names placed by value.
pub struct GachaBaseRow { pub activity_id: u32, pub material_id: ItemId, pub task_content_id: u32,
    pub robot_limit: u32, elem_time, max_convert, robot_guar_num, robot_hidden_first_guar_num,
    robot_hidden_guar_num, robot_hidden_guar_rate }
/// `ActivityGachaRobotExcelConfigData`, by `robotId`.
pub struct GachaRobotRow { pub robot_id: u32, pub kind: GachaRobotKind, pub shape_list: Vec<u32>,
    pub color_list: Vec<u32>, pub action_list: Vec<u32>, pub furniture_id: ItemId }
/// `ActivityGachaStageExcelConfigData`, by `stageId`.
pub struct GachaStageRow { pub stage_id: u32, pub next_stage_id: u32, pub target_type,
    pub group_id_list, pub group_num_list, pub task_content_list, pub is_tech, pub is_need_finish }
/// `Server/ActivityGachaTarget.json`, official 3.4's server-only target table, by `targetId`.
pub struct GachaTargetRow { pub target_id: u32, pub target_type: GachaTargetType,
    pub group_id_list: Vec<u32>, pub robot_trait: GachaRobotTrait, pub robot_num: u32,
    pub weight: u32, pub scale: u32 }
pub enum GachaTargetType { Gather, Elem, Monster }   // TARGET_TYPE_*
pub enum GachaRobotKind { Normal, Hidden }           // ROBOT_TYPE_NORMAL, _HIDDEN
pub enum GachaRobotTrait { Shape, Color, Action }    // ROBOT_TYPE_SHAPE, _COLOR, _ACTION
impl GachaActivityTables {
    /// Official `getTargetInfo`: the stage's first group whose targets hold it.
    pub fn target_info(&self, stage_id: u32, target_id: u32) -> Option<GachaTargetInfo>;
}
pub struct GachaTargetInfo { pub group_id: u32, pub need: u32, pub index: u32,
    pub group_count: u32, pub task_content: u32 }
// cond_exec.rs: CondAction gains
OpenGachaStages(Vec<u32>),
// gacha_activity.rs
pub(crate) const KIND: ActivityKind; // on_pre_start, on_login, on_daily_refresh, cond, detail
pub(crate) fn open_stages(world: &mut World, player: Entity, activity: ActivityId, stages: &[u32]);
/// Official `checkAndUpdate`; `quick_use` the player's slotted quick-use widget.
pub fn update_target(world: &mut World, player: Entity, target_type: GachaTargetType,
    target_id: u32, quick_use: Option<ItemId>);
/// Official `calcWeightAndProduct` (`GachaActivityCreateRobotReq`).
pub fn create_robot(world: &mut World, player: Entity) -> Result<u32, Retcode>;
/// Official `onTakeReward` (`GachaActivityTakeRewardReq`, 621).
pub fn take_reward(world: &mut World, player: Entity, robots: &BTreeMap<u32, u32>)
    -> Result<(), Retcode>;
/// Official `resetStage` and `itemStageChange(false)` (`GachaActivityResetReq`, `...NextStageReq`).
pub fn reset_stage(world: &mut World, player: Entity, stage_id: u32) -> Result<(), Retcode>;
pub fn next_stage(world: &mut World, player: Entity) -> Result<u32, Retcode>;
pub(crate) fn on_take_reward(world: &mut World, ctx: &HandlerCtx,
    req: GachaActivityTakeRewardReq) -> GachaActivityTakeRewardRsp;
```

```proto
// ActivityRecordBin.detail of a gacha activity, official `GachaScheduleBin`.
message GachaActivityDetailBin { map<uint32, uint32> robot_nums = 1;
  repeated GachaStageBin stages = 2; repeated uint32 created_robots = 3;
  map<uint32, uint32> rewarded_robot_nums = 4; repeated uint32 got_robots = 5;
  uint32 item_stage = 6; uint32 sub_stage = 7; uint32 robot_finish_num = 8;
  uint32 hidden_robot_finish_num = 9; uint32 first_hidden_robot_id = 10;
  uint32 tech_robot_id = 11; }
message GachaStageBin { uint32 stage_id = 1; bool is_open = 2;
  map<uint32, uint32> target_nums = 3; }   // ascending stage id
```

- Start (official `onPreStart`): every robot row at 0 robots, every stage row closed with no
  targets, stage 1, sub stage 0. Official's unsaved `group_num_map_` (rebuilt at `init` from the
  current stage's target counts) and `scale_` (1 outside the GM) are not kept: a group's count is
  the sum of the stage's target counts whose `target_info` names that group, the same number.
  The one case they differ, a later robot's clear, is held in the unsaved `KeptFull` (below).
- `open_stages`, the server conds' `NEW_ACTIVITY_ACTION_OPEN_GACHA_STAGE` (5080011 to 5080014,
  stages 1 to 6), official `execAction`: every param must read (official `strVecToNumVec` fails
  the whole exec), no param is refused at parse; each stage opens; a stage with no entry stops
  the exec, those before it staying open. Then the stage change (below, no robot made) and the
  info.
- `update_target`, official `checkAndUpdate` from `GatherEvent` (the gather row's item),
  `MonsterBeKilledByHateListEvent` (the monster id, each hater) and the element update: the
  activity opening, its base row, the slotted quick-use widget its `material_id`, the current
  stage's row with this target type, a target row and its `target_info` whose index is the sub
  stage, and the group short of its need. Then `1 * elem_time` (element only) `* scale`, capped
  at the group's shortfall, adds to the target's count; a group reaching its need steps the sub
  stage (held at the last group) and counts its `task_content` with `update_quest_content` when
  set. A tech stage tries the stage change; any other sends `GachaActivityPercentNotify` with the
  sub percent. `TrifleEvent` (a picked trifle's item) is not wired: no 7.2 event carries it.
- Percents (official `calcPercent`, `calcSubPercent`): the stage's groups' counts over their needs,
  or the sub stage group's, `count * 100 / need`, 100 once reached, 0 without a need.
- Stage change, official `itemStageChange(created)`: below 100 the sub percent goes and it fails;
  at 100 the next stage must have an entry (else it fails), be open (else 100 goes and it fails),
  and a stage needing a finish moves only when it is tech or a robot was just made (else 100 goes
  and it fails). The stage reads 100 while `KeptFull` holds (below). Moving takes the next stage
  at sub stage 0, drops `KeptFull` and saves, then reports `TRIGGER_GACHA_FINISH_STAGE_ID` (param
  0 the stage left), so an exec the watcher leads to reads the moved stage; then
  `GachaActivityPercentNotify` at 0, the conds rechecked and the info.
- `create_robot`, official `calcWeightAndProduct`: the stage row and base row, a stage needing a
  finish, a tech stage only before any robot (`FAIL`), percent 100 (`FAIL`), room under
  `robot_limit` (10316 `GACHA_ACTIVITY_HAVE_ROBOT_LIMIT`). Then official's pick:
  - guarantee (`guarProduct`): newest first, with `robot_hidden_first_guar_num` made and no hidden
    yet (else `robot_hidden_guar_num` made), none hidden among that many newest: a random hidden
    robot, and the made list clears. Else the `robot_guar_num` newest all the same robot: a random
    normal robot other than it.
  - weight (`randWeightProduct`): each of the stage and the two before it picks a trait value by
    its targets' `weight * count` (keyed by `robot_num`, its trait the first target's); a roll
    0 to 99 below `robot_hidden_guar_rate` takes the hidden robot of that shape, else the normal
    robot of that shape, color and action. 3.4's `robot_guar_rate` (a random normal robot below
    it) is 0 and 7.2's row drops it, so that branch is not built.
  - `finialProduct`: the first hidden robot is kept; the second is always another hidden one.
  The robot is added, made and got; the first robot counts the base row's `task_content_id`
  (7.2: 401) with `update_quest_content`, is the tech robot, rechecks the conds and sends the
  info; a later one clears the counts of the stage and the two before it and marks the stage
  `KeptFull` (official's `group_num_map_` is not cleared there): until the stage moves, a reset,
  a new record or the next login (official `init` rebuilds the map from the cleared counts), the
  stage reads 100 and its targets count nothing, so with the next stage closed another robot can
  be made at once, as official. Then
  `TRIGGER_GACHA_MAKE_ROBOT_NUM` (+1), `TRIGGER_GACHA_GET_ROBOT_NUM` (+1) and the stage change
  with a robot made. No robot `FAIL`.
- `take_reward`, official `onTakeReward` (621): opening (else 860 from the handler) and base
  row; the converted total below `max_convert` (else 10315 `GACHA_ACTIVITY_HAVE_REWARD_LIMIT`);
  each robot known and held in that count (else `FAIL`); the furniture, one per robot, passes the
  bag check with `ACTION_REASON_GACHA_ACTIVITY_ROBOT_REWARD` and `ITEM_LIMIT_ACTIVITY_GACHA`
  (2700). Then the robots leave, the converted counts grow, the furniture is granted,
  `TRIGGER_GACHA_CONVERT_ROBOT_NUM` moves by the total, the conds are rechecked and the info goes.
  The reply echoes the map on success.
- `reset_stage`, official `resetStage`: a known stage, not tech, at or below the current one;
  clears the counts from it to the current stage, takes it at sub stage 0, sends the percent at 0
  and the info. `next_stage` is the stage change with no robot made, answering the stage.
- `cond`: `NEW_ACTIVITY_COND_GACHA_CAN_CREATE_ROBOT` (5080030) holds while the converted total
  is below `max_convert` and any robot is held.
- `on_daily_refresh` sends the info. Official `onLogin`'s percent notify is not sent: a login
  hook's sends are dropped, and the notify has no 7.2 command id.
- `on_login`: a record with no saved detail was opened while 5080 ran on the base kind, which
  skipped official `onPreStart` and dropped the `OPEN_GACHA_STAGE` execs. Official runs
  `onPreStart` at every record's start, so the login gives it that setup, then runs the stage
  opens of its met conds in cond order, as the start's cond check would have. A record with a
  detail is left alone.
- Not built here (lifecycle, every kind): official `BaseActivity::start` runs `updateAllConds`
  before `addWatchers`; `open_activity` adds the watchers first. It matters only if a meet exec
  reports a watcher of the same activity, which 5080's execs do not.
- `detail`: `GachaActivityDetailInfo` with the robot counts, every stage in id order with its
  target counts, the converted counts, the got robots, the finished robot count and the tech
  robot.
- Watchers: 061's table gains `TRIGGER_GACHA_FINISH_STAGE_ID`, `TRIGGER_GACHA_MAKE_ROBOT_NUM`,
  `TRIGGER_GACHA_GET_ROBOT_NUM` and `TRIGGER_GACHA_CONVERT_ROBOT_NUM` as leaves;
  `TRIGGER_GACHA_GIVE_ROBOT_NUM` (1508041) waits on the gifts.
- The game seam feeds `Gathered` (the gatherer) and `BossKilledByHate` (each hater) with the
  player's quick-use widget, with feature-widget and world-gadget present.
- Data: the target table is server-only (`079#gacha-activity-targets`); official 3.4's covers
  5080's six stages and the pack carries it as `Server/ActivityGachaTarget.json`. 7.2's base row
  scrambles its columns; they are placed by value against 3.4's row, and `robot_guar_num` and
  `robot_hidden_first_guar_num` (both 2) by key order, the same either way on the one row (client
  recovery to tell them apart).
- Tests (each against a `todo!()` first): resources
  `the_gacha_activity_rows_read_their_7_2_and_server_shapes`,
  `a_target_is_found_in_the_first_stage_group_holding_it`; feature-activity `gacha_activity.rs`
  `a_started_record_holds_every_robot_and_stage_at_stage_one`,
  `the_open_stage_exec_opens_its_stages_and_moves_a_finished_stage`,
  `an_open_exec_stops_at_a_stage_without_an_entry`,
  `a_target_counts_only_with_the_widget_slotted_in_its_stage_and_sub_stage`,
  `a_finished_group_steps_the_sub_stage_and_counts_its_task_content`,
  `a_finished_tech_stage_moves_to_the_next_open_stage_and_reports_it`,
  `the_first_robot_counts_the_task_content_and_is_the_tech_robot`,
  `a_robot_is_refused_by_the_creation_checks`,
  `the_guarantees_pick_a_hidden_robot_and_break_a_normal_streak`,
  `a_later_robot_clears_the_last_three_stages_counts`,
  `taking_rewards_converts_robots_to_furniture_up_to_the_limit`,
  `the_reset_clears_the_stages_from_it_to_the_current_one`,
  `the_next_stage_request_needs_a_full_stage_and_an_open_next_one`,
  `the_can_create_robot_cond_needs_a_robot_and_room_to_convert`,
  `the_detail_lists_robots_stages_and_conversions`,
  `a_record_the_base_kind_opened_gets_the_start_setup_and_its_met_opens_on_login`,
  `a_stage_its_finish_watcher_opens_stays_open_past_the_stage_change` (a pin: the watcher's
  event is queued, so it passed with the old order too),
  `a_later_robot_before_a_closed_stage_leaves_the_stage_full_until_logout`;
  cond_exec `each_run_exec_reads_its_params` and `an_exec_the_base_cannot_run_or_read_is_refused`
  (the new exec); player-watcher
  `the_gacha_kinds_are_leaves_the_gacha_activity_reports`.
- In-game, unticked under FEA-346: the detail and the stage opens run today; the gathering,
  robot creation, reset and next stage carry `blocked: client recovery`.

### Quest contents (`quest_content.rs`, M8 sweep batch 15)

Official `BaseActivity::quest_content_map_`, the per-activity counters behind 059's
`QUEST_CONTENT_ACTIVITY_TRIGGER_UPDATE` (`[activity id, key]`, 67 uses in 7.2). A kind counts a
key with `update_quest_content` (official `updateQuestContent`: `++map[key]`, then
`ActivityTriggerUpdateQuestEvent`); 059's content adds 1 on the event and its refresh reads the
count back while the record is opening (official `getQuestContentValue`, 0 for a key never
counted). A new schedule makes a new record, so the counts start over as official `clear` does.

```rust
// record.rs: ActivityRecord gains
/// Official `quest_content_map_`: key to count.
pub quest_contents: BTreeMap<u32, u32>,

// event.rs
pub struct ActivityTriggerUpdated { pub uid: Uid, pub activity_id: ActivityId, pub key: u32 }

// quest_content.rs
/// Official `updateQuestContent`; a player without a record of the activity counts nothing.
pub fn update_quest_content(world: &mut World, player: Entity, activity: ActivityId, key: u32);
/// Official `getQuestContentValue` on an opening record; `None` without one.
pub fn quest_content(world: &World, player: Entity, activity: ActivityId, key: u32)
    -> Option<u32>;
```

Saved as `ActivityRecordBin.quest_contents` (17, `map<uint32, uint32>`). 032 routes
`ActivityTriggerUpdated` to 059's `QuestTrigger::ActivityTriggerUpdate` and installs
`quest_content` as `WorldReads::activity_quest_content`.

Callers in 3.4: the fungus fighter's finished camps (below), fungus cultivation, the gear and
gacha kinds and vintage hunting. The first two are built, cultivation through its GM path only
(official `cultivateByGm` counts the same task as `fungusCultivate`). The gear kind is built
under "Gear", its picture reply on the base schema, and vintage hunting's activity half under
"Vintage hunting, the activity half", and the gacha kind under "Gacha activity". Of the 7.2 uses, 13 are activity 2017's (the fungus fighter);
the rest wait on their kinds. Each of the other three counts only from a client request that has
no 7.2 command id, so none can be reached from the 7.2 client: gear from
`GearActivityFinishPlayPictureReq` (official `onGearActivityFinishPlayPictureReq`, its
`quest_state_trigger_id`; the 7.2 client has no command for the request or its reply, 009's
11-27-2026 15:18:19 entry), gacha from `GachaActivityCreateRobotReq`
(official `calcWeightAndProduct`'s `task_content_id`; no 7.2 message) and vintage hunting from
the scene entry `VintageHuntingStartGalleryReq` sets up (official `onPostEnterSceneEvent` with
enter reason 87 counts the hunting row's `quest_trigger_id` once its gallery starts; no 7.2
message).

Fungus fighter (official `updateFinishedCampQuestProgress`, from `onLogin` only): at each login
of an opening record, each camp whose fungus are all held (official `checkCampFinished`) and
whose `FungusCampExcelConfigData.taskId` is set and still counts 0 gets
`update_quest_content(taskId)`. A capture does not count the camp until the next login, as
official.

`QUEST_CONTENT_ACTIVITY_TRIGGER_FAILED` (21 uses, all activity 5006) comes from the delivery
kind's failed watcher (official `DeliveryActivity::onWatcherProgressUpdate`), built as below.

#### Delivery failed watchers (`delivery.rs`, M8 small leftovers)

`NEW_ACTIVITY_DELIVERY` (9, activity 5006, schedule 5006001), cut to what raises the failed
trigger. 017 reads the three delivery tables into `ActivityTables::delivery`:
`ActivityDeliveryExcelConfigData` (`scheduleId`, `dailyConfigIdList`),
`ActivityDeliveryDailyExcelConfigData` (`dailyConfigId`, `deliveryQuestConfig` with each quest's
`deliveryQuestId` and `watcherId` list) and `ActivityDeliveryWatcherDataConfigData` (a watcher
row: `id`, `triggerConfig`, `progress`; ten rows, `TRIGGER_CLIMB`, `_FLY`, `_DASH`,
`_CUR_AVATAR_HURT` and six `_CUR_AVATAR_ABILITY_STATE`).

```rust
// open-shen-resources
pub struct DeliveryTables { pub schedules: Table<DeliveryRow>, pub days: Table<DeliveryDayRow>,
    pub watchers: Table<DeliveryWatcherRow> }
impl DeliveryTables {
    /// Official `findDeliveryQuestIdVecByDayIndex` filtered by the watcher, as
    /// `daily_delivery_watcher_quest_map` is: the day's delivery quests that list it.
    pub fn quests_failed_by(&self, schedule: u32, day_index: u32, watcher: u32) -> Vec<QuestId>;
}
// delivery.rs
pub(crate) const KIND: ActivityKind; // on_start, on_login: add_watchers; on_settle: remove_watchers
pub(crate) fn on_progressed(world: &mut World, event: &WatcherProgressed);
// event.rs
/// Official `ActivityTriggerQuestEvent`, once per unfinished delivery quest a watcher fails.
pub struct ActivityTriggerFailed { pub uid: Uid, pub activity_id: ActivityId }
```

- Watchers: official `addDeliveryWatchers` on start and on login (not a relogin) adds every row of
  the watcher table not held, and `delDeliveryWatchers` at settle removes them. Ours re-adds on
  every login, as watchers load dormant. They are 061
  watchers of `WatcherKind::Activity` under their own ids (5006001 to 5006010; no
  `NewActivityWatcherConfigData` row shares them, so the base's `on_progressed` ignores them).
- Failing: on `WatcherProgressed` of such an id, for each open delivery record (official checks
  neither finished nor settled), the day index is `calendar::schedule_day_index` (official
  `refreshDayIndexByCurrentTime`: days since the schedule's begin, from 1, 0 once past the
  `dailyConfigIdList`); each delivery quest of that day's daily row that lists the watcher and is
  `Unfinished` raises `ActivityTriggerFailed`. 032 routes it to 059's
  `QuestTrigger::ActivityTriggerFailed`. Official keeps adding progress past a watcher's total
  and fires each time, as 061's `Step::Add` does, so a finished watcher keeps failing quests.
- The finished quests, their day and the detail are under "Delivery finished quests" below.
- Tests: the table lookup (a day's quests listing the watcher, another day, a day past the list);
  the kind adds every delivery watcher on start and login and removes them at settle; a delivery
  watcher's progress raises one event per unfinished quest of the day listing it, none for a
  finished quest, another day's quest or a closed record.

Tests: `update_quest_content` counts per key on the record, emits `ActivityTriggerUpdated` and
counts nothing without a record; `quest_content` answers the count only while opening; the
counts round-trip in the save part; the fungus login counts a finished camp's task once and
skips an unfinished camp and a camp with no task.

#### Delivery finished quests (`delivery.rs`, QST-215)

Official `DeliveryActivity::onFinishParentQuestEvent` and the rest of its `toClient`, cut to what
the 7.2 client can reach. 7.2 holds the whole delivery: activity 5006 is its only
`NEW_ACTIVITY_DELIVERY` row, and the 21 steps using `ACTIVITY_TRIGGER_FAILED` (main quests 41121
and 41141 to 41160) all name it.

```rust
// open-shen-resources, on DeliveryQuest
pub parent_quest_id: MainQuestId,
// save.proto, in ActivityRecordBin.detail
message DeliveryDetailBin { uint32 day_index = 1; repeated uint32 finished_quest_indexes = 2; }
// delivery.rs
pub(crate) fn on_parent_quest(world: &mut World, event: &ParentQuestStateChanged);
```

- Finish: on 058's `ParentQuestStateChanged` to finished while the delivery is opening, the
  parent's position (from 0) in today's daily row joins the finished indexes once. A stored
  `day_index` other than today clears them first (official `resetDailyDeliveryData` on a day
  change). Each such finish steps every `TRIGGER_FINISH_DAILY_DELIVERY_NUM` watcher by 1
  (official `DeliveryFinishWatcher`, which reads no param), a 061 `Leaf`; 7.2's battle pass
  mission 75105 uses it.
- Detail: `finished_delivery_quest_index` lists the stored indexes while their day is today;
  `is_taken_reward` stays false.
- Agent pick: the stored day is checked when read, rather than refreshed on start, login and
  refresh as official `refreshDayIndexByCurrentTime` does. Past the last daily row official sends
  day 0 with the last day's indexes; ours sends day 0 with none.
- Not built: `FinishDeliveryNotify` (no 7.2 message or command id, client recovery),
  `TakeDeliveryDailyRewardReq` (no 7.2 command id, client recovery) and so the daily reward and
  `is_taken_daily_reward`. Official's server never reads `needPlayerLevel`.
- Tests: the row reads `parentQuestId`; a finished parent of today records its index once and
  steps the watcher on each finish; another day's parent, a quest no day lists, a failed parent
  and a closed delivery record nothing; a new day clears the indexes; the detail lists today's
  indexes only.

### Stub rule for world-side activity play

051 and 050 cite this rule for the world side of undesigned activities: activity gallery kinds,
multistage kinds, tower defense plays, scene play battles and activity dungeons. Their start is
refused, or runs as the base gallery only (051 decides which per kind); their `ScriptLib` calls
are 053 stubs; their requests get the stub answer above. Mist trial fight statistics (official
`enableMistTrialStat`) were here; they are built under "Mist trial fight statistics".
### Handlers

All `on_request`, so notifies precede the response (020).

- `GetActivityScheduleReq`: `now_and_future` as `ActivityScheduleInfo { activity_id,
  schedule_id, begin_time, end_time, is_open }` (times in seconds), the login notify's list.
  Built on base command 1926 only: the 7.2 client's `GetActivityScheduleRsp` (3417) handler does
  nothing, and no 7.2 sender of the request was found (009, 11-28 entry). Official drops from
  both the notify and the reply an entry beginning past `getActivityDisplayDays` from now; that
  const is not recovered (the 7.2 `CONST_VALUE_ACTIVITY` holds 7 and 1000, unconfirmed), so
  neither list drops it here.
- `GetActivityInfoReq { activity_id_list }`: one `ActivityInfo` per id whose record is opening
  (official `isOpening`, as `onGetActivityInfoReq` checks), built by `info::activity_info`: ids,
  `activity_type` code (from the client code table under Data), times, `first_day_start_time`
  (the reset day start of `begin`), `is_starting` (false; official `toClient` leaves it unset and
  only the `ActivityInfoNotify` sent when a record opens carries true), `is_finished`
  (`Settled`, with `end_time` capped at now, as official `isFinished` is `isScheduleEnd`),
  `meet_cond_list`, `expire_cond_list`, `watcher_info_list` (from 061 progress plus
  `taken_watchers`), score, `taken_reward_list`, `is_play_open_anim`, `is_banner_cleared`,
  `selected_avatar_reward_id`, `detail` from the kind. Unknown, settled and out of window ids are
  skipped; the 7.2 client sends the request with every open id of each
  `ActivityScheduleInfoNotify` and rebuilds its list from the response, so an id left out leaves
  its Events menu. Official runs the per-kind `beforeGetActivityInfoReq` hook on each record
  first; only the salesman kind overrides it (it refreshes the day index; salesman MP's override
  is empty). Not built: the hook goes on `ActivityKind` with the salesman kind.
- `ActivityTakeWatcherRewardReq`, `ActivityTakeWatcherRewardBatchReq`,
  `ActivityTakeScoreRewardReq`, `ActivityTakeAllScoreRewardReq`: above. The 7.2 client sends the
  take-all on 7388 only from the Film Festival page (activity type 4300).
- `ActivityPlayOpenAnimNotify` comes from the client once it has played the opening animation;
  an `Open` record goes from `OpenAnim::Pending` to `Played` (official `playOpenAnim`). 7.2 sends
  it on 1920 and reads `Played` back from `ActivityInfo` field 10 (009 open question 8). 7.2's
  `ActivityInfo` has no `is_banner_cleared`; official keeps the cleared banner on the server
  (`tryNotifyBanner` skips a cleared one). Not built: official delivery and salesman clear the
  played opening on their day refresh, so their opening plays again each day; salesman MP does
  ("Salesman MP kind").
- `ActivityBannerClearReq { activity_id }`: `Open` record, banner `Shown` to `Cleared`; already
  cleared is `ACTIVITY_BANNER_ALREADY_CLEARED`.
- `ActivitySelectAvatarCardReq { activity_id, reward_id }` (`avatar_selection.rs`, official
  `onActivitySelectAvatarCardReq` and `BaseActivity::selectAvatarCard`): a record not opening
  answers `ACTIVITY_CLOSE` with neither id echoed; else the ids are echoed and, in official
  order: `FAIL` without a `NewActivityAvatarSelectionExcelConfigData` row for the record's
  schedule, `ACTIVITY_AVATAR_REWARD_NOT_OPEN` (898) while the row's cond is not met or any of its
  watchers is neither finished nor taken, `ACTIVITY_AVATAR_REWARD_HAS_TAKEN` (899) once picked,
  `FAIL` for a reward off the row's list, the reward grant check's code (reason
  `ACTIVITY_AVATAR_SELECTION_REWARD`, the activity type's `avatarLimitType`); a priced row then
  needs equal, non-empty cost lists with no zero count (`FAIL`) and the items held
  (`ITEM_COUNT_NOT_ENOUGH` 609), which it takes; the pick is kept on the record and the reward
  granted through the reward output check. Every priced 7.2 row costs an activity's own
  `ITEM_VIRTUAL` token (115, 122, 127, 128, 134, 137, 139, 151, 152, 190); 122 goes through the
  slab kind, 134 (coin C) through the roguelike kind, the rest through player-core's
  `ActivityCoins` counter (activity token spend task below). The 7.2 rows lack `isNotConsumeItem`; official 3.4
  sets it on exactly the rows without a cost, so a row with neither cost list is free. The 7.2
  client holds no such column either (client recovery below). The 7.2 rows'
  `trialAvatarIdList` and a scrambled list on schedules 6010001 to 6016001 have no 3.4 reader.
  Official's load checks against other tables (the cond belongs to the activity, the watchers
  are its own, each reward holds one avatar card) are not run.
- Client recovery (static read of the 7.2 client, 12-02 r100):
  - `isNotConsumeItem` is server-only. The client's row (`AMFPCJKDGHF`) holds six lists, two ids,
    the text hash and one bool, the layout of the 2.8 client's row whose one bool is `isBlocked`;
    official 3.4's server row has both bools. A row without a cost reads 0 from the client's
    cost lookup (0x14BD68530), so a free row needs no flag on the client either.
  - The Lantern Rite contract page (0x147EAF080; r100 called it the shared pick page, r102
    below) compares its held count with the row's cost and shows a "not enough" tip instead of
    the confirm dialog that sends `ActivitySelectAvatarCardReq`. Its count comes from the
    client's virtual item lookup (0x148450A90), which reads 122 from activity type 1502's
    `ActivityInfo.activity_coin_map` (7.2 field 1208, which `ActivityCoinInfoNotify` replaces,
    0x14ED517C0), 130 from 2002's, 137 to 139 from 2402's and 190 from 6303's, and every other
    id (115, 127, 128, 134, 151, 152) from the held items. The Channeler Slab page (0x152F4F5D0)
    reads 122 from type 1502's map itself. Whether and against what a pick is checked is per
    page; r102 below lists every page. The server's own cost check stays, as official.
  - The held count of every other id (12-03 r101) is the bag's: the lookup's fallback
    (0x14E443C50) sums the counts of the player's stored item stacks of that id, which only the
    store notifies fill. It reads neither the roguelike's (2008) `activity_coin_map` nor its
    detail for coins A to C (132 to 134). Official keeps coins A to C on the roguelike activity's
    coin map, sent in `activity_coin_map` (`fillActivityCoinInfo`), and never stores 134 as an
    item, so a page reading the lookup holds 0 of it.
- Client recovery (static read of the 7.2 client, 12-03 r102):
  - The page that sends a pick is fixed per activity, never chosen from the row. Each pick page
    is its own activity's controller: it finds its activity by a fixed activity type or by the
    activity id its opener passes, then reads the selection row by that activity's schedule id.
    No page branches on the schedule type, the row's reward count or a config column to choose a
    page. The request has one sender (0x14ED35DE0) and fifteen call sites, each in a page bound
    to its own activity (call site's function, page, activity):
    - 0x147E9CE60, Fairy Tales exchange page: type 4802.
    - 0x148383120, pen adventure reward dialog: type 3800.
    - 0x1488FC470, a base class with no view: type 7001.
    - 0x14908C1F0, Lantern Rite V2 contract dialog: type 2402.
    - 0x1491C26D0, the shared invite proxy (0x14E5B3B90): the schedule each of its four users
      passes, each its own activity's.
    - 0x14A4DC0A0, Lantern Rite 6.3 exchange dialog: type 6303 (2045, below).
    - 0x14B7083E0, Lantern Rite V5 heat exchange dialog: type 5204.
    - 0x14BCF81A0, the invite page: the activity id its opener passes, from the activity page's
      two invite sub pages (0x152AC1FA0, 0x147F20360).
    - 0x14C757530, the Lantern Rite contract page (0x147EAF080): the activity id it is built
      with; nothing builds it (below).
    - 0x14EEADB80, Lantern Rite V4 heat exchange dialog: type 4402.
    - 0x151D65050, AkaFes reward dialog: the activity of its own activity module (59).
    - 0x151F6C9D0, Natlan drill exchange dialog: type 5501.
    - 0x152F4F5D0, Channeler Slab page: type 1502.
    - 0x152F6F5B0, the generic exchange page: 14 fixed types (below).
    - 0x15414CBF0, Save Teyvat exchange dialog: type 7201.
  - The activity page picks each tab's sub page by activity type (0x14CDDEFE0). Type 2201 falls
    to its default and builds no sub page, while 2200 builds one (0x14D17E8B0) and 6303 builds
    the Lantern Rite 6.3 sub page (0x14CDE5BA0). So the invite sub pages never get a roguelike
    activity id.
  - The generic exchange page (0x152F6F5B0) serves 14 subclasses, each with a fixed activity
    type: 5005, 5103, 5203, 5602, 5702, 5801, 6002, 6102, 6202, 6403, 6503, 6601, 6702 and 7104.
    Five of them (5103, 5702, 6102, 6503, 6702) set its pick flag. With the flag set, it sends a
    row's one reward with no cost check, and only when the row lists exactly one reward.
    Without the flag it sends `ActivityTakeWatcherRewardReq` (1504).
  - The Lantern Rite contract page (0x147EAF080) is built with an activity id and a cost item
    id. Its held count is the virtual item lookup less a reserved amount, which only ids 201 to
    205 and a few in 231 to 244 carry (0x148451610). Nothing in the client's compiled code builds
    this page: its constructor (0x147EAF6C0) has no caller, and no other function reads the
    string literals and init flag it sets, so no inlined copy exists either. The same check finds
    live pages whose constructors have no caller: the friend information dialog's (0x147FC4E80)
    is inlined into its two openers (0x150AA9170, 0x150AB8FD0), and the 6.3 exchange dialog's
    (0x14EC33250) into its sub page (0x14CA742F0), each reading the same literals.
  - Lantern Rite 6.3 (2045, type 6303) sends its pick from the 6.3 exchange dialog, which its
    activity sub page builds (0x14CA742F0). The dialog reads its token count from type 6303's
    `activity_coin_map` (0x14ED298C0) and, below the row's first cost count (0x148DF6B60), shows
    a "not enough" tip; otherwise its confirm dialog sends the pick (0x14EC36E90, 0x14A4DC0A0).
  - For 134 the virtual item lookup falls through to the item bag (0x14E443C50): the sum of the
    held stacks of that id. `ActivityCoinInfoNotify` never reaches that count for 134.
  - The roguelike activity (2008, `NEW_ACTIVITY_ROGUELIKE_DUNGEON`, 7.2 type 2201) has no page
    that sends a pick. Its page parts are still in the 7.2 client: the sub page with its avatar
    invitation button, and the invite dialog with its coin list and cond rows. But no compiled
    class holds either one, nothing calls their methods, and the activity page builds no sub
    page for type 2201. No call site above is bound to type 2201.
  - So schedule 2008001 (one reward, 3025001, priced 134 x1000) opens neither page, and the 7.2
    client cannot send a 134-priced pick. The request sender sits in the reflection table, so a
    script calling it directly is the one path a static read cannot rule out. The server's coin
    C check stays, as official.

Login burst, rank 2300: `ActivityScheduleInfoNotify` with `now_and_future`.

### Activity play levels (`play_level.rs`, build-first sprint, QST-145)

The post-3.4 activity plays (`RankedMatchShooting`, `FruitPick`, `TeyvatFlight` and 55 more keys
on 7.2 activity watcher and battle pass rows) report a finished level to six watcher kinds. No
play on main runs one, and no 7.2 table maps a play key to its gallery or dungeon, so only the
watcher half is built, on the readings 061 assumes (Progress 11-30 15:50, built on the assumed
answer).

```rust
pub struct PlayLevelFinish { play: String, level: u32, succeeded: bool, score: u32,
    elapsed_secs: u32, collect_num: u32, hit_point: u32, difficulty: u32, sub_scores: [u32; 3] }
pub fn play_level_finished(world, player, &PlayLevelFinish)  // a play's settle calls it
```

- Every kind: p0 the play key, p1 the level, one count per passing finish.
- `ACTIVITY_PLAY_LEVEL_SUCC` a success; `_SCORE_REACH`, `_WITH_COLLECT_NUM` and
  `_WITH_HIT_POINT` a success at p2 or more; `_IN_TIME` a success within p2 seconds.
- `FINISH_ACTIVITY_PLAY_LEVEL`: p2 is a cond expression, `&&`-joined `==` and `>=` terms over
  `IS_SUCC`, `SCORE`, `COLLECT_NUM`, `HIT_POINT`, `DIFFICULTY` and `SUB_SCORE1` to `3`; an operand
  `{paramN}` reads the row's param N counted from 1; an empty one takes any finish, an unknown
  field or operator never holds.
- Tests: the cond terms, the param operand, every field, each kind's play, level and threshold, a
  lost level. In-game checks under QST-145, blocked on a play that reports levels.

The ranked match plays (activity 2050) do report: each of the four
`ActivityRankedMatch{Shooting,Puzzle,SnowBall,Train}LevelExcelConfigData` tables names a level's
gallery, and its key is the play key the watcher rows use (017's `RankedMatchTables`). Like an
official 3.4 activity's `onGallerySettleEvent`, the game seam hands every `GallerySettled` to
feature-activity, and a gallery one of those levels names reports that level for the player:
success as the settle's (`LuaSuccess` or `Finished`), the settle's score and seconds.

```rust
// resources ranked_match.rs
pub struct RankedMatchLevelRow { level_id: u32, gallery_id: u32 }
pub struct RankedMatchTables { shooting, puzzle, snow_ball, train: Table<RankedMatchLevelRow> }
pub fn level_of_gallery(&self, gallery_id) -> Option<(&'static str, u32)>  // play key, level
// feature-activity play_level.rs
pub fn ranked_match_settled(world, player, gallery_id, succeeded, score, elapsed_secs)
```

- No ranked match gallery has a kind module, so its settle score is 0; the score its group Lua
  sets is missing and activity 2050 is a limited event that never reruns
  (`079#ranked-match-level-scores`). The success kinds (the puzzle rows) need only the success.
- GM `rankedmatch finish <gallery_id> <score>` (ours) reports a won level with that score.
- Tests: each table's gallery finds its play key and level, another gallery none; a settled
  ranked match gallery moves its play and level's watchers and another gallery moves none; the GM
  line parses.

### Bounce conjuring chapters (`bounce_conjuring.rs`, build-first sprint)

Official `BounceConjuringActivity` without its coins, exhibition cards and match punish (FEA-281).
Its chapters come from 017's `BounceConjuringChapterExcelConfigData` (chapter, gallery, `openDay`,
`watcherIdList`) and its content stay from `BounceConjuringPreviewExcelConfigData`
(`activityStayTime`); the 7.2 activity row lists only its quest watcher, so the chapter watchers
are the kind's own (official `isContainsWatcher` and `fillWatcherProtoList`).

```rust
// feature-activity bounce_conjuring.rs
pub struct ChapterSettle { gallery_id: u32, total_score: u32,
    players: BTreeMap<u32, BounceConjuringGallerySettleInfo> }
pub fn gallery_settled(world, player, &ChapterSettle)  // official onGallerySettleEvent
pub fn report_score(world, player, gallery_id, total_score)  // BOUNCE_CONJURING_SCORE leaf
message BounceConjuringDetailBin { map<uint32, uint32> best_scores = 1; }  // chapter -> best
// kind.rs: ActivityKind::listed_watchers, official fillWatcherProtoList's override
```

- `ActivityIndex` maps every chapter watcher to each `BOUNCE_CONJURING` activity row.
- Start, login and daily refresh add the watchers of each chapter whose `openDay` is reached,
  skipping finished or taken ones; settle removes them all. Official adds them through the
  server-only `OPEN_BOUNCE_CONJURING_STAGE` exec on the same days (the pack's
  `Server/NewActivityExec.json` lists 1, 3 and 5 for chapters 1 to 3); the chapter `openDay`
  stands in, as `channeller_slab.rs` does. The daily refresh resends the info.
- The info lists an open chapter's watchers before the row's: opening, content not closed, the
  chapter's day reached. The content closes the day after `activityStayTime` (official's
  `CLOSE_BOUNCE_CONJURING_CONTENT` exec, day 11 on 5032) or at settle.
- Detail (official `toClient`): every chapter row with its open time (official
  `getBeginTimeByOpenDay` of its `openDay`) and best total, `content_close_time` the begin of day
  `activityStayTime + 1`, `is_content_closed`.
- `gallery_settled`: the opening bounce conjuring's chapter of the gallery, else nothing;
  `BounceConjuringSettleNotify` (chapter, total, every gallery player's settle info, whether it
  beat the best) to the player; a higher total becomes the best and resends the info. 7.2 has no
  command for the notify, so it is dropped there.
- `BOUNCE_CONJURING_SCORE` is a leaf: `report_score` steps a watcher whose p0 is the gallery and
  whose p1 the total reaches; its refresh (official `RefreshableServerWatcher`) counts an unmoved
  watcher from the opening activity's best of its gallery.
- The game seam (`seam/bounce_conjuring.rs`) takes 051's bounce conjuring `GallerySettled` for
  each gallery player still in the gallery's scene (official `onStop`'s `foreachPlayer`), reports
  the watcher, then calls `gallery_settled`. The settle info's player card and exhibition cards
  are not filled.
- Tests: the chapter watcher listing by day, the score watcher's gallery and least total, the
  best and the notify's new record flag, the refresh of a watcher added after the best, the
  detail's times and the close, no best without an opening activity.

### Region search plays and the water spirit kind (`region_search.rs`, `water_spirit.rs`)

Review fixes to FEA-173, against official 3.4. Official `BaseActivity::checkCondIsMeet` reads the
player's region search component for two base cond types, and `PlayerActivityComp` refreshes the
activities on each `RegionSearchFinishSearchEvent`. Official `WaterSpiritActivity` (Endora's
5020 in the 7.2 pack is `NEW_ACTIVITY_WATER_SPIRIT_CHALLENGE`) keeps the play it opened in its
schedule bin, deletes it when a later open adds another, and deletes it in `onClear`.

```rust
// region_search.rs
pub struct OpenRegionSearch { pub uid: Uid, pub play_id: u32, pub activity_id: u32,
    pub schedule_id: u32, pub replaces: Option<u32> }
#[derive(Resource, Clone, Copy, Default)]
pub struct RegionSearchFinishReads {
    pub play: fn(&World, Entity, u32) -> bool,          // official isPlayFinish
    pub search: fn(&World, Entity, u32, u32) -> bool,   // official isRegionSearchFinish
}
// cond.rs: CondCtx gains play_finished: &dyn Fn(u32) -> bool and
//          search_finished: &dyn Fn(u32, u32) -> bool, both over the reads
// lifecycle.rs
pub fn on_region_search_finished(world: &mut World, uid: Uid);  // the cond refresh
// water_spirit.rs
message WaterSpiritDetailBin { uint32 region_search_play_id = 1; }
```

- `FINISH_REGION_SEARCH` (`param[0]` the play) holds when 069's `play_finished` does, false with
  no param; `FINISH_REGION_SEARCH_LOGIC` (`param[0]` the play, `param[1]` the search) when
  `search_finished` does, false with fewer than two params. 7.2 uses each once, on Endora:
  5020008 (play 1001) and 5020003 (play 1001, search 10010101).
- `on_region_search_finished` runs on 069's `RegionSearchFinished` through the seam: the refresh
  and cond update `on_group_bundle_finished` ends with, no kind hook.
- The `WATER_SPIRIT_CHALLENGE` kind holds `region_search_play_id` in its detail. An
  `OPEN_REGION_SEARCH` exec on it records the new play and names the one held before, when another,
  as the open's `replaces`; 069 closes that one only once the new one opened, as official runs its
  delete only after the base add succeeded. A `CLOSE_REGION_SEARCH` of the held play forgets it.
  `on_settle` (settle and drop) closes the held play. Official closes it in `onClear`, at the next
  schedule's start; settle stands in, as official's settle updates the conds once more with the
  activity finished, so 5020001 expires and its expire exec closes play 1001 there.
  Agent pick: the detail takes the new play when the open is asked, so a refused open of another
  play still moves it (official keeps the old id); 7.2 has one play.
- The kind also holds the scene play its `OPEN_SCENE_MP_PLAY` exec opened (`scene_play_id`,
  field 2), but only once the seam answers the open with `ScenePlayOpened`: then the play held
  before closes and the new one is held, a refused open keeping the old one (official returns
  before touching it); a close of it forgets it, settle closes it (071 "Mp play and scene play",
  FEA-384).
- Not built: the water spirit's coins and phase, and its `checkCondIsMeet` override
  (`FINISH_WATER_SPIRIT_PHASE`).
- Tests: the two cond types over the reads; a finished search and play meeting their conds on
  the finish; the replaced play named once, not for the same play; settle closing the held play
  once; a closed play not closed again; another kind replacing and closing nothing.

### Scene mp play activated cond (`cond.rs`, `mp_play.rs`, build-first sprint, FEA-384)

```rust
// mp_play.rs; until the seam installs it no play reads activated
#[derive(Resource, Clone, Copy)]
pub struct ScenePlayReads {
    pub activated: fn(&World, Entity, u32) -> bool, // official getPhase() == Activated
}
// cond.rs: CondCtx gains scene_play_activated: &dyn Fn(u32) -> bool over the read
```

- `SCENE_MP_PLAY_ACTIVATED` (`param[0]` the scene play id) holds while the player's own scene
  play of that id is in the activated phase, as official 3.4 `BaseActivity::checkCondIsMeet`
  (`findScenePlayPtr` of `param[0]`, then `getPhase() == Activated`): no play, an open or a
  closed one, an unreadable id or no param read false. The game seam answers from 071's scene
  play records on the player, so the read is the same in any world.
- 7.2 uses it twice: Dragonspine's 3001203 (play 3, with day 10 and quest 4121314; its meet exec
  opens play 3, its expire exec closes it) and 5020's 5020010 (play 4, with day 1 and quest
  4142110; its meet exec opens play 4, no expire exec).
- Expire path, as official: a play's phase change re-reads no cond (official `openScenePlay` and
  `closeScenePlay` raise no event); the next cond pass (a quest finish, level up, daily refresh,
  login or calendar change) does. Once the cond's own open moves the play to `Open`, that pass
  expires it: Dragonspine's expire exec closes play 3 there, as official's data and code do;
  5020010 only expires, and the water spirit keeps play 4 until its settle or 5020001's expiry
  closes it. An activity ending expires a met cond at settle like any other, so 3001203's close
  runs then too.
- Order: official `internalUpdateAllConds` runs each cond's execs before reading the next, so
  3001204's activate can meet 3001203 in the same pass. Here two things hold it back a pass: a
  pass reads every cond before its execs run, and a scene play exec goes out as a queued
  `ToggleScenePlay` that the seam applies only at settle. So 3001203 meets on the pass after the
  one that activated play 3; applying each cond's execs before the next read would not change
  that while the activate still waits for settle.
- Tests: the item reads only a play still activated; an activated play meets the cond, which opens
  it, and the pass after the play moved on expires it and runs its close; the activity ending
  expires a met cond and closes its play; the seam's read holds only between activate and open.

### 7.2 day execs (`Server/NewActivityExec.json`, FEA-384)

Nothing runs them, by design. Official 3.4 has no day exec runner: an exec that fires on an
activity day is a cond row whose cond is `NEW_ACTIVITY_COND_DAYS_GREAT_EQUAL` (3.4
`NewActivityCondData` type 12, as 2001304 on day 15 or 5067001 to 5067006 on days 1 to 6), and
`BaseActivity::updateCond` runs its `meet_exec` through `execActionVec` when it turns met. Every
7.2 day exec repeats a meet exec of such a cond of its activity (2001's day 15 close is 2001304,
3001's is 3001105, 5020's day 1 activate is 5020001), and the cond pass here already gives what
a runner would: once per cond, the met state saved on the record across relogs and restarts, and
a late first pass meeting each such cond whose day has passed. A runner beside it would run each exec
twice (a second mail, a second quest accept). `day_execs` stays loaded for crystal link, whose
level opens read their day from it; a level already open stays open, so its cond's open beside
it changes nothing.

### Cond expiry at settle and the owner's own world reads (`cond.rs`, `lifecycle.rs`)

Official `BaseActivity::settle` runs `internalUpdateAllConds` before anything else, and
`checkCondVecIsMeet` answers false for a finished activity, so every met cond of the activity set
expires there and runs its `expireExec`; the kind's `onSettle`, the watchers and the rest follow.
Official `processIsOngoingActivity` settles an unsettled record whose schedule changed before the
new one is created; `checkCondVecIsMeet` answers false there only when the old schedule has ended.

```rust
// cond.rs
enum Reading { Live, Finished }   // Finished: no cond holds, as official on a finished activity
fn evaluate(world: &World, player: Entity, activity: ActivityId, reading: Reading)
    -> Vec<(ActivityCondId, CondState)>;
pub(crate) fn expire_record_conds(world: &mut World, player: Entity, activity: ActivityId,
    notify: Notify);   // evaluate(Finished), then apply_changes
/// What `update_record_conds` and `expire_record_conds` share: store, emit, exec, notify.
fn apply_changes(world: &mut World, player: Entity, activity: ActivityId,
    changes: &[(ActivityCondId, CondState)], notify: Notify) -> bool;
```

- `settle_activity` runs `expire_record_conds` first, then the kind's `on_settle`, the release
  and `Settled`, as official. Its notify follows the refresh: silent at login, sent otherwise.
  `drop_record` runs it the same way before the kind's `on_settle` when the dropped record is
  still open and its schedule has ended (`end <= now`); a record replaced inside its window keeps
  its conds as they are. With 7.2's Endora, 5020001 expires at settle and
  its expire exec closes play 1001 and cancels quest 41421; the water spirit
  kind's own close then finds no play held.
- Deviation, held until home: `GROUP_BUNDLE_FINISHED`, `FINISH_REGION_SEARCH` and
  `FINISH_REGION_SEARCH_LOGIC` read 069's world-owner parts, which load only in the player's own
  world, where official reads the player's own components wherever the player is. Reading them
  as false abroad would expire met conds wrongly, so `evaluate` holds a cond with one of these
  items while the player is a guest: neither met nor expired there, read again at home. A
  finished record still expires them at settle, as official checks the finish first.
- Tests: settle expires exactly the met conds, runs their expire execs, emits the changes and
  notifies; an expiring cond's exec closes its region search play with no kind hook; a newer
  schedule after the old one ended expires its conds before they meet again, one inside the old
  window leaves them alone; a guest's recheck holds a met region search or bundle cond that the
  same reads at home expire; a guest's settle still expires it.

### Activity ability groups (`ability_group.rs`, agent, FEA-369, build-first sprint)

Read against official 3.4 `AsterActivity::initAbilityGroup` and `clearAbilityGroup`, the only
activity reading `findAbilityGroupRuleConfigVecByActivityId`: each of the activity's
`ActivityAbilityGroupExcelConfigData` rows adds its `abilityGroup` for its `avatarId` through
`addAvatarFilterAbilityGroup` (044), then one `tryRefreshAbilityGroup`. It runs on `onStart`
and on `onLogin` of an opening record (the groups are runtime only), and `clearAbilityGroup` on
`onSettle`. The base runs it for every kind, so a kind whose rows name groups for avatars gets
them without code of its own; Aster's rows are the 3.4 ones.

```rust
// ability_group.rs
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AbilityGroupChange { Attach, Detach }
/// The seam runs it through world-ability's avatar filter (official `addAvatarFilterAbilityGroup`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeActivityAbilityGroups {
    pub uid: Uid,
    pub change: AbilityGroupChange,
    /// The activity's rows naming both, in `index` order.
    pub groups: Vec<(AvatarId, String)>,
}
impl Intent for ChangeActivityAbilityGroups {}
pub(crate) fn attach(world: &mut World, player: Entity, activity: ActivityId);
pub(crate) fn detach(world: &mut World, player: Entity, activity: ActivityId);
```

- A row needs both a group and an avatar. Fleur fair's rows (2003) name no avatar and are drawn
  by index in its multistage play (051). The dragonspine's (3001) name a weapon and feed
  official's guid filter (`addGuidFilterAbilityGroup`, for the weapon's holders), not built.
  Official Aster files a row without an avatar under avatar 0, which no avatar matches, so
  skipping it changes nothing; official's MP play join (`base_scene_play_battle`) gives such a row
  to every avatar instead, and is not this path. No intent goes out for an activity without such
  rows.
- `open_activity` attaches after the kind's `on_start`; each login hook pass (`on_login`, and
  `refresh_all` for a login before the first calendar) attaches before the kind's `on_login`, as
  official `onLogin` calls `initAbilityGroup` first; `settle_activity` and the drop of an open
  record detach before the kind's `on_settle`, as official `onSettle` clears first. A login after
  an attach in the same pass is refused by 044 as held, as official logs the duplicate.
- Official Aster's login skips the add once its own content closed (`is_content_closed_`), so a
  relog after `CLOSE_ASTER_CONTENT` and before the settle keeps no groups. The base cannot read a
  kind's detail, so `ActivityKind::content_closed` (`|_, _, _| false` in `base`) answers for it,
  and the login hook pass adds no groups for a record whose kind says closed; `aster.rs` reads
  its detail's `is_content_closed`. A close the Aster login itself catches up on (a met
  `CLOSE_ASTER_CONTENT` the save never ran) is read after the add, so that login still adds them.
  Official closed Aster also skips `BaseActivity::onLogin`, so the same hook keeps `on_spawned`
  from adding the record's row watchers back; their saved progress stays dormant.
- The seam (`seam/activity.rs`) executes the intent with 044's `attach_avatar_ability_groups`
  or `detach_avatar_ability_groups` on the uid's player.
- Data: the 7.2 rows carry `avatarId` but not the server column `abilityGroup`; the pack seeds it
  from official 3.4 on rows 1 to 12: `ActivityAbility_Aster_SpecialAvatarDamageUp_60` on activity
  2001's rows 1 to 9 (the group defined in the pack's `AbilityGroup_Activity_Aster.json`) and
  `ActivityAbility_DragonSpine_WeaponLv01` to `Lv03` on activity 3001's weapon rows 10 to 12. A
  later activity's names are server data (`079#activity-ability-group-names`).
- Tests (`ability_group.rs`): an activity's start attaches its named rows' groups, skipping
  rows without a group or an avatar; a login attaches them again for an opening record; a settle
  detaches them; a record dropped for a newer schedule detaches them; an activity without rows
  sends nothing. `aster.rs`: a login after the content closed adds no groups and no row
  watchers. The seam call is wiring (in-game check under FEA-369).

### Web events (`h5_activity.rs`, agent, FEA-381, build-first sprint)

Official 3.4 `PlayerH5ActivityComp` and `H5Activity`: web events open by schedule and own their
`H5ActivityWatcherExcelConfigData` watchers (kind `H5Activity`); the web page reads the progress,
the server only keeps it. The schedules were the ops database table
`t_h5_activity_schedule_config`, so they come from an optional pack overlay the game reads itself,
as the op activity ones do (`079#web-event-schedules`).

```rust
// open-shen-resources excel/h5_activity.rs, ActivityTables::h5
pub enum H5ActivityCond { PlayerLevel(u32), RegisterTimeGreatEqual(LocalTime), DayCountGreatEqual(u32) }
pub struct H5ActivityRow { pub h5_activity_id: u32, pub cond_comb: LogicType,
    pub cond_list: Vec<H5ActivityCond>, pub watcher_ids: Vec<u32> } // ids filled at load
pub struct H5ActivityWatcherRow { pub id: u32, pub h5_activity_id: u32, pub cond_comb: LogicType,
    pub cond_list: Vec<H5ActivityCond>, pub is_daily_refresh: bool,
    pub trigger_config: TriggerConfig, pub progress: u32 }
// Server/H5ActivitySchedule.json, key scheduleId; contentCloseTime absent closes at endTime
pub struct H5ActivityScheduleRow { pub schedule_id: u32, pub activity_id: u32,
    pub begin_time: UnixMillis, pub end_time: UnixMillis, pub content_close_time: UnixMillis,
    pub prefab_path: String, pub url_cn: String, pub url_os: String, pub is_entrance_open: bool }
pub struct H5ActivityTables { pub activities: Table<H5ActivityRow>,
    pub watchers: Table<H5ActivityWatcherRow>, pub schedules: Table<H5ActivityScheduleRow> }
// feature-activity h5_activity.rs: official H5Activity, by schedule id
pub(crate) struct H5Activity { activity_id: u32, last_refresh: UnixMillis, finished: BTreeSet<u32>,
    progress: BTreeMap<u32, u32> } // official h5_activity_watcher_progress_map_
#[derive(Component)] pub(crate) struct H5Activities(BTreeMap<u32, H5Activity>);
```

Rules (official 3.4):

- Load (`H5ActivityExcelConfigMgr::rewriteConfig`, `checkH5ActivityExcelConfig`,
  `rewriteH5ActivityCondConfigVec`): padding conds are dropped; a level or day count param that is
  not a number, a register time that is not `YYYY-MM-DD HH:MM:SS`, an unknown cond type, an
  activity id past 2000, a day count cond on an activity row, or a watcher of an activity with no
  row fails the load. Each activity lists its watchers by id.
- Schedules (`loadDbH5ActivityConfig`, `rewriteDbH5ActivityConfig`, `checkDbH5ActivityConfig`): a
  zero begin or end, a content close before the begin or after the end, an activity with no row,
  or two schedules of one activity whose `[begin, content close)` windows overlap fail the load.
  Ended rows are kept (official drops none).
- Refresh (`refreshH5ActivityComp`): each record refreshes first; then every schedule with
  `begin <= now < end` whose activity row's conds hold is wanted; records of other schedules go
  (their watchers already went at the content close); a wanted schedule without a record gains one
  and refreshes. Deletes run before adds, so a record still open re-adds a watcher another record
  of its event dropped. A one-shot wall timer goes at the next begin, end or content close after now when
  it is within a day. It runs at login (no notify; the burst sends it), on the timer and a level
  up (`H5ActivityIdsNotify` only when a record was added) and at the daily refresh (the notify
  always).
- A record's refresh (`H5Activity::refreshH5Activity`): before its begin or from its content
  close every watcher of the activity is deleted. Otherwise, with `last_refresh` on an earlier
  reset day (player-core's `DailyRules`, as `op.rs`), each `isDailyRefresh` watcher is deleted and
  forgotten as finished, its kept progress with it; a watcher whose conds fail is deleted; a
  watcher whose conds hold, not finished and not live is added at the record's kept progress
  (061's `add_from`, official `addWatcher`'s initial progress). `last_refresh` becomes now.
- Load (`PlayerH5ActivityComp::init`, `H5Activity::init`): each record takes its activity id from
  its schedule row. A record whose row left the pack is dropped (official) and its activity's
  watchers deleted with it (agent: official leaves them); the login refresh does both, as only it
  holds the watchers.
- Conds (`checkH5ActivityConds`, combined by the row's `condComb`): player level at least the
  param; register time at least the param (the region's time zone); day count: the reset days
  since the schedule's begin at least the param less one (no record, as for an activity row,
  is unmet).
- Progress (`onWatcherProgressUpdate`, `recordWatcherProgressBeforeContentClose`): for each
  record of the progressed `H5Activity` watcher's activity, before the content close and not yet
  finished, the progress is kept in the record; at its target the watcher is deleted, remembered
  as finished, its kept progress dropped, and the server logs it. After a record's content close
  the watcher is deleted; another record still open keeps its progress and re-adds it at the next
  refresh, as official.
- `H5ActivityIdsNotify` (base 797; the 7.2 client has no command id, so the gate drops it) in the
  login burst at rank 5500: each record's schedule id to activity id, with the red dot timestamp.
- `GetAllH5ActivityInfoReq` (base 2004) answers each record's schedule, its activity, window,
  prefab, the `url_os` link (official picks `url_cn` only on an internal server) and entrance
  flag, with the red dot timestamp (`getAllH5ActivityInfo`). The 7.2 `H5ActivityInfo` maps no
  schedule or activity id.
- Departure: official `onDailyRefresh` notifies the ids twice when a record opens at the reset
  (once from the refresh, once after it); here once, as the 7.2 client has no command id for it.
- Red points (`red_point.rs`, FEA-400; official `refreshRedPoint`, `checkAndNotifyRedPointChange`,
  `trySetUpRedPointTimer` and `checkRedPointOnPlayerLevelup` over `DbRedPointConfigMgr`): the ops
  table `t_red_point_config` comes from the optional `Server/RedPointConfig.json`
  (`RedPointConfigRow { id, red_point_type, content_id, player_level, trigger_time, expire_time,
  is_daily_refresh, daily_refresh_second }` on `H5ActivityTables::red_points`,
  `079#ops-red-points`); a zero or empty window, a daily second without the daily flag or past
  86399, or a repeated id fails the load (official `loadDbRedPointConfig`). A point is open in
  `[trigger, expire)`. Login keeps its time as the last check and arms a one-shot wall timer at
  the next change (a trigger or expire after now, or the next daily refresh second of an open
  daily point) when it is less than a day away; it sends nothing. The timer and the daily refresh
  run the check: each open daily point whose refresh second passed since the last check shows,
  then each trigger in `(last, now]` shows and each expire hides its point (the later wins), kept
  only when the player's level reaches the point's; a non-empty `UpdateRedPointNotify` (7692 on
  7.2) lists `{red_point_type, is_show, content_id}` by id. The last check becomes now and the
  timer is rearmed. A level up from `old` to `new` shows every open point with
  `old < player_level <= new`. Agent picks: the daily refresh second counts from the region's
  local midnight (official `getTimeDay` in the server's zone), and a daily refresh with no login
  check yet sends nothing (official login runs `onLoginDailyRefresh`, a separate hook the H5
  component does not override, so its red point check never runs at login). On a DST fold the
  next daily refresh is the second pass through its local time, so the timer still fires on the
  day's change.
- Not built: the GM's `getPlayerMemH5ActivityData`, official `onRedPointConfigChange` (an ops
  table reload; the pack does not reload) and the ops push `onUpdateRedPointByMuipNotify`.
- Tests: resources `h5_activity.rs` (the rows, the load checks, the schedule checks); feature-activity
  `h5_activity.rs` (open and closed schedules, the day count cond, finishing, the daily refresh,
  the content close, the timer's notify, the burst, the request, a relog, the golden bytes, a
  schedule opening in another's closed tail, a schedule gone from the pack, the event re-read at
  load); player-watcher `add_from`.
  In-game: QST-160 (5002005) and QST-167 (5003020) with a pack row, FEA-381.

### Login banner and the rerun kinds (agent, b157, build-first sprint)

Read against official 3.4 `BaseActivity::onLogin`, `checkAndTryNotifyBanner` and
`tryNotifyBanner`, `NewActivityExcelConfigMgr::rewriteExecConfig`, and the 3.4
`MusicGameActivity`, `SumoActivity` and `PhotoActivity` with their config managers.

```rust
// cond_exec.rs
pub(crate) fn resend_banner(world: &mut World, player: Entity, activity: ActivityId);
// lifecycle.rs, a rank 2300 burst hook after the schedule and the Stygian Onslaught lists
pub(crate) fn notify_login_banners(world: &mut World, player: Entity);
// lifecycle.rs, on a player whose login hook ran before the world's first calendar
pub(crate) struct BannersAtBurst;
// cond_exec.rs, whether a meet exec of the activity's conds is one `keep` picks
pub(crate) fn any_meet(world: &World, activity: ActivityId, keep: fn(&CondAction) -> bool) -> bool;
// music_game.rs, sumo.rs, photo.rs
pub(crate) const KIND: ActivityKind;
pub(crate) fn unlock_music(world: &mut World, player: Entity, activity: ActivityId, music: u32);
pub(crate) fn open_stage(world: &mut World, player: Entity, activity: ActivityId, stage: u32);
pub(crate) enum PhotoChange { Open, Close }
pub(crate) fn change_positions(world: &mut World, player: Entity, activity: ActivityId,
    positions: &[u32], change: PhotoChange);
// resources: SumoTables { stages } (ActivitySumoStageExcelConfigData, `stages_of`),
// PhotoTables { positions } (ActivityPhotographPosExcelConfigData),
// MusicInfoRow::watcher_list, and the four exec names below.
```

- Login banner (FEA-391): official `onLogin`, for an opening record not settled, ends with
  `checkAndTryNotifyBanner`: when a cond whose meet list carries `ACTIVITY_BANNER_NOTIFY` is met,
  or one whose expire list carries it is expired, `tryNotifyBanner` sends `ActivityBannerNotify`
  again unless the banner was cleared (official files each such cond under the activity owning
  it at config load; here the record's own conds are read). It runs after each opening kind's
  login hook; on a fresh login those sends are dropped, so the burst resends at rank 2300 after
  the schedule, and a world whose calendar lands after the login runs it with the held-back
  login hooks (a record that calendar opened ran its execs already). A login hook that runs
  before the world's first calendar marks the player `BannersAtBurst`: until its burst, no banner
  goes out (the held-back hooks' and the opening execs' alike), and the burst drops the mark
  and resends them, so a calendar landing between the hook and the burst (the born screen) sends
  one banner, after the player data.
- Which reruns get a kind: Sumo 5040, 5076 and 5094; Photo 5068 and 5108; Music game 5050
  and 5072. Each reran at least once (two or three activity rows of the type, each with its own
  cond rows), so none is a one-off. Every kind is the smallest official behaviour its cond rows
  need: their exec, their cond, the detail. The requests are not built (below).
- Music game (FEA-395): `UNLOCK_MUSIC_BY_MUSIC_GAME_ACTIVITY` (`param[0]` a `MusicInfoConfigData`
  id) unlocks each level of the song (the 7.2 rows' 0 padding skipped) and resends the info; a
  song without a row unlocks nothing. Official `onWatcherFinish`: a finished watcher with an
  easier one before it in its song's `watcherList` steps that one by 1 when it is unfinished and
  a `FLEUR_FAIR_MUSIC_GAME_REACH_SCORE` watcher; a watcher with none (a song's first, or none of a
  song's) sets `all_cond_levels_finished` once every cond watcher is finished, which
  `FINISH_MUSIC_GAME_ALL_LEVEL` reads. Official's cond watchers are the first watcher of every
  song row; the 3.4 rows were only 5072's seven, while the 7.2 rows add other activities' songs,
  so the songs whose watchers the activity row lists stand in (equal on the 3.4 rows). An
  activity none of whose watchers starts a song (5050 in 7.2) has no cond watcher and never sets
  the flag, as official's set never holds 5050's. The detail lists each record by music basic id
  (`MusicGameDetailBin`, field 1; the flag field 2).
- Sumo (FEA-396): `onPreStart` lays out every `ActivitySumoStageExcelConfigData` row of the
  record's schedule, closed (official `findScheduleStageIdVec`); `OPEN_SUMO_STAGE` (`param[0]`)
  opens a laid-out stage and resends the info, another id is logged. The detail sends each stage
  with its open time from its `openDay`, its best score, and the saved difficulty and last stage
  (`SumoDetailBin`). The 7.2 client and official 3.4 hold stage rows for schedule 5094001 only,
  so 5040 and 5076 lay out no stage and their opens are logged, as official 3.4 does.
- Photo (FEA-397): `onPreStart` lays out the positions of the activity's
  `ActivityPhotographExcelConfigData` row. The 7.2 table holds one later activity's row and its
  position list has no readable name, so the positions whose `watcherId` the activity row lists
  stand in (equal to official 3.4's 5108 row; 5068 had no row in 3.4 and gets its fourteen).
  `OPEN_PHOTO_POS_ID` opens each listed position and resends the info; a position the record does
  not hold stops the exec there with no info, as official. `CLOSE_PHOTO_POS_ID` unloads each
  position's held group link bundle (forced) and resends the info, leaving the position open, as
  official. `FINISH_PHOTO_POS_ID` holds when every listed position is held and finished. The
  settle closes the content once (official `closeContent`): the flag is kept and every bundle of
  the schedule unloads. The detail lists each position by id with its open time from its
  `openDay`, the bundle's hint group position as its center (official `findCenterByPosId`), and
  the content flag; a daily refresh resends the info.
- Photo activities newer than 3.4 (5201, 5205, 5279, 5285, 5350): official 3.4 never ran them, so
  the kind applies only to an activity one of whose conds' meet lists carries
  `OPEN_PHOTO_POS_ID` (`any_meet`). Any other runs as the base, as before the kind: no positions
  laid out, no detail, no daily info, no content close or bundle unload at settle, and
  `FINISH_PHOTO_POS_ID` is left to the base. The 7.2 position table gives their positions,
  bundles and `openDay`s but not what opens a position, so how they open is missing
  (079 "Photo positions of later photo activities").
- Records opened before these kinds (agent pick, not official): official lays a record out only
  at `onPreStart`, and a met cond's kind execs do not replay. Each kind's login hook (official
  `onLogin`'s slot) lays out a record whose detail holds no stage, position or song, then runs
  the matching meet exec of every met cond (`met_actions`: `OPEN_SUMO_STAGE`, `OPEN_PHOTO_POS_ID`,
  `UNLOCK_MUSIC_BY_MUSIC_GAME_ACTIVITY`), as the coin collect kind catches up. A laid-out record
  is left alone; one whose schedule has no rows is laid out again, empty, at each login.
- Not built: the music game's start and settle requests and UGC, sumo's team save, dungeon entry,
  switches, restarts and galleries (none of their requests has a 7.2 command id; see "Stubbed
  kinds, part 4"), sumo's watcher list (official lists only open stages' watchers and the overall
  row's global watcher; the base lists the row's), and photo's `PhotoActivityClientViewReq` and
  `PhotoActivityFinishReq` (the view registers a position's bundle, the finish marks it finished
  and reports its watcher). Until the finish is built, `FINISH_PHOTO_POS_ID` never meets.
- Tests: feature-activity `the_login_burst_resends_the_banner_of_a_met_cond_carrying_it`,
  `an_expired_cond_resends_the_banner_only_through_its_expire_list`,
  `a_cleared_banner_is_not_resent_at_login`,
  `a_calendar_landing_between_the_login_hook_and_the_burst_sends_one_banner`, the new rows of
  `each_run_exec_reads_its_params` and `an_exec_the_base_cannot_run_or_read_is_refused`;
  `music_game.rs`, `sumo.rs` and `photo.rs` (5350's shape in
  `a_photo_activity_whose_conds_open_no_position_runs_as_the_base`, the held records in
  `a_record_held_from_before_its_*`); resources `a_stage_reads_its_7_2_shape`,
  `a_schedule_finds_only_its_own_stages_by_id`, `a_position_reads_its_7_2_shape`, the music row's
  watchers and the exec names. In-game: FEA-391, FEA-395, FEA-396, FEA-397.

### Activity coin map (`activity_coin.rs`, b187, build-first sprint, FEA-339)

Read against official 3.4 `PlayerItemComp::addVirtualItem` and `subVirtualItem`,
`NewActivityExcelConfigMgr::findActivityIdByCoinType` and `BaseActivity::setInitialGeneralCoin`.
The 7.2 client checks a priced avatar pick against `ActivityInfo.activity_coin_map` (7.2 field
1208) of the activity owning the cost's coin and sends no request when short, so each coin on
player-core's `ActivityCoins` has to show in its owner's info.

```rust
// resources, NewActivityRow
#[serde(rename = "activityCoinIdList")]
pub coins: Vec<ItemId>,
// activity_coin.rs
pub(crate) fn owned_coins(row: &NewActivityRow, held: impl Fn(ItemId) -> u32) -> BTreeMap<u32, u32>;
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent);
```

- Owner, as official: 115 belongs to `NEW_ACTIVITY_SEA_LAMP_NEW` (1302), 127 and 128 to
  `NEW_ACTIVITY_BLITZ_RUSH` (2001), 137 and 139 to `NEW_ACTIVITY_SEA_LAMP_2_4` (2402), each the
  class `addVirtualItem` routes it to; every other coin to the activity whose
  `activityCoinIdList` holds it (official general coins: 151 and 152 on 2017, 190 on 2045,
  `NEW_ACTIVITY_LANTERN_RITE_V6`, code 6303, the activity type the 7.2 client looks 190 up on).
- `owned_coins`: every `ActivityCoins` coin the row owns, at its held count or 0, as
  `setInitialGeneralCoin` lists each coin of the row from the start. `activity_info` fills it
  into `activity_coin_map` before the kind's `coins`, which win on a shared key; every info send
  (the login list, `ActivityInfoNotify`, the settle and schedule refresh) goes through it.
- `on_player_event`: an `ItemsObtained` or `ItemsLost` carrying an `ActivityCoins` coin sends
  `ActivityCoinInfoNotify` for each opening activity that owns it, as official `addActivityCoin`
  and `subActivityCoin` do with their notify flag.
- Not changed: the counter stays one per player, so it is not cleared when its activity ends and
  a grant while the owner is closed still lands (062 Tasks, "Activity token spend").
- Tests: resources `a_row_reads_the_coins_it_owns`; feature-activity
  `a_typed_coin_belongs_to_its_class_and_a_listed_coin_to_its_row`,
  `the_owner_s_info_carries_its_held_coins`,
  `a_grant_or_a_payment_of_an_owned_coin_notifies_the_owner`,
  `a_coin_no_open_activity_owns_notifies_nothing`,
  `every_activity_coin_has_a_7_2_owner_and_the_client_s_lookup_owners_hold_theirs` (real pack).
  In-game: FEA-339.
- This notify is the only one: player-core sends no prop or store notify for these coins, and
  the 7.2 client reads 190 and 168 from the coin map of the open activity of their type (055
  "Store notifies and their order").

## Persistence

One part, `feature-activity/activities`, scope `Player`, schema 1, on the player entity; `changed`
is `changed_on_root::<Activities>`. `ActivityCalendar` and `ActivityIndex` are runtime only.

```proto
// crates/open-shen-feature-activity/proto/save.proto, package open_shen.feature_activity
message ActivitiesCompBin { repeated ActivityRecordBin records = 1; }   // ascending activity id
message ActivityRecordBin {
  uint32 activity_id = 1;
  uint32 schedule_id = 2;
  uint32 phase = 3;                     // 1 open, 2 settled
  uint64 begin_ms = 4;
  uint64 end_ms = 5;
  repeated CondStateBin conds = 6;      // ascending cond id
  repeated uint32 taken_watchers = 7;
  uint32 score = 8;
  repeated uint32 taken_score_rewards = 9;
  bool open_anim_played = 10;
  bool banner_cleared = 11;
  uint32 start_world_level = 12;
  uint32 selected_avatar_reward = 13;
  bytes detail = 14;
  repeated CondOverrideBin cond_overrides = 15;   // set_cond_state, ascending cond id
  repeated uint32 push_tips = 16;                  // recorded push tips ids, ascending
  map<uint32, uint32> quest_contents = 17;         // official quest_content_map_
  repeated uint32 activated_sales = 18;            // official activated_activity_sale_set_
  bool notify_mail_sent = 19;                      // official is_notify_mail_sent_
}
message CondStateBin { uint32 cond_id = 1; uint32 state = 2; }   // 1 unmet, 2 met, 3 expired
message CondOverrideBin { uint32 cond_id = 1; bool active = 2; }
```

Modelled on the official `ActivityBin`. A record for an activity id the pack no longer has is
kept and written back unchanged (agent), so a pack downgrade loses nothing. The messages are
entered in the crate's own `proto/schema.lock` (one lock per package, 010).

A second part, `feature-activity/exhibitions`, scope `Player`, schema 1, holds `Exhibitions`
(official `PlayerExhibitionCompBin`); `changed` is `changed_on_root::<Exhibitions>`. Values of
ids this build does not know are kept as written.

```proto
message ExhibitionsCompBin { repeated ExhibitionBin exhibitions = 1; }   // ascending id
message ExhibitionBin { uint32 id = 1; uint32 replaceable = 2; uint32 accumulable = 3; }
```

Two more parts, scope `Player`, schema 1, each on the player entity with `changed` on its
component: `feature-activity/sign-ins` holds `SignIns` (official `PlayerSignInCompBin`) and
`feature-activity/op-activities` holds `OpActivities` (official `PlayerOpActivityCompBin`); a
record of a schedule the pack no longer opens is dropped at the next refresh, as official.

```proto
message SignInsCompBin { repeated SignInRecordBin records = 1; }             // ascending schedule id
message SignInRecordBin { uint32 schedule_id = 1; uint32 sign_in_count = 2;
  uint64 last_sign_in_ms = 3; repeated uint32 reward_days = 4; }            // days in claim order
message OpActivitiesCompBin { repeated OpActivityRecordBin records = 1; }     // ascending schedule id
message OpActivityRecordBin { uint32 schedule_id = 1; uint32 use_bonus_count = 2;
  uint64 last_refresh_ms = 3; uint32 bonus_drops = 4; }
```

## Events and intents

Published (events, mechanism 1): `ActivityStarted { uid, activity_id, schedule_id }`,
`ActivitySettled { uid, activity_id, schedule_id }`, `ActivityCondChanged { uid, activity_id,
cond_id, state }`, `ActivityPlaySettled { uid, activity_id, outcome, score }`,
`ActivityTriggerUpdated { uid, activity_id, key }`.

Pushed (intents, mechanism 2): `StartGallery { uid, gallery_id }` (this crate);
`player_core::intent::EnterDungeon` (player-core). Kinds push them; the base pushes only
`ChangeActivityAbilityGroups { uid, change, groups }` ("Activity ability groups"), which the
game seam executes with 044's avatar filter.

Consumed: `QuestStateChanged` and `QuestGlobalVarChanged` (058), `PlayerEventKind::{LevelUp,
DailyRefresh}` (054), `WatcherProgressed` (061); the `PlayerPhase::Login` hook (031).

Called by the game (mechanism 2 replies and seam routes): `apply_calendar` (036 glue, after
`R.multi.activity.global.get`, with the `Activity` entries only); `on_play_settled` (032 crossing
5, translating world-play's `GallerySettled` and world-dungeon's `DungeonSettled`);
`set_cond_state` (032's executor of 059's `SetActivityCondState`).

Rows for 032 to add: route `ActivityCondChanged` to a `QuestFacts.activity_conds` fact writer,
and `ActivityStarted` and `ActivitySettled` to writers of 058's `QuestFacts.activity_open` and
`activity_ended`, keyed by the event's `activity_id` (not its schedule id), the key 059's
`ACTIVITY_*` conds carry;
route `GallerySettled` and `DungeonSettled` to `on_play_settled`; executor for `StartGallery`;
executor for `SetActivityCondState` calling `set_cond_state`.
For 036: an `Activity` `CalendarEntry` maps one to one onto `ActivityEntry` (`id` to
`schedule_id`, `ref_id` to `activity_id`, `conditions` to `open_conds`); `origin` and `kind` are
dropped, and its `payload` stays empty.

## Packets

Handled: `GetActivityInfoReq`, `ActivityTakeWatcherRewardReq`,
`ActivityTakeWatcherRewardBatchReq`, `ActivityTakeScoreRewardReq`, `ActivityBannerClearReq`,
`ActivitySelectAvatarCardReq`, `SignInInfoReq`, `GetSignInRewardReq`, `BonusActivityInfoReq`,
`GetBonusActivityRewardReq`, `ActivityTakeAllScoreRewardReq`, and on base commands no 7.2
client is known to send, `GetActivityScheduleReq` and `GetOpActivityInfoReq`. Stubbed
(`stubs.rs`, `ACTIVITY_CLOSE`): every other `*Req` of `cmd_activity.proto` with no designed
handler, for example `SeaLampFlyLampReq`, `SalesmanDeliverItemReq`, `StartEffigyChallengeReq`,
`FlightActivityRestartReq`.

Sent: `ActivityScheduleInfoNotify`, `ActivityInfoNotify`, `ActivityUpdateWatcherNotify`,
`ActivityCondStateChangeNotify`, `OpActivityStateNotify` and `OpActivityDataNotify` (the login
burst, then on a change), `OpActivityUpdateNotify` (a spent bonus), the matching responses.

Orderings: a watcher claim sends the item notifies, then any `ActivityCondStateChangeNotify`,
then the response. A calendar change sends
`ActivityScheduleInfoNotify` before the `ActivityInfoNotify` of each activity it opened or
settled.

## Data

| Table | 7.2 | Use |
|---|---|---|
| `NewActivityExcelConfigData` | present, named (`activityId`, `activityType`, `condGroupId`, `watcherId`, `dungeonIdList`, `activityCoinIdList`) | activity rows, 409 |
| `NewActivityCondExcelConfigData` | present, 3,063 rows; only `condId`, `cond` and `condComb` are present (`defaultState`, `isOnlyMeetOnce`, `meetExec`, `expireExec` are server-only and absent); the `param` key is obfuscated (`BGLJBDDGCPF` in the 7.2 dump), AstaPS reads it as `param` | cond groups; `param` read through a serde alias of the scrambled key |
| `NewActivityCondGroupExcelConfig` | absent, server-only (`079#activity-schedules-and-conditions`); read from the optional `Server/NewActivityCondGroupExcelConfigData.json` | `ActivityIndex::activity_conds`, the activity's evaluated conds |
| `NewActivityWatcherConfigData` | present, named | watchers, 4,740 |
| `NewActivityScoreRewardExcelConfigData` | present, named | score rewards |
| `NewActivityScoreLimitExcelConfigData` | present, 89 rows; `limitValue` scrambled (`EFOPAOLAGCL`, the row's one field besides `id` and `activityID`) | `ActivityTables::score_limits`, the `SET_SCORE_LIMIT` exec |
| `NewActivityPushTipsConfigData` | present, 226 rows; `pushTipsId` and `activityId` named | push tips, `push_tips::record` |
| `TreasureSeelieRegionExcelConfigData` | present, 6 rows, all schedule 5091001; `chestGroupId` scrambled (`BCOAHGHJBDM`) | 053's `GetTreasureSeelieDayByGroupId`, the treasure seelie kind's region groups |
| `ActivitySummerTimeFloatSignalExcelConfigData` | present, 60 rows, named (`Id`, `groupId`) | the summer time kind's groups |
| `EffigyChallenge`, `EffigyDifficulty`, `EffigyLimitingCondition` excel | present, 7, 28 and 134 rows, named | `start_effigy` and the effigy reads |
| `EffigyChallengeV2`, `EffigyChallengeV2Difficulty` excel | present, 4 and 4 rows; the overall table's highest difficulty is scrambled (`OMJKCLDNLGK`) | `start_effigy_v2`; the highest difficulty is the largest difficulty row id (4, the overall row's value) |
| `ChannellerSlabLoopDungeon`, `ChannellerSlabLoopDungeonDifficulty`, `ChannellerSlabLoopDungeonCondition` excel | present, 7, 12 and 85 rows; difficulty rows only for loop dungeons 5 to 7 | `start_slab_loop`, `slab_loop_limit_time` |
| `ChannellerSlabLevel`, `ChannellerSlabDungeon` excel | present, 9 camps (3 stages of one round) and 3 one-off dungeons | `slab_camp_reward`, the slab kind's camp groups |
| `ChannellerSlabChapterExcelConfigData` | present, 4 rows, named (`chapterId`, `openDay`) | the slab kind's stage open day |
| `ExhibitionListExcelConfigData` | present, 84 rows | not read; its `id`/`seriesID` pairs give `exhibition.rs`'s series rule |
| `ExpeditionChallengeExcelConfigData` | present, 7 rows, named (`id`, `groupId`, `unlockTime`, `rewardId`) | the expedition kind's daily challenges |
| `ActivityVintagePresentExcelConfigData` | present, 24 rows, named (`presentId`, `openOrder`, `openDay`, `groupIdList`, `rewardId`) | the vintage kind's presents |
| `VintageMarketBargainExcelConfigData` | present, 3 rows; all but `questId` scrambled (`OEOGFELFNOD`, `HEIFLGOBHPF`, `HMAMKCBOLJC`, placed by value) | the vintage market's bargain coins |
| `VintageMarketDealExcelConfigData` | present, 11 rows, named (`itemId`, `traderConfig`) | the vintage market's trader demands |
| `LuminanceStoneChallengeStageExcelConfigData` | present, 5 rows, named (`stageId`, `bundleID`, `dayIndex`) | the luminance kind's stage track |
| `Fungus`, `FungusCamp`, `FungusBase`, `FungusTrainingDungeon`, `FungusPlotDungeon` excel | present, 10, 5, 1, 10 and 6 rows, named | the fungus fighter kind (`fungus_fighter.rs`) |
| `Server/ActivitySchedule` | overlay, seeded empty (pack format 2.17) | pack calendar entries, read by multi (036) |
| `SignInCondExcelConfigData`, `SignInDayExcelConfigData`, `OpActivityExcelConfigData` | present, 21, 105 and 13 rows; the cond's total day count is scrambled (`JCDDGMCHOIN`); no day rows for configs 10014 to 10019 | sign-in conds and day rewards, op activity bonus counts (`op.rs`) |
| `Server/SignInSchedule`, `Server/OpActivitySchedule` | overlay, seeded empty (pack format 2.18) | sign-in and op activity windows, read by the game (`op.rs`) |
| `H5ActivityExcelConfigData`, `H5ActivityWatcherExcelConfigData` | present, 36 and 229 rows, named; every watcher's only cond is a day count of 1 | web events and their watchers (`h5_activity.rs`) |
| `Server/H5ActivitySchedule` | overlay, absent (`079#web-event-schedules`) | web event schedules, read by the game (`h5_activity.rs`) |
| `SignInPeriod`, `BonusActivity` excel | present | not read; stubs |

`Server/ActivitySchedule` row, key `scheduleId` (018 format):

```json
{ "scheduleId": 5072001, "activityId": 5072,
  "beginTime": "2026-01-01T00:00:00Z", "endTime": "2026-02-01T00:00:00Z" }
```

The official schedules lived in database tables (`t_activity_schedule_config`: schedule id,
begin and end time), so the 7.2 data has none: the table ships empty and the calendar is empty
until an operator sets entries through admin (036) or rows land (079). Multi serves each row as a
pack `Activity` entry, after the operator entries; an operator entry on the same schedule id
replaces it, and the game's `normalise` checks pack entries as it does operator ones. Content close times before the end (official `isContentClosed`) have
no source either; the end is used.

Activity type codes. `ActivityInfo.activity_type` is a number, so `NewActivityType` (a 003
`code_enum` in `open-shen-resources`' activity rows) needs a client code per type. Codes come from
the 3.4 server's `NewActivityExcelConfig.gen.cpp` (hk4e-sources); 82 of the 210 types in the 7.2
table have one, and they agree with Grasscutter's `ActivityType` where both list a type. The other
128 are recovered from the 7.2 client: the client's activity type enum is found by its member names
(the names are in the client metadata, Genshin-Reverse's 7.1 list is the starting point) and each
member's constant value read by static analysis, then checked in-game by scheduling one activity
of the type. A recovered code is a per-version client fact, so it is written in
Open-Shen-Protocol's `v72/client_codes.toml` with how it was read (009), and this crate reads it
from `open_shen_proto::client_codes("v72")`, filtered to family `"activity_type"` and matched by
the type's excel name (the client enum member name); it is never inferred from a neighbouring
type's code. Until a type's code is recovered it has no entry there, and `normalise` rejects its
entries with `NoClientCode`. Every type below runs as the base kind, none is designed. Each item is
the type without its `NEW_ACTIVITY_` prefix, its 3.4 code (`none` = to recover from the 7.2
client), and its row count in the 7.2 table; the group line says what those rows use (watcher
lists, dungeon lists, activity coins, a scene tag or terrain, conds), which is the base behaviour
each one gets:

- Watchers (62): `AGENTRECON` none/1, `ALCHEMY_SIM` none/1, `ANECDOTE` none/5, `ANIMAL_VIEW`
  none/2, `ARENA_CHALLENGE` 1402/4, `ASTER` 1100/1, `BARTENDER` 2502/1, `BLITZ_RUSH` 2001/1,
  `BOLTBUG_ABYSS` none/1, `BOUNCE_CONJURING` 1603/1, `BUOYANT_COMBAT` 1601/1, `CATCAFE` none/1,
  `CHANNELER_SLAB` 1502/2, `CHESS` 2002/1, `COIN_COLLECT` 3301/1, `COLLECT_UNDERWATER` none/1,
  `COOK_GAME` none/1, `CRUCIBLE` 2/2, `DIG` 2203/1, `ELECTROHERCULES_BATTLE` 3402/2,
  `FIND_HILICHURL` 1505/1, `FISHBLASTER` none/1, `FLEUR_FAIR` 1400/1, `FLIGHT` 10/1, `GACHA`
  2703/1, `GCG_AUTO_BATTLE_CARD` none/1, `GCG_FESTIVAL` none/1, `GCG_PVE` none/1,
  `GCG_PVE_INFINITE` none/1, `GCG_PVE_PUZZLE` none/1, `GEAR` 2802/1, `GRAVEN_INNOCENCE` 3000/1,
  `HACHI` 2302/1, `HIDEANDSEEK` 1504/2, `ISLAND_PARTY` 2803/1, `LUMINANCE_STONE_CHALLENGE` 2702/1,
  `LUNA_RITE` 2101/1, `MICHIAE_MATSURI` 2501/1, `MOONFIN_TRIAL` 2103/1, `MUSIC_GAME` 2202/2,
  `NATLAN_RACE` none/1, `PERSONAL_LIINE` 8/46, `PHOTO` 2603/7, `PHOTO_UNDERSEA` none/1,
  `PLANT_FLOWER` 2200/1, `POTION` 2400/1, `ROCK_BOARD_EXPLORE` 3102/1, `ROGUELIKE_DUNGEON` 2201/1,
  `ROGUE_DIARY` 2704/1, `SANDWORM_CANNON` none/1, `SEA_LAMP_NEW` 1302/1, `SORUSH_TRIAL` none/1,
  `SPICE` 2602/2, `SUMMER_TIME` 1600/1, `SUMMER_TIME_2_8` 2801/1, `SUMO` 2102/3, `TANUKI_TRAVEL`
  2401/1, `TIME_STOP_PHOTO` none/1, `UGC` 2503/1, `WATER_SPIRIT_CHALLENGE` 1403/1, `WIND_FIELD`
  3101/1, `WINTER_CAMP` 2301/1.
- Watchers, dungeons (52): `ACROBATICS_BATTLE` none/1, `AD_SHOOTING` none/1, `ARENA_CHALLENGE_V5`
  none/1, `AUTO_TIME_STOP` none/1, `BIRD_PIN_BALL` none/1, `BLADE_HEART` none/1, `BOMBER_DODOCO`
  none/1, `BOMBER_V3` none/1, `BULLET_HELL` none/1, `CHAR_AMUSEMENT` 3202/3, `COLOR_BALL` none/1,
  `CRYSTAL_LINK` 2601/3, `DIG_V2` none/1, `DIVERSITY_BATTLE` none/1, `DUEL_HEART` 3400/1,
  `EFFIGY_CHALLENGE_V4` none/1, `EFFIGY_CHALLENGE_V5` none/2, `ELECTROHERCULES_BATTLE_V3` none/1,
  `FISHING_JOY` none/1, `FUNGUS_FIGHTER_V2` none/1, `FUNGUS_FIGHTER_V3` none/1, `GAIN_BUFF` none/1,
  `GOAL_CHALLENGE` none/1, `HIDE_AND_SEEK_V4` none/1, `HUMAN_DRAGON_PUZZLE` none/1,
  `INSTABLE_SPRAY` 3001/2, `LEY_LINE_CHALLENGE` none/1, `LOST_SAMACHURL` none/1, `MAP_MARK` none/1,
  `MISTTRIAL` 1503/4, `MONSTER_CHESS` none/1, `MONSTER_CHESS_V2` none/1, `MONSTER_SNAP` none/1,
  `MULTI_CHARACTER_FIGHT` none/1, `MUQADAS_POTION` 3002/2, `MVM2` none/1, `NATLAN_ARENA` none/1,
  `NATLAN_DRAGON_PARTY` none/1, `NATLAN_DRILL` none/1, `ONE_SHOT` none/1, `PARTY` none/1,
  `QUICK_TIME_COMBAT` none/1, `RECHARGE_DISK` none/1, `SHORT_VIDEO` none/1, `SLIME_CANNON` none/2,
  `STAMINA_FIGHT` none/1, `TEAM_CHAIN` 3403/1, `TOWER_CHALLENGE` none/1, `TOWER_DEFENSE` none/1,
  `TPS_DEFENSE` none/1, `UGC_V2` none/1, `WATERGUN` none/1.
- Watchers, dungeons, coins (30): `ACTIVITY_AQUARIUM` none/1, `ADVENTURER_STATUE` none/1, `AKA_FES`
  none/1, `AUTO_CHESS` none/1, `BRICK_BREAKER` 3300/2, `BUBBLE_DRAMA` none/1, `CEREMONY` none/1,
  `EFFIGY_CHALLENGE_V2` 3203/1, `FAIRY_TALES` none/1, `FILMFEST` none/1, `HOLIDAY_RESORT` none/1,
  `JOURNEY` none/1, `LANTERN_RITE_V4` none/1, `LANTERN_RITE_V5` none/1, `LANTERN_RITE_V6` none/1,
  `LOLI_FRIEND` none/1, `LUNA_RITE_V2` none/1, `MIKAWA_FLOWER` none/1, `MONSTER_VS_MONSTER` none/1,
  `NAHIDA_BIRTH` none/1, `NODKRAI_TOUR` none/1, `PENUMBRA_ADVENTURE` none/1, `POETRY_FESTIVAL`
  none/1, `RAINBOW_PRINCE` none/1, `RANKED_MATCH` none/1, `SAVE_TEYVAT` none/1, `SNOW_RACE` none/1,
  `SUMERU_ADVENTURE_TRAINING` none/1, `THEME_PARK_SIM` none/1, `TRADE_SHOW` none/1.
- No conds (17): `BEYOND_INITIAL_ACTIVE` none/1, `BEYOND_WELFARE` none/1, `CHAR_MASTER_BROADCAST`
  none/1, `COOP` 1405/12, `DAOQI_ADVERTISEMENT` 1604/1, `GAMBLING_CHESS_FIGHT` none/1, `HOMEWORLD`
  1507/1, `MONSTER_BANNER_DRAKE_PRIMO_ROCK` 1501/1, `MONSTER_BANNER_EFFIGY_FIRE` 2003/1,
  `MONSTER_BANNER_EFFIGY_ICE` 1506/1, `MONSTER_BANNER_EFFIGY_WATER` 2104/1,
  `MONSTER_BANNER_PERPETUAL` 2004/1, `MONSTER_BANNER_RAIJIN` 2105/1, `PERSONAL_LIINE_2` 2005/1,
  `TRIAL_AVATAR` 4/1, `VESNA_QUEST` none/1, `VODYANITSA_QUEST` none/1.
- Conds only (15): `BLESSING` 1300/1, `BLESSING_V2` none/1, `DELIVERY` 9/1, `DRAGONSPINE` 1200/1,
  `ECHO_SHELL` 1602/2, `EFFIGY` 1202/2, `EXPEDITION` 1301/2, `FONTAINE_GATHER` none/1, `SALESMAN`
  3/1, `SALESMAN_MP` 1205/1, `SEA_LAMP` 1/1, `SIGNIN_COMPANION` 1404/1, `TREASURE_MAP` 1204/2,
  `TREASURE_SEELIE` 3003/1, `WEEK_ACTIVE` none/1.
- Banner, no play, no conds (8): `BEYOND_ANNIVERSARY_BANNER` none/1, `BONUS_AVATAR_BANNER` none/3,
  `MOONFIN_BANNER` 2204/1, `MUSIC_GAME_BOOK_BANNER` none/1, `NICOLE_BANNER` none/1,
  `QUICK_LAUNCH_BANNER` none/12, `SANDY_LAND_BANNER` none/1, `SKIN_BANNER` none/1.
- Dungeons (5): `BIRD_BALL` none/1, `COOPERATE_CHALLENGE` none/2, `MUSIC_PARTY` none/2,
  `SAURUS_1V3` none/1, `SNOW_BALL_FIGHT` none/1.
- Banner, no play (4): `GENERAL_BANNER` 2100/57, `INVITE_BANNER` none/1, `NEWBIE_PERMANENT_BANNER`
  none/2, `PERMANENT_BANNER` none/3.
- Banner, no play, watchers (4): `LIMITED_TIME_REWARD_AREA_BANNER` none/10, `MAIN_LINE_BANNER`
  none/12, `MUSIC_GAME_BOOK_LIMITED_TIME_BANNER` none/6, `TRIBAL_PERSONAL_LINE_BANNER` none/6.
- Watchers, coins (4): `GAMBLING_CHESS` none/1, `GREAT_FESTIVAL_V2` none/1, `NATLAN_TOUR` none/1,
  `TOY_BATTLE` none/1.
- Watchers, scene tag (3): `IRODORI` 2600/1, `SEA_LAMP_2_4` 2402/1, `VINTAGE` 3103/1.
- Watchers, dungeons, coins, scene tag (2): `FLEURFAIR_V2` none/1, `FUNGUS_FIGHTER` 3201/2.
- Banner, no play, watchers, no conds (1): `BEYOND_COSTUME_BANNER` none/1.
- Coins (1): `TREASURE_HUNT_V4` none/1.
- Watchers, coins, scene tag (1): `SEA_LAMP_3_4` 3401/1.
- Watchers, no conds (1): `FURNITURE_BROADCAST` none/1.

## Tests

Unit tests:

- `calendar.rs`: `an_entry_is_open_from_its_begin_until_just_before_its_end`,
  `an_older_revision_does_not_replace_the_calendar`,
  `overlapping_entries_of_one_activity_keep_the_later_begin`,
  `entries_of_a_type_without_a_client_code_are_rejected`,
  `next_change_is_the_earliest_begin_or_end_after_now`,
  `schedule_finds_an_entry_by_its_id_ended_or_not`,
  `the_day_index_counts_reset_days_from_the_begin_and_is_0_before_it`.
- `push_tips.rs`: `a_recorded_push_tip_rides_the_activity_info_as_started`,
  `a_push_tip_is_recorded_once`,
  `an_unknown_push_tip_or_one_of_a_closed_activity_is_refused`.
- `dungeon_context.rs`: `opening_of_type_finds_the_opening_record_of_a_type`,
  `start_effigy_takes_a_challenge_its_day_has_reached_with_its_conditions_and_difficulty`,
  `start_effigy_refuses_a_closed_activity_an_unknown_challenge_or_a_bad_pick`,
  `start_effigy_v2_enters_the_normal_or_the_challenge_dungeon_by_difficulty`,
  `start_slab_loop_maps_the_stage_and_difficulty_to_its_dungeon`,
  `limit_time_is_the_first_time_condition_0_without_one_and_minus_one_for_an_unknown_id`,
  `effigy_affixes_map_each_monster_condition_onto_its_pools`,
  `effigy_v2_difficulty_needs_a_challenge_dungeon_and_a_difficulty_up_to_the_highest`,
  `slab_camp_reward_reads_the_one_off_dungeon_or_the_camp_group`,
  `an_activity_dungeon_needs_its_activity_open`,
  `an_effigy_v2_dungeon_needs_a_level_whose_day_is_reached`,
  `a_dungeon_of_no_candidate_activity_kind_is_refused`.
- `exhibition.rs`: `a_key_write_adds_to_its_field_and_saturates`,
  `an_unknown_key_is_refused_and_writes_nothing`,
  `an_activity_series_takes_writes_only_while_its_activity_is_opening`,
  `an_unknown_series_takes_no_write`, `clearing_a_key_zeroes_only_the_replaceable_value`,
  `clearing_a_permanent_series_erases_its_values_and_refuses_any_other`,
  `the_recovered_keys_name_ids_of_known_series`,
  `pending_writes_reach_the_player_only_when_flushed_and_never_once_forgotten`,
  `exhibitions_survive_a_relog`, `exhibitions_part_matches_the_golden_bytes`.
- `lifecycle.rs`: `an_entry_opening_creates_a_record_and_adds_its_watchers`,
  `a_new_schedule_of_the_same_activity_replaces_the_old_record`,
  `a_closed_entry_settles_the_record_once_and_removes_its_watchers`,
  `a_settled_record_is_removed_at_the_login_after_its_schedule_leaves_the_calendar`,
  `a_removal_while_away_reaches_the_next_login`, `a_removal_while_away_survives_the_save`,
  `an_entry_added_back_after_its_removal_opens_afresh`,
  `a_begin_moved_past_now_reopens_the_record_when_it_arrives`,
  `a_finished_info_never_ends_after_now`,
  `refresh_during_login_sends_nothing`, `refresh_after_login_sends_schedule_before_info`,
  `a_login_before_the_first_calendar_keeps_every_record`,
  `an_edited_window_of_the_same_schedule_moves_the_held_record`,
  `a_quest_global_var_change_meets_the_cond_reading_it`,
  `only_the_start_notify_marks_the_activity_starting`.
- `cond.rs`: `days_great_equal_counts_from_the_first_reset_day`,
  `days_less_expires_after_the_given_day`, `quest_finish_reads_the_quest_crate`,
  `not_take_all_watcher_turns_false_after_the_last_claim`,
  `an_unknown_cond_type_asks_the_kind_and_defaults_to_false`,
  `a_met_cond_that_stops_holding_becomes_expired`,
  `an_expired_cond_that_holds_again_returns_to_met`,
  `an_only_meet_once_cond_stays_expired`, `an_unmet_cond_never_becomes_expired`,
  `an_inactive_override_makes_the_group_false`, `a_settled_record_holds_no_cond`,
  `a_cond_group_without_comb_is_an_and`,
  `an_or_group_with_no_item_holding_is_not_met_until_activated`.
- `index.rs`: `a_cond_group_resolves_to_its_conds_with_a_row_each_once`,
  `an_id_the_group_table_lacks_reads_as_a_cond_id`,
  `a_group_member_finds_its_activity_and_the_group_id_does_not`,
  `a_blossom_pair_stands_in_only_while_the_table_lacks_the_activitys_group`.
- `calendar.rs` and `lifecycle.rs` for open conditions:
  `an_entry_without_open_conds_opens_for_everyone`,
  `an_entry_opens_for_a_player_once_its_open_conds_hold`,
  `an_open_record_stays_open_when_its_open_conds_stop_holding`,
  `an_entry_condition_maps_onto_a_cond_item_by_its_3_4_code`,
  `an_entry_with_an_unknown_condition_kind_is_rejected`.
- `kind.rs`: `a_registered_kind_is_found_before_the_base`,
  `registering_a_type_twice_is_a_build_error` (with 022's builder).
- `watcher.rs`: `claiming_an_unfinished_watcher_fails_with_not_finished`,
  `claiming_twice_fails_with_reward_taken`, `an_auto_grant_watcher_is_claimed_when_it_finishes`,
  `progress_of_a_watcher_outside_any_open_activity_is_ignored`,
  `an_accumulable_exhibition_write_steps_its_watcher_by_what_it_added`,
  `a_replaceable_exhibition_watcher_counts_each_crossing_of_its_value`,
  `an_accumulable_watcher_added_late_starts_from_the_value_already_held`.
- `score.rs`: `take_all_grants_every_reached_row_in_id_order`,
  `a_score_reward_above_the_score_is_not_claimable`,
  `a_full_bag_refuses_every_claim_and_marks_nothing_taken`,
  `each_claim_sends_the_activity_info_with_the_rows_in_claim_order`.
- `lifecycle.rs` for lent avatars: `settling_a_lending_kind_removes_its_mirrors`,
  `a_kind_without_lends_keeps_its_mirrors_at_settle`.
- `play.rs`: `a_dungeon_settle_reaches_the_activity_that_lists_the_dungeon`,
  `a_settle_no_open_activity_owns_is_dropped`.
- `save.rs`: `activities_round_trip_through_the_save_part`,
  `a_record_for_an_activity_missing_from_the_pack_is_written_back_unchanged`,
  `activities_part_matches_the_golden_bytes`.
- `handlers.rs`: `a_batch_claim_takes_the_finished_watchers_and_merges_their_items`,
  `a_batch_claim_of_a_closed_activity_or_no_watcher_fails`,
  `a_record_past_its_end_refuses_claims_before_the_first_calendar`,
  `activity_info_leaves_out_a_settled_record`,
  `activity_info_leaves_out_a_record_past_its_end_before_the_first_calendar`.
- `sign_in.rs`: `an_open_schedule_gains_a_record_and_a_closed_one_loses_its_own`,
  `a_record_signs_in_once_per_reset_day`, `a_clock_moved_back_a_day_signs_nothing_new`,
  `no_day_is_signed_past_the_last_day_row_or_with_the_conds_unmet`,
  `a_claim_of_an_unsigned_or_already_claimed_day_is_refused`,
  `a_claim_without_a_record_or_a_day_row_is_refused`,
  `a_sign_in_tag_names_each_record_whose_conds_hold`,
  `a_tag_has_a_reward_while_a_signed_day_is_unclaimed`, `a_level_cond_without_params_is_unmet`,
  `a_window_opens_at_its_begin_and_closes_at_its_end`,
  `an_open_sign_in_lists_its_window_record_and_each_day_reward_in_day_order`,
  `with_records_only_those_whose_conds_hold_are_listed`,
  `with_no_record_the_schedules_open_at_the_next_change_are_listed_whatever_their_conds`,
  `sign_in_info_answers_an_empty_list`, `logging_in_signs_day_one_and_claiming_it_adds_its_reward`,
  `the_daily_refresh_signs_the_next_day_and_resends_the_tags`,
  `a_level_up_meeting_the_cond_signs_in_and_resends_the_tags`, `sign_ins_survive_a_relog`,
  `sign_ins_part_matches_the_golden_bytes`.
- `op.rs`: `an_open_schedule_of_a_known_activity_gains_a_record_and_a_new_day_resets_its_count`,
  `an_open_op_activity_lists_its_window_and_the_bonus_count_left`,
  `a_dungeon_claim_takes_the_highest_ratio_its_level_reaches`,
  `an_equal_ratio_takes_the_schedule_ending_first`, `a_blossom_claim_ignores_the_open_level`,
  `a_source_no_bonus_covers_fails_and_a_spent_or_unlisted_bonus_refuses`,
  `spending_a_bonus_counts_it_until_the_daily_refresh`, `a_clock_moved_back_a_day_resets_no_bonus`,
  `spending_a_bonus_counts_its_extra_rolls`,
  `a_double_drop_past_twice_either_daily_cap_is_refused_and_a_single_roll_never`,
  `op_activity_records_survive_a_relog`,
  `op_activities_part_matches_the_golden_bytes`,
  `a_sign_in_opening_mid_session_sends_its_tag_at_the_next_minute`,
  `an_op_activity_closing_mid_session_resends_the_data_and_a_quiet_minute_nothing`,
  `bonus_activity_info_answers_an_empty_list`, `bonus_rewards_answer_not_open`,
  `the_burst_ranks_match_the_game_table`;
  `tests/pack.rs` `the_7_2_sign_in_and_op_activity_rows_load_and_gate_only_on_player_level`.
  Game seam `interact.rs`: `an_op_activity_statue_claim_rolls_twice_and_notifies_the_bonus_after_the_items`
  (with feature-activity), `without_feature_activity_a_covered_claim_is_not_open_and_an_uncovered_one_fails`
  (without); the client side of the claims is in-game (DUN-96, WLD-397).
  Resources `excel/op_activity.rs` covers the overlay loads.
- `stubs.rs`: `every_cmd_activity_request_has_a_handler_or_a_stub`,
  `a_stub_answers_activity_close`.
- `gcg_festival.rs`: the tests under "Card game festival detail".
- `gcg_pve.rs`: the three tests under "Card game PvE detail".

In-game checks live in `docs/CATALOGUE.md` (10, the FEA features) under the feature each proves;
most need an operator calendar entry, set through admin:

- `calendar.rs`, `lifecycle.rs`, `info.rs`: FEA-224, FEA-226, FEA-227, FEA-229.
- `cond.rs`: FEA-335.
- `watcher.rs`: FEA-337.
- `exhibition.rs`: FEA-287, FEA-288, FEA-289.
- `op.rs`, `sign_in.rs`: FEA-242, FEA-243.
- `stubs.rs`: FEA-238.
- `gcg_pve.rs`: GCG-103.

## References

- hk4e-sources: `gameserver/src/player/activity/player_activity_comp.cpp` (`refreshActivity`,
  `checkAndClearActivity`, `findNowAndFutureScheduleConfig`, `onWatcherProgressUpdate`,
  `onFinishQuestEvent`, `createActivity`), `gameserver/src/player/activity/base_activity.cpp`
  (`updateAllConds`, `checkCondIsMeet`, `isExpiredCond`, `getDayIndexAfterStart`,
  `takeWatcherReward`, `takeScoreReward`, `takeAllScoreRewards`, `addScoreWithLimit`, `settle`,
  `playOpenAnim`, `setBannerCleared`, `toClient`), `gameserver/src/player/activity/
  global_activity_mgr.cpp`, `hk4e_data/src/db_data_manual/db_activity_schedule_config_mgr.cpp`
  (schedules from the database), `hk4e_data/src/txt_data_auto/NewActivityExcelConfig.gen.cpp`
  (type codes), `gameserver/src/player/sign_in/player_sign_in_comp.cpp`,
  `gameserver/src/player/op_activity/player_op_activity_comp.cpp`, the `ActivityBin` and
  `PlayerActivityCompBin` messages of `hk4e_proto/src/server_only/bin.server.pb.cc`.
- Grasscutter: `src/main/java/emu/grasscutter/game/activity/ActivityManager.java`,
  `GameActivity.java`, `ActivityWatcher.java`, `condition/ActivityConditionExecutor.java`,
  `src/main/java/emu/grasscutter/game/props/ActivityType.java`,
  `src/main/resources/defaults/data/ActivityConfig.json` (hand-authored schedule rows).
- AstaPS: `src/main/java/emu/grasscutter/game/activity/`,
  `src/test/java/emu/grasscutter/data/excels/activity/ActivityCondParamTest.java` (7.x cond
  params read as `param`).
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_activity.proto` (`ActivityInfo`,
  `ActivityScheduleInfo`, watcher and score messages), `cmd_sign_in.proto`,
  `cmd_op_activity.proto`.
- animegamedata2: `ExcelBinOutput/NewActivityExcelConfigData.json`,
  `NewActivityCondExcelConfigData.json`, `NewActivityWatcherConfigData.json`,
  `NewActivityScoreRewardExcelConfigData.json`, `NewActivityScoreLimitExcelConfigData.json`,
  `SignInDayExcelConfigData.json`, `OpActivityExcelConfigData.json`.
- hk4e-sources (cond rule): `gameserver/src/player/activity/base_activity.cpp`
  (`updateCond`, `checkCondVecIsMeet`, `getCondDefaultState`, `isExpiredCond`).
- The 7.2 client: static analysis of the activity type enum for the recovered codes.

## Tasks

- [x] Report to the lead: the 032 rows (route, fact writer, `StartGallery` and
  `SetActivityCondState` executors, the `on_play_settled` rename), the 018 name map entry for the
  cond `param` key, the `Server/ActivitySchedule` overlay table for 018 and 036, the `Activity`
  entry's condition kinds for 036 and 035, 022's `GameBuilder::activity_kind`. Each is in its
  owner's plan; building the 032 rows is 032's open `activity.rs` task.
- [x] Recover the 128 missing activity type codes from the 7.2 client; write them in
  Open-Shen-Protocol's `v72/client_codes.toml`, family `"activity_type"`, with how each was read
  (009).
- [x] Recover the 7.2 codes of the post-3.4 cond types `eval_item` answers
  (`REGISTER_DAYS_LESS_EQUAL`, 137) the same way; write them in `v72/client_codes.toml`, family
  `"activity_cond_type"` (009).
- [x] 017 rows: `NewActivityRow`, `ActivityCondRow`, `ActivityCondItem`, `ActivityWatcherRow`,
  `ScoreRewardRow`, `NewActivityType` (codes from the 3.4 file) in `Area::Activity`.
- [x] Crate skeleton, `ids.rs`, `record.rs`, `save.proto` with the golden and round-trip tests.
- [x] `calendar.rs`: tests with `todo!()` bodies, then `normalise`, `ActivityCalendar`, timer.
- [x] `cond.rs`: tests, then `eval_item`, `eval_group`, `update_conds`.
- [x] `lifecycle.rs`: tests, then `refresh`, `open_activity`, `settle_activity`, hooks, and the
  mirror release of a lending kind at settle and drop.
  - [x] Pop the `OverrideSource::Activity` team override at settle and drop: superseded, not
    built. Official 3.4 has no override stack; lent mirrors are a scene team and leave it through
    `mirror::remove_kind`, already called at settle and drop (11-22 17:42).
- [x] `watcher.rs` and `score.rs`: tests, then claims.
- [x] `kind.rs` with `ActivityKinds` and `kind_of`; `play.rs`, `info.rs`, `handlers.rs`, `op.rs`,
  `set_cond_state`, login burst hook.
  - [x] `ActivityTakeAllScoreRewardReq` on 7388 (Progress, 11-28 take-all entry).
  - [x] `GetActivityScheduleReq` and `GetOpActivityInfoReq`, on base commands 1926 and 1927
    (11-30 entry). Their 7.2 senders stay client recovery: the 7.2 client's 3417 handler is
    empty and its op activity module sends no request; only the replies 3417 and 8609 have ids.
  - [x] `SignInInfoReq` on 28108, with `sign_in_info_answers_an_empty_list` in `op.rs` (no
    schedule open or next; FEA-364 lists them).
  - [x] Send `OpActivityStateNotify` (20380) where official `notifyAllOpActivityTagBriefInfo`
    does, login first: the login burst at 2700 (Operation activities).
  - [x] The `Server/SignInSchedule` and `Server/OpActivitySchedule` overlays (018), their reads
    and checks, `SignInInfoRsp` and `OpActivityDataNotify` from them (FEA-364).
  - [x] Sign-in records, auto sign-in and claims; op activity bonus counts and the double drops
    of 050's statues and 069's blossom chests; the 60 s refresh timer (Operation activities).
  - [x] Bonus activity open state and tags, and the optional `Server/BonusActivitySchedule`
    windows behind `[game.activity] bonus_activity_windows` (Operation activities, FEA-243).
  - [x] Bonus activity watchers, added on open and deleted on close (Operation activities,
    FEA-243).
  - [x] A finished bonus activity and its claim (Operation activities, FEA-243). The 7.2 client
    sends `BonusActivityInfoReq` on 27856 and `GetBonusActivityRewardReq` on 4668 (client
    recovery, 12-02 entry).
- [x] `stubs.rs`: the pair list from the base schema, the coverage test, then `register_stubs`.
- [x] Create `crates/open-shen-feature-activity/INDEX.md` with the in-game items; full gate.
- [x] `ActivityCalendar::schedule`, `schedule_day_index` and `push_tips.rs` with the record's
  `push_tips` (save field 16) and the info list, as designed under "Schedule reads and push
  tips"; 017's push tips and treasure seelie rows; tests first.
- [x] `ActivityCalendar::schedule_ended`, as designed under "Schedule reads and push tips"; tests
  first. 059's `ACTIVITY_END` cond calls it from the game seam.
- [x] `dungeon_context.rs` with 017's effigy and slab rows, as designed under "Effigy, effigy
  challenge V2 and slab dungeons"; the three start requests leave `stubs.rs` for 032's seam;
  tests first.
- [x] `exhibition.rs` with `Exhibitions`, the recovered key and series constants,
  `PendingExhibition` and the `feature-activity/exhibitions` part, as designed under
  "Exhibitions"; tests first.
  - [x] The exhibition watcher triggers from `watcher.rs`, as designed under "Exhibitions";
    tests first.
- [x] `expedition.rs`, the first `KINDS` entry, with the `on_login` and `on_daily_refresh`
  hooks, as designed under "Expedition challenges"; 017's challenge rows; tests first.
  - [ ] The expedition paths, assists and their requests; still stubbed. Blocked, cannot be
    obtained (7.2 behaviour): `ExpeditionStartReq`, `ExpeditionRecallReq`,
    `ExpeditionTakeRewardReq`, `GetExpeditionAssistInfoListReq` and their replies have no 7.2
    command id; the page builds the recall and take reward requests, which the send path drops
    (009 12-03).
- [x] `lantern_rite.rs`, `vintage.rs` and `luminance.rs`, three `KINDS` entries, as designed
  under "Lantern Rite, vintage presents and luminance stone stages"; 017's present and stage
  rows; tests first.
- [x] `fungus_fighter.rs`, a `KINDS` entry, with the `FungusFighter` dungeon context and the
  capture gallery kind in 032's seam, as designed under "Fungus fighter"; 017's fungus rows;
  tests first.
  - [x] Cultivation and renaming by request with the cultivate unlock exec, as designed under
    "Fungus cultivation and renaming"; tests first. Reached once their command ids are
    recovered from the 7.2 client.
  - [x] The training runtime, round settle and snapshots. Built: `fungus_training.rs` and the
    game seam's `seam/fungus_training.rs` (FEA-267, Progress 12-01). Of their messages only
    `EnterFungusFighterTrainingDungeonRsp` (8054) has a 7.2 id (client recovery under "Fungus
    fighter").
  - [x] The training runtime, round settle and snapshots (12-01, FEA-267). Of their messages
    only `EnterFungusFighterTrainingDungeonRsp` (8054) and
    `FungusFighterTrainingGallerySettleNotify` (28314) have a 7.2 id; the select, backup and
    clear requests wait on theirs (client recovery under "Fungus fighter").
- [x] `treasure_seelie.rs`, `channeller_slab.rs` and `summer_time.rs`, three `KINDS` entries, as
  designed under "Treasure seelie regions, slab camps and summer time groups"; 017's region,
  camp, chapter and float signal fields; tests first.
  - [x] The slab camp rotation once the camp reward gadget can be taken
    (`TakeGeneralRewardEvent`), as designed under "Slab camp rotation".
  - [x] The slab detail, as designed under "Slab detail"; the protocol pairing of `ActivityInfo`
    field 89 and the `ChannellerSlab*` messages; 017's preview stay time and loop dungeon preview;
    tests first.
  - [x] Integration P review fix: a daily refresh crossing several days resends the slab info
    when a stage opened on any of them, and `register_open_camps` loses its dead record guard;
    tests first.
- [x] Group link bundles (069's `group_link`): each kind registering its own bundles from its
  excel (official `NEW_ACTIVITY_ACTION_REGISTER_GROUP_BUNDLE` and per-kind classes), and the
  `GROUP_BUNDLE_FINISHED` cond reading 069's finished sets through the game seam, as designed
  under "Group link bundles"; luminance and vintage camps register theirs; tests first.
  - [x] Lantern Rite's salvage bundles, as designed under "Lantern Rite salvage stages"; 017's
    salvage rows; tests first.
- [ ] The roguelike dungeon and rogue diary kinds past "Roguelike runs and the rogue diary
  start": the roguelike cell runtime and the diary dungeon runtime (its round room pool fields
  wait on client recovery, 017).
  - [x] The rogue diary scene side, as designed under "Rogue diary scene side"; its five later
    requests wait on client recovery; tests first.
  - [x] The roguelike spring heal and ban, the room doors and operators and the spring watcher's
    report, as designed under "Roguelike spring heal and room gadgets"; the guards, traps and
    other weight-row gadgets wait on server data (079 "Roguelike dungeon weights"); tests first.
- [ ] The treasure map, winter camp and find hilichurl kinds past their reduced state ("Treasure
  map, winter camp and find hilichurl kinds"). The seam for a kind to register its group link
  bundles with 069 is `group_bundle.rs` ("Group link bundles"), which the winter camp stages use.
  - [x] The treasure map kind's regions, tokens, bonuses, detector and detail ("Treasure map
    regions, detector and bonus spots"); its mp groups and the token spend are not built, and
    7.2 gives neither anything to do (Progress, 11-28 08:26).
  - [x] The winter camp and find hilichurl kinds, as designed under "Winter camp and find
    hilichurl kinds"; tests first.
  - [ ] Winter camp snowmen, gifts, wishes, rewards and the triathlon restart. Blocked, cannot be
    obtained (7.2 behaviour): no 7.2 client code reads the winter camp detail, and none of their
    requests has a 7.2 command id (009 12-03). The race score waits on 051's triathlon gallery
    settle.
- [x] The crystal link entry (`CrystalLinkEnterDungeonReq`, base 304) and its dungeon context,
  as designed under "Crystal link kind"; the 7.2 client has no command id for it.
- [x] `fleur_fair.rs`: `latest_dungeon_section` over the cond execs' open sections and the
  section rows, as described under "Fleur fair and Irodori"; tests first.
- [x] The `FLEUR_FAIR` kind: the dungeon unlock exec, the dungeon entry gate and the
  `fleur_fair_info` detail, as designed under "Fleur fair kind" (FEA-279); tests first.
- [x] The `GRAVEN_INNOCENCE` kind: the stage open execs, the camp challenges and the detail, as
  designed under "Graven Innocence" (FEA-284); tests first.
- [x] The sprint boat races of the `SUMMER_TIME` kind: the marks, the score, the watchers and the
  detail's records, as designed under "Summer time sprint boat races" (FEA-342); tests first.
- [x] `irodori.rs`, a `KINDS` entry: the GM flower theme finish, its event, the detail's flower
  themes and the save, as designed under "Irodori flower themes"; 017's theme rows, 059's three
  contents, the seam and 034's `irodori`; tests first.
- [x] The `TRIGGER_IRODORI_FINISH_FLOWER_THEME` report and 061's leaf, as designed under "Irodori
  flower themes"; tests first.
- [ ] Irodori's flower edit, scan and fill poetry requests (FEA-358). Blocked, cannot be obtained
  (7.2 behaviour): none of the three requests has a 7.2 command id, and the edit's reply,
  `IrodoriEditFlowerCombinationRsp` (27629), is referenced by no client code (009 12-03).
  - [x] The poetry scan and fill calls, the detail's poetry and both quest events, as designed
    under "Irodori poetry"; tests first. Their request handlers wait on the command ids.
- [x] `char_amusement.rs`, a `KINDS` entry, and `effigy_v2.rs`, as designed under "Char
  amusement stage records and effigy V2 rooms": stage records, the detail, both watcher reports
  and 061's two leaves; 017's V2 rows; tests first.
- [x] `quest_content.rs` and the record's `quest_contents`, as designed under "Quest contents";
  tests first.
  - [x] The fungus fighter's finished camp counts at login.
  - [x] The GM cultivation's cultivate row `taskId` (integration L review fix).
  - [x] The delivery kind's `ACTIVITY_TRIGGER_FAILED`, as designed under "Delivery failed
    watchers"; tests first.
  - [x] The delivery's finished quests, their day and the detail's finished indexes, as designed
    under "Delivery finished quests"; tests first.
  - [x] The runtime cultivation's cultivate row `taskId`, as designed under "Fungus cultivation
    and renaming".
  - [x] The gear caller with its kind, as designed under "Gear"; tests first. The 7.2 client
    lacks its requests (009).
  - [x] The vintage hunting caller, as designed under "Vintage hunting, the activity half";
    tests first. Its request has no 7.2 message (009), and the gallery is not built.
  - [x] The gacha caller with its kind, as designed under "Gacha activity"; tests first. Its
    requests have no 7.2 message (009).
- [x] The `MISTTRIAL` kind, its entry request, lending and gallery settle, as designed under
  "Mist trial kind and entry"; the reply's 7.2 id from the client (009); tests first.
  - [x] The best hit avatar, `try_times` and `FinishMistTrialDungeonEvent`, as designed under
    "Mist trial fight statistics"; tests first.
  - [x] The settle's exhibition keys, as designed under "Mist trial settle exhibitions"; tests
    first. The post-3.4 rows stay `079#mist-trial-exhibition-server-keys`.
- [x] The play watcher leaves `FINISH_FIND_HILICHURL_LEVEL`, `FUNGUS_FIGHTER_CAPTURE_FUNGUS` and
  `VINTAGE_FINISH_CAMP`, and 051's balloon and fall reach score reports, as designed under "Play
  watcher leaves"; tests first.
  - [x] `DUNGEON_MIST_TRIAL_STAT` and `FINISH_DUNGEON_WITH_MIST_TRIAL_STAT`, as designed under
    "Mist trial fight statistics"; tests first.
  - [x] `LUMINANCE_STONE_CHALLENGE_SCORE_REACH` and the final gallery's best score, as designed
    under "Luminance stone final gallery score"; tests first.
  - [ ] The kinds listed there as not built, each with its play or settle. Blocked: the vintage
    hunting requests and `VintageDecorateBoothReq` have no 7.2 command id (client recovery). The
    fungus training runtime is built (12-01, FEA-267).
  - [x] `INSTABLE_SPRAY_REACH_SCORE` with `instable_spray.rs`, its entry, gallery rounds and
    settle, as designed under "Instable spray kind"; tests first (FEA-401). The 7.2 client names
    `InstableSprayEnterDungeonReq` but gives it, its reply and `InstableSprayLevelFinishNotify`
    no command id, so the entry and round notifies work for a base client only (client
    recovery).
  - [x] `VINTAGE_COLLECT_DECORATION_NUM`, as designed under "Vintage booth decorations"; tests
    first.
  - [x] The vintage market's bargain coins, coin A cond and watchers and trader demands, as
    designed under "Vintage market"; tests first. The store requests wait on their 7.2 command
    ids (PRO-175).
- [x] `chess.rs`, a `KINDS` entry, 017's chess rows and 034's `chess` and `actdungeon chess`, as
  designed under "Chess"; tests first (FEA-345).
  - [x] The chess play's settle, exp, coin and punish window, with 051's type 5 play
    (`079#tower-defense-controller-scripts`); `EnterChessDungeonReq` once its 7.2 command id is
    recovered (009). Built: `chess.rs` (`on_dungeon_settle`, `deal_punish`, exp and coins on
    gain), world-play's `multistage/chess.rs`, and the game seam's `EnterChessDungeonReq` in
    `seam/activity_dungeon.rs`, which 7.2 maps.
- [x] `effigy.rs` and `slab_loop.rs`, a `KINDS` entry for the effigy, 047's settle hook and 061's
  two leaves, as designed under "Effigy and slab loop settles"; 017's score rows; tests first
  (FEA-367, FEA-368).
  - [x] The slab loop settle against a real pack: the pack seed of its difficulty rows'
    `finishChallengeId` from official 3.4 rows. The live pack's difficulty rows all carry it.
  - [x] First pass and score rewards, `last_difficulty_id` and the start's score above 0 check.
    Built: `slab_loop.rs` (the two takes, `last_difficulty`), `channeller_slab.rs`'s detail and
    `start_slab_loop`'s score check in `dungeon_context.rs`.
- [x] `bounce_conjuring.rs`, as designed under "Bounce conjuring chapters" (FEA-281); coins and
  exhibition cards are not built.
- [x] `water_spirit.rs` and the two finish region search conds, as designed under "Region search
  plays and the water spirit kind" (FEA-173).
- [x] Activity token spend: count and take the activities' own `ITEM_VIRTUAL` tokens (115, 127,
  128, 134, 137, 139, 151, 152, 190) in player-core's cost check and pay, so priced avatar picks
  succeed (FEA-339). 134 is the roguelike's coin C: player-core's `RoguelikeCoinSpend`, installed
  by the roguelike kind, checks and takes it from `RoguelikeDetailBin` (official
  `RoguelikeDungeonActivity::checkSubActivityCoin` and `subActivityCoin`), and grants and
  counts it through `RoguelikeCoinGrant` (roguelike coin C grants task below). The rest live on
  one per-player counter,
  player-core's `ActivityCoins`, saved with the items; official keeps each in its activity
  (`addActivityCoin` and its kin), so the counts are not cleared when the activity ends, a grant
  is not refused while its activity is closed (official refuses one when the activity is absent,
  and 151 to 154 need it open). Each owner's info shows them and a change notifies it ("Activity
  coin map").
- [x] Roguelike coin C grants: official `addVirtualItem` 0x86 adds item 134 to the open
  roguelike's coin C. Player-core's `RoguelikeCoinGrant { held, add }`, installed by the
  roguelike kind: `held` is the open roguelike's `RoguelikeDetailBin` coin C, `None` while none
  is open (official `findOpenningActivity`); `add` adds it and sends `ActivityCoinInfoNotify`
  (official `addActivityCoin` with `is_notify`), false while none is open or past `u32`.
  `check_grant` refuses 134 with `ACTIVITY_CLOSE` (860) while none is open and
  `ROGUELIKE_COIN_C_EXCEED_LIMIT` (10036) past `u32` (official `checkAddActivityCoin`);
  `room_for` answers 0 or `u32::MAX` less the count to agree; `item::count` reads `held` (0 while
  closed); a grant `add` refuses is lost. `check_coin` answers `ACTIVITY_CLOSE` while none is
  open, as official `checkSubItemBatch`. Unit tests: player-core over a stub grant (closed,
  capped, added and counted), feature-activity over the roguelike harness (added, counted,
  notified; refused and checked closed with none open). In-game: FEA-339's coin C pick check.
- [x] Roguelike coins A and B: official `addVirtualItem`, `checkAddVirtualItem`,
  `checkSubItemBatch` and `subVirtualItem` share one case for 0x84 to 0x86, so items 132 and 133
  go to the open roguelike's coins A and B exactly as 134 goes to coin C. Player-core's
  `AppliedVirtual::RoguelikeCoin(RoguelikeCoin)` replaces `RoguelikeCoinC`; `RoguelikeCoin` (A,
  B, C) carries its item id and its `checkAddActivityCoin` overflow code
  (`ROGUELIKE_COIN_A_EXCEED_LIMIT` 10034, B 10035, C 10036). `RoguelikeCoinGrant` and
  `RoguelikeCoinSpend` take the coin; the roguelike kind's `held_coin`, `add_coin`,
  `check_coin` and `spend_coin` read and write that coin's `RoguelikeDetailBin` field, short
  answering `ROGUELIKE_COIN_A_NOT_ENOUGH` 10031, B 10032, C 10033 (official
  `checkSubActivityCoin`). Closed, capped and counted as coin C. The shikigami upgrade pays its
  cost, coin B included, through `check_cost` and `pay` (one `ActivityCoinInfoNotify`, as
  official `subActivityCoin`); it and the first pass reward never write a detail copy from
  before a coin call over the one the call wrote. Unit tests: player-core over a
  stub grant and spend for each coin (closed, capped, added to that coin alone, checked, paid),
  feature-activity over the roguelike harness for A and B (granted, counted, notified, checked
  short, paid; refused and checked closed with none open). In-game: FEA-283's coin A mail check.

## Open questions

- Sign-in and op activity schedules: should operators set them at runtime like activity
  schedules, as two new multi calendar kinds whose entries replace a pack row with the same id
  (036, PLT-288)? Built meanwhile as official: the game reads the pack tables, no override.
- `FUNGUS_FIGHTER_CULTIVATE_FUNGUS` (battle pass 76805, activity watchers 1201711 to 1201730):
  should the console's `fungus cultivate` take official GM's cultivate row id and step, so
  `cultivate_by_gm` can raise the watcher event (row, step) on every call as official does, or
  keep the fungus id and report some fixed step? Awaiting human confirmation; the coordinator
  took the official reading meanwhile, and it is built: `fungus cultivate <cultivate_id> <step>`
  and the leaf (under "Fungus fighter" above; 061 Progress 11-26 17:00).
  Answered (human, 11-28-2026): keep the official form, as built.
- `RogueSwitchAvatarReq` on 7.2 (1365) carries no `dungeon_id` or `cell_id`: should a request
  with both 0 take the running level's dungeon and the player's room and run official's spring
  checks there? Without it the 7.2 client can never switch. Built meanwhile on that assumed
  answer; a request naming either keeps official's comparison (FEA-283, PRO-178).
  Moot (12-04-2026): 1365 is `UgcSetUpAvatarTeamReq`, sent by the UGC dungeon team pages, and the
  7.2 client has no `RogueSwitchAvatarReq` (009 12-04). The zero fallback is removed; the switch
  keeps official's comparison.

## Progress

- [11-19-2026] (21:59:49) Server-side-only data this plan meets is recorded in 079 entries
  `079#activity-schedules-and-conditions`, `079#sign-in-bonus-and-op-activity-schedules`.
- [11-21-2026] (08:42:22) On `feat/feature-activity`: the crate, its 017 rows and the game glue
  are built and the tasks above are ticked; the agent picks, as no answers come:
  - Official `playOpenAnim` makes `ActivityPlayOpenAnimNotify` a client notify, so the Packets
    section now says so and the server never sends it.
  - The 7.2 cond `param` key is read through a serde alias of its scrambled name, the house
    pattern, so the 018 name map entry is not needed.
  - `ActivityIndex` lives in `index.rs` and the events in `event.rs`; `taken_watchers` holds
    `u32`; `CondActive` is this crate's, as player-quest has no `SetActivityCondState`; the
    calendar revision is an `Option` and its timer is owned by an empty entity per world;
    `lifecycle::refresh` takes a `Sends` choice of what to send.
  - The stubs are the 57 `cmd_activity.proto` pairs with command ids on both sides and no
    handler; the examples above have no command id in the 7.2 base schema, so they and the other
    requests without one get no answer at all.
  - Lent avatars are removed with `mirror::remove_kind` at settle and drop; player-core has no
    team override pop yet.
  - The 7.2 pack holds 183 activities of post-3.4 types; `kind_of` runs them on the base, but
    a calendar entry for one is dropped as having no client code until the codes task above
    lands.
- [11-21-2026] (09:20:16) Review fixes on `feat/feature-activity`: `refresh` waits for the first
  calendar, a live schedule's window edit reaches its record, `LOGIC_OR` conds read an absent
  `defaultState` as inactive, `QuestGlobalVarChanged` re-checks conds, the watcher batch claim is
  handled instead of stubbed, `is_starting` rides only the start notify, the lent avatar task is
  split, and the official schedule conds and waiting handlers are written up.
- [11-21-2026] (10:10:55) Second review fixes on `feat/feature-activity`: a moved window
  re-checks the record's conds and sends its `ActivityInfoNotify`, the claim and score paths
  check the record's window as official `isOpening`, the batch claim's material merge is tested,
  and the `op.rs` test list matches the code.
- [11-21-2026] (16:56:23) Removed calendar entries stayed in the client's Events Overview. The
  client drops an activity only on an `ActivityInfoNotify` with `is_finished` (client static
  evidence), and official 3.4 `refreshActivity` sends one from every `settle`. `refresh` removed
  the record before sending, so a removed entry's settle went out as a bare schedule notify.
  Design of the fix:
  - `refresh` sends (or holds) the settled records' infos first and removes records after, so a
    live removal sends the empty schedule, then the activity's info with `is_finished`.
  - The login stage sends nothing, so `refresh` with `Sends::Nothing` holds the settled infos on
    the player as `FinishedAtLogin`; the rank 2300 burst sends them after the schedule and
    drops the hold. A later login holds nothing, as the record is gone.
  - Unit tests in `lifecycle.rs`: `removing_an_open_entry_tells_the_client_it_finished`,
    `a_login_after_the_entry_was_removed_tells_the_client_it_finished_once`. The Events Overview
    itself is an in-game check in the crate index.
- [11-21-2026] (17:22:47) Review fixes to the removed activity design: settled infos now go
  ahead of the schedule notify, live and in the login burst, as official `onLogin` does; a live
  refresh keeps a removed entry's settled record and only a login removes it, after holding its
  info, so a player held for reconnect or saved during the hold still hears it finished; a record
  cut short by a removal opens afresh when its schedule comes back; a settled info's `end_time`
  is capped at now.
- [11-21-2026] (19:23:03) The 7.2 client's `GetActivityInfoReq` (22947) was undecodable, so no
  activity info was ever answered. Client static evidence, recorded in Open-Shen-Protocol's
  `scripts/v72/overrides.json`:
  - 22947 is `GetActivityInfoReq`, `activity_id_list` at 5; the activity module sends it from its
    `ActivityScheduleInfoNotify` handler with the id of every open schedule entry. The response
    stays `GetActivityInfoRsp` on 26746 with the 7.2 numbers 2, 3, 4 and 9.
  - The client rebuilds its activity list from the response: it clears the list, adds each info
    without `is_finished` and fires the removal for every id it held that did not come back. An
    `ActivityInfoNotify` with `is_finished` (field 4) removes the activity at once. So 7.2 drops
    an activity once `is_finished` is set, by either path.
  - `on_get_activity_info` now answers only records still opening, as official
    `onGetActivityInfoReq` does; tests `activity_info_leaves_out_a_settled_record` and
    `activity_info_leaves_out_a_record_past_its_end_before_the_first_calendar`.
- [11-21-2026] (19:43:57) Review fixes: the `GetActivityInfoReq` bullet names the unbuilt salesman
  `beforeGetActivityInfoReq` hook, the two new handler tests are listed under Tests, and the
  7.2 response golden no longer writes `Uint32Pair` bytes whose inner tags are unverified.
- [11-21-2026] (20:48:28) The 7.2 command ids of the four requests that waited on one, from
  client static evidence recorded in Open-Shen-Protocol's `scripts/v72/overrides.json`:
  - `SignInInfoReq` is the empty class on 28108 (base command 1773). The client's sign-in module
    sends it for each open sign-in entry (op activity type 1) of an `OpActivityStateNotify`, and
    nothing here sends that notify yet. `SignInInfoRsp` stays on 27018, list at 9, retcode at 6.
    `op.rs` answers an empty list with retcode 0, as official `getCurOrNextSignInInfo` does with
    no record or schedule; test `sign_in_info_answers_an_empty_list`.
  - `GetActivityScheduleReq`, `ActivityTakeAllScoreRewardReq` and `GetOpActivityInfoReq` stay
    unmapped and unanswered: no client sender could be tied to them. The 7.2 activity module's
    `GetActivityScheduleRsp` (3417) handler is empty, the op activity module sends no request,
    and no logged session sent an undecodable id near the Events menu that fits any of them.
- [11-21-2026] (21:04:46) Review fixes: the `SignInInfoReq` bullet, Packets, Tests and Tasks say
  it is answered; a task sends `OpActivityStateNotify` once sign-in schedules exist, and the
  sign-in in-game checks wait on it and expect an empty response body.
- [11-21-2026] (23:08:42) On `feat/script-activity-schedule-reads`, for 053's activity bindings
  (human, 2026-11-21: every `ScriptLib` function): `ActivityCalendar::schedule`,
  `schedule_day_index` and `push_tips::record` with the record's `push_tips` (save field 16) and
  `ActivityInfo.activity_push_tips_data_list`, as designed under "Schedule reads and push tips";
  017's push tips and treasure seelie rows. Tests seen failing on `todo!()` first. Not built: tips
  started by a finished watcher, and `ActivityReadPushTipsReq`, which has no 7.2 command id.
- [11-22-2026 (00:01:40)] On `feat/script-exhibition-bindings`, for 053's exhibition bindings (human,
  2026-11-21: every `ScriptLib` function; orchestrator, pending human review: the component
  lives here): `exhibition.rs` with `Exhibitions`, `ExhibitionId` and `ExhibitionSeriesId`,
  the 12 recovered Lua keys and 6 series, `PendingExhibition` and the
  `feature-activity/exhibitions` part, as designed under "Exhibitions"; the fixture gains the
  `SUMMER_TIME_2_8` activity 2014. Agent picks: series kinds from the key prefix and the
  activity watchers, and any group may write a recovered key (079). Tests seen failing on
  `todo!()` first. Not built: exhibition watcher triggers (not in 061's table), server-side
  writes, dungeon series, settle cards and scores.
- [11-22-2026 (00:18:09)] Review fixes on `feat/script-exhibition-bindings`: `PendingExhibition`
  gains `uids` for 053's end handling, which now takes a play's whole entry and flushes only
  players in its scene; `forget` and `is_empty` dropped as unused. The opening test now shows
  writes stop once the activity ends; the two constant docs lose their plan anchors and the
  series rule is worded as the rule the list rows follow. Known deviations: gallery success is
  world-play's fixed `LuaSuccess | Finished`, not the row's `success_gallery_stop_reasons`
  (absent from `GalleryRow`); a flagged child challenge settled at its father's end emits no
  `ChallengeFinished`, so its held writes are never flushed; the entry of a play that ends with
  no event stays held.
- [11-22-2026] (01:10:00) 069's `group_link` (`feat/script-group-link-bindings`) reads the
  schedule of a record inside its window (official `isOpening`) and unregisters a settled
  activity's bundles through the game seam on `ActivitySettled`; per-kind registration and the
  `GROUP_BUNDLE_FINISHED` cond are tasks here.
- [11-22-2026] (00:35:02) On `feat/script-effigy-channeller-bindings`: `dungeon_context.rs` as designed under
  "Effigy, effigy challenge V2 and slab dungeons" (`ActivityDungeon` on the dungeon scene,
  `opening_of_type`, the three `start_*` checks and the effigy and slab readers); the three start
  requests leave `stubs.rs` for 032's `seam/activity_dungeon.rs`, which 034's `actdungeon` shares.
  Tests seen failing on `todo!()` first. In-game checks are on script-feature-activity's index,
  not run. Not built: the kind detail infos, scores and rewards, the V2 level gating and effigy's
  `EFFIGY_CONDITION_LEVEL_CONFIG` init levels.
- [11-22-2026] (02:52:35) Review fixes on `feat/script-effigy-channeller-bindings`: `start_effigy` and `start_slab_loop` refuse a condition
  picked twice; `start_slab_loop` no longer checks `openDay`, which official never reads there;
  the Scope paragraph names the `ScriptLib` exception and "Not built" the V2 gallery. Tests
  changed first and seen failing.
- [11-22-2026] (02:45:00) The expedition kind (`expedition.rs`, the first `KINDS` entry) with
  `ActivityKind::on_login` and `on_daily_refresh`, as designed under "Expedition challenges":
  every challenge row on start, today's group registered through `RegisterDynamicGroup` and kept
  until the settle unregisters all of them, `enter_region` and `finish_challenge` for 053,
  `ExpeditionDetailBin` in the record's detail. Tests seen failing on `todo!()` first. Not built:
  paths and assists, the content close before the settle (`079#expedition-content-duration`),
  `ExpeditionChallengeFinishedNotify` (no base command).
- [11-22-2026] (03:10:00) Review fixes on `feat/script-activity-world-event-bindings`: the
  content closes at the 7.2 client's `CONST_VALUE_ACTIVITY_EXPEDITION_CONTENT_DURATION` (the 079
  entry withdrawn) and sends that close time, a record a new schedule replaces runs its kind's
  `on_settle`, an unresolved `rewardId` refuses the finish, the last challenge stays current past
  the final row, and the Scope and kind design blocks name the expedition. Tests seen failing first.
- [11-22-2026] (01:33:51) For 053 batch 8: `mist_trial.rs` (`opening_schedule`, `level`) over
  017's `mist_trial_levels`, as designed under "Mist trial reads". Tests seen failing first. Not
  built: the rest of `MistTrialActivity`, its entry request included, so both in-game checks wait
  on it.
- [11-22-2026] (03:56:00) For 053 batch 13: `lantern_rite.rs`, `vintage.rs` and `luminance.rs`,
  with `read_detail`, `write_detail`, `send_info` and the `VintageDetailBin` and
  `LuminanceDetailBin` save messages, as designed under "Lantern Rite, vintage presents and
  luminance stone stages". Tests seen failing first. Not built: vintage hunting, camps and market,
  the rest of the Lantern Rite, and per-kind bundle registration (the checks use `grouplink`).
- [11-22-2026] (04:16:06) For 053 batch 16 on `feat/script-fungus-fighter-bindings`:
  `fungus_fighter.rs` (the `FUNGUS_FIGHTER` kind, its record detail, `capture`, the GM capture and
  cultivate, `start_training`, `start_plot`, the detail lists) and `ActivityDungeon::FungusFighter`,
  as designed under "Fungus fighter"; 032's seam registers the capture gallery kind and 034's
  console drives the starts and the GM calls. Tests seen failing on `todo!()` first. Not built:
  cultivation, renaming, the training runtime, round settle and snapshots (no 7.2 command for
  their requests). In-game checks recorded unticked, not run.
- [11-22-2026] (04:27:56) Review fixes on `feat/script-activity-bundle-play-bindings`: vintage
  stages send their open time, present groups register and unregister in their own scene, the
  seek present cond needs every stage it names, and a luminance record at stage 0 gets the lowest
  stage at login and the daily refresh. Tests seen failing first.
- [11-22-2026] (03:46:09) Built `ActivityDungeon::CharAmusement` and `start_char_amusement` on
  `feat/script-multistage-char-amusement-bindings`, as designed under "Char amusement dungeons",
  with the console's `actdungeon amusement <stage_id>` and the seam's context insert. Tests
  written first and seen failing. Not run in-game.
- [11-22-2026] (04:36:32) Review fixes on `feat/script-multistage-char-amusement-bindings`:
  `start_char_amusement` refuses a stage whose first level has no trial avatars, and "Char
  amusement dungeons" notes that 5312 and 5313 load no group. Test changed first and seen failing.
- [11-22-2026] (04:52:39) Review fixes on `feat/script-fungus-fighter-bindings`: open camps register their
  `groupLinkId` bundle groups per scene at start, login and daily refresh and unregister at
  settle (group 133301512 never loaded in-game), the daily refresh sends the info, and the client
  recovery note for the five fungus fighter request ids. Tests seen failing first; two in-game
  checks added, none run.
- [11-22-2026] (05:17:50) In-game fix on `feat/script-fungus-fighter-bindings`: a relog onto a
  fresh world ran the kinds' `on_login` before the world's calendar landed, so the fungus camps
  read as closed and group 133301512 never registered. `on_login` hooks now wait for the first
  calendar (`lifecycle::refresh_all`), and world-group logs each new dynamic registration at
  debug. Test seen failing first; the existing camp check stays unticked, not run.
- [11-22-2026] (04:50:12) Designed "Roguelike dungeon and rogue diary" for 053's batch 17: neither
  kind is built (server-only dungeon weights, `079#roguelike-dungeon-weights`; the diary's start
  requests have no 7.2 command id), so the bindings take official's no-runtime path.
- [11-22-2026] (04:55:32) The test harness of `open-shen-script-feature-activity` gains a
  `ROGUELIKE_DUNGEON` and a `ROGUE_DIARY` activity for 053's batch 17; this crate is unchanged.
- [11-22-2026] (10:50:48) Built `hide_and_seek.rs` on `feat/script-hide-and-seek-bindings` as designed. Its
  tests were written alongside the code (no compile slot for a failing run first). Not run
  in-game.
- [11-22-2026] (12:08:41) Designed "Fleur fair and Irodori" for 053's batch 20: no kind for
  either (server-only section execs, `079#fleur-fair-dungeon-params-and-section-execs`; the
  Irodori chess requests have no 7.2 command id), so the bindings take official's failure.
- [11-22-2026] (12:11:36) Designed the reduced treasure map, winter camp and find hilichurl kinds
  and the dig search targets for 053's batch 21.
- [11-22-2026] (16:46:10) From 059 and 032 on `feat/player-quest-activity-conds`: the quest's
  `SetActivityCondState` now carries the activity (official `ChangeCondStateEvent` names both),
  and the seam calls `set_cond_state` only for an opening record of that activity whose row lists
  the cond; the quest's activity conds read `Activities` and `ActivityCalendar` through the
  seam's `WorldReads`, and `ActivitySettled` re-runs the `ACTIVITY_END` accepts, so
  `ActivityCondChanged` feeds no quest fact. 7.2's `condGroupId` names cond groups, not conds, in
  243 of 247 rows, so `ActivityIndex` and `evaluate` see few conds until
  `079#activity-schedules-and-conditions` recovers the group table. This crate is unchanged.
- [11-22-2026] (17:00:36) Designed and built "Treasure seelie regions, slab camps and summer time
  groups" on `feat/feature-activity-world-group-kinds`: three `KINDS` entries that register their
  `dynamic_load` groups while the activity is open, client days and tables standing in for
  official's server-only execs (`079#activity-group-loading-execs`). Agent picks: the slab stage
  opens on its chapter's `openDay`, the summer time kind loads only the float signal groups, and
  the slab camp rotation waits on the reward gadget take. Tests written with the code, not yet
  compiled or seen failing; in-game checks recorded, none run.
- [11-22-2026] (12:08:28) Design, on `feat/script-scene-play-battle`, for 053's
  `CreateAsterMidGeneralRewardGadget`: no `ASTER` kind. Official reads only
  `ActivityAsterExcelConfigMgrBase::findAsterMidDifficultyExcelConfig`, with no activity check,
  so the binding reads 017's Aster mid difficulty rows and gives 048's `GeneralReward`; this
  crate is unchanged.
- [11-22-2026] (17:42:19) On `feat/player-core-team-override-stack`: the settle pop of
  `OverrideSource::Activity` is superseded. Official 3.4 lends mirrors as the scene's team (mist
  trial and team chain through `Player::initEnterSceneAvatar`'s dungeon list, the rogue through
  `setSceneTeamAndAddToScene`) and its settle only deletes them, so 057 drops its override stack
  and "Lent avatars" uses `specified::set_scene_team`. The built `remove_kind` at settle and drop
  already takes the mirrors off the team; nothing else changes in this crate. Docs only.
- [11-22-2026] (19:08:34) On `feat/feature-activity-kind-bundles`: "Group link bundles" designed
  and built: `group_bundle.rs` (`RegisterGroupBundle`, `GroupBundleReads`, `register`), the
  `on_group_bundle_finished` kind hook and lifecycle entry, the `GROUP_BUNDLE_FINISHED` base cond,
  the luminance stage bundle from its `dayIndex`, and `vintage_camp.rs` (camp stages from their
  `openDay`, the next camp on each finish, the detail's `camp_stage_map`) over 017's
  `vintage_camps`. Tests written against `todo!()` stubs before the implementation; no compile
  slot to see them fail first. Not built: Lantern Rite's salvage bundles (no salvage stage
  design). In-game checks recorded unticked, not run.
- [11-22-2026] (19:38:22) Tasks tidied on `docs/m8-plan-tidy`, docs only: the report to the lead
  is ticked, since every row it names is on main in its owner's plan (032's Design and its open
  `activity.rs` task, 018's overlay and name map rows, 036's and 035's `Activity` entry,
  022's `activity_kind`, built). The expedition paths line now records its client recovery: none
  of its four requests has a 7.2 command id.
- [11-22-2026] (19:50:00) On `feat/feature-activity-watcher-triggers`: the exhibition watcher
  triggers are designed under "Exhibitions" and built in `watcher.rs`; every landed write reports
  `EXHIBITION_ACCUMULABLE_VALUE` or `EXHIBITION_REPLACEABLE_VALUE_SETTLE_NUM`, the first
  refreshing on add. No 7.2 watcher reads a recovered key's id yet, so the in-game item waits on
  `079#exhibition-keys-series-and-displays`.
- [11-22-2026] (20:15:12) Built "Group link bundles". Red run with the five kind bodies stubbed: the
  group bundle, luminance, vintage and vintage camp tests failed; the cond arm was not stubbed.
  Gate passed: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D
  warnings`, `cargo test --workspace`. In-game checks recorded unticked, not run; the vintage
  present check is unticked again, since `vintage.rs`'s start, login and refresh hooks changed.
- [11-23-2026] (02:23:58) Review fixes built and gated. Red run with the `GROUP_BUNDLE_FINISHED`
  cond arm stubbed: the cond, group bundle, vintage and vintage camp tests failed. A camp at or
  below the stage's highest finished `openOrder` plus one finishes, as official, so a finished
  camp finishing again sends the info. Gate passed: `cargo fmt --all --check`, `cargo clippy
  --workspace --all-targets -- -D warnings`, `cargo test` on feature-activity,
  feature-exploration and game. In-game checks unchanged, unticked, not run.
- [11-23-2026] (02:43:00) 053's `CreateAsterMidGeneralRewardGadget` built on
  `feat/script-scene-play-battle` over 017's Aster mid difficulty rows; this crate is unchanged.
- [11-22-2026] (21:43:58) Human answer: a schedule missing from the operator calendar counts as
  ended for `ACTIVITY_END`, not official (official's excel never lacked a row). Designed and written
  as `ActivityCalendar::schedule_ended`, with tests `a_schedule_has_ended_from_its_end_on` and
  `a_schedule_the_calendar_lacks_has_ended_once_a_calendar_arrived`; not yet compiled. The cond and
  its seam read are 059's, on `feat/player-quest-activity-conds`, which must call it instead of
  reading a missing schedule as not ended.
- [11-23-2026] (04:20:07) `feat/world-gadget-general-reward-take`: "Slab camp rotation" designed
  and built: the `on_general_reward_taken` kind hook and lifecycle entry, routed by the seam from
  048's `GeneralRewardTaken`; `channeller_slab.rs` keeps each round's active camp index in
  `ChannellerSlabDetailBin` and registers the active camps; 017's `SlabPreviewRow`. Only activity
  5053's reward gadget matches the 7.2 camps. Tests seen failing against `todo!()` stubs first.
  Gate: `cargo fmt --all --check` and `cargo clippy --workspace --all-targets -- -D warnings`
  pass; the touched crates' unit tests pass. The real-pack tests of resources (`load.rs`) and
  game (`pack.rs`) fail at load on `Server/QuestAccept.json`'s `Inferred` source, which `main`
  reads since this branch was cut; not this change. In-game check recorded, not run.
- [11-23-2026] (05:21:09) Built as designed under "Char amusement stage records and effigy V2
  rooms" on `feat/world-play-effigy-challenge-v2`: `char_amusement.rs` (stage records, detail,
  finish stage watcher), `effigy_v2.rs` (finish room watcher), 017's V2 skill and overall rows.
  The new tests failed against `todo!()` stubs first; fmt, clippy and tests pass. In-game checks
  recorded unticked, not run.
- [11-23-2026] (06:10:36) M8 plan tick sweep against main: ticked `ActivityCalendar::schedule_ended`
  (`crates/open-shen-feature-activity/src/calendar.rs`, with tests, installed as 059's
  `activity_schedule_ended` read in `src/open-shen-game/src/seam/activity.rs`) and the treasure
  seelie, channeller slab and summer time kinds (all three in `KINDS` in `kind.rs`, on 017's
  `TreasureSeelieRegionRow`, the slab camp and chapter rows and `SummerTimeFloatSignalRow`). Still
  open: the handlers and notify waiting on 7.2 cmd ids or `079`, the expedition and fungus
  fighter requests, Lantern Rite's salvage bundles (in flight on
  `feat/feature-activity-lantern-salvage`), the roguelike, treasure map, winter camp and crystal
  link kinds, and the client code recovery.
- [11-23-2026] (05:37:02) Review of integration H, on `fix/game-integration-h-review`: "Slab camp
  rotation" records official's other `TakeGeneralRewardEvent` observers (Aster mid collect count,
  treasure map spot take) as not built; no kind changes. Docs only.
- [11-23-2026] (05:16:48) Client recovery on `fix/proto-v72-client-recovered-ids`, static analysis
  of the 7.2 client: `ChannelerSlabStageActiveChallengeIndexNotify` has no 7.2 cmd id. The
  maintainer-supplied 7.2 version dump defines the message (fields 1 to 3) with no command, and no
  class of the 7.2 client by that shape has a cmd id getter, so it stays not built.
- [11-23-2026] (05:42:07) M8 sweep batch 15 on `feat/player-quest-m8-leaf-rows`: "Quest
  contents" written, tests first: the record's `quest_contents` (save field 17),
  `update_quest_content`, `quest_content`, the seam's read and trigger, and the fungus fighter's
  login count of finished camps. Not compiled yet (no compile slot), so the red run is not seen.
  The other 3.4 callers and `ACTIVITY_TRIGGER_FAILED`'s delivery kind are not built.
- [11-23-2026] (06:03:22) Batch 15 compiled after merging `main`. Red run: the `quest_content.rs`
  tests and the fungus login count test failed with the functions stubbed. Gate: `cargo fmt --all
  --check` and workspace clippy with `-D warnings` pass; tests of resources (with the 7.2 pack),
  player-core, player-quest, feature-activity and game with all features pass, the save schema lock
  tests among them. In-game check recorded on 059's `content/activity.rs`, not run.
- [11-23-2026] (06:27:23) Client recovery batch 2 on `fix/proto-v72-client-recovered-ids-2`: `CharAmusementSettleNotify`'s
  7.2 cmd id was not recovered. The 7.2 settle handler matches the 7.1 one's shape (two bools and
  a uint32 copied into the result page) but is reached only through a registered callback, and no
  7.2 command class has both its field layout and the dump's numbering (`is_succ` 1,
  `is_new_record` 2, `finish_time` 3). Still not built.
- [11-23-2026] (07:01:31) Designed "Lantern Rite salvage stages" on
  `feat/feature-activity-lantern-salvage` and written without compiling: `lantern_rite.rs`'s
  stages over `LanternRiteDetailBin`, the `on_conds_rechecked` kind hook, 017's salvage rows.
  Agent pick: a stage opens once its row's `unlockCondId` cond holds, standing in for official's
  server-only exec. 7.2 ids checked: the detail reaches the client, `UpdateSalvageBundleMarkReq`
  has no 7.2 command id and stays stubbed. Not built: tracking marks, the challenge galleries and
  their scores, the boss dungeon, vehicles and `closeContent`. Box unticked until the gate passes;
  in-game check recorded, not run.
- [11-23-2026] (07:41:00) Lantern Rite salvage gate, after merging main: the six `lantern_rite`
  tests and 017's bundle lookup seen failing against `todo!()` stubs first; `cargo fmt --all
  --check` and workspace clippy with `-D warnings` pass; tests of resources (with the 7.2 pack),
  feature-activity, player-quest and game with all features pass, the save schema lock re-blessed
  through its test. Box ticked; in-game check not run.
- [11-23-2026] (07:40:11) Client recovery batch 3 on `fix/proto-v72-client-recovered-ids-3`: `CharAmusementSettleNotify`'s
  7.2 cmd id is still not recovered. The 7.1 client dispatches 9362 straight to a handler that
  copies the two bools and the uint32 into a result object and registers a callback with it; no
  7.2 handler with that copy was found. 7.2's 7790 has the same field shape (bools at 7 and 10, a
  uint32 at 3) but its handler looks an object up by the uint32 first, so it is not the settle.
- [11-23-2026] (07:45:48) Integration L review fix on `fix/game-integration-l-review`: the GM fungus
  cultivation counts the cultivate row's `taskId` once, as official `cultivateByGm`; 017's
  `FungusTables` reads `FungusCultivateExcelConfigData`. Tests seen failing on `todo!()` stubs
  first; fmt, workspace clippy and the resources, feature-shop, player-core, player-quest,
  feature-activity and game (all features) tests pass.
- [11-23-2026] (07:39:14) Tester finding on `5266f4c5d`, "5357 open in `GetActivityInfoRsp` but
  never in Events Overview": no server change. Both the login `ActivityScheduleInfoNotify` and
  `GetActivityInfoRsp` carry 5357001 open with the same fields as the run where Wavebinder was
  listed alone, and official `GeneralBannerActivity` is a bare `BaseActivity` with no detail. With
  eight activities open the menu showed six tabs in `NewActivityEntryConfigData` `sortPriority`
  order (90, 70, 60, 57, 50, 22); 5357's entry is the only 22, so the last tab, "Invitation to
  Wonderland", is most likely 5357 under its own tab text (every other tab text hash resolves to
  another name). The two absent tabs are then 5107 and 5099, not looked into here. The live
  `set` sent nothing because 5357 was already in the calendar since the previous login. The tab
  check is recorded unticked on `handlers.rs`.
- [11-23-2026] (08:09:04) Integration M review fixes, on `fix/game-integration-m-review`: a
  bundle that finished a stage opened the next stage only in the recheck's `on_conds_rechecked`,
  which sent a second `ActivityInfoNotify` right after the hook's own; `on_bundle_finished` now
  opens due stages itself before its one send, pinned in
  `finishing_a_stages_land_and_sea_bundles_registers_its_challenges_and_opens_the_next`, seen
  failing (two sends) without the new open first. The
  `open_due_stages` doc comment drops its plan anchor. Not run in-game.
- [11-23-2026] (08:45:27) Tester finding on `fix/game-tester3-findings`: the Events Overview tab
  "Energy Amplifier Initiation" (activity 2004, `NEW_ACTIVITY_CHANNELER_SLAB`) renders blank.
  Official 3.4 `ChannellerSlabActivity::toClient` fills `ChannelerSlabActivityDetailInfo`: the
  stage list (open time and flag, each round's camps with group, reward, buff count and position,
  the active camp index, the one-off dungeon), buff info, loop dungeon stage info and play end
  time. The maintainer-supplied 7.2 version dump carries it as `ActivityInfo` field 89 (stage
  list 1, play end time 2, buff info 3, loop dungeon stage info 4; AstaPS agrees on 89), but
  `v72/proto` has no slab field in `ActivityInfo` and only fields 1 and 2 in the detail: official
  and the dump name the field `challneler_slab_info`, base renamed it `channeler_slab_info`, and
  the 7.2 buff and loop dungeon messages came out as separate `ChannellerSlab*` types, so the
  generator paired none of them. Nothing built or sent: the mapping is a protocol repository
  change, and the slab kind's detail is still not built (above).
- [11-23-2026] (08:50:16) Client recovery batch 4 on `fix/proto-v72-client-recovered-ids-4`:
  `CharAmusementSettleNotify`'s 7.2 cmd id is still not recovered. The 7.2 client keeps the settle
  handler (the same copy of the two bools and the uint32 into a result object, then a callback), but
  it is reached only through a delegate, not a packet switch. The maintainer-supplied 7.2 version
  dump has the class with no cmd id, as it has for about fifty other messages, most from retired
  activities (`DuelHeartSettleNotify` among them); the 7.2 client may no longer carry one at all.
- [11-23-2026] (09:00:39) "Slab detail" designed and written on
  `feat/feature-activity-channeller-slab-detail`, not yet compiled (no compile slot): the protocol
  repository's v72 overrides map `ActivityInfo.channeler_slab_info` to 89 and pair base's
  `ChannelerSlab{BuffInfo, BuffSchemeInfo, AssistInfo, LoopDungeonStageInfo, LoopDungeonInfo,
  SaveAssistInfoReq, SaveAssistInfoRsp}` with the dump's `ChannellerSlab*` messages, with a golden
  test; `channeller_slab.rs`'s `detail` hook, the daily and camp-take resends; 017's stay time and
  `SlabLoopPreviewRow`; 058's `WorldReads::group_pos`. Agent picks: loop dungeon stage and loop
  dungeons open from their `openDay`; the info resent on a camp take. Not built: buffs, schemes,
  assists, `buff_num` (absent from 7.2's rows). Box unticked until the gate passes; in-game check
  recorded, not run.
- [11-23-2026] (09:22:15) Slab detail compiled. Red runs: the golden test failed against the old
  v72 numbering (89 read as an unknown field), and the five new `channeller_slab` tests failed
  with `detail_info` stubbed. Gate: `cargo fmt --all --check` and `cargo clippy --workspace
  --all-targets -- -D warnings` pass; tests of the proto crates, resources (with the 7.2 pack),
  player-quest, feature-activity and game (all features) pass. Protocol pushed after rebasing on
  client recovery batch 4. Box ticked; in-game check recorded, not run.
- [11-23-2026] (10:07:25) Integration O review fixes on `fix/game-integration-o-review`: the slab
  detail counts its day from the record's begin, so a removed calendar entry no longer shows every
  opened stage closed, and the daily refresh resends the slab info only on a day something opens, as
  official's opening execs; the plan anchor left the `ScheduleDays::is_open` comment. New tests: the
  three above. Each seen failing against the old behaviour first; gate: fmt, workspace clippy with
  `-D warnings` and workspace tests pass. In-game checks recorded, not run.
- [11-23-2026] (11:13:30) Client recovery batch 5 on `fix/proto-v72-client-recovered-ids-5` (009):
  `ActivityTakeWatcherRewardReq` is 7.2 1504 (`watcher_id` 6, `activity_id` 8),
  `ActivityTakeWatcherRewardBatchReq` 24101 (`watcher_id_list` 4, `activity_id` 5) and
  `ActivityTakeWatcherRewardBatchRsp` 8777 (`item_list` 4, `watcher_id_list` 7, `retcode` 11,
  `activity_id` 2), so watcher reward claims reach the handlers on 7.2. A second same-shaped pair
  (31123 and 39318, replies 37882 and 33224) belongs to another client module and stays unmapped.
  The in-game check is recorded in the v72 `INDEX.md`, not run.
- [11-23-2026] (11:44:36) Integration P review fix on `fix/feature-shop-integration-p-review`: a daily
  refresh crossing several days (a stalled day timer) skipped the slab resend for a stage that
  opened on a skipped day; the resend now checks every day since the last camp registration
  (`opens_between`, the unsaved `SlabDays`), and `register_open_camps` lost its dead record guard.
  Tests `days_open_something_only_when_a_listed_stage_or_loop_dungeon_opens_in_them` and
  `a_refresh_crossing_several_days_resends_the_slab_when_a_skipped_day_opened_something`, seen
  failing on a `todo!()` stub first. Gate: fmt, workspace clippy with `-D warnings` and workspace
  tests pass.
- [11-23-2026] (11:40:27) Built `fleur_fair.rs`'s `latest_dungeon_section` on
  `feat/resources-home-group-and-fleur-fair-overlays` over 017's `day_execs` and
  `fleur_fair_dungeons`; the harness gains a `FLEUR_FAIR` activity with section execs on days 1
  and 4. 053's `GetFleurFairDungeonSectionId` answers it. Tests seen failing on a `todo!()` stub
  first; fmt, workspace clippy and workspace tests pass.
- [11-23-2026] (14:15:39) Client recovery batch 7 (009): the 7.2 `ActivityInfo` carries
  `meet_cond_list` at 3 and `expire_cond_list` at 12, and `ActivityCondStateChangeNotify` carries
  them at 11 and 6 (the activity apply and the notify handler pass both lists to one cond setter),
  so cond-gated parts can show their state on 7.2. Fungus fighter requests stay unrecovered: the
  7.2 `EnterFungusFighterTrainingDungeonRsp` (8054, since 12-29 `PlayerQuickEnterDungeonRsp`) is handled by the generic dungeon module, not a
  fungus one; 27671 (a single uint32 at 8) is a generic dungeon entry candidate whose only sender
  is a team page shared by many dungeon kinds, so it is not pinned to the fungus training entry;
  the 6.7 `FungusCultivateReq` shape (eight uint32s) has no command class in 7.2, and no rename,
  plot or select request was found. The console runtime stays the only route. In-game check for
  the cond lists recorded in the v72 `INDEX.md`, not run.
- [11-23-2026] (22:52:33) On `fix/game-ingame-r12-fails`: the effigy V2 level list, as designed
  under "Effigy V2 level list"; test seen failing on `todo!()` first. Fungus plot 8111's partners
  wait on quest 4008206's begin exec (079#quest-accept-data).
- [11-23-2026] (23:58:00) On `feat/m8-small-leftovers`: the winter camp kind registers each
  started explore and battle stage's `groupLinkID` bundle through `group_bundle::register`
  (official `tryStartNextExplore` and `tryStartNextBattle` call `registerGroupBundle`); test
  `each_started_stage_registers_its_group_link_bundle`, seen failing first. The 2385 box stays
  open for the treasure map and find hilichurl kinds and the winter camp's unbuilt stages. The
  2400 callers stay unbuilt: gear (`onGearActivityFinishPlayPictureReq`), gacha (the robot
  gacha's `calcWeightAndProduct` and `getCanRecvRobotNum`) and vintage hunting
  (`onPostEnterSceneEvent`'s gallery start) each need their kind first, none of which is built.
- [11-24-2026] (02:26:53) In-game L3-3 on `fix/game-ingame-lead3-fails`: island blossom 17 never
  appeared because activity 2005's `condGroupId` is the cond group 200501, whose table is
  server-only, so the base never evaluated 2005041 and no `ActivityCondChanged` reached 069's
  blossom refresh. `ActivityIndex` now keeps each activity's conds (`activity_conds`): its
  `condGroupId` entries, then every cond a blossom refresh row pairs with it
  (`BLOSSOM_REFRESH_COND_ACTIVITY_COND` params), and `evaluate` walks that list; the cond index
  and `set_cond_state` see the paired conds too. Agent pick standing in for the group table
  (`079#activity-schedules-and-conditions`). Test
  `a_cond_a_blossom_refresh_pairs_with_the_activity_is_tracked_outside_its_group` seen failing
  first. In-game check on `index.rs`, not run.
- [11-24-2026] (02:27:35) In-game R12-1 E (5107 page blank) on `fix/game-ingame-lead3-fails`, static
  read of the 7.2 client, no code change: `ActivityInfo` field 1504 is the
  `EffigyChallengeV2DetailInfo` oneof the page reads (activity type 3203), its
  `level_data_list` is field 1, and `EffigyChallengeV2LevelData` reads `level_id` at 1 (the
  page looks levels up by it) and its only bool, `is_level_open`, at 3. The 7.2 message has four
  more uints, at 2, 4, 5 and 6; `best_cost_time` stays at 2 unconfirmed, and the client's red dot
  reads field 6 as "at least 3" (a difficulty). The mapping that was guessed is right, so the
  blank page has another cause; the page's setup first checks a client module the server does not
  feed (runtime trace requested). The `effigy_v2.rs` check stays unticked.
- [11-24-2026] (02:48:33) On `feat/feature-activity-cond-groups` (in-game R14-3): 017 reads the
  optional `Server/NewActivityCondGroupExcelConfigData.json` into `ActivityTables::cond_groups`,
  and `ActivityIndex` resolves each `condGroupId` through it as designed under "Cond groups";
  a group the table lacks reads as a cond id, as before. Tests seen failing first (the index
  ones on a `todo!()` stub, the bundle one on the old `evaluate`). The cond.rs in-game check now
  names the table group 504901 must be in; not run.
- [11-24-2026] (03:15:25) Merged main's blossom stand-in into the same branch: the table is the
  official source, and the blossom pairs join an activity's conds only while the table holds none
  of its groups (`index.rs` test
  `a_blossom_pair_stands_in_only_while_the_table_lacks_the_activitys_group`); the L3-3 test stays
  green, as the harness's `SUMMER` has no table group.
- [11-24-2026] (04:27:41) The `MISTTRIAL` kind, its entry request, lending and gallery settle built as
  designed under "Mist trial kind and entry"; level opening by `openDay` is
  `079#mist-trial-level-execs`; player-core fields mirrors on the scene team. Tests seen failing
  on `todo!()` stubs, then passing; in-game checks unticked (`feat/feature-activity-mist-trial-entry`).
- [11-24-2026] (05:54:59) The delivery kind's failed watchers built as designed under
  "Delivery failed watchers": 017's three delivery tables, the kind's watchers and
  `ActivityTriggerFailed`, routed by 032 to `ACTIVITY_TRIGGER_FAILED`. The gear, gacha and
  vintage hunting callers stay open on requests with no 7.2 command id; cultivation's runtime
  path stays open. Tests seen failing on `todo!()` stubs, then passing; in-game check unticked
  (`feat/m8-small-leftovers-2`).
- [11-24-2026] (06:30:00) The 128 activity type codes and `REGISTER_DAYS_LESS_EQUAL` (137) are
  in `v72/client_codes.toml`, each read from the member's constant in the 7.2 client's enum (the
  names are in the client metadata); every 3.4 code agrees with its 7.2 member. `calendar.rs`
  and `info.rs` read them as designed (`feat/m8-recovery-r3`). The per-type in-game check stays
  unticked, not run.
- [11-24-2026] (06:32:20) Mist trial 8301 never started its challenge or gallery 31001 in-game:
  the trigger is the scene's level team ability `ActivityAbility_MistTrialV3_Team_47201`, which
  the team entity never held. Fixed in world-ability (044's progress, `team.rs`); nothing in this
  crate or the seam's `mist_trial.rs` changed. The floor level still waits on that gallery start.
- [11-24-2026] (09:41:00) Built the play watcher leaves as designed under "Play watcher leaves"
  (`feat/feature-activity-play-watchers`): `FINISH_FIND_HILICHURL_LEVEL`,
  `FUNGUS_FIGHTER_CAPTURE_FUNGUS` and `VINTAGE_FINISH_CAMP` from this crate, the balloon and fall
  reach scores from 051's settle through the game seam. Tests seen failing on `todo!()` steps,
  then passing. Not built, each waiting on its play or settle: sprint boat, fungus training
  score, both mist trial stat kinds, instable spray, coin collect, luminance score, vintage
  hunting, market and decoration kinds. In-game checks unticked, not run.
- [11-24-2026] (12:13:48) Built the mist trial fight statistics as designed under "Mist trial fight
  statistics" (`feat/m8-sweep-e-batch-2`): world-combat's per-player stats fed by hits, kills,
  heals, bursts, server reactions, gear stops and won challenges; the settle's best hit avatar,
  `try_times`, `success_times` and the `DUNGEON_MIST_TRIAL_STAT` and
  `FINISH_DUNGEON_WITH_MIST_TRIAL_STAT` leaves. Two test expectations followed official on
  reading: `damage_borne` truncates per add, and a blow beats the kept whole number as a float.
  Not built: kill shield count, kill with shield and the exhibition keys
  (`079#mist-trial-exhibition-server-keys`). Tests seen failing on `todo!()` stubs, then passing;
  in-game checks unticked, not run.
- [11-24-2026] (12:48:31) Built the luminance stone final gallery score as designed under "Luminance
  stone final gallery score" (`feat/m8-sweep-e-batch-2`): 017's overall row, the record's
  `best_score`, `final_gallery_settled` with official's validity check, the
  `LUMINANCE_STONE_CHALLENGE_SCORE_REACH` leaf and the seam route. Tests seen failing on `todo!()`
  stubs, then passing; in-game check unticked, not run. Still not built, their settle paths
  absent on main: `COIN_COLLECT_RESULT_REACH` (051's coin collect gallery keeps no coin count or
  time) and `GROUP_SUMMER_TIME_SPRINT_BOAT_REACH_POINTS` (no race, and 047's challenge event
  mark feeds nothing).
- [11-24-2026] (16:55:17) Design and build, M8 sweep F (`feat/m8-sweep-f`): "Vintage booth
  decorations", official 3.4 `VintageActivity::onObtainItemEvent` and
  `VintageCollectDecorationNumWatcher`: 017's `vintage_decos`, `VintageDetailBin`'s
  `collected_item_num` (lock blessed), `vintage_booth.rs` and 061's leaf. Tests seen failing on
  `todo!()` stubs and an unread table, then passing; in-game check unticked, not run.
  `GROUP_SUMMER_TIME_SPRINT_BOAT_REACH_POINTS` is server data, not missing code: official
  `findRaceConfigByGroupId` needs a race's group, and 7.2's `ActivitySummerTimeRaceExcelConfigData`
  has no group column (6 races; only group 133113008 sets the boat marks):
  `079#summer-time-sprint-boat-race-groups`.
- [11-24-2026] (22:05:00) Cond server columns on `feat/resources-extracted-overlays`, official 3.4
  `BaseActivity::checkCondVecIsMeet` (state from `default_state` until set) and `updateCond`
  (`is_only_meet_once`; `meet_exec` on meeting, `expire_exec` on expiring, through
  `execActionVec`):
  - Resource: the optional `Server/NewActivityCondExcelConfigData.json`, a server-only overlay
    table in the pack (`079#activity-schedules-and-conditions`), one row per cond id:
    `{"condId": 10013, "defaultState": "NEW_ACTIVITY_COND_DEFAULT_STATE_TRUE", "isOnlyMeetOnce":
    false, "meetExec": [{"type": "NEW_ACTIVITY_ACTION_ACCEPT_QUEST", "param": ["4000201"]}],
    "expireExec": [...]}` (1,135 of the 3,063 7.2 conds). Read onto the excel's `ActivityCondRow`:
    `default_state` (`ActivityCondDefaultState`, `None` without a row), `is_only_meet_once`,
    `meet_exec` and `expire_exec` (`ActivityCondExec`, the type a `TypeName` of
    `NewActivityActionType`). A row for a cond the excel lacks, a repeated cond or an unknown
    field fails the load.
  - Applied: a cond with a row starts from its `defaultState` (active or inactive); one without
    keeps the stand-in (inactive on `LOGIC_OR`, active otherwise, which the 22 OR rows the table
    covers all agree with). `isOnlyMeetOnce` already drives `next_state`.
  - Not built: running `meetExec` and `expireExec`. Official `execAction` switches over about 170
    action types (quests, points, dynamic groups, bundles, mail, scene tags and one or more per
    activity kind); the execs are loaded for that runner, which is its own branch.
  - Tests: the row loader (merge, unknown cond refused); `eval_group` reading the row's default
    state over the stand-in.
- [11-24-2026] (23:48:32) Delivery fail on `fix/player-quest-fail-comb`: a glide sets 4112102's
  `ACTIVITY_TRIGGER_FAILED` counter, but the step fails only once all three fail conds hold.
  Official reads its missing `failCondComb` as `LOGIC_AND` too, so the evaluation stays; the
  comb is server data (`079#quest-accept-data`). The delivery's in-game check passes only on a
  pack whose 4112102 row carries `LOGIC_OR`.
- [11-25-2026] (01:26:06) Delivery talk 4112101 never finished in game (no `FINISH_PLOT` from the
  client, no Mondstadt Hash Brown). Two gaps, on `fix/activity-delivery-hash-brown`:
  - Code: the day's take-order talks (4112101, 4114101 and the rest) end on dialog `actionAfter`
    `UI/open_activity_fooddelivery_page`, whose 7.2 interaction opens the
    `ActivityFoodDeliveryDialog`; official `toClient` always fills `DeliveryActivityDetailInfo`
    and ours sent none. The kind's `detail` now carries the day index (official
    `refreshDayIndexByCurrentTime`: from 1, 0 past `dailyConfigIdList`), so the "Not built" list
    under "Delivery failed watchers" loses `DeliveryActivityDetailInfo`'s day index; the finished
    quest indexes and `is_taken_reward` stay empty. That the page needs it is read from the 7.2
    client data, not confirmed in game. Test seen failing on a `todo!()` stub, then passing;
    in-game check unticked, not run.
  - Data: official grants a talk step's item through its quest row's `quest_item_id_list` on
    finish (`Quest::finish`, before the finish execs) and clears a stale one with a `beginExec`
    `DEL_PACK_ITEM`; most delivery steps register their customer's group with a `beginExec`
    `REGISTER_DYNAMIC_GROUP`. The pack's rows for the 21 talk steps carry neither, nor do 14 of
    the delivery steps' (`079#quest-accept-data`).
- [11-25-2026] (04:27:11) The day index alone did not fix the delivery talk in game:
  `GetActivityInfoRsp` carried `delivery_info {day_index: 1}`, yet talks 4112101 and 4115801
  still reported nothing and the delivery page never opened. In the 7.2 client a quest's
  `FINISH_PLOT` is not sent at talk end: the quest module reports it by quest id (content 4, or 8
  for a failed `NOT_FINISH_PLOT`, param the step's own cond param), called from the quest's Lua
  actor through `ActorUtils.FinishQuestID` or `QuestActor.TryFinishCurrQuestID`. So 4112101 waits
  on `Actor/Quest/EQ41121`, which likely owns hidden step 4112104's `FINISH_PLOT` too; the tester
  finished 4112104 by command, so whether that Lua ever ran is unseen. The Lua is client-only and
  not in reach; what it checks before reporting is open and needs a client trace. The day index
  stays, as official sends it.
- [11-25-2026] (04:44:02) A client trace on day 7 (chain 41158) settled it: the talk's `UI_TRIGGER`
  asks the 7.2 client's UI context dispatcher to open `ActivityFoodDeliveryDialog`, and the
  dispatcher returns false, so the quest Lua never finishes the step. The dispatcher is a C#
  string switch (FNV-1a hash of the name, then an equality test); the hash of
  `ActivityFoodDeliveryDialog`, 0xFD54C8E8, is compared nowhere in the binary, while
  `GivenDialog`'s, 0x4FF3DA36, is, in the same dispatcher. The 7.2 client has no case for the page,
  so no server data opens it and no talk step's `FINISH_PLOT` can arrive from the client; the
  start step 4115804 never reported in four minutes either. Only a server stand-in finishing
  those steps itself can carry activity 5006 on 7.2; which steps, on what event, and whether it
  is on by default is undecided and not built.
- [11-25-2026] (04:55:13) Delivery plot stand-in, a 7.2-client compatibility stand-in looser than
  official (orchestrator decision, banked as q129; answered by the human 11-28-2026: keep it, on
  by default), on
  `fix/activity-delivery-hash-brown`:
  - Switch: `[game.activity] delivery_plot_stand_in`, on by default, as feature-activity's
    `ActivityRules`; nothing else makes 5006 playable on 7.2.
  - Data: 017's `DeliveryQuest` reads `talkQuestId` and `startQuestId`; `DeliveryTables::day`
    (the row of a day, from 1) and `days_of` (the schedule's rows in order).
  - Talk: on `TalkFinished`, while the delivery is opening, a talk whose id is a listed day's
    `talkQuestId` (all 21 equal their step's `FINISH_PLOT` param) finishes that step if it runs.
  - Start: today's `startQuestId` steps finish when running, checked on each `QuestStateChanged`
    to running and at the kind's login; today's row stands for their `DAYS` activity cond.
  - Both go through player-quest's `force_finish`, so `gainItems`, finish execs and the next
    step's accept run as on a reported plot; only the finish progress stays 0.
  - Tests: the table's day lookup; the talk step of any listed day only while running; today's
    running start steps only; nothing with the switch off or the activity closed; the config's
    default and its off value. Seen failing on `todo!()` stubs, then passing. In-game checks
    unticked, not run.
  - A general form would be a list of retired-UI plot steps (talks ending on a `UI_TRIGGER`
    whose context the 7.2 dispatcher lacks); not built, 5006 only.
- [11-25-2026] (06:30:37) Retired-page stand-in, generalizing the delivery one (still 7.2-client
  compatibility, looser than official), on `fix/activity-delivery-hash-brown`:
  - Switch renamed `[game.activity] retired_page_stand_in`, on by default; the old
    `delivery_plot_stand_in` key is read as an alias.
  - Evidence: every 7.2 BinOutput `UI_TRIGGER` `contextName`, FNV-1a hashed over UTF-16, checked
    against the compare constants of the client's UI-context dispatcher (`IEJAPGDJKID`); 51 names
    have no case. On a miss the client completes the action, so the talk ends and COMPLETE_TALK
    contents move server-side (`talk::on_talk`), but the page's `FINISH_PLOT` is never sent.
  - Covered: the 29 `FINISH_PLOT` steps whose talk opens such a page; every one waits on its
    talk id. 21 are delivery's (talks from its daily table), 8 a static list in
    `retired_page.rs`: FungusFighterCultivate 4009501, IrodoriChessEntryPage 7268501,
    IrodoriMasterDifficultyDialog 7269801/7269901/7272001/7272101, TheatreMechanicusEntryPage
    4000002 (also needs its COMPLETE_TALK and ENTER_DUNGEON), VintageCampChallengePage 7368201.
  - Not covered: the 18 COMPLETE_TALK-only steps (the server already moves them) and 40095's
    `NOT_FINISH_PLOT` fail cond on 4009502. The pages' own gameplay stays lost.
  - Path: player-quest's new `trigger::finish_plot` queues the content update an
    `AddQuestContentProgressReq` would, so the step's other conds still count; delivery's start
    steps now use it too instead of `force_finish`.
  - Tests: the static and delivery talks name their page, nothing with the switch off or the
    delivery closed, `lists_talk`, a plot finishes only the step waiting on it, and the config
    reads both keys. Seen failing on `todo!()` stubs (the plot test by swapping its kind), then
    passing. In-game checks unticked, not run.
- [11-25-2026] (09:10:32) Moving a live schedule's `begin` past now settled its record and
  trimmed its end to now, and the record stayed settled once the new `begin` arrived, online and
  after a relog. A settled record of the same schedule now opens afresh when the open entry's
  `begin` is after the record's end; a removal's future end and an extended window behave as
  before. Unit test `a_begin_moved_past_now_reopens_the_record_when_it_arrives`; the online case
  is an in-game check in the crate index.
- [11-25-2026] Cond execs (L10-4), on `fix/feature-activity-cond-meet-exec`, designed under "Cond
  execs": a cond entering or leaving the met set runs its server `meetExec` or `expireExec`, and
  the login replays the dynamic group ones. The L10-4 run never met 2012011 and 2016020 because
  their items did not hold (day 3 and quest 4005610, quest 4007813), not because evaluation was
  missing; with the items holding, nothing accepted the steps or loaded the groups. Agent pick:
  official reruns the meet list when an expired cond meets again, so this does too, rather than
  once per schedule. Sales, mails, cond default edits and the other types listed there are logged
  and not run.
- [11-25-2026] (12:07:13) Sales, the notify mail and the login cond recheck, on
  `feat/feature-activity-sale-and-mail-exec`, designed under "Sales and the notify mail" and "Conds
  at login and every refresh":
  - `ACTIVATE_SALE`/`DEACTIVATE_SALE` keep the record's sale set (save field 18), send
    `ActivitySaleChangeNotify`, and the set fills `activated_sale_id_list` of the cond notify and
    of `GetActivityInfoRsp`; a weapon upgrade sale raises that weapon's upgrade exp through
    player-core's `WeaponSaleRatio` (055), cond 2016020's sale 8 being weapon 13419 at 1.5.
  - `SEND_MAIL` sends its template once per schedule (save field 19) with the end as
    `getStrByTime` writes it. Not built: the template's `rewardId` items, which the mail path
    (065, 036) does not attach to template mails.
  - Every refresh, the login's included, re-evaluates every open record's conds, as official
    `processIsOngoingActivity`; cond_exec's relog tests now put the quest var back by hand, since
    the harness saves no quest state.
  - Tests seen failing on `todo!()` stubs, then passing (the parse arms were written with their
    tests). Gate passed: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D
    warnings`, `cargo test --workspace`; the resources and feature-activity real-pack tests pass on
    the 7.2 pack. In-game checks recorded unticked under FEA-349, not run.
- [11-25-2026] (12:26:28) L10-5, npc 30249 (talk 7368201) not drawn, on
  `fix/feature-activity-camp-npc-visible`: no server-side cause. Our `SceneNpcInfo` carries what
  official `Npc::toClient` sets (npc id, room 0, parent quest 0, block id), the same as npc 30064,
  which the 7.2 client draws; cond 2016020 loads group 133002165 as official's
  `LOAD_DYNAMIC_GROUP` does, and the group, its suite and its born point match hk4e-sources. The
  7.2 client draws no server-sent NPC of block 3002 (30249, 1250, 1251), with or without the
  Vintage scene tags 152 and 153, while monsters of the same appear batch draw. Client recovery:
  the 7.2 client's rule for showing a server-sent NPC (its `NpcActor` binding). The FEA-348 check
  is reworded to the packets; talk 7368201 stays unplayable on 7.2.
- [11-26-2026] (03:41:26) R14-3, 5049's bundle finish cond 50490402 never met, on
  `fix/feature-activity-cond-group-and-overview-checks`: no code change. The run's pack predates
  pack format 2.10, so it had no `Server/NewActivityCondGroupExcelConfigData.json`; the live 7.2.0
  pack carries official 3.4's table, group 504901 listing 50490402, and 7.2's 5049 names group
  504901. Real-pack test `activity_5049_reads_its_bundle_finish_cond_through_the_3_4_group_row`
  seen failing on the older pack and passing on the live one. No pack rebuild; the FEA-231 check
  is to be run again.
- [11-26-2026] (03:41:26) R12-1, blank Events Overview pages, on the same branch: nothing wrong on
  the server, so no code change. The run's `GetActivityInfoRsp` carried each page's detail (2004's
  slab detail at 89 with stages 1 to 3, their camps and loop dungeon stages 5 to 7; 5107's
  `effigy_challenge_info` at 1504 with levels 1 to 4 open), and clicking 5107's tab sent no
  request and logged no client exception. A static read of the 7.2 client: Events Overview builds a page from the
  activity type alone (a switch over 171 page handlers with hard-coded prefab paths, reading no
  `ActivityInfo` field and sending no request). `VINTAGE` 3103 (2016), `FUNGUS_FIGHTER` 3201
  (2017), `FIND_HILICHURL` 1505 (5024), 1600 (2005) and 2301 (2009) have no case, so no page can
  draw; `CHANNELER_SLAB` 1502 (2004), `EFFIGY` 1202 (5014), `SEA_LAMP_2_4` 2402 (2010) and
  `EFFIGY_CHALLENGE_V2` 3203 (5107) have a handler that runs, but their prefab never shows, most
  likely retired from the 7.2 bundles (not proven). The server's type codes match the 7.2 enum,
  and 5011 renders with no detail at all. The FEA-246, FEA-257 and PRO-127 page checks now read
  the packets.
- [11-26-2026] (08:18:12) FEA-273, the treasure map kind past its reduced state, as designed
  under "Treasure map regions, detector and bonus spots": regions, their unlock and revised
  registration, tokens as currency, region finish with its fragments and watcher, bonus unlock,
  challenge and reward, the fragment cond, the detector (FEA-205's widget now asks the kind) and
  the detail. The mp groups, the mid-region fragment draw, the detector's play team entity and
  removal, the token spend and the notifies without a 7.2 command are not built. Unit tests in
  `treasure_map.rs`; in-game checks recorded unticked under FEA-273 and FEA-205.
- [11-26-2026] (08:58:00) On `feat/feature-activity-winter-camp-and-find-hilichurl`: the winter
  camp and find hilichurl kinds, as designed under "Winter camp and find hilichurl kinds"; each
  test seen failing on a `todo!()` first. The winter camp's stages now wait on official's open
  exec (cond 2009005, after quest 4002615) instead of starting at the record's start, and its
  settle no longer closes the content; the script crate's fixture gained the open cond. Kind
  execs read the existing `079#activity-schedules-and-conditions` columns. Agent pick:
  "assignments" read as official `FindHilichurlLevelInfo.quest_id_vec`, the
  `FindHilichurlAssignmentExcelConfigData` quests the close cancels. Left open: snowmen, gifts,
  wishes, rewards and the triathlon restart (no 7.2 command), the race score's caller (051's
  triathlon gallery), and the two find hilichurl quest notifies and
  `WinterCampStageInfoChangeNotify` (no 7.2 command).
- [11-26-2026] (15:15:07) FEA-285 batch 1, on `feat/feature-activity-stubbed-kinds-batch-1`: the
  Sea Lamp contributions, the Lantern Rite fireworks reform and the bartender orders and formula,
  read against official 3.4 and checked in the v72 schema, are recorded under "Sea Lamp, Lantern
  Rite fireworks and bartender requests". No code: none of their requests has a 7.2 command id
  (PRO-173, PRO-174, PRO-177), and official 3.4 itself no longer handles the Sea Lamp
  contribution and reward requests. Their stubs stay; no in-game check, as the 7.2 client cannot
  send them.
- [11-26-2026] (15:21:31) FEA-263, on `feat/feature-activity-vintage-booth-and-camps`: designed
  and built "Vintage booth opening and camp rewards". The booth opens through 3.4's
  `OPEN_VINTAGE_OPEN_BOOTH` cond exec and shows in the detail's `booth_data`; the camp rewards
  are the camp watchers' rewards, already paid. `VintageDecorateBoothReq` (and so
  `VINTAGE_DECORATION_COMPLETE`) and the two camp notifies stay blocked on client recovery: none
  has a 7.2 command id. Tests seen failing first. In-game checks recorded unticked under FEA-263.
- [11-26-2026 (15:37:55)] FEA-341 on `feat/feature-activity-vintage-market`: "Vintage market", official 3.4
  `VintageActivity`'s market cut to what 7.2 can reach. 017's `vintage_bargains` and
  `vintage_deals`, `VintageDetailBin` fields 8 and 9 with `VintageBargainBin` (lock blessed),
  `ActivityKind::coins` and `ActivityInfo.activity_coin_map`, `send_coin_info`,
  `vintage_market.rs` on 058's `BargainFinished` and `ParentQuestStateChanged`, the coin A cond,
  061's `VINTAGE_MARKET_COIN_A` leaf and the detail's `market_info`. Tests seen failing against
  `todo!()` stubs (resources: wrong keys) first. The store play, delivery, strategy and slot
  requests have no 7.2 command id and stay stubbed (PRO-175); the market's open and store execs
  are server-only (079). In-game checks recorded unticked under FEA-356, not run.
- [11-26-2026] (15:29:23) Designed and built "Irodori flower themes" on `feat/feature-activity-irodori-kinds`
  (QST-58): `irodori.rs` with a `KINDS` entry, `finish_flower_theme_by_gm`,
  `IrodoriFlowerThemeFinished`, the detail's finished themes and `IrodoriDetailBin` (lock
  blessed); 017's `irodori_flower_themes`; the seam into 059's `QuestTrigger::Irodori` and 034's
  `irodori flowerfinish`. Tests seen failing on `todo!()` stubs first. The flower edit, scan
  and fill poetry requests stay unbuilt (client recovery, FEA-358), so the poetry contents
  cannot be raised on 7.2. In-game checks under QST-58 and FEA-357, not run.
- [11-26-2026] (15:32:49) On `feat/world-dungeon-candidate-activity-checks` (DUN-49):
  `check_enter_activity_dungeon`, as designed under "The candidate team's activity check", for
  050's candidate team through the seam. Built: the dungeon type to activity type map of
  official's factory, the opening check and the effigy V2 level check. Not built: the other
  kinds' own checks, as this crate keeps none of their state (blitz rush, chess, hachi, summer
  time V2 and wind field stages and maps, the slab loop stage, the fleur fair unlock); fleur
  fair's section check also needs the section row's `dungeonId`, which the 7.2 row lacks. Tests
  seen failing on `todo!()` first.
- [11-26-2026] (16:09:41) Built the `TRIGGER_IRODORI_FINISH_FLOWER_THEME` watcher on
  `feat/player-watcher-irodori-flower-theme`: `finish_flower_theme_by_gm` reports it beside
  `IrodoriFlowerThemeFinished` (official `IrodoriFinishFlowerThemeWatcher`, `param[0]` the
  theme) and 061's `HANDLERS` gains the leaf. Test
  `a_newly_satisfied_theme_moves_its_flower_theme_watcher_once` seen failing first. The 7.2
  rows 12012301 to 12012304 use it; in-game check under FEA-357, not run.
- [11-26-2026] QST-215 on `feat/feature-activity-delivery`: reachable on 7.2 (5006 is the only
  `NEW_ACTIVITY_DELIVERY` row; the 21 `ACTIVITY_TRIGGER_FAILED` steps of 41121 and 41141 to 41160
  all name it), and its failed path was already built, so QST-215 is marked built. Built "Delivery
  finished quests": 017's `parentQuestId`, `DeliveryDetailBin` (lock blessed), the parent quest
  finish recording today's index and stepping 061's new `FINISH_DAILY_DELIVERY_NUM` leaf, and the
  detail's finished indexes. Tests seen failing first (the resource read skipped, `todo!()`, then
  the watcher assertion before the leaf existed). `FinishDeliveryNotify` and
  `TakeDeliveryDailyRewardReq` stay unbuilt, client recovery (no 7.2 command id). In-game checks
  under FEA-359 and QST-215, not run.
- [11-26-2026] (17:00:20) The 3.4 activity kinds only 7.2 battle pass missions use, against
  this plan's plays (061 Progress 11-26 17:00 lists each): `take_camp_reward` reports
  `TRIGGER_ACTIVITY_CHANNELLER_SLAB_FINISH_ALL_CAMP` (under "Slab camp rotation"). The rest wait
  on a play or part of one not built here; `FUNGUS_FIGHTER_CULTIVATE_FUNGUS` waits on a ruling,
  as `cultivate_by_gm` has no step to report and official's GM does. Test seen failing first.
- [11-26-2026] (17:29:46) `cultivate_by_gm` takes official `cultivateByGm`'s cultivate row and
  step (the open question's official reading, taken by the coordinator pending human
  confirmation): an unknown row, a step under its `minStep` (017's `FungusCultivateRow` gains
  `min_step`) or the row's fungus not held is `FAIL`; the first cultivation counts the row's
  `taskId` and sends the info; every call reports 061's new
  `TRIGGER_FUNGUS_FIGHTER_CULTIVATE_FUNGUS` leaf with (row, step), as designed under "Fungus
  fighter". 034's `fungus cultivate <cultivate_id> <step>` follows. Tests seen failing first:
  `gm_cultivation_refuses_an_unknown_row_or_a_step_under_its_min`,
  `every_gm_cultivation_moves_the_watchers_its_row_and_step_match` and the reworked GM tests.
  Not built: official's `min_cultivate_step`. In-game checks under QST-273, not run; the
  FEA-254 and FEA-266 checks that cultivate are unticked for a rerun with the new arguments.
- [11-26-2026] (17:29:46) The slab's camp take re-evaluates the activity's conds after saving the
  index, as official `onTakeGeneralRewardEvent`'s `updateAllConds` (under "Slab camp rotation").
  The base already rechecked every record after the kinds' hooks, so this only moves the slab's
  cond changes ahead of the take's watcher report, next camp and info. Test
  `a_camp_take_rechecks_the_slab_conds_before_its_info` seen failing first. No in-game check:
  the 7.2 conds a take moves, 5053's `FINISH_CHANNELLER_SLAB_ANY_STAGE_ALL_CAMP` and
  `..._APPOINTED_STAGE_ALL_CAMP`, have no kind cond hook yet, so they never meet.
- [11-27-2026] (03:20:14) `feat/world-group-arena-two-step-start` (047's 11-27 design, DUN-113):
  `ActivityTables` gains `arena_challenges` (`ActivityArenaChallengeExcelConfigData`) and
  `arena_challenge_previews` (`ActivityArenaChallengePreviewExcelConfigData`), and
  `arena_challenge.rs` holds official `startArenaChallengeLevel`'s activity checks (`opening_arena`,
  `level_gallery`) for the game seam's 7.2 arena requests. `ARENA_CHALLENGE` still runs on the base
  kind: its detail, finish and watcher finish are not built (FEA-285).
- [11-27-2026] (04:14:48) `feat/world-group-arena-two-step-start` (047 11-27 04:14, DUN-113):
  `arena_challenge.rs` gains `ArenaChallengeKey`, `level_of_challenge` (official
  `findLevelByChallengeIndex` over the level watchers' `TRIGGER_FINISH_CHALLENGE` place),
  `ends_opening_level` and `is_arena`, which the game seam uses to stop the arena gallery on a
  level's finish, the arena's settle and login. `is_finish_any_level` stays unbuilt (FEA-285).
- [11-27-2026] (14:40:00) FEA-273 on `fix/proto-v72-combat-avatar-activity-fields`: 009 maps the
  treasure map detail's seven 7.2 fields from the client's readers. The detail now fills, as
  official 3.4 `toClient` does, each region's `current_progress` (its bin) and `goal_points` (its
  row's `tokenNum`), and the detail's `active_region_index` and `currency_num` (the schedule bin).
  `is_find_mp_spot`, `is_done_mp_spot` and `total_mp_spot_num` (official: the mp challenge bin
  flags and the mp group count) stay unset, as no mp group exists on 7.2 data. The index counts
  only the regions sent, as a region without a table row is skipped. Tests
  `the_detail_reports_the_currency_and_the_active_region`,
  `the_detail_reports_region_progress_apart_from_its_goal` and
  `the_active_index_counts_only_the_regions_sent`; in-game check under
  FEA-273, not run.
  flags and the mp group count) stay unset, as no mp group exists on 7.2 data. Test
  `the_detail_reports_region_progress_the_currency_and_the_active_region`, seen failing first;
  in-game check under FEA-273, not run.
- [11-27-2026] (20:42:33) FEA-345 on `feat/feature-activity-chess-dungeons`: the `CHESS` kind
  (official `ChessActivity` without its play), designed and built under "Chess": level 1 on start, the
  `chess_info` detail, the close exec, official `checkEnterDungeon` for 050's candidate team and
  the console's `actdungeon chess <map_id>`, and the GM `chess finishmap|clearmap|level`. Tests seen
  failing on `todo!()` stubs first. The rounds, card picks, building, settle, exp and coins stay
  with the unbuilt type 5 play (079); `EnterChessDungeonReq` keeps its stub, as it has no 7.2
  command id. In-game checks under FEA-345, not run.
- [11-27-2026] (20:29:39) FEA-362 on `feat/feature-activity-trial-avatar`: the `TRIAL_AVATAR` kind
  is built as designed under "Trial avatar activity": 017's two 7.2 tables, the detail, the
  entry and the reward request (both rows leave `stubs.rs`), the reason 2 lending and recall in
  the game seam and the first pass in the settle notify. Tests seen failing first (the claim once,
  the wrong index, the dungeon win marking its index); in-game checks under FEA-362, not run. The
  7.2 detail lacks the passed, received and can-take flags' numbers and the in-dungeon index
  notify, client recovery under PRO-308.
- [11-27-2026] (21:40:00) FEA-362 review fixes on `feat/feature-activity-trial-avatar`, official
  3.4: the start refuses another activity type, an unreadable battle list and a lent avatar
  another trial holds (official `addTrialAvatar` fails the entry; official
  `getOrCreateTrialAvatar` reuses only this activity's own trial, not a quest's); a failed lending
  drops the trial context so no first pass is marked; the post-entry trial dungeon check; the
  reward request without the dungeon plugin; the lead from before the entry comes back on the
  recall (057's `set_lead`, mist trial too). The settle keeps official's dungeon to index map.
  Tests seen failing first, except the lending, settle and reason 2 load coverage, which pins
  built behaviour; in-game checks under FEA-362 and FEA-250, not run.
- [11-27-2026] (22:13:07) Design, the activity score limit and `ACTIVITY_SCORE_EXCEED_VALUE`
  (`feat/feature-activity-hide-and-seek-score`), read against official 3.4
  `BaseActivity::addScoreWithLimit`, `execAction`'s `SET_SCORE_LIMIT`,
  `ActivityScoreExceedValueWatcher` and `HideAndSeekMultistagePlay::settleHideAndSeek`:
  - Resources: `ScoreLimitRow { id, activity_id, limit_value }` from
    `NewActivityScoreLimitExcelConfigData` (89 rows), `limit_value` read through the scrambled
    `EFOPAOLAGCL` (the row's one field besides `id` and `activityID`, rising by day: 1200 to 3800
    for 5023), as `ActivityTables::score_limits`; `NewActivityActionType::SetScoreLimit`.
  - `ActivityRecord::score_limit` (official `score_limit_`, saved as `ActivityRecordBin` 20, 0 on
    a new schedule) and `ActivityInfo.score_limit`.
  - `CondAction::SetScoreLimit(row id)`: official reads the row and sets the limit to its
    `limit_value`, then sends the activity info; an unknown row is logged and changes nothing.
    The server cond rows of 5023 and 5111 (hide and seek) and 2019 carry it.
  - `add_score` becomes official `addScoreWithLimit`: below the limit it adds
    `min(amount, limit - score)` and returns that, reports `ACTIVITY_SCORE_EXCEED_VALUE` with it
    and sends the activity info; at or over the limit (0 until a `SET_SCORE_LIMIT` ran) it adds
    nothing and returns 0. The open-record check and the cond update stay.
  - `ACTIVITY_SCORE_EXCEED_VALUE` is a `Leaf` (061): p0 the activity; a report adds the amount
    while that activity's record is opening. The refresh (official `refreshProgressImpl`) gives a
    watcher with no progress the opening activity's held score.
  - Not built: the hide and seek settle's score (051). Official adds it only when the play
    records score, which only `startHideAndSeekByMatch` asks for (the draft and GM starts, the
    only ones on main, pass false), its sum is the settle's exhibition score list, whose
    `ExhibitionScoreExcelConfig` display link is server-only (079#exhibition-keys-series-and-displays),
    and 7.2 has no `HideAndSeekSettleNotify`. So `add_score` keeps no caller.
  - Tests first, each against a `todo!()` or a missing entry: resources
    `a_score_limit_row_reads_its_scrambled_limit` and the action name; feature-activity
    `a_score_stops_at_the_limit_and_answers_what_it_added`,
    `no_score_is_added_before_a_limit_is_set`, `a_set_score_limit_reads_its_row`,
    `an_unknown_score_limit_row_changes_nothing`, the score limit save round trip,
    `a_score_add_moves_the_missions_of_its_activity_by_what_it_added` and
    `a_new_mission_takes_the_held_score_once`; player-watcher's leaf entry. The info and the
    mission's client update are in-game checks (FEA-275, QST-181).
- [11-27-2026] (22:21:02) `fix/proto-v72-field-recovery-batch-445` (009): `ExpeditionActivityDetailInfo` 2 and 6 retried; the activity's detail
  getter has no code caller in the 7.2 client, so `cur_challenge_id` stays unmapped.
- [11-27-2026] (23:34:17) R12-1, blank Events Overview pages, on
  `fix/feature-activity-72-events-page`: a static read of the 7.2 client, no code change.
  - `GetActivityInfoRsp` clears the client's activity list and re-adds each entry unless a bool
    of the entry is set (byte 162 of the client object, a field the server leaves unset), then
    hands the entry to the modules of its type: 3202 to module 42, 3203 to module 43, 2402 to
    10 to 13, 2603 to 251, 2702 to 24. Modules are built on first use, so no other message feeds
    them; 1202, 1204, 1502, 1503, 1505, 1600, 2301, 3103 and 3201 have none.
  - The 5107 page (3203) draws only when its root holds its view component, the list holds an
    activity of type 3203, that entry's detail is field 1504 and module 43 exists. Otherwise it
    hands itself to a deferred callback and stays blank. The 11-24 "module the server does not
    feed" is module 43, built by the client and filled from the same entry. The run's trace has
    5107 with type 3203 and its detail at 1504 (levels 1 to 4 open), so only the view component
    is left, a client asset. Runtime read requested (lead23): trace the setup at RVA
    `0x12D8C640` on opening the 5107 tab; a null field at `+0x250` on the page means the 7.2
    prefab lacks the component, and a non-zero byte at RVA `0x580AB92` means the method runs
    patched code instead.
  - The 5099 page (3202) reads no activity data before it draws, which is why it shows. The
    claim reply (`ActivityTakeWatcherRewardRsp`) marks the watcher taken on any activity in the
    list and raises the event the 5107 page listens for, so the claim path is not
    type-specific. FEA-337 and FEA-338 stay blocked on a page with a claim button; 5099 and 5114
    draw, but neither is yet seen to show one.
- [11-27-2026] (23:08:33) On `feat/feature-activity-pack-op-schedules`: sign-in and op activity
  schedules from the optional `Server/SignInSchedule` and `Server/OpActivitySchedule` overlays
  (pack format 2.18, seeded empty), checked at load as official; the login burst sends
  `OpActivityStateNotify` (2700) and `OpActivityDataNotify` (4900), and `SignInInfoReq` lists the
  open or next sign-ins with their day rewards ("Operation activities"). Agent pick: the game reads
  the tables itself, as official gameservers did, with no operator override (Open questions).
  Records, bonus activities, bonus counts and refresh timers are not built. Tests seen failing
  first; in-game checks under FEA-364 and FEA-243, not run.
- [11-28-2026] On `feat/feature-activity-pack-op-schedules`, review fixes: rows ended at load are
  dropped before the config, activity and overlap checks (official `rewriteDb*Config`), a
  repeated schedule id is reported as a duplicate, a typed sign-in cond without params is unmet,
  unknown cond types warn at load, the open sign-ins carry `is_cond_satisfied`, and the op
  activity overlay reads `ActivityScheduleRow`. `is_cond_satisfied` is mapped at 13 in the
  protocol (the 7.2 client drops a sign-in without it); the `OpActivityInfo` list at 4 stays
  unknown and empty (Operation activities, client recovery).
- [11-28-2026] (00:02:17) QST-181's battle pass activity kinds (061 Progress 11-28 00:02): the
  chess exp and level (`TRIGGER_CHESS_REACH_LEVEL`, under "Chess exp and level") and the treasure
  seelie region chests (`TRIGGER_TREASURE_SEELIE_DONE_REGION`, under "Treasure seelie region
  chests"). Tests seen failing on `todo!()` first; in-game checks under FEA-366 and FEA-365, not
  run.
- [11-28-2026] (00:32:02) `fix/proto-v72-command-id-recovery` (009): `TrialAvatarInDungeonIndexNotify`
  is 7.2 27918 (`trial_avatar_index_id` 12), so sending it at login inside the dungeon is no longer
  blocked on a command id; PRO-308 keeps the reward detail's three field numbers. The vintage camp
  notifies stay without a 7.2 command id (FEA-263).
- [11-28-2026] PRO-308 on `feat/recovered-id-behaviours`: `TrialAvatarInDungeonIndexNotify`
  (27918) from a login hook of the game seam, as official `PlayerTrialAvatarComp::onLogin`, for a
  relogin standing in a scene with the `TrialAvatar` context ("Trial avatar activity"). Agent
  pick: no send on a plain dungeon entry, since official has none. Test seen failing on `todo!()`
  first. In-game check under PRO-308, not run.
- [11-28-2026] On `feat/feature-activity-sign-in-records` (FEA-364 follow-up): sign-in records
  (`sign_in.rs`, `feature-activity/sign-ins`) with the once-a-reset-day auto sign-in at login,
  the daily refresh, a level up and the 60 s timer, `GetSignInRewardReq` claims with official's
  retcodes, `has_reward` tags and the records in `SignInInfoRsp`; op activity records
  (`feature-activity/op-activities`) with the daily bonus count, `pick_op_bonus` and
  `use_op_bonus` for the game seam's statue and blossom chest double drops (DUN-96, WLD-397),
  replacing world-dungeon's and world-gadget's `op_activity_drop_count`; one 60 s refresh timer
  per player re-sending both notifies on a change ("Operation activities"). The sign-in reads
  moved from `op.rs` to `sign_in.rs` first. Agent picks: one timer runs both comps' refreshes;
  a level up notifies the op data as official's `onPlayerLevelupEvent` does. Not built: bonus
  activities, the sign-in item limit, cond events beyond a level up, the GM bonus reset. Tests
  seen failing on `todo!()` first; in-game checks under FEA-364, DUN-96 and WLD-397, not run.
- [11-28-2026] Review fixes on `feat/feature-activity-sign-in-records`: the same-day rule is
  one-way (q270), so a clock moved back signs nothing and refills no bonus (a departure from
  official under admin clock moves only); official's daily double limit (`checkDropBonus`, 698)
  is built with the extra rolls kept per record (`bonus_drops`, save field 4) and 3.4's day cap of
  3; `OpActivityUpdateNotify` follows the claim's item notifies and is skipped when empty; a
  build without feature-activity answers `FAIL` again for an uncovered source. Golden tests for
  `GetSignInRewardReq`/`Rsp` and `OpActivityUpdateNotify` went into the protocol. Whether the
  7.2 client needs `OpActivityInfo`'s list at 4 to offer the double drop claim is not settled
  (no client read this round); DUN-96 and WLD-397 record that outcome against PRO-128.
- [11-28-2026] (01:58:16) on `fix/player-quest-runtime-side-findings`: an activity watcher
  showed past its total (1201711 at 2 of 1 in a run log). Official 3.4 never clamps a watcher in
  `BaseWatcher::addProgress`; `BaseActivity::onWatcherProgressUpdate` deletes the watcher at its
  first finish and keeps the id in `finished_watcher_id_set_`, and `fillWatcherProto` reports a
  finished one at its `progress`. Here the engine keeps the finished watcher live (its saved
  progress is the finished record), so `on_progressed` now drops an event whose `before` was
  already at the total (no second notify, cond update or auto claim), and `watcher_info` reports
  a finished watcher's `cur_progress` as its total, which also covers saves already past it. The
  clamp stays out of the engine: achievement stage chains (067) read progress past the root's
  target, and official battle pass cross missions keep theirs. Test
  `progress_past_a_finished_watcher_s_total_reaches_no_one`, seen failing first.
- [11-28-2026] Gate fix on `feat/feature-activity-sign-in-records`: player-core's daily refresh at
  spawn is dispatched after the login hooks and the burst, so the unconditional
  `OpActivityDataNotify` on `DailyRefresh` leaked ahead of `SetPlayerBornDataRsp` for a new player
  and doubled the burst's on the first login of a day. The daily refresh now notifies only on a
  change (`the_spawn_daily_refresh_after_the_login_refresh_sends_no_data`, seen failing first);
  sign-in already did (`the_spawn_daily_refresh_after_the_login_refresh_sends_no_tags`).
- [11-28-2026] On `fix/feature-activity-op-info-field-4`: the 7.2 `OpActivityInfo` list at 4 is
  not needed for the double drop claim (Operation activities, client recovery): static analysis
  of the 7.2 client finds its only reader in the operation bonus artifact domain page, a marker
  for a listed entry point still locked, while the dungeon and blossom claim picks read the
  activity id, the left count and the bonus rows. The list stays unmapped and empty, and DUN-96
  and WLD-397 no longer wait on it. The client's dungeon pick also takes
  `SOURCE_TYPE_RELIQUARY_DUNGEON` rows, which the server does not read (3.4 maps only the two).
- [11-28-2026] Review fix on `fix/player-quest-runtime-side-findings`: the `before >= total` gate
  above could not tell a watcher already finished when added from the re-add of a handled one,
  and let a finished watcher that dropped below its total and climbed back finish again. The
  reviewers' total-0 case (1517701, the only live 7.2 row with no `progress`) does not reach the
  engine: `WatcherConfig::new` floors a total at 1, so it is 0 of 1 until its first step, unlike
  official, where a 0 total finishes at add; the floor is engine-wide (061) and stays. A watcher a
  refresh finishes at add goes through once. The gate is replaced by official's
  `finished_watcher_id_set_`: `ActivityRecord::finished_watchers` (save field 21). `on_progressed`
  ignores a watcher in the set and adds one at its finish before the notify, the cond update and
  the auto claim; `watcher_info` shows a finished (or taken) watcher at its total and a live one
  at its raw progress, the total always the row's (floored as the engine's) where the old
  fallback for a watcher not live showed 1; `take_watcher_reward` and the `FINISH_WATCHER` cond
  read the set, as official `takeWatcherReward` and `isWatcherFinished` do. The engine watcher
  stays live, as the arena, slab and other kinds read its status. A save from before the set: at
  spawn, before the re-add, a watcher saved at or past its total joins the set unnotified
  (`restore_finished`); this also runs for a newer save, where it only matters when a pack update
  lowered a total, which official would process as a first finish at add. A failed auto claim is
  not retried, as official (no remain-reward mail here). Delivery's `raise_failed` keeps running
  on every step: official `DeliveryActivity::onWatcherProgressUpdate` checks no finish either.
  Tests `a_watcher_finished_when_added_reaches_the_client_once`,
  `an_auto_grant_watcher_finished_when_added_is_claimed`,
  `a_finished_watcher_that_drops_and_climbs_back_finishes_once`,
  `a_finished_watcher_re_added_on_relog_stays_finished_and_silent` and
  `a_save_from_before_the_finished_set_loads_a_watcher_at_its_total_as_finished`. The drop and
  climb back test was seen failing first; the others assert the set the old gate lacked, and the
  auto claim at add is a guard the old gate already met.
- [11-28-2026] On `fix/player-watcher-zero-total`: the engine floor the entry above kept is gone
  (061): official 3.4 has no floor, so 1517701 (activity 5177, the only in-use 7.2 activity
  watcher with no `progress`) is finished the moment it is added and goes through
  `on_progressed` as any first finish: the finished set, `ActivityUpdateWatcherNotify` at 0 of 0
  (official `fillWatcherProto` shows a finished watcher at its total) and, for an auto-grant row,
  the claim. `watcher_info` and `restore_finished` read the row's `progress` directly. The two add
  tests now use 1517701's shape (`PLAYER_LEVEL` 5, no `progress`, the player below level 5 so no
  refresh can finish it): `a_watcher_finished_when_added_reaches_the_client_once` and
  `an_auto_grant_watcher_finished_when_added_is_claimed`, both seen failing first. In-game check
  under FEA-233, not run.
- [11-28-2026] Review fix on `fix/player-watcher-zero-total`: `restore_finished` marked a watcher
  with no `progress` finished on any save holding it (`cur >= 0`), so a save made under the old
  floor (1517701 at 0 of 1, outside the finished set) lost its `ActivityUpdateWatcherNotify` and,
  for an auto-grant row, its claim. It now skips a total of 0, which finishes through its add.
  Test `a_save_from_before_the_finished_set_finishes_a_watcher_with_no_progress_through_its_add`,
  seen failing first. The fixture comment names 5177's real type
  (`NEW_ACTIVITY_FURNITURE_BROADCAST`, base kind here, as no kind module claims it) and 1517702
  as a test-only twin. The 7.2 pack holds no schedule for 5177 (`ActivitySchedule` is empty and
  no client table names one), so FEA-233's `5177001` is a free calendar id in the house pattern.
  Left as is: an auto-grant watcher's first finish sends `ActivityUpdateWatcherNotify` twice, once
  from `on_progressed` and once from `take_watcher_reward` (follow-up).

- [11-28-2026] On `fix/feature-handbook-monster-flags-and-reliquary-bonus`: the 7.2 pack has 22
  `SOURCE_TYPE_RELIQUARY_DUNGEON` bonus rows (1019 to 1035, 1042, 1043 and 1050 to 1052, listed by
  op activities 501 and 502), so a double drop claim the client offered in an artifact domain
  answered `FAIL`. Official 3.4 has no such source type; its rows now enter the dungeon map as
  `SOURCE_TYPE_DUNGEON` rows do (`a_reliquary_dungeon_bonus_lists_its_dungeons_and_no_blossom`,
  seen failing first), DUN-96 carries the in-game check.
- [11-28-2026] On `fix/feature-activity-watcher-finish-like-official`: an activity watcher's
  first finish now runs as official 3.4 `BaseActivity::onWatcherProgressUpdate`: the finished
  set, `delWatcher` (061's `player_watcher::delete`, no `WatcherChangeNotify`), the cond update,
  the auto claim for an `isAutoGrant` row and then one `ActivityUpdateWatcherNotify`, built after
  the claim so it shows the watcher taken. The auto claim is official `takeWatcherReward` alone
  (no notify, no cond update). `ActivityTakeWatcherRewardReq` keeps its notify and cond update,
  which official's handler does not send (left as is, a follow-up). Deleted at its finish, a
  `COMBAT_CONFIG_COMMON` activity watcher stops granting its ability group there, as official
  `processAbilityGroupOnDelWatcher`. A finished or taken watcher is not added again at a login
  (official `tryRegisterWatcher`), and a save made while finished watchers stayed live drops
  their progress then. Readers of the live watcher: only the arena's two level checks
  (`findNormalChallengeWatcherList` and `FINISH_ALL_ARENA_CHALLENGE_WATCHER_IN_SCHEDULE`) read
  its status; they now read official `isWatcherFinished` over the record (finished or taken),
  a live finished watcher still counting, as the seam reports a won level while that level's
  `WatcherProgressed` is queued. The channeller slab and the other kinds only step their
  watchers; their tests now read a watcher as the client sees it (`Harness::watcher_cur`).
  Tests `an_auto_grant_watcher_s_first_finish_sends_one_notify_after_its_claim`,
  `an_activity_watcher_is_deleted_at_its_first_finish`,
  `a_finished_watcher_stays_finished_silent_and_unregistered_on_relog`,
  `an_extra_level_opens_once_its_normal_level_watchers_finished_and_were_deleted` and the old
  save test's new asserts, seen failing first;
  `a_level_deleted_at_its_finish_and_one_still_queued_both_count_for_the_mission` guards the
  mission check. In-game check under FEA-336, not run.
- [11-28-2026] On `fix/feature-activity-take-watcher-reward-official`, the two follow-ups the entry
  above left:
  - `ActivityTakeWatcherRewardReq` and the batch claim no longer send
    `ActivityUpdateWatcherNotify`; official `onActivityTakeWatcherRewardReq` and
    `onActivityTakeWatcherRewardBatchReq` send only their response. The 7.2 client's reply
    handlers (6246 at 0x14ED6D7A0, 8777 at 0x14ED266D0, both from the activity module's packet
    switch 0x14ED85190) read a zero retcode, find the activity by the reply's activity id, set
    the taken byte of the listed watcher (each listed one for the batch), refresh the activity's
    views and raise its change event, so the reply alone shows the watcher taken. The cond update
    after a claim stays (agent pick): no 3.4 cond reads the taken set, so it changes nothing an
    official cond would show, and 7.2's `NOT_TAKE_ALL_WATCHER` (74 rows, post-3.4) changes only
    at a claim. Test `a_claim_and_a_batch_claim_send_no_watcher_notify`, seen failing first.
  - A watcher with no `NewActivityWatcherConfigData` row: official 3.4 never sends one. There is
    no `u32::MAX` total: `PlayerActivityComp::onWatcherProgressUpdate` drops a progress event
    whose row is missing before any activity sees it, `fillWatcherProtoList` (base and every
    kind) skips the id, and `fillWatcherProto` sets the total from the row alone. The total of 1
    is gone with the case: `on_progressed` ignores the id (no finish, no delete, no notify, no
    cond update) and `watcher_info` returns none for it. The 7.2 pack lists no such id (all 4057
    `watcherId` entries have a row), so the client never sees one and how it would show a total
    was not read. Test `progress_of_a_watcher_with_no_row_reaches_no_one` (fixture
    `ROWLESS_WATCHER` on `BANNER`), seen failing first.
  - Seen and left (follow-up): official answers a claim of a closed activity with the
    activity and watcher ids unset; ours echoes both. A watcher with a row, unfinished and not
    live gets an all-zero `ActivityWatcherInfo` from official `fillWatcherProto` (its -1 return
    leaves the entry empty); ours lists it at 0 of its total.
  - In-game check added under FEA-337 and FEA-338's reworded, both blocked on R12-1, not run.
- [11-28-2026] On `fix/feature-activity-watcher-reply-fields-official`, the follow-ups the entry
  above left:
  - `ActivityTakeWatcherRewardRsp` leaves `activity_id` and `watcher_id` unset when the activity
    has no record or is not opening (retcode `ACTIVITY_CLOSE`), as official
    `onActivityTakeWatcherRewardReq`, which sets both only past its `isOpening` check; every
    refusal from `takeWatcherReward` itself (not finished, taken, a watcher of another activity)
    still echoes both. The batch reply already matched: official
    `onActivityTakeWatcherRewardBatchReq` sets `activity_id` before its check, so a closed
    activity's batch reply keeps it. The 7.2 reply handler (6246 at 0x14ED6D7A0) reads the ids
    only on a zero retcode. Test `a_claim_of_a_closed_activity_leaves_its_ids_unset`, seen
    failing first.
  - `watcher_info` answers official `fillWatcherProto` for a watcher with a row, unfinished and
    not live: an all-zero `ActivityWatcherInfo` (no `watcher_id`, no progress, no total, not
    taken), still listed in the info. In the 7.2 client every watcher read matches entries by
    `watcher_id`, so the zero entry matches no watcher and the watcher reads as having none:
    the finished check (0x14ED180C0) says not finished, the all-finished check over an id list
    (0x14ED18840) does not count it against, and the taken check (0x14ED22880) says taken once
    the list holds any entry. Whether an event page then hides its row or shows it claimed was
    not read (per page view, no runtime read). Test
    `an_unfinished_watcher_that_is_not_live_is_an_all_zero_entry`, seen failing first. No
    in-game check changes.
- [11-28-2026] (08:26:10) Coverage sweep of the 25 open items against main
  (`docs/plan-sweep-062-068-075-061-043`). No GAP, so no code changed.
  - DONE in part, the treasure map, winter camp and find hilichurl item: its group link bundle
    seam is `group_bundle.rs`, used by `winter_camp.rs`'s `register_bundles`; the item stays open
    for the winter camp requests below it.
  - STALE, the 10 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under FEA-224 to FEA-337, where their state lives (some are ticked there, none here,
    as none was run in this task). The list now names the catalogue features per file. The
    crystal link note under "Treasure map, winter camp and find hilichurl kinds" said 7.2 has the
    request's command; the 7.2 schema has the message without one.
  - BLOCKED, kept open, client recovery (no 7.2 command id, checked against the v72 schema):
    `GetActivityScheduleReq`, `ActivityTakeAllScoreRewardReq`, `GetOpActivityInfoReq`; the bonus
    activity requests (also 079 "Sign-in, bonus and op activity schedules"); the expedition
    paths and assists; the fungus cultivation, rename and training; the rogue diary starts (the
    roguelike dungeon on 079 "Roguelike dungeon weights"); the winter camp snowmen, gifts, wishes
    and rewards; `CrystalLinkEnterDungeonReq`; Irodori's flower edit, scan and poetry; the gear,
    gacha and vintage hunting callers; the runtime cultivation's `taskId`; the play leaves listed
    as not built.
  - BLOCKED, kept open, server data: the mist trial settle's exhibition keys (079 "Mist trial
    exhibition server keys"); the chess settle (079 "Tower defense controller scripts", and
    `EnterChessDungeonReq` has no 7.2 command id).
  - BLOCKED, kept open: the `FLEUR_FAIR` kind (FEA-279, 079 "Fleur fair dungeon params and
    section execs"); it also has no design yet, so official `FleurFairActivity`'s unlock exec,
    entry gate and detail are read first once the execs are recorded.
  - STALE, not built and nothing to build: the treasure map's mp groups (no 7.2 region row
    carries an `mpGroupId`) and its token spend (official `subToken` through the shop's cost
    path, but no 7.2 `ShopGoodsExcelConfigData` row costs item 114).
- [11-28-2026] (08:02:22) On `fix/game-settle-after-scene-despawn`: a teleport or logout out of a
  running mist trial despawned its scene before the cancel settle reached the seam, so the try
  was not counted. The seam now keeps the level id at the despawn, as the Stygian Onslaught seam
  keeps its fight (050, 11-28 entry). Official 3.4's `onMistTrialDungeonSettle` runs inside the
  settle of `playerLeave`: it counts the try, raises no finish event on a cancel and sends nothing
  of its own, and the gallery goes with the scene, so no `MistTrialSettleNotify`; only
  `DungeonSettleNotify` result 3. FEA-252 gains an unticked in-game check.
- [11-28-2026] (15:50:44) `feat/protocol-field-meaning-recovery` (PRO-182, PRO-308): still open.
  Live trace wanted for `ExpeditionActivityDetailInfo` 2 and 6: with the expedition event open,
  hook the detail getter (0x14ED53F10, no code caller) and read which uint32 the page shows as the
  current challenge and which as the count. `TrialAvatarActivityRewardDetailInfo`'s five bools
  were not reached; the class's size calculator is 0x149DAD130 (bools at 0x28, 0x29, 0x30, 0x31
  and 0x32), the place to start for their readers.
- [11-28-2026] (15:38:00) Take-all on `feat/protocol-minigame-command-ids` (FEA-228), from static
  analysis of the 7.2 client. `ActivityTakeAllScoreRewardReq` is 7388 (`activity_id` 15) and its
  reply 5544 (009). The handler follows official `onActivityTakeAllScoreRewardReq`: a closed
  record `ACTIVITY_CLOSE`, an activity without score rows `FAIL`, otherwise the claimable rows
  are paid and the reply lists every row taken so far (official `getTakenScoreRewardVec`), with
  no `activity_id`. `GetActivityScheduleReq` and `GetOpActivityInfoReq` stay unbuilt: the 7.2
  3417 handler does nothing and the op activity module (dispatcher 0x14A757280, 1348, 4670 and
  8609) sends no request. Tests seen failing on `todo!()` first; FEA-228's in-game check is
  unticked.
- [11-28-2026] (16:50:00) Review fixes for FEA-228 on `feat/protocol-minigame-command-ids`. As
  official `takeScoreReward` and `takeAllScoreRewards`: one bag check over the whole reward set
  before paying (its code answered, nothing paid or marked), the activity info resent after a
  paid claim, and taken rows kept in claim order, so the take-all reply lists them as official.
  Still open: the reason's item limit type (official `getRewardItemLimitType` of the activity
  type); this branch's `ActionReason` has no limit field to carry it.
- [11-28-2026] (20:26:34) Score reward limit types (`feat/feature-mail-item-limit-types`): the
  open item above (11-28 16:50) is built. Score claims pass the activity type's reward item limit
  type as official `takeScoreReward` and `takeAllScoreRewards` do, read from the new optional
  `Server/NewActivityItemLimit` overlay (resources `server/activity_item_limit.rs`,
  `ActivityTables::item_limits`). The pack does not carry it yet: seeding official 3.4's
  `NewActivityItemLimitData` rows is the pack repository's work (018). The score test was seen
  failing first; the loader's two tests were written with it and not seen failing. FEA-234's
  new in-game check is unticked.
- [11-29-2026] (01:37:00) FEA-228 on `docs/proto-v72-recovery-batch-11-29`: the 7.2 op activity
  module (0x14A753BE0 to 0x14A757730) has a single network send (0x14A7568A0, a request with one
  uint32), and the 3417 handler belongs to the level module (0x14ED6AE70), so neither module
  sends `GetActivityScheduleReq` or `GetOpActivityInfoReq` (009, 11-29 entry). Live trace wanted:
  with the gate trace on, log in, open Events Overview, each event page and the sign-in and bonus
  pages, and list every unmapped command the client sends; an empty one sent there is the
  candidate. If none is sent, the 7.2 client sends neither request.
- [11-29-2026] (01:39:59) ACC-101 limit types (`feat/player-item-limit-type-sources`): watcher
  claims and the sign in, expedition, trial avatar first pass, treasure map bonus level, vintage
  present and snow drift grants pass their official 3.4 limit types (055 lists them); a watcher
  claim now runs the strict bag check first, as official `takeWatcherReward` calls
  `checkGrantReward`, so a refused claim answers its retcode and leaves the watcher untaken
  (FEA-337, seen failing first; the mixed watcher fixture now pays a known material, since the
  check refuses an unknown item). The cond exec notify mail carries `ACTIVITY_COND` and
  `ACTIVITY_CONDITION_MAIL_REWARD`, as official `execAction` sets them (065).
- [11-29-2026] Effigy and slab loop settles (`feat/feature-activity-effigy-slab-settle`): built as
  designed under "Effigy and slab loop settles". The protocol pairs the dump's
  `ChannellerSlabLoopDungeonResultInfo` with base's single-L name, so the two notifies carry the
  slab result at 990 and 663 (PRO-317). The 7.2 slab rows lack `finishChallengeId`, so the slab
  settle stays inert until the pack seeds it from official 3.4 rows.
  Tests seen failing on `todo!()` first; FEA-367's and FEA-368's in-game checks are unticked.
- [11-29-2026] Effigy and slab loop review (`feat/feature-activity-effigy-slab-settle`): pick
  scores are read signed, as official's int32; the 7.2 effigy rows' -100 level picks failed the
  whole pack load on `u32`. The fixtures and score tests gained a negative pick, seen failing
  first, and the real pack loads. The slab `finishChallengeId` is a pack seed (wave59), not
  server data, so its 079 entry is dropped and FEA-368 and PRO-317 wait on that seed.
- [11-29-2026] (02:31:48) GCG-103 on `feat/feature-activity-gcg-pve-detail`: the `GCG_PVE` kind's
  `GCGPVEDetailInfo` is built (under "Card game PvE detail"): each won challenge of the record's
  schedule from feature-gcg's bests through `GcgPveReads`, resent on `GcgPveBestKept`. The 7.2
  mapping (1744, 5, 3; 8, 10, 11, 14) was already in the protocol and matches the dump's field
  names, so the protocol is unchanged. Tests seen failing against `todo!()` first. Not set:
  `is_gcg_pve_mode_open`, whose 7.2 reader ignores it natively. In-game check under GCG-103, not
  run.
- [11-29-2026] (03:27:56) GCG-103 review on `feat/feature-activity-gcg-pve-detail`: the resend
  on a new best runs from feature-gcg's `GcgPveHooks` inside the settle, so the detail reaches
  the client before `GCGSettleNotify` (official sends state notifies first); `GcgPveBestKept` is
  gone. `is_gcg_pve_mode_open` is sent true, the client's value before the block was sent.
  Tests seen failing first. GCG-103's settle check now expects the first win's rows; not run.
- [11-29-2026] (06:13:28) L28-3 on `fix/feature-activity-ley-line-login-burst`: a send from the
  activity login hook (any kind's `on_login`, or an `on_start` or `on_settle` it runs) is dropped
  by `send_to`, as a fresh login drops it anyway and a relog would send it before
  `PlayerDataNotify`; winter camp's info resend at a login race start goes out with
  `GetActivityInfoRsp` instead. `TrialAvatarInDungeonIndexNotify` moved from a login hook to the
  burst at rank 3200 ("Trial avatar activity"). In-game check under PRO-308, not run.
- [11-29-2026] (15:45:06) Mist trial reactions on `fix/game-mist-trial-reported-reactions`: read
  against official 3.4, only `metaHandleUpdateElementReaction` reaches
  `DungeonScene::onMonsterTriggerElementReaction`; `tryTriggerElementReactionByHurt` feeds only
  the player watcher. The stats now count world-combat's `ElementReactionTriggered` (the client's
  report, its type mapped in 7.2), registered by world-combat itself, for the trigger's avatar's
  player, and no longer `WatchedReaction`; never counting from both is checked in-game. The seam's
  forwarder and its stale "no type" comment are gone. Tests seen failing on a `todo!()` stub,
  then passing. In-game check under CMB-85, not run.
- [11-29-2026] (16:22:14) Review fixes on `fix/game-mist-trial-reported-reactions`: the
  world-ability test no longer records the freeze modifier (that harness never loads the seam, so
  it proved nothing) and is renamed `a_reported_freeze_reaches_the_mist_trial_stats`; the
  never-from-both claim now rests on CMB-85's in-game check, which uses a lone monster. Noted the
  6.5/6.6/7.0 gap and the playerless avatar edge above; `ElementReactionTriggered`'s doc names its
  real consumer. In-game check under CMB-85, not run.
- [11-29-2026] (20:17:21) Exhibition tables on `feat/feature-activity-exhibition-tables` (FEA-287,
  FEA-288, FEA-289): the 29 hard-coded Lua keys and 7 series are gone; ids, series, Lua writers
  and displays come from the pack's official 3.4 rows through 018's `ActivityTables::exhibition`,
  as designed under "Exhibitions". A key names every id carrying it, an id's series is its row's,
  a dungeon series counts inside its dungeon, a `refreshEachTime` series is erased when its
  activity starts, a dungeon entry zeroes its series' replaceable values, and the bindings check
  `checkLuaWriteExhibition` with the group's `group_tag_list`. Tests seen failing on `todo!()`
  stubs, then passing. FEA-253's settle writes are still unbuilt. In-game checks under FEA-287 to
  FEA-289, not run.
- [11-29-2026] (21:00:29) Exhibition review fixes on `feat/feature-activity-exhibition-tables`:
  `clear_permanent_series` refuses a series no row names (`EmptySeries`), a held key naming two
  ids is tested to land on both, a dungeon restart zeroes the series through 053's
  `DungeonStarted` call, and the `EnteredScene` ordering gap is recorded under "Exhibitions".
  FEA-288's check moves to the Wind Maze galleries; FEA-287 gains the dungeon 7301 restart check.
  New tests seen failing first. In-game checks not run.
- [11-29-2026] (21:29:11) Mist trial settle exhibitions on
  `feat/feature-activity-mist-trial-exhibitions` (FEA-253), as designed under "Mist trial settle
  exhibitions": 018 keys the six mist trial server triggers by dungeon with the reaction sets, the
  exhibition component gains official's `*WithParam` writes, and `gallery_settled` writes the
  dungeon's shortest time, least damage, strongest blow, reactions, bursts and successes from the
  seam's stats. The record's shortest test follows official's first-success rule. Tests seen
  failing on `todo!()` stubs, then passing; the loss test passed before the writes existed, as a
  guard. Server log check under FEA-253, not run.
- [11-29-2026] (22:14:37) Mist trial settle exhibitions review fixes on
  `feat/feature-activity-mist-trial-exhibitions` (FEA-253): the best team and best hit follow the
  held exhibition values as official, the record standing in only where the dungeon's key names
  no id; a record older than its exhibitions counts its next win first; the success add logs only
  once it lands; the server writes and `trigger_params` narrowed to their crates; the first win
  is an enum. The earlier entry's "record's shortest test" now holds only without rows. New tests
  seen failing against the old code (the watcher guard against a watched reaction write), then
  passing. Server log check under FEA-253, not run.
- [11-30-2026] (15:00:00) `feat/world-script-groups-and-calls` (WLD-386, build-first sprint):
  `skill_gallery_indexes` takes the player's held v4 picks, built on the banked q207 assumption:
  a pick maps to the 3.4 row of its `skillID`, else its slot keeps the default's index. The 3.4
  indexes come from the next pack's seed. Tests
  `a_picked_v4_skill_takes_the_index_of_the_3_4_skill_it_names` (feature-activity, seen failing
  on a `todo!()` first) and `a_held_v4_pick_takes_its_slots_index_from_the_3_4_skill_it_names`
  (script-feature-activity).
- [11-30-2026] (03:00:16) Fungus cultivation and renaming on `feat/activity-kinds-a` (FEA-267,
  FEA-347), as designed under "Fungus cultivation and renaming": `FungusCultivateReq` and
  `FungusRenameReq` are handled on the base schema (no 7.2 command id yet), the overlay's
  `OPEN_FUNGUS_FIGHTER_FUNGUS_CALTIVATE` execs unlock cultivation, a first cultivation counts its
  row's `taskId`, and the detail carries names, least steps and the unlocked ids. Tests seen
  failing on `todo!()` stubs, then passing. The training runtime is not built. In-game checks
  under FEA-267 and FEA-347, not run.
- [11-30-2026] (03:07:06) Vintage booth decorating's activity half on `feat/activity-kinds-a`
  (FEA-263), as designed under "Vintage booth decorating, the activity half": `decorate_booth`
  with official's edit group, used item and booth open checks, the kept gadget in the detail and
  the `VINTAGE_DECORATION_COMPLETE` leaf. The request's world half (the custom gadget tree) and
  the camp notifies stay unbuilt. Tests seen failing on a `todo!()` stub, then passing. In-game
  check under FEA-263, not run.
- [11-30-2026] (03:24:44) The gear kind on `feat/activity-kinds-a` (FEA-286), as designed under
  "Gear": the level table, the open stage exec, the level and picture plays with official's
  checks and times, both watcher leaves, the picture's first finish counting the jigsaw row's
  `quest_state_trigger_id`, the picture reply on the base schema and the detail. Tests seen
  failing on `todo!()` stubs, then passing. In-game checks under FEA-286, not run.
- [11-30-2026] (03:33:05) Vintage hunting's activity half on `feat/activity-kinds-a` (FEA-340),
  as designed under "Vintage hunting, the activity half": the hunting rows, the open stage exec,
  the detail's `hunting_stage_map`, `start_hunting`'s checks and `hunting_gallery_started`
  counting the stage's `questTriggerId`. The request handler, transfer, galleries and settle stay
  unbuilt. Tests seen failing on `todo!()` stubs, then passing. In-game checks under FEA-340,
  not run.
- [11-30-2026] (04:31:44) Review fixes for the activity kinds batch on `feat/activity-kinds-a`
  (FEA-263, FEA-267, FEA-286, FEA-340): gear calls answer 860 with no opening gear (the picture
  reply's `is_success` false then), a picture finish with no trigger id keeps the play running,
  `GearActivityFinishPlayGearReq` (658) is handled on the base schema; the gear and hunting open
  execs skip a param that does not read and the hunting one opens every listed stage; the GM
  cultivation keeps the least step; `COMMON_CLOSE_CONTENT` closes the record's content and the
  fungus cultivation and renaming answer 10410 after it. Tests seen failing on `todo!()` stubs
  and the old code, then passing. The gear plays stay unreachable from the 7.2 client (FEA-286).
- [11-30-2026] (05:42:56) WLD-381 on `feat/activity-requests-misc`: `coin_collect.rs` with
  `chosen_skill`, official `getChooseSkillNoByLevelId` behind `findOpenningActivity`: the level's
  first `skillNoList` entry (official `onPreStart`'s seed; 0 for a level without one), since the
  7.2 client has no `CoinCollectChooseSkillReq` to change it. 051's coin collect gallery reads it
  for its skill groups. Tests seen failing on a stub first.
- [11-30-2026] (06:00:00) FEA-281 on `feat/activity-requests-misc`: closed as built. The bounce
  conjuring finish count and the other gallery play leaves are written and tested (061, QST-174);
  what is missing is client data, a 7.2 activity row listing watchers 1503201 to 1503204, which no
  calendar entry can add, so the in-game check carries that prerequisite. No code changed.
- [11-30-2026] (06:27:28) FEA-281 reopened as partial: watchers 1503203 and 1503204 are
  `BOUNCE_CONJURING_SCORE` (official `BounceConjuringScoreWatcher`, on
  `GalleryBounceConjuringSettleEvent`'s total score, refreshed from the activity's best score per
  gallery), not the finish count. It needs a bounce conjuring gallery kind in 051 to settle a
  score and the activity's best record, too large for this fix, so the kind stays unbuilt (061)
  and the catalogue's in-game check names only 1503201 and 1503202. No code changed.
- [11-30-2026] (06:21:14) The slab's loop picks, first pass rewards, buffs and tokens on
  `feat/activity-kinds-c` (FEA-248), as designed under "Slab loop picks, first pass rewards, buffs
  and tokens": an entry keeps its difficulty and the dungeon's picks, the condition pick and first
  pass reward requests on the base schema, buffs from their `useOnGain` materials (017's
  `ItemUseOp::AddChannellerSlabBuff`, player-core's on-gain ops) and tokens from item 122
  (player-core's `AppliedVirtual::SlabToken`) shown as the coin, the detail's buff list, last
  picks, first pass flags and last difficulty. Tests seen failing on `todo!()` stubs, then
  passing. Not built: wearing buffs, energy and scheme ability groups, the assist save, the score
  rewards. In-game checks under FEA-248, not run.
- [11-30-2026] (06:52:43) The expedition's paths on `feat/activity-kinds-c` (FEA-259), as designed
  under "Expedition paths": 017's path, difficulty, bonus and mark rows, the daily draw and fetch,
  the 3 second finish timer, `start` (`ExpeditionStartReq` on the base schema), `recall`,
  `take_reward`, the in-time challenge finish unlocking the locked paths, the detail's paths and
  count, and 034's `expedition start|recall|reward`. Tests seen failing on `todo!()` stubs, then
  passing; the fetch's held candidate fix seen failing first too. Not built: assists and their
  list. In-game checks under FEA-259, not run.
- [11-30-2026] (08:02:06) Review fixes for the activity kinds C batch on `feat/activity-kinds-c`
  (FEA-248, FEA-259): the expedition counts its finished paths into `finish_count` (save field
  10) and sets `ACTIVITY_EXPEDITION_FINISH` (061's leaf) to it, its settle cancels the path
  timer, and player-core refuses an avatar expedition for an avatar on a path. The slab loop pick
  refuses a score of 0, a token grant is refused up front (860, 9137), and a buff material whose
  buff has no row stays in the bag (017 reads the buff rows). Tests seen failing on `todo!()`
  stubs, then passing. In-game checks under FEA-248 and FEA-259, not run.
- [11-30-2026] (06:56:23) The bounce conjuring kind on `feat/activity-requests-rest` (FEA-281),
  as designed under "Bounce conjuring chapters": chapter watchers added by their `openDay` and
  listed while open, each chapter's best total, `BounceConjuringSettleNotify`, the
  `BOUNCE_CONJURING_SCORE` leaf with its refresh, and the detail with the content close.
  Watchers 1503203 and 1503204 now count on 5032. Tests seen failing on `todo!()` stubs, then
  passing. Coins, exhibition cards and the match punish are not built. In-game check under
  FEA-281, not run.
- [11-30-2026] (07:02:46) `GetActivityScheduleReq` and `GetOpActivityInfoReq` answered on
  `feat/activity-requests-rest` (FEA-228), on base commands 1926 and 1927 (the protocol
  repository's base gained both): the login notify's schedule list and the op data notify's
  list. No 7.2 cmd id is known for either request, so a 7.2 client never reaches them; the
  display days filter official applies is not built (const not recovered). Tests
  `the_schedule_request_answers_the_notifys_list` and
  `the_op_activity_request_answers_the_data_notifys_list`, seen failing on `todo!()` stubs.
- [11-30-2026] (07:38:19) Region search execs on `feat/activity-requests-rest` (FEA-173): the cond exec parses
  `NEW_ACTIVITY_ACTION_OPEN_REGION_SEARCH` and `CLOSE_REGION_SEARCH` (the play id at 0) and asks
  `OpenRegionSearch` (the activity and its record's schedule, official's `RegionSearchSource`) or
  `CloseRegionSearch` of 069's `region_search` through the game seam (`region_search.rs`). Tests
  seen failing first.
- [11-30-2026] (09:27:54) Region search review fixes on `feat/activity-requests-rest` (FEA-173),
  designed under "Region search plays and the water spirit kind": `FINISH_REGION_SEARCH` and
  `FINISH_REGION_SEARCH_LOGIC` over 069's plays, refreshed on 069's `RegionSearchFinished`; the
  `WATER_SPIRIT_CHALLENGE` kind keeps its play, has a later open replace it and closes it at
  settle; `OpenRegionSearch` carries the replaced play. Tests seen failing first. In-game checks
  under FEA-173, not run.
- [11-30-2026] The chess kind's settle and request on `feat/activity-kinds-b` (FEA-345, FEA-285's
  `EnterChessDungeonReq`), as "Chess" above, with 051's type 5 play (WLD-388), built on the
  assumed controller module (079 "Tower defense controller scripts"). Tests seen failing on
  `todo!()` first. In-game checks under FEA-345 and WLD-388, not run.
- [11-30-2026] Irodori poetry on `feat/activity-kinds-b` (FEA-358), as "Irodori poetry" above:
  the scan and fill calls, the detail's `poetry_data`, both quest events and 017's rows, with
  official 3.4's inspiration values where the 7.2 pack lacks them (079 "Irodori poetry
  inspiration"). Tests seen failing on `todo!()` first. The flower edit, the chess and master
  galleries and every Irodori request handler stay unbuilt: no command ids. In-game checks under
  FEA-358, not run.
- [11-30-2026] Review fixes for the activity kinds B batch on `feat/activity-kinds-b` (FEA-345,
  FEA-358): `EnterChessDungeonReq` hands the map's `entryPointId` as the return point only where
  the current scene has it, else point 0; a poetry fill steps its
  `TRIGGER_IRODORI_FINISH_POETRY_THEME` watchers; the poetry check list follows official's
  handler order; FEA-358's detail check runs on the 3.4 fallback. Tests seen failing first, bar
  the chess settle's closing assertion, which pins built behaviour. In-game checks under FEA-345
  and FEA-358, not run.
- [11-30-2026] (06:53:10) The `FLEUR_FAIR` kind on `feat/activity-kinds-d` (FEA-279), as designed
  under "Fleur fair kind", official 3.4 `FleurFairActivity`: 017's chapter, minigame and preview
  rows and the section's dungeon and open day, the unlock, section and minigame open execs from
  the pack's official cond rows (saved in `FleurFairDetailBin`), the entry gate with
  `FLEUR_FAIR_DUNGEON_LOCKED`, the detail, and the balloon and fall best scores the game seam
  hands over from the single owner's settle. The 079 server data the kind was blocked on is in
  the pack as official cond execs; the two dungeon columns stay for 051's play (WLD-349). Tests
  seen failing on `todo!()` stubs, then passing; in-game checks under FEA-279, not run.
- [11-30-2026] (07:09:26) The summer time sprint boat races on `feat/activity-kinds-d` (FEA-342),
  as designed under "Summer time sprint boat races", official 3.4 `SummerTimeActivity`: 017's race
  rows, the race group from the medal watchers and the start from the cond, `SummerTimeDetailBin`,
  the game seam's sprint boat `ChallengeMarked`, 061's new leaf and the detail's records. 079's
  race groups are client data, and their Lua is in the pack. Tests seen failing on `todo!()`
  stubs, then passing; in-game checks under FEA-342, not run.
- [11-30-2026] (07:22:20) The `GRAVEN_INNOCENCE` kind on `feat/activity-kinds-d` (FEA-284), as
  designed under "Graven Innocence", official 3.4 `GravenInnocenceActivity`: 017's stage rows, the
  pack's official open execs, the camp bundles and challenges and the detail. The photo records
  stay unbuilt (no 7.2 command id for the finish request, and 079 "Group link bundle server
  fields" still lacks `photoGroupVarName`). Tests seen failing on `todo!()` stubs, then passing;
  in-game checks under FEA-284, not run.
- [11-30-2026] (10:40:12) Review fixes for the activity kinds D batch on `feat/activity-kinds-d`
  (FEA-279, FEA-284, FEA-342), against official 3.4:
  - Fleur fair: the unlock and sections come from the cond execs alone (official runs
    `execAction` only from cond meet and expire execs), so the pack's day 1 unlock row no longer
    opens the dungeon before quest 7065601; 050's lone entry runs the gate too. The owner's co-op
    settles reach `minigame_settled`, which sends the balloon or fall settle notify to every
    settled player in the world and resends the owner's info; only a single run keeps a best.
  - Graven Innocence: a finished camp level reports `GRAVEN_INNOCENCE_CAMP_FINISH_LEVEL` (061's
    new leaf), and a closed content no longer skips the challenge finish, as official has no
    such check.
  - Summer time: the detail's content closed flag and close time (017's `summer_time_previews`);
    the race groups' Lua sets the boat marks, so FEA-342's race check is unblocked.
  - Tests seen failing first (the settle's on a `todo!()` stub); in-game checks under FEA-279,
    FEA-280, FEA-284 and FEA-342, not run.
- [11-30-2026] (10:39:21) Cond expiry around FEA-173 on `fix/activity-cond-expiry`, designed under "Cond
  expiry at settle and the owner's own world reads": a settle, and the drop of a record still
  open, expires every met cond and runs its expire execs before the kind's `on_settle`, as
  official `settle`'s `internalUpdateAllConds`; a guest's recheck leaves a cond reading
  `GROUP_BUNDLE_FINISHED`, `FINISH_REGION_SEARCH` or `FINISH_REGION_SEARCH_LOGIC` as it is.
  Tests seen failing first. In-game checks under FEA-334 and FEA-173, not run.
- [11-30-2026] (11:17:32) Review fixes on `fix/activity-cond-expiry`: the drop of a record still
  open expires its conds only once its schedule ended, notifying as the refresh does, as
  official; the guest hold is written down as a deviation held until home; the settle expiry
  tests fail without it. In-game check for a login after an activity ended offline under
  FEA-334, not run.
- [11-30-2026] `feat/proto-v72-gaps` (PRO-308): the trial reward detail's `passed_dungeon` and
  `received_reward` stay unmapped for 7.2: the detail has five bools with no recovered reader
  (readers unknown), and a guess was dropped in review (009, same date). No bool of the five
  carries `is_can_take_reward`'s 7.2 name. In-game check under PRO-308, not run.
- [11-30-2026] (15:50:33) `feat/player-watcher-activity-kinds` (FEA-281, QST-145, QST-181): the
  fleur fair's section watchers, designed under "Fleur fair kind" (official `isContainsWatcher`,
  `addWatcherIdList`, `fillWatcherProtoList`, `onWatcherFinish`), with the kind hook
  `on_watcher_finished`; and "Activity play levels", built on the assumed answer. Of the kinds
  with an official `isContainsWatcher` override, aster (2001, its mission and little stage
  watchers) has no kind on main and stays unlisted; mist trial, summer time and sumo rows list
  theirs. Tests seen failing first. In-game checks under FEA-281 and QST-145, not run.
- [11-30-2026] (16:29:49) `feat/client-recovery-protocol-readers` (PRO-308, FEA-228):
  - The trial detail's rows carry `is_can_take_reward`, true for a passed index whose reward is
    not received; the 7.2 trial pages read only it and `received_reward` (009, same date; 3.4 has
    no such field, the 7.0 client's helper reads the same pair). `passed_dungeon` is still filled
    but has no 7.2 number. Test `the_detail_lists_each_index_with_its_reward_and_state` extended,
    seen failing first.
  - FEA-228: no 7.2 code builds `GetOpActivityInfoReq`'s counterpart in the op activity module,
    though its reply (8609) has a live handler; the display days const official reads through
    `getActivityDisplayDays` is in no 3.4 source here, so the filter stays unbuilt.
- [11-30-2026] FEA-279 on `feat/world-play-fleur-fair-finish-irodori-settle`: the fleur fair
  dungeon finish and success reward as "Fleur fair kind" above, 061's four
  `TRIGGER_FLEUR_FAIR_DUNGEON_FINISH_*` leaves and the game seam from 051's two events. Tests
  seen failing on `todo!()` first. In-game checks under WLD-349, not run.
- [11-30-2026] WLD-389's settle record on `feat/world-play-fleur-fair-finish-irodori-settle`:
  `chess_dungeon_settled` and `IrodoriChessLevelBin` (lock blessed), as "Fleur fair and Irodori"
  above. Tests seen failing on `todo!()` first.
- [11-30-2026] Review fix on `feat/world-play-fleur-fair-finish-irodori-settle`: the success
  reward is 200 of item 119, which player core refused whole; it is now the fleur fair token as
  official `addToken` ("Fleur fair kind", Tokens), with `token` and `obtained_token` in
  `FleurFairDetailBin` (lock blessed) and `obtainCoinLimit` read by 017. Test
  `a_won_dungeon_adds_its_tokens_up_to_the_latest_sections_limit` seen failing on `todo!()`
  first. WLD-349's in-game checks reworded to the tokens, not run.
- [11-30-2026] (20:53:26) FEA-346 on `feat/feature-activity-gacha-robots`: the gacha activity
  kind (2703) is built as designed under "Gacha activity", with an `on_pre_start` hook on
  `ActivityKind` (official `onPreStart` runs before the new record's conds) and
  `GachaActivityDetailBin` in the save (lock blessed). Every test listed there was seen failing
  on `todo!()` first. Not built: the trifle event (no 7.2 event carries its item), the friend
  gift, the GM commands and the `robot_guar_rate` branch (0 in 3.4). The target table is 079
  "Gacha activity targets"; the in-game checks are recorded unticked under FEA-346, not run.
- [11-30-2026] Review fixes on `feat/feature-activity-gacha-robots` (FEA-346), main merged: the
  stage change saves before it reports the stage watcher; a later robot keeps the stage full
  until it moves or the next login (`KeptFull`), as official; a record opened on the base kind
  gets the start setup and its met stage opens at login (official runs `onPreStart` at every
  start, so not a gap). Tests seen failing first, except the watcher order pin. The login
  percent notify and the lifecycle's watcher and cond order stay recorded gaps. Not run in-game.
- [11-30-2026] FEA-285 part 1 on `feat/feature-activity-stub-kinds-1`, designed under "Stubbed
  kinds, part 1": the salesman reward, the echo shell kind, the spice kind (the server exec, else
  the row's open day, 079 "Spice stage opens") and the bartender order cancel, built on the base
  schema on the banked answer (q368) where 7.2 has no command id. Not built: the bartender
  formulas and orders, the blessing picture accept, the Lantern Rite fireworks reform, the rhythm
  festival and the Sea Lamp contributions; the echo shell's gadget, chest and dungeon hooks are
  not wired in the game seam. Tests seen failing first, except the 017 row reads and the 061
  leaf check, written with their code. In-game checks under FEA-285, not run.
- [11-30-2026] (build-first sprint, FEA-285 batch 2) Built the Graven Innocence photos under
  "Stubbed requests, part 2": `finish_photo` and its seam handler, the kept objects in the
  detail and `GRAVEN_INNOCENCE_PHOTO_COMPLETE_NUM` as 061's leaf; its stub row is gone. Not
  built in this batch: buoyant combat, electrohercules, sumo, coin collect skill, Aster mid
  difficulty, gacha reward, the 3.4 arena start, the Irodori chess entry, the roguelike runes,
  shikigami and avatar switch, the rogue diary start and the roguelike dungeon kind (FEA-283).
  Tests seen failing first. In-game check under FEA-285, not run.
- [11-30-2026] Review fixes on `feat/feature-activity-stub-kinds-1`, with FEA-285 part 2 merged:
  `take_shell` resends the info after `EchoShellUpdateNotify`, as official `addVoice` (test
  `a_taken_shell_resends_the_info_listing_it`, seen failing first); the kinds share one
  `MAIN_WORLD_SCENE`; the Graven photo check is blocked on PRO-181, not client recovery.
- [11-30-2026] `feat/feature-activity-vintage-market-store` (FEA-341): "Vintage market store" is
  built on the base schema, on the assumed answer to q368 (none of the six requests has a 7.2
  command id). The market cond execs, rounds and aim draws, the store play start and finish,
  slots, strategies, deliveries, env and npc events, help cooldowns, dividends and coins A, B
  and C on the activity; player-core classifies coins 148 to 150 as applied virtual items and
  061 gains the `VINTAGE_MARKET_CONTENT_FINISH` leaf. The game seam does not deliver
  `SendVintageDividend` yet. In-game checks under FEA-341, blocked on client recovery, not run.
- [11-30-2026] Review fixes on `feat/feature-activity-vintage-market-store` (FEA-341), as
  "Vintage market store" above: coins 147 to 150 refused up front through `VintageCoinCheck`
  (860 with no vintage open, `FAIL` past `u32`); popularity (147) classified and kept with the
  coins, so watcher 12016049's reward claims; the coin C delta counts the auto-grant watchers'
  coin C; an opened store sends `ActivityCoinInfoNotify`; the start answers its round only on
  success; the dividend seam's friend rule recorded. Tests as listed there. Two in-game checks
  added under FEA-341, blocked on client recovery, not run.
- [11-30-2026] Stubbed kinds, part 3 on `feat/feature-activity-stub-kinds-3` (FEA-285, FEA-283,
  build-first sprint): coin collect, electrohercules battle, buoyant combat, the 3.4 arena start
  and the roguelike dungeon's stages and runes, each with its own commit, as "Stubbed kinds,
  part 3" above. Read against official 3.4 (`CoinCollectActivity`,
  `ElectroherculesBattleActivity`, `BuoyantCombatActivity`, `ArenaChallengeActivity`,
  `RoguelikeDungeonActivity` and their `ActivityHandler` requests). Built on the base schema on
  the banked answer (q368, q369): none of the built requests has a 7.2 command id. Each test
  failed on `todo!()` first. Sumo, Aster, the bartender and the rogue diary start are not built
  (see the section). In-game checks under FEA-285 and FEA-283, not run.
- [11-30-2026] Review fixes on `feat/feature-activity-stub-kinds-3` (FEA-285, FEA-283), as
  "Stubbed kinds, part 3" above: the electrohercules pick prepares its gallery (051's
  `prepare_for`) instead of starting it; the four seam-answered requests keep their stubs for
  builds without world-play; coin collect, electrohercules and the roguelike catch up at login on
  the execs of conds met before this branch; the buoyant start echoes whenever the activity is
  opening; the roguelike content close is the kind's own flag, resent on every close. Tests
  `a_record_whose_level_open_exec_was_skipped_opens_it_on_login`,
  `a_record_whose_stage_open_exec_was_skipped_opens_it_on_login`,
  `a_record_whose_stage_and_close_execs_were_skipped_catches_up_on_login` (each seen failing
  with `met_actions` returning nothing) and
  `the_close_exec_sets_its_own_flag_and_resends_the_info_each_time`; 051's prepared gallery
  tests. In-game checks under FEA-285 and FEA-283 reworded, not run.
- [11-30-2026] Roguelike runs and the rogue diary start on
  `feat/feature-activity-roguelike-runtime` (FEA-283, build-first sprint), as that section says:
  the run rows and weight loader, the 9347 entry with its mirrored team, the level settle and next
  level, the stage records, the shikigami upgrade, the rune trigger, `ENTER_ROGUE_DUNGEON`, and
  the rogue diary kind with its start, each piece its own commit. The three requests with no 7.2
  command id are built on the assumed answer (q368). Each test failed on `todo!()` first. The
  cell runtime and the diary dungeon runtime are not built. In-game checks under FEA-283, not run.
- [11-30-2026] Review fixes on the same branch: the next level entered through `enter_from` from
  inside the settled one, the run's copies kept across levels and taken back on a logout and by
  the activity's settle, the left run resumed by 9347 and the rune and shikigami refusal only
  inside a level (q378, agent pick), no revise level without a grow row, and the 9347 fields'
  client recovery recorded. Each new test failed before its fix. In-game checks under FEA-283
  and QST-260, not run.
- [12-01-2026] Roguelike cells, give-up and the first pass reward on
  `feat/feature-activity-roguelike-cells` (FEA-283, build-first sprint), as that section says:
  the first pass reward, give-up and resume functions, the cell rows, the room runtime with its
  script calls, coins and enter notify, and the spring's team switch. Requests with no 7.2
  command id are built on the assumed answer (q368); the 9347 resume stays (q378). Each test
  failed on `todo!()` first. Cards, curses, traps, the spring ban and the room gadgets are not
  built. In-game checks under FEA-283, not run.
- [12-01-2026] Review fixes on the same branch: a temporary leave puts a fought combat room back
  to `NONE`, only elite, normal and boss rooms pay challenge coins, a level saved without rooms
  builds them on resume and keeps the boss shut until it has them, a sequence's rooms are taken
  once each, and the resume refuses a stage not open, all as official. Give-up keeps the
  request's stage in its settle info, as official. Each new test failed before its fix.
  In-game checks under FEA-283, not run.
- [12-01-2026] FEA-285 leftovers on `feat/feature-activity-aster-bartender-runtime`, as
  "Stubbed kinds, part 4" above: world-gadget's `GeneralRewardDestroyed` reaching the Aster
  camps, the buoyant combat control group's revise level, the Aster little stages, phase
  watchers, credit, token and special reward, and the bartender level runtime, each its own
  commit. Read against official 3.4 `AsterActivity`, `BartenderActivity`,
  `BuoyantCombatGallery::onStart` and `PlayerWatcherComp`. The special reward and the three level
  requests have no command id in either schema; their functions are built on the assumed answer
  (q369). Each test failed on `todo!()` or a missing field first. Not built: the Aster ability
  groups, the bartender room scene lock and the stat logs. In-game checks under FEA-285, not
  run.
- [12-01-2026] (02:37:06) Review fixes on `feat/feature-activity-aster-bartender-runtime`:
  `CLOSE_BARTENDER_CONTENT` sends the progress, the info and the info in official's order;
  `cancel_level` and `finish_level` take the handlers' 860 and -1 checks; a settle whose record
  lost the level still ends it; the seam broadcasts the Aster camps at once on a reward destroy,
  before the gadget's die Lua; the index maps Aster mission watchers by their activity's stage
  phases. The login little stage catch-up stays (an agent pick, for records whose phase opened
  before the stage existed). Each code fix has a test that failed first. Not run in-game.
- [12-01-2026] Activity kinds, the rest, on `feat/feature-activity-kinds-rest` (FEA-263, FEA-341,
  FEA-358, build-first sprint): the next vintage camp's `VintageCampGroupBundleRegisterNotify`, the
  dividend seam's `VintageDividend` offline op with its friend check, and the Irodori master
  galleries ("Irodori master galleries" above), read against official 3.4. The camp notify and
  the master cutscene and settle notifies are built on the base schema on the assumed answer
  (q368). Each test failed on `todo!()` first. In-game checks under FEA-263, FEA-341 and FEA-358,
  not run.
- [12-01-2026] Base-schema requests on `feat/feature-activity-base-schema-requests` (FEA-285,
  build-first sprint), as "Stubbed requests, part 5" says: the effigy condition pick and first
  pass reward, the effigy V2 skill choice, the fleur fair music settle, start and replay, the
  Lantern Rite fireworks `Do` and salvage marks, and the blessing accept, built on the assumed
  answer (q369). The fleur fair, blessing, fireworks, salvage mark and replay tests each failed on
  `todo!()` first; the effigy and V2 ones were written with their code. Sea Lamp and
  `AkaFesRhythmFinishPlayReq` are not built: official 3.4 has no logic for them. In-game checks
  under FEA-246, FEA-264, FEA-279, FEA-285 and FEA-367, not run.
- [12-01-2026] Review fixes on `feat/feature-activity-base-schema-requests`: the salvage marks
  measure from the main world place without a big world scene, the Lantern Rite content close
  exec and its refusals, and the login records of an old save's open music minigame. Each new
  test failed before its fix. The effigy V2 info resend stays: official `chooseEffigyChallengeSkill`
  calls `notifyClientData`. In-game checks under FEA-264 and FEA-279, not run.
- [12-01-2026] Rogue diary dungeon runtime on `feat/feature-activity-rogue-diary-dungeon`
  (FEA-283 part 2, build-first sprint), as that section says: the diary's dungeon, round room,
  room, card weight and coin rows with the stage's card and tiredness columns and the server-only
  card pool (079 "Rogue diary card pools"), the start's draw and repair info, the entry's checks,
  rooms, rounds, tiredness, repair, settle with records and watchers, the reset, and the two
  room script calls. The requests have no base or 7.2 command id, so each is a `pub fn` without
  a handler (q368, built on the assumed answer); the scene side is not built. Resources tests
  failed on `todo!()` first; the feature-activity tests ran green on their first build. In-game
  checks under FEA-283, not run.
- [12-01-2026] FEA-369 on `feat/world-ability-avatar-filter-groups` (build-first sprint): the
  activity ability groups for every kind, as "Activity ability groups" says, over 044's new avatar
  filter (CMB-167); `ActivityAbilityGroupRow` reads `avatarId`, and the game seam executes the
  intent. Each test failed on `todo!()` first. Aster's rows lack the server column until the next
  pack seeds it from official 3.4, and Aster's content close gate at login is left to `aster.rs`.
  In-game check under FEA-369, not run.
- [12-01-2026] Vintage hunting start checks on `fix/game-vintage-hunting-gallery-checks`
  (FEA-340), read against official 3.4 `onVintageHuntingStartGalleryReq`, `onPostEnterSceneEvent`,
  `checkCanStartGallery` and `VintageHuntingGallery`: the request and the arrival run
  `checkCanStartGallery`'s vintage hunting branch ("Vintage hunting, the gallery and the request"
  above). The other-player stop and a settle-time bundle unregister for an absent owner are not
  built, as official has neither. The test failed on `todo!()` first. After review the request
  also looks the gallery row up first (official `findGalleryExcelConfig`), and tests cover a
  guest, a running gallery and a refused arrival; the row test failed before the lookup. Left as
  is, older than this branch: `start_hunting` runs before the own-world check, so a guest without
  the activity gets `ACTIVITY_CLOSE` before `FAIL`. In-game checks under FEA-340, not run.
- [12-01-2026] (03:01:17) FEA-345 on `feat/world-play-chess-cards`: the chess dungeons' card
  picks, refreshes and effects, built in 051's chess play ("Chess cards"); a leaver's offer goes
  back to the standby pools. Built on the assumed answer of q368 (`ChessPickCardReq` on its base
  schema shape). The settle's exp stays blocked on 079 "Exhibition keys, series and displays".
  In-game checks under WLD-388 and FEA-345, not run.
- [12-01-2026] GCG-65 on `feat/feature-activity-gcg-auto-battle`: the `GCG_AUTO_BATTLE_CARD`
  kind (activity 5230) sends its detail at 1700 empty, as "Card game festival detail" says; its
  watchers are stepped by feature-gcg (074). The test failed on `todo!()` first. In-game checks
  under GCG-65 and PRO-320, not run.
- [12-01-2026] (21:18:44) FEA-285 on `feat/feature-activity-stub-hooks`: "Stubbed kinds, part 7",
  the echo shell gadget, chest and dungeon hooks, the Graven Innocence photo tracking marks and
  the bartender room lock. Each test failed on `todo!()` first. The photo variable and the room
  scene wait on the next pack (079). In-game checks under FEA-285, not run.
- [12-01-2026] GCG-65 on `fix/proto-v72-roguelike-detail-artistry-open`: the
  `GCG_AUTO_BATTLE_CARD` kind sets the detail's `is_mode_open` (7.2 1) while its schedule's mode is
  open, by the festival flag's rule ("Card game festival detail"). The test failed first. The
  roguelike detail now goes out on 7.2 at `ActivityInfo` 1468, and `RogueSwitchAvatarReq` decodes
  on 1365 without the dungeon and room the spring check reads (FEA-283, PRO-178). In-game checks
  under GCG-65, PRO-178 and PRO-320, not run.
- [12-01-2026] FEA-283 on `fix/proto-v72-roguelike-detail-artistry-open`: `switch_avatar` takes
  the running level's dungeon and the player's room when the request names neither, as the 7.2
  `RogueSwitchAvatarReq` does. Built on the assumed answer to the open question
  ("`RogueSwitchAvatarReq` on 7.2"). The test failed first. `RogueSwitchAvatarRsp` has no 7.2
  command id, so nothing answers on 7.2. In-game checks under FEA-283 and PRO-178, not run.
- [12-01-2026] FEA-267 and FEA-340 on `feat/feature-activity-vintage-fungus-runtime`: the fungus
  training runtime ("Fungus training runtime"): fungus select, backups, rounds, the per-dungeon
  snapshot and the last round's score, which steps `FUNGUS_FIGHTER_TRAINING_REACH_SCORE`. Built
  on the assumed answer of q368 (select, backup and clear on their base schema shapes). Vintage
  hunting's `VINTAGE_HUNTING_FINISH_BOSS` needed no code: "Vintage hunting" already reports it
  from the third stage's settle. The tests failed on `todo!()` first. In-game checks under
  FEA-267 and FEA-340, not run.
- [12-01-2026] FEA-267 review fixes: the content close clears the training runtime and every
  snapshot through the new `ActivityKind::on_content_closed` hook (official `clearAll`), and a
  closed content starts no run; the last round's settle notify goes out after the dungeon's
  settle; a round with no transfer point resends the runtime data; the console's select finds
  the control group before spawning. The transfer point is a seeded 3.4 value, not server data.
  The new tests failed first. In-game checks under FEA-267 reworded for 8102, not run.
- [12-01-2026] FEA-358 and FEA-343 on `feat/feature-activity-snowman-chess-gallery`: the Irodori
  chess settle's new best reports `TRIGGER_IRODORI_CHESS_STAGE_REACH_SCORE` ("Fleur fair and
  Irodori"), and the winter camp snowmen are built ("Winter camp snowmen"): the request's checks
  in the game seam, run by the console's `wintercamp snowman` as the 7.2 client has no command id
  for it, the held part limit, the saved parts, the detail's used items and the snowman watcher.
  Tests failed on `todo!()` or the dropped report first. In-game checks under FEA-358 and
  FEA-343, not run.
- [12-01-2026] FEA-373 on `feat/game-to-the-moon-obstacle-h5-red-dot`: `h5_activity.rs` keeps official
  `PlayerH5ActivityComp`'s client red dot timestamp. `SetH5ActivityRedDotTimestampReq` (4759)
  stores it unchecked as `H5RedDot` in the new `feature-activity/h5-activities` part
  (`H5ActivitiesCompBin`, official `PlayerH5ActivityCompBin`). It is taken with `on_notify`:
  `SetH5ActivityRedDotTimestampRsp` has a command id in neither schema, and
  `GetAllH5ActivityInfoReq`, whose reply returns the timestamp, has none either, so nothing reads
  it back yet. The web event list (official schedules, `H5ActivityIdsNotify`) is not built. Tests
  failed on `todo!()` first. In-game check under FEA-373, blocked on client recovery of those
  ids. Brick breaker's `SingleStartBrickBreakerReq` is recorded unbuilt as FEA-374 (no 7.2 reply
  id, a limited 3.x event).
- [12-01-2026] FEA-343, FEA-358 and FEA-373 on `fix/proto-v72-client-recovery-batch-1`, static
  analysis of the 7.2 client (009 12-01). Its custom gadget edit sender builds a request only for
  the furniture, flower, island mountain, cat cafe, fairy tale and adventurer statue types: no
  snowman or Irodori flower request exists, so those checks are blocked on a prerequisite (28663
  is the adventurer statue's, 23830 the island mountain's). No 7.2 code builds
  `SetH5ActivityRedDotTimestampReq` (4759); `GetAllH5ActivityInfoReq` and
  `SetH5ActivityRedDotTimestampRsp` get base commands 2004 and 2005 (the assumed answer, as the
  world watcher messages got), so the red dot handler stays as built.
- [12-01-2026] (21:55:00) Design, the activity score GM (`feat/feature-activity-score-producers`,
  ACC-300), read against official 3.4 `procActivity`'s `SETSCORE` and `SETSCORELIMIT`,
  `BaseActivityGmTool::setScoreByGm` and `setScoreLimitByGm`:
  - `score::add_score_by_gm(world, player, activity, amount) -> Result<u32, Retcode>`: ours, a
    caller of `add_score` (official `addScoreWithLimit`) on an opening record (official GM's
    `isOpening` check, `ACTIVITY_CLOSE` otherwise), answering what it added, so the score rows,
    the info and the `ACTIVITY_SCORE_EXCEED_VALUE` watchers move as a play's add would.
    Official's own `SETSCORE` sets the score outright and moves no watcher; not built.
  - `score::set_score_limit_by_gm(world, player, activity, limit) -> Result<(), Retcode>`:
    official `SETSCORELIMIT`, the raw limit on an opening record, then the info. An activity
    whose conds set no limit (2027's have no server row) takes score only after it.
  - 034: stock `activity score <activity_id> <amount> | activity setscorelimit <activity_id>
    <limit>` (node `command.activity`, Online, custom).
  - Tests first, each against a `todo!()`: feature-activity
    `the_gm_score_adds_through_the_limit_and_answers_what_it_added`,
    `the_gm_score_and_limit_refuse_an_activity_with_no_open_record`,
    `the_gm_score_limit_sets_the_raw_limit_and_sends_the_info`; game
    `activity_parses_score_and_setscorelimit_and_refuses_a_bad_line`. The client side is the
    in-game checks of FEA-228, FEA-234 and FEA-363.
  - Not built, no producer of a score kind: official 3.4 calls `addScoreWithLimit` only from
    the hide and seek settle (above, 11-27) and the Lantern Rite boat settle
    (`LanV3BoatMultistagePlay`, its sum the settle's exhibition scores, server-only as hide and
    seek's, 079 "Exhibition keys, series and displays"), and that play is not built. Film
    Festival 2027 is newer than 3.4: no official source says which of its plays raise the score,
    and its conds have no server row, so nothing sets its limit (079 "Activity schedules and
    conditions").
- [12-02-2026] FEA-380 on `feat/feature-match-mp-play-open`: `OPEN_MP_PLAY` and `CLOSE_MP_PLAY`
  are read (resources) and run on every activity as official `execAction`, asking the seam with
  `ToggleMpPlay` (`mp_play.rs`), as the cond exec section now says. Tests seen failing first.
- [12-01-2026] FEA-381 on `feat/feature-activity-h5-events`: web events ("Web events"):
  `excel/h5_activity.rs` loads the event and watcher rows and the optional
  `Server/H5ActivitySchedule.json` with official 3.4's checks, and `h5_activity.rs` keeps a
  record per open schedule that owns the event's watchers, as official `PlayerH5ActivityComp`
  and `H5Activity`, sends `H5ActivityIdsNotify` at rank 5500 and answers
  `GetAllH5ActivityInfoReq`. The schedules are server data (`079#web-event-schedules`). QST-160's
  and QST-167's web event checks now run with a pack row. Tests failed on `todo!()` first.
  In-game checks under FEA-381, QST-160 and QST-167, not run.
- [12-01-2026] FEA-381 review fixes on `feat/feature-activity-h5-events`: each record keeps its
  watchers' progress and re-adds them with it, as official, so a schedule opening in another's
  closed tail no longer loses progress; a record whose schedule left the pack takes its watchers
  with it; a loaded record takes its event from the schedule row. Tests failed first.
- [12-02-2026] FEA-285 and QST-181 on `feat/feature-activity-salesman-requests`: the salesman MP
  kind is built as the "Salesman MP kind" section says (resources `excel/salesman.rs`,
  feature-activity `salesman_mp.rs`, player-watcher's `DELIVER_ITEM_TO_SALESMAN` leaf, types'
  `SALESMAN_ALREADY_DELIVERED`); the three salesman requests leave `stubs.rs`. Tests seen failing
  first. The 7.2 detail fields beyond `status`, `day_index` and the reward map stay unmapped in
  the protocol, so the special reward check waits on that mapping (CHECKLIST, client recovery).
- [12-02-2026] Review fixes on `feat/feature-activity-salesman-requests`: the special drop checks
  the bag on every item the drop could give before the roll counts (player-core
  `check_drop_loose`, official `checkFrontLooseGrantDropItems`), and the daily refresh rechecks
  the conds before the info, as official `onRefresh`. Tests seen failing first.
- [12-02-2026] On `feat/resources-fish-drop-bonus-schedule` (FEA-243, FEA-364): bonus activities
  open as official 3.4: each `BonusActivityExcelConfigData` row whose conds hold, its tag (type 2)
  in `OpActivityStateNotify` ("Operation activities", `bonus.rs`). The optional
  `Server/BonusActivitySchedule.json` loads with official's schedule checks; official 3.4 gives
  bonus activities no window, so its rows gate them only behind `[game.activity]
  bonus_activity_windows`, off by default (stricter than official). Progress, claims and the
  finished list are not built. Tests seen failing on `todo!()` first; in-game check under
  FEA-243, not run.
- [12-02-2026] On `feat/resources-fish-drop-bonus-schedule` (FEA-243, FEA-364), review fixes: an
  open bonus activity adds its row as a player-watcher `BonusActivity` watcher and a closed one
  deletes it, as official `checkAndOpenBonusActivity` and `checkRevertBonusActivity`; quest and
  parent quest finishes, avatar level ups and new avatars run official
  `checkIsAnyOpActivityCanOpenAndNotify` beside the level up; the 60 s timer re-checks bonus
  activities only with `bonus_activity_windows`. `Server/BonusActivitySchedule.json` no longer
  fails the load on a window ending at its begin or an id with no excel row (dropped with a
  warning). Tests seen failing first; in-game check under FEA-243, not run.
- [12-02-2026] On `feat/world-play-ranked-match-level-watchers` (QST-145): the ranked match plays
  report their levels ("Activity play levels"): resources load the four ranked match level tables,
  the game seam hands every `GallerySettled` to `ranked_match_settled` like an official 3.4
  activity's `onGallerySettleEvent`, and the level naming the gallery reports its play key and
  level with the settle's success, score and seconds; GM `rankedmatch finish` (ours) reports a won
  level with a given score. The settle score reads 0: the levels' group Lua is missing and the
  event never reruns (`079#ranked-match-level-scores`). Built on the assumed readings of the play
  level kinds. `each_table_s_gallery_finds_its_play_key_and_level`,
  `a_settled_ranked_match_gallery_reports_its_play_and_level` and the GM parse test seen failing
  on `todo!()` first; `a_level_row_reads_its_7_2_shape` tests a serde derive with nothing to stub,
  and `a_lost_or_other_gallery_moves_no_ranked_match_watcher` fails only on the `todo!()` (a no-op
  body passes it). In-game checks under QST-145, not run.
- [12-02-2026] (09:02:30) On `feat/feature-activity-scene-mp-play-cond` (FEA-384), against
  official 3.4 `BaseActivity::checkCondIsMeet`, `updateCond` and `internalUpdateAllConds`:
  `SCENE_MP_PLAY_ACTIVATED` holds while the player's scene play of `param[0]` is activated,
  through `ScenePlayReads`, which the game seam answers from 071's records ("Scene mp play
  activated cond"). Dragonspine's 3001203 and 5020's 5020010 now meet and open their plays; the
  cond pass after the open expires them, 3001203's expire exec closing play 3, as official. Tests
  seen failing on `todo!()` stubs first. In-game checks under FEA-384, not run.
- [12-02-2026] (09:24:00) On `feat/feature-activity-day-execs` (FEA-384, FEA-380), against
  official 3.4 `BaseActivity::updateCond` and `execActionVec` and the 3.4 `NewActivityCondData`
  day conds: the 7.2 day execs need no runner ("7.2 day execs"), as each is a meet exec of a
  `DAYS_GREAT_EQUAL` cond the cond pass already runs once on its day; a second runner would
  double every exec. No code change; FEA-384's and FEA-380's lines and 071's say so.
- [12-02-2026] (08:10:00) On `fix/feature-activity-group-gating`, against official 3.4
  `execAction`, `isGroupValid` and `rewriteGroupAction`: `FORBID_GROUP` and `ACTIVE_GROUP` stay
  log-only as execs; a met `FORBID_GROUP` meet exec now holds its groups back at load (046 rule 8),
  and a group's `rely_start_world_level_limit_activity_id` no longer keeps it unloaded (only
  groups without `dynamic_load` were held back by it). In-game: WLD-110.
- [12-02-2026] On `feat/feature-activity-banner-and-reruns` (FEA-391, FEA-395 to FEA-397), against
  official 3.4 `BaseActivity::onLogin`, `checkAndTryNotifyBanner`, `MusicGameActivity`,
  `SumoActivity` and `PhotoActivity`: the login resends the banner of a met or expired cond
  carrying it, and the Sumo, Photo and Music game reruns get their kinds ("Login banner and the
  rerun kinds"). Tests seen failing on `todo!()` stubs first. In-game checks under FEA-391 and
  FEA-395 to FEA-397, not run.
- [12-02-2026] Review fixes on the same branch ("Login banner and the rerun kinds"): photo
  activities whose conds open no position run as the base, records opened before the kinds are
  laid out at login, the music flag needs a cond watcher, and a calendar landing between a login
  hook and its burst sends one banner. Tests seen failing on `todo!()` stubs first.
- [12-02-2026] On `feat/feature-activity-table-readers` (FEA-242, FEA-243, FEA-339, FEA-344),
  against official 3.4 `BaseActivity::selectAvatarCard`, `PlayerSignInComp` and
  `NewActivityExcelConfigMgr`: the avatar card pick runs official's checks, cost and reward
  ("Handlers"); bonus activities keep saved records with their finish, update notify, reward tag,
  finished list, info and claim ("Operation activities"). `NewActivityTimeGroupExcelConfigData`
  loads, checked as official, but its behaviour (official `REGISTER_GAME_TIME_DYNAMIC_GROUP`
  execs and the game hour refresh of the main world's groups) is not built: no 3.1 to 4.0 or 7.2
  cond or day exec names the action, and its seven rows are the one-off find hilichurl
  activity's (5024). The tests were written against `todo!()` stubs, but the run deadline cut the
  failing run, so they were first run against the implementation. In-game checks under FEA-243
  and FEA-339, not run.
- [12-02-2026] (21:20:37) Client recovery: the 7.2 client's bonus activity module sends
  `BonusActivityInfoReq` on 27856 (no fields) and `GetBonusActivityRewardReq` on 4668 with
  `bonus_activity_id` at 3 and a second uint32 at 1 that base has no field for; both are mapped
  in the protocol's 7.2 overrides, so the existing handlers answer a 7.2 claim. In-game check
  under FEA-243, not run.
- [12-02-2026] (21:42:30) On `feat/player-core-activity-token-spend`: the activity token spend
  task is built. Items 115, 127, 128, 134, 137, 139, 151, 152 and 190 classify as
  `AppliedVirtual::ActivityCoin`; a grant adds to `ActivityCoins` (a sum past `u32` refuses
  with `ITEM_EXCEED_LIMIT`), `count` reads it, a cost short of it answers
  `ITEM_COUNT_NOT_ENOUGH` and pay takes it. Agent pick: one counter in player-core rather than one
  per activity kind, since none of these activities has a kind yet; clearing on activity end and
  showing the counts in each activity's info wait on those kinds. The failing run before the
  implementation was cut by the run deadline; main's
  `a_pick_priced_in_an_activity_token_no_spend_covers_is_refused` pinned the refusal it replaces.
- [12-02-2026] (22:07:00) On `feat/player-core-activity-token-spend`: item 134 moved off
  `ActivityCoins` to `AppliedVirtual::RoguelikeCoinC`, checked and taken through player-core's
  `RoguelikeCoinSpend`, which the roguelike kind installs over its `RoguelikeDetailBin` coin C
  (closed: `FAIL`, short: `ROGUELIKE_COIN_C_NOT_ENOUGH`, then `ActivityCoinInfoNotify`, as
  official `subVirtualItem`); a priced pick still maps any cost refusal to 609. A grant of 134
  stays refused with `FAIL` until an add path reaches the kind. The roguelike pick test ran
  against `todo!()` stubs first.
- [12-02-2026] (23:00:55) Client recovery (r100, FEA-339): the 7.2 client holds no
  `isNotConsumeItem`, and its pick pages refuse to send a priced pick while the token count
  they read is short of the row's cost: for 122, 130, 137 to 139 and 190 the owning activity's
  `activity_coin_map`, for other ids the held items ("Handlers", avatar selection). The
  free-row reading stands; the FEA-339 Lantern Rite check now waits on activity infos carrying
  190, and its coin C check on what fills the held count of 134, both outside this docs-only
  change.
- [12-02-2026] (23:02:00) On `feat/feature-activity-roguelike-coin-c-grants`: item 134 grants
  through player-core's new `RoguelikeCoinGrant`, which the roguelike kind installs over its
  `RoguelikeDetailBin` coin C (Tasks, "Roguelike coin C grants"): `check_grant` answers
  `ACTIVITY_CLOSE` with no roguelike open and `ROGUELIKE_COIN_C_EXCEED_LIMIT` past `u32`,
  `room_for` agrees, `item::count` reads it, a grant adds it and sends `ActivityCoinInfoNotify`,
  and `check_coin_c` answers `ACTIVITY_CLOSE` with none open. Coins A and B (132, 133), which
  official adds the same way, still classify as no applied virtual item. Every new test ran
  against `todo!()` stubs first; FEA-339 holds the in-game check.
- [12-02-2026] (23:16:46) On `feat/feature-activity-coin-map` (FEA-339): built as designed
  under "Activity coin map". Each `ActivityCoins` coin shows in the `activity_coin_map` of the
  activity that owns it, by official 3.4's coin routing (115 to 1302, 127 and 128 to 2001, 137
  and 139 to 2402) or the row's `activityCoinIdList` (151 and 152 on 2017, 190 on 2045, matching
  the 7.2 client's lookup of 190 on type 6303), and a grant or payment of one sends
  `ActivityCoinInfoNotify` for each opening owner. Coin C (134) is left to the roguelike kind.
  In-game check under FEA-339, not run.
- [12-03-2026] (01:00:00) On `feat/feature-activity-roguelike-coins-a-b`: items 132 and 133 grant,
  count, check and pay through the open roguelike's coins A and B, as coin C does (Tasks,
  "Roguelike coins A and B"): player-core's `AppliedVirtual::RoguelikeCoin` carries the coin to
  `RoguelikeCoinGrant` and `RoguelikeCoinSpend`, past `u32` answers the coin's own exceed code
  (10034 to 10036) and short its own not-enough code (10031 to 10033). Every new test ran against
  `todo!()` stubs first; FEA-283 holds the in-game check, not run.
- [12-03-2026] (01:25:00) On `feat/feature-activity-roguelike-coins-a-b`: the shikigami upgrade
  rereads the detail after its payment and the first pass reward writes it before its grant, so
  a coin A payment or a coin B grant is no longer undone; coin B pays through `pay` with its
  notify. The new tests failed on the old code first.
- [12-03-2026] (01:18:00) Client recovery (r101, FEA-283, FEA-339), static read of the 7.2
  client: the held count the Lantern Rite contract page reads for 134, like 132 and 133, is the
  bag's stack count, which official never fills with coin C, so that page sends no pick priced
  in coin C; no 7.2 code reads the roguelike detail or runs a roguelike page, so the
  detail's unnamed v72 fields cannot be named from the client and nothing sends the shikigami
  upgrade ("Roguelike runs", client recovery). Docs only; the server keeps official's checks.
- [12-03-2026] (01:32:53) Client recovery (r102, FEA-339, docs only): the 7.2 client picks no pick
  page from the row; each page is bound to its own activity ("Handlers", avatar selection,
  12-03). The roguelike activity (2008) has no compiled page that sends a pick, so the 7.2 client
  cannot send a 134-priced pick, and the FEA-339 coin C pick check is now blocked as a
  prerequisite; the coin C grant half of that check stays. The page r100 called shared is the
  Lantern Rite contract page. 29382, mapped as `DoRoguelikeDungeonCardGachaRsp`, is a quest
  reply read by the mutual quest dialog, not a roguelike draw (009 12-03).
- [12-03-2026] (02:34:02) Client recovery (r102 review, FEA-339, docs and protocol): the request's
  fifteen call sites are listed under "Handlers" with their pages and activities. Lantern Rite
  2045 (type 6303) sends its pick from its 6.3 exchange dialog, which reads its token from 6303's
  `activity_coin_map`, so the 2045 checks stay open. The activity page builds no sub page for type
  2201, and the never-built test finds the live pages whose constructors are inlined. 29382 and
  5848 are now mapped as `QuestMutualContinueRsp` and `QuestMutualContinueReq` (009 12-03).
- [12-03-2026] (03:10:00) On `feat/world-dungeon-revive-refresh`: the ops red points (FEA-400)
  are built: `RedPointConfigRow` from the optional `Server/RedPointConfig.json` with official's
  load checks, and `red_point.rs` sending `UpdateRedPointNotify` on the timer, the daily refresh
  and a level up. Agent picks: the daily second counts in the region's time zone, and a daily
  refresh before the login's check sends nothing. The rows are recorded in 079 "Ops red points".
  The feature-activity tests failed on the stubs first; the in-game check is not run.
- [12-03-2026] (03:40:00) Review fixes on `feat/world-dungeon-revive-refresh`: on a DST fold the
  next daily red point refresh is the second pass through its local time, not a time already
  gone, so the timer stays armed; the daily tests pin literal instants (UTC and UTC+8). The fold
  test failed on the old code first.
- [12-03-2026] (02:08:07) Stale lines on `docs/stale-plan-and-blocker-lines`, docs only: the fungus
  training runtime, the chess play's settle, exp, coin and punish window with
  `EnterChessDungeonReq`, the slab loop's `finishChallengeId` pack seed, and its first pass and
  score rewards with `last_difficulty_id` and the start's score check are built or in the live pack;
  their tasks are ticked.
- [12-03-2026] (07:30:00) Review fixes on `feat/feature-activity-rogue-diary-scene` (FEA-283):
  leaving takes the card buffs off even once the diary closed, a reload of a round both fought
  and repaired is refused and drops the progress, the world preset builds `PoolMonsters` once,
  and the card ability groups come from official 3.4's rows in the pack (079 "Rogue diary card
  abilities" filled). The new load and leave tests failed first.
- [12-03-2026] (03:51:38) Rogue diary scene side on `feat/feature-activity-rogue-diary-scene`
  (FEA-283 part 3, build-first sprint), as that section says: the room tides, round hp
  correction, buff and preview rows, the entry's scene check and `RogueDiaryDungeonContext`, the
  load's dungeon check, the four room group events, the card buffs (079 "Rogue diary card
  abilities") and the room monster lists, with the seam's load, leave and executors. The entry
  request has no command id, so it stays a `pub fn` (q368, built on the assumed answer). Tests
  failed on `todo!()` first. In-game checks under FEA-283, not run.
- [12-03-2026] (02:40:00) On `feat/feature-activity-instable-spray`: the instable spray kind
  (FEA-401) is built as designed under "Instable spray kind": the stages, their opens and the
  finish cond, the entry checks and round 0 team, the copies, the gallery's level cache, kill
  score, buff times and round ends, and the settle with `INSTABLE_SPRAY_REACH_SCORE`. The 7.2
  client gives the entry request no command id, so the entry is a base client's only; the stage
  opens fall back to each row's `openDay` (079 "Instable spray stage opens"). The tests failed
  on the stubs first; the in-game checks are not run.
- [12-03-2026] (03:31:12) Review fixes on `feat/feature-activity-instable-spray`: the instable
  spray kind no longer lends, so its activity's end leaves the crystal link's copies (the same
  snapshot kind) alone; scene leave, logout and login still recall the spray's copies.
  `the_spray_ending_leaves_a_crystal_link_copy_alone` failed first. A kill in a spray gallery
  with no run keeps failing, the same as the gallery with no kind registered.
- [12-03-2026] Roguelike spring heal on `feat/feature-activity-roguelike-spring-rooms` (FEA-283,
  build-first sprint), as "Roguelike spring heal and room gadgets" says: the spring ban from a
  held curse, the heal function with its seam half, `is_used_spring` and the
  `ROGUE_FINISH_WITHOUT_USING_SPRING_CELL` report (061, QST-181); then the room doors and
  operators with their states, the ban's forbid state and the operator info. Guards, traps and
  the other weight-row gadgets wait on server data (079). Built on the assumed answer to q368.
  Each test failed first. In-game checks under FEA-283 and QST-181, not run.
- [12-03-2026] Main merged into `feat/feature-activity-roguelike-spring-rooms`: `is_used_spring`
  moves to field 42 after the run end's fields, and `ROGUE_FINISH_WITHOUT_USING_SPRING_CELL`
  reports from `report_run_end` with the passed stage's other settle kinds. The seam heal revives
  a dead copy with no HP change, then heals by the ratio, in official order.
- [12-03-2026] (08:40:00) On `docs/instable-spray-and-coin-collect-ids`: the instable spray entry
  has no 7.2 network surface (009, same date). The 7.2 client gives `InstableSprayEnterDungeonReq`,
  its reply, `InstableSprayLevelFinishNotify`, `InstableSpraySwitchTeamReq`,
  `InstableSprayRestartDungeonReq` and `InstableSprayRestartDungeonRoundReq` no command id, so a
  7.2 client never enters an instable spray stage, switches its team or restarts it, and never
  sees a round end. This is 7.2 behaviour, not a recovery gap: no 7.2 client can reach the
  instable spray kind's entry, rounds or settle (`INSTABLE_SPRAY_REACH_SCORE` included), a blocker
  that cannot be obtained, and 079 "Instable spray buff gacha" records the same for its
  packets. The coin collect prepare, skill choice, stage preparation and interrupt likewise
  have no 7.2 command, so the coin collect play stays unbuilt (033 and 079 "Gallery transfer
  points and timeout").
- [12-03-2026] (04:00:12) On `fix/feature-activity-trial-copy-recall`: the crystal link kind no
  longer sets `lends`, so its end no longer recalls every `SnapshotKind::CRYSTAL_LINK` copy, which
  other kinds share as official `AVATAR_SNAPSHOT_TYPE_NONE` (the instable spray's). Official
  `CrystalLinkActivity::onClear` recalls nothing; its guid recall runs at the dungeon leave, a
  failed entry and the login, all built. The test failed on the old kind first.
- [12-03-2026] (04:50:00) Client recovery on `feat/protocol-client-recovery-batch-12-03`, docs only (FEA-343,
  FEA-358, FEA-259): the 7.2 client has no command for the winter camp snowman, gift, wish,
  reward and triathlon restart requests (no client code reads the winter camp detail), for
  Irodori's flower edit, scan and fill requests, or for the expedition start, recall, take reward
  and assist list requests (009 12-03). Each is a blocker that cannot be obtained (7.2 behaviour).
- [12-03-2026] (b263, `feat/player-avatar-duplicate-conversion`, FEA-268) Summer time float
  signals built on official 3.4's `relative_order`, as "Summer time float signals" above; the
  column is in `7.2.0-wave96`'s float signal excel. The tests were written with the code, not
  seen failing first. FEA-268's ticked log check unticked and reworded, as the code behind it
  changed. Still open: the two notifies' 7.2 command ids.
- [12-03-2026] On `feat/feature-activity-treasure-hunt-v4-regions` (FEA-402, for FEA-377): the
  treasure hunt V4 kind, designed under "Treasure hunt V4 regions": 017's
  `TreasureHuntV4RegionRow` (`ActivityTables::treasure_hunt_v4_regions`), `NewActivityType`'s
  `TreasureHuntV4` at its 7.2 code 4302, the region groups, chests and done flags, and the
  `CondKind::TreasureHuntV4RegionDone` read. Agent picks recorded in the design and in
  `079#activity-group-loading-execs`; the region groups are `079#server-group-block-and-scene-lua`.
  Tests seen failing on `todo!()` first. In-game check under FEA-402, not run.
- [12-03-2026] (18:55:30) Tester finding on PLT-288 (Wavebinder stays out of the events menu after
  an operator entry ended schedule 5357001 and was removed): no server change. The ended entry
  settled the record; the pack row then reopened the same schedule id with a begin before the
  record's end, and official `processIsOngoingActivity` keeps a settled record of the same
  schedule settled (only `updateAllConds`), as step 3 above says. PLT-288's check is reworded to
  move the window without ending it, on an account whose 5357 record was never closed.
- [12-04-2026] On `fix/game-quest-teleport-and-galleries` (A-17): official 3.4
  `onFungusFighterTrainingGallerySettleEvent` settles the dungeon, whose `playerSettle` sends
  `DungeonSettleNotify`, before it sends the final `FungusFighterTrainingGallerySettleNotify`; ours
  sent the fungus notify first, as the dungeon notify waits on the queued `DungeonSettled`. The seam
  now queues the fungus notify behind it. Test
  `the_final_settle_notify_waits_until_the_dungeon_settle_is_delivered`, seen failing first. The
  FEA-267 8102 check already names this order.
- [12-04-2026] FEA-283 and PRO-178 on `fix/proto-client-recovery-12-04b`: 1365 is
  `UgcSetUpAvatarTeamReq`, not `RogueSwitchAvatarReq` (009 12-04, protocol 18ff95a), so
  `switch_avatar` no longer reads a request naming neither dungeon nor room as the player's room;
  it compares both as official does. Test `a_switch_must_name_the_running_dungeon` replaces the
  fallback's and failed first. `RogueSwitchAvatarReq` has no 7.2 command id.
- [12-06-2026] `docs/client-recovery-12-06-2`, R12-1: a 7.2 events page with a claim button is
  seen. Activity 5177 (`NEW_ACTIVITY_FURNITURE_BROADCAST`, one watcher, 1517701) draws one: FEA-337's
  ticked 5177 check claims 1517701 with `ActivityTakeWatcherRewardReq`, which the client sends
  only from a claim button, so the single claim check runs there. No
  page with a claim-all is located yet: the 7.2 batch claim's sender (009) has no page found, so
  FEA-338 stays waiting on client recovery.
- [12-06-2026] On `docs/client-recovery-12-06-1`, FEA-283's `RoguelikeGadgetInfo` numbers, client
  recovery by static read of the 7.2 client (nothing for 079): the 7.2 class holds four uint32s
  parsed at fields 1 to 4, as base. Field 4 is `cell_id`: its 7.2 member name is the one
  `BeyondRoleStatusConfigTemplate`'s list entries (field 15) hold at 1, and the 7.0 dump gives
  that entry's field and `RogueCellInfo`'s `cell_id` (13) one name, as it gives 7.0
  `RoguelikeGadgetInfo` the base numbers. The gadget's create info copies 4, 2 and 3 into three
  members and leaves 1 out, as a client with no use for `cell_config_id` would; 2 and 3 are not
  told apart by a reader. The server's base numbers stand; no change.
- [12-06-2026] On `fix/feature-vintage-hunt-scene-check`, D-36 (`vintage hunt 1` answered -1 with
  stage 1 open): official `getVintageHuntingTransferPosAndRot` reads the row's `pointId` from the
  script of its `groupId` (75028 of group 133002075 for stage 1), not from scene 3's point table,
  which has no 75028, so our `TransferDest::Point` jump always failed. `HuntingStart` now carries
  the row's `group_id`, and the start jumps within scene 3 to that group point through the Irodori
  master's `group_point_dest`. The scene checks match official's order (own world, scene 3,
  `checkCanStartGallery`: gallery row, not already in a gallery, owner alone, no quest trial, no
  quest or team lock), still all `FAIL`, and each refusal and a failed jump now log their reason
  at debug. Tests `start_hunting_names_the_gallery_and_group_point_of_an_open_stage` (renamed,
  seen failing on a zero group first), the real-pack row test with the three groups, and
  `a_hunting_start_jumps_to_its_group_point_and_one_missing_from_the_group_fails` on the seam's
  `jump_to_stage` (seen failing on `todo!()` first). FEA-340's checks stay unticked.
- [12-06-2026] (16:20:00) On `fix/feature-misty-dungeon-party`, D-40 (ACC-173) and the 2016 coin A
  checks, no server change. Official `MistTrialActivity::toClient` sends only the level data, and
  the party lineup is each level row's `trialAvatarIdList` (official `mist_trial_avatar_id_map`);
  schedule 5022001's six levels carry none in the 7.2 client's data or official 3.4's, so its
  Party Setup is empty and official refuses every pick there. ACC-173's check moved to 5114001's
  level 14 with the player's own Xingqiu. FEA-252's dungeon 7100 check has the same 5022 problem
  if it is entered from the page. Official coin A comes from bargains, trader deliveries, store
  rounds with their NPC events, help dividends and any grant of item 148; only the bargains
  (16000 in all) are reachable from the 7.2 client, so FEA-356's and FEA-336's checks add the rest
  with `give 148`, which lands on the open vintage (`vintage_market::on_player_event`).
- [12-06-2026] On `fix/feature-vintage-hunt-start`:
  - A-48 (after a kick mid-hunt and 150 s offline the login still listed bundle 20160101, with a
    delete 2 ms later): official `tryUnregisterHuntingGroupBundle` unregisters in place before
    `notifyAllData`, while ours raised `UnregisterGroupBundle`, which settled after the login burst.
    The login now drops each held hunting bundle in place through the new
    `GroupBundleReads::unregister_now`, so the burst's `GroupLinkAllNotify` no longer lists it.
    Test `a_login_forces_out_every_held_hunting_bundle_in_place_and_a_relogin_keeps_them` (renamed,
    seen failing first).
  - A-47 (no boar spawned, as nothing set group 133002075's `start`): no server change. Official
    sets it from control group 133002146's `SLC_onStageReady`, which the gallery's stage 1 avatar
    ability calls on scene load. That group is dynamic and loads only through activity cond
    2016011, which needs quest 7367701 finished within activity days 1 to 18; the test account
    had it running, so the call found no script, as it would on official. Boar kills then reach
    the gallery score through 133002146's `add_*_cnt` variables. FEA-340's stage 1 check now
    names the precondition.
- [12-06-2026] (17:55:00) CAT-7 on `fix/feature-home-guest-init-and-5017-tab`, static reading of the
  7.2 client, no server change: the 5017 tab drew a blank page while the info carried the paths.
  The expedition page (activity type 1301, constructor 0x152FB88E0) returns from its load
  (0x152FB9A60) before reading any info when its prefab lacks the page's view, and its refresh
  (0x152FB89F0) reads only `is_content_closed`, `content_close_time` and `expedition_count`, each
  sent or at its default. FEA-259's check now carries a script rerun reading that view.
- [12-06-2026] `feat/feature-activity-partials` (FEA-349): the notify mail's template reward is
  checked (`check_and_record_mail_reward`) before the flag is set, so a refused reward leaves the
  mail unsent for the exec's next run, as official; the game's mail executor no longer checks it.
  Test seen failing first: `a_notify_mail_whose_reward_is_refused_is_not_marked_sent`. FEA-349's
  checks are unticked for a rerun, not run.
- [12-09-2026] (02:26:19) `feat/player-quest-unanswered-requests`, PRO-327's tower defense
  requests (design): `TowerDefenseEnterDungeonReq` (7.2 2703, reply 3364) and
  `TowerDefenseOperationReq` (1648, reply 4188) belong to the tower defense activity, which has no
  module. They sit in `cmd_tower.proto`, outside `activity_stubs!`, so `stubs.rs` registers them
  apart as fallbacks answering `ACTIVITY_CLOSE`, the enter request's level, skills and restart flag
  echoed, the operation's op echoed. One in-game check each (PRO). `TakeTowerSkipRewardReq` has
  no 7.2 cmd id and is left.
- [01-01-2027] `feat/feature-activity-view-marks`, view marks (FEA-439, design): the 7.3 client
  copies `ActivityInfo`'s repeated uint64 at 483 once into a list per activity (0x14ED46420), sets
  bits below 63 in the entry of a mark's index and sends the whole entry in
  `SetActivityViewMarkReq` (0x14ED46180). Callers use index 0 and 1. The record ors the bits by
  index, at most 16 entries, and the info lists them. No reply and no info resend, as the client
  keeps its own copy until the next login. Event 5338's dot does not use them: the client keeps it
  as a seen red point. Tests: the marks across a relog and refused, the two wire tags. In-game:
  FEA-439.
||||||| 4fcc6c246
- [01-01-2027] `fix/feature-activity-register-version`, the registration version cond (design):
  `REGISTER_VERSION_CONFIG_ID_GREAT_EQUAL` (6012001 on 601, 6015001 on 702) holds up to 702, read as
  7.2: the save keeps no registration version, and 7.2 is the oldest client served by default. A
  later version stays unknown. 6015 also keeps its 42 day registration limit. Test
  `every_account_registered_on_the_oldest_served_version_or_later`. In-game: FEA-339.
