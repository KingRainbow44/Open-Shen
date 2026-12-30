# Human - Quest Core

"Design fully, mark newer quests blocked"

"World / player / features"

"Pure logic, outbox + events"

"Drain to fixpoint after each handler"

"Own schema, modelled on official"

"Use 7.1-era Lua for 7.2", "Publish built packs", "Seed server overlay from fan-made data"

"World first"

---

# Agent - Quest Core

## Scope

Builds the core of `crates/open-shen-player-quest`: the per-player quest state (sub quests, parent
quests, chapters, quest variables, global variables, time variables), the operation queue that
accepts, starts, updates, finishes, fails, cancels, rolls back and removes quests in the official
order, the client notifies and their order, login refresh and the login burst, persistence, the
cached facts conditions read (`QuestFacts`), the quest step data model the pack must provide, the
startability gate and the `quest-report` validation command (offline, and live inside a running
game server), reward granting, random parent
quests, inference pages, and the packet handlers that touch only quest state.

Left to other plans: every cond, content and exec handler, the `QuestTrigger` input enum and the
quest intents (`059_QUEST_HANDLERS`); talks, bargains, item giving, daily tasks, random tasks,
hangouts and personal lines, which live in the same crate (`060_QUEST_TALK_TASKS`); the seam
routes and intent executors (`032_GAME_SEAM`); the login sequence that calls the burst
(`031_GAME_LOGIN_SAVE`); the quest Lua share configs' reader helpers (`019_LUA`); the pack format
of the overlay table (`018_RESOURCE_PACK`); GM commands (`034_GAME_COMMANDS`, which call the API
below).


## Depends on

- 020_ECS_CORE, 021_ECS_PERSIST_MOVE: `Plugin` (with `api`, the `PLUGIN_API` literal 1), `Registrar`
  (`on_request`, `on_notify`, `on_event`, `on_player`, `persist`, `init_world`, `react`),
  `PlayerPhase`, `HandlerCtx`, `emit`, `request`, `Outbox`, `Recipient`, `Timers`, `TimerSpec`,
  `Clock`, `WallClock`, `PersistEntry`, `SaveCx`, `LoadCx`, `DirtyCx`, `changed_on_root`,
  `GameData`.
- 031_GAME_LOGIN_SAVE: `LoginRank`, `Registrar::login_notify`, rank 700 for quest.
- 032_GAME_SEAM: names already used there and kept here: `QuestFacts`, `QuestTrigger`,
  `trigger(&mut World, Entity, QuestTrigger)`, `QuestStateChanged { uid, quest_id, state }`.
- 054_PLAYER_BASIC: `PlayerEvent`, `PlayerEventKind`, `emit_player`, `CondKind::{QuestFinished,
  MainQuestFinished}`, `register_cond`, `open_state::recheck`, `DailyRules`,
  `PlayerEventKind::DailyRefresh`, `player_core::intent::TransferPlayer`.
- 055_PLAYER_ITEM: `item::grant(&mut World, Entity, &[ItemCount], ActionReason) -> GrantReport`,
  `item::grant_with_stack_limit` (same signature, gain items), `check_cost` and `pay` (quest
  item removal), `ItemStacks::count`, `ItemHistory`, `ActionReason`
  (`QUEST_REWARD`, `QUEST_ITEM`, `QUEST_ACTION`, spelled as 008's generated constants).
- 056_PLAYER_AVATAR: `SnapshotKind`, `mirror::snapshot(&mut World, Entity, source: Guid,
  SnapshotKind) -> Result<Guid, Retcode>`, `mirror::remove_kind(&mut World, Entity, SnapshotKind)
  -> u32`, for quests that lend avatars.
- 057_PLAYER_TEAM_PROGRESS: `WorldFacts { players, in_own_world }`, `team::unlock` with
  `TeamLockBy::Quest` for a parent that locked the team, `team::push_override`,
  `team::pop_override` and `OverrideSource::Quest(QuestId)` for lent avatars.
- 003_TYPES: `Uid`, `QuestId`, `MainQuestId`, `TalkId`, `SceneId`, `GroupId`, `ItemId`,
  `ItemCount`, `RewardId`, `UnixMillis`, `Retcode`. Assumed additions for ids that pack rows
  carry: `ChapterId(u32)`.
- 017_RESOURCES_TABLES: `Table`, `MultiTable`, `reward::items`, `Area::Quest`. This plan specifies
  the quest rows below; they are written into `open-shen-resources` (`excel/quest.rs`,
  `binout/quest.rs`, `server/quest_accept.rs`) by the first task.
- 019_LUA: `Vm::load_chunk`, `ChunkKey::QuestShare(MainQuestId)`, `TableReader`.
- 030_GAME_RUNTIME (assumed addition, reconcile there): a way for the game binary to insert a
  process-wide `Arc` resource into every new world. The quest share configs (`QuestScripts`) are
  read once at startup by the game crate, since this crate may not depend on `open-shen-lua`.
- 034_GAME_COMMANDS, 035_ADMIN: the `quest` command's `--force` flag and node, and the live
  report as a console command and admin op (below). 034 resolves a quest name, a main quest
  title, through `QuestTables::subs_of`: `quest accept <name>` takes the first sub quest and
  `quest finish <name>` lists them.

## Design

### Module layout

```
crates/open-shen-player-quest/
  Cargo.toml        deps: open-shen-ecs, open-shen-player-core, open-shen-proto,
                    open-shen-protobuf, open-shen-resources, open-shen-types, bevy_ecs,
                    thiserror, tracing
  proto/save.proto  QuestCompBin and friends (Persistence)
  src/lib.rs        PLUGIN, public re-exports
  src/state.rs      QuestBook, SubQuest, ParentQuest, Chapter, the three state enums
  src/ops.rs        QuestOp, QuestOps, run_ops (the official QuestOperator)
  src/lifecycle.rs  accept, start, finish, fail, cancel, remove, rollback internals
  src/vars.rs       quest vars, global vars, time vars, QuestUpdateQuestVarReq
  src/chapter.rs    chapter state machine and ChapterStateNotify
  src/notify.rs     every quest packet builder and the login burst hook
  src/facts.rs      QuestFacts
  src/gate.rs       Startability, BlockReason, startability()
  src/report.rs     QuestReport, report(), the quest-report renderer
  src/reward.rs     parent quest rewards
  src/random.rs     RandomInfo, roll_entrance, roll_elements, substitute
  src/inference.rs  InferencePage, WordState, interpret, associate, submit
  src/scripts.rs    QuestScripts and the share config types, resolved by the game crate at load
  src/persist.rs    QUEST_BOOK PersistEntry, encode and decode
  src/handlers.rs   AddQuestContentProgressReq, QuestUpdateQuestVarReq
  src/api.rs        the public functions other crates call
  src/error.rs      QuestError
  059: cond.rs, content.rs, exec.rs, trigger.rs, intent.rs; 060: talk.rs and the task modules
```

### State

```rust
/// Wire values: proto `QuestState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum QuestState { None = 0, Unstarted = 1, Unfinished = 2, Finished = 3, Failed = 4 }

/// Wire values: `ParentQuest.parent_quest_state`.
#[repr(u8)]
pub enum ParentQuestState { None = 0, Finished = 1, Failed = 2, Canceled = 3 }

/// Wire values: proto `ChapterState`.
#[repr(u8)]
pub enum ChapterState { Invalid = 0, UnableToBegin = 1, Begin = 2, End = 3 }

#[derive(Component, Clone, Debug, Default)]
pub struct QuestBook {
    pub(crate) quests: BTreeMap<QuestId, SubQuest>,        // live sub quests only
    pub(crate) parents: BTreeMap<MainQuestId, ParentQuest>,
    pub(crate) chapters: BTreeMap<ChapterId, Chapter>,
    pub(crate) global_vars: BTreeMap<u32, i32>,             // only values != the row default
    pub(crate) dynamic_groups: BTreeMap<(SceneId, GroupId), DynamicGroupReg>,
}

pub struct SubQuest {
    pub id: QuestId,
    pub main: MainQuestId,
    pub state: QuestState,
    pub finish_progress: Vec<u32>,     // one counter per finish content, data order
    pub fail_progress: Vec<u32>,       // one counter per fail content
    pub accept_time_secs: u32,         // unix time, as the client shows it
    pub start_time_secs: u32,
    pub start_game_minutes: u32,       // QuestFacts.game_minutes at start
}

pub struct ParentQuest {
    pub id: MainQuestId,
    pub state: ParentQuestState,
    pub children: BTreeMap<QuestId, QuestState>, // child_quest_state_list
    pub quest_vars: [i32; QUEST_VAR_COUNT],      // 40, the slots the 7.2 client copies
    pub quest_var_seq: u32,                      // bumped on every var write
    pub time_vars_secs: BTreeMap<u32, u32>,      // index -> unix time
    pub reward_index: u32,
    pub total_finish_count: u32,
    pub today_finish_count: u32,
    pub last_finish_time_secs: u32,
    pub accept_time_secs: u32,
    pub team: TeamLock,                          // LOCK_AVATAR_TEAM bookkeeping
    // random parents keep their info in `random::RandomQuests`, not here
    pub inference: BTreeMap<u32, InferencePage>, // page id -> page
}

pub enum TeamLock { Free, Locked }
pub struct Chapter { pub id: ChapterId, pub state: ChapterState, pub notified: Notified }
pub enum Notified { No, Yes }
pub struct DynamicGroupReg { pub suite: Option<u32>, pub by: QuestId }
```

Rules (from `PlayerQuestComp`, `Quest`, `ParentQuest`):

- A sub quest exists in `quests` from accept until its parent ends. When the parent finishes,
  fails or is canceled, each child's last state moves into `ParentQuest::children` and the child
  leaves `quests` (official `recordChildQuestState` then `internalRemoveQuest`; a finish removes
  every config child, live or not, see parent finish below). `state(quest)` reads `quests` first,
  then the parent's `children`, else `None`.
- A finished parent stays in `parents` for ever with its finish counts. A repeatable main quest
  (`MainQuestRow.repeatable`) may accept steps again, but official 3.4 never reopens a finished
  parent on accept: a rerun cancels (daily task refresh, reputation, activities) or resets
  (`ROLLBACK_PARENT_QUEST`) the parent first, so the next accept makes a new one.
- Global vars start at `QuestGlobalVarConfigData.defaultValue`; only changed keys are stored.

### The operation queue (`ops.rs`)

The official server never changes quest state re-entrantly: every public call pushes a
`QuestOp` and `QuestOperator::tryProcess` drains the queue unless it is already draining. Execs
that touch other quests push ops too, so nested effects run after the current op, in push order.

```rust
pub(crate) enum QuestOp {
    Accept { quest: QuestId, source: AcceptSource },
    Start { quest: QuestId },
    Update(ContentEvent),                        // 059 (built name; was ContentUpdate)
    Refresh { quest: QuestId },                  // re-evaluate state-driven contents
    Finish { quest: QuestId },
    Fail { quest: QuestId },
    Remove { quest: QuestId },
    FinishParent { main: MainQuestId },
    FailParent { main: MainQuestId },
    CancelParent { main: MainQuestId },
    RemoveParent { main: MainQuestId },
    RollbackParent { main: MainQuestId, to: QuestId },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AcceptSource { Cond, PostQuest, Gm, Exec, Talk, Coop, PersonalLine, DailyTask, Reputation }

#[derive(Component, Default)]
pub(crate) struct QuestOps { queue: VecDeque<QuestOp>, draining: Draining }
enum Draining { Idle, Busy }

/// Pushes `op` and drains unless a drain is already running further up the stack.
pub(crate) fn push(world: &mut World, player: Entity, op: QuestOp);
```

Drain cap: 1,000,000 ops per drain, official `QuestOperator::process`'s; past it the queue is
cleared with `error!` naming the first ten ops where official asserts. The first cap, 2000 (an
agent pick), dropped the daily task start's accepts at every login (059, 11-28 12:38:14 entry).
A drain warns once at 10,000 ops (agent pick), so a cycle shows long before the cap ends it.

### Lifecycle (`lifecycle.rs`)

Each step names the official function it follows. "Notify" means push to the outbox for the
player; "emit" means 020 `emit`.

Accept (`internalAcceptQuest`):
1. Refuse when the quest exists, has no row, the parent is not startable (gate below), the main is
   not repeatable and its parent finished at least once (`total_finish_count > 0`), the world has
   other players and the main quest's `activeMode` is single (official `isSingleModeQuest` with
   `PlayerMpComp::isInMpMode`), or 060's hangout check refuses (`canAcceptCoopPointNormalQuest`).
   Except for `AcceptSource::Gm`, also refuse unless `checkCond(acceptCondComb, acceptCond)` holds
   (059).
2. Create the sub quest `Unstarted` with `accept_time_secs = now`; emit `QuestStateChanged`.
3. Create the parent if absent (`ParentQuest::onAccept`: vars zeroed, `accept_time_secs`, the
   random roll for a random main and the inference pages, both below) and notify
   `FinishedParentQuestUpdateNotify` for it (`emplaceParentQuest(is_notify)`, `is_finished` false,
   state 0) before the quest's own `QuestListUpdateNotify`; when the new parent's main
   begins its chapter (`isChapterBeginMainQuest`) and `canStartParentQuest` refuses, set the
   chapter `UnableToBegin` and notify `ChapterStateNotify`. An existing parent, a finished one
   too, keeps its state, vars and counters, and only drops its child states, notifying
   `FinishedParentQuestUpdateNotify` when there were any (`clearChildQuestState`).
4. Clear any stale child state of this quest in the parent; insert and notify
   `QuestListUpdateNotify` with the `Unstarted` quest (`emplaceQuest`); start it at once (official
   `internalAcceptQuest` calls `internalStartQuest` directly, no op is queued).

Start (`internalStartQuest`, then `Quest::onStart`), only from `Unstarted`; while the main's
chapter (`MainQuestRow.chapter_id`) needs a higher adventure rank (`canStartQuest`), the quest stays
`Unstarted` and the login start pass and every level-up (official `onPlayerLevelup`) try it
again. A GM accept past the gate (`force_accept` with `Gate::Skip`, 034's `quest accept --force`)
starts at once past both waits, the chapter level and a held NPC or place, and leaves its chapter
unmarked; official GM `QUEST ACCEPT` waits as any accept does, so this is ours, and an accept
without `--force` keeps both waits (fail D-22):
1. `state = Unfinished`, `start_time_secs`, `start_game_minutes`.
2. Notify `QuestListUpdateNotify { quest }`.
3. Run `beginExec` in data order (059).
4. Emit `QuestStateChanged`.
5. Register the quest's scene ranges (059 intent `RegisterQuestSceneRange`).
6. Refresh the state-driven contents (quest state, vars, items held) at once. A step they end is
   ended next, ahead of every op that waits (`push_next`), so before the next sibling is accepted.
7. If the quest is its chapter's `beginQuestId`, set the chapter `Begin` (`isChapterBeginQuest`).
8. If the quest is still `Unfinished`, push the post quest accepts (`triggerPostQuest`), so a step
   waiting on this one being unfinished is accepted at once.

Update (`internalUpdateQuestContentProgress`): 059 matches a `ContentEvent` (queued as
`QuestOp::Update`) against every live `Unfinished` quest by a scan, no `QuestIndex` (superseded by
059's slice A build, see 059 Progress), skipping a guest and single-mode quests while other
players are in the world. Changed counters notify `QuestProgressUpdateNotify`; then the quest is
checked (`checkAndUpdateState`): finish wins over fail when both hold.

Finish (`Quest::finish`, then `PlayerQuestComp::internalFinishQuest`):
1. `state = Finished`; grant the row's `gain_items` (official `quest_item_id_list` and
   `quest_item_num_list`, `Server/QuestAccept.json` `gainItems`) through 055
   `item::grant_with_stack_limit` as `ActionReason::QUEST_ITEM` (official
   `addItemBatchWithStackLimit`, so a held quest item stays at its stack limit); run `finishExec`
   in data order.
2. Notify `QuestListUpdateNotify { quest }`; emit `QuestStateChanged`.
3. If the row has `finishParent`, push `FinishParent`.
4. If the quest ends a chapter (`ChapterRow.end_quest_id`), set the chapter `End` and notify.
5. Post quests (`triggerPostQuest`): push `Accept { source: PostQuest }` for every quest in
   `QuestTables::post_quests(quest)`, the index of accept conds that name this quest.
6. 054 `open_state::recheck(CondKind::QuestFinished)`.

Fail mirrors finish with `failExec`, `failParent`, and no chapter step, except that the post quests
are pushed before `FailParent` (official `internalFailQuest`).

Parent finish (`internalFinishParentQuest`, only from state `None`): state `Finished`; bump
`total_finish_count`, `today_finish_count` and `last_finish_time_secs`; record the children;
clear the inference pages; zero the quest vars; run the share config's finish execs (official
`ParentQuest::finish`'s `finish_action`, below, as quest 0); notify `FinishedParentQuestUpdateNotify {
parent_quest_list: [parent] }`, then grant the reward (official `ParentQuest::finish` notifies
before `grantReward`): `reward::items(MainQuestRow.reward_id_list[reward_index])` (index 0
unless exec `UPDATE_PARENT_QUEST_REWARD_INDEX` moved it; agent, verify
`ParentQuest::setRewardIndex` users), through 055 `item::grant` with
`ActionReason::QUEST_REWARD`; emit `ParentQuestStateChanged`; unlock the team if this parent
locked it (057 `team::unlock(TeamLockBy::Quest(main))`); recheck `CondKind::MainQuestFinished`
through 054's `open_state::recheck`, which also reruns 054's level walk with no gain (official
`tryLevelUp` after the limits change), so adventure exp stored at a quest-locked cap levels the
player up as soon as the ascension quest's parent finishes. Every config child (the main's sub
quests, or a random parent's rolled steps) then leaves `quests` as a silent remove op (official
`removeQuest(child, .., is_notify = false)` over `child_quest_list`), so a step a post-quest
accept queued behind the finish is removed too. Parent fail and
cancel (`internalFailParentQuest`, `internalCancelParentQuest`) record no child states: they set
the state, run a live parent's fail execs on a fail or its cancel execs on a cancel (official
`ParentQuest::fail`'s `fail_action` and `ParentQuest::cancel`'s `cancel_action`, from the share
config below, as quest 0), notify
`FinishedParentQuestUpdateNotify`, emit, grant nothing, queue a remove with
`QuestDelNotify` for every config child (as parent finish, over `child_quest_list`), then queue
the parent record's drop (`removeParentQuest`), so the main can be accepted again. Cancelling a
finished parent notifies `CancelFinishParentQuestNotify` instead and drops it too. The removes
join the back of the queue like any op, so an op already waiting (a post-quest accept reading a
finished step, an accept of the same main) runs first, and a step it accepts leaves with the
parent.

Lent avatars: a quest that lends avatars (the first mirror users, M5, through 059's recovered
mirror team execs) takes frozen copies with 056's `mirror::snapshot(world, player, source,
kind)` and puts them in a team with 057's `team::push_override` under
`OverrideSource::Quest(quest)`. When the parent finishes, fails or is cancelled, every override
whose source is one of its children is popped with `team::pop_override` and the copies are
released with `mirror::remove_kind`, so no lent avatar outlives its quest. The quest snapshot kind
is a 7.2 value recovered with those execs (056 lists only the 3.4 activity kinds). Not built:
059 recovers none of the mirror team execs (`079#post-34-quest-talk-and-watcher-server-types`).
The 7.2 data does not confirm the pop at parent end: 171 of the unlock's 183 mains lend no
mirror team, 6017 and 15037 among them, which unlock at 601709 and 1503716 after 6016 and 15036
lent one, so an unlock may release a team an earlier main lent (059 Progress 11-22 18:19:34).

Rollback (`internalRollbackParentQuest`, exec `ROLLBACK_QUEST` and login): refused while the world
has other players and the main quest is single mode, and when the target is not `isRewind`. Live
children are removed (`QuestDelNotify`) from the highest `order` down until the target is reached,
so every live child goes when the target was never accepted. A live target that is not `Unstarted`
is then removed and accepted again unforced, begin exec or not (a deviation: official does this
only for a target with a `beginExec` and resets one without in place; see the 11-21 Progress
entries). When the accept checks refuse it (no accept row, conds not met, a gate-blocked main),
it stays out of the book, as official's unforced `acceptQuest` leaves it (11-25 Progress).
When the target is live and not `Unstarted`, right after queueing its removal and accept (both
run later, as official's queued ops do), the parent's vars return to the target's
`rewind_data[<target>].quest_var` (official `rollbackQuestVar`: a negative entry keeps the var, a
non-empty list is one server write with its sequence bump and notify, an empty one only reruns
the var-driven accepts and contents), and the player is moved to its rewind avatar point (official
`movePosAfterRollbackQuest`, below). A rollback's removals push no post quests.

Remove (`internalRemoveQuest`): drop from `quests`, unregister its scene ranges, push the post
quest accepts unless a rollback removes it, notify `QuestDelNotify { quest_id }` unless a parent
finish removes it.

### Quest scripts (`scripts.rs`)

Official `LuaConfigMgr::loadAllQuestScript`, `fillQuestScriptConfig` and `rewriteQuestScript`.
The game reads every `Quest/Share/Q<main>ShareConfig.lua` once at startup (`quest_scripts.rs`,
in the same pass and `Vm` as the dummy points) into `QuestScripts`, a process-wide `Arc` resource
inserted into every world by the preset. This crate holds the types, the resolve step and the
lookups; it never touches Lua.

```rust
#[derive(Resource, Clone, Default)]
pub struct QuestScripts(Arc<HashMap<MainQuestId, ParentQuestScript>>);

pub struct ParentQuestScript {
    pub rewind: BTreeMap<QuestId, QuestScript>, // rewind_data
    pub quest: BTreeMap<QuestId, QuestScript>,  // quest_data
    pub finish: Vec<QuestExec>,                 // finish_action.SERVER
    pub fail: Vec<QuestExec>,                   // fail_action.SERVER
    pub cancel: Vec<QuestExec>,                 // cancel_action.SERVER
}

pub struct QuestScript {
    pub avatar: Option<AvatarScript>,
    pub npcs: Vec<NpcScript>,
    pub monsters: Vec<MonsterId>,
    pub items: Vec<ItemId>,
    pub gadgets: Vec<GadgetScript>,
    pub quest_var: Vec<i32>,
    pub transmit_points: Vec<TransmitPointScript>,
    pub enter_dungeon_points: Vec<EnterDungeonPointScript>, // transmit_points_enter_dungeon
}

pub struct ScriptPoint { pub scene_id: SceneId, pub name: Arc<str>, pub placed: Option<Placement> }
pub struct Placement { pub pos: Vec3, pub rot: Vec3 }
pub struct AvatarScript { pub point: ScriptPoint, pub offline_dungeon_id: DungeonId }
pub struct NpcScript { pub id: NpcId, pub room_id: u32, pub point: ScriptPoint }
pub struct GadgetScript { pub id: GadgetId, pub chest_drop_id: u32 }
pub struct TransmitPointScript { pub point_id: PointId, pub point: ScriptPoint,
                                 pub set_revive_point: bool }
pub struct EnterDungeonPointScript { pub point_id: PointId, pub dungeon_id: DungeonId, pub pos: Arc<str>,
                                     pub set_revive_point: bool }

impl QuestScripts {
    /// Official `rewriteQuestScript`: each point placed from its scene's dummy points.
    pub fn resolve(parents, dummy_point: impl Fn(SceneId, &str) -> Option<Placement>) -> Self;
    pub fn rewind_vars(&self, main, quest) -> &[i32];               // findQuestVar
    pub fn rewind_avatar(&self, main, quest) -> Option<&AvatarScript>; // findAvatarConfig
    /// The newest running step's rewind avatar in the dungeon, if the step marks a revive point.
    pub fn revive_spot(&self, book, dungeon_id) -> Option<Placement>; // 050 "Way points"
    pub fn end_execs(&self, main, end: ParentQuestState) -> &[QuestExec]; // <end>_action_vec
    pub fn enter_dungeon_point(&self, main, quest, point_id) -> Option<&EnterDungeonPointScript>;
}
```

- Read as official: string quest keys that are not a number are skipped; `avatar` has
  `scene_id` (default 3), `pos` and `offline_dungeon_id`; npcs `id`, `scene_id` (default 3),
  `room_id` and `pos`; monsters and items `id`; gadgets `id` and `chest_drop_id`; `quest_var` an
  int list; transmit points `point_id`, `scene_id` (default 3), `pos` and `set_revive_point` (false
  when absent, on the dungeon entry points too; 050 "Way points"). Ids may be numbers or
  numeric strings (official `getNumFromLuaStrOrNum`). Other keys (`alias`, `script`,
  `data_index`, the client's) are not read.
- Points resolve by name in the scene's dummy points; a placed name
  (`[<scene>_<id>:x,y,z]` or with three more rot axes) takes its own coordinates, which official
  only checks against the numbered point (`isNewDummyPointMatch`), as 060's talk exec does.
- Deviation: official refuses to start on a broken file or an unresolved point. The pack's share
  configs are 7.1-era fan data, so a broken file is skipped and an unresolved point stays
  `placed: None` (one summary warning line each); a lookup treats it as absent. On the
  `7.2.0-gacha-next` pack 2,856 of 2,882 files read; the 26 skipped are the random quest
  templates (mains 30000 to 30033, `{QuestNpcID}` ids), which official reads apart
  (`loadAllRandomQuestScript`), and which `random.rs` (built, QST-16) does not read yet. 37 of
  51,341 points stay unplaced; all 48 rewind avatar points are placed.
- `finish_action`'s, `fail_action`'s and `cancel_action`'s `SERVER` tables are read as official
  `fillParentScriptAction`: each key an exec type name, its value a list of param lists, so the
  execs run by type name (official's `std::map` order), then as listed. An unknown type name
  stays in the list unrun (official refuses the start). `CLIENT` is not read.
- `transmit_points_enter_dungeon` (`point_id`, `dungeon_id`, `pos`) is read into each quest's
  `enter_dungeon_points`, the first of a point id kept (official `emplace`). Its `pos` is placed at
  the entry, not at startup, since the loader has no dungeon rows: a placed name takes its own
  pose, a bare name the dummy point of the dungeon's scene. The 7.2 pack holds both forms.
- Not read: random parents' own script data (`random.rs` is built but reads no template
  script).

Consumers, each official 3.4:

- Rollback vars, above.
- Parent end (`ParentQuest::finish`, `fail` and `cancel`): `end_execs` of that end, before the
  parent is told (lifecycle above); each end runs only its own list. A finished parent's cancel
  runs none, as official's state check.
- Rollback move (`movePosAfterRollbackQuest`): the target's `rewind_data` avatar point, placed.
  For a player scene (`SCENE_WORLD`, `SCENE_ROOM`) the destination is that scene; otherwise only
  when `offline_dungeon_id` is set and the player stands in that dungeon (`WorldReads::cur_dungeon`)
  is it the player's current scene, else nothing moves. `RewindMove::Instant`
  requests `TransferPlayer { dest: Position, reason: Quest }` (world-scene `QUEST_ROLLBACK`);
  `RewindMove::Deferred` keeps it as the `PendingRewindMove` component (runtime only, as official
  `is_move_pos_on_login_`; an earlier pending move wins). `ROLLBACK_QUEST` is `Deferred` while the
  current avatar is not alive (`WorldReads::cur_avatar_dead`), else `Instant`; the login rollback is
  `Deferred`; the GM rollback (`api::rollback_parent`, no official caller) is `Instant`.
- Login: the seam takes the pending move in a `Login` hook after quest's (official
  `initAndBeginEnterScene` makes the move's scene the login scene, at the move's pose), in the
  owner's own world only; any other scene drops it.
  - A big-world point becomes world-scene's return location, so the login entry resumes there.
  - A room point is not a return location: only a big-world entry clears `resume_at_prev`, and
    `prev_*` would keep naming the room after the player left it, so later logins (and a login
    from inside a dungeon) would keep resuming in the room. Instead the seam leaves the save as a
    logout inside the room at the point would: `SavedPresence.cur_scene` is the room,
    `resume_at_prev` is cleared, and the owner's `OwnedScene.owner_location` of the room is the
    point (position and last valid position alike, as official's `setPlayerLocation`). `Resume`
    then enters the room at the point, `prev_*` keeps the big-world spot the player last left,
    and the room's location is written over again by the next save or leave, as any room stay's.
- Revive (`findRebornPositionRotation`, from `rebornTeam`): a revive takes the pending move
  first and clears it whatever comes of it; when the move's scene is the player's current scene
  the team revives at the move's position and rotation, else the revive picks its point as before.
  Official compares the scene instance; here the scene id. Only `rebornTeam` asks: the revive
  button, the co-op revive and a team revivable after all dead, not a dungeon's own revive.
- Quest entities and quest teleports (game seam, QST-79 and QST-82): `QuestCreateEntityReq`
  checks the monster, gadget or item against the quest's `rewind_data` and `quest_data` entries,
  and `QuestTransmitReq` finds its point in the quest's `quest_data` (official
  `findTransmitPointConfig`), both in `QuestScripts`, never through a world VM. The teleport
  still goes to the point's dummy point by name (`TransferDest::DummyPoint`); no pack transmit
  point uses the placed form.
- Enter-dungeon points (game seam, official `onPlayerEnterDungeonReq` and
  `getEnterPosFromQuestConfig`): a `PlayerEnterDungeonReq` whose `enter_pos_info.quest_id` is set
  enters at that quest's point, after the existence check. The quest row's main must have a share
  config and a live parent (`ParentQuestState::None`), the quest's `quest_data` must hold
  `enter_pos_info.point_id`, its dungeon must be the requested one and its pose must place; any
  miss refuses the entry with `FAIL` (official's -1). The pose is `EnterPlan.arrival`, so the
  player lands there instead of the scene's born point; the entrance (`point_id`) stays the return.
  A step that leads on from one dungeon into the next (601511 of 6015) sends its own point as `point_id`
  too, which no scene has: a live quest point into that dungeon stands in for the entrance, and the
  first dungeon's entrance stays the return. Tests: `scripts.rs` `an_enter_dungeon_point_is_found_in_quest_data_only`; game
  `a_share_config_reads_every_list_under_its_quest`; seam
  `a_quest_entry_lands_at_the_quest_point_of_its_live_parent`,
  `a_quest_entry_is_refused_unless_the_live_parent_names_the_point_for_that_dungeon`,
  `a_quest_leads_into_its_dungeon_by_a_point_no_scene_has`. In-game: QST-18.
- Back to Story (game seam, newer than 3.4): a request with `is_continue` and no quest enters at the
  first enter-dungeon point into that dungeon of the player's running step
  (`QuestScripts::story_point`). The 7.3 client sets the flag on the start button of every dungeon
  page, "Back to Story" or not, so a player with no such step starts at the born point as before.
  Neither the last position nor the last waypoint counts. Without the flag the born point stays.
  - One rule for all kinds of dungeon, mirrors (`DUNGEON_BIGWORLD_MIRROR`) included. A main whose
    share config has no enter-dungeon points (6037) still starts at the born point.
  - Inferred: of several running steps with a point there, the one that started last wins, then the
    higher id; and a point that cannot be placed logs a warning and starts at the born point.
  - The asking player's own book decides, in co-op too, and a run that is still open is joined at
    that point.
  - A step may hold several points into one dungeon (302225, 502822, 703730 and 703740 with different
    places). They are numbered by the story: point 1 is the first way in, point n + 1 where it goes on
    once the main's progress var is n, so the furthest one reached is taken. The progress var is the
    global var the main's finish execs set to the most values (`QuestTables::progress_var`: 3022 for main
    3022, 502801 for 5028, 703703 for 7037). Inferred from the data of these three mains.
  - A retry, and a revive or a fall before any way point, asks again (game seam `story_of_run`): the running
    step's spot, else the furthest one by now of the step the run was entered for. 502822 ends as the player
    arrives, and its main still moves on to the second arena during the run.

Tests: `scripts.rs` `a_point_resolves_by_name_in_its_scene_or_from_its_placed_form`,
`an_unresolved_point_stays_unplaced`, `rewind_lookups_read_rewind_data_only`; `lifecycle.rs`
`rollback_restores_the_rewind_vars_keeping_the_negative_ones`,
`rollback_without_rewind_vars_moves_no_sequence`,
`an_instant_rollback_moves_the_player_to_the_rewind_avatar_point`,
`a_deferred_rollback_keeps_the_first_pending_move`,
`a_dungeon_rewind_point_moves_only_inside_its_offline_dungeon`,
`a_rollback_to_an_unstarted_target_restores_nothing`; `exec/quest.rs`
`rollback_quest_defers_the_move_while_the_avatar_is_dead`; game `quest_scripts.rs`
`a_share_config_reads_every_list_under_its_quest`, `the_real_pack_share_configs_all_read`
(`OPEN_SHEN_TEST_PACK`); seam `a_login_resumes_at_a_pending_big_world_rewind_point`,
`a_login_enters_a_pending_room_rewind_point_keeping_the_return_location`,
`a_revive_takes_a_held_rewind_move_in_its_scene`,
`a_revive_in_another_scene_drops_the_held_rewind_move`. In-game: QST-18.

### Login and daily refresh

- No `PlayerPhase::Spawned` hook: official keeps dynamic group registrations in memory only
  (`GroupsReplacementMgr::reg_groups_map_`) and re-registers nothing at spawn. The `Login`
  refresh below re-registers them, since its rollback re-accepts each main's last live rewind
  step and that step's begin exec runs again; `time_var.rs`'s `Login` hook starts the time-var
  check timer (official `tryStartCheckQuestTimeVarTimer`).
- `PlayerPhase::Login` (official `refreshQuestComp`, in this order): refresh every live quest's
  state-driven contents, skipping in co-op mode a single-mode main's step marked
  `isRefreshSingleModeOnly` (official `internalRefreshQuestProgress`; the flag is server data read
  from `Server/QuestAccept.json`, 079#quest-single-mode-refresh-flag); roll back every main with a step in the book to its highest-order
  live `isRewind` step, a main with none left alone (official `tryRollbackAllParentQuest`, the
  checkpoint return players see after logging out mid-quest, so while prologue main 351 is live
  on 35100 every login lands on `Q351PlayerRewind1` in scene 3, whatever the saved spot, until
  35102 moves the point to `Q351PlayerRewind2` and 351 finishing ends it); accept with no event
  (`tryAcceptQuestByCond(QUEST_COND_NONE)`) the entrances of every main with no parent
  (`QuestTables::entrances_of`, official `findParentQuestEntrance`) and every child of the
  others, skipping finished non-repeatable parents, with every check run before the first accept
  (`QuestOperatorGuard`), which is how a new pack's quests reach old saves; start every
  `Unstarted` quest. The refresh runs with `is_notify = false`: the `Refreshing`
  marker silences every quest notify, and the burst below carries the state.
- Login burst, rank 700 (031 lists three of these; the cond-meet and chapter notifies are added
  here): `FinishedParentQuestNotify` (every parent, official `notifyAllFinishedParentQuest` has no
  filter; `is_finished` is "some child state recorded"), `QuestListNotify` (every live
  quest), `ServerCondMeetQuestListUpdateNotify` (060, talk-accepted quests whose server conds hold),
  `QuestGlobalVarNotify` (every key with a row, default or stored), then one `ChapterStateNotify`
  per `Begin` chapter with `notified = No`, which then becomes `Yes`. This is `notifyAllData`
  followed by `tryNotifyAllBeginChapter`.
- `r.on_event::<PlayerEvent>` matching `PlayerEventKind::DailyRefresh` (054):
  `today_finish_count = 0` on every parent. On `PlayerEventKind::LevelUp`, official
  `onPlayerLevelup`: start every `Unstarted` quest with notifies (`tryStartAllQuest`); its
  `QUEST_COND_PLAYER_LEVEL_EQUAL_GREATER` accept and `QUEST_CONTENT_PLAYER_LEVEL_UP` update are
  059's.

### Variables (`vars.rs`)

- Quest vars: `ParentQuest::quest_vars`, length from the main quest row. Writes come from execs
  (`SET/INC/DEC/RANDOM_QUEST_VAR`, 059), talk execs (060) and the client. Every server write
  (execs, talk execs) bumps `quest_var_seq` once per call, notifies
  `QuestUpdateQuestVarNotify { parent_quest_id, quest_var, parent_quest_var_seq }`, and runs
  059's `quest_var_changed` (official `onQuestVarUpdate`): the parent's children are tried for
  accept, then `QuestOp::Update(ContentEvent::QuestVar { main })` moves its `QUEST_VAR_*`
  contents (no `RefreshKey`; superseded by 059's slice A build). A server write (`updateQuestVarByServer`) bumps
  the sequence once per call, however many vars it sets; an add wraps like the official `int32_t`
  sum.
- `QuestUpdateQuestVarReq { quest_id, parent_quest_id, parent_quest_var_seq, quest_var_op_list }`:
  official `onQuestUpdateQuestVarReq` answers `Retcode::FAIL` (-1) when the parent is not live or
  `quest_id` names no quest, and when `parent_quest_var_seq` is stale; each
  `QuestVarOp { index, value, is_add }` out of range rejects the whole request. A client write
  (`updateQuestVarByClient`) moves neither the sequence nor sends a notify, and each `is_add` op
  adds to the var as it stood before the request, so two adds to one index count once. Response
  `QuestUpdateQuestVarRsp { retcode, .. }` echoes the request's ids and sequence.
- Global vars: `set_global_var(world, player, key, value)` notifies
  `QuestGlobalVarNotify { var_list: [that var] }`, emits `QuestGlobalVarChanged`, then,
  for a key with a row, re-runs the global var accepts and queues
  `QuestOp::Update(ContentEvent::GlobalVar)`
  (no `RefreshKey`; superseded by 059's slice A build).
- Time vars (`INIT_TIME_VAR`, `CLEAR_TIME_VAR`): `time_vars_secs[index] = now`. The 7.2 client
  has no `QuestUpdateQuestTimeVarNotify`, so they go out as `ParentQuest.time_var_map` in the
  parent quest notifies (009, batch 3). Contents and conds
  `TIME_VAR_GT_EQ` and `TIME_VAR_PASS_DAY` are re-checked by one wall-clock timer per player set
  to the earliest pending deadline (official `onQuestTimeVarCheckTimer`), and at login.

### Facts (`facts.rs`)

Superseded by 059's slice A build: no `QuestFacts` component exists. The quest crate reads world
state through `WorldReads` (`reads.rs`), function pointers the game seam installs (location,
level tags, group gadget state, game clock, group scene, current avatar on scene, group reach,
and 069's city level, accepted city request and Aranara state), and contents refresh only on
start and at login, as official. The human accepted this as
crossing mechanism 8 (001 section 5, 032); the text below is the replaced design.

```rust
/// Written only by 032's fact writers; quest reacts on Changed<QuestFacts>.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct QuestFacts {
    pub scene_id: Option<SceneId>,
    pub in_own_world: bool,
    pub regions: BTreeSet<u32>,
    pub level_tags: BTreeSet<u32>,
    pub scene_tags: BTreeSet<u32>,
    pub activity_conds: BTreeSet<u32>,     // 062 ActivityCondChanged
    pub climates: BTreeMap<u32, u32>,      // climate area -> climate type (039)
    pub activity_open: BTreeSet<u32>,      // activity ids open now (062)
    pub activity_ended: BTreeSet<u32>,     // activity ids past their end (062)
    pub city_levels: BTreeMap<u32, u32>,   // 069 city id -> level
    pub reputation_requests: BTreeSet<u32>,// 069 accepted reputation requests
    pub aranara_states: BTreeMap<u32, u32>,// 069 collection id -> state
    pub gcg_exp_overflow: bool,            // 074
    pub game_minutes: u32,                 // 039 game clock, hour resolution
}
```

The first six fields are 032's; the rest are added here (agent) for 059's conds, each written by a
seam route from the owning crate's event, so this crate never names a world or leaf type. The
activity sets are keyed by activity id, the key 059's `ACTIVITY_*` conds carry; 062's events
name schedules, so the route maps each schedule to its activity before writing (062's
`ActivityId` is a leaf type, so the field holds its `u32`). `game_minutes` is written from 039's
`GameTimeChanged` and `GameHourPassed`. A react
system in `Phase::Player` reruns accept checks and `Refresh` for the cond and content types that
read a changed field.

### Startability gate and the validation command (`gate.rs`, `report.rs`)

The gate lists what the server lacks for a main (its gaps) and refuses the main only for a gap
that keeps it from starting or strands the player; any other gap starts, and `quest-report` lists
the main under `incomplete`. A refused main answers every accept of one of its steps with
`QuestError::Blocked`:

| Gap | Blocks |
|---|---|
| `NoSubQuests` | yes |
| `NoAcceptData` | only at the main's first step, by `order` |
| `NoFinishData` | no: a step with an empty finish list finishes as it starts, as on official 3.4 |
| `Unsupported` or `UnknownTypeName`, an accept, finish or fail type | yes |
| the same, a quest or talk exec | no: the exec is skipped with a debug line |
| `NeedsPlugin`, `NoExhibitionData` | yes |
| `HoldsPlayer` | yes: a later step can't be accepted, and the steps before it lock the clock, the team, a world scene or a waypoint and never give it back |

Until 12-23 every gap blocked, a single step's included. The one reason this plan recorded is that a
blocked quest stalls on its first unsupported step (`force_accept`, below); official has no such
gate. The human answer of 11-20 kept the 4,395 mains then without accept data behind it. With most
rows in, it hid 1,348 of 7.3's 4,572 mains, some for one hidden helper step, so the orchestrator
approved the table above on 12-23, `HoldsPlayer` being its guard for a quest that hangs.

```rust
pub enum Startability { Startable, Blocked(Vec<BlockReason>) }

pub enum BlockReason {
    NoSubQuests,
    NoAcceptData(QuestId),              // no Server/QuestAccept.json row
    NoFinishData(QuestId),              // no finishCond in BinOutput/Quest
    UnknownTypeName(Box<str>),          // a type string this build cannot parse
    Unsupported(HandlerKind),           // no official and no recovered handler (059)
    NeedsPlugin { kind: HandlerKind, plugin: &'static str },   // a leaf not in this build
    HoldsPlayer { step: QuestId, hold: Hold },  // stuck before `step` with something locked
}
pub enum HandlerKind { Cond(QuestCondType), Content(QuestContentType), Exec(QuestExecType),
                       TalkExec(TalkExecType) }

/// Pure and cheap: a few dozen rows per main quest, so it runs on every accept, no cache.
pub fn startability(tables: &QuestTables, main: MainQuestId, plugins: &[&str]) -> Startability;

pub struct QuestReport {
    pub pack_version: String,
    pub mains: u32,
    pub startable: u32,
    pub blocked: Vec<(MainQuestId, Vec<BlockReason>)>,
    pub by_reason: BTreeMap<BlockReasonKind, u32>,   // main quests blocked by each kind
    /// Startable mains the server still lacks something for.
    pub incomplete: Vec<(MainQuestId, Vec<BlockReason>)>,
    /// Startable mains that run at least one recovered handler, with those handlers.
    pub recovered: Vec<(MainQuestId, Vec<HandlerKind>)>,
    /// Live reports only: 059's failed-exec counters of the running process.
    pub failed_execs: Option<BTreeMap<(MainQuestId, QuestExecType), u64>>,
}
/// `BlockReason` without its payload, for counting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BlockReasonKind { NoSubQuests, NoAcceptData, NoFinishData, UnknownTypeName, Unsupported,
    NeedsPlugin, HoldsPlayer }
impl BlockReason { pub fn kind(&self) -> BlockReasonKind; }
pub fn report(tables: &QuestTables, plugins: &[&str]) -> QuestReport;
/// `report` plus the process's failed-exec counters (059 `QuestExecFailures`).
pub fn report_live(tables: &QuestTables, plugins: &[&str], failures: &QuestExecFailures)
    -> QuestReport;
pub fn render_text(report: &QuestReport, out: &mut String);
pub fn render_json(report: &QuestReport) -> String;
pub fn render_main_json(main: MainQuestId, startability: &Startability) -> String;
```

`plugins` is 020 `Registry::plugins()`, so a compose-your-own server without a leaf reports the
quests that leaf would have fed. The offline command is a subcommand of the game binary and of the
all-in-one binary: `open-shen-game quest-report --pack <dir> [--json] [--main <id>]` (agent); it
loads only `Area::Quest` and the plugin registry, prints the report (`--main` alone: that main's
reasons, as text or a JSON object) and exits 2 on bad arguments or a `--main` the pack lacks, 1 on a
pack load failure. The live form runs inside a running game server over its loaded pack:
`quest-report --live [--json] [--main <id>]` on the console (034, node `command.questreport`)
and the admin op `quest.report` (035) answer `report_live`, so the report lists every main quest
whose execs failed since the process started, with counts per exec type. At startup the game
server logs one `info!` line with `mains`, `startable` and the number of mains in `recovered`.

Measured against animegamedata2 7.2 data plus the fan-made accept seed (counts from this plan's
research, re-run by the command): 4,507 main quests with sub quests; 4,395 lack accept data for at
least one sub quest while the quest 0 placeholders count as missing (see Data and Open questions;
the research count before that rule was 129); with the M5 handler set 2,979 are fully supported,
3,633 with 060's tasks, 3,762 at M7 and 3,879 at M8+. The remaining 499 use types added after
3.4: each such type is recovered from the 7.2 client and data where its meaning is unambiguous
and runs as a `Recovered` handler (059's recovery rule); a main quest becomes startable once every
type it uses has a handler, and stays blocked and listed under `Unsupported` while one type is
unrecovered.

### Quest step data (resources rows)

Every field below is read by this plan or 059; the pack fills them, the server never infers them.

```rust
// open-shen-resources excel/quest.rs, binout/quest.rs, server/quest_accept.rs
pub struct QuestTables {
    pub mains: Table<MainQuestRow>,           // ExcelBinOutput/MainQuestExcelConfigData
    pub subs: Table<SubQuestRow>,             // its subQuests, merged with the accept overlay
    pub chapters: Table<ChapterRow>,          // ChapterExcelConfigData
    pub global_vars: Table<QuestGlobalVarRow>,// QuestGlobalVarConfigData
    pub talks: Table<TalkRow>,                // 060
    by_main: BTreeMap<MainQuestId, Vec<QuestId>>,          // sorted by order
    by_accept_cond: BTreeMap<(QuestCondType, i64), Vec<QuestId>>, // first param, the official
                                                           // findAcceptCondQuestSet
    post_quests: BTreeMap<QuestId, Vec<QuestId>>,          // accept STATE_EQUAL or STATE_NOT_EQUAL
                                                           // with two params on this quest
}

impl QuestTables {
    /// The main's sub quests from `by_main`, lowest `order` first; empty for an unknown main.
    pub fn subs_of(&self, main: MainQuestId) -> &[QuestId];
}

pub struct MainQuestRow {
    pub id: MainQuestId, pub kind: MainQuestType,          // AQ FQ LQ EQ DQ IQ VQ WQ
    pub active_mode: PlayMode,                             // PLAY_MODE_SINGLE / _ALL / ...
    pub repeatable: bool, pub chapter_id: Option<ChapterId>,
    pub reward_id_list: Vec<RewardId>,
    pub lua_path: Option<Box<str>>, pub series: u32,
}

pub struct SubQuestRow {
    pub id: QuestId, pub main: MainQuestId, pub order: u32,
    pub accept: Option<AcceptData>,                        // None = NoAcceptData
    pub finish_cond_comb: LogicType, pub finish_cond: Vec<QuestContent>,
    pub fail_cond_comb: LogicType, pub fail_cond: Vec<QuestContent>,
    pub finish_exec: Vec<QuestExec>, pub fail_exec: Vec<QuestExec>,
    pub finish_parent: bool, pub fail_parent: bool,
    pub is_rewind: bool, pub is_mp_block: bool,
    pub exclusive_npcs: Vec<NpcId>, pub exclusive_places: Vec<u32>,
    pub gain_items: Vec<ItemCount>,                        // binout gainItems, else the
                                                           // Server/QuestAccept.json row's
}

pub struct AcceptData {
    pub cond_comb: LogicType, pub conds: Vec<QuestCond>, pub begin_exec: Vec<QuestExec>,
    pub source: OverlaySource,                    // Official, FanSeed, Curated, Inferred, Extracted
}

pub struct QuestCond { pub kind: TypeName<QuestCondType>, pub params: Vec<i64>,
                       pub param_str: Box<str>, pub count: u32 }
pub struct QuestContent { pub kind: TypeName<QuestContentType>, pub params: Vec<i64>,
                          pub param_str: Box<str>, pub count: u32 }
pub struct QuestExec { pub kind: TypeName<QuestExecType>, pub params: Vec<Box<str>> }

/// A type string from the pack: a known variant, or the raw name kept for the report.
pub enum TypeName<T> { Known(T), Unknown(Box<str>) }

pub enum LogicType { None, And, Or, Not, AAndEtcOr, AAndBAndEtcOr, AOrEtcAnd, AOrBOrEtcAnd,
                     AAndBOrEtcAnd }
```

`QuestCondType`, `QuestContentType`, `QuestExecType` and `TalkExecType` hold every name of the
7.2 enums (059 lists them), parsed from the excel strings; they live in `open-shen-resources`
because rows carry them (017's ownership rule) and 059 attaches behaviour.

`LogicType` evaluation (`CommonMiscs::evaluateLogicComb`): `None`, `And` and `Not` read as `And`
(official's default branch; nothing is negated); an empty list holds. `AAndEtcOr` is item 0 and any of the rest; `AAndBAndEtcOr` is
items 0 and 1 and any of the rest; `AOrEtcAnd` is item 0 or all of the rest; `AOrBOrEtcAnd` is
item 0 or 1 or all of the rest; `AAndBOrEtcAnd` is (items 0 and 1) or all of the rest. A content
holds when its counter reaches `max(count, 1)` (agent, verify `Quest::isFinishable`).

### Errors

```rust
#[derive(Debug, thiserror::Error)]
pub enum QuestError {
    #[error("quest {0} has no row")] UnknownQuest(QuestId),
    #[error("main quest {0} is blocked: {1:?}")] Blocked(MainQuestId, Vec<BlockReason>),
    #[error("quest {0} already exists")] Exists(QuestId),
    #[error("quest {0} is not live")] NotLive(QuestId),
    #[error("accept conds of {0} do not hold")] CondsNotMet(QuestId),
    #[error("single-mode quest {0} refused in multiplayer")] SingleMode(QuestId),
    #[error("parent {0} is not live")] ParentNotLive(MainQuestId),
    #[error("parent {0} is finished and not repeatable")] ParentDone(MainQuestId),
    #[error("quest {0} is not a rewind step")] NotRewind(QuestId),
}
impl QuestError { pub fn retcode(&self) -> Retcode; }   // QUEST_NOT_EXIST, FAIL, ...
```

### Public API (`api.rs`)

```rust
pub const PLUGIN: Plugin = Plugin { name: "player-quest", api: 1, build };

pub fn accept(world: &mut World, player: Entity, quest: QuestId, source: AcceptSource)
    -> Result<(), QuestError>;
pub fn force_accept(world: &mut World, player: Entity, quest: QuestId, gate: Gate)
    -> Result<(), QuestError>;
pub fn force_finish(world: &mut World, player: Entity, quest: QuestId) -> Result<(), Retcode>;
pub fn force_fail(world: &mut World, player: Entity, quest: QuestId) -> Result<(), Retcode>;
pub fn cancel_parent(world: &mut World, player: Entity, main: MainQuestId) -> Result<(), Retcode>;
pub fn trigger(world: &mut World, player: Entity, trigger: QuestTrigger);       // 059
pub fn state(world: &World, player: Entity, quest: QuestId) -> QuestState;   // 053 binding
/// Queues `ContentEvent::LuaNotify { key }`; 053 calls it for the scene owner only.
pub fn lua_notify(world: &mut World, player: Entity, key: &str);
pub fn parent_state(world: &World, player: Entity, main: MainQuestId) -> Option<ParentQuestState>;
pub fn is_quest_finished(world: &World, player: Entity, quest: QuestId) -> bool;
pub fn quest_global_var(world: &World, player: Entity, key: u32) -> i32;
pub fn quest_var(world: &World, player: Entity, main: MainQuestId, index: usize) -> Option<i32>;
pub fn set_global_var(world: &mut World, player: Entity, key: u32, value: i32);
```

```rust
/// Whether a GM accept honours the startability gate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gate { Honour, Skip }
```

`force_*` are the GM paths 034 names: they skip the accept conds. `force_accept` honours the
startability gate (a blocked main answers `QuestError::Blocked` with the block reasons for the
command output; its `retcode()` is `Retcode::FAIL`), because a blocked quest stalls on its first
unsupported step. 034's `quest accept <id> --force` passes `Gate::Skip`; the flag needs its own
permission node, `command.quest.force`, beside `command.quest`, so a permission set can grant the
command and deny the bypass with the negated node `-command.quest.force` (003). A skipped gate logs
one `warn!` naming the quest and its block reasons; unsupported steps then do nothing, as
`run_execs` and `eval_conds` already treat them. `quest_global_var` returns the row default for an
unset key and 0 for a key with no row.

### Random parent quests (`random.rs`)

Official 3.4 design (human answer 2026-11-26): a random parent is created only by the scene
encounter (`SceneEncounterRandQuest`, the seam's `rand_task.rs`, 060), rolled at run time, and
ends when it finishes or fails. The 26 templates of `RandomMainQuestExcelConfigData` own step rows
in `RandomQuestExcelConfigData` whose params hold `{Name}` placeholders; resources reads them with
`RandomQuestTemplateExcelConfigData` (an elem pool per placeholder group) and
`RandomQuestElemPoolExcelConfigData` (weighted sample rows) into `QuestTables.random_*`.

```rust
/// Wire `ParentQuestRandomInfo`, and each step's run-time id by its template row id.
pub struct RandomInfo { pub entrance_id: u32, pub template_id: MainQuestId,
    pub factors: Vec<u32>, pub quest_ids: BTreeMap<QuestId, QuestId> }
/// A rolled parent, its main and step rows built, not yet the player's.
pub struct Rolled { .. }
impl Rolled { pub fn id(&self) -> MainQuestId; pub fn info(&self) -> &RandomInfo;
    pub fn pattern_ids(&self) -> Vec<u32> }
/// Per player, runtime only: the id counters and each rolled parent.
#[derive(Component)] pub struct RandomQuests { .. }

pub fn roll(world: &mut World, player: Entity, entrance_id: u32) -> Option<Rolled>;
pub fn accept(world: &mut World, player: Entity, rolled: Rolled) -> MainQuestId;
pub fn fail_and_remove(world: &mut World, player: Entity, main: MainQuestId);
pub fn is_random_parent(main: MainQuestId) -> bool; // id > 99_999
pub fn is_random_quest(quest: QuestId) -> bool;     // id > 9_999_999
```

- `roll` is official `generateRandomTemplate` then `generateRandomSampleMap`, `generateRandomParentQuest`
  and `ParentQuestRandomInfo::init`: one weighted entrance row, then per template elem one weighted
  sample row of its pool among those the entrance's filters pass (`LOGIC_OR` any, else all; a row
  without the filter's placeholder passes it). Filters: player position ring (plane distance to
  the scene dummy point the sample names, inclusive, both bounds needed), NPC (the id parses;
  official also refuses an NPC another quest occupies, and no quest here records one), player
  level (`"low,high"`). An empty pool, all-zero weights or a placeholder left unparsable refuse
  the roll. Run-time ids: parents from 100001, steps from 10000001, as official.
- The built rows: each placeholder replaced in name order (official `replaceElemContent`);
  `STATE_EQUAL`/`STATE_NOT_EQUAL` conds and `QUEST_STATE_EQUAL`/`_NOT_EQUAL` contents point their
  first param at the step's run-time id (a quest outside the template keeps its id), and
  `ROLLBACK_QUEST` params do too (0 for a quest outside it). The main row is the template's,
  under the run-time id.
- `accept` registers the rows and queues `QuestOp::AcceptRandomParent`: the parent is made and
  told (`FinishedParentQuestUpdateNotify` with `is_random` and `random_info`), then every step is
  accepted on its own conds. A finished random step tries every other step of its parent (official
  `triggerPostQuest`). The quest machinery reads a random step's row through `random::sub_row`
  and `main_row`; `quest_config_id` (quests and children) is the template row id.
- `fail_and_remove` is official `tryFailAndRemoveRandomParentQuest`: unfinished steps fail, every
  step is removed, then the parent; `RemoveParent` drops its rows.
- Not saved (agent pick): official saves the encounter's parent ids only to fail and remove them at
  the next scene start (`clearSavedParentQuestId`), so a relog ends them either way; the save part
  leaves random quests and parents out and the counters start over.
- Not built: official GM `forceClearAllRandomQuestByGM`, the feature switches
  (`isRandomQuestTemplateSystemClosed`), the random share Lua (`findRandomParentQuestScriptStr`:
  NPCs and avatar points of `Quest/Share/Q<template>ShareConfig.lua` with placeholders replaced,
  which `QuestCreateEntityReq` would check), and an occupied NPC record for the NPC filter.

### Inference pages (`inference.rs`)

Sumeru deduction pages (`InferencePageExcelConfigData` by `parentQuestId`, words, conclusions):

```rust
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InferencePage { pub words: BTreeMap<u32, WordState> }
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WordState { pub unlocked_by: Option<u32>, pub interpreted: Done, pub associated: Done,
    pub associated_with: Option<u32>, pub submitted: Done }
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Done { #[default] No, Yes }

pub fn interpret(world: &mut World, player: Entity, page: u32, word: u32) -> Result<(), Retcode>;
pub fn associate(world: &mut World, player: Entity, page: u32, base: u32, other: u32)
    -> Result<(), Retcode>;
/// The conclusion whose `wordList` holds `word`.
pub fn submit(world: &mut World, player: Entity, page: u32, word: u32) -> Result<u32, Retcode>;
```

- Pages are created with the parent: every word of the page with `defaultUnlock` is unlocked,
  the others when their `unlockCond` holds (059 conds; an unknown cond keeps the word locked).
- `interpret` needs the word unlocked and `isCanInterpret`; `associate` needs both words
  unlocked and `isCanAssociate`; both then run the word's actions (`INFERENCE_ACTION_UNLOCK_WORD`
  unlocks its param word with `unlocked_by` set; other action types refuse with `FAIL` until
  designed against the official `execInferenceAction`). `submit` marks the conclusion's words
  submitted and starts `submitSuccessTalkId` through 060's talk API. A refusal is `FAIL`
  (agent; the client then plays the row's error dialog itself).
- `associate` keeps `other` as the word's `associated_with`, sent as
  `InferenceWordInfo.associate_word_id` (7.2 field 12), since a 7.2 word may list several partners.
- Each change sends `ParentQuestInferenceDataNotify { parent_quest_id, inference_page_list }`;
  finishing the parent clears its pages (official `clearInferenceData`).

### Handlers (`handlers.rs`)

- `AddQuestContentProgressReq { content_type, param, add_progress }` (`on_request`): only
  `QUEST_CONTENT_FINISH_PLOT` (4) and `QUEST_CONTENT_NOT_FINISH_PLOT` (8) are accepted, the official
  `isQuestContentProcessedByClient`; any other type answers `Retcode::FAIL` and changes nothing.
  Accepted ones push `QuestOp::Update` with 059's `ContentEvent::Plot`. Response
  `AddQuestContentProgressRsp { retcode, content_type }`; `content_type` is set only on success,
  as official.
- `QuestUpdateQuestVarReq` (`on_request`), above.
- `InterpretInferenceWordReq`, `AssociateInferenceWordReq`, `SubmitInferenceWordReq`
  (`on_request`) call `inference.rs` and answer with the request's ids and the retcode.

Every other quest request that needs the world (`QuestCreateEntityReq`, `QuestDestroyNpcReq`,
`QuestTransmitReq`) is a seam handler (032) calling this crate's checks.

### Ordering summary (client-visible)

Within one settle: `QuestListUpdateNotify` for a quest comes after the notifies its execs caused
and before the notifies of quests its effects accept (post quests run as later ops);
`QuestProgressUpdateNotify` precedes the `QuestListUpdateNotify` that finishes the same quest;
`FinishedParentQuestUpdateNotify` precedes the reward item notifies (official order); `ChapterStateNotify` follows the
`QuestListUpdateNotify` of the quest that changed the chapter. Group effects of execs are intents
that run in the same settle (the ruling 032 records), so their appear notifies follow the quest
notifies in the same batch.

## Persistence

One tag, scope `Player`: `player-quest/quests`, version 1, `changed: changed_on_root::<QuestBook>`.

```proto
// crates/open-shen-player-quest/proto/save.proto
message QuestCompBin {
  repeated SubQuestBin quests = 1;
  repeated ParentQuestBin parents = 2;
  repeated ChapterBin chapters = 3;
  map<uint32, sint32> global_vars = 4;
  repeated DynamicGroupBin dynamic_groups = 5;
}
message SubQuestBin {
  uint32 quest_id = 1; uint32 state = 2;
  repeated uint32 finish_progress = 3; repeated uint32 fail_progress = 4;
  uint32 accept_time_secs = 5; uint32 start_time_secs = 6; uint32 start_game_minutes = 7;
}
message ParentQuestBin {
  uint32 main_id = 1; uint32 state = 2; map<uint32, uint32> children = 3;
  repeated sint32 quest_vars = 4; uint32 quest_var_seq = 5; map<uint32, uint32> time_vars_secs = 6;
  uint32 reward_index = 7; uint32 total_finish_count = 8; uint32 today_finish_count = 9;
  uint32 last_finish_time_secs = 10; uint32 accept_time_secs = 11; bool team_locked = 12;
  RandomInfoBin random = 13; repeated InferencePageBin inference = 14;
}
message RandomInfoBin { uint32 template_id = 1; uint32 entrance_id = 2;
                        repeated uint32 factors = 3; }
message InferencePageBin { uint32 page_id = 1; repeated InferenceWordBin words = 2; }
message InferenceWordBin { uint32 word_id = 1; uint32 unlocked_by = 2; bool interpreted = 3;
                           bool associated = 4; bool submitted = 5; uint32 associated_with = 6; }
message ChapterBin { uint32 chapter_id = 1; uint32 state = 2; bool notified = 3; }
message DynamicGroupBin { uint32 scene_id = 1; uint32 group_id = 2; uint32 suite = 3;
                          uint32 by_quest = 4; }
```

Load rules (agent): a quest whose row no longer exists is dropped with `warn!` (a pack update
removed it); a state value outside the enum fails the part (`PartError::Invalid`); progress
vectors shorter than the row's content list are padded with zeros, longer ones truncated, both
logged. Size check: 4,507 parents with about 34,000 child states encode to roughly 250 KB before
zstd, inside 015's 896 KB sealed limit. The messages are entered in the crate's own
`proto/schema.lock` (one lock per package, 010), so a renumbered or retyped field fails its test.

## Events and intents

Published (mechanism 1, same side and leaf subscribers directly, 032 routes to the world):

- `QuestStateChanged { uid, quest_id, state }` on every sub quest state change.
- `ParentQuestStateChanged { uid, main_id, state }`.
- `QuestGlobalVarChanged { uid, key, value }`.
- `ChapterStateChanged { uid, chapter_id, state }`.

Consumed: `PlayerEvent` (054, directly: items, level, open states, daily refresh feed 059's
contents and conds); `QuestTrigger` through `trigger` (059, seam routes for world and leaf events);
world state read through `WorldReads` (mechanism 8). Intents pushed are 059's, plus
`TransferPlayer` (054) for rollback positions. 054 cond evaluators registered at `init_world`:
`QuestFinished` and `MainQuestFinished`.

## Packets

Sent: `QuestListNotify`, `QuestListUpdateNotify`, `QuestDelNotify`, `QuestProgressUpdateNotify`,
`FinishedParentQuestNotify`, `FinishedParentQuestUpdateNotify`, `CancelFinishParentQuestNotify`,
`ChapterStateNotify`, `QuestGlobalVarNotify`, `QuestUpdateQuestVarNotify`,
`QuestUpdateQuestTimeVarNotify` (not on 7.2, see time vars), `ServerCondMeetQuestListUpdateNotify`
(060 decides its content), `ParentQuestInferenceDataNotify`.
Handled: `AddQuestContentProgressReq`, `QuestUpdateQuestVarReq`, `InterpretInferenceWordReq`,
`AssociateInferenceWordReq`, `SubmitInferenceWordReq`, `GetParentQuestVideoKeyReq` (059).
`Quest` fields filled: `quest_id`, `state`, `start_time`, `parent_quest_id`, `quest_config_id`
(= `quest_id`, random quests aside), `start_game_time`, `accept_time`, `finish_progress_list`,
`fail_progress_list`; `ParentQuest` fields: `parent_quest_id`, `parent_quest_state`,
`child_quest_list`, `quest_var`, `quest_var_seq`, `time_var_map`, `is_finished`, `accept_time`,
`inference_page_list`, `random_info`, `video_key` (running or finished, from 017's
`Server/QuestVideoKey.json`). Orderings are in the Design section.

## Data

| Table | Source | 7.2 status |
|---|---|---|
| `BinOutput/Quest/<id>.json` (main quests, sub quests, talks) | animegamedata2 | present: 4,543 files, 34,249 sub quests; finish and fail conds and execs present, content `param_str` under a scrambled key (018 name map); accept conds and begin execs absent (server-only fields) |
| `Server/QuestAccept.json` (new overlay: `subId`, `acceptCondComb`, `acceptCond`, `beginExec`, `finishCondComb`, `failCondComb`, `gainItems`, `source`, `seededFrom`) | seeded from AstaPS-Resource `BinOutput/Quest/` and `ExcelBinOutput/QuestExcelConfigData.json` (fan-made), see below | 28,288 of 34,249 sub quests seeded (17 accept lists from `BinOutput/Quest/`, 29 with `gainItems`); 4,926 quest 0 placeholders and 1,035 absent sub quests left out, so 4,395 of 4,507 main quests are `NoAcceptData`; no other source in reach holds accept data for them |
| `MainQuestExcelConfigData`, `QuestExcelConfigData` | animegamedata2 | present but key names partly scrambled; only used for fields the binout lacks |
| `ChapterExcelConfigData` | animegamedata2 | present, 436 rows; `beginQuestId`, `endQuestId`, `needPlayerLevel` named |
| `QuestGlobalVarConfigData` | animegamedata2 | present, 1,510 rows; `defaultValue` named |
| `RandomMainQuestExcelConfigData`, `RandomQuestExcelConfigData`, `RandomQuestTemplateExcelConfigData`, `RandomQuestEntranceExcelConfigData`, `RandomQuestElemPoolExcelConfigData` | animegamedata2 | present: 26 mains, 98 sub quests, 32 entrances, 682 pool samples; entrance `filterList` keys named by 018's map (`filterType`, `filterFactor`, `filterParamList`); entrances with filters skipped until read |
| `RandomMainQuestExcelConfigData`, `RandomQuestExcelConfigData`, `RandomQuestTemplateExcelConfigData`, `RandomQuestEntranceExcelConfigData`, `RandomQuestElemPoolExcelConfigData` | animegamedata2 | present: 26 mains, 98 sub quests, 32 entrances, 682 pool samples; entrances read with their typed `filterList` (018's names); the filters are not evaluated yet |
| `InferencePageExcelConfigData`, `InferenceWordExcelConfigData`, `InferenceConclusionExcelConfigData` | animegamedata2 | present: 55 pages, 296 words, 55 conclusions; one obfuscated word key not read |
| `Quest/Share/Q<id>ShareConfig.lua` | AstaPS-Resource, 7.1-era | 2,882 files with `rewind_data` and `quest_data` keyed by sub quest, many entries empty |

The accept overlay is seeded from fan-made AstaPS-Resource rows (`source: FanSeed`), which the
human approved; rows are replaced by hand-authored ones, `Inferred` while their in-game checks
stay unticked and `Curated` once one is seen working or the maintainer confirms the values
(human, 2026-11-22). The overlay row shape is this plan's; 018 adds the file to its format and
the seed import to its
build tool. 7.2 key names the binout lacks (`activeMode` on some mains, `quest_var_count`) come
from the share config or stay default; a field a handler needs that no source has blocks the
feature, never a guess.

Seeding from older sources (human: "Seed from older sources"). Only AstaPS-Resource holds accept
data locally: no other dump in reach (animegamedata2 from 6.7 on, CustomGCResources, Grasscutter,
AGS-GC) carries `acceptCond`, and no 3.4 excel dump exists. The pack tool's `seed-quest-accept`
writes the overlay, one row per 7.2 sub quest that has an older row of the same `mainId`:

- `acceptCond` comes from the flattened `QuestExcelConfigData` row, and from the seed's
  `BinOutput/Quest/<main>.json` sub quest only where the excel list is missing, empty or the quest
  0 placeholder, or for mains 351 and 363 (17 sub quests). AstaPS applies its `BinOutput/Quest/`
  accept conds for those two mains only and says they are not proof of native records; filling
  the other 13 (36203, 37001, 37101, 37201, 37301, 37501, 37601, 37701, 37901, 38401, 39601,
  39701, 39901, all quest 0 placeholders in the excel) from it is this seed's own choice, the
  default until answered (see Open questions). 8 other sub quests (37003, 37114, 37115, 39607,
  39805, 39806, 39807, 39815) hold a different real cond there and take the excel's.
  `acceptCondComb` comes from the row that gave `acceptCond`.
- `beginExec`, `finishCondComb` and `failCondComb` come from the `BinOutput/Quest/` sub quest when
  there and not empty, else from the excel row. A finish or fail comb is kept only when that row's
  contents (type and params) equal the 7.2 sub quest's, so a rerun on a pack whose contents moved
  drops it and counts it. A comb of `LOGIC_NONE` counts as absent, typeless padding entries are
  dropped.
- `gainItems` comes the same way, `BinOutput/Quest/` first. The excel spells the id `id`, the
  overlay writes `itemId`; a line with a zero id or count is dropped, and a 7.2 sub quest that
  carries its own gain items keeps them (client data is never overwritten). 29 rows, all from
  `BinOutput/Quest/`: 35402's Amber card `1021` and 28 quest items. Every one is a FanSeed hand
  restoration in AstaPS-Resource (commits 6994005a, 680d8d75, 01c4afc6, 5c4fccd0), unchecked
  against official; its original excel has no gain items for 35402. The 7.2 client data has no
  gain items today; the server reads a binout sub quest's own `gainItems`, dropping zero id or
  count lines as the builder does, and takes the overlay's only while that list is empty.
- `seededFrom` maps each field the row carries to the seed file it came from, `BinOutput/Quest`
  or `ExcelBinOutput/QuestExcelConfigData.json`; the server accepts and ignores it.
- An accept list whose every cond is `QUEST_COND_STATE_EQUAL` on quest 0 is the flattener's
  placeholder for a lost cond: it never holds (no quest 0; official's row check refuses a state
  cond naming a quest the excel lacks), so by default (see Open questions) the sub quest gets no
  row and stays `NoAcceptData`, listed with the sub quests no older source has in
  `docs/data/quest-accept.md`. An empty excel accept list (35104, the prologue's
  first step) is a real row with no conds, unless the `BinOutput/Quest/` list is the placeholder;
  an excel row with no `acceptCond` key, and no `BinOutput/Quest/` list either, seeds nothing.
- Every row is `source: FanSeed`.

`open-shen-resources` writes the overlay's `finishCondComb` and `failCondComb` onto the sub quest
only while the 7.2 binout's own comb is `LOGIC_NONE`, so 7.2 data wins where present.

Tests: the overlay row parse test and the attach test in `open-shen-resources`, the pack tool's seed
tests (accept source, field order, combs over other contents, placeholder, main mismatch), the real
pack test pinning a few seeded rows.
In-game: the prologue's first step finishes and the next one starts.

## Tests

Unit tests:

- `state.rs`: `state_reads_a_removed_child_from_its_parent`,
  `a_quest_without_a_parent_record_reads_as_none`.
- `ops.rs`: `ops_pushed_during_a_drain_run_after_the_current_op`,
  `a_runaway_drain_stops_at_the_cap_and_clears_the_queue`.
- `lifecycle.rs`: `accept_creates_the_parent_and_starts_the_quest`,
  `a_single_mode_quest_is_refused_while_other_players_are_in_the_world`,
  `finish_runs_finish_execs_before_the_list_update`, `finish_parent_grants_the_reward_once`,
  `post_quests_are_accepted_after_the_finished_quest_is_notified`,
  `finish_wins_over_fail_when_both_hold_in_one_update`,
  `a_finished_non_repeatable_parent_refuses_a_new_accept`,
  `rollback_removes_later_children_and_restarts_the_target`,
  `rollback_is_refused_in_multiplayer_for_single_mode_quests`.
- `chapter.rs`: `the_end_quest_moves_its_chapter_to_end`,
  `begin_chapter_notifies_are_sent_once_at_login`,
  `an_unsent_chapter_that_is_not_begun_stays_silent_at_login`.
- `vars.rs`: `a_server_var_write_bumps_the_sequence_once`,
  `a_client_var_request_moves_neither_the_sequence_nor_the_client`,
  `an_unset_global_var_reads_its_row_default`,
  `the_time_var_timer_targets_the_earliest_deadline`.
- `gate.rs`: `a_later_step_lacking_accept_data_blocks_nothing_and_the_first_one_does`,
  `an_unknown_type_name_blocks_and_is_named_in_the_reason`,
  `a_leaf_cond_blocks_only_when_its_plugin_is_absent`,
  `a_post_3_4_type_with_a_recovered_handler_does_not_block`,
  `force_accept_honours_the_gate_unless_told_to_skip_it`.
- `random.rs`: `roll_entrance_skips_entrances_with_filters`,
  `roll_elements_picks_one_sample_per_element_by_weight`,
  `substitute_replaces_every_known_placeholder_and_keeps_unknown_ones`,
  `the_values_map_rebuilds_from_saved_factors`.
- `inference.rs`: `default_unlock_words_open_with_the_parent`,
  `associating_runs_unlock_word_on_its_param`, `interpret_refuses_a_locked_word`,
  `submit_returns_the_conclusion_holding_the_word`, `finishing_the_parent_clears_its_pages`.
- `report.rs`: `report_counts_each_blocked_main_once_per_reason`,
  `json_report_round_trips_its_counts`, `recovered_lists_startable_mains_using_recovered_handlers`,
  `a_live_report_carries_the_failed_exec_counts`.
- `resources excel/quest.rs` (with the row task): `logic_none_reads_as_and`,
  `every_logic_type_matches_the_truth_table`, `a_content_with_count_zero_needs_one`,
  `post_quest_index_lists_quests_waiting_on_a_state_equal`.
- `persist.rs`: `quest_book_round_trips_through_its_save_bin`,
  `a_saved_quest_whose_row_vanished_is_dropped_on_load`,
  `short_progress_vectors_are_padded_on_load`.
- `handlers.rs`: `only_plot_contents_are_accepted_from_the_client`.
- Integration, `tests/quest_flow.rs`, a hand-built `QuestTables` and no client: accept, progress,
  finish parent, reward granted, post quest accepted, state saved and restored.

In-game checks live in `docs/CATALOGUE.md` (9, Quests) under the feature each proves: QST-1
(the first Archon quest), QST-2 and QST-5 (steps advancing without a relog), QST-4 (the rank
wait), QST-7 (the reward), QST-8 (a failed parent), QST-18 (a rewind relog), QST-21 and QST-25
(finished quests and chapters), QST-85 (a blocked quest refused), QST-110 (deduction pages),
QST-16 (random quests), ACC-73 (a rank behind an ascension quest) and PLT-201 (`--force` and
its permission node).

## References

- hk4e-sources: `gameserver/src/player/quest/player_quest_comp.cpp` (`acceptQuest`,
  `internalAcceptQuest`, `canAcceptQuest`, `internalFinishQuest`, `internalFailQuest`,
  `triggerPostQuest`, `tryAcceptQuestByCond`, `refreshQuestComp`, `tryRollbackAllParentQuest`,
  `internalRollbackParentQuest`, `movePosAfterRollbackQuest`, `notifyAllData`,
  `tryNotifyAllBeginChapter`, `updateQuestVarByClient`, `onQuestTimeVarCheckTimer`,
  `registerEventQuestMap`, `isQuestContentProcessedByClient`),
  `gameserver/src/player/quest/quest.cpp` (`onAccept`, `onStart`, `fail`, `checkAndUpdateState`,
  `toClient`), `gameserver/src/player/quest/parent_quest.cpp` (`onAccept`, `recordChildQuestState`,
  `setRewardIndex`, `toClient`), `gameserver/src/player/quest/quest_operator.cpp` (op queue),
  `gameserver/src/handler/quest_handler.cpp` (`onAddQuestContentProgressReq`),
  `hk4e_data/src/json_data_auto/ComponentDefines/ConfigQuestType.cpp` (enums),
  `hk4e_data/src/txt_data_manual/QuestExcelConfig.cpp` (row checks).
- Grasscutter: `src/main/java/emu/grasscutter/game/quest/QuestManager.java`,
  `src/main/java/emu/grasscutter/game/quest/GameMainQuest.java`,
  `src/main/java/emu/grasscutter/game/quest/GameQuest.java`,
  `src/main/java/emu/grasscutter/game/quest/enums/LogicType.java`,
  `src/main/java/emu/grasscutter/data/excels/quest/QuestData.java` (missing accept conds warning).
- AstaPS: `src/main/java/emu/grasscutter/game/quest/QuestManager.java` and its recovery helpers
  in the same folder (what a server without accept data ends up patching by hand).
- AstaPS-Resource: `ExcelBinOutput/QuestExcelConfigData.json`, `Scripts/Quest/Share/`.
- animegamedata2: `BinOutput/Quest/`, `ExcelBinOutput/ChapterExcelConfigData.json`,
  `ExcelBinOutput/QuestGlobalVarConfigData.json`.
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_quest.proto`, `define.proto` (`Quest`).

## Tasks

- [x] Resources: quest rows, `TypeName`, `LogicType` with its truth-table tests, `QuestTables`
  indexes, the `Server/QuestAccept.json` reader; ask 018 for the overlay and seed import.
- [x] Crate skeleton: `Cargo.toml`, `lib.rs`, `PLUGIN`, workspace member in sorted position,
  `INDEX.md` for the crate folder.
- [x] `state.rs` and `ops.rs`: tests, then types and the drain.
- [x] `lifecycle.rs`: tests for accept, start, finish, fail, parent end, rollback; then the code,
  with 059's cond and exec calls stubbed by `todo!()` until 059 lands.
- [x] `vars.rs`, `chapter.rs`: tests, then code.
- [x] `reward.rs`: tests, then code.
- [x] `inference.rs`: resource rows, tests, then code and the three inference request handlers
  (registered by `handlers.rs`).
- [x] `random.rs`: resource rows, tests, then code. Built: `random.rs` (QST-16); the 12
  templates that spawn a pattern group wait on 079#random-tasks-and-encounter-quests.
- [x] `gate.rs` and `report.rs`: tests, then code; the `quest-report` subcommand in the game
  binary and the all-in-one.
- [x] `report_live` with 059's counters.
- [x] The `quest-report --live` console command (034, needs `SpecKind::Local`) and the
  `quest.report` admin op (035). Built: `src/open-shen-game/src/console/frontend.rs` and the
  `QuestReport` op in `crates/open-shen-admin-api/proto/admin_api.proto`, converted in
  `src/open-shen-admin/src/convert.rs`.
- [x] `force_accept` with `Gate`.
- [x] Ask 034 for `--force` and the `command.quest.force` node. Built:
  `src/open-shen-game/src/console/frontend.rs` maps `quest accept --force` to `command.quest.force`.
- [x] `persist.rs` and `proto/save.proto`: round-trip tests, then the entry.
- [x] `notify.rs` and the rank 700 burst hook; the `Login` hook and the `DailyRefresh` event
  subscriber.
- [x] The `Spawned` hook: dynamic group re-registration and the time-var timers (no
  `QuestIndex`: 059 updates scan the live quests). Superseded as official 3.4: the `Login`
  refresh's rollback and `time_var.rs`'s `Login` hook (Progress 11-26).
- [x] `handlers.rs`: tests, then registration.
- [x] `scripts.rs` data types; the game crate's startup reader; rollback vars and move.
- [x] Integration test `tests/quest_flow.rs`; record the in-game items; run the full gate.

## Open questions

- Answered (human, 11-20-2026): quest 0 placeholder accept lists (4,926 sub quests) stay
  excluded, as built, so 4,395 of 4,507 main quests are `NoAcceptData` and the gate blocks them
  (GM accept needs `--force`). Narrowed on 12-23: only a missing first step blocks (Design,
  "Startability gate and the validation command").
- Answered (human, 11-20-2026): the `BinOutput/Quest/` fill for the 13 excel quest 0 placeholders
  outside mains 351 and 363 (listed in Data) stays, as built, so those entrance steps auto-accept
  on their `BinOutput` conds.
- Random parent quests. Official 3.4 creates them only from scene encounters
  (`SceneEncounterRandQuest`), with run-time parent and quest ids and templates filtered by
  entrance filter objects; the roll-on-create design above contradicts it. Settled by the
  second 11-26 answer below: `random.rs` is built (QST-16) and `NoRandomEntrance` stays out of the gate.
- Answered (human answer 2026-11-26): quest scripts are designed and built now, this plan's
  `scripts.rs` with the game crate's startup reader, point names resolved at load as official
  `rewriteQuestScript` does (Design, "Quest scripts").
- Answered (human answer 2026-11-26): random parent quests are built now, as official 3.4:
  created only from scene encounters (`SceneEncounterRandQuest`), rolled at run time, saved with
  the scene, dropped on finish (design above). 079 "Random tasks and encounter quests" holds the
  pattern scripts 12 of the 26 templates spawn; the encounter holds such a template back until
  its scripts exist. `NoRandomEntrance` stays out of the gate: no random main is gated.
- Answered (human, 11-22-2026): the 7.2 tribal chapter list's `NOT_OPEN` and `LOCK` rule and its
  `start_time` wait for server data (079#tribal-chapter-states). The cmd ids and the `UNLOCK`
  (begun) and `FINISH` (ended) rule are settled (Progress 11-21, 18:04:10); `tribal.rs` sends the
  list and carries the check.
- Answered (human, 11-26-2026): rollback targets with no accept row follow official, as built on
  11-25. The `7.2.0-gacha-next` pack has 3,106 `isRewind` steps with no accept row (in 2,159
  mains); such a step is live only through a GM force, and official's unforced re-accept refuses
  it, so a rollback, or a login while it is the main's last live rewind step, removes it for good.

## Progress

- [11-18-2026] (14:02:31) From 034_GAME_COMMANDS: 034's quest name lookup assumes
  `QuestTables::subs_of(MainQuestId) -> &[QuestId]` as designed above, public, returning the
  `by_main` list sorted by `order`. 034's `ArgReader::quest` waits on it.
- [11-19-2026] (01:01:19) Built, test-first: the quest rows in `open-shen-resources`
  (`QuestTables` with `subs_of`, `accept_candidates`, `post_quests`, `chapter_begun_by`,
  `chapter_ended_by`; `LogicType::eval` with the official truth table; every 7.2 cond, content and
  exec name with its client code; `Server/QuestAccept.json`, optional), and the
  `open-shen-player-quest` crate: state, op queue with the 2000 cap, accept, start, finish, fail,
  remove, parent finish, fail and cancel, rollback (no rewind vars or position yet), `settle` and
  `check_state`, chapters, quest and global vars with `QuestUpdateQuestVarReq`, the gate, the
  handler table types with empty tables for 059, the notifies and the rank 700 burst, the `Login`
  refresh, the daily reset of `today_finish_count`, the save part, and `PLUGIN` in the game's stock
  list. With no handler entries every main quest is blocked, so nothing is accepted until 059.
- [11-19-2026] (01:01:19) Deviations from the text above, each official 3.4 or 7.2 data: main
  rows come from `MainQuestExcelConfigData` (the 7.2 binout writes no `activeMode` on its 2,531
  single-mode mains; the excel writes `PLAY_MODE_SINGLE` and omits the default `ALL`); the content
  `param_str` is read from the 7.2 binout's scrambled key, whose values match the fan seed's;
  `finishCondComb` and `failCondComb` are absent from every 7.2 binout row and read as `None` (11
  fan seed rows say `LOGIC_OR`); `quest_var_count` is dropped (always five; superseded: 40
  slots, see the 11-20 batch 3 line); `TypeName` carries unknown strings, so the type enums have
  no `Unknown` variant; `QuestError` gains
  `ParentNotLive`; `Retcode::QUEST_NOT_EXIST` (401) added to `open-shen-types`.
- [11-19-2026] (01:01:19) Not built yet, by reason. Needs 017's reward table (`RewardExcelConfigData`
  rows and `reward::items`): `reward.rs`. Needs 059's types (`QuestTrigger`, `RefreshKey`,
  `ContentUpdate`, `QuestIndex`, the handler entries and `CondHandler.on`, `ContentMode`,
  `CondCx.raised`, `QuestExecFailures`; superseded: 059 built `ContentEvent` and
  `QuestOp::Update`, no `RefreshKey`, `QuestIndex` or `ContentMode`, see 059 Progress): content updates, `QuestProgressUpdateNotify`, state-driven
  refresh on start and login, `AddQuestContentProgressReq`, `report_live`, scene ranges. Needs the
  v72 mapping of `QuestUpdateQuestTimeVarNotify` and `QuestProgressUpdateNotify.fail_progress_list`,
  which the 7.2 dump lacks: time vars. Needs 032's seam and 039's clock: `QuestFacts`,
  `start_game_minutes` (written 0). Needs 057's team lock and 056's mirrors: `TeamLock`, lent
  avatars. Needs `QuestScripts` from the game crate: rollback rewind vars and position, and the
  login rollback (`tryRollbackAllParentQuest`, whose rule is not verified). Not started: random
  parent quests, inference pages, `report.rs` and the `quest-report` subcommand, dynamic group
  re-registration, `ServerCondMeetQuestListUpdateNotify` (060), the chapter `needBeginTimeStr`
  check, `exclusiveNpcList` and `exclusivePlaceList` (scrambled 7.2 keys), `TalkExecType` (060).
- [11-19-2026] (01:36:41) Review fixes, each official 3.4: a failed or cancelled parent is dropped
  after its children leave with `QuestDelNotify`, and a non-repeatable main is refused only once
  its parent finished; cancelling a finished parent sends `CancelFinishParentQuestNotify`; a
  started step and every non-rollback removal push their post quests, a fail before `FailParent`;
  a step stays `Unstarted` under its chapter's level, which only goes `UnableToBegin` at parent
  creation and `Begin` when its begin quest starts; rollback needs a rewind target and accepts it
  again through the checks; the login accept reads `entrances_of` and checks before accepting,
  silent like every quest notify during the refresh; chapters may move back and only begun ones
  reach the burst; client var writes move no sequence, server writes bump it once, failures
  answer `Retcode::FAIL`. Not built: hidden chapters (`chapterShowType` has no 7.2 key).
- [11-19-2026] (01:57:25) Second review fixes, each official 3.4: a level-up starts every waiting
  `Unstarted` quest at once (`onPlayerLevelup` calls `tryStartAllQuest`), so no relog is needed;
  a client var request resolves every add against the vars from before it; tests pin the post
  quests of a non-rollback removal and their absence on a rollback. Not built: the
  `UNABLE_TO_BEGIN` notify's `need_player_level` and `need_begin_time`, which the v72
  `ChapterStateNotify` mapping lacks, so the client hears the state but not the rank it needs.
- [11-19-2026] (02:45:27) Human answer "Seed from older sources" applied: `Server/QuestAccept.json` now
  carries `finishCondComb` and `failCondComb`, written onto a sub quest only while its 7.2 comb
  is `LOGIC_NONE`; 018's `seed-quest-accept` seeds 28,288 of the 34,249 7.2 sub quests from
  AstaPS-Resource (no other local source has accept data), each field from its `BinOutput/Quest/`
  before its excel. 4,926 sub quests whose only accept cond names quest 0 and 1,035 the seed lacks
  get no row, so 4,395 of 4,507 main quests are `NoAcceptData`; the prologue mains (351 to 363)
  are fully seeded. 27 rows carry finish or fail combs, each over the same conds as 7.2. The list
  is `docs/data/quest-accept.md`, written by resources'
  `missing_quest_accept` example. The M5 to M8+ support counts above predate the quest 0 rule.
- [11-19-2026] (03:05:41) Seed review fixes: `acceptCond` now comes from the seed's excel and from
  its `BinOutput/Quest/` only where the excel lost it or for mains 351 and 363 (17 rows; 37003,
  37114, 37115, 39607, 39805, 39806, 39807 and 39815 change), `acceptCondComb` from the same row,
  and a finish or fail comb only over contents equal to 7.2's (none dropped); a native
  placeholder over an empty excel list, or no `acceptCond` in either source, seeds nothing.
  `QuestAcceptRow` refuses unknown keys. The quest 0 placeholder exclusion is now an open
  question, its default kept.
- [11-19-2026] (03:15:28) Seed docs fixes: AstaPS takes `BinOutput/Quest/` accept conds for mains
  351 and 363 only, so the seed's fill of 13 excel quest 0 placeholders elsewhere is its own
  choice, now an open question with the fill kept as the default; the Data bullet on a missing
  excel `acceptCond` now says the `BinOutput/Quest/` list still seeds it.
- [11-19-2026] (06:49:47) From 059_QUEST_HANDLERS: `handlers.rs` holds `AddQuestContentProgressReq`
  (plot types only, as official); `QuestUpdateQuestVarReq` stays in `vars.rs`. Content updates,
  `QuestProgressUpdateNotify`, the start and login refresh and scene ranges are built in 059.
- [11-19-2026] (09:30:00) From 059's review fixes: the `Update`, `Spawned` hook, var refresh and
  facts paragraphs above carry the built names or a superseded marker; `QuestFacts` is replaced
  by `WorldReads` as an agent pick pending a human ruling; a removed quest unregisters its scene
  range, as official `internalRemoveQuest`.
- [11-19-2026] (06:56:24) Built, test-first, each after official 3.4: `reward.rs`
  (`ParentQuest::finish` grants `rewardIdList[reward_index]` after the finished parent update,
  as `QUEST_REWARD`, through `reward::items`, which resources now has with the
  `RewardExcelConfigData` rows); `inference.rs` with the inference page, word and conclusion rows;
  `BlockReasonKind`, `report.rs` and the offline `quest-report` subcommand in the game binary and
  the all-in-one, plus the startup `quest gate` line. The three inference requests had no v72
  mapping; their ids and fields were recovered from the 7.2 client and pushed to the protocol
  repository.
- [11-19-2026] (06:56:24) Deviations from the text above, each official 3.4: inference state is
  one word map per parent plus the unlocked conclusion set (`unlock_inference_word_map_`,
  `unlock_inference_conclusion_set_`), not per page, and is saved as `inference_words = 14` and
  `inference_conclusions = 15`; the page id of a request is ignored, the word's page names the
  parent, which must be live and unfinished; only `defaultUnlock` opens a word at the first accept
  (official never reads `unlockCond`); `associate` checks only the base word, which 7.2 lists with
  its partners (the client's associate list) where 3.4 had one `associateWordId`, and a partner
  outside it is 406; `submit` marks only the submitted word, a word without a conclusion is still
  marked and answers 407, and no talk starts (official starts none); an unhandled action type is
  skipped with a warning, not refused. `report` takes the pack (for its version) and counts every
  main quest row. `NoRandomEntrance` and `TalkExec` are not built.
- [11-19-2026] (06:56:24) Not built, by reason. `random.rs`: official random parent quests are
  created only by scene encounters (`SceneEncounterRandQuest`), get run-time parent and quest ids
  (`generateRandomParentQuestId`, `generateRandomQuestId`) and filter templates by entrance filter
  objects whose 7.2 keys are scrambled, so the roll design above contradicts official and nothing
  in this build would call it. Time vars: `QuestUpdateQuestTimeVarNotify` is unmapped in the
  maintainer-supplied 7.2 version dump and not yet recovered from the 7.2 client (7.1 had it); the
  time-var timers wait on 059's refresh and the `INIT_TIME_VAR`/`CLEAR_TIME_VAR` execs. The `Spawned`
  hook: `QuestIndex` is 059's, dynamic group re-registration needs 059's intent, 032 and 046.
  `scripts.rs`: the share configs hold avatar points, NPCs, monsters, gadgets, items, transmit
  points and quest vars per sub quest, with point names resolved at load
  (`rewriteQuestScript`); their types are not designed here and their readers are 032's and 060's.
- [11-19-2026] (09:46:23) Review fixes: reward rows fold their exp and currency columns into items
  (official `rewriteConfig`); `associate` keeps the linked partner, saved as `InferenceWordBin`
  field 6 and sent as `associate_word_id` (7.2 field 12, mapped in the protocol repository);
  `quest-report --main` answers JSON with `--json` and exits 2 for a main the pack lacks; the
  random quest and quest script questions moved to Open questions.
- [11-19-2026] (10:02:38) Final review fix: the reward row test now pins `hcoin` to item 201.
- [11-19-2026] (11:17:22) From 059's slice B: `ROLLBACK_QUEST` rolls the parent back but does not
  move the player. Follow-up for whoever builds it: `RollbackParent` moves the player to the
  rewind position at once while the current avatar is alive, else keeps it as a pending move
  (official `movePosAfterRollbackQuest` with `is_move_instant`); it needs the rewind position from
  the quest scripts open question. Its in-game check, to record on `lifecycle.rs` when built: fail
  a quest step that rolls back to a checkpoint while alive; the player is moved to the
  checkpoint's position at once.
- [11-19-2026] (21:48:50) From 054 (`fix/player-core-profile-pictures`): a parent finish unlocks
  its 7.2 `PROFILE_PICTURE_UNLOCK_BY_PARENT_QUEST` pictures through 054's `unlock_pictures`, and
  `unlock_finished_pictures` on `Login` repairs them for parents finished before. Tests:
  `finishing_a_parent_unlocks_its_profile_picture`,
  `login_unlocks_the_pictures_of_parents_finished_before`.
- [11-19-2026] (21:59:49) Server-side-only data this plan meets is recorded in 079 entries
  `079#quest-accept-data`, `079#random-tasks-and-encounter-quests`.
- [11-19-2026] (22:18:21) Client recovery, kept out of 079 (the 7.2 client holds it):
  `Q<id>ShareConfig.lua` for quests after the 7.1-era set (1,711 of 4,543 main quests have none,
  e.g. 77900 to 77909); older clients load `Quest/Share/Q<id>ShareConfig` themselves.
- [11-20-2026] (00:49:30) Human answer on a stale `QuestUpdateQuestVarReq` sequence: follow
  official 3.4. Its `onQuestUpdateQuestVarReq` returns -1 (`FAIL`) both when no parent is found
  and when `parent_quest_var_seq` differs from the parent's, and the dispatch lambda writes that
  as the response retcode. `vars.rs` already answers `FAIL` for both (the earlier
  `QUEST_NOT_EXIST` was replaced in the quest core review fixes), as the var section above says;
  nothing changed.
- [11-20-2026] (00:52:18) Human decision: `WorldReads` is accepted as crossing mechanism 8 (001
  section 5, 032); the facts section and the consumed list say so, and `QuestFacts` stays unbuilt.
- [11-20-2026] (01:37:55) Opening chain on `feat/player-quest-opening-chain`: a new player's quests are accepted by
  the login refresh before the born step, as official, so the born code needs no hook. The login
  refresh now clears `last_dungeon_settle` after `refresh_all` (official
  `clearLastDungeonSettleMap`), and `tests/pack.rs` pins 35104 accepted after a first login
  against the real pack. No Act I to III quest lacks accept data.
- [11-20-2026] (02:31:16) `QuestBook::unsettled_dungeon` (official `last_unsettled_dungeon_id`): set by the
  `EnterDungeon` trigger, cleared by a dungeon settle or the next `EnterScene`; triggers are
  queued, so a logout inside a running dungeon still saves it, as a failed entry of
  `last_dungeon_settle` that the next login refresh reads (official `onLogin`). A crash save
  inside a dungeon does the same.
- [11-20-2026] (03:22:26) From 059's quest entity requests (`feat/game-quest-entity-requests`):
  the seam's `QuestCreateEntityReq` reads the ids under a quest in `rewind_data` and `quest_data`
  of `Q<main>ShareConfig.lua` through the world VM, as official `findMonsterConfig`,
  `findGadgetConfig` and `findItemConfig`, and calls `parent_state` for the running parent. It
  builds no `QuestScripts` types; the quest scripts open question stays open.
- [11-20-2026] (05:45:10) Quest accept sources: every allowed local source was checked for the
  5,961 sub quests without accept data (AstaPS-Resource and its history, animegamedata2,
  AnimeGameDataModels, CustomGCResources, AGS-GC, Grasscutter, Starlight, hk4e-sources); none
  holds any, so `NoAcceptData` stays at 4,395 mains (079#quest-accept-data). 35404's missing Amber
  is AstaPS-Resource's restored `quest_item_id_list` on 35402 (item `1021`, a FanSeed hand edit
  unchecked against official), not a trial grant: the overlay now seeds `gainItems` (29 rows),
  `SubQuestRow::gain_items` carries them and finish grants them as `QUEST_ITEM` before the finish
  execs. `1021` is a permanent card (`ITEM_USE_GAIN_AVATAR` 10000021), so no removal follows; Acts
  I to III trial avatar grants match the older data and keep their removals in client
  `finishExec` or seeded `beginExec`.
- [11-20-2026] (06:13:42) Quest accept review fixes: finish grants gain items through
  `item::grant_with_stack_limit` (official `addItemBatchWithStackLimit`), so a rewind step
  finished twice keeps a stack-limit-1 quest item at 1, test seen failing first.
  `SubQuestRow::gain_items` now reads the binout's own `gainItems` and the overlay fills it only
  while that is empty, tests seen failing first. The provenance of the 29 seeded rows is reworded
  as FanSeed (079#quest-accept-data, entry restored with dated lines). Amber at 35404 stays
  blocked on `feat/player-core-gain-avatar-on-use` (`ITEM_USE_GAIN_AVATAR` on gain and official
  `enter_saved_team`); once it lands, 35402's card puts her in the current team as slot 2.
- [11-20-2026] (06:26:04) Quest accept review fixes, round 2: `SubQuestRow::gain_items` drops
  count-0 lines as well as zero ids, matching the builder, so a binout list holding only such a
  line no longer blocks the overlay's seeded grant; test seen failing first.
- [11-20-2026] (06:22:36) From 055 and 056 (`feat/player-core-gain-avatar-on-use`): player-core runs
  `ITEM_USE_GAIN_AVATAR` on gain, so an avatar card granted as a step's gain item or a main's
  reward adds the avatar and puts it in a current team of three or fewer. 307's and 308's
  rewards (the 7.2 client's reward rows) now grant Kaeya and Lisa. 35402's gain item 1021 (Amber)
  comes from AstaPS-Resource's restoration, not official data; once the quest accept overlay
  carries it, finishing 35402 adds Amber as slot 2 for 35404's switch tutorial.
- [11-20-2026] (06:57:55) Time vars built in 059's slice B (`time_var.rs`): saved in
  `ParentQuestBin.time_vars_secs` (field 6), sent in `ParentQuest.time_var_map`, checked by a 300 s
  repeating timer as official instead of a deadline timer. `QuestBook.dynamic_groups`,
  `DynamicGroupBin` and the `Spawned` re-push are not built: official `GroupsReplacementMgr`
  keeps `reg_groups_map_` in memory only and `afterPlayerLogin` clears the saves of groups no
  login registration re-registered, so only the login hooks register again: quest rollbacks
  and starts, and daily scene tasks. Contract changes against the design above, for this plan's
  owner to fold in:
  - `QuestBook` has no `dynamic_groups`, `DynamicGroupReg` and `DynamicGroupBin` do not exist,
    and `QuestCompBin` field 5 is unused.
  - `ParentQuest.time_vars_secs` is `time_vars` (key 0 to 9 to unix second); the notify leaves
    `parent_quest_id` unset, as official.
  - The `Spawned` hook item is replaced by a `Login` hook that starts the check timer when a
    parent holds a time var; the timer repeats every 300 s and is never stopped, with a first
    check as it starts (official `tryStartCheckQuestTimeVarTimer`), not a deadline timer.
  - The `vars.rs` test `the_time_var_timer_targets_the_earliest_deadline` is replaced by
    `time_var.rs`'s timer tests.
- [11-20-2026] (08:39:46) From 009's batch 3 (`fix/proto-v72-batch-3`): `QUEST_VAR_COUNT` is 40,
  the slots the 7.2 client copies from `ParentQuest.quest_var` and
  `QuestUpdateQuestVarNotify.quest_var`, so quest var indexes 5 to 39 are kept. The 7.2 client has
  no `QuestUpdateQuestTimeVarNotify`: the time-var design above now sends time vars as
  `ParentQuest.time_var_map` in the parent quest notifies, and the 11-19 "needs the v72 mapping"
  reasons for time vars no longer apply. `notify.rs` does not fill `time_var_map` yet; time vars
  stay unbuilt.
- [11-20-2026] (17:55:00) Design on `feat/player-quest-watcher-tooling`: `report_live(pack,
  plugins, &QuestExecFailures)` is `report` with `failed_execs: Some(failures.snapshot())`;
  `QuestReport.failed_execs` is `None` offline. `render_text` adds one line per failed pair,
  `main 351: exec QUEST_EXEC_SET_QUEST_VAR failed 2 times`; `render_json` adds `failed_execs` as
  `[{"main", "exec", "count"}]` only when present. Test (`report.rs`):
  `a_live_report_carries_the_failed_exec_counts`. The console's `quest-report --live` needs 034's
  `SpecKind::Local`, which does not exist yet, so it stays open with the admin op.
- [11-20-2026] (18:14:00) Built as designed on `feat/player-quest-watcher-tooling`, the test seen
  failing on a `todo!()` stub first: `report_live`, `QuestReport.failed_execs`, the failed exec
  lines in `render_text` and `render_json`. No console or admin caller exists yet: the
  `quest-report --live` command waits on 034's `SpecKind::Local`, the admin op on 035. No in-game
  check: nothing a client does reads the report.
- [11-21-2026] (12:38:09) From 069's follow-ups (059 Progress has the detail): `WorldReads` gains
  the city level, accepted request and Aranara state reads the seam installs over
  feature-exploration, `CondCx` carries the accepting quest, and `QuestTrigger` gains
  `CityLevelUp` and `AranaraState`. The `QuestFacts` fields `city_levels`, `reputation_requests`
  and `aranara_states` stay unbuilt with the rest of the struct.
- [11-21-2026] (16:46:05) Design on `fix/player-quest-rollback-target` (human report: a relog
  inside Act I's 357 domain left the quest stuck). 35722 fails on `ENTER_MY_WORLD` and rolls
  back to 35721, which was `Finished` and has no begin exec, so only its counters reset: 35721
  stayed `Finished`, 35722 was gone, 357 left the quest log and the domain entry never showed.
  Official `internalRollbackParentQuest` takes the same branch but logs it as `[QUEST] unexpected
  branch, error!!!` and calls `Quest::resetProgress`, which only zeroes both progress lists and
  sends `QuestProgressUpdateNotify`; the state stays (hk4e-sources `quest.cpp`).
  `PlayerCoopComp::onRollbackResetProgress` only moves the coop map, which 7.2 has no graphs
  for. That official's data gave rewind targets begin execs is only an inference from the
  `unexpected branch` log: begin execs are server-only, the pack's fan-seeded accept rows carry
  them for 15 of the 1,996 `ROLLBACK_QUEST` targets, and AstaPS-Resource's
  `BinOutput/Quest/357.json` gives 35721 an accept cond (35606 finished) and no begin exec. By
  that evidence official resets 35721 in place too and leaves 35722 to `tryAcceptQuestByCond`.
  - Deviation, kept pending the in-game relog check: a live target that is not `Unstarted` is
    removed and accepted again whether or not it has a begin exec, as official's begin exec
    branch does. This also makes 306 to 308's rollbacks to 30602, 30702 and
    30802 (no begin exec either) take their trial avatars back, as 059's trial notes assumed.
  - The broken save heals on its next login: 35722's accept cond (35721 `Finished`) holds, the
    login accepts it, entering the world fails it, and the rollback now re-accepts 35721.
  - GM repair: `api::clear_parent(world, player, MainQuestId) -> Result<(), Retcode>`, official
    GM `QUEST CLEAR FATHER` (`forceClearParentQuestByGM`): every live step of the main removed
    with `QuestDelNotify` (post quests run, as official's remove type 3), the parent removed with
    its child record, then `tryAcceptQuestByCond(QUEST_COND_NONE)` (the login's
    `accept_by_cond`, now `pub(crate)`).
  - Tests (`lifecycle.rs`): `rollback_to_a_step_with_no_begin_exec_resets_its_progress_in_place`
    becomes `rollback_to_a_finished_step_with_no_begin_exec_accepts_it_again` (`QUEST` finished,
    `NEXT` live, the rollback op pushed directly) and
    `clearing_a_parent_removes_its_steps_and_accepts_its_entrance_again`. The in-game check is a
    relog inside 357's domain.
- [11-21-2026] (17:22:19) Review fixes on `fix/player-quest-rollback-reaccept` (the branch
  above, rebuilt without a stray trailer):
  - A rollback target the accept checks would refuse (no accept row: 458 of the 1,996 targets,
    only a GM accept makes them live; conds not met; a gate-blocked main) keeps the official `resetProgress`
    in place with a warn, so it never leaves the book. `check_accept_again` is `check_accept`
    without the already-live refusal; `reset_progress` is back.
  - `clear_parent` refuses `QUEST_NOT_EXIST` only for a main with no row, as official; with no
    parent it still removes live steps and reruns the accepts. A parent with recorded child
    states sends `FinishedParentQuestUpdateNotify` with them cleared before it goes (official
    `clearChildQuestState(is_notify)`).
  - Tests, seen failing first:
    `a_rollback_target_its_conds_refuse_again_stays_with_its_progress_reset`,
    `clearing_a_main_needs_only_its_row_not_a_live_parent`,
    `clearing_a_finished_parent_tells_the_client_its_child_states_are_gone`. Added in 357's
    shape on a new fixture main (921: a rewind entrance with no begin exec, a step whose fail
    exec rolls back to it): `a_step_failing_into_a_rollback_accepts_its_rewind_entrance_again`,
    driven by a `Fail`, passing as built.
- [11-21-2026] (17:24:27) Rule on `fix/player-quest-forced-main-gate` (not this plan's owner):
  the startability gate holds only a main with no live parent. Once a parent is live, made by a
  gated accept or by `quest accept --force`, each of its steps is checked as official 3.4
  `canAcceptQuest` checks it: its own accept conds, no main-wide gate (official has none). A step
  with no accept row still never accepts on its own (`CondsNotMet`). Reason: after `quest accept
  1000501 --force` and its finish, 1000502 (its own row, `STATE_EQUAL [1000501, 3]`) stayed
  unaccepted because 1000501 has none, so every forced main stalled at its second step. Design:
  `check_accept` skips the gate for a live parent; the login accept and the talk offer
  (`cond_meet.rs`) try the steps of a live parent whatever the gate says. Tests:
  `a_forced_main_accepts_its_next_step_on_its_own`, `login_accepts_the_steps_of_a_forced_main`
  (`lifecycle.rs`), `a_step_of_a_forced_main_is_offered` (`cond_meet.rs`),
  `a_forced_main_s_next_step_accepts_on_its_own` (`tests/pack.rs`, 1000501 to 1000502); a blocked
  main with no parent stays refused.
- [11-21-2026] (17:35:39) Finished quests in the 7.2 quest UI (not this plan's owner), from
  client static evidence: Story Quests, Tribal Chronicles lists the 18
  `TribalQuestChapterExcelConfigData` rows by a per-chapter state the server pushes, not by
  `ChapterStateNotify` or the quest codex. 7.2 cmd 27792 carries `repeated` info at field 1, cmd
  20150 one info at field 8; the info is `state` at field 14 (`TRIBAL_CHAPTER_NONE`, `NOT_OPEN`,
  `LOCK`, `UNLOCK`, `FINISH`, 0 to 4), the tribal chapter row id at field 2 (the client looks the
  row up by it) and a `uint32` at field 9 (Starlight-Protocol 7.0 names its counterpart
  `start_time`; unverified for 7.2). Every field number above is checked in the client's
  parsers; the two cmd ids are not yet checked against the client. The all-data handler replaces
  the client's whole list. This server sends neither, so the page stays empty even
  after chapter 2055's `ChapterStateNotify` END, its finished parent and quest codex 10880001
  (`TRIBAL`). Not built: it needs both messages in the protocol submodule, the tribal chapter
  rows in resources, and a rule for `NOT_OPEN`, `LOCK` and `UNLOCK` that no reachable source
  states (official 3.4 predates the feature); `FINISH` once the row's chapter ended is the only
  safe one. The quest book page that once held finished chapters still exists in the 7.2 client,
  but which screen reaches it, and what fills it, is not confirmed, so the "completed tab" and
  "chapter card" checks in `src/INDEX.md` now say blocked instead of naming a screen.
- [11-21-2026] (17:53:34) Review fixes on `fix/player-quest-forced-main-gate`: the `chapter.rs`
  check is about `ChapterStateNotify` again, blocked on a confirmed 7.2 screen and naming no cmd
  id; the Tribal Chronicles check moved to Open questions until the tribal chapter list has a
  sender.
- [11-21-2026] (18:04:10) Tribal Chronicles on `feat/player-quest-tribal-chapters`. The 7.2
  client fills Quests > Story Quests > Tribal Chronicles from a tribal chapter state list 3.4 never
  had (009's 18:04:10 entry maps it). Deviation, assumed and banked, not official:
  - `tribal.rs`: `TribalChapterDataNotify` at the end of `notify::notify_all` (after the unsent
    chapters), one entry per `TribalQuestChapterExcelConfigData` row
    (`QuestTables::tribal_chapters`, `TribalChapterRow { id, chapter_id }`) whose quest chapter is
    `Begin` (`UNLOCK`) or `End` (`FINISH`); every other row is left out. `chapter::set_state` sends one
    `TribalChapterUpdateNotify` per row of a changed chapter with one of those states, silent
    during the login refresh. `start_time` stays 0. `NOT_OPEN` and `LOCK` are never sent until
    their rules are known (079#tribal-chapter-states).
  - Tests, seen failing first (the no-row case passes unbuilt): `tribal.rs`'s four, against a
    made-up chapter 9005 with row 1. The in-game check is on `tribal.rs`'s index entry.
- [11-21-2026] (18:30:00) The tribal chapter Open question now keeps only `NOT_OPEN`, `LOCK` and
  `start_time`; the `chapter.rs` check points at `tribal.rs`, which carries the Tribal Chronicles
  check.
- [11-21-2026] (21:47:50) Statues of The Seven on `fix/resources-statue-quest-accept`. Main 303
  was blocked with `NoAcceptData` (30302, 30338, 30363, 30364 had no row), so no statue offered
  its talk. Design, assumed, not official (079's 11-21-2026 entries hold the evidence):
  - The resource pack's `overlay/7.2.0/QuestAccept.json` gives all 63 steps `Curated` rows that
    wait only on 35205 finished, so each is an entrance of its own and any statue resonates
    first. No code change: the login accept pass already walks every main without a parent, so
    an existing save picks them up at its next login, and 35205's finish accepts them live.
  - Tests, seen failing on the current pack first: resources' quest load asserts the 63 rows;
    player-quest's `tests/pack.rs` asserts 303 startable, all 63 accepted at login for a save
    past 35205, and Starfell Lake's talk finishing 30303 while 30302 waits. They pass only on a
    pack built with the new overlay. The two statue checks are on `tests/pack.rs`'s index entry.
- [11-21-2026] (22:09:00) Corrections to the statue entry above. The talk test finishes 30303,
  the Galesong Hill statue (point 4, area 2), while 30302, the Windwail Highland statue (point 3,
  area 3), waits; area 1, Starfell Valley, is 35205's tower statue. Not "no code change": 63
  parallel steps re-queued each other's accepts on every start, past the 2000 op drain cap, so
  `trigger::accept_all` now skips a quest already live or with an accept queued (test
  `parallel_steps_accepted_together_leave_the_drain_room_for_other_quests`, seen failing first).
  `tests/pack.rs` also accepts the statues live on 35205's finish and none before it.
- [11-21-2026] (22:38:13) Statue review fixes. `trigger::accept_all` skips a live quest only when no
  `Remove` of it is queued, so a repeatable step removed in the same drain is accepted again
  behind its removal (test `a_live_quest_with_its_removal_queued_is_accepted_again_behind_it`,
  seen failing first); the 2000 op drain cap stays, official's is 1,000,000. `Curated` now means
  a hand-authored `7.2.0` row whose in-game checks stay unticked until run (`OverlaySource`,
  the missing accept page, the overlay README and the Data section).
- [11-22-2026] (11:13:02) Task boxes synced with main: the `quest-report --live` console command
  with the `quest.report` admin op, and the `--force` flag with its `command.quest.force` node,
  ticked (`src/open-shen-game/src/console/frontend.rs`, `src/open-shen-admin/src/convert.rs`). Left
  open: `random.rs` and `scripts.rs` (open questions 3 and 4), and the `Spawned` hook's dynamic
  group re-registration. Docs only.
- [11-22-2026] (17:42:19) From 057 (`feat/player-core-team-override-stack`): 057 has no team
  override stack (official 3.4 has none), so "Lent avatars" above cannot use `team::push_override`
  or `team::pop_override`; a quest mirror team needs its own design once
  `LOCK_MIRROR_AVATAR_TEAM` is recovered.
- [11-22-2026] (18:06:15) A parent created mid-session now sends `FinishedParentQuestUpdateNotify`
  (`is_finished` false, state 0) before its first quest's `QuestListUpdateNotify`, as official
  `emplaceParentQuest(is_notify)` does; without it the 7.2 client loaded no share-config NPCs or
  talks of that main until a relog (reported with 370 into 37102). Test
  `accept_creates_the_parent_and_starts_the_quest`, seen failing first; the under-level accept
  test now expects the parent update before `ChapterStateNotify` (official order).
  `parent_proto` fills the 7.2 `ParentQuest.accept_time` from `accept_time_secs`. In-game check
  recorded unticked on `lifecycle.rs`.
- [11-22-2026] (19:30:10) Ascension quests on `fix/player-quest-ascension-accept`. A player
  stuck at Adventure Rank 25: the lock row with cap 30 needs main 25001 finished, but 2500101
  held the quest 0 placeholder, so the gate blocked 25001 with `NoAcceptData`. The resource
  pack's `overlay/7.2.0/QuestAccept.json` gives the first step of each `unlockMainQuestId` main
  a `Curated` row on `QUEST_COND_PLAYER_LEVEL_EQUAL_GREATER` at the adventure rank the quest
  becomes available at in game, as the maintainer reports it: 2500101 at 25, 2500501 at 35,
  2500901 at 45, 2501101 at 50, 2501501 at 58; the second steps keep the seed's chain (079's
  11-22-2026 Quest accept data entry). No code change: official `onPlayerLevelup` already
  re-runs level accepts and the login pass covers existing saves. Tests in `tests/pack.rs`,
  written before compiling and not yet seen failing: the five rows match the lock table and are
  startable, and a level-up from 24 to 25 accepts 2500101 alone; both pass only on a pack
  rebuilt with the new overlay. The in-game check is on `tests/pack.rs`.
- [11-22-2026] (20:28:03) Ascension review on `fix/player-quest-ascension-review`. The two
  ascension tests in `tests/pack.rs` failed on the pack before the overlay rows and pass on the
  rebuilt `7.2.0-next`. Added a login at Adventure Rank 25 accepting 2500101 and neither 2500102
  nor 2500501 (the existing-save path, seen failing with the login hook removed), and the
  level-up test now checks 2500102 stays unheld.
- [11-22-2026] (20:38:33) Design on `fix/player-quest-rollback` (human report on the 7.2 client:
  "The quest did not revert properly", main 381). Quitting Hidden Tears (dungeon 10) failed 38103
  (`FAIL_DUNGEON`), whose fail exec rolled 381 back to 38101; the server sent, in order,
  `PlayerEnterSceneNotify` back to scene 3, `DungeonSettleNotify` (cancel), 38103 failed,
  `QuestDelNotify` for 38103, 38102 and 38101, 38101 accepted and started, then
  `PlayerQuitDungeonRsp`. 38101's client plot (`FINISH_PLOT`) never played again at the ruins.
  - Rollback itself matches official `internalRollbackParentQuest` for this case: the children
    sorted by `order` and removed from the top down to the target with `QuestDelNotify`, then the
    target removed and accepted again (the begin exec deviation from the 11-21 entries; 38101 has
    no begin exec in any source either). The official extras do nothing for 381 or for 7.2 data:
    `updateServerCondMeetStatus` only matters for a talk-held target (none of the 1,996
    `ROLLBACK_QUEST` targets has a `COMPLETE_TALK` accept cond), `movePosAfterRollbackQuest` gets
    `is_move_instant` false from the exec (a login move only), and the coop hooks need graphs 7.2
    lacks. No quest code changes.
  - Left out of that match: official `rollbackQuestVar` on the target's parent, with the vars
    `findQuestVarScriptConfig` gives (a random parent's own data, else the share config's
    `rewind_data[<target>].quest_var`). The share configs are client Lua the 7.2 client holds,
    so this is client recovery under the quest scripts open question above, not 079 data;
    381's `rewind_data` entries hold no `quest_var`, so 381 loses nothing.
  - The order did not match: official `handlePlayerQuitDungeon` settles a lone player's running
    run (`DungeonSettleNotify`, then `FailDungeonEvent` and the quest fail and rollback
    synchronously) and, unless `is_quit_immediately` is set, does not move the player at all;
    `DungeonScene::onTimer` kicks them after the row's `quitSettleCountdownTime` (3 s for
    dungeon 10). The 7.2 client sent `is_quit_immediately` false. Ours moved the player in the
    same request, so 38101 started while the client was already leaving the dungeon scene. Fix in
    050's crate (`world-dungeon`, see 050 Progress): the quit request settles only, and the
    existing quit countdown moves the player, so the rollback reaches the client inside the
    dungeon and the scene change follows it.
  - Not built, outside 381's path: the world quest flow group reset (official
    `getWorldQuestFlowGroupSuiteIndexByRollbackQuest` and `refreshWorldQuestFlowGroupSuite` over
    `flow_min_rewind_order_map`, built from the `quest_config` of flow groups whose
    `father_quest` is the main, falling back to each group's `secure_suite_index`, and only for
    groups in `wq_parent_quest_linked_group_map_`). Group 133001112 (the ruins' Eye of the
    Storm) is not a flow group, so official resets nothing there either.
  - Open: whether the 7.2 client replays 38101's plot needs the client. The first play followed
    the region 101 spawn of the one-off monster 544 (20020101) and its forced camera look by
    about a second; that monster stays dead after its kill, as official keeps one-off deaths. If
    the plot hangs on that monster, the in-game check below still fails and only the client's
    quest Lua can say what 38101 waits on.
  - Tests (`world-dungeon`): `a_quit_request_not_made_at_once_settles_and_leaves_on_the_quit_countdown`,
    `an_immediate_quit_request_settles_and_leaves_at_once`,
    `a_second_quit_request_after_the_settle_leaves_at_once`,
    `a_quit_request_leaves_a_tower_level_at_once` (official `is_temp_leave_tower`), each seen
    failing on a `todo!()` stub first. In-game checks on `lifecycle.rs` (381 quit and replay) and
    on world-dungeon's `handlers.rs`, both not run.
- [11-22-2026] (21:30:20) Quest 398 stuck after 39804, on
  `fix/player-quest-add-progress-before-accept`. hk4e-sources: the `ADD_QUEST_PROGRESS` exec is
  `updateQuestContentProgress`, a queued `Update` op that `internalUpdateQuestContentProgress`
  applies only to the unfinished quests live when it runs; `QuestBin` and `ParentQuestBin` keep
  no progress map, `Quest::refreshProgress` (on start and login) has no `ADD_QUEST_PROGRESS`
  case, and `Quest::finish` queues the finish execs' updates before `trySettleQuestAfterUpdate`
  queues the `Finish` op whose `triggerPostQuest` queues the post quest accepts. So an increment
  made before its counter is accepted is lost on official too, and ours already matches it:
  `end` runs the finish execs, which push the update, before `trigger_post` pushes the accepts.
  No code change; the seed's accept chain is the cause (fix: the 21:52:40 agent pick). Sweep of
  the 7.2.0 pack (079's 11-22-2026 Quest accept data line): 1,228 producer and counter pairs, all
  finish execs, in 321 counters of 195 mains; only 398 has an accept row on every step.
  Regression tests in `exec/quest.rs` on a fixture of 398's shape:
  `a_counter_live_before_its_producers_finish_counts_each_and_feeds_the_next` and
  `an_increment_made_before_its_counter_is_accepted_is_lost`. They pin existing
  behaviour, so there was no `todo!()` stub to see them fail against. The in-game check is on
  `exec/quest.rs`.
- [11-22-2026] (21:43:58) Human answer: hand-authored accept rows not yet seen in game take the new
  `OverlaySource::Inferred`; `Curated` stays for rows seen working in game or confirmed by the
  maintainer. Of main 303's 63 statue rows, 30302 and 30303 (the two ticked statue checks on
  `tests/pack.rs`) stay `Curated` and the other 61 become `Inferred`; the five ascension rows stay
  `Curated` (maintainer-confirmed). The resource pack relabels them on its
  `fix/inferred-source-label` branch, whose build refuses any other label; this server change must
  merge before a pack carrying `Inferred` is used, since an older server refuses the label. Tests:
  `every_source_label_the_pack_writes_parses` (unit) and the real-pack statue rows in
  `tests/load.rs`; not yet compiled.
- [11-22-2026] (21:47:45) From 080_QUEST_ACCEPT_AUDIT: the accept rows' shape audited. 98% of
  the `FanSeed` rows are the seed's order chain; of the 118 mains with a row on every step, 1014,
  1015 and 2009 never finish (a hidden step finished by a talk that needs a step the chain
  finished first), and 1013 and 1016 wait on them. 080 holds the rules, the `Curated` row format,
  the settling packets, the planned `shape.rs` check with `quest-report --shape`, and the batches;
  079's quest accept entry has a dated line.
- [11-22-2026] (21:52:40) Agent pick, banked for the human (orchestrator's assumption, not a
  human answer): quest 398's counters get `Curated` rows in the resource pack's
  `overlay/7.2.0/QuestAccept.json` (branch `fix/quest-398-counter-accept`, not merged), 39805 and
  39806 each waiting on 39801 finished as 39802 does, so both are live before the first increment
  and official's delivery finishes them. Not official: no source holds 398's real accept conds.
  The alternatives set aside were AstaPS-Resource's `BinOutput/Quest/` shape (39807 on 39804
  finished, the counters never accepted) and a server-side progress store as Grasscutter keeps
  (not official). The other 319 counters of the 21:30:20 sweep stay as seeded; their mains are
  `NoAcceptData`. Real-pack test `quest_398_s_counters_finish_once_its_three_talk_steps_have` in
  `tests/pack.rs`, which passes only on a pack rebuilt with the rows; the in-game check on
  `exec/quest.rs` is unblocked by them, not run.
- [11-23-2026] (03:16:06) By the 21:43:58 answer, 398's two counter rows are `Inferred` too
  (not seen in game); the resource pack's `fix/inferred-source-label` relabels them after merging
  its main, so that pack has 63 `Inferred` and 7 `Curated` hand-authored rows.
- [11-23-2026] (05:00:48) From 059 (`feat/player-quest-video-keys`): `handlers.rs` answers
  `GetParentQuestVideoKeyReq`, and `parent_proto` fills `video_key` while the parent runs, from
  017's `Server/QuestVideoKey.json` overlay (`079#parent-quest-video-keys`); the Packets section
  lists both.
- [11-23-2026] (11:13:30) Client recovery batch 5 on `fix/proto-v72-client-recovered-ids-5` (009):
  `QuestUpdateQuestTimeVarNotify` has no 7.2 cmd id, so time vars stay on `ParentQuest`.
  `QuestProgressUpdateNotify` in 7.2 holds two uint32 lists, 10 (mapped as `finish_progress_list`)
  and 6 (the dump's `lacked_npc_list`); the 4955 handler stores both on the quest and raises a
  progress event when 6's first entry changes. AstaPS numbers finish 6 and fail 10, the reverse, so
  `fail_progress_list` stays unmapped and the finish mapping is itself unconfirmed.
- [11-25-2026] (03:12:40) Glider flag on GM skips (`fix/player-quest-skip-sets-flyable`): official
  3.4 sets `PROP_IS_FLYABLE` only through the `SET_IS_FLYABLE` quest exec (hk4e-sources
  `execAction`), and the 7.2 client's `BinOutput/Quest/356.json` gives it to 35604's finish alone;
  kept official with no rank or item rule and no migration. Of the GM paths (console, admin API and
  CLI all reach `console/exec.rs`'s `quest`), `quest finish` already runs a step's finish execs and
  `quest clear` finishes nothing; the gap is a forced accept past 35604 then a finish that ends 356,
  since `finish_parent` records only the live steps. `api::force_finish` now runs the
  `SET_IS_FLYABLE` finish exec of every step of a main it ended that never finished. A forced accept
  into a later main never finishes 356 and still leaves the flag unset; `prop is_flyable 1` covers
  it. Tests: `a_gm_finish_that_ends_a_main_runs_the_glider_flag_of_the_step_it_skipped` (`api.rs`, a
  new fixture main 953 in 356's shape) and the real-pack pair in `tests/pack.rs`. Confirmed by the
  human (11-28-2026): keep official and fix only our own skip commands; the skip fix above is that
  fix, so nothing more is built.
- [11-25-2026] (19:33:58) Design on `fix/player-quest-parent-rollback` (seen live on uid
  100000012: 39404, `isMpBlock`, accepted at every login and failed on every scene entry by
  `QUEST_CONTENT_ENTER_MY_WORLD`, so `IS_MP_MODE_AVAILABLE` flipped 0 then 1 each login). Its fail
  exec rolls 394 back to 39401, whose accept cond (39303 finished) no longer holds, so the 11-21
  `resetProgress` fallback kept 39401 `Finished` and the next login accepted 39404 on it again.
  - Rollback matches official `internalRollbackParentQuest` for a target whose accept is refused:
    a live target that is not `Unstarted` is removed (`QuestDelNotify`) and accepted again
    unforced, so a refused accept leaves it out of the book; 39401 has a begin exec, so this is
    official's own branch. The begin exec deviation stays: a target without one takes the same
    path instead of official's `resetProgress`. `reset_progress` and `check_accept_again` go.
  - Login rollback, official `tryRollbackAllParentQuest`, now built inside `refresh_on_login`
    after the progress refresh and before `accept_by_cond`: every main with a step in the book
    and a rewind step (official `min_rewind_quest`, the lowest-order `isRewind` child, so non-zero
    exactly when one exists) rolls back with no target, which official resolves to its
    highest-order live `isRewind` step; a main with none is left alone. Silent like the rest of
    the refresh (`is_notify = false`). The rule the 11-19 entry called unverified is read from
    hk4e-sources `player_quest_comp.cpp`. Still not built: the login's rewind position move
    (`movePosAfterRollbackQuest`, under the quest scripts open question).
  - Tests (`lifecycle.rs`): `a_rollback_target_its_conds_refuse_again_stays_with_its_progress_reset`
    becomes `a_rollback_target_its_conds_refuse_again_leaves_the_book`;
    `login_rolls_a_parent_back_to_its_last_live_rewind_step`,
    `login_drops_a_rewind_step_whose_conds_no_longer_hold_before_accepting_its_next`,
    `the_login_rollback_runs_before_the_login_accepts` and
    `login_leaves_a_parent_with_no_live_rewind_step_alone`, against a `todo!()` `rollback_all`.
    The in-game checks (relog uid 100000012: 39404 not accepted, `IS_MP_MODE_AVAILABLE` 1 in the
    burst) are on `lifecycle.rs`, not run.
  - All five seen failing first (the four login ones on the stub's panic). The login rollback
    also rolled back `exec/trial.rs`'s `a_login_silently_takes_back_the_trial_avatars_no_quest_keeps`
    fixture (main 901's first step is a rewind step), so its kept trial now hangs off the
    single-step main 903 instead; the property it pins is unchanged. The real-pack tests in
    `tests/pack.rs` pass on the `7.2.0-gacha-next` pack. In-game checks on QST-11 and QST-207
    (L11-5), not run.
- [11-25-2026] (21:02:38) `ServerCondMeetQuestListUpdateNotify` on every `NpcTalkReq` (not this
  plan's owner): uid 100000012 got the same notify, 227 added and 51 removed, after each talk.
  This is official 3.4, not a stale baseline. hk4e-sources `onCompleteTalk` runs
  `tryAcceptQuestByCond(COMPLETE_TALK, is_notify = true)` over every quest with that accept cond,
  whatever the talk, and `updateServerCondMeetStatus` lists each one it checked (add when in the
  kept set after the check, else del) with no diff against the previous send. The post-quest,
  quest var and other cond triggers (`lifecycle.rs`, `trigger.rs`) match it the same way. The one
  difference: a trigger whose quests include no talk-held one sends an empty notify on official,
  and nothing on ours.
  No code change. Test: `every_talk_resends_each_talk_held_quest_even_unchanged_as_official`
  (`cond_meet.rs`), pinning the resend; it passed as written, since it pins existing behaviour.
- [11-26-2026] (06:14:56) On `feat/world-scene-vision-and-quest-spawn`, the `Spawned` hook task
  (QST-17) closed as official 3.4 does it: `PlayerQuestComp::onLogin` runs `refreshQuestComp`
  (rollback, accepts, starts) and `GroupsReplacementMgr::afterPlayerLogin` then clears the saves
  of dynamic groups nothing registered; no quest code re-registers at spawn or scene entry. The
  rollback re-accepts the main's last live rewind step, so its begin exec registers its groups
  again; a group a non-rewind step or a finish exec registered is gone after a login, on official
  too. Test `login_runs_the_begin_exec_of_the_live_rewind_step_again` pins this; it passed as
  written, since the behaviour was already built. The QST-17 in-game check is reworded, not run.
- [11-26-2026] (08:27:00) On `feat/resources-named-key-readers`: resources reads
  `RandomQuestEntranceExcelConfigData` into `QuestTables.random_entrances` (a `MultiTable`, the
  entrance id repeats per template), `RandomEntranceRow` with `filterLogicType` and the typed
  `RandomQuestFilter` list, `RandomQuestFilterType` the official `RQ_FILTER_*` values (`None` for
  padding and types official makes no filter of). Tests
  `an_entrance_reads_its_filters_under_their_named_keys`,
  `padding_and_unknown_filter_types_read_as_none`, the fixture's two templates of entrance 1 and
  `the_real_pack_random_entrances_read_their_filters` (32 rows, 31 with a typed filter). Not
  built: evaluating the filters and `NoRandomEntrance`, both part of `random.rs`, still under the
  open question "Random parent quests". No in-game check: nothing a player sees changes.
- [11-26-2026] (10:30:31) On `feat/world-group-rand-task-patterns`: 059's `CreatePatternGroup` intent carries the dummy point's
  position and the exec's optional revise level; the seam places the pattern group there, with
  the scene encounter's last zone level when the exec gives none, as official (WLD-150, QST-128).
- [11-26-2026] (15:36:43) QST-16 against official 3.4: random parents come only from
  `SceneEncounterRandQuest`, run when the scene encounter (QST-128) rolls the random quest bit;
  it picks an entrance of the zone's list (else a const row's), creates a run-time
  parent while under the random quest count, saves its parents with the scene and drops one when
  it finishes. A random task's finish creates no quest. Still not built: the open question
  "Random parent quests" is unanswered, and 079 "Random tasks and encounter quests" holds the
  pattern scripts its quests use.
- [11-26-2026] (18:13:33) on `fix/game-coop-join-kick-world-hold` (ACC-42, 030's progress):
  `SubQuest` carries `mp_block`, the row's `isMpBlock` copied at accept and at load (runtime
  only, not saved), so the game's co-op checks walk the book without a sub quest table lookup.
  Test `a_loaded_quest_carries_its_rows_mp_block_flag`, seen failing first.
- [11-26-2026] (18:21:55) From 009 (`fix/proto-v72-recover-fields-b`): the 7.2 `QuestProgressUpdateNotify` has no
  fail list. Its 6 and 10 carry the obfuscated names of `Quest`'s 10 (`lacked_npc_list`) and
  11 (`finish_progress_list`), whose numbers are official 3.4's, so the finish mapping at 10
  holds and `Quest.fail_progress_list` (12) is the only 7.2 carrier of fail counts. Open for
  the human ("Quest fail counts on 7.2"): whether a fail change also sends the quest in
  `QuestListUpdateNotify` on 7.2, which official 3.4 does not do. PRO-92 and QST-209 wait on it.
- [11-26-2026] (19:17:59) Quest scripts on `feat/player-quest-share-config-scripts`, after the human
  answer 2026-11-26 (QST-18), test-first, each official 3.4 unless the Design section says
  otherwise: `scripts.rs` (`QuestScripts`, `resolve`, `rewind_vars`, `rewind_avatar`), the game's
  startup reader `quest_scripts.rs` in `group_scripts`'s pass, `rewind.rs` (rollback vars and the
  rewind move), `RewindMove` on `QuestOp::RollbackParent`, `WorldReads::cur_avatar_dead`, and the
  seam's `Login` hook that sets a pending big-world move as the return location. The open
  `TableReader::named` and `array` are now public. No server-only data: the share configs are
  client Lua; mains after the 7.1-era set still lack theirs (client recovery, 11-19 entry).
  Not built: a room rewind point at login, the revive at a pending move, enter-dungeon points,
  the parent actions; the seam's quest entities and transmit points (QST-78 to QST-82) still read
  the share configs through the world VM instead of `QuestScripts`.
- [11-26-2026] (19:58:03) Quest scripts follow-up on
  `refactor/game-seam-quest-handlers-on-quest-scripts`, test-first, each official 3.4: the seam's
  quest entities and quest teleports (QST-79, QST-82) read `QuestScripts` instead of loading the
  share config through the world VM (behaviour kept; every pack transmit point names its scene,
  so the startup reader's scene 3 default changes nothing); a revive takes a held rewind move
  first and revives at it in its scene (`findRebornPositionRotation`); a room rewind point at
  login becomes the saved scene, not the return location (Design, "Quest scripts"). Still not
  built: the enter-dungeon points and the parent finish, fail and cancel actions.
- [11-26-2026] (21:40:34) In-game fail B12-3 on `fix/game-rewind-login-room-entry`: a login in
  main 375 on 37503 entered the saved Mondstadt spot, not room 1005. The tested build predates
  the rewind move; current main already enters a room rewind point as the saved scene, so no
  server change. Pinned by `the_login_rollback_enters_the_rewind_steps_room_point_not_the_saved_spot`
  (the login hooks' rollback, then the login entry; it fails as B12-3 did without the room arm)
  and by the real pack test placing 37503's `PlayerPos` in scene 1005. QST-18's check is up for
  a rerun.
- [11-26-2026] (22:07:34) B12-3 rerun on MAIN46: two logins of three entered main 351's rewind point
  `Q351PlayerRewind1` instead of room 1005. Not a race: 351 was live on a rewind step, and
  official 3.4 `tryRollbackAllParentQuest` rolls mains back in id order while
  `movePosAfterRollbackQuest` keeps the first held move, as `rollback_all` and `move_player`
  already do. No server change; pinned by
  `a_lower_mains_rewind_point_takes_the_login_before_a_later_mains_room_point`, and QST-18's
  check now clears lower mains first.
- [11-26-2026] (20:40:00) On `feat/player-quest-random-parent-quests`, QST-16 built per human
  answer 2026-11-26 (open question "Random parent quests"), design above: resources reads the
  four random template tables and each zone's `randomQuestEntranceIdList`; `random.rs` rolls,
  builds, accepts and removes random parents; `lifecycle.rs` and `content.rs` read a random step
  through `random::sub_row` and `main_row`, `QuestOp::AcceptRandomParent` makes the parent, a
  finished random step tries its siblings, `RemoveParent` drops the rows; the quest and parent
  notifies carry the template row id and `random_info`; the save leaves them out. The seam's
  encounter half is 060's. Tests in `random.rs` (eleven), seen failing against `todo!()` stubs,
  and resources (four). Held back on 079: the 12 templates that spawn a pattern group.
  In-game checks recorded on QST-16, not run.

- [11-27-2026] (00:20:42) In-game fails L19-8 and L19-9 on `fix/game-quest-chest-obtain-item`: on
  MAIN49, quest 380's chest tear (`OBTAIN_ITEM`), 35504's tear pickup and 35721's dungeon entry
  (`ENTER_DUNGEON` [2004, 67]) all moved only at a relog. No regression and no quest change: the
  item event reached the quest engine (the same grant ran the `HISTORY_GOT_ANY_ITEM` accepts), and
  the real pack test that opens 38003's chest finishes it on current main. The host's world had
  stayed in co-op mode since a guest joined and left before the runs (`WorldDataNotify` prop 2 = 1
  on every reconnect), and official 3.4 `internalUpdateQuestContentProgress` skips single-mode
  quests in co-op; mains 355, 357 and 380 are single-mode. The login refresh
  (`internalRefreshQuestProgress`) skips only `is_refresh_single_mode_only` rows, hence the finish
  at login. Pinned by `a_host_left_alone_in_co_op_mode_still_holds_back_single_mode_quests`; the
  checks are up for a rerun in single-player mode.
- [11-27-2026] (00:58:54) QST-274 on `fix/player-core-depot-change-skill-reset`: the login
  refresh skips, in co-op mode, a single-mode main's step marked `isRefreshSingleModeOnly`, as
  official 3.4 `internalRefreshQuestProgress`. No 7.2 quest binout key matches the official rows,
  so the flag is server data: `SubQuestRow.is_refresh_single_mode_only` is set from a
  `Server/QuestAccept.json` row's `isRefreshSingleModeOnly` (default off) and no pack row carries
  it yet (079#quest-single-mode-refresh-flag). Tests seen failing first; the in-game check under
  QST-274 waits on that data, not run.
- [11-27-2026] (01:44:06) From 080 (B1): main 1013's `QUEST_CONTENT_ITEM_LESS_THAN_BARGAIN`, the
  only use in the 7.2.0 pack, has its handler (QST-259), so the startability gate admits 1013 and
  101301 accepts once 1014's 101407 finishes; QST-88 is built, its in-game checks not run.
- [11-27-2026] (04:27:51) Accepting a step under a finished repeatable parent no longer reopens
  it: official `internalAcceptQuest` creates a parent only when absent and otherwise just clears
  its child states, and a rerun cancels or resets the parent first. With the commission entrance
  rows, a Fontaine commission's step waiting on its finish step (2401507, 2402107) had restarted
  mains 24015, 24016, 24017, 24020 and 24021 (QST-205; test
  `a_step_waiting_on_the_finish_step_leaves_with_its_finished_repeatable_parent`, seen
  failing first). Its in-game check is not run.
- [11-27-2026] (04:47:22) Parent finish removes every config child (the main's sub quests, or a
  random parent's rolled steps), not only the steps live at finish time, as official
  `internalFinishParentQuest` over `child_quest_list`: the step a post-quest accept queued behind
  the finish op had stayed live under the finished parent (QST-205; test seen failing first).
- [11-27-2026] (05:17:36) A parent fail or cancel removes every config child (the main's sub
  quests, or a random parent's rolled steps), not only the steps live when it runs, as official
  `internalFailParentQuest` and `internalCancelParentQuest` over `child_quest_list`, in plain FIFO
  order: a cancel run inside a drain with an accept of the same main queued behind it had left the
  accepted step under no parent (QST-9; tests
  `a_step_accepted_behind_a_cancel_leaves_with_the_cancelled_parent` and
  `a_post_accept_queued_behind_a_parent_fail_still_reads_the_finished_step`, seen failing first).
  No in-game check: the client cannot show the queue order.
- [11-27-2026] (05:17:36) Checked, not changed: a GM accept of a step whose main is finished and
  not repeatable stays refused. Official `acceptQuest(is_force)` skips `canAcceptQuest`, but both
  its callers refuse first: GM `QUEST ACCEPT <id>` on any parent in state `FINISHED`, and
  `forceAcceptQuestByMUIP` on a finished non-repeatable one. Left open: official GM also refuses a
  finished repeatable parent and skips the single-mode check, and a coop start point forces its
  accept with no parent check at its call site; ours accepts the first and checks the other two.
- [11-27-2026] (14:53:48) A quest state or quest var content update tries only the steps that can
  read it, as official `updateQuestContentProgress` reads `event_quest_map_`: the steps whose
  `QUEST_STATE_EQUAL` or `QUEST_STATE_NOT_EQUAL` content names the quest, or the main's own steps
  for a quest var (official `onQuestVarUpdate`), plus every rolled random step, whose rows the
  tables lack. Every other content handler returns nothing on those two events, which a test
  pins. Other events still try every unfinished quest. Found on the co-op return login (030,
  same date).
- [11-27-2026] (21:00:10) From 009 (`docs/proto-v72-field-audit-7`): the 7.2 client's quest proxy
  settles the progress lists, and the 11-26-2026 (18:21:55) reading is reversed. `Quest` carries
  `finish_progress_list` at 10 and `fail_progress_list` at 11, and `QuestProgressUpdateNotify`
  carries the finish list at 6 and the fail list at 10, which the 4955 handler stores in the
  proxy's `_finishProgressList` and `_failProgressList`; 7.2 keeps the lacked NPC list in a nested
  message, not at `Quest` 10. v72 now maps all four, so the fail counts the server already fills
  reach the client in both messages, as official 3.4 sends them, and the human question "Quest
  fail counts on 7.2" no longer has a premise (PRO-92, QST-209).
- [11-27-2026] (22:21:02) `fix/proto-v72-field-recovery-batch-445` (009): `ChapterStateNotify` 8 and 11 retried from the handler's deferred
  path; it only replays the notify, so no reader of either uint32 exists and PRO-164 stays blocked.
- [11-28-2026] (08:00:09) `fix/player-quest-no-reaccept-after-parent-finish` (L25-3, QST-284):
  after commission 24007 finished, 2400702 was accepted again and the main stayed open past a
  relog. The lifecycle matches official 3.4, so no server change. `canAcceptQuest` and
  `tryAcceptQuestByCond` skip a finished parent only when it is not repeatable;
  `internalFinishParentQuest` records the child states, then removes every config child with log
  type 1, whose `internalRemoveQuest` runs `triggerPostQuest`; `getQuestState` reads a removed
  child from the record. So the removal of 2400701 queues its post quests 2400702 to 2400705
  behind the removals, 2400702's seed row (`STATE_EQUAL [2400701, 3]` alone) holds, and its
  accept clears the record, which leaves 2400703 to 2400705 out. Official keeps a commission shut
  through its rows: each of its 1,757 rows of a step of a commission main (one a quest daily task
  names) also carries that task's `DAILY_TASK_START`, false once `NOTIFY_DAILY_TASK` in the end
  step's finish execs has finished the task, before the parent's removals run. The seed's 168
  `FanSeed` and 161 `Inferred` rows over 44 post-3.4 commission mains (21033, 21034, 21036, 24000
  to 24023, 25018 to 25022 and 25025 to 25036) lack it; 080 names the pack rule they need. A
  same-day login would reopen such a main the same way (`tryAcceptQuestByCond` over a repeatable
  parent's children reads the same record) and the same rows close it; the login rollback reaches
  only mains with a live step. Unit tests pin both shapes:
  `a_finished_commission_whose_steps_wait_on_its_task_accepts_none_again_past_a_relog` and
  `a_finished_commission_whose_steps_wait_only_on_its_entrance_accepts_the_first_again`.
- [11-28-2026] (09:10:40) Coverage sweep of the 13 open items against main
  (`docs/plan-sweep-046-042-026-023-058-053-044`). No GAP, so no code changed.
  - STALE, the 12 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under QST-1 to QST-110, ACC-73 and PLT-201, where their state lives (none was run in
    this task). Two copies had drifted from the built design: the 7.2 quest log has no completed
    tab (QST-21 blocks on a screen that lists finished quests), and random quests come from the
    scene encounter, not an entrance (QST-16). The list now names the catalogue features.
  - DONE, `random.rs`: `crates/open-shen-player-quest/src/random.rs`, its eleven tests (QST-16's
    unit tests); the pattern group templates stay on 079 "Random tasks and encounter quests".
- [11-28-2026] (15:50:44) `feat/protocol-field-meaning-recovery` (PRO-164): 009 mapped
  `ChapterStateNotify.need_begin_time` 8 and `need_player_level` 11 from the 7.2 client, so
  `send_chapter` now names the level lock as official `Chapter::notifyChapter` does. Design: on
  `UnableToBegin`, a chapter row whose `need_player_level` exceeds the player's level fills
  `need_player_level` (`is_limit` set, the row's level); any other state, or a met level, leaves
  it out. Not built: the begin time lock (the pack's six `needBeginTimeStr` dates are all in the
  past, the latest 2024-07-01, so official's `now < need_begin_time` never holds) and the
  activity pre-open level (`inActivityNeedPlayerLevel`, as `can_start_parent` already skips it).
  Unit tests `an_under_level_chapter_names_the_level_it_needs` and
  `a_begun_chapter_names_no_requirement`, seen failing first; in-game check under PRO-164, not run.
- [11-28-2026] (16:45:27) `feat/protocol-field-meaning-recovery` review fixes (PRO-164): checked
  `send_chapter` against official `Chapter::notifyChapter` once more: the level lock is set only
  on `UnableToBegin`, only when the row's `need_player_level` exceeds the player's level, as
  built. New unit test `an_unable_to_begin_chapter_whose_level_is_met_names_no_level_lock`, seen
  failing on a mutant that always names the lock. The PRO-164 in-game check now asks for the
  second window the 7.2 client opens for 11's bool (009 entry of the same time), since the notice
  dialog works out its Adventure Rank line itself.
- [11-28-2026] (18:13:18) From 080 (human answer 2026-11-28): accept rows from server-only data
  take the new `OverlaySource::Recorded`; no quest rule reads it, and an older server refuses a
  pack carrying it.
- [12-02-2026] (13:20:15) `feat/player-quest-table-readers`: three tables official 3.4 reads and
  main did not. Design, each from official 3.4:
  - Chapter pre-open (QST-296): `ChapterRow` gains `activity_id` (official `related_activity_id`)
    and `in_activity_need_player_level`. `chapter::is_pre_open` is official `isChapterPreOpen`: the
    chapter is in `QuestBook::pre_open_chapters`, or its activity is open (`WorldReads::
    activity_open`, official `isActivityOpen`; the game seam fills it from feature-activity's
    records, no plugin reads no). `chapter::need_level` takes `in_activity_need_player_level` for
    a pre-open chapter, else `need_player_level`; `can_start_parent`, the `ChapterStateNotify`
    level lock and the story quest unlock (8005) read it. An accept records the chapter in
    `pre_open_chapters` after the quest is placed, before it starts (official
    `tryRecordChapterPreOpenByQuestId`); the set is saved (`QuestCompBin.pre_open_chapters` 6).
    `PERSONAL_LINE_UNLOCK` holds for an unlocked line or a pre-open chapter of the step's main.
    Official `refreshActivity` ends with the `PERSONAL_LINE_UNLOCK` accepts, so the game seam
    turns feature-activity's `ActivityStarted` into `QuestTrigger::ActivityStarted`, which re-runs
    them. Official runs the quest login before the activity one, and so do the plugins: a record the
    login refresh opens reaches the quest through that same event, after the quest's login pass.
    Unit tests in `chapter.rs`, `personal_line.rs` and `persist.rs`; in-game checks under QST-296.
  - Quest resource collections (QST-295): `QuestResCollectionExcelConfigData` loads its `id`
    (official also loads `is_forbid_delete`, which no code uses), `MainQuestRow` gains `res_id`, and `QuestTables` indexes the
    mains of each collection (official `parent_quest_res_collection_map`).
    `api::finished_res_collections` is official `getAllFinishQuestResCollection`: a collection
    whose mains have each finished once; one no main names never is. Unit tests in `api.rs` and a
    pack test. Official hands the list to `GetPlayerTokenRsp.finish_collection_id_list` through a
    summary the game saves beside the player and dbgate reads at the token. The game's player
    save sends it in `SavePlayerReq.finish_collection_id_list` (`save::row_summary`), dbgate keeps
    it in the player row's `finished_res_collections` and answers it at the uid lookup (029), and
    the gate copies `GetPlayerUidRsp.finish_collection_id_list` into the reply (027).
  - `RandomQuestRow.exclusive_npc_priority` loads (QST-297). Official copies it onto the random
    step's config and reads it only in `internalUnregisterResource`'s order of the steps waiting
    on a freed exclusive NPC (lower first). Not built: exclusive NPC and place occupancy. The
    steps' `exclusiveNpcList` and `sharedNpcList` are missing from the 7.2 rows; official 3.4 data
    holds them (the shared list empty on every step) and they will be seeded into the pack, so
    QST-297 waits on the occupancy code only (079 "Random tasks and encounter quests", dated
    line).
- [12-02-2026] (21:22:14) `feat/player-quest-exclusive-npc-occupancy` (QST-297): exclusive NPC
  occupancy after official 3.4's `PlayerQuestComp`.
  - `RandomQuestRow` reads `exclusiveNpcList` and `sharedNpcList` as official's text (comma
    separated ids or `{Name}` placeholders, filled and split on `,` at the main's accept, official
    `replaceElemContent` and `splitToList`); an id list reads as the same text, an absent column
    as empty, so the 7.2 rows load unchanged until the pack carries the 3.4 lists. A bare id reads
    as that id, `null` as empty.
  - `occupancy.rs`: `Occupancy` is official `occupied_npc_map_` and its place twin (NPC or place to
    the started steps holding it, each NPC holder with its main, `registerOccupiedNpc`,
    `unregisterOccupiedNpc`); `is_npc_occupied` is `isNpcOccupied(npc, quest)` and
    `all_npcs_free_for` is `checkIsQuestNpcAllAvailable` over a step's exclusive and shared NPCs.
    Official `getNpcOccupiedQuest`: the NPC is free when the asking step has no position for it;
    otherwise a holder of another main occupies it when the NPC is daily, or when one of the
    holder's positions shares a scene (not 0) and root with one of the asker's and lies under
    `CONST_VALUE_NPC_CONFLICT_DISTANCE` on the plane. A holder of the same main never does.
  - `NpcFacts` carries what that check reads outside the map, which player-quest does not load:
    `NpcExcelConfigData.isDaily` and the const (both in the 7.2 rows), and official
    `getNpcConfigPostion`, the step's NPC positions from its main's share config `quest_data`, a
    random main's own NPC data, else a daily NPC's scene born positions. The wiring fills them.
  - `waiting_order` is `internalUnregisterResource`'s candidate comparator: a step of the freeing
    main's series first, then one with exclusive places, one with exclusive NPCs, one of the
    freeing main itself, the lower `exclusive_npc_priority`, the earlier accept time, the lower
    quest id. Official collects the candidates from every unstarted step listing a freed NPC or
    place, exclusive or shared, then starts each that `canStartQuest` allows.
  - Not built: filling the lists at a random main's accept (`random.rs`), registering at a step's
    start, releasing at its finish, fail or removal (`tryRollbackSharedQuests` re-accepts the
    shared steps of an unfinished one) and starting the waiting steps in the order above. The
    start order is unsettled: official queues each allowed candidate (a step without exclusive
    NPCs queues the rest of the set with it) and starts the queue back to front through
    `startQuestImm`; whether the operator queue then runs it front to back needs the operator's
    drain read, so the wiring waits on that read too.
  - Unit tests in `occupancy.rs` and `random_quest.rs`; the in-game check under QST-297 waits on
    the wiring and the pack seed.
- [12-02-2026] (22:40:00) On `feat/dbgate-finished-res-collection-column` (QST-295): the game's
  player save carries `finished_res_collections` to dbgate, which stores it on the player row and
  answers it at the uid lookup, so `GetPlayerTokenRsp.finish_collection_id_list` is filled (029).
  The in-game check under QST-295 stays open.
- [12-02-2026] (23:22:00) `feat/player-quest-exclusive-npc-wiring` (QST-297): the exclusive NPC
  occupancy wired into the random steps after official 3.4's `PlayerQuestComp`.
  - Design: `random::build` fills each step's `StepNpcs` (exclusive and shared ids, priority) from
    its row (`replaceElemContent`, then `splitToList` on `,`; a piece that is no id fails the roll,
    as official fails `initChildQuestConfig`). `random::steps_naming` is official
    `exclusive_npc_quest_map_` and `shared_npc_quest_map_`, read off the live random parents, so a
    removed parent leaves both. `HeldNpcs` (runtime, on the player) keeps the `Occupancy` map and
    the NPCs each started step registered.
  - `start` (official `internalStartQuest`) leaves a step `Unstarted` while one of its NPCs is
    occupied (`checkIsQuestNpcAllAvailable` in `canStartQuest`), and registers its exclusive NPCs
    right after the list update (`Quest::onStart`). `trigger_post` queues `UnregisterResource` for
    a step with exclusive NPCs after its accepts and cond-meet check (`triggerPostQuest`), so a
    sibling step takes the freed NPC before another parent's, and a finish, a fail and a parent's
    removal all release; a rollback's removal frees them without starting anyone
    (`unregisterOccupiedResource` with `is_by_remove`).
  - `UnregisterResource` (official `internalUnregisterResource`): nothing while the step still
    runs; otherwise its NPCs are freed and every unstarted random step naming one of them is
    sorted by `waiting_order` (`same_series` is `isSameParentQuestSeries`: two fixed mains of one
    nonzero series). Each step that may start is queued, and the first startable one without
    exclusive NPCs queues itself and every later candidate. Official then calls `startQuestImm` on
    the list back to front; it puts each `Start` op at the queue's front and the operator drains
    from the front, so the list runs in order ahead of the ops already queued (`ops::push_front`).
    Official's list can name a step twice; each runs once here, the repeat being a no-op.
  - NPC facts (official `getNpcConfigPostion`): the NPC's points in the share config `quest_data`
    of the step (a random step's read under its template row and main, the only per-main NPC data
    a random main has), `NpcRow.is_daily` (`NpcExcelConfigData.isDaily`) and
    `CONST_VALUE_NPC_CONFLICT_DISTANCE`. Not built: a daily NPC's scene born positions (official
    `findNpcBornConfig`); `SceneNpcBorn` is client data the pack holds, but its loader keeps only
    the groups' suites, so such an NPC reads as free.
  - Not built: `tryRollbackSharedQuests` and the occupancy of fixed quests. Official reads both
    from `QuestExcelConfigData`'s own `exclusiveNpcList` and `sharedNpcList` (the static
    `findSharedNpcQuests` index), which no random step enters and the quest rows do not load.
    `notifyOccupiedQuest`, official's queued notify after the release, is not built either.
  - Unit tests in `occupancy.rs`, `random.rs` and resources' `npc.rs`; the in-game check under
    QST-297 waits on the steps' NPC lists (079 "Random tasks and encounter quests").
- [12-03-2026] `feat/player-quest-parent-cancel-execs` (QST-9), official 3.4: the share config's
  `cancel_action.SERVER` is read into `ParentQuestScript.cancel` (`QuestScripts::cancel_execs`),
  and `drop_parent` runs it on the cancel of a live parent, after the state is set and before the
  parent update, as official `ParentQuest::cancel`. A fail, a finish and a finished parent's
  cancel run none. The existing release steps after it are unchanged. Tests
  `cancelling_a_parent_runs_its_cancel_execs_before_telling_the_client` and
  `finishing_or_failing_a_parent_runs_no_cancel_exec` (player-quest), the read in game's
  `a_share_config_reads_every_list_under_its_quest`; the in-game check under QST-9, not run.
  `finish_action` and `fail_action` stay unread.
- [12-03-2026] `feat/player-quest-shared-rollback` (QST-297): fixed quests' exclusive NPCs and
  places, `tryRollbackSharedQuests`, `notifyOccupiedQuest` and a daily NPC's born positions, after
  official 3.4's `PlayerQuestComp` and `JsonConfigMgr`.
  - Design, resources: `SubQuestRow` reads official `QuestExcelConfigData`'s `exclusiveNpcList`,
    `sharedNpcList`, `exclusivePlaceList` (id lists) and `exclusiveNpcPriority`; the 7.2 rows
    carry none, so `Server/QuestAccept.json` may carry the same four, written onto a sub quest
    whose own lists are empty (all four from one source). `QuestTables` builds official
    `findExclusiveNpcQuests`, `findSharedNpcQuests` and `findExclusivePlaceQuests`
    (`exclusive_npc_quests`, `shared_npc_quests`, `exclusive_place_quests`). `NpcBornGroups` also
    keeps each born entry's NPC (`_configId`), room and position, which official
    `rewriteNpcBornConfig` indexes by NPC across the scene files.
  - Design, player-quest (`occupancy.rs`): `quest_npcs` is official `findPlayerQuestExcelConfig`'s
    lists, a random step's filled ones or a fixed row's, places included (`StepNpcs.places`).
    `Occupancy` keeps each place holder's main: official `getPlaceOccupiedQuest` counts a holder
    of another main only. The start gate checks places, then NPCs (`canStartQuest`); a start
    registers both; `UnregisterResource` frees both and takes candidates from the static indexes
    as well as the live random steps, with `place_exclusive` set from the candidate's places.
    `tryRollbackSharedQuests` runs after a start that leaves the quest unfinished, before
    `triggerPostQuest`: every unfinished quest whose `sharedNpcList` names one of the started
    quest's exclusive NPCs is removed (official reason 5, which triggers its post quests and
    tells the client) and accepted again, then the cond-meet check reads them. Stricter than
    official, which has no guard: each restart carries the chain of starts that led to it, and a
    start skips a sharer already in its own chain (`ops::claim_rollbacks`), so a self or mutual
    share ends instead of looping, while two loop-free chains meeting on one quest still roll it
    back twice, as official. `triggerPostQuest` queues `NotifyOccupied` with the ended quest's
    exclusive NPCs and places right after `UnregisterResource`; it resends
    `QuestListUpdateNotify` for every unstarted quest of the three static indexes naming them, in
    official order (places, then each NPC's exclusive and shared quests). `npc_spots` (official
    `getNpcConfigPostion`): the step's share config entry for the NPC when it has one, even with
    no placed point; otherwise a daily NPC's born positions.
  - Tests: the place gate and the notify list as plain functions, the born fallback as a plain
    function, the shared rollback with its self and mutual guards and two converging chains,
    the load's hold reset, a fixed step waiting on a held NPC or place and the notify through the
    harness; resources tests for the row columns, the overlay fill, the indexes and the born
    entries. In-game checks under QST-297.
  - A load drops any earlier holds, then holds every unfinished quest's NPCs and places again
    (official `emplaceQuest`), so a relog keeps a fixed step's hold; random steps are never saved.
  - Data: the 7.2 quest data holds none of the four columns, so every fixed list reads empty
    until the pack seeds them from official 3.4 data through `Server/QuestAccept.json`
    (079 "Quest accept data", dated line); empty lists are the neutral fallback, nothing held and
    nothing waiting. The live pack carries no `BinOutput/Scene/SceneNpcBorn`; the 7.2 client
    holds those files (client recovery for the pack build), so until then a daily NPC without a
    share config entry still reads as free.
  - Not built: the quest's lacking NPC and place lists (official `calcLackingNpcList`,
    `calcLackingPlaceList` and `GetQuestLackingResourceReq`), which `notifyOccupiedQuest`'s
    resend exists to refresh; the resend goes out without them.
- [12-03-2026] `feat/player-quest-parent-execs` (QST-9), official 3.4: the share config's
  `finish_action.SERVER` and `fail_action.SERVER` are read into `ParentQuestScript.finish` and
  `.fail`, and `QuestScripts::end_execs(main, end)` replaces `cancel_execs`. `finish_parent` runs
  the finish execs after the quest vars are zeroed and before the parent update, as official
  `ParentQuest::finish`; `drop_parent` runs the fail execs where it ran the cancel execs, after
  the state is set and before the parent event and update, as official `ParentQuest::fail`. Both
  run as quest 0 inside the queued parent op, so after the child's own finish or fail and its
  list update. Each end runs only its own list. The parent cancel execs were already built
  (entry above). No 7.2 pack main whose step fails its parent holds fail execs, so the fail
  check stays a unit test. Tests `finishing_a_parent_runs_its_finish_execs_before_telling_the_client`,
  `failing_a_parent_runs_its_fail_execs_before_telling_the_client` and
  `each_parent_end_runs_only_its_own_execs` (player-quest), the read in game's
  `a_share_config_reads_every_list_under_its_quest` and `the_real_pack_share_configs_all_read`;
  the in-game check under QST-9, not run.
- [12-03-2026] (02:00:07) Design on `feat/player-quest-lacking-resource` (QST-297):
  `GetQuestLackingResourceReq` after official 3.4's `onGetQuestLackingResourceReq` and
  `PlayerQuestComp::calcQuestLackingResource`.
  - Official echoes `quest_id`, then reads the quest's own `QuestExcelConfigData` row, whatever
    the player's state of it (unaccepted, unstarted, running or finished); a quest with no row is
    -1 with empty lists, otherwise 0. A random step's run-time id has no such row, so it is -1.
  - The NPCs come from the row's `sharedNpcList`, then its `exclusiveNpcList`, each checked with
    `getNpcOccupiedQuest(npc, quest)`; a held NPC is pushed to `lacked_npc_list` and
    `lacked_npc_map[npc]` is the holding quest. Then each `exclusivePlaceList` place through
    `getPlaceOccupiedQuest`, into `lacked_place_list` and `lacked_place_map`. An NPC on both lists
    is listed twice, the map keeping one entry.
  - The holder is the first quest of the held set, in id order, that occupies it for the asker:
    `Occupancy::npc_holder` (another main, daily or near, as `is_npc_occupied`, which becomes
    `npc_holder(..).is_some()`) and `Occupancy::place_holder` (another main). `Occupancy::lacking`
    is the pure walk over a `StepNpcs`; `occupancy::lacking` reads the row and the player's holds.
  - The handler sits in `occupancy.rs`. Tests: `lacking` as a plain function (free resources give
    nothing, a held NPC and a held place are listed with their holder, the same main lists
    nothing, shared before exclusive); the handler through the harness (a waiting step lists the
    holder, an unknown quest is -1 echoing its id). The send is an in-game check under QST-297.
  - On the 7.2 client (not built here, the protocol repository is outside this change): the
    version dump holds `GetQuestLackingResourceRsp` on 1667 with `quest_id` at 7 and `retcode` at
    4, and the four lists moved into a nested message at 13 (lists at 1 and 3, maps at 2 and 4,
    named by AstaPS's lacking resource info), which base has no field for; `v72/proto` maps only
    the two. The dump lacks the request; AstaPS's opcode table gives it 22110, and only the
    single-file export gives its `quest_id` a number (9), which 009 says the client must confirm
    first. Until the base schema gains the nested message and the protocol maps both, a 7.2
    client's request never arrives. The 7.2 `Quest` carries the same nested message at 13 for
    `QuestListUpdateNotify`'s lacking lists (official `calcLackingNpcList` and
    `calcLackingPlaceList` in `Quest::toProto`), also unbuilt.
- [12-03-2026] (02:25:49) `feat/player-quest-lacking-resource` (QST-297): the 7.2 mapping of the
  lacking resource request and the lists inside each sent quest, which the entry above left
  unbuilt.
  - Read statically from the 7.2 client (009 has the protocol entry): `GetQuestLackingResourceReq`
    is 22110 with `quest_id` at 9. The quest tracker sends it, at most every 3 s, only for a
    quest the client's quest module does not hold, and takes the 1667 reply whose `quest_id`
    matches; a held quest's lists come with the quest itself.
  - Base gains `LackingResourceInfo` (the NPC list 1 and map 2, the place list 3 and map 4,
    Starlight-Protocol's 6.6 and 7.0 name), `GetQuestLackingResourceRsp.lacking_resource_info`
    (7) and `Quest.lacking_resource_info` (16), both at 13 on 7.2. The flat base lists stay in
    the lock, unfilled.
  - The reply carries `Lacking::proto`, left off when nothing is held; the 7.2 client checks the
    message for null.
  - `quest_wire`, behind every `QuestListNotify` and `QuestListUpdateNotify` quest, adds an
    unstarted step's lists through `occupancy::sent_lacking`: official `calcLackingNpcList` and
    `calcLackingPlaceList` in `Quest::toProto`, for `QUEST_STATE_UNSTARTED` only, over
    `findPlayerQuestExcelConfig`'s lists (a random step's filled ones, else the row's), in the
    request's order: shared NPCs, exclusive NPCs, then places.
  - Tests (player-quest): `lacking_lists_go_out_as_lists_and_holder_maps_and_nothing_lacking_stays_off`,
    `a_waiting_step_is_sent_with_the_npc_or_place_another_main_holds`,
    `a_started_step_is_sent_without_lacking_lists`; the request's tests read the nested lists.
    The protocol's v72 goldens pin the three numberings. The in-game checks under QST-297 stay
    unticked, waiting on the fixed quests' lists (079 "Quest accept data").
- [12-03-2026] Static client pass on `fix/player-quest-talk-cond-recovery` (QST-21, QST-25,
  PRO-165), docs only.
  - PRO-165: the 7.2 client's handlers of `FinishedParentQuestNotify` (897) and
    `FinishedParentQuestUpdateNotify` (26691) run each `ParentQuest` through one reader
    (RVA `0x1346FB40`), which reads the parent's id, state, accept time, finished and random flags,
    child list, random info, key texts and its inference and quest check lists, and hands the
    parent on to three helpers that read its quest vars and sequence and two flags. None of them
    reads `time_var_map` (instance offset `0x30`), so the 7.2 client does not read the map off a
    parent update. PRO-165's extra parent send carries nothing the 7.2 client shows; it is left in
    place, since it sends nothing wrong.
  - The same reader takes the parent's repeated field 7, which the protocol repository's v72
    `ParentQuest` lacks: the parent's quest check records (059 12-03, QST-59).
  - QST-25: the 7.2 `ChapterStateNotify` (21105) handler passes the chapter id, its state and the
    inverse of `need_player_level.is_limit` to a UI helper, at once when the UI is ready and
    queued otherwise; no list screen keeps the states. Which page that helper opens is a runtime
    read.
  - QST-21: finished parents go through the reader above like any other; no static trace found a
    screen listing them. A runtime read of the 7.2 client settles both.
- [12-04-2026] Static client pass on `fix/proto-client-recovery-12-04c` (QST-21, QST-25), docs
  only.
  - QST-25: the UI helper (RVA `0x10A91400`) opens no page. It builds a UI trigger interaction
    (type 15) whose UI name is picked per state (1, 2 and 3 each have their own) and whose text
    is the chapter's title, and runs it: a title card shown as the notify arrives. In state 2 it
    also posts UI event 653 for one configured chapter. QST-25's check now looks for the end card
    as the last quest finishes, with no relog.
  - QST-21: no static trace ties a page to finished parents. The candidates are the Archive's
    codex quest page (setup RVA `0x75B44C0`, update `0x75BACC0`) and the two quest review pages
    (V2 setup `0xE587500`; v1 setup `0x77216F0`, update `0x7722F80`); the waiting line names the
    runtime read.
- [12-04-2026] (06:04:38) on `fix/multi-coop-join-stall` (R-1, 033's progress): `SubQuestRow`
  reads the step's `banType` as `ban_type: Option<QuestBanGroup>`, and `SubQuest` carries
  `client_mp_ban`, set beside `mp_block` at accept and at load (runtime only, not saved), so 033's
  opt-in apply refusal walks the book as the `isMpBlock` check does. Tests
  `a_sub_quest_reads_its_ban_group_and_none_without_one` and
  `a_loaded_quest_carries_whether_its_row_has_a_ban_group`, seen failing first.
- [12-04-2026] (21:02:18) on `fix/game-quest-rewind-restore` (B-49, QST-18): a relog with 100009
  GM-accepted ran the rewind, then the re-accept refused 100009 on its accept cond (100015
  finished), so 100009 left the book. No server change: official 3.4 `internalRollbackParentQuest`
  removes a live target with a `beginExec` (100009 has one) and calls `acceptQuest(id, false)`,
  whose `internalAcceptQuest` refuses when `canAcceptQuest` fails, and `canAcceptQuest` checks
  `accept_cond`; nothing restores the saved step as it stood. QST-18's check now reaches 100009
  through its accept cond. Tests
  `a_login_drops_a_gm_accepted_rewind_step_whose_accept_conds_do_not_hold` and
  `a_login_accepts_a_gm_accepted_rewind_step_again_while_its_accept_conds_hold`, the first seen
  failing with the re-accept switched to the GM source.
- [12-04-2026] (22:16:00) on `fix/player-core-login-position`: new accounts (A16) always log in
  at 2739.7 194.6 -1711.1 in scene 3, whatever their last teleport. Not a save bug: the login
  rollback of prologue main 351 (live on rewind step 35100) moves the entry to
  `Q351PlayerRewind1` over the saved spot. Official 3.4 does the same: `tryRollbackAllParentQuest`
  rolls back every live parent with a `min_rewind_quest`, and `movePosAfterRollbackQuest` sets
  `is_move_pos_on_login_`. No server change; already pinned by
  `a_lower_mains_rewind_point_takes_the_login_before_a_later_mains_room_point`. Relog-in-zone
  checks need an account with 351 finished (or no live main with a rewind point).
- [12-05-2026] (00:24:46) On `fix/game-console-quest-finish-parent`: `force_finish_parent(world,
  player, main) -> Result<(), Retcode>`, official GM `QUEST FINISH FATHER`
  (`forceAcceptAndFinishParentQuestByGM`): `QUEST_NOT_EXIST` unless the player holds the parent
  (finished or not) and every step has a row; then each step by `order` (a random parent's rolled
  steps) gets `force_accept` with `Gate::Honour` (a held parent skips the gate; a refusal is logged
  at debug, as official ignores it), then `force_finish` unless a finish exec is
  `QUEST_EXEC_ROLLBACK_QUEST`, stopping after the first finish that leaves the parent's
  `total_finish_count` above 0. Each finish is the normal path, so the parent's own finish raises
  `ParentQuestStateChanged` and rechecks `MainQuestFinished` (074's level lock lifts on it).
  Official's GM `FINISH FATHER` passes `is_notify = false` and `FINISH FATHERV2` true; ops here
  always tell the client, so this is the V2 form. Tests
  `a_gm_parent_finish_finishes_each_step_in_order_and_raises_the_parent_finish`,
  `a_gm_parent_finish_leaves_a_step_whose_finish_rolls_back_accepted` and
  `a_gm_parent_finish_refuses_a_main_the_player_never_started` (fixture main 997), seen failing on
  `todo!()` first.
- [12-05-2026] (07:07:18) On `fix/game-console-quest-finish-parent`, review fixes:
  `force_finish_parent` returns `Result<bool, QuestError>`: `UnknownMain` (new, `QUEST_NOT_EXIST`)
  for a main with no row, `ParentNotLive` for one the player never held, `UnknownQuest` for a step
  with no row, and `Ok(true)` once a step's finish raised the parent's `total_finish_count` above
  its count before the walk, which ends the walk. Official ends it on any count above 0, so there a
  repeatable main finished before stops after its first step; here it walks on to its next end.
  Official skips the finish on `QUEST_EXEC_ROLLBACK_QUEST` (14) only, not on
  `QUEST_EXEC_ROLLBACK_PARENT_QUEST` (30). Official's forced GM accept still runs
  `internalStartQuest`'s `canStartQuest` (chapter level, NPC and place occupancy), so
  `Gate::Honour` stays. Fixture main 997 is repeatable now. Tests
  `a_gm_parent_finish_of_a_repeatable_main_finished_before_walks_on_to_its_next_end`,
  `a_gm_parent_finish_of_a_main_already_ended_ends_nothing` and
  `a_gm_parent_finish_refuses_a_main_with_no_row`, seen failing on `todo!()` first.
- [12-06-2026] (08:05:00) On `docs/client-recovery-12-06-4`, client recovery: the live pack
  (7.2.0-gacha-next) carries `BinOutput/Scene/SceneNpcBorn`, the 41 `scene<N>_npcborn.json` files
  of the 7.2 client, byte for byte as animegamedata2 holds them, so the "live pack carries no
  `SceneNpcBorn`" line above is stale. A daily NPC no share config places now reads its born
  positions; QST-297's daily NPC check no longer waits.
- [12-06-2026] (17:45:00) QST-18 enter-dungeon points on `feat/quest-partials`, test-first, as
  official 3.4 (Design, "Quest scripts"): `transmit_points_enter_dungeon` is read into each
  quest's `enter_dungeon_points`, `QuestScripts::enter_dungeon_point` finds one in `quest_data`,
  and the seam's `PlayerEnterDungeonReq` enters at the point `enter_pos_info` names while the
  quest's parent runs (`getEnterPosFromQuestConfig`), refusing any miss with `FAIL`. The parent
  finish, fail and cancel actions QST-18 listed as missing were already built under QST-9, so
  QST-18 is complete. The pose is placed at the entry (placed form, else the dungeon scene's
  dummy point); the 7.2 pack holds both forms. Each new test was seen failing first.
- [12-11-2026] (16:21:59) C-58 design, on `fix/player-quest-leave-scene-loop`. `LEAVE_SCENE`
  keeps its start refresh: official 3.4 `refreshProgress` sets it on both lists when the player
  stands in another scene, so 801101 accepted outside 20180 fails at once.
  The loop is ours: the rollback to 801113 removes 801101, and the start of 801113 reruns the
  main's accepts (`quest_var_changed`), whose 801115 cond still holds, so 801101 is accepted,
  fails and rolls back again until the drain cap.
- [12-11-2026] (17:05:00) C-58 narrowed after review. A blanket hold on every step a rollback
  removed failed stranded 10003's 1000310 (re-accepted as a post quest of 1000315 finishing at
  its start) and 8011's 801103 (fails on entering the own world, an event, and is re-accepted
  by 801114's start). Now `run_start` asks `rolls_back_at_start` before the start refresh: when
  the refresh would settle the step and the settling exec list holds a `ROLLBACK_QUEST`, the
  step goes into `QuestOps.start_rollbacks` for the drain, and a `Cond` or `PostQuest` accept of
  it whose conds hold is refused (`QuestError::StartRolledBack`; the post form closes the loop
  where the rollback target finishes at its own start and accepts the step as its post quest). Each refusal also lands in
  `QuestOps.start_refused`, which outlives the drain (not saved: a login rederives it); every
  `EnterScene` and `TransferFinished` trigger takes the set and accepts each step of a live
  parent whose start would no longer roll back, keeping the rest. The finish form is covered
  too: 4006814 (`LEAVE_SCENE` 20133 in an OR finish) and 7310205 to 7310211
  (`GADGET_STATE_CHANGE`) finish at start into a rollback whose accept still holds; every other
  finish-exec rollback in the pack either can't finish at start or loses its accept cond to
  the rollback (7107806's target resets the time var it reads). Tests, `lifecycle`: the 8011
  loop drain (one fail), the next drain in 20180, a scene entry outside 20180 then in it (the
  retry), 801103's event fail and 10003's post quest retry; the last three were seen failing
  on the blanket hold. Later: the post quest loop test (seen failing on the `Cond`-only refusal),
  the retry on `TransferFinished` and an entry whose main finished. Not unit tested: the
  client's view (QST-87, 8010 to 8012 checks).
- [12-12-2026] (03:05:48) Design, on `fix/player-quest-open-state-execs`: open states that GM
  quest jumps skip, and the saves those jumps left without them.
  - Lasting open states (resources `QuestTables::lasting_open_states`, built at load): states
    every `SET_OPEN_STATE`, `_V2` or `BATCH_SET_OPEN_STATE` in the pack's finish, fail and begin
    execs writes with one value, never 0. In the 7.2 pack: 1, 2, 8, 5002, 5004, 5308, 5310,
    5801-5803, 6605, 7001, 7008, 7009, 7055, 7058. Only these are replayed: a toggled state
    (6303, 6308-6310) or one set to several values (6001: 1, then 2) would come out wrong.
  - `QuestTables::first_end_order`: the lowest order of a `finishParent` step whose finish
    doesn't `ROLLBACK_QUEST`.
  - `force_finish_parent` finishes steps through `force_finish` as before. Once the main ends,
    each step ordered before its first end that is neither finished nor failed, rollback steps
    aside, gets its lasting states through `open_state::set`. No other exec runs: the data has no
    open state or flyable exec after an end step, and the steps there are other branches and fail
    paths (group re-registers, `ROLLBACK_PARENT_QUEST`). Main 353's 35311 is its own end step, so
    the walk finishes it and this pass changes nothing there; it covers a step before the end
    that the walk left waiting (its chapter level, an occupied NPC).
  - Login (`lifecycle::restore_finished_open_states`, before `refresh_on_login` so its accepts
    see the states): each lasting state never stored (`OpenStates::is_set`) is stored again
    through `open_state::set_on_login`, no change notify and no event, so the burst's
    `OpenStateUpdateNotify` carries it. A step counts when its main is finished and it is
    ordered at or before the first end, or its main runs and it is recorded finished.
  - GM `openstate reset` now stores each state it closes at 0, so the login repair leaves it
    closed.
  - 30904's `SET_OPEN_STATE 7,0` sent nothing: `store` compared against 0 for an unset state,
    but the client shows an unset `defaultState` row (7) as open. It now compares against 1 for
    those, so the close is sent, and it stores every written value, changed or not.
  - Unit tests: resources, the lasting set from mixed execs and the first end past a rollback
    end; player-quest, a finish-parent past fixture main 981's step waiting on its chapter level
    (the shape of 5034's 503405 before its end 503406) opens only that step's lasting states,
    runs none of its other execs and none of the step after the end; the login stores a finished
    main's unset lasting states without a notify, keeps a stored 0, and for a running main takes
    only steps recorded finished; player-core, closing unset 7 sends 7:0 and stores it, `reset`
    stores what it closes at 0. In-game (QST-217, ACC-329): a save missing state 2 gets it at
    the next login, 5034's 5308 and 5310 stay closed after `openstate reset`; the 353
    finish-parent check covers the walk only.
- [12-12-2026] (21:41:24) Design on `fix/game-quest-relog-position` (RC smoke on uid 100000075:
  Dragonspine step 800308, Paimon's talk at the domain entry, offered again after every relog).
  800308 accepts on 99902 alone (3.4 row too) and nothing accepts on it, so once it finished it
  was 8003's highest-order live rewind step with no live step after it; the login rollback took
  the begin exec deviation and removed and accepted it again (both login bursts show it state 2
  with `accept_time` the login second), so the client offered Paimon's talk again.
  - The deviation now applies only when it undoes something: a target that is `Finished`, has no
    begin exec and has no live step after it stays as it is (vars and the rewind move still
    run). 357's domain case (a live 35722 past 35721) and 39401 (a begin exec) are
    unchanged.
  - Tests (`lifecycle.rs`): `a_finished_rewind_step_with_no_begin_exec_stays_finished_through_a_relog`
    (seen failing first); `login_drops_a_rewind_step_whose_conds_no_longer_hold_before_accepting_its_next`
    and `the_login_rollback_runs_before_the_login_accepts` move to the `REWIND` fixture, which
    has a begin exec as 39401 does. In-game: QST-314.
- [12-12-2026] (22:05:00) Review fix on `fix/game-quest-relog-position`: the rule above applies
  only to the login rollback (`QuestOp::LoginRollback`, pushed by `rollback_all`). An exec's
  `ROLLBACK_QUEST` and the GM rollback still accept a finished target again, so loops such as
  77191's (7719107 and 7719115 to 7719119 rolling back to 7719102 after a first round removed
  7719106) re-offer the step. Test: `an_in_play_rollback_accepts_a_finished_target_with_nothing_after_it_again`
  (seen failing first).
- [12-23-2026] (22:55:00) Quest share configs (QST-18, QST-82): the pack now carries the 7.3
  client's own 4,151, where it had 2,882 of the 7.1 era. Of the 74 mains with an `ENTER_DUNGEON`
  step and no config, 51 name an enter-dungeon point the server refused with `FAIL`, 15 enter only
  through an entrance (no quest in the request) and 8 (25001 to 25015) have no config on the client
  either, so it asks for no point. Every `QuestTransmitReq` and enter-dungeon call read from the
  client's quest scripts finds its point, except 703419, whose entry is empty on the client too, and
  7701612 to 7701615, which no main has. No born-point fallback was built: a missing config stays `FAIL`, as official 3.4 answers.
  - What the 1,269 new configs do unasked: 126 carry cancel execs, none finish or fail execs; 12
    steps (600707, 600721, 600725, 600918, 700918, 701508 to 701510, 4024514, 7726005, 7726006,
    7726008) gain a rewind point outside a dungeon, where a login rollback puts the player, as for
    any main. Only 7 more pairs of mains can wait on each other for an NPC (2,424 before).
  - A relog inside a quest dungeon returns to the entrance, the step rolls back to its entry step,
    and the quest leads in again. A rewind point inside a dungeon moves only a player still there.
- [12-24-2026] (00:10:00) The gate blocks less (Design, "Startability gate and the validation
  command"; QST-85 to QST-87). On the 7.3 pack 331 of the 1,348 blocked mains start; 976 of the rest
  lack their first step's accept data, 36 have no steps, 4 wait on a cond or content with no
  handler, and `HoldsPlayer` keeps 77260 (the clock locked at 7726005, 7726010 out of reach).
  - Login, with the quest plugin alone: a fresh account gains no shown quest, only the hidden mains
    21011 and 71013, both on official rows. An account that finished every main the old gate let
    through gains 40 shown mains at once, each on a cond of its own.
  - Old saves: an accept reads a finished main's steps from its record (`QuestBook::state`), so a
    main past its conds starts at the next login, as 303's statues did. The gate only ever adds an
    accept: it is not asked about a live parent, so nothing live is failed or rolled back.
- [12-24-2026] (01:10:00) Arrival steps, not official. A step with no finish content whose guide
  marks a place (`QUEST_GUIDE_LOCATION`, 35 steps of the 7.3 pack) finishes as the player gets
  there instead of as it starts, which would skip the walk. This frees 21 mains. The place and its radius are
  the guide's; a radius of 0 or none reads as 10 m, an agent pick. The quest range the leave
  contents use gains an edge: `RegisterQuestSceneRange { edge: Reach }`, reported once by
  `QuestTrigger::ReachQuestPlace`. A guest arriving, or a host with a guest on a single-mode quest,
  finishes nothing, as with every content (`held_back`), and the place is registered again. A place
  no dummy point resolves is only warned about; all 35 resolve. The gate's one block on `NoFinishData` is gone with it. Tests
  `a_step_that_guides_to_a_place_finishes_as_the_player_gets_there`,
  `reaching_a_quest_place_emits_once_and_drops_it`. In-game: QST-85.
- [12-24-2026] (04:54:17) A step with no finish content whose finish exec is
  `ROLLBACK_PARENT_QUEST` is refused by every accept but a GM's and a coop point's. It would end
  as it starts and restart its main for good. Main 75275 is the only one with the shape: 7527502 to
  7527509 stand for its eight talkers, and 7527510, which hears a talk with any of them, is the
  step that is played and restarts the main. The gate kept 75275 shut before it let mains with
  gaps start. A step guiding to a place is not refused, since it waits for the player. Tests
  `a_step_that_would_restart_its_main_as_it_starts_never_starts` and, on the pack,
  `a_main_whose_empty_steps_restart_it_waits_for_its_talk`. In-game: QST-85.
- [12-24-2026] (05:21:19) A login no longer takes a running step whose accept conds fail now. A pack
  update can change the conds of a step under the player on it: between two 7.3 packs 103 rewind steps
  did, 34 of them switched off and 44 onto a quest var, an item or a step the player never needed. The
  login rollback removed such a step, and any step after it, and accepted the rewind step again
  unforced, so the main was left with nothing live and nothing to start it again.
  - Neither is official, whose `internalRollbackParentQuest` removes the target and accepts it unforced.
    It only resets the progress of a target with no begin exec, in a branch it logs as unexpected. Its
    data doesn't change under a player's feet.
  - At login the rewind step is accepted past its conds while it, or a step after it, is unfinished.
    39401's save has neither (39401 finished, 39404 failed), so it is still dropped. A rewind step a GM
    accepted past its conds, or one with no accept row, now lasts through a relog too, and a lending
    step lends and locks its team again.
  - In play a failed step goes back to a rewind step past its conds unless that has a begin exec, as
    39401 has. Most fails set the var their rewind step asks for first, 8010's do, but 7614740 of 76147
    and nine targets of the pack before it (1400611, 1500908, 7006532, 7712804 and others) would be
    refused and the main lost at the first fail. A rollback on a finish still asks, or 79064, 75180,
    74048 and 76038 would go round for ever.
  - A step lost before this doesn't come back: its main's book holds only finished steps, as does one
    that waits for another main or the next day. `quest accept @<uid> <step> force` brings it back.
  - Tests: `a_login_keeps_a_running_rewind_step_whose_accept_conds_fail_now` (was
    `a_login_drops_a_gm_accepted_rewind_step_whose_accept_conds_do_not_hold`),
    `a_login_goes_back_to_a_refused_rewind_step_while_a_step_after_it_runs`,
    `a_failed_step_goes_back_to_a_rewind_step_whose_conds_refuse_it_now` (was
    `a_rollback_target_its_conds_refuse_again_leaves_the_book`),
    `a_rollback_target_with_a_begin_exec_leaves_the_book_as_its_conds_refuse_it` and, on the pack,
    `logins_keep_each_running_step_whose_new_accept_conds_its_player_never_met` (three logins in a row)
    and `a_failed_step_and_the_login_after_it_go_back_to_a_rewind_step_refused_now` (801006 to 801020
    and 7614723 to 7614740). In-game: QST-11.
- [12-24-2026] (07:40:00) `NotifyOccupied` on `fix/occupied-notify-once`. Seen in game: 39807 was sent ten
  times in one instant, 39701 too. A step was sent once per freed NPC it names (39804 frees nine, 39807
  names all nine), and an ended main's steps each released again.
  - `will_tell` collects the steps, and the last `NotifyOccupied` in the queue sends each unstarted one
    once. Official sends per NPC and per step; we differ only in the count.
  - The rounds in between can't be dropped without the last: a step that starts among them takes an NPC,
    and the waiting step's `lacking_resource_info` has to name it.
  Test `a_main_that_ends_tells_a_waiting_quest_once_who_holds_its_npc_now`. In-game: QST-297.
- [12-26-2026] (23:50:00) Steps that start or end in the same moment (QST-335), on `feat/server-0114`:
  - Order after a step ends: its own state, then its post quests by id, each accepted and started before
    the next, then the steps that watch its state, by id, finished or failed. Built so already.
  - A step whose contents hold as it starts ends before the next sibling is accepted. Ours ended it
    after the last one, so `run_start` now puts its finish or fail at the front (`push_next`). What its
    end leads to (execs, post quests, a rollback) still queues at the back. Official 3.4 queues the end
    itself at the back too; the 7.3 order is the one built.
    A step waiting on it being unfinished is then not accepted, as official doesn't either.
  - After a finished plot, official settles the watching steps before the post quests. Not built: in none
    of the pack's 396 such pairs do the two touch the same thing in a way the order could change.
  - Main 4015 reads no stale state: the rollback from 401516 to 401504 removes every later step before
    the first is accepted again, so a branch starts with its siblings' ends forgotten. Its nine branch
    steps can combine their fail conds by OR. 401567 then needs 401504 unfinished beside 401501
    finished, or it starts and fails in a round that already chose.
  - A step that fails on a quest var (no start refresh) into a rollback whose target leaves the var
    alone, while its accept conds still hold, would go round until the drain cap. Main 74000 does, if
    7400001 finishes while 7400005 runs, which the story never does. Official 3.4 would loop as well.
    `admit_rollback` stops it: 64 rollbacks of a main to one step in one drain (`ROLLBACK_CAP`), then
    one warning and no more until the drain ends. The widest main has 38 steps that fail into one.
    The refused rollback takes the failed step out of the book (`give_back_failed`), or it would never be
    offered again and the steps after it wait for good (7400015 and 7400016 on 7400017). Its conds offer it
    again once its fail contents, quest vars included, no longer hold: sooner, the next step's end would
    start the loop over. The mark isn't saved, so a relog in between can go round 64 times once more.
  Tests: `a_step_whose_content_already_holds_ends_before_the_next_sibling_starts`, seen failing first, and
  `branches_a_rollback_offers_again_forget_how_the_last_round_ended`, which held already. Not run in the
  game.
- [12-29-2026] (06:50:00) "Back to Story" sent everyone to the dungeon's start: `is_continue` of
  `PlayerEnterDungeonReq` had no base field, so the server never saw it. Official puts the player at the
  running step's enter-dungeon point. Built as "Back to Story" above. Tests, each seen failing first:
  `the_story_goes_on_at_the_running_steps_spot_in_that_dungeon`,
  `of_several_running_steps_the_last_to_start_says_where_the_story_goes_on` and, on the pack,
  `back_to_story_boards_the_train_where_the_running_step_goes_on` (701226, 701236, 701248). Not run in
  the game (QST-18).
- [12-30-2026] (07:35:00) "Back to Story" on a step with several points into one dungeon takes the furthest one the main
  reached, not the first ("Back to Story" above): 703730 went back to phase one's start after a fall in phase
  two. Tests, each seen failing first: `a_step_with_several_spots_goes_on_at_the_furthest_one_its_main_reached`,
  resources `a_main_counts_its_progress_in_the_global_var_its_steps_set_most` and, on the pack,
  `the_real_pack_mains_with_several_spots_in_one_dungeon_count_their_progress`. A retry inside the run goes by
  the progress it has by then: `a_retry_in_the_second_phase_of_a_fight_starts_over_in_that_phase`. A login already runs a running
  rewind step's begin execs again whatever its accept conds say, so 7400214's group registers;
  `a_login_keeps_a_running_rewind_step_whose_accept_conds_fail_now` checks that too now. Not run in the game
  (QST-18).
