# Human - Quest Talk and Tasks

"Design fully, mark newer quests blocked"

"World / player / features"

"Pure logic, outbox + events"

"Own schema, modelled on official"

"Seed server overlay from fan-made data"

"World first"

---

# Agent - Quest Talk and Tasks

## Scope

The quest-adjacent player state that lives in `crates/open-shen-player-quest` next to 058's quest
book, one module each: NPC talks (talk execs, saved talks, met NPCs, talk-accepted quests),
bargains, item giving, daily commissions, random tasks, the story co-op state machine (hangout
events, official "main coop"), and personal lines (story quests unlocked with keys). Each feeds
058 and 059 through internal triggers and publishes the events watchers and leaves need.

These share the quest crate because their state is read by quest conds and contents and they read
quest state back (official components Talk, Giving, DailyTask, RandTask, Coop, PersonalLine all
sit beside Quest); splitting them into crates would need two-way dependencies (agent).

Left to other plans: NPC entities, their positions and the distance check (`049_WORLD_MONSTER_NPC`,
through the seam); spawning daily task groups and random task encounters (world-group, by intent);
the quest engine (`058_QUEST_CORE`); handler tables (`059_QUEST_HANDLERS`); reputation, city and
activity tasks (leaf plans). Co-op multiplayer is not this plan: "co-op" here is the single-player
hangout story mode.

## Depends on

- 058_QUEST_CORE: `QuestBook`, `push`, `QuestOp`, `AcceptSource`, `accept`, `quest_var`,
  `set_global_var`, `QuestTables`, `QuestScripts`, `QuestError`.
- 059_QUEST_HANDLERS: `InternalTrigger`, `apply_update`, `refresh`, `RefreshKey`, `Raised`,
  `eval_conds`, `ExecParams`, `NotifyGroupLua`, `QuestLuaEvent`, `TransferToScenePoint`,
  `ScenePoint`.
- 054_PLAYER_BASIC: `PlayerEvent` (`LevelUp`, `DailyRefresh`), `DailyRules`.
- 055_PLAYER_ITEM: `check_cost`, `pay`, `grant`, `GrantReport`, `ItemStacks::count`,
  `ActionReason::{ITEM_GIVING, GIVING_TAKE_BACK, BARGAIN_DEDUCT, DAILY_TASK_HOST,
  DAILY_TASK_GUEST, DAILY_TASK_SCORE, DAILY_TASK_EXCHANGE_LEGENDARY_KEY, UNLOCK_PERSON_LINE,
  UNLOCK_COOP_CHAPTER, TAKE_COOP_REWARD, RAND_TASK_HOST, RAND_TASK_GUEST}`.
- 056_PLAYER_AVATAR: `avatar::by_id`, then `fetter::level(&World, Entity) -> u32` on the avatar
  entity (0 when the avatar is not owned), and event `FetterLevelUp` (054 lists it).
- 057_PLAYER_TEAM_PROGRESS: `WorldFacts { players, in_own_world }`.
- 059_QUEST_HANDLERS: intent `SetGameTime` for `TALK_EXEC_SET_GAME_TIME`.
- 053_SCRIPT_LIB: the ScriptLib binding `ActiveGadgetItemGiving` (mechanism 7), which calls
  `giving::activate_gadget`.
- 031_GAME_LOGIN_SAVE: `LoginRank` 800 (Talk), 1700 (DailyTask), 1800 (RandTask), 2000 (Giving),
  3600 (PersonalLine), 4100 (Coop). 031 lists 1700 and 4100; the rest follow its rule of 100 times
  the official component index.
- 032_GAME_SEAM: the seam handler for `NpcTalkReq` (it resolves the NPC entity) and executors for
  the intents below.

## Design

### Module layout

```
crates/open-shen-player-quest/src/
  talk.rs           TalkBook, on_talk, talk exec table, server cond meet list
  bargain.rs        Bargains, Bargain, offer_price, start, stop
  giving.rs         Givings, GivingRecord, activate, deactivate, on_item_giving, take_back
  daily/mod.rs      DailyTasks, DailyTask, events in, finish and reward
  daily/refresh.rs  generate (pure), pools
  rand_task.rs      RandTasks, reward counting
  coop.rs           CoopBook, MainCoop, CoopPoint, CoopChapter state machines
  personal_line.rs  PersonalLines, keys, unlock
  persist_tasks.rs  the six PersistEntry values
```

### Talks (`talk.rs`)

```rust
#[derive(Component, Default)]
pub struct TalkBook {
    pub(crate) finished: BTreeSet<TalkId>,     // SAVE_TALK_ID only, as official
    pub(crate) met_npcs: BTreeSet<NpcId>,
    pub(crate) current: Option<TalkId>,        // runtime
    pub(crate) cond_meet: BTreeSet<QuestId>,   // runtime, last sent server-cond-meet list
}

/// Called by 032's NpcTalkReq handler after it validated the NPC entity.
pub fn on_talk(world: &mut World, player: Entity, talk: TalkId, npc: Option<NpcId>)
    -> Result<TalkId, Retcode>;
pub fn is_talk_finished(world: &World, player: Entity, talk: TalkId) -> bool;
```

`NpcTalkReq { entity_id, talk_id, npc_entity_id }` flow (official `NpcHandler::onNpcTalkReq` and
`PlayerTalkComp::onTalk`):

1. Seam: the player must be in a scene with its avatar on the scene, else `Retcode::FAIL`;
   `npc_entity_id` (or `entity_id`), when non-zero, must name a visible NPC or gadget, else
   `NPC_NOT_EXIST`. The official server does not check distance; neither does this one (agent).
2. `on_talk`: unknown talk row is `Retcode::FAIL`. Begin conditions are not checked: the client
   evaluates them and the official server never did, and the 7.2 data strips them because only
   the client reads them.
3. `current = talk`; run the row's `finishExec` through the talk exec table below, data order.
4. Internal trigger `Talk(talk)`: 059 contents `COMPLETE_TALK`, `COMPLETE_ANY_TALK`; accept
   checks for `QUEST_COND_COMPLETE_TALK` with `Raised::Talk(talk)`; daily tasks finished by talk.
5. Record the row's NPC in `met_npcs` when new (official `tryAddFisrtMetNpc`), send
   `MetNpcIdListNotify { npc_first_met_id_list: [npc] }`.
6. Emit `TalkFinished { uid, talk_id }`. Respond `NpcTalkRsp { retcode, entity_id, cur_talk_id,
   npc_entity_id }` after every notify step 3 to 5 caused.

Talk exec table (same shape as 059's, `TalkExecHandler { kind, provenance, run }` with 059's
`Provenance`):

| Type | 7.2 uses | Effect | Stage |
|---|---|---|---|
| `SET_QUEST_VAR`, `INC_QUEST_VAR`, `DEC_QUEST_VAR` | 386, 25, 1 | 058 quest var write on the talk's main quest | M5 |
| `SET_QUEST_GLOBAL_VAR`, `INC_..`, `DEC_..` | 221, 15, 1 | 058 `set_global_var` | M5 |
| `SAVE_TALK_ID` | 143 | insert into `finished`, `FinishedTalkIdListNotify` delta | M5 |
| `NOTIFY_GROUP_LUA` | 26 | intent `NotifyGroupLua` | M5 |
| `TRANS_SCENE_DUMMY_POINT` | 30 | intent `TransferToScenePoint` to a dummy point or a 7.2 placed point | M5 |
| `TRANSFER` | 0 | nothing: official 3.4 has no case for it, so `default:` skips it | M5 |
| `SET_GAME_TIME` | 3 | intent `SetGameTime` (059; 032 calls 039) | M5 |
| `SET_GADGET_STATE` | 347 | intent `SetGadgetTalkState { uid, entity_id, talk, state }`: the talked-to gadget's talk state (048), then `EVENT_GADGETTALK_DONE` | M5 |
| `SET_DAILY_TASK_VAR`, `INC_..`, `DEC_..` | 6, 1, 0 | daily task var write | M5+ |
| `NOTIFY_GROUP_LUA_TALK_FINISH` | 47 | added after 3.4: recovered per 059's rule (7.2 rows carry one param, a group id or a comma list of them; sibling `NOTIFY_GROUP_LUA`), else blocked | recovery |
| `UNLOCK_EVENTS_ITEM`, `CHANGE_WEAPON_MODE` | 15, 2 | added after 3.4: recovered per 059's rule (`UNLOCK_EVENTS_ITEM` rows carry two ids, a group of 4001 or 4004 then an entry; `CHANGE_WEAPON_MODE` an id and 0 or 1), else blocked | recovery |
| `FINISH_ANECDOTE` | 44 | added after 3.4: an anecdote id, set to state 3 and sent in `AnecdoteInfoUpdateNotify` (`anecdote.rs`) | recovery |
| `CHANGE_OPENSTATE` | 2 | added after 3.4, recovered: open state, then 0 or 1, set as quest exec `SET_OPEN_STATE` | M5 |

A talk with an exec that has no entry, official or recovered, blocks the main quest that owns it
(058's gate reads `TalkRow`); a recovered talk exec is listed by `quest-report` like 059's.

Talk-accepted quests (official `updateServerCondMeetStatus`): a quest whose accept conds contain
`COMPLETE_TALK` is offered by the client as a talk option once its other conds hold. After every
accept-check round, recompute the set of such quests (not yet accepted, gate passing, all conds
except `COMPLETE_TALK` true) and send `ServerCondMeetQuestListUpdateNotify { add_quest_id_list,
del_quest_id_list }` with the difference from `cond_meet`. The full list goes in 058's login burst.
Per human answer 2026-11-26 (open question 5), each notify after the burst lists only the quests
whose offer changed against the last list sent to that player, and nothing goes out when none did.

### Bargains (`bargain.rs`)

Runtime only, as official (`PlayerTalkCompBin` has no bargain field). Bargain steps are rewind
points in the data, so a relog mid-bargain drops the bargain and the quest step rewinds to start
it again.

```rust
pub struct Bargain { pub id: u32, pub mood: u32, pub expected: u32, pub state: BargainState,
                     pub fails: u32 }
pub enum BargainState { Active, Succeeded, Failed }
#[derive(Component, Default)] pub struct Bargains(BTreeMap<u32, Bargain>);

pub fn start(world: &mut World, player: Entity, id: u32);     // exec START_BARGAIN
pub fn stop(world: &mut World, player: Entity, id: u32);      // exec STOP_BARGAIN
/// Pure: the official Bargain::offerPrice rules over the row and the random mood.
pub fn offer(row: &BargainRow, bargain: &Bargain, price: u32) -> OfferOutcome;
pub enum OfferOutcome { Accept, Retry { mood: u32 }, Fail }
```

- Start: mood drawn from `randomMood[0..=1]` with `WorldRng`, expected from `expectedValue`;
  `BargainStartNotify { bargain_id, snapshot }`.
- `BargainOfferPriceReq { bargain_id, price }`: not active is `BARGAIN_NOT_ACTIVATED`, finished is
  `BARGAIN_FINISHED`; a price above what the player holds of `itemId` is refused
  (`isPlayerItemLessThanBargainLimit`). Accept: pay with `deleteItem`, `BARGAIN_DEDUCT`, internal
  trigger `Bargain { id, outcome: Succeeded }`, `BargainTerminateNotify`. Fail: same with
  `Failed`.
  `BargainOfferPriceRsp { retcode, bargain_result, result_param, cur_mood }` after the notifies.
- `GetBargainDataReq`, `GetAllActivatedBargainDataReq`: answer from `Bargains`.
- The offer math is open: the 3.4 code holds it in `Bargain::offerPrice`; the task that builds it
  transcribes it into `offer` with a table test per branch.

### Item giving (`giving.rs`)

```rust
pub struct GivingRecord { pub id: u32, pub state: GivingState, pub last_group: Option<u32>,
                          pub source: GivingSource, pub materials: BTreeMap<ItemId, u32> }
pub enum GivingState { Active, Finished }
pub enum GivingSource { Quest, Gadget { group_id: GroupId, config_id: ConfigId } }
#[derive(Component, Default)] pub struct Givings(BTreeMap<u32, GivingRecord>);

pub fn activate(world: &mut World, player: Entity, id: u32);       // ACTIVE_ITEM_GIVING
pub fn deactivate(world: &mut World, player: Entity, id: u32);     // DEACTIVE_ITEM_GIVING
/// Pure: does this offer satisfy the row? Returns the matched group for GROUP methods.
pub fn check_offer(row: &GivingRow, groups: &Table<GivingGroupRow>, offer: &[ItemCount])
    -> Result<Option<u32>, Retcode>;
```

`ItemGivingReq { giving_id, item_param_list, item_guid_count_map, item_giving_type }`, in order:
not active is `GIVING_NOT_ACTIVED`; finished and not `isRepeatable` is `GIVING_IS_FINISHED`; a
guest in another world is `GIVING_NOT_IN_MY_WORLD`; then `check_offer` by `givingMethod`:
`EXACT` needs exactly `exactItems`; `GROUP` needs every item of one group in `givingGroupIds`;
`VAGUE_GROUP` needs `givingGroupCount` items from one group; `FAST` accepts any listed item
(agent, verify each against `PlayerGivingComp::onItemGivingReq`). Wrong items are
`GIVING_ITEM_WRONG`. Success: pay when `isRemoveItem` (`ITEM_GIVING`), record `materials` when
`isTakeBack`, state `Finished`, internal trigger `Giving(id)`, `GivingRecordChangeNotify`,
response `ItemGivingRsp { retcode, giving_id, giving_group_id }`. `TakeBackGivingItemReq`
returns recorded materials with `GIVING_TAKE_BACK`. Gadget givings are activated by group Lua:
053's `ActiveGadgetItemGiving(context, giving_id, group_id, config_id)` binding calls
`activate_gadget(world, player, id, group_id, config_id)` (mechanism 7; official
`activeGadgetItemGiving`, a ScriptLib function, not a gadget behaviour). A gadget hand-in or
take back emits `GadgetGivingChanged`, and `open-shen-script-player-quest` raises
`EVENT_GADGET_GIVING_FINISHED` (param1 the config id, param2 the giving id, the player's uid) or
`EVENT_GADGET_GIVING_TAKEBACK` (no uid) on that group in the player's scene (official
`onItemGivingReq` and `onTakeBackGivingItemReq`).

### Daily commissions (`daily/`)

The common pool draws by `DailyTaskExcelConfigData` columns 7.2 strips. They are server-only
data (`079#daily-commission-pools`) the pack supplies as the optional `Server/DailyTaskPool.json`
(018), which Open Shen only reads (human: "the weights are server-only data supplied as a pack
resource; Open Shen only reads it"). Without the file, or with it empty, only the first refresh's
custom pool issues tasks and every later refresh issues none.

```rust
pub struct DailyTask { pub id: u32, pub progress: u32, pub state: TaskState,
                       pub drop_id: DropId, pub preview_reward: RewardId }
pub enum TaskState { Unfinished, Finished }
#[derive(Component, Default)]
pub struct DailyTasks {
    pub(crate) tasks: BTreeMap<u32, DailyTask>,
    pub(crate) vars: BTreeMap<(u32, u32), i32>,      // (task id, index)
    pub(crate) sure_pool: BTreeSet<u32>, pub(crate) possible_pools: BTreeSet<u32>,
    pub(crate) refresh_times: u32, pub(crate) score_level: u32,
    pub(crate) score: ScoreReward, pub(crate) finished_num: u32,
    pub(crate) filter_city: Option<u32>, pub(crate) last_refresh: UnixMillis,
}
pub enum ScoreReward { NotTaken, Taken }

/// Pure: pick today's tasks. Order is the official generateDailyTask.
pub fn generate(input: &GenerateInput, rng: &mut dyn FnMut(u32) -> u32) -> Vec<u32>;
pub struct GenerateInput<'a> {
    pub count: u32,                       // ConstValue daily task number, 4 in 3.4
    pub rows: &'a Table<DailyTaskRow>, pub sure: &'a BTreeSet<u32>,
    pub possible: &'a BTreeSet<u32>, pub refresh_times: u32,
    pub finished_quests: &'a dyn Fn(QuestId) -> bool, pub unlocked_cities: &'a BTreeSet<u32>,
    pub filter_city: Option<u32>,
}
```

1. Refresh on 054 `DailyRefresh` and at login when a boundary passed (official `tryRefresh`):
   unregister yesterday's scene groups, clear tasks, vars and score state, `generate` in order
   refresh-times config, sure pool, possible pools, common pool, backup pool, until `count`.
   Score level is the `DailyTaskLevelExcelConfigData` row for the player level.
   A guest in another world refreshes too (official `tryRefresh` checks no world; only the city
   quest's refresh in `onFinishQuest` needs the own world), so the reset clears its finished and
   reward counts while it stays in co-op. Its quest tasks' parents are cancelled and
   `DAILY_TASK_START` accepts today's steps at once in the host's world, except under a
   `PLAY_MODE_SINGLE` main (one quest task's main in the data): `check_accept` refuses that with
   two players, so the step waits for the next login hook's `start`, normally on going home. Its
   scene groups are never registered or unregistered in the host's world (official's `findScene`
   reads the player's own world; 032's executors drop such an intent too), so they register at
   that same own-world login. It hears only its own `DailyTaskDataNotify` and vars: official sends
   `WorldOwnerDailyTaskNotify` to the players of the guest's own world, which holds nobody. Unit
   tests cover the refresh, both quest task cases and the reward after it; QST-113 holds the
   in-game checks.
2. Scene tasks (`DAILY_TASK_SCENE`, 435 rows): push intent `RegisterDailyTaskGroups { uid,
   task_id, groups: newGroupVec, replaces: oldGroupVec, center, enter_distance, exit_distance }`,
   executed by 032 with 046's `register_daily_task_groups(world, uid, scene, groups)`;
   `UnregisterDailyTaskGroups` with `unregister_daily_task_groups`. Quest tasks (`DAILY_TASK_QUEST`, 257 rows):
   058 `accept(questId, AcceptSource::DailyTask)`.
3. Progress by `finishType` from world events routed by 032 to `daily::on_event(world, player,
   DailyEvent)`: `MONSTER_NUM`, `MONSTER_ID_NUM`, `MONSTER_CONFIG_NUM` (049 kills inside the
   task's groups), `GADGET_ID_NUM`, `GADGET_CONFIG_NUM` (048 gadget deaths), `CHEST_CONFIG`,
   `GATHER`, `CHALLENGE` (047 challenge success). Talk and quest finish come internally. Exec
   `NOTIFY_DAILY_TASK` finishes the task its quest belongs to.
4. Finish: state `Finished`, `finished_num += 1`, `DailyTaskProgressNotify`, execute the row's
   finish actions (`ADD_POSSIBLE_POOL`, `ADD_SURE_POOL`, `SET_VAR`, `INC_VAR`, `DEC_VAR`, each
   with `VAR_EQ`, `VAR_GT`, `VAR_LT`, `VAR_NE` conds), roll `drop_id` and grant with
   `DAILY_TASK_HOST` (or `DAILY_TASK_GUEST` in another player's world), unregister its groups.
   Emit `DailyTaskFinished { uid, task_id }` (watcher `DAILY_TASK`, personal line keys).
5. Score reward: once 4 are finished the Katheryne claim is a quest of the data; the reward
   itself (`scoreDropId` of the level row) is granted by `take_score_reward` with
   `DAILY_TASK_SCORE` and sends `DailyTaskScoreRewardNotify`.
6. `DailyTaskFilterCityReq { city_id }`: city not unlocked is `DAILY_TASK_FILTER_CITY_NOT_OPEN`.
   In co-op the host's tasks are shown to guests with `WorldOwnerDailyTaskNotify` (M6).
7. GM: `pub fn set_by_gm(world, player, ids: &[u32]) -> Result<(), SetTasksError>`, official GM
   `DAILYTASK CLEAR` then `ADD` of each id, for 034's console `dailytask set` (QST-275). Only in
   the owner's own world; an id with no row refuses the whole call (`SetTasksError::Unknown`),
   picked by the pure `gm_tasks(daily, ids, level)`. Then the refresh's clear, the ids held with
   their level's reward, the refresh's start and broadcast, and `last_refresh` stamped now
   (official `CLEAR` zeroes it, which would let the next login draw a new day over them).
8. GM: `pub fn reset_vars_by_gm(world, player, task: Option<u32>) -> Result<bool, Retcode>`,
   official GM `DAILYTASK RESETVAR`, for 034's console `dailytask resetvar` (QST-275). Official
   `task_var_map_` is only ever cleared by a load; no refresh, `CLEAR` or task change drops a
   var, so vars carry across days. The reset sets each held index of the task (or of every task
   holding vars) to 0 through `set_var`, keeping the list; the first `set_var` refusal stops it.
   It returns whether any var was held, so the console can say when there was nothing to reset.

### Encounter points (`daily/attendance.rs`)

The 7.x stand-in for commissions, newer than 3.4, so the rules come from the 7.2 client: the
handbook's commission page fills a bar of "Encounter Points" (client name `DailyAttendance`)
earned outside commissions, each full stage claimable as one commission reward. Client sources:
the TextMap strings `UI_ADVENTURE_INVESTIGATION_DAILY_ATTENDANCE_*` and `UI_DAILY_QUEST_REDEEM`,
the two tutorials, open states 4104 (`OPEN_STATE_COND_PLAYER_LEVEL` 24) and 4105
(`OPEN_STATE_COND_QUEST` 202102), retcodes 1334 `DAILY_ATTENDANCE_NOT_OPEN` and 1335
`DAILY_ATTENDANCE_REWARD_MAX`, action reason 116 `DAILY_ATTENDANCE`, and the daily task
module's handlers in the 7.2 client.

Read from the client (facts, not picks):

- The page and the claim count as open when either open state 4104 or 4105 is open.
- `DailyAttendanceDataNotify` (7297) carries seven uint32s. Recovered: 10 the daily point max,
  12 today's points, 7 the stages claimed today, 2 the stored long-term points, 4 the long-term
  reset time (unix seconds; the page counts down to it). Not recovered: 1 and 13 (13 is printed
  next to the resin price).
- The stage count is a client field the notify does not set; the page divides the daily max by
  it. Assumption: it is `CONST_VALUE_DAILY_TASK_PARAM[3]` (4 in 7.2), the commission reward cap,
  since the client text caps rewards by any means at 4 a day.
- Stage i (0-based) is reached when today's points reach `(i + 1) * daily_max / stages`. It is
  claimable while `i + 1 <= taken + (stages - finished_num)`: commission rewards and stages share
  the four a day. The red dot needs `finished_num < stages` and more stages reached than taken.
- `DailyAttendanceBaseExcelConfigData`'s single row: `KJCJAGNBDKC` 30 is the resin price the
  long-term panel prints ("for each 30 Original Resin"), `AABJACLOKIE` 42 is printed when no
  reset time is set, `IFDGGPIOBAE` 100 is the step the page rounds a stage's progress to, and
  `HIPFCGBDNIJ` 5 is a page setting not traced further.
- Messages: `DailyAttendanceTakeRewardReq` (27764, no fields; the daily task module's sender),
  `DailyAttendanceTakeRewardRsp` (4259: retcode 10, items 4, one uint32 at 9 not traced),
  `TakeDailyTaskScoreRewardReq` (20001: a claim-attendance bool at 2) and
  `TakeDailyTaskScoreRewardRsp` (7357: retcode 3, items 12, the bool echoed at 6 and two exceed
  lists not mapped). The base schema carries them as commands 1786 to 1790, with field 12 of
  `DailyTaskDataNotify` (009).

Design, every rule not listed above an assumption:

```rust
pub(crate) struct Attendance {
    points: u32, taken: u32, long_term: u32, day: UnixMillis, resin_carry: u32,
}
pub(crate) struct Rules { daily_max: u32, stages: u32, resin_per_stage: u32 }
pub enum PointSource { Chest(GadgetId), Quest }
pub enum ChestTier { Common, Exquisite, Precious, Luxurious }
impl ChestTier {
    pub(crate) fn of(json_name: &str) -> Self;              // the `_Lv` digit
    pub(crate) fn points(self, config: &DailyAttendanceConfig) -> u32;
}
pub fn chest_tier(data: &ResourcePack, gadget: GadgetId) -> ChestTier;
impl Attendance {
    fn earn(&mut self, rules: Rules, points: u32);          // past the max goes to long_term
    fn spend_resin(&mut self, rules: Rules, resin: u32);    // long_term back onto the bar
    fn reached(&self, rules: Rules) -> u32;
    fn claimable(&self, rules: Rules, finished_num: u32) -> u32;
    fn take(&mut self, rules: Rules, finished_num: u32) -> Result<u32, Retcode>;
    fn new_day(&mut self, now: UnixMillis);                  // long_term stays
}
pub fn earn_attendance(world: &mut World, player: Entity, source: PointSource);
pub fn take_attendance_reward(world: &mut World, player: Entity)
    -> Result<Vec<ItemCount>, Retcode>;
```

- State: `DailyTasks.attendance`, saved in `DailyTaskCompBin` fields 11 to 15. It keeps its own
  day stamp and resets `points`, `taken` and `resin_carry` on the first use past 054's daily
  boundary, never in the commission refresh (which runs again on every call of a day that issued
  no task). `score_taken` resets with them, so the last reward is paid once a day on such a day
  too, at the level the clear stamps in `score_level`.
- Amounts: every one comes from the optional `Server/DailyAttendanceConfig.json` (018, as
  `DailyTaskTables::attendance`), with built-in defaults when the file or a key is absent. One
  stage is `dailyMaxPoint / stages`, the client's own division, so the stage size is tweaked
  through the max. The official amounts are server-only: `079#encounter-point-amounts`.
- Earning (the client lists the sources, "complete quests, collect specific objects, open
  chests, or obtain event-related rewards", and no amounts): an opened chest earns its opener
  points by its tier, a quarter stage (100) for a common or exquisite chest and half a stage
  (200) for a precious or luxurious one (human assumption for the amounts). The tier is the
  digit after `_Lv` in its config name as official 3.4's chest names read it: `Lv1` common, `Lv2`
  and `Lv3` exquisite, `Lv4` precious, `Lv5` luxurious (human, 11-28-2026: follow the client's
  labels; the digit agrees with the 7.2 client's "Precious Chest" for the `_Lv4` chest
  70211121, and no pack source carries the client's labels). A suffix after the digit
  (`_Lv4_V70`, `_Lv5_UnderWater`) keeps its tier; a chest without a level counts as common
  (agent). Known gap: official 3.4 names eight chests off their digit (`_Lv2` 70210021 to
  70210024 common; `SceneObj_Chest_NormalChest` 70210003 and 70210006 exquisite, 70210004
  precious, 70210005 luxurious), which changes no points under the default amounts. The
  Remarkable chests 70211150 and 70211151 (`_Lv4`) are a kind of their own in 3.4 and read
  precious here; the night chests 70211156 to 70211163 carry their 3.4 level in the digit.
  A finished parent quest that is not a commission (`DQ`) earns 200 (agent
  guess). The daily max defaults to 1600 (400 a stage, a multiple of the client's 100 step).
  Only in the player's own world and with the page open. Collected objects and event rewards
  are not built: no source names which.
- Resin (human): 120 resin fills all four stages, 30 a stage, the price the client prints. Every
  resin spend (any `ItemsLost` of item 106) adds to `resin_carry`; each full `resinPerStage`
  moves one stage of points from the long-term store onto today's bar, never more than the store
  holds or the bar has room for, and the remainder carries until the day ends. Assumption: the
  spend draws the store by itself; the page's "Use Long-Term Encounter Points" button sends a
  request not yet traced.
- Claiming (`take_attendance_reward`), in order: own world, else `FAIL`; page closed is 1334; a
  pack without the reward row is `NOT_FOUND_CONFIG`; the shared cap already met is 1335; nothing
  claimable is `FAIL`; else every claimable stage at once (the client's confirm text claims "{0}
  rewards" together), each the commission drop of `DailyTaskRewardExcelConfigData` row 2 (the
  reward most commissions carry; the client names none) for the player's level band, granted
  with action reason 116, counted in `total_reward_num`. Each claimed stage emits
  `DailyTaskFinished`, as it moves the battle pass's commission mission; it counts
  toward a story key too, since the client's text asks for commission rewards, not commissions.
- The client's finished count (`DailyTaskDataNotify.finished_num`,
  `WorldOwnerDailyTaskNotify.finished_daily_task_num`) is `finished_num + taken`. It opens the last
  reward, so `DailyTaskDataNotify` goes out after a claim too, and at a daily reset that issues
  no commission.
- Shared cap: a finished commission is rewarded while `finished_num + taken <= PARAM[3]`, and the
  score reward needs `finished_num + taken >= PARAM[1]`, so stages stand in for commissions.
- Messages: `DailyAttendanceDataNotify` goes out, only with the page open, in the login burst
  (after the commission notifies), at a daily reset that ends a started day and after every
  earn, resin spend and claim, with the long-term reset time 0. `DailyAttendanceTakeRewardReq` answers with `take_attendance_reward`'s retcode
  and items. `TakeDailyTaskScoreRewardReq` refreshes like the score talk, then with the bool set
  claims the open stages first (assumption: what the bool asks for), then takes the score
  reward; its reply carries the score retcode, both claims' items and the bool echoed.
- Not built: the long-term store's button request and its yearly reset
  (`079#encounter-point-amounts`).

### Random tasks (`rand_task.rs`)

The official component only counts rewards (`PlayerRandTaskCompBin { last_reward_time,
reward_num }`); encounters are world-side scene content. Here: `RandTasks { reward_num,
last_reward: UnixMillis }`, `can_reward(world, player) -> bool` against the daily cap of
`RandTaskLevelConfigData` (agent, verify). As built: `reward(world, player, drop_id, cap,
Payee) -> bool`, official `finishRandTask`'s per-player step: under the cap it grants the drop
(`RAND_TASK_HOST` in the owner's world, `RAND_TASK_GUEST` otherwise) and counts it; the seam
then feeds 061's `RandTaskFinished` (official `RandTaskFinishEvent`) to that player.
`RandTaskHooks::finish` lets 053's `FinishRandTask` reach the seam's encounter. The encounter
itself (official `SceneEncounterComp` and `SceneEncounterRandTask`) is the seam's `rand_task.rs`:
a 5 s check per big world scene, `AddRandTaskInfoNotify` and `RemoveRandTaskInfoNotify` to the
scene, each task's group a 046 pattern group of the task id at the task position
(`079#random-tasks-and-encounter-quests`). The spawn once planned as intent `SpawnRandTask` is
official's GM `RANDTASK TRYCREATE`, the console `randtask`; official has no other caller, so no
intent is built. The random quest half (official `SceneEncounterRandQuest`, QST-16, human answer
2026-11-26) rides on the same check: `RandQuestRules` reads `RAND_TASK_QEST_PARAM` as quest num,
cd, fallback entrance and reward id (1, 3600, 102, 1000; slot order picked as `REFRESH`'s); a slot
is free while either encounter has room and the two together stay under the comp cap; a rolled
random quest bit lets the owner, alone in the world, meet one random parent (058's `random::roll`
then `accept`) from an entrance of the zone's `randomQuestEntranceIdList` (else the const's), and
a refused one waits 30 s. A template whose steps spawn a pattern group without a script is
refused the same way (079). The parent's finish pays the owner the reward row's drop at the
zone level under the rand task cap (`RAND_TASK_HOST`, no watcher event, as official), and its
finish or fail removes it and waits the cd; a guest in the world clears every random parent at
the next check. A relog drops them: official saves their ids only to fail them at scene start.

### Story co-op (`coop.rs`)

State machines (official enums, proto values):

```rust
pub enum ChapterState { Close = 0, CondNotMeet = 1, CondMeet = 2, Accept = 3 }
pub enum PointState { Unstarted = 0, Started = 1, Finished = 2 }
pub enum MainCoopStatus { Invalid = 0, Running = 1, Finished = 2 }

pub struct CoopChapter { pub id: u32, pub state: ChapterState, pub viewed: Viewed,
                         pub finished_ends: BTreeSet<u32>, pub rewards_taken: BTreeSet<u32> }
pub struct CoopPoint { pub id: u32, pub state: PointState, pub self_confidence: u32 }
pub struct MainCoop { pub id: u32, pub status: MainCoopStatus, pub save_points: Vec<u32>,
                      pub normal_vars: BTreeMap<u32, i32>, pub temp_vars: BTreeMap<u32, i32>,
                      pub seen_endings: BTreeMap<u32, u32>, pub confidence: u32 }
#[derive(Component, Default)]
pub struct CoopBook { chapters: BTreeMap<u32, CoopChapter>, points: BTreeMap<u32, CoopPoint>,
                      mains: BTreeMap<u32, MainCoop>, current: Option<u32> }
pub enum Viewed { No, Yes }
```

- Chapter: `Close` until its open conds (`COOP_COND_PLAYER_LEVEL`, `FINISH_QUEST`,
  `AVATAR_FETTER_LEVEL`, `COOP_POINT_FINISH`, `CHAPTER_END_FINISH_COUNT`,
  `CHAPTER_END_ALL_FINISH`) are evaluated; `CondNotMeet` or `CondMeet` by them; `Accept` after
  `UnlockCoopChapterReq` pays `openMaterialId` x `openMaterialNum` (`UNLOCK_COOP_CHAPTER`).
  Rechecked on level up, quest finish, fetter level up, point finish (official
  `refreshChapterConds`). The 7.2 rows carry `unlockCond` names; conds outside the six are
  blocked (data report).
- Point: `StartCoopPointReq { coop_point }` needs the chapter `Accept` and the point reachable
  from a finished point's `postPointList` (`COOP_POINT_LOCKED`); it accepts `acceptQuest`
  (`AcceptSource::Coop`), state `Started`, main coop `Running`, emit `MainCoopStarted`. Quests
  of a running coop may not start outside it (`canAcceptCoopPointNormalQuest`, 058 accept step 1).
- Save points: `SaveMainCoopReq { id, self_confidence, normal_var_map, temp_var_map }` appends
  the client's save point and vars; internal trigger `CoopPoint { coop, point }` drives
  `MAIN_COOP_ENTER_SAVE_POINT` and `MAIN_COOP_ENTER_ANY_SAVE_POINT`. `FinishMainCoopReq { id,
  ending_save_point_id }` sets `Finished`, records the ending, point `Finished`, and starts post
  points' availability. Exec `FAIL_MAINCOOP` and `CancelCoopTaskReq` reset the point to
  `Unstarted`, roll back its quests (058 `CancelParent`), keep save points (official
  `tryFailMainCoop`, `onRollbackResetProgress`).
- Pictures (official `cg_set`, QST-298): `CoopChapter.cgs` keeps the chapter's unlocked
  `CoopCGExcelConfigData` ids, saved as `CoopChapterBin.cgs` (field 7). An unlocked chapter's
  proto lists every picture of the chapter with `is_unlock`, and a picture whose `unlockCond` all
  hold joins silently first (official `fillInProtoChapter`). `refresh` unlocks the newly held
  pictures of each opening unlocked chapter with one `CoopCgUpdateNotify` (official
  `refreshChapterConds`); finishing a point by its end quest or by `FinishMainCoopReq` then shows
  the point's pictures with `CoopCgShowNotify` (official `tryShowCoopCg`, after the point
  finish). `check_picture` is official `checkPictureValid` for 052's picture frames (HOM-111):
  no row is `FAIL`, a `CG_MALE` or `CG_FEMALE` picture needs a born traveller of that gender
  (10000005 is male; no born avatar fits neither), then a locked one is
  `HOME_PICTURE_FRAME_COOP_CG_NOT_UNLOCK`.
- Rewards: `TakeCoopRewardReq` grants the `CoopRewardExcelConfigData` row once
  (`COOP_REWARD_HAS_TAKEN`, `TAKE_COOP_REWARD`). `SetCoopChapterViewedReq` sets `Viewed::Yes`.
- Data: `BinOutput/Coop` holds the per-coop graphs. The resource pack's name map
  (`names/binout/7.2.0/Coop.json`) names the 3.4 `ConfigCoop` keys the server reads: the five
  maps, both confidence values, the interaction groups, save points with `isEnd`, temp values with
  `isCoopVar`, and every node class and node field. Still unnamed: the three top-level bools
  (`useConfidence`, `useTemperament`, `closeAutoFail` in some order) and the select option's
  `showCond`/`enableCond` pair, which the 3.4 server never reads. The graph step (Progress,
  11-24-2026 17:38) reads the four things official keeps per main coop; the point ends and the
  quests' coop points are server-only (`079#coop-point-ends-and-quest-coop-points`).

### Personal lines (`personal_line.rs`)

```rust
#[derive(Component, Default)]
pub struct PersonalLines { pub(crate) unlocked: BTreeSet<u32>, pub(crate) daily_finished: u32 }
pub fn unlock(world: &mut World, player: Entity, id: u32) -> Result<(), Retcode>;
pub fn redeem_key(world: &mut World, player: Entity) -> Result<(), Retcode>;
```

- `UnlockPersonalLineReq { personal_line_id }`: in order, open state off
  (`PERSONAL_LINE_OPEN_STATE_OFF`), level below the chapter's need
  (`PERSONAL_LINE_LEVEL_NOT_ENOUGH`), a `preQuestId` not finished
  (`PERSONAL_LINE_PRE_QUEST_NOT_FINISH`), no key (`LEGENDARY_KEY_NOT_ENOUGH`); then pay one key
  (`UNLOCK_PERSON_LINE`), insert, accept `startQuestId` (`AcceptSource::PersonalLine`), accept
  checks for `PERSONAL_LINE_UNLOCK`, `PersonalLineNewUnlockNotify`.
- Keys: `DailyTaskFinished` increments `daily_finished`; `RedeemLegendaryKeyReq` turns the
  constant number of finished commissions into one key (`DAILY_TASK_EXCHANGE_LEGENDARY_KEY`),
  `DAILY_TASK_NOT_ENOUGH_TO_REDEEM` when short, `LEGENDARY_KEY_EXCEED_LIMIT` at the cap (official
  `redeemLegendaryKey`; the constant's 7.2 row name is a data gap).
- `PersonalLineAllDataReq` answers with the unlocked set, the key progress and which lines are
  unlockable.

### Events this plan publishes for quest and watchers

Internal to quest (059 `InternalTrigger`): `Talk`, `Giving`, `Bargain`, `CoopPoint`. Published
(mechanism 1, for watcher 061 and leaves through the seam):
`TalkFinished { uid, talk_id }`, `ItemGivingFinished { uid, giving_id }`,
`BargainFinished { uid, bargain_id, outcome }`, `DailyTaskFinished { uid, task_id }`,
`DailyTaskVarChanged { uid, task_id, index, value }`, `MainCoopStarted { uid, coop_id }`,
`MainCoopSavePoint { uid, coop_id, point }`, `MainCoopFinished { uid, coop_id, ending }`,
`PersonalLineUnlocked { uid, id }`.

### Login burst

| Rank | Messages |
|---|---|
| 800 | `FinishedTalkIdListNotify`, `MetNpcIdListNotify` |
| 1700 | `DailyTaskDataNotify`, `DailyTaskUnlockedCitiesNotify` |
| 2000 | `GivingRecordNotify` |
| 4100 | `AllCoopInfoNotify`, `MainCoopUpdateNotify` for the running coop |

Personal lines are fetched by request, not pushed (agent, verify against the 3.4
`PlayerPersonalLineComp`, which has no `notifyAllData`).

## Persistence

All scope `Player`, version 1, `changed_on_root::<C>`; messages in the crate's `proto/save.proto`.

| Tag | Component | Message |
|---|---|---|
| `player-quest/talks` | `TalkBook` | `TalkCompBin { repeated uint32 finished = 1; repeated uint32 met_npcs = 2; }` |
| `player-quest/givings` | `Givings` | `GivingCompBin { repeated GivingRecordBin records = 1; }` |
| `player-quest/daily-tasks` | `DailyTasks` | `DailyTaskCompBin` (fields mirror the struct) |
| `player-quest/rand-tasks` | `RandTasks` | `RandTaskCompBin { uint32 reward_num = 1; fixed64 last_reward_ms = 2; }` |
| `player-quest/coop` | `CoopBook` | `CoopCompBin { chapters = 1; points = 2; mains = 3; uint32 current = 4; }`; `CoopChapterBin.cgs` (7) the unlocked pictures |
| `player-quest/personal-lines` | `PersonalLines` | `PersonalLineCompBin { repeated uint32 unlocked = 1; uint32 daily_finished = 2; }` |

`GivingRecordBin { uint32 id = 1; uint32 state = 2; uint32 last_group = 3; uint32 group_id = 4;
uint32 config_id = 5; map<uint32, uint32> materials = 6; }`. Runtime only: `TalkBook.current`,
`cond_meet`, `Bargains`. A daily task id or giving id missing from the pack is dropped on load
with `warn!`. The messages are entered in the crate's own `proto/schema.lock` (010).

## Events and intents

- Published: the list above.
- Consumed: `PlayerEvent` (`LevelUp`, `DailyRefresh`, `FetterLevelUp`); 058 quest events
  (internal); `daily::on_event` and `rand_task::on_finished` called by 032 routes.
- Intents (new, executed by 032 unless noted): `SetGadgetState` (048),
  `RegisterDailyTaskGroups`, `UnregisterDailyTaskGroups { uid, task_id }` (046's
  `register_daily_task_groups`, `unregister_daily_task_groups`), and `TransferToScenePoint`
  (the talk exec's transfer, in 059's `intent.rs`). No `SpawnRandTask`: official has no caller
  besides the encounter and GM (Design above).

## Packets

Handled (`on_request` unless noted): `NpcTalkReq` (through the seam), `MeetNpcReq` (`on_notify`,
adds to `met_npcs`), `BargainOfferPriceReq`, `GetBargainDataReq`, `GetAllActivatedBargainDataReq`,
`ItemGivingReq`, `TakeBackGivingItemReq`, `DailyTaskFilterCityReq`, `StartCoopPointReq`,
`SaveMainCoopReq`, `FinishMainCoopReq`, `CancelCoopTaskReq`, `UnlockCoopChapterReq`,
`TakeCoopRewardReq`, `SaveCoopDialogReq`, `SetCoopChapterViewedReq`, `UnlockPersonalLineReq`,
`RedeemLegendaryKeyReq`, `PersonalLineAllDataReq`, `AnecdoteGetDataReq`. Sent: the burst messages; `NpcTalkRsp`;
`ServerCondMeetQuestListUpdateNotify`; `BargainStartNotify`, `BargainTerminateNotify`;
`GivingRecordChangeNotify`; `DailyTaskProgressNotify`, `DailyTaskScoreRewardNotify`;
`MainCoopUpdateNotify`, `CoopPointUpdateNotify`, `CoopChapterUpdateNotify`,
`CoopProgressUpdateNotify`, `MainCoopFailNotify`; `PersonalLineNewUnlockNotify`;
`AnecdoteInfoUpdateNotify`.

Orderings: `NpcTalkRsp` after the quest notifies its execs caused (a talk that finishes a quest
shows `QuestListUpdateNotify` first); `ItemGivingRsp` after the item removal notifies and the
quest notifies; `DailyTaskProgressNotify` before the reward's item notifies.

## Data

| Table | Source | 7.2 status |
|---|---|---|
| `TalkExcelConfigData_0`, `_1` | animegamedata2 | present, 22,849 rows in `_0`; merged by 018 |
| `NpcFirstMetExcelConfigData` | animegamedata2 | present, 167 rows |
| `BargainExcelConfigData` | animegamedata2 | present, 11 rows |
| `GivingExcelConfigData`, `GivingGroupExcelConfigData` | animegamedata2 | present, 815 and 652 rows; two scrambled keys unused |
| `DailyTaskExcelConfigData`, `DailyTaskLevelExcelConfigData`, `DailyTaskRewardExcelConfigData` | animegamedata2 | present, 692, 12 and 3 rows |
| daily task pools (sure, possible, common, backup, refresh times) | not in animegamedata2 under a readable name | blocked: commissions issue nothing until found or seeded as a fan-made overlay |
| `RandTaskExcelConfigData`, `RandTaskLevelConfigData`, `RandTaskRewardConfigData` | animegamedata2 | present, 34 rows |
| `MainCoopExcelConfigData`, `CoopChapterExcelConfigData`, `CoopPointExcelConfigData`, `CoopRewardExcelConfigData` | animegamedata2 | present, 19, 19 and 415 rows |
| `BinOutput/Coop` | animegamedata2 | 19 files, keys named by the pack's name map except five; read by resources' `binout/coop.rs`, the graph step built in player-quest's `coop.rs` |
| `Server/CoopPointEnd.json` (the point excel's server-only `endQuestList`, `endMainCoop`) | 3.4 data, imported into the pack | optional; 301 of the 415 points, the 114 newer ones have none (`079#coop-point-ends-and-quest-coop-points`) |
| `PersonalLineExcelConfigData` | animegamedata2 | present, 49 rows; two scrambled keys unused |
| legendary key constant | `ConstValueExcelConfigData` | row name unknown: gap |
| `AnecdoteExcelConfigData`, `AnecdoteAreaExcelConfigData`, `AnecdoteConstExcelConfigData` | 7.2 client | present, 161, 8 and 11 rows; read: the id (scrambled `EPKOBMEGGPJ`), area (`KGJDBEKMDEE`), places (`FPGHOMOHHKF`), `areaId` and `ANECDOTE_GUIDE_PARENT_QUEST_ID`; which anecdotes open and when is server data (`079#anecdote-states-and-refresh`) |

## Tests

Unit tests:

- `talk.rs`: `a_talk_runs_its_finish_execs_in_order`, `only_save_talk_id_marks_a_talk_finished`,
  `a_talk_is_not_refused_for_its_begin_conditions`,
  `an_unknown_talk_is_refused_and_changes_nothing`,
  `the_server_cond_meet_list_sends_only_the_difference`,
  `a_talk_completing_a_quest_responds_after_the_quest_notify`.
- `bargain.rs`: one test per branch of `offer` once transcribed, plus
  `an_offer_on_an_inactive_bargain_is_refused`.
- `giving.rs`: `exact_giving_rejects_extra_items`, `group_giving_needs_one_whole_group`,
  `vague_group_giving_counts_items_from_one_group`, `a_finished_giving_refuses_unless_repeatable`,
  `take_back_returns_the_recorded_materials`.
- `daily/refresh.rs`: `generate_takes_sure_pool_tasks_before_common_ones`,
  `generate_never_exceeds_the_daily_count`, `generate_skips_tasks_of_locked_cities`,
  `a_filtered_city_is_preferred`.
- `daily/mod.rs`: `monster_kills_outside_the_task_groups_do_not_count`,
  `finish_actions_add_to_the_sure_pool`, `a_guest_finish_grants_with_the_guest_reason`.
- `daily/attendance.rs`: `points_past_the_daily_max_go_to_the_long_term_store`,
  `a_stage_is_reached_at_each_share_of_the_daily_max`,
  `stages_and_commission_rewards_share_the_daily_cap`, `taking_claims_every_reached_stage_once`,
  `taking_at_the_shared_cap_is_refused_with_reward_max`,
  `a_new_day_clears_points_and_claims_but_keeps_the_long_term_store`,
  `a_chest_earns_by_its_level_and_one_without_a_level_counts_as_common`,
  `spent_resin_moves_one_stage_per_resin_price_from_the_store`,
  `spent_resin_moves_no_more_than_the_store_holds_or_the_bar_has_room_for`; in `daily.rs`:
  `encounter_points_need_the_page_open`, `a_claim_grants_one_commission_drop_per_stage`,
  `claimed_stages_count_toward_the_commission_reward_cap`,
  `claimed_stages_count_toward_the_score_reward`, `points_reset_on_the_next_day`,
  `a_finished_parent_quest_earns_points_but_a_commission_quest_does_not`,
  `spent_resin_draws_stored_points_onto_the_bar_and_tells_the_client`,
  `the_claim_request_answers_with_the_items_and_the_new_bar`,
  `the_flagged_score_claim_takes_open_stages_before_the_score_reward`,
  `the_burst_sends_cities_data_vars_the_task_list_then_the_encounter_bar`. In resources: the
  config's defaults, a partial override and an unknown key (`server/daily_attendance.rs`), and
  the absent and present file (`tests/load.rs`).
- `coop.rs`: `a_chapter_moves_to_cond_meet_when_its_conds_hold`,
  `a_point_is_locked_until_a_previous_point_finishes`,
  `failing_a_main_coop_resets_the_point_and_keeps_save_points`,
  `a_coop_reward_is_granted_once`.
- `personal_line.rs`: `unlock_checks_level_then_pre_quests_then_keys`,
  `redeeming_needs_enough_finished_commissions`.
- `persist_tasks.rs`: one round-trip test per tag.

In-game checks live in `docs/CATALOGUE.md` (9, the QST features) under the feature each proves:

- Talks and givings: QST-97, QST-106.
- Commissions and encounter points: QST-113, QST-122, QST-123, QST-124, QST-125, QST-126.
- Hangouts: QST-130.
- Story keys: QST-233, QST-137.
- Bargains: QST-103.

## References

- hk4e-sources: `gameserver/src/player/talk/player_talk_comp.cpp` (`onTalk`, `execTalk`,
  `tryAddFisrtMetNpc`, `notifyAllData`), `gameserver/src/player/talk/bargain.cpp` (`activate`,
  `offerPrice`, `terminate`), `gameserver/src/player/giving/player_giving_comp.cpp`
  (`onItemGivingReq`, `onTakeBackGivingItemReq`, `activeGadgetItemGiving`),
  `gameserver/src/player/player_daily_task_comp.cpp` (`generateDailyTask`, the `chooseTaskFrom*`
  functions, `onMonsterDie`, `execFinishAction`, `onDailyTaskFinish`, `takeScoreReward`),
  `gameserver/src/player/rand_task/player_rand_task_comp.cpp`,
  `gameserver/src/player/coop/player_coop_comp.cpp` (`refreshChapterConds`, `startCoopPoint`,
  `saveMainCoop`, `finishMainCoop`, `tryFailMainCoop`, `canAcceptCoopPointNormalQuest`),
  `gameserver/src/player/personal_line/player_personal_line_comp.cpp` (`unlockPersonalLine`,
  `redeemLegendaryKey`, `onDailyTaskRewardEvent`),
  `gameserver/src/player/quest/player_quest_comp.cpp` (`updateServerCondMeetStatus`).
- Grasscutter: `src/main/java/emu/grasscutter/game/talk/TalkManager.java`,
  `src/main/java/emu/grasscutter/server/packet/recv/HandlerNpcTalkReq.java`,
  `src/main/java/emu/grasscutter/game/player/PlayerProgressManager.java`.
- AstaPS: `src/main/java/emu/grasscutter/game/talk/` and its giving and daily task managers.
- animegamedata2: the tables in Data.
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_npc.proto`, `cmd_quest.proto`,
  `cmd_coop.proto`, `retcode.proto`.

## Tasks

- [x] Resources: rows for talk, giving, bargain, daily task, rand task, coop, personal line tables.
- [x] `talk.rs`: tests, then `on_talk`, the talk exec table, the cond-meet list; the `NpcTalkReq`
  handler (in this crate, no 032 seam handler).
- [x] Recover the three post-3.4 talk execs by 059's rule, with their evidence and in-game items.
- [x] `giving.rs`: `check_offer` tests, then the request handlers.
- [x] `bargain.rs`: transcribe `offerPrice` into `offer` with branch tests, then handlers.
- [x] `daily/refresh.rs`: `generate` tests, then code; `daily/mod.rs` progress and finish.
- [x] `coop.rs`: state machine tests, then handlers.
- [x] `personal_line.rs`, `rand_task.rs`: tests, then code.
- [x] `persist_tasks.rs` and messages: round-trip tests, then entries; burst hooks.
- [x] Wire 059's M5+ handlers to these modules; record the in-game items; full gate.
- [x] Encounter points: `daily/attendance.rs` rule tests, then the rules; earning from chests
  and parent quests, the claim, the shared cap, the resin release; `DailyTaskCompBin` fields 11
  to 15; amounts from `Server/DailyAttendanceConfig.json`.
- [x] Encounter point messages: `DailyAttendanceDataNotify` in the burst and after each change,
  `DailyAttendanceTakeRewardReq` on `take_attendance_reward`, `TakeDailyTaskScoreRewardReq` with
  its claim-attendance path.
- [x] Common pool from `Server/DailyTaskPool.json`: loader and fixture tests, then the draw's
  tag, related tag and satisfied cond tests, then `generate_tasks` builds the pool from it.
- [x] Coop graph step (design: Progress 11-24-2026 17:38): `BinOutput/Coop` loader and point
  row fields, then `coop.rs` tests on `todo!()` stubs, then unlock, start, save, finish, the
  point finish by quest, the save point contents and conds, the `MAIN_COOP_*` watcher leaves.

## Open questions

1. Settled from the 7.2 client (009's 11-27-2026 progress entry): `SaveCoopDialogReq` is base
   command 1866, 7.2 9800, answered by `SaveCoopDialogRsp` (1867, 7.2 25449). The handler is
   built (QST-135, 11-27-2026 progress entry).
2. Encounter points: what do `DailyAttendanceDataNotify` fields 1 and 13 and
   `DailyAttendanceTakeRewardRsp` field 9 carry, and does the score request's bool mean "claim
   the open stages too"?
3. Encounter points: the page's "Use Long-Term Encounter Points" button sends a request not yet
   traced. The server releases the store on resin spent by itself (human rule); does the
   button add anything, such as choosing when the release happens?
   still to build (QST-135).
2. Settled from the 7.2 client (009's 11-27-2026 progress entry): `DailyAttendanceDataNotify`
   1 is the stage reward's preview (`reward_id`), which the server fills; no 7.2 reader of the
   notify's 13 or the reply's 9 was found. The score request's bool is "claim the open stages
   too": the client sets it from the dialog it opens when stages are claimable.
3. Settled from the 7.2 client (same entry): the commission module sends only the claim, the
   flagged score claim and the city choice, so no request releases the long-term store; the
   release on resin spent stands.
4. Answered (human, 11-26-2026): keep the slot order as picked. Official 3.4's
   `ConstValueExcelConfigMgr` getters are not in the sources. In use: `RAND_TASK_REFRESH_PARAM`
   task num, min cd, max cd, weight, destroy dist, reward cap (1, 3600, 7200, 50, 100, 10);
   `RAND_TASK_COMP_PARAM` comp num, open level, min dist (1, 14, 60); `RAND_TASK_POINT_PARAM`
   point min and max dist (40, 80). The drop's surround range (official `getKillDropSightRange`)
   is still unread: every player in the scene is paid.
5. Answered (human answer 2026-11-26): `ServerCondMeetQuestListUpdateNotify` sends only the
   changes against the last list sent to the player, not official 3.4's resend of every checked
   quest. The full list stays in the login burst. The 7.2 message has both `add_quest_id_list`
   and `del_quest_id_list`, so a removal goes out as a delta too. "If something breaks, revert":
   the change is one commit.
6. Encounter chest tiers: the 7.2 client labels the `_Lv4` chest 70211121 a precious chest, while
   the build followed the 11-24 ruling (`Lv3` precious, `Lv4` luxurious). Answered (human,
   11-28-2026): follow the client's labels and official 3.4's points. Built (QST-123, 12-01
   entry): the tier is the `_Lv` digit as official 3.4 names the chests, which agrees with the
   client's label for 70211121. The official amounts are server-only
   (`079#encounter-point-amounts`), so the defaults stay.

## Progress

- [11-19-2026] (11:15:00) Slice A design, each official 3.4 (`PlayerTalkComp`, `Bargain`,
  `PlayerGivingComp`, `NpcHandler`, `PlayerQuestComp`) where it disagrees with the text above:
  - Resources: `TalkRow { id, quest_id: MainQuestId, finish_exec: Vec<TalkExec> }` with
    `TalkExecType` (3.4's 17 names and the five 7.2 adds the data uses) and `TalkTables::talks_of`;
    `GivingRow`, `GivingGroupRow`, `GivingMethod`; `BargainRow`. All in `QuestTables`. The 7.2
    giving keys `PHEBMEIHLID` and `LNHJCHKAFID` are 3.4's `isMpEnable` (AstaPS-Resource names it,
    all 801 shared rows agree) and `isReset` (the one 3.4 field left); the bargain keys
    `CGPPAACMLLK` and `GNCHFFNAKOO` are `singleFailMoodDeduction` and `moodAlertLimit`, equal on
    all 11 rows, so either serves.
  - `NpcTalkReq` is this crate's request handler, no seam: official checks no NPC entity and no
    distance; no scene (`WorldReads::location` empty) is `FAIL`, then the current avatar off the
    scene (`WorldReads::cur_avatar_on_scene`) is `AVATAR_NOT_ON_SCENE` (103). `on_talk`: unknown
    talk `FAIL`; `current = talk`; finish execs in data order, a type with no handler skipped
    (official `default:`), a failing one stops the talk with `FAIL` and leaves `current` set
    (official); then the accept check for `COMPLETE_TALK` (cond: `params[0] == current`), contents
    `COMPLETE_TALK` (`params[0]`) and `COMPLETE_ANY_TALK` (`param_str` list), event `TalkFinished`,
    `current` cleared. The response echoes `entity_id`, `talk_id` as `cur_talk_id` and
    `npc_entity_id`.
  - Talk execs built: `SET/INC/DEC_QUEST_VAR` (index, value, parent id; the parent must be live, the
    write result is ignored as official), `SET/INC/DEC_QUEST_GLOBAL_VAR` (key, value),
    `SAVE_TALK_ID` (a known talk id; a new one sends the full `FinishedTalkIdListNotify`). Not built:
    `NOTIFY_GROUP_LUA` and `SET_GAME_TIME` (their intents are 059 slice B's, not on main),
    `SET_GADGET_STATE` (no gadget talk state), `TRANS_SCENE_DUMMY_POINT` (no dummy point table), the
    daily task var execs (slice B). The gate blocks a main whose talks (`questId`) name a talk exec
    with no handler.
  - Met NPCs are first-met ids, added only by `MeetNpcReq` (`NpcExcelConfigData.firstMetId`), which
    the maintainer-supplied 7.2 version dump does not map, so it is not built; the set is saved and
    sent at login. Official adds no NPC on talk.
  - Talk-accepted quests (official `updateServerCondMeetStatus`): runtime set; a quest with a
    `COMPLETE_TALK` accept cond is in it when not live, its main repeatable or never finished, and
    its accept conds hold with `COMPLETE_TALK` read true but not as they are. Run after the accept
    checks by cond, the quest var accepts and the post quests, silently at login; the notify lists
    each checked talk quest as added or deleted. Official sends it even with nothing checked; this
    build sends only when a talk quest was checked (agent). The full set follows `QuestListNotify`
    in the quest burst.
  - Giving: `Givings` (id to `finished`, `last_group`), saved. `activate` (official
    `activeItemGiving`: refused for an unknown row or a finished non-repeatable record, else the
    record restarts unfinished; `GivingRecordChangeNotify`; accepts for `ITEM_GIVING_ACTIVED`),
    `deactivate` (drops it with an `is_deactive` notify). `ItemGivingReq` in order: each item line a
    repeat `FAIL`, then a zero count `ITEM_COUNT_NOT_ENOUGH`; no items `ITEM_COUNT_NOT_ENOUGH`; no
    record `GIVING_NOT_ACTIVED`, finished `GIVING_IS_FINISHED`, no row `NOT_FOUND_CONFIG`, no scene
    `FAIL`, not held `ITEM_COUNT_NOT_ENOUGH`, then pure `check_offer`: `EXACT` the exact item map,
    `GROUP` every item in one of the groups and the total equal to `givingGroupCount`, `VAGUE_GROUP`
    one item line of `givingGroupCount` whose group is answered, anything else (7.2's `FAST`)
    `FAIL`; wrong items `GIVING_ITEM_WRONG`. Then pay (`ITEM_GIVING`) when `isRemoveItem`, a
    repeatable giving that removes nothing `FAIL`, record finished, notify, accepts for
    `ITEM_GIVING_FINISHED`, content `FINISH_ITEM_GIVING` set to 1, event `ItemGivingFinished`, and a
    repeatable `isReset` quest giving restarts. Not built: gadget givings and
    `TakeBackGivingItemReq` (only gadget givings take back, and the `ActiveGadgetItemGiving` binding
    is unbuilt), the `FAST` method (post-3.4).
  - Bargain: runtime `Bargains`. `start` (exec `START_BARGAIN`): an unknown row refuses; a started
    bargain is left alone; otherwise expected price and mood are drawn evenly from the two-entry
    `expectedValue` and `randomMood`, low limit `expected - space` (wrapping `u32`),
    `BargainStartNotify`. `stop` (exec `STOP_BARGAIN`): `BargainTerminateNotify` if started, back
    to unstarted. Pure `offer`: below the low limit the mood drops by the deduction, under
    `moodLowLimit` it is `COMPLETE_FAIL`, else `SINGLE_FAIL` with param 1 when `(price - low) /
    space >= -0.3`; at or above it `COMPLETE_SUCC` with param 0 past the expected price, 2 when
    `(price - low) / space <= 0.3`, else 1; unstarted, finished or `space` 0 refuse. Success pays
    `price` of `itemId` (`BARGAIN_DEDUCT`) when `deleteItem` and held. `BargainOfferPriceReq`: not
    in the map 404, finished 405, a refused offer `FAIL`; a complete result runs `BARGAIN_SUCC` or
    `BARGAIN_FAIL` set to 1 and emits `BargainFinished`. `GetBargainDataReq` (404, 405, snapshot)
    and `GetAllActivatedBargainDataReq` (started ones). Official holds no item check before an
    offer; `ITEM_LESS_THAN_BARGAIN` is not built.
  - The maintainer-supplied 7.2 version dump maps none of `ItemGivingReq`,
    `BargainOfferPriceReq`, `GetAllActivatedBargainDataReq`; the handlers are registered and wait on
    their recovery. `MeetNpcReq` is recovered: 7.2 cmd 25332, `npc_id` at field 8.
  - Post-3.4 talk execs: none recovered. Talk finish execs run on the server, so the 7.2 client holds
    only their names; `NOTIFY_GROUP_LUA_TALK_FINISH` (55 uses, a group list) needs a group event
    3.4 lacks and none of the 18 of its 41 groups the pack ships handles one; `UNLOCK_EVENTS_ITEM`
    (`4001` or `4004`, an entry) names a table and state 3.4 lacks; `CHANGE_WEAPON_MODE` (an id and
    0 or 1) names client weapon state with no server field. Also left: `FINISH_ANECDOTE` (44) and
    `CHANGE_OPENSTATE` (2), 7.2 names the plan missed.
  - Saves: `player-quest/talks` (`TalkCompBin`), `player-quest/givings` (`GivingCompBin`, a giving
    the pack lacks dropped with `warn!`). Bursts: rank 800 `MetNpcIdListNotify` then
    `FinishedTalkIdListNotify`, rank 2000 `GivingRecordNotify`.
  - Tests: talk exec order, failure and skip, the cond and contents, the cond-meet difference;
    `check_offer` per method; activate and deactivate; one `offer` test per branch; save round
    trips. In-game: talk finishing a step, a talk-offered quest, giving and bargain (blocked on the
    unmapped requests).
- [11-19-2026] (11:44:47) Slice A built on `feat/player-quest-talk`, as designed above except:
  - `talk.rs`, `cond_meet.rs`, `giving.rs`, `bargain.rs` and `persist_tasks.rs` in
    `open-shen-player-quest`; the talk, giving and bargain rows in `QuestTables`; retcodes 404, 405,
    609, 631, 632, 633 in `open-shen-types`; `RANK_TALK` (800) and `RANK_GIVING` (2000) in the
    game's burst table.
  - The cond-meet check is `QuestOp::CondMeet`, queued after the accepts it follows so it reads
    their result. Accepting a talk quest can send two deletes (the talk's accept round, then the
    new parent's quest var round); official runs both rounds too.
  - The cond-meet set also skips a quest whose main the gate blocks, as the plan text asks; official
    has no gate.
  - The post-3.4 talk execs: none recovered; the evidence is the design entry above.
  - The recovery of the three execs is ticked as done with that outcome; no in-game item follows.
  - 059 slice B reached main during this build and is not merged here. The merge must: move
    `ActiveItemGiving`, `DeactiveItemGiving`, `StartBargain` and `StopBargain` into main's sorted
    `EXECS`; swap `talk::param` for `ExecParams` (it needs a constructor from a param slice, as
    `TalkExec` is not a `QuestExec`); keep `QuestId(91301)`/`MainQuestId(913)` for 059's
    `PROGRESS_*` (this branch uses 931 to 935); and rebuild `cond.rs`'s M5 lists from both sides.
  - Then, as follow-ups: the talk `NOTIFY_GROUP_LUA` (quest id, then groups; event by that quest's
    state) and `SET_GAME_TIME` (float hours) onto 059's `NotifyGroupLua` and `SetGameTime` intents.
  - Left for slice B: daily commissions, rand tasks, coop and personal lines, with their resources,
    saves and burst hooks.
- [11-19-2026] (11:52:05) Main merged into `feat/player-quest-talk`, with the merge follow-ups above done:
  - The giving and bargain execs sit in main's sorted `EXECS`; `cond.rs` lists them as
    `TALK_EXECS` beside 059's M5 lists, and `COMPLETE_TALK` and `COMPLETE_ANY_TALK` count as built.
  - Talk exec params read through `ExecParams::new`; `talk::param` is gone.
  - Talk `SET_GAME_TIME` is official's quest version: hours as a float, a missing param fails, a
    bad number reads 0. Both execs now share `exec::request_game_time`.
  - Talk `NOTIFY_GROUP_LUA` differs from the quest exec: param 0 is a quest id, param 1 a trimmed
    group list, and each group's scene comes from the scripts (`WorldReads::group_scene`, official
    `getSceneIdByGroupId`). A quest the player lacks is skipped; a quest neither unfinished,
    finished nor failed, a group in no scene, or a group out of reach
    (`WorldReads::reaches_group`: not loaded, or in a scene neither the player's dungeon nor their
    own world) fails the talk, as official.
- [11-19-2026] (12:33:39) Review fixes on `feat/player-quest-talk`: `NpcTalkReq` answers 103 with
  the current avatar off the scene; quest `SET_GAME_TIME` reads a bad hour as 0 like the talk one,
  both through `request_game_time`, and the talk global var execs call the quest ones'
  `change_global_var` (official's unseen `strToNum<float>` may keep a prefix such as `7.5x`, which
  reads 0 here; the 7.2 data has only clean hours); giving lines are checked one at a time; a talk
  `NOTIFY_GROUP_LUA` group out of reach fails the talk; the cond-meet flush waits for the last
  queued `QuestOp::CondMeet`, so a quest checked again in one drain is judged after its accepts.
- [11-19-2026] (14:48:53) Slice B design, each official 3.4 (`PlayerDailyTaskComp`,
  `PlayerRandTaskComp`, `PlayerCoopComp` with `CoopHandler`, `PlayerPersonalLineComp` with
  `QuestHandler`, `PlayerQuestComp` and `PlayerTalkComp` for the hooks) where it disagrees with
  the text above:
  - Resources: `DailyTaskRow` (no `type` is a quest task, finished by one notify),
    `DailyTaskLevelRow`, `DailyTaskRewardRow`, `CityTaskOpenRow` (7.2 ships it; its one scrambled
    list, `MHICGGPGPLA`, is 3.4's `backupVec`), `RandTaskRow`, `RandTaskRewardRow`, `MainCoopRow`,
    `CoopChapterRow`, `CoopPointRow`, `CoopRewardRow`, `PersonalLineRow`, all in `QuestTables`.
  - Daily pools: 3.4 has no pool table. Generation runs the refresh-times pool
    (`CONST_VALUE_DAILY_TASK_OPEN_CUSTOM_POOL`, one list per refresh count, so the first refresh
    issues its four tasks), the sure pool, the possible pools, then the common pool (a random
    unlocked city, `num` of its `poolId`s by selection sampling, one task per pool by `weight`,
    the city's backup list when a pool has no candidate). 7.2 rows carry no `weight`, tags,
    satisfied conds, finish actions or cycle counts, so: the sure and possible pools (fed only by
    finish actions) and the finish actions are not built; the common pool is built and tested but
    not run live, as 7.2 has no weights to draw by (reading them as 0 would issue the backup list
    every day); tags, conds, cycle counts and exclusive NPCs are absent and pass. `generate` is
    pure over `GenerateInput { count, rows, refresh_times, custom, common: Option<CommonPool> }`
    with the draws passed in; maps official iterates unordered are walked in id order (agent).
  - Daily state: `DailyTasks { tasks, vars, last_refresh, refresh_times, total_reward_num,
    score_level, score_taken, finished_num, filter_city, random_city }`, saved as
    `player-quest/daily-tasks`; runtime: the finished tasks whose groups wait 1800 s before
    unregistering (a timer each, cleared at `Leaving`; a relogin inside the reconnect grace is no
    leave and keeps them, as official `onLogin`). Official `tryRefresh` is a same-day check
    on `last_refresh` against 054's `DailyRules`; it runs on `DailyRefresh`, at `Login` (silent,
    before the burst), when a city's open quest finishes with no task held, on the score talk,
    and before every progress event, which is dropped when it refreshed. A refresh clears
    (unregisters scene groups, cancels quest tasks' parents, resets score and finished count;
    vars, refresh count and filter city stay), then stops unless a city is open, generates, sets
    `last_refresh` only when a task was issued, starts (scene tasks push
    `RegisterDailyTaskGroups { uid, task_id, scene_id, groups, revise_level }`, the scene of the
    first group from `WorldReads::group_scene`; quest tasks run the `DAILY_TASK_START` accepts)
    and broadcasts. Official 3.4 has no centre or distances on the intent; `revise_level` is
    official `findGroupReviseLevel` of the player's level (7.2 ships `groupReviseLevel` on 11 of
    the 12 level rows), and world-group does not apply it yet.
  - Progress: `daily::on_event(world, player, DailyEvent)` with `Monster`, `Gadget`, `Chest` and
    `Challenge` (success only), routed by the seam to the world owner; the task must be started
    and the event's group in its `newGroupVec`; `MONSTER_NUM` any, `MONSTER_ID_NUM` and
    `MONSTER_CONFIG_NUM` param 0 or the id, `GADGET_ID_NUM` and `GADGET_CONFIG_NUM` the id,
    `CHEST_CONFIG` the config id, `CHALLENGE` the challenge and group. `GATHER` is not built (no
    7.2 use, no point type on the world event). Each match adds 1; at `finishProgress`:
    `DailyTaskProgressNotify`, the reward, the delayed unregister, then the same notify to guests.
  - Reward: the host, then each guest in the host's world, count `finished_num`; under
    `CONST_VALUE_DAILY_TASK_PARAM[3]` and with a city open, the task's drop (the player level band
    when the task was issued) rolls with `DAILY_TASK_HOST` or `DAILY_TASK_GUEST`, else
    `ShowMessageNotify` 3; each emits `DailyTaskFinished { uid, task_id, rewarded }`. Score: the
    talk `PARAM[2]` refreshes, then needs the own world, `PARAM[1]` finished (1330) and not taken
    (1331), marks it taken, checks and grants the level row's score drop (`DAILY_TASK_SCORE`) and
    sends `DailyTaskScoreRewardNotify`. `PARAM` indices 0, 1 and 3 all read 4 in 7.2.
  - Vars (official `setDailyTaskVar`): an index past `CONST_VALUE_DAILY_TASK_PARAM2[0]` or a task
    the pack lacks refuses; `TaskVarNotify`, `DailyTaskVarChanged`, then the `DAILY_TASK_VAR_EQ`,
    `GT`, `LT` accepts and `start_all`. Quest and talk `SET_DAILY_TASK_VAR` take task, index,
    value; `INC` and `DEC` take task and index and move by 1. Conds `DAILY_TASK_START` (held and
    unfinished) and `DAILY_TASK_VAR_*` (missing reads 0). Exec `NOTIFY_DAILY_TASK` adds progress
    to a quest task when the running quest is finished, the player is home, and no refresh ran.
    The other `DAILY_TASK_*` conds and `DAILY_TASK_COMP_FINISH` have no 3.4 handling.
  - `DailyTaskFilterCityReq`: the same city is 0; an unknown city 5, one whose quest is not
    finished 1333; set, no notify. Burst 1700: `DailyTaskUnlockedCitiesNotify`,
    `DailyTaskDataNotify`, `TaskVarNotify`, then `WorldOwnerDailyTaskNotify` to the owner (official
    sends that one on world entry, and it is the only task list the client gets; agent).
  - Rand tasks: `RandTasks { reward_num, last_reward }` saved; `reward_num` reads 0 on another day
    (054's boundary) and `record_reward` adds one, as official `getRewardNum`, `updateRewardNum`;
    `RandTaskTables::drop_id` is official `findDropId`. `can_reward` and the grant are not built:
    official `getRandTaskRewardMaxNum`'s const row is unrecovered.
  - Coop: `CoopBook { chapters, viewed, point, mains, opening }` (`mains` key 0 the live coop),
    saved as `player-quest/coop`. Chapters open by `beginTimeStr`, read at login; conds
    `FINISH_QUEST`, `PLAYER_LEVEL`, `COOP_POINT_FINISH`, `CHAPTER_END_ALL_FINISH`,
    `CHAPTER_END_FINISH_COUNT` (`AVATAR_FETTER_LEVEL` false: no fetter level); an opening chapter
    not unlocked is sent `COND_NOT_MEET` (never `COND_MEET` while no graph exists, as the text
    above asks) with its 1-based lock reasons in
    `CoopDataNotify`, rechecked on level up and quest finish with `CoopChapterUpdateNotify`.
    Every graph step refuses: `UnlockCoopChapterReq` runs 9601, the unlocked check, 9602 and the
    cost check, then `FAIL` where official reads the graph's start confidence, paying nothing;
    `StartCoopPointReq` checks multiplayer, the point row, 9601 and the current point, then answers
    `COOP_POINT_LOCKED` as the text above asks (official answers `FAIL`, as no chapter unlocks);
    `SaveMainCoopReq` `FAIL` (its first check is the graph's save points); `FinishMainCoopReq`,
    `CancelCoopTaskReq`, `TakeCoopRewardReq` (grant once, 9605, 9602) and
    `SetCoopChapterViewedReq` are official over state no request can fill; `SaveCoopDialogReq` 0.
    Conds `MAIN_COOP_START`, `MAIN_COOP_ENTER_SAVE_POINT`, contents
    `MAIN_COOP_ENTER_SAVE_POINT`, `MAIN_COOP_ENTER_ANY_SAVE_POINT` and exec `FAIL_MAINCOOP` read
    the live coop. Not built: CGs, the 60 s opening timer (every 7.2 chapter has opened), point
    entry on quest start and the rollback hooks.
  - Personal lines: `PersonalLines { unlocked, finished_daily_tasks }` saved, a runtime
    unlockable-check set. Unlock (official `unlockPersonalLine`): open state 57 (8004), row
    (`FAIL`), already unlocked (`FAIL`), the line's `startTime` (8006), the chapter's level (8005
    with the level), the first unfinished pre quest under the lowest chapter level (8007 with the
    chapter), then one key paid (`UNLOCK_PERSON_LINE`), the `PERSONAL_LINE_UNLOCK` accepts and
    `start_all`; no notify. Redeem: open state, `CONST_VALUE_PERSONAL_LINE_CONFIG[1]` finished
    commissions (8003; the client text says one key per 8), the key cap through player-core's
    check (8002), grant one key (`DAILY_TASK_EXCHANGE_LEGENDARY_KEY`), counter to 0, prop 10041.
    A rewarded commission adds one, capped there. `PersonalLineAllDataReq` lists ongoing,
    unlockable and locked lines. Level up and a pre quest finishing recheck the lines and send
    `PersonalLineNewUnlockNotify` for those that became unlockable. Not built: chapter pre-open
    (activities), the start time timer (every 7.2 line has started).
  - The 7.2 dump maps no `DailyTaskFilterCityReq`, `UnlockCoopChapterReq`, `CancelCoopTaskReq`,
    `TakeCoopRewardReq`, `SaveCoopDialogReq`, `SetCoopChapterViewedReq`,
    `UnlockPersonalLineReq`, `RedeemLegendaryKeyReq` or `PersonalLineAllDataReq`; their handlers
    are registered and wait on recovery.
  - Tests: `generate` per stage; progress matching; reward counting and the guest reason; score;
    vars and the conds and execs over them; filter city; personal line unlock order, redeem and
    the counter cap; rand reward count across a day; coop opening chapters, lock reasons, the
    refusals; one save round trip per new tag.
- [11-19-2026] (15:17:33) Slice B built as designed above; `daily.rs`, `personal_line.rs` and
  `coop.rs` were written before their tests, so those tests were never seen failing first. The
  gate is recorded below. Gaps and picks:
  - Blocked by data: the common daily pool is built and tested but not run (7.2 rows carry no
    `weight`), so only the first refresh's custom pool issues tasks; the sure and possible pools
    and finish actions (no 7.2 fields); the rand task cap and grant (const row unrecovered); every
    coop graph step (no point graphs, so no chapter unlocks and `StartCoopPointReq` answers
    `COOP_POINT_LOCKED`); the coop save point contents (no graph to raise them).
  - Blocked by protocol: the base schema gives `DailyTaskFilterCityReq` and `SaveCoopDialogReq`
    no command id, so neither handler is registered (`daily::on_filter_city` is ready); the
    other unmapped requests are registered and wait on the 7.2 dump.
  - Not built: `GATHER` progress (no point type on the world event), guest-side commission tests
    (the harness holds one player), chapter pre-open and the personal line and coop opening
    timers.
  - Agent picks: login seeds the personal line unlockable set silently and later rechecks notify
    only new lines; coop chapter updates go out only when a chapter's lock reasons changed;
    `is_have_progress` reads a non-zero current point; the 8007 chapter is the lowest-level one
    with no level-limit floor; a blank or unparsable start time has passed; quest tasks count no
    world events.
  - Gate: fmt, workspace clippy and workspace tests pass with the 7.2 pack set (5150
    passed, postgres tests skipped without a URL); every in-game item is recorded unticked.
- [11-19-2026] (15:54:37) Review fixes on `feat/player-quest-daily-coop`; each behaviour change
  had its test seen failing first, while the tests added for unchanged paths cover code-first
  code. These supersede the entries above where they disagree:
  - Daily: `DailyTaskLevelRow` reads `groupReviseLevel`; `RegisterDailyTaskGroups` carries
    `revise_level` from `DailyTaskTables::group_revise_level`. The seam does not forward it:
    world-group's dynamic groups take no revise level and nothing applies
    `GroupRecords::revise_level` to spawns yet (world-group follow-up). A var index at or past
    `CONST_VALUE_DAILY_TASK_PARAM2[0]` is refused before any arithmetic. The test pack gives
    `PARAM` slots 0, 1 and 3 their own values; login, `DailyRefresh`, the score talk and the
    1800 s unregister timer have tests.
  - Personal lines: `refresh` follows official `refreshPersonalLineAndRefreshTime`: no open state
    check, a runtime locked set (official `cannot_unlock_personal_line_set_`) seeded silently at
    login, and only lines leaving it are announced. `check_unlockable` follows official
    `isPersonlineUnlockable`: a line with no start quest skips the pre quests, and only an
    unfinished pre quest whose chapter needs less than the player's level limit (and less than
    the best so far) refuses with 8007; none is success. `unlock` emits `PersonalLineUnlocked`.
  - Coop: opening chapters are always `COND_NOT_MEET` while no graph exists. `FAIL_MAINCOOP`
    needs param 0 and sends it as `textmap_id`; clearing progress sends the coop `INVALID` in
    `MainCoopUpdateNotify` and cancels the live parents of its quest series, then the fail sends
    `CoopProgressUpdateNotify`, `CoopChapterUpdateNotify` and `MainCoopFailNotify`.
    `is_have_progress` is true while a coop is held, official's `main_coop_map` check.
  - Agent pick: the story key price is `CONST_VALUE_PERSONAL_LINE_CONFIG[1]` (8 in 7.2).
    hk4e-sources calls `getDailyTaskTransferLegendaryKeyNum` without showing its row; the 7.2
    client text says one key per 8 commissions, the only 8 in the row.
  - The Data table's "legendary key constant: gap" and "daily pools: commissions issue nothing"
    rows are superseded: the key constant is the pick above, and the first refresh's custom pool
    (`CONST_VALUE_DAILY_TASK_OPEN_CUSTOM_POOL`) issues tasks while every later day stays empty.
    The earlier picks on the unlockable set, `is_have_progress` and the 8007 level floor are
    replaced by the entries above.
- [11-19-2026] (16:05:16) Second review fix: a `FAIL_MAINCOOP` sends `CoopChapterUpdateNotify`
  only for an unlocked chapter, as official `notifyChapterUpdate` does; a locked one sends nothing.
- [11-19-2026] (16:22:15) Follow-ups on `feat/world-group-daily-revise`: the seam forwards
  `RegisterDailyTaskGroups.revise_level` to 046's `register_daily_task_groups`, which applies it
  to a daily group loaded with no save, and 049's spawn level adds it, superseding "world-group
  does not apply it yet" and "the seam does not forward it" above. 053 binds `FinishRandTask`
  with official's group and world scene checks only: the rand task finish is official's scene
  encounter, not this crate's, so `rand_task::on_finished` stays unbuilt and every call answers
  0 or -1.
- [11-19-2026] (21:59:49) Server-side-only data this plan meets is recorded in 079 entries
  `079#server-group-block-and-scene-lua`, `079#post-34-quest-talk-and-watcher-server-types`,
  `079#random-tasks-and-encounter-quests`, `079#daily-commission-pools`.
- [11-20-2026] (01:37:55) Every talk exec of Prologue Acts I to III's mains has a handler; `quest-report` names no
  talk-side block in the opening chain.
- [11-20-2026] (02:51:05) No talk exec in the 7.2 data grants or removes a trial avatar; Acts I to
  III do it through quest execs only, built in 059's `exec/trial.rs` on
  `feat/player-core-trial-avatars`.
- [11-20-2026] (08:15:12) `TRANS_SCENE_DUMMY_POINT` design on `feat/player-quest-slice-b-part-2`,
  official 3.4 `PlayerTalkComp::execTalk`, now that 039 reads `SceneDummyPoints`:
  - Two params or the talk fails; `params[0]` the scene (strict number), `params[1]` the point.
    3.4 reads a dummy point name (5 of the 30 7.2 uses, each found in its scene's dummy points);
    a name the scene lacks fails the talk. The other 25 carry `[3_13648:x,y,z]` with an optional
    rotation, the form 059 reads for `LEAVE_SCENE_RANGE`, so it is read the same way (agent pick:
    the place, with the rotation when given); an unreadable one fails the talk.
  - Pushes `TransferToScenePoint { uid, scene_id, point }` with `ScenePoint::Named` or
    `ScenePoint::Placed { pos, rot }`. Agent pick: an intent of this crate rather than the table's
    player-core `TransferPlayer`, which has no executor or talk reason. Outside the player's own
    world the talk fails (official `findScene` looks in the own world; `WorldReads::own_world`),
    and a placed point in a scene the pack lacks fails it too (official `findSceneScriptConfig`).
    The seam runs it through world-scene's `begin_transfer` with a new
    `TransferReason::TalkExec` (`ENTER_REASON_TALK_EXEC_TRANSFER`), a dummy point name as
    `TransferDest::DummyPoint`; a transfer `begin_transfer` refuses is logged, not a talk failure
    (official fails the talk when `jumpToScene` does, which the intent runs after).
  - Tests: `trans_scene_dummy_point_moves_to_a_named_point_or_a_placed_one` and
    `trans_scene_dummy_point_fails_on_a_missing_param_or_an_unknown_name` in `talk.rs`. The seam
    executor is wiring; in-game: 10003's talk moves the player to the point it names.
- [11-20-2026] (08:21:11) `TRANS_SCENE_DUMMY_POINT` built as designed above, both tests seen
  failing on a `todo!()` stub first: the `TALK_EXECS` entry, `TransferToScenePoint` and
  `ScenePoint` in 059's `intent.rs`, the `[id:x,y,z]` reader shared with `LEAVE_SCENE_RANGE`
  (`placed_point`), world-scene's `TransferReason::TalkExec`, and the seam executor in
  `seam/quest_exec.rs`. Contract note for 041: `TransferReason::TalkExec` enters with
  `ENTER_REASON_TALK_EXEC_TRANSFER` and the default `VISION_TRANSPORT`.
- [11-20-2026] (08:40:05) Review fixes: `TRANS_SCENE_DUMMY_POINT` fails the talk outside the
  player's own world (new read `WorldReads::own_world`, the seam keeps its own check) and on a
  placed point whose scene the pack lacks; test
  `trans_scene_dummy_point_fails_on_an_unknown_placed_scene_or_outside_the_own_world`, seen
  failing first. The 054 `TransferPlayer` dependency is replaced by `TransferToScenePoint`.
- [11-20-2026] (11:30:16) From 009's batch 4 (`fix/proto-v72-batch-4`), recovered from the 7.2
  client: `DailyTaskFilterCityReq` is 4468 (`city_id` 14) and became base command 1740.
  `SaveCoopDialogReq` and `Rsp` are not recovered: the coop module sends no request carrying a main
  coop id and a dialog id.
- [11-20-2026] (12:12:35) `daily::on_filter_city` is registered (official `onDailyTaskFilterCityReq`
  checked again: the response echoes the city whatever the retcode, a repeat is 0, an unknown city
  5, a city whose open quest is unfinished 1333, no notify). Test
  `the_filter_city_rsp_echoes_the_requested_city_on_success_and_refusal`, seen failing on a
  `todo!()` handler first; the in-game check is on the `daily.rs` index entry. `SaveCoopDialogReq`
  is not built: no 7.2 command was recovered, so it is open question 1.
- [11-21-2026] (15:47:09) Dropped the talk-offered quest in-game check from this list and
  `cond_meet.rs`'s entry: no 7.2 `Server/QuestAccept.json` row has a `COMPLETE_TALK` accept cond.
- [11-21-2026] (22:34:34) Gadget givings on `feat/script-player-vision-gadget-bindings`:
  `activate_gadget` (official `activeGadgetItemGiving`: an unknown row or a finished one-off is
  `FAIL`, else the record restarts with `is_gadget_giving`, its group and config id, its last
  group kept, and `GivingRecordChangeNotify` carries them; no quest accept, as official), saved in
  `GivingRecordBin` fields 4 and 5. `ItemGivingReq` refuses a gadget record on a quest giving
  (official -1). Not built: the take-back materials, so the "need take back first" refusal never
  fires, and `TakeBackGivingItemReq`. Tests seen failing on `todo!()` first.
- [11-21-2026] (23:20:59) A gadget hand-in's `ItemGivingFinished` carries its `GadgetGiving`, and
  053's `open-shen-script-player-quest` raises `EVENT_GADGET_GIVING_FINISHED` on that group in
  the player's scene (official `onItemGivingReq`). Not built: the offered materials kept on a
  gadget record (official `material_cnt_map`), read only by the unbuilt take-back; the 7.2
  `GivingRecord` field for them is unverified. Tests seen failing first. Not run in-game.
- [11-22-2026] (00:05:19) Gadget givings design on `feat/script-world-records-bindings` (053's
  `world-records` batch, orchestrator pick), each after official 3.4 `PlayerGivingComp`:
  - `GivingRecord` gains `gadget: Option<GadgetGiving>`, `GadgetGiving { group: u32, config: u32,
    materials: BTreeMap<ItemId, u32> }` (official `is_gadget_giving`, `group_id`, `config_id`,
    `material_cnt_map`); saved as `GivingRecordBin` fields 4 to 7 and sent on `GivingRecord`
    (`is_gadget_giving`, `group_id`, `config_id`, `material_count_map`). `GivingRow` reads
    `isTakeBack`.
  - `activate_gadget(world, player, giving, group, config) -> Result<(), Retcode>` (official
    `activeGadgetItemGiving`): no row `FAIL`; a finished record of a non-repeatable row `FAIL`; a
    finished record of an `isTakeBack` row still holding materials `FAIL` (take back first); else
    the record restarts unfinished as a gadget giving with the group and config and no materials,
    `last_group` kept, and `GivingRecordChangeNotify`. No quest accept, unlike `activate`.
  - `ItemGivingReq`: after the row check, a gadget record whose row is not `GIVING_TYPE_GADGET` is
    `FAIL`. On success a gadget record keeps the offered item map as its materials, and after
    `ItemGivingFinished` the event `GadgetGivingChanged { uid, giving_id, group_id, config_id,
    change: Finished }` is emitted.
  - `TakeBackGivingItemReq` (7.2 cmd 9292, `Rsp` 29228), `FAIL` in official order: no row, row not
    `isTakeBack`, no record, record not a gadget giving, row not `GIVING_TYPE_GADGET`, record not
    finished, no materials, no scene. Then the materials clear, `GadgetGivingChanged { change:
    TakenBack }`, and they are granted back with the stack limit (`GIVING_TAKE_BACK`). No record
    notify and the record stays finished, as official.
  - `gadget_items(world, player, giving) -> Option<Vec<ItemId>>` (official `getGivingItemList`):
    the material ids, ascending; `None` without the row, for a row not `GIVING_TYPE_GADGET`, or
    without a record.
  - 053's `script-player-quest` raises `GadgetGivingChanged` on the group of that id in the
    player's current scene: `EVENT_GADGET_GIVING_FINISHED` (113, `param1` config, `param2` giving,
    `uid`) or `EVENT_GADGET_GIVING_TAKEBACK` (115, same without `uid`).
  - Unit tests: `activate_gadget`'s refusals and restart, the gadget branch filling the materials
    and emitting the event, the type mismatch refusal, the take back order and refund, the item
    list, and the save round trip. In-game: echo conch group 199001018 (scene 9), blocked on
    `ItemGivingReq`'s 7.2 recovery.
- [11-22-2026] (01:13:27) Merged `main` into `feat/script-world-records-bindings`, one gadget
  giving left of the two batches, each part checked against official 3.4 `PlayerGivingComp`:
  - Kept from `feat/script-player-vision-gadget-bindings`: `GivingRecordBin` fields 4
    (`group_id`) and 5 (`config_id`), a gadget record read back when `group_id` is not 0, and the
    `GadgetGiving` field names `group_id` and `config_id`.
  - Kept from this branch: the materials (`GivingRecordBin.materials`, renumbered to field 6),
    the take-back refusal in `activate_gadget`, `TakeBackGivingItemReq`, `gadget_items`, the
    deactivate notify without gadget data and `GadgetGivingChanged`.
  - Dropped: this branch's `GivingRecordBin.gadget` flag (the group id says the same) and
    `ItemGivingFinished.gadget` (official `FinishItemGivingEvent` carries no gadget; the group
    hears `GadgetGivingChanged` instead), with its test
    `a_finished_giving_names_its_gadget_in_the_event`.
- [11-22-2026] (21:55:00) The Holy Lyre repair page that talks 37903 and 38303 open waits only on
  a `QuestListUpdateNotify` with its step at state 3, which the server sends. Findings and the
  runtime check that settles the freeze are in 059's progress of this date. Docs only.
- [11-23-2026] (11:13:30) Client recovery batch 5 on `fix/proto-v72-client-recovered-ids-5` (009):
  `ItemGivingReq` is 7.2 3192 (`giving_id` 2, `item_param_list` 10, `item_guid_count_map` 7; 7.2
  sends no giving type, which the handler never read), `BargainOfferPriceReq` 29926 (`bargain_id`
  15, `price` 11) and `UnlockPersonalLineReq` 28530 (`personal_line_id` 13), so their handlers now
  answer a 7.2 client. `PersonalLineAllDataRsp` carries the unlockable lines at 10 and the ongoing
  ones at 13: the 7.2 unlock reply handler moves a line from the first list to the second. Still
  unmapped: `RedeemLegendaryKeyReq` (three empty requests leave the quest module; none is tied to
  the 25939 reply), `MeetNpcReq`, `GetAllActivatedBargainDataReq` and the coop requests. The in-game
  checks are recorded in the v72 `INDEX.md`, not run.
- [11-23-2026] (16:02:41) Lead in-game R01.28 failed: unlocking line 9 spent the key and listed
  the line ongoing, but quest 1104001 was never accepted. The handler is right (official
  `onUnlockPersonalLine` only runs `tryAcceptQuestByCond(QUEST_COND_PERSONAL_LINE_UNLOCK)`); the
  data is not: no line's start quest has a `Server/QuestAccept.json` row (the seed's quest 0
  placeholder), so main 11040 is blocked `NoAcceptData` and nothing names the cond. The fix is 27
  `Inferred` overlay rows in the resource pack repository, each start quest waiting on
  `QUEST_COND_PERSONAL_LINE_UNLOCK` with its line id (the `PersonalLineExcelConfigData`
  `startQuestId` link); lines 18 (1204002) and 36 (1103301) keep the seed's wrong-shape chain
  for 080. The design text above that accepts `startQuestId` directly as
  `AcceptSource::PersonalLine` is superseded by official's cond-only accept. No code change
  (`fix/game-ingame-r01-r03-fails`); the in-game check in `src/INDEX.md` names the row.
- [11-23-2026] (16:55:20) The 27 rows are on the resource pack repository's branch
  `fix/game-ingame-r01-r03-fails` (not merged). A pack built from it loads in Open Shen's reader;
  the pack tool's `validate` refuses it at the first `Inferred` row only because its pinned Open
  Shen revision predates that source, as it refuses main's pack.
- [11-23-2026] (17:48:02) Encounter points design on `feat/feature-daily-encounter-points` (the
  "Encounter points" section above): the 7.2 client's rules for the bar, the stages, the shared
  four-a-day cap and the claim, recovered from its daily task module and handbook page; the
  amounts, the daily max and the reward row are agent guesses recorded in
  `079#encounter-point-amounts`. The messages wait on the protocol (open question 2).
- [11-23-2026] (18:24:03) Encounter points built on `feat/feature-daily-encounter-points`: the
  protocol carries the messages (27764, 4259, 20001, 7357, 7297), the amounts come from the
  optional `Server/DailyAttendanceConfig.json` with the human's defaults, spent resin releases the
  long-term store, and the notify and both replies are wired. Pure and resources tests seen
  failing on `todo!()` stubs first; the `daily.rs` integration tests were written with the code.
- [11-23-2026] (21:34:00) In-game T2-3 on `fix/game-ingame-t2-findings`: the run that saw no
  `DailyAttendanceDataNotify` used a server binary built without the encounter points (it lacks
  the `Server/DailyAttendanceConfig.json` overlay name every later binary carries); on the later
  build every login burst, fresh or rebound, sends it right after the commission notifies. The
  send rule is kept: open states 4104 and 4105 are what the 7.2 client names the page by
  (`OPEN_STATE_DAILY_ATTENDANCE_UNLOCK_LEVEL`, `_UNLOCK_QUEST`), and the burst already carries
  it. What else shows the handbook's commission tab (`MonoAdventureHandbookPage._taskBtn`) was
  not settled statically; a runtime trace is requested. The five checks stay unticked.
- [11-24-2026] (00:06:14) Common pool design on `feat/player-quest-daily-task-weights`, official
  3.4 `chooseTaskFromCommonPool`, `isDailyTaskSatisfied` and `addOneTask`:
  - Resource: `Server/DailyTaskPool.json`, one row per daily task id with the 3.4 columns the
    draw reads: `{"id", "weight", "tagVec": [{"value"}], "relatedTag", "statisfiedCondComb",
    "statisfiedCond": [{"type", "param1", "param2", "param3"}]}` (3.4's spelling kept).
    `DailyTaskPoolRow`, `DailyTaskTag`, `DailyTaskSatisfiedCond` and `DailyTaskConditionType` (3.4's 15
    `CONDITION_*` names) in `open-shen-resources`, read into `DailyTaskTables::pool`; an absent
    file is an empty table, unknown fields are refused. Tests: a row golden, an unknown field
    refused, the fixture's rows, an absent file loading empty.
  - Draw: `CommonPool { cities, pool, satisfied, related_tag_prob }`. A candidate is a row of the
    sampled `poolId` not picked yet, in `satisfied` (the ids whose conds hold, evaluated by
    `daily.rs` before the draw: comb `LOGIC_NONE` the first cond, `AND` all, `OR` any typed one,
    anything else false), meeting the exclude tags (each picked task's non-zero tags, compacted
    by index as `addOneTask` stores them; a candidate fails when its tag at index `i` is in set
    `i`), with a non-zero weight. When a candidate shares the first common pick's related tag,
    `CONST_VALUE_DAILY_TASK_RELATED_TAG_EFFECT_PROB` (in ten-thousandths, one `below(10000)`
    draw) narrows the pool to those. No candidate: the backup list, as before. Conds evaluated:
    quest finished, player level (`>=`, `<`), daily task vars (compared unsigned as official),
    quest global vars, scene point unlocked; the activity and achievement conds are not built
    and read false. Tests: first refresh custom, later refresh common with a fixture pool, the
    count never exceeded, tag exclusion, the related tag narrowing, each cond comb.
  - Not built: `taskCycleRefreshTimes` and the quest cycle counts (per-player saved state), the
    exclusive quest NPCs, replaced groups, closed task ids and GM weights.
  - In-game: the handbook commission checks now need a pack carrying `Server/DailyTaskPool.json`.
- [11-24-2026] (20:05:00) Coop graph names (R7): the 19 `BinOutput/Coop` files were matched
  against hk4e-sources `json_data_auto/ConfigCoop.cpp`. Each node `$type` sits on one
  `coopNodeType` only; maps, groups and nodes are placed by shape and by keys that equal their
  own ids; `isEnd` is the save point bool true on 157 end node save points in every chapter, as
  official `finishMainCoop` needs one per ending (the other bool is true on 6 points in 2 files).
  The evidence is in the pack repository's `names/SOURCES.md`. Not built: the coop graph step,
  which this plan's Slice B leaves out.
- [11-24-2026] (23:40:00) Coop graph step, read for R8 and not built (out of the batch's reach):
  official 3.4 reads only `MainCoopJsonConfig` from `BinOutput/Coop`, five things per main coop:
  `default_confidence`, `max_confidence`, the save points' `isEnd` (`point_end_map`) and the temp
  values with their `isCoopVar` and start value (`temp_var_map`). `MainCoop::initStartCoopPointConfig`
  sets the coop's `self_confidence` and temp vars from them when a chapter's start point is
  (re)loaded (`reloadChapterStartCoopPointConfig`), refusing a chapter whose default confidence
  is 0; `saveMainCoop` refuses a save point the config does not list (`isMainCoopSavePoint`) and
  a `self_confidence` above `max_confidence`. The three top-level bools and the select option's
  `showCond`/`enableCond` pair are not read by the 3.4 server, so they do not block this step.
- [11-24-2026] (17:38:18) Coop graph step design, after official 3.4 `PlayerCoopComp`,
  `JsonConfigMgr::rewriteCoopConfig`, `CoopExcelConfigMgr::rewriteCoopPointConfig`, the coop
  handlers and the three `MainCoop*Watcher`s. These supersede the text above where they disagree:
  - Resources: `MainCoopConfig { default_confidence, max_confidence, save_points:
    BTreeMap<u32, bool> (isEnd), temp_vars: BTreeMap<u32, CoopTempVar { is_coop_var, value }> }`
    from `BinOutput/Coop/Coop<main coop id>.json` for each `MainCoopExcelConfigData` row
    (`confidenceValue`, `maxConfidenceValue`, which falls back to the default when 0,
    `savePointMap`, `coopTempValueMap`), in `CoopTables::configs`; an absent file leaves that coop
    without a config, as official logs and skips it. `CoopPointRow` gains `accept_quest`,
    `post_point_list` and 3.4's `end_quest_list` and `end_main_coop`, which 7.2 rows lack.
    `CoopTables`: `start_point(chapter)`, `chapter_points(chapter)`, `is_edge(from, to)`,
    `point_of_end_quest(quest)` and `end_point(main, ending)` (official `chapter_start_point_map`,
    `chapter_point_map`, `point_to_point_map`, `quest_finish_point_map`,
    `main_coop_finish_point_map`).
  - State: `CoopChapter { points: BTreeMap<u32, CoopPoint>, seen_endings: BTreeMap<u32, u32>,
    taken_rewards }`, `CoopPoint { state: PointState, start: MainCoop }`, `MainCoop { id, status:
    MainCoopStatus, save_points, self_confidence, normal_vars, temp_vars }`. A chapter's finished
    end count is its `POINT_END` points in state `Finished` (official
    `getCoopChapterEndFinishCount`), so the saved `finished_ends` goes. `CoopChapterBin` and
    `MainCoopBin` carry the new fields.
  - Unlock (`unlockCoopChapter`): opening (9601), not unlocked (`FAIL`), the row (`FAIL`), conds
    (9602), a cost (`FAIL`), the cost check, then `initWhenCreate`: every point of the chapter
    `Unstarted`, the start point `Started` with its start coop from the config
    (`initStartCoopPointConfig`: confidence the default, temp vars their start values; no config
    or a default of 0 refuses `FAIL`); pay (`UNLOCK_COOP_CHAPTER`), `CoopChapterUpdateNotify`.
  - Start (`startCoopPoint`, `internalStartCoopPoint`): multiplayer (`FAIL`), the point row
    (`FAIL`), opening (9601), the current point (`FAIL`), the point in an unlocked chapter
    (`FAIL`), `Unstarted` (9603), no accept quest (`FAIL`); then the progress clears when a coop
    is held, the chapter's series cancels, the point turns current with its start coop
    `Running`, `MainCoopUpdateNotify`; a `POINT_START` point raises `MAIN_COOP_START` accepts,
    any other accepts its quest forced (`AcceptSource::Coop` skips the accept conds, as
    official's `is_force`); `CoopProgressUpdateNotify`. The reply carries the start coop and
    `is_start`.
  - Save (`saveMainCoop`): a save point the config lacks (`FAIL`), multiplayer, the chapter
    unlocked, the current point's chapter, opening (9601), a held coop of that id, a save point
    already saved, every saved point still listed, the confidence above the max (all `FAIL`);
    then the point appended, confidence and both var maps replaced, a `MainCoopVarSet` per temp
    var, `MainCoopUpdateNotify`, `MainCoopSaved` with the save list, then the save point content
    and accept step. The reply lists the save points.
  - Finish (`finishMainCoop`): a held coop of that id, an end save point (`isEnd`), multiplayer,
    the chapter, the current point's chapter, opening (9601), the end point reachable from the
    current point when one is configured (`canFinishMainCoopInCurProgress`; none configured
    passes); a non-zero ending counts in `seen_endings`, is appended, `MainCoopSaved`, status
    `Finished`, `MainCoopUpdateNotify`, the save point content step, the configured end point
    `Finished` with `CoopPointUpdateNotify`, then the progress clears and
    `CoopProgressUpdateNotify` and `CoopChapterUpdateNotify` follow.
  - Point finish by quest (`tryFinishCoopPoint`): a finished quest in a point's `end_quest_list`
    finishes that point when it is current and started. Conds `COOP_POINT_FINISH`,
    `CHAPTER_END_ALL_FINISH` (finished and configured counts both non-zero and equal) and
    `CHAPTER_END_FINISH_COUNT` read the points.
  - Login: each unlocked chapter's start point reloads its start coop from the config
    (`reloadChapterStartCoopPointConfig`). The burst lists an unlocked opening chapter with its
    points, rewards (taken, unlocked by their conds, or locked), seen endings and end counts; an
    opening chapter whose conds all hold is `COND_MEET`.
  - Quest: content `MAIN_COOP_ENTER_SAVE_POINT` (p0 the coop, p1 the save point; set 1, and 1 on
    start when the held coop has it) and `MAIN_COOP_ENTER_ANY_SAVE_POINT` (p0 the coop; add 1),
    on `ContentEvent::CoopSavePoint`.
  - Watcher: `MAIN_COOP_SAVE_POINT_AND` (p0 the coop, p1 the save points; each listed save point
    in a save marks the watcher's var, and the save that completes the set adds 1),
    `MAIN_COOP_SAVE_POINT_OR` (any listed save point in the list adds 1), `MAIN_COOP_VAR_EQUAL`
    (p0 the coop, p1 the key, p2 the value; adds 1) as `Leaf` entries the game's seam reports
    from `MainCoopSaved` and `MainCoopVarSet`.
  - Not built: point advance on quest start (`processCoopQuestStart`), the per-quest coop
    snapshots and the rollback hooks, and `canAcceptCoopPointNormalQuest`: each needs the quests'
    coop point lists, which are server-only like the point ends
    (`079#coop-point-ends-and-quest-coop-points`); CGs (`CoopCgUpdateNotify`, `tryShowCoopCg`)
    and the reward update notify on cond change; the opening timer. The maintainer-supplied 7.2
    version dump maps no `normal_var_map` or `temp_var_map` on `SaveMainCoopReq` or `MainCoop`,
    so saves arrive with empty var maps and `MAIN_COOP_VAR_EQUAL` never moves until they are
    recovered.
  - Tests: the config loader golden and the pack's 19 files; `coop.rs` unlock order and the
    created points, start refusals and the started coop, save refusals and the saved coop, finish
    with and without a configured end point, the point finish by quest, the end count conds, the
    login reload, the burst's chapter, the contents; the watcher matchers in the seam; one save
    round trip. In-game checks on `coop.rs` and the seam's watcher entry.
- [11-24-2026] (18:32:25) Coop graph step built on `feat/quest-coop-graph` as designed at 17:38:
  `MainCoopConfig` from `BinOutput/Coop` (19 configs in the pack), the point row graph columns
  and lookups, and in `coop.rs` the unlock with its points and start coop, point start, save,
  finish, the point finish by `endQuestList`, the login reload, the chapter and point protos,
  `COND_MEET`, the two save point contents and the `MAIN_COOP_*` leaves (061). Tests seen failing
  on `todo!()` first. Starting a middle point cancels the series, then the start point's quest is
  accepted again while `MAIN_COOP_START` still holds (agent pick: left as the accept rechecks
  give it). fmt and clippy pass; every test passes but five `open-shen-gcg-engine` pack tests,
  which fail on card scripts in the current pack the engine does not read yet. In-game checks on
  `coop.rs` and the seam's `watcher.rs`, not run. Not built as listed at 17:38.
- [11-24-2026] (19:59:15) Encounter chest tiers on `fix/round3-answers`, human, 11-24-2026:
  "Plan's first reading (Lv3 precious, Lv4 luxurious)". `chest_points` now reads `_Lv1` common,
  `_Lv2` exquisite, `_Lv3` precious, `_Lv4` and `_Lv5` luxurious (`Lv5` an orchestrator
  assumption). The test changed first and failed on the old mapping. In-game check on
  `daily/attendance.rs`, not run.
- [11-24-2026] (20:55:00) Finish actions, sure and possible pools and quest cycle counts, on
  `feat/resources-extracted-overlays`, official 3.4 `execFinishAction`, `isActionCondSatisfied`,
  `addDailyTaskIntoSurePool`, `addDailyTaskIntoPossiblePool`, `chooseTaskFromSurePool`,
  `chooseTaskFromPossiblePool`, `onDailyTaskFinish`, `isDailyTaskAvailableInQuestCycle` and
  `resetQuestCycleCountByPoolId`:
  - Resource: the optional `Server/DailyTaskFinishExec.json`, a server-only overlay table in the
    pack (`079#daily-commission-pools`), one row per daily task id:
    `{"id": 20700, "cycleCount": 1, "finishExec": [{"condType": "DAILY_TASK_COND_VAR_GT",
    "condParam": [20700, 2, 2], "type": "DAILY_TASK_ACTION_ADD_POSSIBLE_POOL", "param": [23300,
    3]}]}`; `finishExec` optional, short param lists read 0 past their end. `DailyTaskFinishExecRow`,
    `DailyTaskAction`, `DailyTaskActionType` (3.4's six `DAILY_TASK_ACTION_*`) and
    `DailyTaskCondType` (3.4's five `DAILY_TASK_COND_*`) in `open-shen-resources`, read into
    `DailyTaskTables::finish_execs`; absent is empty, unknown fields refused.
  - Finish (`addDailyTaskProgress` order): reward, then the row's actions in data order, then the
    cycle count. An action whose cond fails is skipped; a cond compares
    `var(condParam[0], condParam[1])` signed with `condParam[2]`. `SET_VAR`, `INC_VAR`,
    `DEC_VAR` go through `set_var`; `ADD_SURE_POOL` and `ADD_POSSIBLE_POOL` need `is_open` and a
    known task. A possible pool add resizes the queue to `CONST_VALUE_DAILY_TASK_PARAM[4]` (the
    possible pool count, 5 in 7.2) and inserts at index `param[1]`. A failing action stops the
    rest. Official's index past the queue is undefined behaviour its load check refuses; here the
    action fails instead.
  - Cycle: a finished quest task's count goes up by one. In the common pool a quest task whose
    row's `cycleCount` its count has reached is no candidate; a pool with no candidate takes the
    backup list and clears the counts of every task of that pool. A task without a row has no
    cycle limit.
  - Generate: refresh times config, the sure pool (each task not yet issued and meeting the
    exclude tags is issued while room is left; the rest stay for the next refresh), the front
    possible pool (popped whether or not it issues; its tasks grouped by `poolId` in pool id
    order, minus issued ones; per group one uniform pick among those meeting the exclude tags,
    until full), then the common pool. Not built, as in the common pool: exclusive quest NPCs,
    closed task ids, replaced groups.
  - State in `DailyTasks` and its save part: `sure_pool`, `possible_pools` (a queue of sets) and
    `cycle_counts` (task id to count), new fields 16 to 18 of `DailyTaskCompBin`.
  - Tests: the row golden and loader (unknown field refused, absent empty); pure `generate` tests
    for the sure pool (issued, kept when full or tag-excluded), the possible pool (one per pool
    group, front popped) and the cycle filter and reset; ECS tests for each action, a failing
    cond skipping, a failing action stopping the rest and the cycle count going up; the save
    round trip.
  - In-game: finish a commission whose row adds to a pool; a later day issues that task.
- [11-25-2026] (04:45:39) On `fix/player-core-daily-roll-future-stamp`: the encounter point day, the
  commission `last_refresh` and the random task reward stamp count a stamp on a later day (left by
  034's admin clock going back) as one boundary through 054's `boundaries_since`, so the points and
  commissions roll at the next check instead of waiting for real time to pass the stamp. Tests seen
  failing first. In-game check for the encounter point bar added to
  `crates/open-shen-player-quest/src/INDEX.md`, not run. Gate: fmt, workspace clippy with `-D
  warnings` and workspace tests pass.
- [11-25-2026] (23:16:45) on `fix/player-core-daily-reset-later-clock`: the later clock rule replaces the 04:45:39
  stale rule (054, q151, never grant twice). The commission `last_refresh`, the encounter point
  day and the random task reward stamp count with 054's `boundaries_crossed`, so a stamp on a
  later day holds until that day has passed, and `record_reward` keeps the later of the old stamp
  and now. Tests `a_refresh_stamped_on_a_later_day_holds_until_that_day_has_passed`,
  `points_dated_on_a_later_day_hold_until_that_day_has_passed` and
  `rewards_dated_on_a_later_day_count_until_that_day_has_passed` replace the stale ones, seen
  failing first. In-game check under QST-113, not run.
- [11-26-2026] (01:59:46) On `feat/player-quest-talk-gadget-state-exec` (QST-227, QST-257,
  QST-102), official 3.4 `PlayerTalkComp::execTalk` where it disagrees with the table above:
  - `on_talk` takes the `NpcTalkReq`'s `entity_id` (official `onTalk(entity_id, talk_id)`) and
    hands it to the execs in `TalkCx::entity`.
  - `SET_GADGET_STATE`: `params[0]` the talk state (a bad number fails the talk); the talked-to
    entity must be a gadget of the player's scene (`WorldReads::talk_gadget`, the seam's
    `entity_by_id` and `FromGroup`) whose group and config equal the row's `extraLoadMarkId`
    (config, then group; fewer than two fails), else the talk fails. Then intent
    `SetGadgetTalkState`: the seam calls world-gadget's `set_talk_state`
    (`GadgetTalkChangeNotify` on a change) and, for a non-zero state, raises
    `EVENT_GADGETTALK_DONE` on the gadget's group at once (`raise_now`, official
    `Group::handleEvent`) with `source_name` the talk id, `param1` the config, `param2` the
    state, the gadget as source and, as official, the current avatar's avatar id, not its entity
    id, as target. A gadget off any group reads as group 0 and config 0: it gets the state and
    then fails the talk (official's null owner group). Talk 6865001 (main 76089) names 0 and 0.
    `TalkRow` gains `extra_load_mark_id`. The 7.2 data has 347 such talks, 18 owned by mains
    11019, 13024, 74217, 75121, 76089 and 79029.
  - `TRANSFER`: official 3.4 has no case for it in `execTalk`, so it is an `Official` entry that
    does nothing and the talk goes on.
  - Post-3.4 (`Recovered`): `CHANGE_OPENSTATE` (talks 6716706 and 6716708, open state 6328 to 0
    and 1) sets the open state like the quest exec `SET_OPEN_STATE` (`params[1]` 0 or 1).
    Evidence: talk 6716705 begins only while 6328 equals 0 and leads into 6716708, which sets it
    to 1. Not recovered, the meaning not given by the data: `NOTIFY_GROUP_LUA_TALK_FINISH` (55
    uses; a group event 3.4 lacks, and none of the 18 shipped groups of its 41 has a trigger),
    `UNLOCK_EVENTS_ITEM` (a 4001 or 4004 table 3.4 lacks), `CHANGE_WEAPON_MODE` (weapon 11428,
    0 or 1; no server weapon mode), `FINISH_ANECDOTE` (44, no anecdote system). The 7.2 client
    holds no code naming them (its string table has none; the enum lives only in metadata), so
    079's server-only data decides them. `quest-report` now lists recovered talk execs per main.
  - Tests seen failing on `todo!()` stubs first. In-game (QST-227, QST-257), not run.
- [11-26-2026] (02:38:00) Commission map marks on `fix/player-quest-commission-map-markers`
  (CHECKLIST L12-7, QST-113): the handbook listed the day's commissions but the map showed no
  mark. Official 3.4 sends `WorldOwnerDailyTaskNotify` only from `notifyWorldAndOwnerData`, first
  in it, at the `SceneInitFinishReq` that enters the world (`playerEnter`, and `notifyWorldData` on
  a relogin), to the owner and to each guest entering; `notifyAllData` sends only
  `DailyTaskDataNotify` and the vars. Client recovery: the 7.2 client stores the list on receipt
  and places each unfinished task's map mark ten frames later through the in-level mark manager,
  whose `centerPosition` resolves through the client's own dummy points; with no level loaded yet
  (the login burst) the mark is dropped and nothing adds it again. No task field is missing.
  Design:
  - `daily::world_notify(world, owner) -> Option<WorldOwnerDailyTaskNotify>` (official
    `fillOwnerDailyTaskNotify`, the old private `owner_notify`); the login burst stops sending it.
  - The game seam's `notifyWorldAndOwnerData` (`owner_scene_init_finished`, `player_joined_world`
    in `seam/exploration.rs`, big world only) sends it first, before the routines. The owner's
    once-per-session marker is cleared at `Login`, so a relogin (a rebind keeps the entity) hears
    the owner data again, as official `notifyWorldData`; without it a relogin would lose the list.
  - Tests: player-quest `the_burst_sends_cities_data_vars_then_the_encounter_bar` (renamed from
    `the_burst_sends_cities_data_vars_the_task_list_then_the_encounter_bar`); game
    `the_owner_hears_the_commissions_first_at_the_first_scene_init`,
    `a_guest_joining_the_world_hears_the_owners_commissions_first`,
    `a_relogin_tells_the_owner_the_world_routines_again`. In-game checks under QST-113 and
    QST-121.
  - Not built: official `HomeWorld::notifyWorldData` also sends the player's own list on a relogin
    in a realm; Open Shen's realm seam has no `notifyWorldData` yet.
  - Tests seen failing first. fmt and workspace clippy pass; `open-shen-player-quest` and
    `open-shen-game` (with `feature-exploration`) tests pass; the workspace test run was not run.
    In-game checks not run.
- [11-26-2026] (03:26:32) Talk gadget interact on `fix/world-gadget-talk-gadget-interact`
  (CHECKLIST L14-1, QST-227): F on the fight traces (gadget 70710690, excel type `QuestGadget`,
  script `is_enable_interact = false`) got `GadgetInteractRsp` 802 and no talk followed. Official
  3.4 answers the same: `Gadget::interactCheck` and `Gadget::interact` return 802 while
  `isEnableInteract` is false, before `QuestGadgetComp` runs; the flag starts from the script
  (`initByConfigWithParam`) and only chests, boss and blossom chests, general rewards, foundations,
  interact rows and `ScriptLib.SetGadgetEnableInteract` change it. No quest, talk or talk state
  enables it, the group's Lua never calls `SetGadgetEnableInteract`, and `NpcTalkReq` checks no
  interact flag. So 048's refusal stands (world-gadget `plan_refuses_a_disabled_gadget`) and no
  code changed. The run never started quest 1101923, which talk 1101925's begin cond needs
  running (`QUEST_COND_STATE_EQUAL` 1101923, 2; the group's `QUEST_START_249001` also listens on
  it), so the 7.2 client had no talk to offer and the F was the gadget's own interact. The
  QST-227 check now accepts 1101929 (registers group 133107249), 1101925 and 1101923 with
  `--force`. The pack's seeded accept for 1101923 (1101929 finished) is circular with 1101929's
  finish (four talks that need 1101923 running), so main 11019 cannot reach these talks without
  `--force` (079 "Quest accept data"). In-game check under QST-227, not run.
- [11-26-2026] (03:32:00) Talk gadget interact re-check on `fix/world-gadget-talk-gadget-interact`
  (CHECKLIST L14-1, QST-227): re-read against hk4e-sources, the 802 stands. Letting the interact
  through would be wrong as well as unofficial: `QuestGadgetComp::interact` raises
  `InteractGadgetEvent` and kills the gadget, so the traces would vanish without a talk. All five
  trace gadgets of group 133107249 are `is_enable_interact = false`, and talk 1101925 reaches the
  server only as `NpcTalkReq` on the gadget entity. No code changed; the in-game check under
  QST-227 is not run.
- [11-26-2026] (03:32:45) R01-7 rerun prep on `fix/player-quest-personal-line-first-quest`
  (QST-137): the failed run's pack predates the 27 `Inferred` `PERSONAL_LINE_UNLOCK` rows, now on
  the resource pack's main, so a pack built from it accepts each 3.4 line's first step; line 18's
  1204001 waits on the unlock and 1201812's global var, line 5 has no 7.2 row. No code change: the
  unlock still pays, accepts by cond and starts all, as official `onUnlockPersonalLine`. Lines 30
  to 50 have no step waiting on their unlock (079, dated line). Tests: player-quest
  `every_3_4_line_in_the_pack_has_a_step_waiting_on_its_unlock` and
  `unlocking_albedo_s_story_spends_a_key_and_accepts_its_first_step`, seen failing on the old
  pack and passing on the current one. In-game check under QST-137, not run.
- [11-26-2026] (03:51:16) Personal line global vars on `fix/player-quest-personal-line-accept-conds`
  (QST-137): the resource pack's 27 `Inferred` first step rows gain the
  `QUEST_COND_QUEST_GLOBAL_VAR_EQUAL` conds of their official 3.4 rows (15 rows, 16 conds, each a
  var at 1 that a 7.2 finish exec sets; Albedo's 1104001 waits on 10002, set by 38406's finish) on
  the resource pack repository's branch `fix/personal-line-accept-global-vars`; the pack needs a
  rebuild. The official rows' pre quest state and adventure rank conds are left out, since the
  unlock checks both first. Lines 27 to 29 have no official 3.4 row and 30 to 50 none at all (079,
  dated line). No code change. Test: player-quest
  `a_3_4_line_s_first_step_also_waits_on_its_global_var`, seen failing on the current pack and
  passing once its rows carry the vars. In-game check under QST-137, not run.
- [11-26-2026] (05:23:56) `QUEST_CONTENT_ITEM_LESS_THAN_BARGAIN` on
  `fix/player-quest-unhandled-contents` (QST-259): official `isPlayerItemLessThanBargainLimit`
  as `bargain::below_limit` (a known row with two expected values, its bargain in `Bargains` and
  not succeeded or failed, the held count of the row's item under the top value); the content sets
  1 on any lost item while that holds and refreshes to 1 at start, nothing writes 0 back, as
  official's `onLoseItem` and `refreshProgress`. Main 1013 was gated on it alone (080's audit), so
  101301 now accepts once 101407 finishes. Tests seen failing on `todo!()` stubs first, and the
  two real pack tests (`the_bargain_main_is_startable`,
  `finishing_main_1014_s_last_step_accepts_the_bargain_main_s_entrance`) seen failing without the
  table entry. In-game checks under QST-259, not run.
- [11-26-2026] (05:23:56) Sweep of the 7.2.0 pack (every feature plugin present) for accept cond and
  finish or fail content types with no handler, steps per type. Before: 4,543 mains, 1,962
  startable; after: 1,963. Handled now: `ITEM_LESS_THAN_BARGAIN` (3 steps, main 1013). Official 3.4
  handles, not built: `ENTER_ROGUE_DUNGEON` (11 steps, mains 40020 to 40022; no roguelike dungeon
  can be entered, 079 "Roguelike dungeon weights", QST-260) and the three `IRODORI_*` contents
  (`FINISH_FLOWER_COMBINATION` 4, `POETRY_REACH_MIN_PROGRESS` 3, `POETRY_FINISH_FILL_POETRY` 3; 062
  has no Irodori kind to raise them, QST-58); a handler with nothing to raise it would lift the gate
  on finish steps that can never finish. 3.4 names it with no handler: the cond `IS_DAYTIME` (3
  steps, main 20742, QST-261). Post-3.4, no official handler, 26 contents over 205 steps (QST-59):
  `SCENERY_STATE_EQUAL` 50, `LEAVE_VEHICLE` 19, `ABYSS_WAR_LIMIT_REIGON_STATE_EQUAL` 18,
  `PARENT_QUEST_STATE_EQUAL` 16, `QUEST_GLOBAL_VAR_NOT_EQUAL` 16, `ABYSS_WAR_LEVEL_STATE_EQUAL` 14,
  `TIME_VAR_PASS_REFRESH_POLICY` 10, `FINISH_ANY_FOOD_COOK` 7, `EVENTS_ITEM_STATUS` 6,
  `LEAVE_FEATURE_TAG_VEHICLE` 5, `QUEST_CHECK_EQUAL` 5, `SHOP_SELL_OUT` 5, `UNLOCK_ANY_TRANS_POINT`
  5, `ENTER_FEATURE_TAG_VEHICLE` 4, `EXHIBITION_ACCUMULATE_GT_EQ` 4, `ACTIVITY_END` 3,
  `AVATAR_CAPTURE_ANIMAL` 3, `PLACE_NOT_OCCUPIED` 3, `PLACE_OCCUPIED` 3,
  `CALL_PLAYER_TRAIN_IN_RANGE` 2, `GCG_GUIDE_PROGRESS` 2, `ACHIEVEMENT_ISACHIEVED` 1,
  `ACHIEVEMENT_STATE_EQUAL` 1, `MISC_RENAME_COMPLETE` 1, `QUEST_VAR_NOT_EQUAL` 1,
  `SPECIFIC_WIDGET_ATTACHED` 1. No unparsed type name. No wiki page: `docs/data/`
  lists pack rows, and these are handlers.
- [11-26-2026] (10:30:31) On `feat/world-group-rand-task-patterns`: random tasks (QST-128) as official 3.4's scene encounter, in
  the seam's `rand_task.rs`, over 046's pattern groups (WLD-150): the 5 s check, the remote
  removal, the zone's task and point, the add and remove notifies, the finish through
  `RandTaskHooks` and `rand_task::reward` under the daily cap, and the console `randtask` (official
  GM `RANDTASK TRYCREATE`) for the spawn this plan called `SpawnRandTask`. The const slots are an
  agent pick (open question 4). Tests in the seam, `rand_task.rs` and 017's rand task tables, seen
  failing first. Not built: the random quest half, the `RandTaskFinishEvent` watcher route and
  official's feature switch. Both QST-128 in-game checks are recorded, not run.
- [11-26-2026] (15:36:43) The `RandTaskFinishEvent` watcher route (QST-269): the seam's `pay`
  feeds `WatcherEvent::RandTaskFinished` to each player `rand_task::reward` paid, as official
  `finishRandTask` raises it after the drop and the count, for a successful task only. 061 holds
  the `RAND_TASK` entry. The random quest half (QST-16, official `SceneEncounterRandQuest`) stays
  unbuilt under 058's open question "Random parent quests". In-game check recorded, not run.
- [11-26-2026] (19:05:00) QST-27 deltas, open question 5: `cond_meet::flush` compares each
  checked quest with `CondMeet.offered` (the last list sent; the burst sends it whole) and lists
  only a new offer in `add_quest_id_list` and a withdrawn one in `del_quest_id_list`; with neither,
  no notify goes out. Tests `a_talk_that_changes_no_offer_sends_nothing` and
  `a_quest_never_offered_is_never_listed_as_dropped` (new), and the offer, withdraw and queued
  check tests reworded to deltas, each seen failing first. One in-game check added, not run.
- [11-26-2026] (20:40:00) QST-16, human answer 2026-11-26: the random quest half of the scene
  encounter is built in `rand_task.rs` (`RandQuestRules`, `enter_quest_zone`, `create_quest`,
  `rand_quest_ended`, `clear_quests`, `has_slot`, `quest_entrance`), over 058's `random.rs`.
  The random task enter now checks its own task count, as official. Tests
  `the_quest_rules_read_the_quest_const_row`,
  `a_random_quest_takes_a_slot_beside_the_tasks_under_the_comp_cap` and
  `a_zone_without_entrances_takes_the_const_entrance`. Not built: official `clearRandQuestByGm`.
  In-game checks recorded on QST-16, not run.
- [11-27-2026] (13:00:25) 009 recovered `SaveCoopDialogReq` (9800) and its reply (25449) from the
  7.2 client, base commands 1866 and 1867; open question 1 is settled and QST-135 is unblocked but
  not built. The 7.2 client keeps a saved dialog list per key and sends nothing for a dialog
  already in it.
- [11-27-2026] (13:30:20) `feat/quest-coop-dialog-save-and-auth-refresh`, QST-135:
  `coop::on_save_dialog` answers `SaveCoopDialogReq` with its `main_coop_id` and `dialog_id` and
  retcode 0, storing nothing, as official 3.4 `onSaveCoopDialogReq` (its `saveCoopDialog` returns 0
  and fills no `dialog_set`, so `CoopChapter.finish_dialog_list` stays empty). Test
  `a_dialog_save_echoes_both_ids_with_success_and_stores_nothing`, seen failing on a `todo!()` stub
  first. One in-game check added on QST-135, not run.
- [11-27-2026] (22:21:02) `fix/proto-v72-field-recovery-batch-445` (009): the 7.2 `CoopChapter` carries `lock_reason_list` at 11 and its
  ending counts the other way round (`finished_end_count` 15, `total_end_count` 8), read from the
  co-op page; no server change, the reasons and counts already sent now reach the page.
- [11-27-2026] (22:46:20) 009 recovered the 7.2 coop var maps from the client (QST-239):
  `SaveMainCoopReq` 4 and `MainCoop` 2 are `temp_var_map`, 5 and 7 `normal_var_map`. Saves now
  carry their vars, so `MAIN_COOP_VAR_EQUAL` moves on a saved temp var with no server change. One
  in-game check added on QST-239, not run.
- [11-28-2026] (09:12:59) Coverage sweep of the 11 open items against main
  (`docs/plan-sweep-031-025-038-067-060-071-037`). No GAP, so no code changed.
  - STALE, the 11 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under QST-97 to QST-233, where their state lives (the encounter point ones but the
    resin one are ticked there, the rest open; none was run in this task). The list now names the
    catalogue features.
- [11-30-2026] (00:45:35) Coop point ends design (`feat/resources-coop-point-end-data`, QST-232,
  QST-134). The pack gains the optional overlay `Server/CoopPointEnd.json`,
  `{"id", "endQuestList", "endMainCoop"}` keyed by point id, from 3.4 data: one row per 7.2
  `CoopPointExcelConfigData` point that 3.4 holds with the same chapter, type, accept quest and
  post points (301 of the 415, every one of them equal), a blank column left out. The 114 newer
  points get no row and stay without ends; server-only data (079) can still fill them.
  - Loader: `open-shen-resources` `server/coop_point_end.rs`, `apply_point_ends` writes each row
    onto its `CoopPointRow` as the quest area loads (`quest.rs`), and a column the excel row
    already carries wins. A point the excel lacks, a repeated point, an `endMainCoop` other than a
    `[main coop, ending]` pair or an unknown field fails the load.
  - Logic: `coop.rs` already reads both columns (`point_of_end_quest` for the finish by quest,
    `end_point` for the ending's end point), so no quest code changes.
  - Tests: unit tests on `apply_point_ends` (a row seeds its point and a point without one stays
    empty, the excel's own column wins, the refusals) and a load test that the graph lookups see
    the overlay. In-game: QST-232's check stays; QST-134 gains one for the finish by end quest.
  - Still missing: the quests' `coopPointList`, so the point advance on a quest start stays
    unbuilt (079).
- [11-30-2026] (00:50:55) Coop point ends built on `feat/resources-coop-point-end-data` as designed at
  00:45: `server/coop_point_end.rs` and the quest area's point loader, tests seen failing on a
  `todo!()` stub first (the pair refusal is the derive's and held from the start). Against the
  7.2.0 pack with the 3.4 import's 301 rows the quest area loads, `end_point(101401, 101)` is
  10140191 and 1900103 finishes 10140101. QST-232 is built for the 3.4 hangouts; QST-134 keeps the
  quest start advance unbuilt. In-game checks on QST-232 and QST-134, not run.
- [11-30-2026] (03:02:11) Build-first sprint, QST-102 on `feat/quest-post34-execs-triggers`:
  `TALK_EXEC_NOTIFY_GROUP_LUA_TALK_FINISH` built on an assumed reading (test seen failing on a
  `todo!()` stub first). Its 102 uses in the 7.2 talks carry one group id (`["133501190", "",
  ...]`); 7.2's `EventType` has no talk event, so the group hears what the 3.4
  `NOTIFY_GROUP_LUA` sends a finished quest, `EVENT_QUEST_FINISH` with `param2` 1, the talk id in
  `param1`. The group's scene comes from the scripts and an unreachable group fails the talk, as
  the 3.4 exec. Not built, no system on main: `UNLOCK_EVENTS_ITEM` (the 7.2
  `QuestEventsConfigData` clues and evidence, `["4001", "10105"]`), `CHANGE_WEAPON_MODE`
  (`["11428", "1"]`, a weapon mode no server table holds) and `FINISH_ANECDOTE` (`["100001"]`,
  `AnecdoteExcelConfigData`). Test: `notify_group_lua_talk_finish_tells_the_group_the_talk_finished`.
  In-game under QST-102, not run.
- [11-30-2026] (03:52:10) Build-first sprint, QST-102 review fix on
  `feat/quest-post34-execs-triggers`, built on an assumed reading (tests seen failing first):
  `NOTIFY_GROUP_LUA_TALK_FINISH` reads `params[0]` as a `,` list of groups (7612726 names
  `"610203002,610203087,610203102"`), and a group with no scene script or out of reach is skipped
  with a debug log, the talk still succeeding. 13 of its 55 talk rows name a group no pack script
  holds (1504584, 4023011, 4023042, 4023043, 6870104, 7523009, 7523021, 7523022, 7523030,
  7524902, 7608101, 7608103, 7620401), and failing them stalled the mains waiting on their
  `COMPLETE_TALK` (75230, 76081, 76127). This replaces the 03:02:11 entry's "an unreachable group
  fails the talk". Tests: `notify_group_lua_talk_finish_tells_each_listed_group_the_talk_finished`
  (replacing `notify_group_lua_talk_finish_tells_the_group_the_talk_finished`),
  `notify_group_lua_talk_finish_skips_a_group_with_no_scene_or_out_of_reach`. In-game under
  QST-102, not run.
- [11-30-2026] (02:55:32) QST-134 point move on a quest start, design and build on
  `feat/quest-post34-conds-objectives`. Resources: the optional `Server/QuestCoopPoint.json`
  (`server/quest_coop_point.rs`, `{"subId", "coopPointList"}`) becomes `CoopTables::quest_points`
  (official `quest_to_coop_point_map`), with `point_of_accept_quest` (`quest_start_point_map`,
  from the point rows' `acceptQuest`) and `quests_of_point` (`coop_point_to_quest_map`). Quest:
  `coop::on_quest_started` runs on every quest start (the `Unfinished` state event) as official
  `onQuestStart`: a rewind quest with coop points that starts a point the current one has an
  edge to starts it (unstarted to started), gives it the running coop as its resume state, makes
  it current (`CoopPointUpdateNotify`, `CoopProgressUpdateNotify`) and removes the left point's
  quests with their parents' records (`tryRemoveCoopPointQuest`, a rollback-kind removal, so no
  post quests); a quest off the current point's edges logs and moves nothing. `check_accept`
  refuses a quest with coop points outside them (`canAcceptCoopPointNormalQuest`, after the
  single-mode check, a GM accept exempt). Not built: official's per-quest coop snapshots
  (`main_coop_map` keyed by quest), which a rewind of the same point restores. Tests: the loader
  and lookups in resources, the move, the refusal off an edge and the accept rule in `coop.rs`;
  each new test was seen failing on a `todo!()` stub first. The pack has no
  `Server/QuestCoopPoint.json` yet (079), so the in-game check under QST-134 waits on it.
- [11-30-2026] (03:40:00) QST-134 review fixes on `feat/quest-post34-conds-objectives`, each
  test seen failing first. The point moves inside `lifecycle::start`, after the start's state
  event and before its post quests and the parent's var check, as official `Quest::onStart`
  calls `onQuestStart`; a quest that waits on a start quest and belongs only to the new point
  (1900109 on 1900106) is now accepted (the late state event path is gone). Login runs
  `coop::repair_point` before the rollback: a save whose current point is behind its running
  quests (saved before the move existed) walks forward along each edge whose start quest has
  run, so the rollback's re-accept passes the point check. Resources: `keep_whole_hangouts`
  keeps the overlay rows only of a main in a coop chapter's quest series (`hangout_mains`) whose
  every step is mapped, with one warning per dropped main: official `checkMainCoopConfig`
  refuses a partial hangout, and 3.4 gives no main outside the hangouts a coop point. A dropped
  main keeps today's behaviour. On the 7.2.0-wave64 pack the player-quest pack tests failed
  without the series rule (story mains such as 3035 and 5006 carry rows there, and the point
  gate refused their steps); with it, the two still failing (main 76038 left open, 74014's
  shape) fail the same with the overlay left out, so they are not the coop points'.
- [11-30-2026] (12:15:34) Build-first sprint, the rest of QST-102 on
  `feat/player-quest-post34-execs-rest`, design, each on an assumed reading (059 Progress same
  time, `ExecState`): `UNLOCK_EVENTS_ITEM` (`["4001", "10105"]`) adds the event and entry pair as
  the quest exec does; `CHANGE_WEAPON_MODE` (`["11428", "1"]`) records the weapon's mode, 0
  dropping it; `FINISH_ANECDOTE` (`["100001"]`) records the anecdote finished. Each is
  `Recovered`, `Needs::Core`; nothing is sent (no base message), so the in-game checks also wait
  on client recovery.
- [11-30-2026] (13:20:21) Review fixes (059 Progress same time): `UNLOCK_EVENTS_ITEM` reads
  `params[1]` as a `,` list of entries; the three record-only talk execs log and skip a bad row
  instead of failing the talk; QST-102 is unbuilt again, partial (recorded, nothing reads or sends
  it).
- [12-01-2026] (11:17:33) Encounter chest tiers by official 3.4's chest names on
  `feat/player-quest-encounter-chest-labels` (open question 6, human, 11-28-2026). Design:
  `ChestTier { Common, Exquisite, Precious, Luxurious }` with `ChestTier::of(json_name)` (the
  `_Lv` digit as official 3.4 names the chests: 2 and 3 exquisite, 4 precious, 5 luxurious, else
  common), `ChestTier::points` and `daily::chest_tier(data, gadget)`. Unit test
  `a_chest_takes_its_level_and_one_without_a_known_level_counts_as_common` and pack test
  `the_lv4_chest_70211121_reads_precious`, both seen failing on `todo!()` first. Review fix: a
  first cut read the client's label from the pack's name index first; no pack source carries
  those labels, so that branch and `ResourcePack::try_names` were removed. Under the default
  amounts only `_Lv3` chests change points (200 to 100). The eight chests official 3.4 names off
  their digit are listed under Earning as a known gap. Points per tier keep the defaults
  (`079#encounter-point-amounts`). In-game check under QST-123 reworded, not run.
- [12-01-2026] First-met NPCs (`NpcFirstMetExcelConfigData`, QST-294), design: official 3.4
  `onMeetNpcReq` reads the NPC row's `firstMetId`, puts it in `MeetNpcRsp`, and
  `tryAddFisrtMetNpc` records it in the met set the burst's `MetNpcIdListNotify` lists: `SUCC` the
  first time, `FAIL` for 0 or one already met; an NPC with no row is `NOT_FOUND_CONFIG`. Official
  `checkConfig` fails the load when an NPC names a first meeting the table lacks. The table's
  `subQuestIdList` feeds only official's data version upgrades for accounts from before 1.4 and
  2.1 (`checkAndModifyMetNpcIdSet`), which no Open Shen save needs. Resources: `NpcRow::first_met_id`,
  `NpcFirstMetRow`, `check_first_mets`; player-quest: `talk::on_meet_npc`. Unit tests for the
  rows, the load check and the handler; the 7.2 client's `MeetNpcReq` id is not in the protocol
  map, so the in-game check waits on client recovery. Tests seen failing first; not run in game.
- [12-01-2026] (19:58:00) `MeetNpcReq` is recovered on the protocol repository (7.2 cmd 25332,
  `npc_id` at field 8), so QST-294's in-game check drops its client recovery blocker; it runs once
  the protocol pointer carrying the mapping reaches this branch. Not run in game.
- [12-02-2026] (18:47:00) Hangout pictures (QST-298) and the picture frame check (HOM-111) on
  `feat/world-home-play-table-readers`, after official 3.4 `PlayerCoopComp` and
  `checkPictureValid`: chapters list and unlock their `CoopCGExcelConfigData` pictures, saved as
  `CoopChapterBin.cgs`; a point finish shows its pictures. Tests seen failing first. Not run in
  game.
- [12-03-2026] (01:56:24) `SpawnRandTask` is dropped from the intents (032's 12-03 entry): official
  3.4 spawns random tasks only from the scene encounter and GM, both in the seam's `rand_task.rs`.
- [12-03-2026] (00:08:08) Stale lines on `docs/stale-plan-lines-a21`, docs only: the Data table's
  `BinOutput/Coop` row names the built graph step.
- [12-03-2026] QST-102's anecdote build on `feat/game-waiting-builds-a`, docs only: anecdote
  100001 is `AnecdoteExcelConfigData`'s first row (scrambled keys: its talk group 510000101, NPCs
  9801 and 1605). Talk 6980101 begins on
  `QUEST_COND_ANECDOTE_STATE_EQUALS` `["100001", "2"]`, which the client checks (official refuses
  no talk for its begin conds), and finishes the anecdote through `FINISH_ANECDOTE`, built. Its
  `questId` 510000101 has no quest row: all 160 anecdote talk groups are talk-only, so no server
  quest runs for them. NPC 9801 sits in no group; the 7.2 client draws it from the anecdote's
  state. Nothing more is buildable here: the state machine and refresh are server-only
  (`079#anecdote-states-and-refresh`), and the messages carrying them are not in base or v72
  (client recovery). In-game check under QST-102, not run.
- [12-03-2026] QST-301 and PRO-324 on `feat/player-quest-anecdotes`: `anecdote.rs` answers
  `AnecdoteGetDataReq` with every `AnecdoteExcelConfigData` row at state 2 (`AnecdoteState::Open`)
  or, once `FINISH_ANECDOTE` has run, at 3 with a finish count of 1, every
  `AnecdoteAreaExcelConfigData` area unlocked, and an empty wish and reward (the 7.2 client throws
  on a missing wish). `FINISH_ANECDOTE` sends the one finished anecdote in
  `AnecdoteInfoUpdateNotify`, which the 7.2 client merges by id. The 2 and 3 are the states the
  7.2 talk begin conds wait for (an anecdote's opening talks at 2, its closing ones at 3 after its
  finish), and the 7.2 client skips an info at 0. Opening every row is an agent fallback, not
  official: the refresh that picks the open anecdotes is server data
  (`079#anecdote-states-and-refresh`). `AnecdoteFinishNotify` and `AnecdoteDelNotify` are mapped
  but not sent: official's use of them is unknown. Talk begin conds stay client-checked. Tests:
  `anecdote.rs`, `finish_anecdote_tells_the_client_the_anecdote_finished`. In-game checks under
  QST-301, not run.
- [12-03-2026] `fix/feature-natlan-official-values` (QST-231, PLT-269): pack `7.2.0-wave97`
  ships the official amounts in `Server/DailyAttendanceConfig.json`: an 8000 max, 1000 for every
  chest tier and for a parent quest (official for `WQ` and `IQ`; every other non-commission
  type takes the same until its amount is known), and 30 resin a stage. The units are the
  notify's own: field 10 is the max the client divides by its four stages, so a stage is 2000,
  which the page's 100 step divides, and a chest is half a stage as the precious and luxurious
  defaults already were. The resin price stays 30, the one the long-term panel prints, with the
  remainder carried as built (`resin_carry`). The built-in defaults stay as the fallback for a
  pack without the file. No code changed (`079#encounter-point-amounts`).
- [12-04-2026] `fix/player-quest-anecdote-gating`: `AnecdoteExcelConfigData`'s `FPGHOMOHHKF` is
  a list of `QuestPlaceConfigData` places, not prerequisite quests, and `ECDIFCLEPAI` the
  anecdote's scene, so the client data gives no rule for which anecdotes open. Coordinator pick
  (assumed, for the human): the GetData reply lists nothing until guide parent quest 72738
  (`ANECDOTE_GUIDE_PARENT_QUEST_ID`) is finished, then every row whose places no started step
  holds, and unlocks the areas of the listed rows; the guide quest's finish sends the opened
  anecdotes, their areas unlock at the next login. The 7.2 client ends an anecdote's talk with
  `AnecdoteFinishReq` (3169, anecdote id at 1; R-5, talk 6987810 of 107601 replaying), now
  answered with `AnecdoteFinishRsp` (562) after recording the anecdote finished and sending it
  (`079#anecdote-states-and-refresh`). Tests: `anecdote.rs`. In-game checks under QST-301, not run.
- [12-04-2026] (02:05:08) R-6 (Katheryne offered no daily reward talk), client recovery of the
  three conds her talks 2010136 to 2010138 read, in the 7.2 client's quest cond check:
  - `QUEST_COND_DAILY_TASK_OPEN`: the task id list of the last `WorldOwnerDailyTaskNotify` is
    not empty.
  - `QUEST_COND_DAILY_TASK_REWARD_CAN_GET`: the client's finished count is at least
    `CONST_VALUE_DAILY_TASK_PARAM` slot 1 (4), or the encounter point stages make up the rest
    while open state 4104 or 4105 is open. The count is `DailyTaskDataNotify.finished_num`, plus
    one for each `DailyTaskProgressNotify` with `is_finished` naming a task still unfinished in
    the client's list.
  - `QUEST_COND_DAILY_TASK_REWARD_RECEIVED`: `DailyTaskDataNotify.is_taken_score_reward`, which
    `DailyTaskScoreRewardNotify` also sets.
  This matches official 3.4, which sends `DailyTaskDataNotify` only in the login burst, so no
  resend on a finish is needed. The run's packets carried a count of 4 and an untaken reward.
  The claim talk's finish already takes the reward once (`on_talk_finished`). What the run saw
  was Windtrace's step 7066001 holding NPC 1512 (its greeting is talk 7066001's), and its one
  `NpcTalkReq` refused (-1) while a same-scene `ENTER_GOTO` the client never answered left the
  player entering, so the daily talks never showed. No code changed; QST-118's check now clears
  any quest talk holding Katheryne first.
- [12-06-2026] (17:50:00) On `feat/quest-partials`, test-first, each official 3.4:
  - QST-114: `CONDITION_SPECIFIC_ACTIVITY_OPEN` reads `WorldReads::activity_open` (official
    `isActivityOpen`) and `CONDITION_FINISH_ACHIEVEMENT` reads `WorldReads::achievement_status`
    above `UNFINISHED` (finished or reward taken), so the pool's two activity tasks and five
    achievement tasks can be drawn. `CONDITION_ACTIVITY_TYPE_OPEN` (official `isActivityTypeOpen`)
    still reads false: no pack row names it and no read answers it.
  - QST-134 per-quest coop snapshots: `CoopBook::snapshots` holds official `main_coop_map`'s
    non-zero keys (saved as `CoopCompBin.snapshots`). In `processCoopQuestStart`, a rewind quest
    of the current point (its start quest, or a quest whose coop points hold the current one)
    restores its snapshot into the running coop (`updateCurMainCoop`: everything from the
    snapshot but the running coop's `isCoopVar` temp vars, then `MainCoopUpdateNotify`) or, with
    none, takes one; a move along an edge drops every snapshot and takes the start quest's. A
    point start and `clearCoopProgress` drop them all. A rollback whose target holds a snapshot
    drops the snapshots of the main's steps after it (`onRollbackRemoveQuest`), so the target's
    restart restores its own.
