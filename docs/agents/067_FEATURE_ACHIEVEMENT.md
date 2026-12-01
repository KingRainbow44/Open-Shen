# Human - Achievements and Codex

"World / player / features"

"Pure logic, outbox + events"

"Own schema, modelled on official"

"Own resource pack repo"

---

# Agent - Achievements and Codex

## Scope

Builds `crates/open-shen-feature-achievement` (plugin `feature-achievement`) with two modules:

- **Achievements**: every row of `AchievementExcelConfigData` as a watcher, status from
  unfinished to finished to reward taken, reward claims per achievement and per category (goal).
- **Codex** (the Archive): unlocked entries per codex type, fed by events from both sides through
  one input enum (monster killed, animal captured or seen, item obtained, weapon promoted, main
  quest finished, viewpoint unlocked, push tip added, book read), monster kill and capture counts,
  viewed marks and push tip read state.

Left to other plans: watcher progress and trigger evaluation (`061_WATCHER`); the push tips list
itself (`061_WATCHER`); the world events and the seam routes that call into the codex
(`032_GAME_SEAM`, world plans 048, 049); reward items (`055_PLAYER_ITEM`).

## Depends on

- 020_ECS_CORE, 021_ECS_PERSIST_MOVE, 031_GAME_LOGIN_SAVE: `Plugin`, `Registrar`, `HandlerCtx`,
  `Outbox`, `WallClock`, `GameData`, `PersistEntry`, `changed_on_root`,
  `PlayerPhase::Spawned`, `Registrar::login_notify` with ranks 3400 (achievements) and 3500
  (codex).
- 003_TYPES: `Uid`, `ItemId`, `MonsterId`, `MainQuestId`, `GroupId`, `ConfigId`, `RewardId`,
  `UnixMillis`, `Retcode`.
- 017_RESOURCES_TABLES: `Area::Achievement` (rows below), `reward::items`; `MonsterTables`
  (`MonsterExcelConfigData` `describeId`, `creature_describe_id`), `WeaponExcelConfigData`,
  `MaterialExcelConfigData` (`itemUse`, with `ItemUseOp::UnlockCodex` for
  `ITEM_USE_UNLOCK_CODEX`), `ReliquaryExcelConfigData` (`equipType`, `setId`, `rankLevel`).
- 054_PLAYER_BASIC, 055_PLAYER_ITEM: `PlayerEvent { uid, player, kind }` with
  `PlayerEventKind::ItemsObtained { items: Vec<ObtainedItem>, reason }`, `WeaponPromoted {
  guid, promote_level }` and `ItemUsed { item, count }`; `claim_use_op`; `ItemHistory` for the
  backfill and the artifact set check; `check_grant` and `item::grant(&mut
  World, Entity, &[ItemCount], ActionReason) -> GrantReport` with
  `ActionReason::{ACHIEVEMENT_REWARD, ACHIEVEMENT_GOAL_REWARD}`; `Weapon` by guid.
- 058_QUEST_CORE: `ParentQuestStateChanged { uid, main_id, state }` (a main quest finishes when
  `state` is `ParentQuestState::Finished`); `QuestBook::parent(MainQuestId)` and its
  `total_finish_count` for the backfill.
- 061_WATCHER: `WatcherId { kind, id }` with `WatcherKind::Achievement`, `WatcherConfig`, `add`
  (idempotent), `remove`,
  `progress(&World, Entity, WatcherId) -> Option<WatcherProgress { cur, total, status }>`, event
  `WatcherProgressed { uid, watcher_id, cur, total, status: WatcherStatus }`, `report(&mut World,
  Entity, WatcherTriggerType, param, delta)` with `TRIGGER_UNLOCK_SCENERY_CODEX`,
  `TRIGGER_UNLOCK_SPECIFIC_ANIMAL_CODEX`; event `PushTipsChanged { uid, push_tips_id, state:
  PushTipsState }`.
- 049_WORLD_MONSTER_NPC (through 032): the kill event
  `BossKilledByHate { monster_id, group_id, uids: Vec<Uid> }`, `uids` being 049's
  `engaged_players` (owners of alerted avatars and the players whose last death it caused) and
  the killer, still in the scene. The official
  `Monster::onDie` raises its `MonsterBeKilledByHateListEvent` for every monster death except a
  `Disappear` kill, so this plan asks 049 to raise the event on every such death, not only for
  bosses.
- Assumed from plans not written yet (reconcile there):
  - 048, 049 (through 032): an env animal capture event and a seen event; a viewpoint unlock
    event. Names are theirs; the seam translates them into `CodexInput`.

Crate dependencies: `bevy_ecs`, `open-shen-ecs`, `open-shen-player-core`,
`open-shen-player-quest`, `open-shen-player-watcher`, `open-shen-proto`, `open-shen-protobuf`,
`open-shen-resources`, `open-shen-types`, `tracing`; `open-shen-protobuf-compiler` to build.

## Design

Checked against the official 3.4 `PlayerAchievementComp`, `PlayerCodexComp` and their handlers
during the build; where the first draft guessed differently, official won and the text below says
so.

### Module layout

```
crates/open-shen-feature-achievement/
  proto/save.proto          AchievementsCompBin, CodexCompBin
  src/lib.rs                PLUGIN, the two burst ranks
  src/achievement/state.rs  Achievements, AchievementId, GoalId, Status, Entry
  src/achievement/watch.rs  watcher registration, WatcherProgressed subscriber, the notifies
  src/achievement/claim.rs  the two reward requests, goal_complete (pure)
  src/codex/types.rs        CodexType, CodexInput
  src/codex/index.rs        CodexIndex, CodexIndex::unlock (pure)
  src/codex/state.rs        Codex, TypeData
  src/codex/record.rs       record, backfill, the player event subscribers
  src/codex/handlers.rs     the three codex requests, the full notify
  src/save.rs
```

### Achievements

```rust
pub struct AchievementId(pub u32);
pub struct GoalId(pub u32);

#[derive(Component, Debug, Default)]
pub struct Achievements {
    pub entries: BTreeMap<AchievementId, Entry>,   // only finished or taken ones are stored
    pub taken_goals: BTreeSet<GoalId>,
}
pub struct Entry { pub status: Status, pub finished_at_secs: u32 }
pub enum Status { Finished, RewardTaken }          // Unfinished is the absence of an entry
```

Rules:

- The watcher of an achievement is `WatcherId::new(WatcherKind::Achievement, id)`. On
  `PlayerPhase::Spawned` (agent: 061 says owners re-add on `Login`; `Spawned` also runs before the
  burst and again after a move, which reloads every watcher dormant), every row that is not
  `isDisuse` and has no entry gets `add` with `progress` as the total (official
  `refreshAllAchievement`, minus the entry it creates for each unfinished row). A finished row's
  watcher is not re-added (agent: official keeps it live, but re-adding fires
  `WatcherProgressed` for every finished row on each move). A finished chain root's shared watcher
  is re-added for its open stage; its saved `cur` already meets the root's `progress`, so it fires
  at once, and the rule below keeps the root out of that notify.
- `WatcherProgressed` of an `Achievement` watcher (official `onWatcherProgressUpdate`): for every
  achievement on that watcher, ascending, one with no entry and `cur >= progress` gets
  `Finished` at the wall clock's second and loses the watcher when `isDeleteWatcherAfterFinish`
  (official `finishAchievement`); then one `AchievementUpdateNotify` lists every one that had no
  entry before the event, so plain progress is shown too, and none is sent when there is none
  (agent: official sends a separate notify for each stage it finishes, iterates in no fixed
  order, and also lists stages already finished, which would replay a finished root on each
  login). A disused one with no entry is skipped, as official never adds it.
- `TRIGGER_TARGET_ACHIEVEMENT_PROGRESS` and `TRIGGER_UNLOCK_SCENERY_CODEX` are post-3.4 types with
  no recovered meaning: nothing reports them.
- Status in the client message: no entry is `STATUS_UNFINISHED` with the live watcher's `cur` (0
  when not live) and `progress`; `Finished` and `RewardTaken` report `cur = total = progress`
  (agent: official reads the watcher, which a delete-after-finish row no longer has) and the
  finish second.
- `preStageAchievementId` chains (official `rewriteAchievementConfig`, `StageWatchers`): a stage
  whose trigger type and params equal its chain root's progresses on the root's watcher, added
  with the root's trigger and `progress`; watcher progress runs past that target, so later stages
  finish at their own. A stage with another trigger keeps its own watcher (agent: official allows
  that only for seven 3.4 trigger types and refuses to load the rest, the 7.2 table's 42
  `COMBAT_CONFIG_COMMON` stages among them). A missing stage or a loop also keeps its own, with a
  `warn!`.

Claims (`claim.rs`):

```rust
pub(crate) fn goal_complete(state: &Achievements, goal: GoalId, tables: &AchievementTables) -> bool;
```

- `TakeAchievementRewardReq { id_list }` (official `takeAchievementReward`): in request order,
  each id whose entry is `Finished` and whose `finishRewardId` resolves is checked with
  `check_grant`, set `RewardTaken` and granted on its own under
  `ActionReason::ACHIEVEMENT_REWARD`. Other ids are skipped. A refused check stops the loop and is
  the response's retcode; ids claimed before it stay claimed. Then one `AchievementUpdateNotify`
  of the claimed ids, and `TakeAchievementRewardRsp { item_list, id_list }` with the claimed ids
  and their items merged as official `getMergedItemParamVec`: items with no material row as
  given, then the materials summed by ascending id. Nothing claimable answers `SUCC` with empty lists, as official.
- `TakeAchievementGoalRewardReq { id_list }` (official `takeAchievementGoalReward`): an unknown
  goal is skipped; a taken goal is echoed in `id_list` with no grant; a goal is complete when every
  non-disused achievement whose `goalId` is the goal has an entry (official `getGoalProgress`,
  verified); a complete goal with no `finishRewardId` is skipped and stays untaken; otherwise
  check, mark taken, grant with `ActionReason::ACHIEVEMENT_GOAL_REWARD`. Same stop and response
  rules.
- Login burst, rank 3400: `AchievementAllDataNotify { achievement_list, reward_taken_goal_id_list }`
  with every non-disused row and every row with an entry.

### Codex types and inputs

```rust
pub enum CodexType { Quest = 1, Weapon = 2, Animal = 3, Material = 4, Books = 5, Pushtips = 6,
                     View = 7, Reliquary = 8 }   // define.proto CodexType

pub enum CodexInput {
    MonsterKilled { monster_id: MonsterId },          // official MonsterBeKilledByHateListEvent
    AnimalCaptured { monster_id: MonsterId },         // official EnvAnimalEvent
    AnimalSeen { monster_id: MonsterId },             // official SeeAnimalEvent
    ItemObtained { item: ItemId },
    WeaponPromoted { item: ItemId, promote_level: u32 },
    MainQuestFinished { main_quest_id: MainQuestId },
    ViewpointUnlocked { scene_id: SceneId, group_id: GroupId, config_id: ConfigId },
    PushTipsAdded { push_tip_id: u32 },               // PushTipsChanged entering Start
    BookRead { codex_id: u32 },                       // official ITEM_USE_UNLOCK_CODEX param 0
}

/// The single entry point; the seam calls it for world events, subscribers for player events.
pub fn record(world: &mut World, player: Entity, input: CodexInput);
```

### The codex index

Built once per world at `init_world` from `GameData`, official `CodexExcelConfigMgr::rewrite*`:
rows marked `isDisuse` are left out, a repeated key keeps the first row with a `warn!`.

```rust
#[derive(Resource, Debug, Default)]
pub struct CodexIndex {
    by_describe: HashMap<u32, u32>,                    // describe id -> AnimalCodex id
    count_type: HashMap<u32, AnimalCodexCountType>,    // AnimalCodex id
    seen_active: HashSet<u32>,                         // AnimalCodex ids with isSeenActive
    by_weapon: HashMap<ItemId, u32>,
    by_material: HashMap<ItemId, u32>,
    by_main_quest: HashMap<MainQuestId, u32>,
    by_view: HashMap<(SceneId, GroupId, ConfigId), u32>,
    by_push_tip: HashMap<u32, u32>,
    by_reliquary: HashMap<ItemId, u32>,                // artifact -> its set and rank's entry
    reliquary_pieces: HashMap<u32, Vec<(ItemId, EquipType)>>, // entry -> every artifact of it
}

pub fn build(tables: &AchievementTables, reliquaries: &Table<ReliquaryRow>) -> CodexIndex;

/// Pure: the entry an input unlocks, or `None`; a `Reliquary` one still needs `suit_complete`.
pub fn unlock(&self, monsters: &MonsterTables, input: &CodexInput) -> Option<(CodexType, u32)>;

/// Official `isReliquarySuitActive`, reading `obtained` for each artifact of the entry.
pub fn suit_complete(&self, codex_id: u32, obtained: impl Fn(ItemId) -> bool) -> bool;
```

| Input | Key | Codex type |
|---|---|---|
| `MonsterKilled`, `AnimalCaptured` | the monster row's `describeId` (official `recordAnimalCodex`) to `AnimalCodex.describeId`; 0 or an unknown monster is none | Animal |
| `AnimalSeen` | `creature_describe_id(monster_id)`'s entry must have `isSeenActive`, then as a kill (official `onSeeEnvAnimal`) | Animal |
| `ItemObtained` | `MaterialCodex.materialId`, else `WeaponCodex.weaponId`, else the artifact row's (`setId`, `rankLevel`) to `ReliquaryCodex` (`suitId`, `level`) (official `getCodexTypeAndIdByMaterialId`) | Material, Weapon, Reliquary (once the set is complete) |
| `WeaponPromoted` | `WeaponCodex.weaponId` | Weapon (max promote level) |
| `MainQuestFinished` | `QuestCodex.parentQuestId` | Quest |
| `ViewpointUnlocked` | `ViewCodex` (`sceneId`, `groupId`, `configId`) | View |
| `PushTipsAdded` | `PushTipsCodex.pushTipId` | Pushtips |
| `BookRead` | the id itself, a live `BooksCodex` row (official `recordBooksCodex`) | Books |

Books and artifacts, as official does them:

- Books: official `onObtainItem` ignores the books type; a book unlocks through the item use op
  `ITEM_USE_UNLOCK_CODEX`, whose param 0 is the `BooksCodex` id itself (official
  `internalUseItem` calling `recordBooksCodex`, which notifies). This crate claims the op with
  055's `claim_use_op` and, on 055's `ItemUsed`, records `BookRead` for each `UNLOCK_CODEX` op of
  the used item's row; a param that does not parse logs and unlocks nothing (the item is already
  used, as official). An id the index does not know unlocks nothing (official `isCodexIdValid`,
  minus the disused rows as for every type). Every 7.2 book is a `useOnGain` material, so a book
  unlocks only once 055's grant runs that op on gain; its `ON_GAIN_OPS` lacks it, so a book still
  classifies as unknown and is not granted (055's part, reported to the lead).
- Reliquary: official `onObtainItem` maps an obtained artifact to its set and rank's entry, and
  `recordReliquaryCodex` unlocks it only once `isReliquarySuitActive`: the distinct equip types
  (`EQUIP_BRACER` to `EQUIP_DRESS`) of the artifacts of that set and rank the player ever
  obtained number at least the distinct equip types of every `ReliquaryExcelConfigData` row of
  that set and rank (`getSuitActiveNeedEquipTypeNum`; a set and rank with no rows never
  completes). The entry is new on the piece that completes it, with a notify. Official keeps the
  obtained types in `PlayerItemComp`'s saved `reliquary_suit_list`, filled on every artifact
  added; here they are read from 055's `ItemHistory`, which holds every item id ever obtained
  (agent: the same set of artifacts with no second record to save). The 7.2 circlet-only sets
  (eight entries) complete with one circlet. `ReliquaryCodex` repeating a (`suitId`, `level`)
  keeps the first row with a `warn!`, as the other keys.
- Not built: official login steps for books (`recordBookCodexOnLogin`,
  `removeBookMaterialByBookCodex`) repair book materials held in older saves, and nothing here
  stores a book. Artifacts obtained before this feature count towards a set, but its entry
  unlocks only on the next piece of that set and rank obtained (official has no login step for
  it; see open question 2).
- Fishing and the capture widget (official `onFishingSucc`, `onCaptureSuccEvent`): both call
  `recordAnimalCodex`, so the seam's `record_catch` records `AnimalCaptured` with the monster
  (a no-op in a world without this plugin's index). A success of `FishBattleEndReq` passes the
  fish row's `monsterId` (069's `on_fishing_succ`; a fish with no row unlocks nothing, as
  official logs and skips it); a capture passes the caught monster when the widget's row sets
  `isEnterCodex` (072, read from the 7.2 `ConfigWidgetNew.json` as `is_enter_codex`). Official
  3.4 also bumps the killed count for a fish and the captured count for a capture, and answers
  both per entry (Requests). The 7.2 page reads the two lists by count type in a way 3.4's lists
  do not fit, so the counts wait on open question 4 (`079#codex-capture-and-fish-counts`).

### Codex state

```rust
#[derive(Component, Debug, Default)]
pub struct Codex {
    pub types: BTreeMap<CodexType, TypeData>,
    pub killed: BTreeMap<u32, u32>,                // AnimalCodex id -> kills
    pub last_read_push_tip: Option<(u32, u32)>,    // (codex id, type id), as official
    pub data_version: u32,                         // the last official data fix run, 208001
}
pub struct TypeData {
    pub unlocked: BTreeSet<u32>,
    pub viewed: BTreeSet<u32>,                     // a subset of unlocked
    pub weapon_max_promote: BTreeMap<u32, u32>,    // codex id -> level, Weapon only
}
```

`record` (official `recordCodex` and its callers):

1. `MonsterKilled` bumps `killed` of its animal entry, saturating (official keeps it per monster id
   in the scene comp and sums per describe id on query; per entry is the same sum, agent).
2. `CodexIndex::unlock`; nothing found returns, and so does a `Reliquary` entry whose
   `suit_complete` over the player's `ItemHistory` is false.
3. An unlock not yet in `unlocked` inserts it and sends `CodexDataUpdateNotify { type, id }`; an
   `Animal` unlock reports `TRIGGER_UNLOCK_SPECIFIC_ANIMAL_CODEX` to 061 through `report_with`,
   matching param 0 against the entry's count type code (official `UnlockCodexEvent` and its
   watcher).
4. `WeaponPromoted` above zero raises `weapon_max_promote` when higher and sends the notify with
   `weapon_max_promote_level` (official `tryUpdateWeaponMaxPromoteLevelAndNotify`). An obtained
   weapon records its own promote level the same way.

Backfill on `PlayerPhase::Spawned` (official `recordQuestCodexOnLogin`,
`recordMaterialCodexOnLogin`): quest entries for main quests finished at least once
(`total_finish_count > 0`), with notifies as official; material entries for every id in
`ItemHistory`, without. Tutorial entries unlock only on a live push tip start, as official:
there is no login step for them, so a tip started before this crate existed keeps no entry. The
other official login steps (book items, weapon promote records and viewed push tips rebuilt from older
saves, `removeBookMaterialByBookCodex`) repair data this server never wrote and are not built.

Official one-off data fix 208001 (`checkAndModifyPushTipsCodex`, run by
`checkVersionAndModifyPlayerData`), on `PlayerPhase::Spawned` after the backfill: a viewed
`Pushtips` entry whose push tip row has a `rewardId` and a `watcherId` and whose tip is still
`Start` or `Read` leaves `viewed`, so the client shows its new dot and viewing it pays. Official
keeps one data version per player; here it lives on the codex: `Codex::data_version` holds the
last fix this codex ran, and the fix runs only below 208001, then sets it.

Requests:

- `QueryCodexMonsterBeKilledNumReq { codex_id_list }`: a repeated id answers `FAIL` with empty
  lists (official set size check); else per id in order the kill count, 0 while the entry is not
  unlocked, and a captured count of 0 (open question 4).
- `ViewCodexReq { type_data_list }` (official `viewCodex`): each listed id that is unlocked and not
  yet viewed becomes viewed and is echoed with `have_viewed` true; the rest are left out. The
  newly viewed tutorials' push tips are then read and rewarded together, all or nothing (official
  `tryReadPushTipsAndTakeReward`, see Progress 11-21 17:00). Each newly viewed tutorial also
  updates the recent list (official `updateRecentViewedPushtips`): the first entry of its push tip
  group (`PushTipsConfigData.groupId`, the entry alone when 0) is dropped unless it is the
  tutorial itself, which then stays put; otherwise the tutorial goes to the back and the oldest
  entries fall off past `CONST_VALUE_CODEX_GUIDE_PAPAM` slot 1 (5 on 7.2). The reply's
  `recent_viewed_pushtips_list` is the list newest first, on every view.
- `SetCodexPushtipsReadReq { type_id, codex_id }` (official `setCodexPushtipsLastRead`): a push tip
  entry the index knows and the player unlocked becomes the last read pair; else `FAIL`. The
  response echoes both ids.
- Login burst, rank 3500: `CodexDataFullNotify`, per type the unviewed ids (`have_viewed` false)
  then the viewed ones, the weapon promote map, the recent list newest first, the last read pair; ids the index no longer knows
  are left out.

### Seam rows (for 032)

- `BossKilledByHate { monster_id, uids, .. }`: `record(MonsterKilled)` for every uid in `uids`,
  on that player's entity (official `PlayerCodexComp::onMonsterBeKilledByHateList` and
  `PlayerSceneComp::onMonsterBeKilledByHateList` credit every engaged player). A `Disappear` kill
  raises no event and credits nobody. The kill is recorded from this event only, never also from
  `MonsterDied`, so a killer on the hate list counts once.
- The env animal catch and seen events (049) and the viewpoint event (048, official
  `ViewSceneryEvent` with scene, group and config): `record(AnimalCaptured | AnimalSeen |
  ViewpointUnlocked)`. The catch is world-gadget's `EnvAnimalCaught` (official
  `onCatchEnvAnimal`, `recordAnimalCodex` on the caught id): a monster env animal unlocks its
  entry, while a gadget animal's id names no monster row and unlocks nothing, as official.

Player-side events this crate subscribes to itself: 054's `ItemsObtained` (one `ItemObtained` per
obtained item, and a `WeaponPromoted` at the new weapon's promote level), `WeaponPromoted`
(the weapon's item id read off its entity by guid) and `ItemUsed` (a `BookRead` per
`UNLOCK_CODEX` op of the item's row), 058's `ParentQuestStateChanged` with
`Finished`, 061's `PushTipsChanged` (filtered to `state == PushTipsState::Start`) and
`WatcherProgressed`.

## Persistence

| Tag | Component | Message | Schema |
|---|---|---|---|
| `feature-achievement/achievements` | `Achievements` | `AchievementsCompBin` | 1 |
| `feature-achievement/codex` | `Codex` | `CodexCompBin` | 1 |

```proto
// package open_shen.feature_achievement
message AchievementsCompBin {
  repeated AchievementBin achievements = 1;   // ascending id
  repeated uint32 taken_goals = 2;
}
message AchievementBin { uint32 id = 1; uint32 status = 2; uint32 finished_at_secs = 3; }
message CodexCompBin {
  repeated CodexTypeBin types = 1;            // ascending type
  map<uint32, uint32> killed = 2;             // AnimalCodex id -> kills
  uint32 last_read_codex = 3;
  uint32 last_read_type = 4;
  uint32 data_version = 5;                    // the last official data fix run
}
message CodexTypeBin {
  uint32 type = 1;
  repeated uint32 unlocked = 2;
  repeated uint32 viewed = 3;
  map<uint32, uint32> weapon_max_promote = 4;
}
```

Modelled on the official `AchievementBin` (its `finish_timestamp` is seconds),
`PlayerAchievementCompBin`, `CodexTypeDataBin` and `PlayerCodexCompBin`. An unknown status code or
codex type fails the load. On load, official `init`: unlocked and viewed ids the index no longer
knows (disused or gone) are dropped. Watcher progress is 061's part. The messages are entered in
the crate's own `proto/schema.lock` (010).

## Events and intents

Consumed: `WatcherProgressed`, `PushTipsChanged` (061, `Start` only);
`PlayerEventKind::{ItemsObtained, WeaponPromoted, ItemUsed}` (054, 055); `ParentQuestStateChanged` (058);
`PlayerPhase::Spawned`. Called by the seam: `record` for world events. Watcher reports:
`UNLOCK_SPECIFIC_ANIMAL_CODEX`. Published: none (no crate below may react; quests that need an
achievement read 061's watcher state).

## Packets

Handled: `TakeAchievementRewardReq`, `TakeAchievementGoalRewardReq`,
`QueryCodexMonsterBeKilledNumReq`, `ViewCodexReq`, `SetCodexPushtipsReadReq`. Sent:
`AchievementAllDataNotify`, `AchievementUpdateNotify`, `CodexDataFullNotify`,
`CodexDataUpdateNotify`, the responses.

Orderings: a claim sends item notifies, then `AchievementUpdateNotify`, then the response. A kill
that unlocks a codex entry sends `CodexDataUpdateNotify` in the same batch as the death notifies,
after them (the route runs in the settle that follows the kill). Achievement notifies caused by a
watcher follow 061's own `WatcherChangeNotify` when 061 sends one.

## Data

| Table | 7.2 | Notes |
|---|---|---|
| `AchievementExcelConfigData` | present, 2,073 rows, every used field named (`id`, `goalId`, `triggerConfig`, `progress`, `finishRewardId`, `isDisuse`, `isDeleteWatcherAfterFinish`, `preStageAchievementId`) | 126 trigger types, evaluated by 061 |
| `AchievementGoalExcelConfigData` | present, 75 rows; the first row omits `id`, so it is goal 0, and 1,149 achievements omit `goalId` (goal 0); goal 17 has no `finishRewardId` | goal 0 is real: this table is exempt from 017 rule 4 (drop id 0 rows), so goal 0 loads under its own number and no goal is renumbered |
| `AnimalCodexExcelConfigData` | present, 591 rows; four keys obfuscated, the used ones named | |
| `WeaponCodexExcelConfigData`, `MaterialCodexExcelConfigData`, `QuestCodexExcelConfigData`, `ViewCodexExcelConfigData`, `PushTipsCodexExcelConfigData` | present, used fields named | |
| `BooksCodexExcelConfigData` | present, 298 rows (18 disused), used fields named (`id`, `isDisuse`) | `materialId` not read: the use op names the codex id |
| `ReliquaryCodexExcelConfigData` | present, 129 rows, used fields named (`id`, `suitId`, `level`, `isDisuse`) | the per-slot artifact ids are not read: official reads the set's rows instead |
| `ReliquaryExcelConfigData` (`equipType`, `setId`, `rankLevel`) | present | already loaded for 055 |
| `MonsterExcelConfigData` (`describeId`), `MonsterDescribeExcelConfigData` | present | already loaded for 049 |

Nothing here is blocked on data. Achievements whose triggers 061 cannot evaluate yet simply never
finish.

## Tests

Unit tests:

- `achievement/claim.rs`: `merged_items_keep_non_materials_in_order_then_sum_materials_by_id`,
  `a_goal_is_complete_when_every_active_achievement_of_it_is_finished`,
  `disused_achievements_do_not_block_a_goal`,
  `a_claim_grants_each_finished_achievement_and_marks_it_taken`,
  `claiming_again_answers_succ_with_nothing`, `a_refused_bag_check_stops_at_that_id`,
  `a_taken_goal_is_echoed_without_a_grant`, `a_goal_without_a_reward_stays_untaken`.
- `achievement/watch.rs` (in-process world):
  `spawn_adds_a_watcher_for_every_unfinished_achievement`,
  `a_finished_watcher_marks_the_achievement_finished_once` (a taken reward stays taken),
  `a_stage_shares_its_chain_root_s_watcher_only_when_the_triggers_match`,
  `a_stage_chain_progresses_on_its_root_s_watcher_and_finishes_stage_by_stage`,
  `a_restore_re_adding_a_finished_root_s_watcher_reports_only_open_stages`,
  `delete_after_finish_removes_the_watcher`,
  `progress_of_a_non_achievement_watcher_is_ignored`,
  `progress_sends_an_update_with_the_watcher_s_count`,
  `all_data_lists_every_active_row_and_the_taken_goals`.
- `codex/index.rs`: `a_monster_kill_maps_through_describe_id_to_its_animal_entry`,
  `a_kill_reads_the_monster_row_s_describe_id_not_its_id_digits`,
  `a_seen_animal_unlocks_only_a_seen_active_entry`, `a_material_maps_before_a_weapon`,
  `disused_rows_are_not_indexed`, `a_viewpoint_is_keyed_by_scene_group_and_config`,
  `a_read_book_unlocks_only_a_live_books_entry`,
  `an_artifact_maps_through_its_set_and_rank_to_its_entry`,
  `a_set_completes_once_every_slot_of_its_rank_was_obtained`,
  `a_set_whose_rows_have_one_slot_completes_with_one_piece`.
- `codex/record.rs`: `a_used_book_unlocks_its_entry_with_a_notify`,
  `an_artifact_entry_unlocks_on_the_piece_that_completes_its_set`,
  `a_new_unlock_notifies_once_and_a_repeat_is_silent`,
  `kills_count_even_after_the_entry_is_unlocked`, `weapon_promote_only_raises_the_max_level`,
  `an_obtained_weapon_records_its_promote_level`,
  `backfill_unlocks_finished_quests_and_held_materials` (a main quest finished once, restarted),
  `fix_208001_reopens_viewed_tutorials_whose_tip_is_unpaid`, `fix_208001_runs_once_per_codex`.
- `codex/handlers.rs`: `kill_counts_answer_0_until_the_entry_is_unlocked`,
  `a_repeated_codex_id_fails_the_query`, `viewing_marks_only_unlocked_unviewed_ids`,
  `the_full_notify_lists_unviewed_then_viewed_ids`, `set_read_needs_an_unlocked_push_tip_entry`,
  `viewing_an_unread_tutorial_reads_it_and_pays_its_reward`,
  `one_finished_tutorial_in_a_view_refuses_every_reward_but_still_reads`.
- `save.rs`: `both_parts_round_trip`, `both_parts_match_golden_bytes`,
  `ids_the_pack_lost_are_dropped_on_load`.
- `tests/pack.rs` (real pack): the 7.2 index sizes and the kill entries of a slime, an Invoker
  Archdeacon (`describeId` 21005) and a crane (`describeId` of another crane); a five-slot set
  (10010 at rank 1, entry 30106001) completes only with all five slots, a circlet-only one
  (15009 at rank 3, entry 30108303) with its circlet.
- 017 (`open-shen-resources`): `books_and_reliquary_codex_rows_read_their_keys`,
  `a_book_reads_the_unlock_codex_op`; the fixture and real-pack load tests cover both tables.
- Seam route (032's `seam/achievement.rs`): wiring, no unit test; the co-op kill check and the
  Archdeacon check below cover it in game.

In-game checks live in `docs/CATALOGUE.md` (9.26 and 9.27, the QST features) under the feature
each proves:

- Achievements: QST-183 (80031 on Mondstadt waypoints), QST-184 (the 81056 stage chain),
  QST-185 (claiming), QST-186 (a category reward).
- The Archive: QST-190 (kills, co-op kills, the Invoker Archdeacon), QST-196 (weapons),
  QST-197 (book 100178), QST-198 (set 10010).

## References

- hk4e-sources: `gameserver/src/player/achievement/player_achievement_comp.cpp` (`addWatcher`,
  `onWatcherProgressUpdate`, `finishAchievement`, `takeAchievementReward`,
  `takeAchievementGoalReward`, `getGoalProgress`, `notifyAllData`),
  `gameserver/src/player/player_codex_comp.cpp` (`recordCodex`, `recordAnimalCodex`,
  `onMonsterBeKilledByHateList`, `recordWeaponCodex`, `tryUpdateWeaponMaxPromoteLevelAndNotify`,
  `recordReliquaryCodex`, `recordBooksCodex`, `getCodexTypeAndIdByMaterialId`,
  `recordQuestCodexOnLogin`, `recordMaterialCodexOnLogin`, `viewCodex`,
  `setCodexPushtipsLastRead`, `getCodexMonsterBeKilledNum`, `checkAndModifyPushTipsCodex`),
  `gameserver/src/player/item/player_item_comp.cpp` (`internalUseItem` for
  `ITEM_USE_UNLOCK_CODEX`, `processByAddItemResultVec`, `recordReliquarySuit`,
  `isReliquarySuitActive`), `hk4e_data/src/txt_data_manual/CodexExcelConfig.cpp`
  (`rewriteBooksConfig`, `rewriteReliquaryConfig`), `ReliquaryExcelConfig.cpp`
  (`rewriteReliquaryExcelConfig`, `getSuitActiveNeedEquipTypeNum`),
  `gameserver/src/player/player.cpp` (`checkVersionAndModifyPlayerData`,
  `addAllModifyDataFunc`), `AchievementBin`,
  `CodexTypeDataBin`, `PlayerCodexCompBin` in `hk4e_proto/src/server_only/bin.server.pb.cc`.
- Grasscutter: `src/main/java/emu/grasscutter/game/achievement/Achievements.java`,
  `src/main/java/emu/grasscutter/game/player/PlayerCodex.java`,
  `src/main/java/emu/grasscutter/server/packet/recv/HandlerQueryCodexMonsterBeKilledNumReq.java`.
- AstaPS: `src/main/java/emu/grasscutter/game/achievement/`,
  `docs/achievement-goal-response-7.1.md` (goal reward response fields and retcode 629),
  `src/test/java/emu/grasscutter/game/achievement/AchievementWatchersTest.java`.
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_achievement.proto`, `cmd_codex.proto`,
  `define.proto` (`CodexType`).
- animegamedata2: `ExcelBinOutput/AchievementExcelConfigData.json`,
  `AchievementGoalExcelConfigData.json`, `AnimalCodexExcelConfigData.json`, the other `*Codex*`
  tables.

## Tasks

- [x] Report to the lead: the seam rows for 032 (the codex route moves to `BossKilledByHate`);
  049 raises `BossKilledByHate` on every non-`Disappear` monster death; the two burst ranks match
  031. This crate registers no `CondKind` (054's table
  names none for it).
- [x] 017 rows: achievement, goal, animal, weapon, material, quest, view and push tips codex tables.
- [x] 017 rows: books and reliquary codex tables; `ItemUseOp::UnlockCodex`.
- [x] `codex/index.rs`, `codex/record.rs`: the books and reliquary keys, `suit_complete`, the
  `BookRead` input from `ItemUsed` and the claimed op; tests first.
- [x] `codex/index.rs`: tests with `todo!()` bodies, then the index.
- [x] `codex/state.rs`, `codex/record.rs`: tests, then implementation; codex handlers.
- [x] `achievement/claim.rs` and `watch.rs`: tests, then implementation; achievement handlers.
- [x] `save.proto`, `save.rs`, golden tests; both login burst hooks.
- [x] Create `crates/open-shen-feature-achievement/INDEX.md` with the in-game items; full gate.
- [x] Game wiring (032): the `feature-achievement` Cargo feature in `all-logic`, the plugin in
  `stock_plugins`, `seam/achievement.rs` routing `BossKilledByHate` to `record`.
- [x] `open_shen::feature::achievement` re-export and the changelog line for the feature.
- [x] Recovery (client): the 7.2 client drops a `recent_viewed_pushtips_list` longer than the
  second parameter of row 464 of a config table its codex module reads. Find that table in the
  pack, then build the recent list (one codex id per push tip group, newest first, as official).
  Row 464 is `CONST_VALUE_CODEX_GUIDE_PAPAM` (Progress 11-24-2026).

## Open questions

1. Tutorials started before this feature existed never got their Archive entry: entries unlock
   only on a live `PushTipsChanged` start, and the spawn backfill rebuilds only quest and
   material entries, so those tutorials never show and never pay. Should the spawn backfill also
   unlock the `PUSHTIPS` entry of every held tip in `Start` or `Read` (not official)? Related:
   official data fix 208001 (`checkAndModifyPushTipsCodex`) moves a viewed tutorial whose tip is
   still `Start` or `Read` back to unviewed, which would let tutorials viewed before the reward
   existed pay. Recommended: yes to both, as one-off login repairs. Closed 11-23: official fix
   208001 only; the tutorial entry backfill (built 11-21) is removed, so older accounts keep the
   entries their tips unlocked live and nothing more (see Progress).
2. Artifact sets completed before this feature: their entries unlock only when the next piece of
   that set and rank is obtained, since official has no login step for artifacts (its record
   always existed). Should the spawn backfill also unlock, silently, every `Reliquary` entry whose
   `suit_complete` already holds over `ItemHistory` (not official)? Answered (human, 11-23-2026):
   no backfill, as official. Not built.
3. After a relog the 7.2 client opened Archive > Tutorials on the first entry under "Recently
   Unlocked" (60700003), not on the last read pair the login notify carried (60300011, type 0;
   the client's own request leaves the type unset). Which input the client's page selection
   reads (the last read pair, `recent_viewed_pushtips_list`, or unviewed entries first) is only
   in the 7.2 client binary. Nothing built until that is read. Closed 11-23: unviewed entries
   first, then the recent list in its order; the last read pair only once every tutorial is viewed
   (Progress 11-23 08:50:16). The relog matched this; with the recent list unbuilt, the page opens
   on the first unviewed entry.
4. Capture and fish counts in `QueryCodexMonsterBeKilledNumRsp` (QST-241). Official 3.4 sums
   per entry the kills and fish catches into `be_killed_num_list` and the capture widget catches
   into `be_captured_num_list`. The 7.2 page reads field 3 (killed) for kill and capture count
   entries and field 10 (captured) for fish entries (009, 11-23), so 3.4's lists show a fish 0
   caught and a capture entry its kills: the 7.2 server fills them differently, and how is not
   recovered (`079#codex-capture-and-fish-counts`). Build 3.4's counts anyway (nothing changes on
   the 7.2 page), put fish catches in the captured list as the 7.2 page reads it (agent guess,
   capture entries still unknown), or wait for a recording? Recommended: wait for the recording.
   Built (11-30, build-first sprint, agent reading): 3.4's counts, with a capture entry's
   captures in field 3 in place of its kills and a fish entry's catches in field 10 in place of
   its captures (Progress 11-30).

## Progress

- [11-21-2026] (02:55:18) Built `crates/open-shen-feature-achievement` test-first: the codex index,
  record and handlers, achievement watchers and claims, both save parts and login notifies, a
  real-pack index test. Not built: books and reliquary codex, fishing and capture inputs, push tip
  reads and rewards in `ViewCodexReq`, the login migrations. Game wiring (plugin, `BossKilledByHate`
  route) and the 061 leaf row for `UnlockSpecificAnimalCodex` are left to their owners.
- [11-21-2026] (03:27:08) Review fixes: kills and captures key on the monster row's `describeId`
  (a seen animal gates on its creature describe id first); matching stages share their chain
  root's watcher; reward items merge as official; the quest backfill reads `total_finish_count`;
  the plugin is wired into the game with the `BossKilledByHate` codex route.
- [11-21-2026] (03:43:32) Second review: a watcher's progress notify lists only stages open before
  the event, so a restore re-adding a finished root's watcher no longer resends it as finished
  (dormant-restore test, relog in-game check); the merged notify and this rule are marked agent
  picks; the seam report task is ticked.
- [11-21-2026] (16:53:24) From 048 (`feat/world-gadget-viewpoint`): `SceneryViewed { uid,
  scene_id, group_id, config_id }` becomes `record(CodexInput::ViewpointUnlocked)` on the
  viewer's entity, in `seam/achievement.rs` with feature-achievement (official
  `PlayerCodexComp::onViewScenery`).
- [11-21-2026] (17:00:37) Tutorial rewards, from a tester report that reading tutorials paid nothing. The 7.2
  client reads tutorials only through `ViewCodexReq` (type `PUSHTIPS`) and
  `SetCodexPushtipsReadReq`, now mapped at 594; it never sent `GetPushTipsRewardReq` or
  `PushTipsReadFinishReq`. `ViewCodexReq` now runs official `tryReadPushTipsAndTakeReward`:
  each newly viewed tutorial's push tip (`CodexIndex::push_tip`, `PushTipsCodex.pushTipId`) is
  read through 061's `read_finish` and listed in `push_tips_read_list` when that succeeds, then
  all of them go to 061's `take_reward` together and are listed in `push_tips_reward_list`
  when it succeeds, so one already finished tip refuses the batch, as official. The 7.2 reply's
  two unnamed lists (12 and 3) are these two; the client only compares them, and which is which
  is not recovered, so both stay unmapped and the client sees them equal (empty). Every 7.2
  tutorial row with a reward pays 300001.
- [11-21-2026] (17:21:56) Review fixes: a test pins the all-or-nothing batch (one finished tip
  refuses every reward, reads and views still land). Open question 1 records the tutorials an
  older account never unlocked; not built.
- [11-21-2026] (17:37:20) Open question 1 closed, both repairs built test-first (human decision:
  build both). The spawn backfill unlocks the `Pushtips` entry of every held tip in `Start` or
  `Read`, silently (deviation, not official: official only unlocks on the tip's start). Official
  data fix 208001 runs once per codex on spawn, gated by a new saved `data_version` (field 5 of
  `CodexCompBin`, additive, schema stays 1): a viewed tutorial whose rewarded, watcher-started tip
  is still `Start` or `Read` goes back to unviewed, so viewing it pays. Player-watcher gains
  `PushTips::iter` for the backfill.
- [11-21-2026] (17:59:29) Review fixes: the 208001 test pins every guard (a paid tip, a tip with
  no watcher and one with no reward stay viewed). Official also runs every data fix on a new
  player (its data version loads 0), so the only deviation is where the marker lives: per codex,
  not per player. References name the fix and its runner.
- [11-21-2026] (19:18:26) player-watcher handles `TRIGGER_UNLOCK_TRANS_POINT` (061), so the 80031 check is
  runnable: `tp 2381 230 37 3` to waypoint 34, then `unlockmap`, on
  `crates/open-shen-feature-achievement/INDEX.md`.
- [11-22-2026] (16:45:33) The re-export task is ticked: `open_shen::feature::achievement` and its
  changelog line were already on main (`src/open-shen/src/lib.rs`, `src/open-shen/CHANGELOG.md`).
- [11-22-2026] (16:46:49) Designed the books and reliquary codex as official 3.4: both tables
  load in 017, `BookRead` comes from `ITEM_USE_UNLOCK_CODEX` on `ItemUsed`, and an obtained
  artifact unlocks its set and rank's entry once every slot of it was obtained, read from
  `ItemHistory` instead of a second saved record (agent). Books wait on player-core running
  the op on gain; open question 2 asks about sets completed before this feature.
- [11-23-2026] (06:10:36) M8 plan tick sweep against main: ticked the books and reliquary codex
  tasks: 017's `BooksCodexRow` and `ReliquaryCodexRow` with `ItemUseOp::UnlockCodex`
  (`crates/open-shen-resources/src/excel/item.rs`, an on-gain op in player-core's
  `item/mod.rs`), and `codex/index.rs` (`suit_complete`, the books and reliquary keys) and
  `codex/record.rs` (`BookRead` from `ItemUsed`, `claim_book_op`), merged from
  `feat/player-core-codex-unlock-use`. 061's table has no `Leaf` entry for
  `UNLOCK_SPECIFIC_ANIMAL_CODEX`, so `record.rs`'s report of it moves nothing yet (061's task).
  Open question 2 is still unanswered.
- [11-23-2026] (06:26:14) 061 now has the `UNLOCK_SPECIFIC_ANIMAL_CODEX` `Leaf` entry
  (`feat/player-watcher-m8-leaves`), so `record.rs`'s report moves the watcher; test
  `a_new_animal_entry_moves_only_its_count_type_watcher`.
- [11-23-2026] (07:45:00) On `fix/game-tester-archive-aranyaka-realm`, checked two in-game tutorial
  findings against official 3.4. The tutorial still open on leaving gets only
  `SetCodexPushtipsReadReq`, which official answers by setting the last read pair and nothing
  else, so it neither pays nor clears the dot; the paid ones were one-page tutorials (117 and 255),
  the unpaid ones have two and three pages (703, 817) and the client showed a dot on Next, so it
  reports a tutorial viewed only after its last page. No code change; the tutorial check on
  `crates/open-shen-feature-achievement/INDEX.md` now says to page through. The page opening on
  another tutorial after a relog is open question 3; the recent viewed list stays unbuilt (its
  limit is server-only, 079#recent-viewed-tutorials-limit; its groups are client data).
- [11-23-2026] (08:50:16) Client recovery batch 4 on `fix/proto-v72-client-recovered-ids-4`, for the
  tutorials page question on `fix/game-tester-archive-aranyaka-realm`: the 7.2 client picks the
  selected tutorial like this.
  - If any tutorial is unviewed, the page opens on the head of its first group: the unviewed
    tutorials, then the `recent_viewed_pushtips_list` entries in list order. In one open mode it
    first moves a chosen tip to the front: the one the page was opened for, else the last tip
    another client module holds.
  - Only when every tutorial is viewed does it select the entry whose codex id is
    `last_read_pushtips_codex_id`, unless the client's last read type is still its 999 sentinel. If
    no entry matches, it selects the first entry.
  - `recent_viewed_pushtips_list` is 7.2 field 3 in `CodexDataFullNotify` and 2 in `ViewCodexRsp`,
    and the last read pair is 8 (type) and 15 (codex id); all are read from the client's parsers,
    with the numbers already mapped. The client drops a recent list longer than a cap from its own
    config (row 464, second parameter). That cap is client data, not server data.
- [11-23-2026] (12:53:28) Open question 1 settled as official fix 208001 only: the spawn
  backfill no longer unlocks the `Pushtips` entry of held tips in `Start` or `Read`, so
  `backfill` is official `recordQuestCodexOnLogin` and `recordMaterialCodexOnLogin` again. Fix
  208001, its tests and `Codex::data_version` stay. Removed with it:
  `backfill_unlocks_the_entries_of_started_and_read_tips_silently`, `CodexIndex::push_tip_codex`
  and player-watcher's `PushTips::iter`, which only the backfill read. The in-game check for
  tips started before the Archive had tutorial entries is deleted.
- [11-23-2026] (23:41:02) `QueryCodexMonsterBeKilledNumRsp`'s kill and capture counts are mapped
  for 7.2 at 3 and 10 (009), so the Living Beings page shows the defeated count the answer
  carries. The 7.2 page reads the capture list only for fish entries; `on_query_kills` still
  answers 0 there, as nothing records a capture yet.
- [11-24-2026] (12:00:00) On `feat/m8-recovery-r4`, the recent tutorials list:
  - Row 464 is `ConstValueExcelConfigData`'s `CONST_VALUE_CODEX_GUIDE_PAPAM`: the constant's enum
    value is 464 in the 7.2 client's const value enum and in official 3.4's name table, and the
    7.2 row reads 29 and 5. Official 3.4's const config checks `player_level_to_show_codex_` and
    `recent_viewed_pushtips_codex_limit_` together, so the client and the server cap the list at
    the same 5.
  - Built as official `updateRecentViewedPushtips` (Requests): `Codex.recent_push_tips`, oldest
    first, saved as `CodexCompBin.recent_push_tips` (6, lock updated); `CodexIndex`'s push tip
    groups from `PushTipsConfigData.groupId` (017's `PushTipsRow.group_id`; 7.2's seven grouped
    tips, 3004 to 3010, share group 1); `ViewCodexRsp` and `CodexDataFullNotify` list it newest
    first. Tests in `state.rs` and the handler test seen failing on a `todo!()` stub first; the
    group index test, the save golden and the real-pack test (the seven grouped entries and the
    limit 5) were written with their code.
  - In-game check on this crate's `INDEX.md` (`src/codex/handlers.rs`), not run.
- [11-25-2026] (13:51:04) `feat/world-script-variable-bindings`: QST-241 (capture and fish counts)
  not built. Official 3.4's counts (Requests, "Fishing and the capture widget") do not fit the 7.2
  page's reading of the two lists, and the 7.2 server's fill is server data
  (`079#codex-capture-and-fish-counts`); open question 4 asks how to go on. QST-241 is now blocked
  on that entry.
- [11-25-2026] (16:00:00) On `feat/feature-codex-and-home-costume-entry`: a caught fish and a
  capture widget catch with `isEnterCodex` unlock their animal entries (official
  `onFishingSucc`, `onCaptureSuccEvent`) through the game seam's `record_catch`, which records
  `AnimalCaptured`; the widget row's flag is read from the 7.2 pack (017, 072). The counts stay
  open question 4. Test: resources `a_capture_widget_reads_its_capture_tags` reads the flag; the
  unlock itself is `AnimalCaptured`'s existing index test. In-game checks under QST-244 and
  QST-191 (now unblocked), not run.
- [11-26-2026] (06:20:55) On `feat/feature-craft-unlocks-and-env-animal-codex`: the seam's
  `achievement.rs` routes world-gadget's `EnvAnimalCaught` to `record_catch` (official
  `PlayerCodexComp::onCatchEnvAnimal`), so a caught lizard or crab unlocks its Living Beings
  entry with its notify and moves `UNLOCK_SPECIFIC_ANIMAL_CODEX`. Wiring only, no unit test (the
  unlock is `AnimalCaptured`'s existing index test). In-game check under QST-268, not run.
- [11-28-2026] (09:12:59) Coverage sweep of the 11 open items against main
  (`docs/plan-sweep-031-025-038-067-060-071-037`). No GAP, so no code changed.
  - STALE, the 11 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under QST-183 to QST-198, where their state lives (all ticked there but QST-186's
    category reward; the waypoint and book items no longer wait on player-watcher or player-core;
    none was run in this task). The list now names the catalogue features.
- [11-30-2026] (03:05:00) QST-241 on `feat/quest-post34-conds-objectives`, design and build. An
  agent reading of the data (079 "Codex capture and fish counts"): neither list moves on a hand
  catch or a kill of a capture count animal, and field 3 moves on kills of kill count entries;
  the data holds no net capture or fish catch. Built: `Codex::captured`
  (save field 7, official `monster_captured_num_map_`) counts every capture widget catch through
  the new `CodexInput::AnimalNetted`, whether or not the widget enters the codex (official
  `PlayerSceneComp::onCaptureSuccEvent`, the unlock staying `AnimalCaptured`'s); a fish catch is
  the new `CodexInput::FishCaught`, which unlocks as before and counts in the killed map as a
  kill (official `onFishingSucc`); a hand catch (`AnimalCaptured`) still counts nothing. The
  query answers 3.4's lists, but a capture entry's captures go in field 3 in place of its kills
  and a fish entry's catches in field 10 in place of its captures, the fields the 7.2 page reads
  (009); kill entries are unchanged. An agent reading of partial data, so both in-game checks
  keep the 079 blocker. Tests: the
  record inputs and the query in `codex/`, the save round trip; each was seen failing first
  (the query on a `todo!()` stub, the inputs as compile errors). The game seam's fishing and
  capture widget paths record the new inputs.
- [11-30-2026] (03:40:00) QST-241 review fixes: the in-game checks of QST-190, QST-191 and
  QST-244 unticked, since the kill query, the fish path and the capture path behind them changed;
  QST-190 names field 3 carrying captures for a capture count animal; the stale seam and crate
  index entries now name the three catch inputs and the capture counts.
- [12-01-2026] (13:52:08) QST-293 on `feat/world-scene-map-tips-seen-monster`: `AnimalSeen` now
  has its producer. The seen event is not 049's: official raises `SeeAnimalEvent` from the
  client's `SeeMonsterReq` in `PlayerSceneComp::addSeenMonster`, on a monster's first sighting
  only, so player-core's `scene_progress` (057) emits `PlayerEventKind::MonsterSeen` and
  `codex::record::on_player_event` records `AnimalSeen` from it; the entry still unlocks only when
  it is `isSeenActive`. Test: `a_see_monster_request_unlocks_a_seen_active_animal_once`, through
  the registry's `SeeMonsterReq` handler, seen failing before the event arm existed.
