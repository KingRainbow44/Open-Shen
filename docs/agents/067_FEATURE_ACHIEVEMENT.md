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
  quest finished, viewpoint unlocked, push tip added), monster kill and capture counts, viewed
  marks and push tip read state.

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
  `MaterialExcelConfigData`.
- 054_PLAYER_BASIC, 055_PLAYER_ITEM: `PlayerEvent { uid, player, kind }` with
  `PlayerEventKind::ItemsObtained { items: Vec<ObtainedItem>, reason }` and `WeaponPromoted {
  guid, promote_level }`; `ItemHistory` for the backfill; `check_grant` and `item::grant(&mut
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
}

/// Pure: the entry an input unlocks, or `None`.
pub fn unlock(&self, monsters: &MonsterTables, input: &CodexInput) -> Option<(CodexType, u32)>;
```

| Input | Key | Codex type |
|---|---|---|
| `MonsterKilled`, `AnimalCaptured` | the monster row's `describeId` (official `recordAnimalCodex`) to `AnimalCodex.describeId`; 0 or an unknown monster is none | Animal |
| `AnimalSeen` | `creature_describe_id(monster_id)`'s entry must have `isSeenActive`, then as a kill (official `onSeeEnvAnimal`) | Animal |
| `ItemObtained` | `MaterialCodex.materialId`, else `WeaponCodex.weaponId` | Material, Weapon |
| `WeaponPromoted` | `WeaponCodex.weaponId` | Weapon (max promote level) |
| `MainQuestFinished` | `QuestCodex.parentQuestId` | Quest |
| `ViewpointUnlocked` | `ViewCodex` (`sceneId`, `groupId`, `configId`) | View |
| `PushTipsAdded` | `PushTipsCodex.pushTipId` | Pushtips |

Not built, as official does it differently from the first draft:

- Books: official `onObtainItem` ignores the books type; a book unlocks through the item use op
  `ITEM_USE_UNLOCK_CODEX` (official `recordBooksCodex`), which 055 does not run yet.
- Reliquary: official `recordReliquaryCodex` unlocks a set's entry only once
  `isReliquarySuitActive`, a per-(set, rank) record of the equip types obtained that 055 does not
  keep. Not "any piece".
- Fishing and the capture widget (official `onFishingSucc`, `onCaptureSuccEvent`): no input or
  producer exists.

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
2. `CodexIndex::unlock`; nothing found returns.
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
`ItemHistory`, without. The same backfill unlocks, without a notify, the `Pushtips` entry of
every held push tip in `Start` or `Read` (agent, not official: tutorials started before this
crate existed never got their entry, and the login notify lists them unviewed). The other
official login steps (book items, weapon promote records and viewed push tips rebuilt from older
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
  unlocked, and a captured count of 0.
- `ViewCodexReq { type_data_list }` (official `viewCodex`): each listed id that is unlocked and not
  yet viewed becomes viewed and is echoed with `have_viewed` true; the rest are left out. The
  newly viewed tutorials' push tips are then read and rewarded together, all or nothing (official
  `tryReadPushTipsAndTakeReward`, see Progress 11-21 17:00). The recent viewed push tips list is
  not built: its limit and push tip groups come from 7.2 fields not recovered.
- `SetCodexPushtipsReadReq { type_id, codex_id }` (official `setCodexPushtipsLastRead`): a push tip
  entry the index knows and the player unlocked becomes the last read pair; else `FAIL`. The
  response echoes both ids.
- Login burst, rank 3500: `CodexDataFullNotify`, per type the unviewed ids (`have_viewed` false)
  then the viewed ones, the weapon promote map, the last read pair; ids the index no longer knows
  are left out.

### Seam rows (for 032)

- `BossKilledByHate { monster_id, uids, .. }`: `record(MonsterKilled)` for every uid in `uids`,
  on that player's entity (official `PlayerCodexComp::onMonsterBeKilledByHateList` and
  `PlayerSceneComp::onMonsterBeKilledByHateList` credit every engaged player). A `Disappear` kill
  raises no event and credits nobody. The kill is recorded from this event only, never also from
  `MonsterDied`, so a killer on the hate list counts once.
- The env animal catch and seen events (049) and the viewpoint event (048, official
  `ViewSceneryEvent` with scene, group and config): `record(AnimalCaptured | AnimalSeen |
  ViewpointUnlocked)`.

Player-side events this crate subscribes to itself: 054's `ItemsObtained` (one `ItemObtained` per
obtained item, and a `WeaponPromoted` at the new weapon's promote level) and `WeaponPromoted`
(the weapon's item id read off its entity by guid), 058's `ParentQuestStateChanged` with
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
`PlayerEventKind::{ItemsObtained, WeaponPromoted}` (054, 055); `ParentQuestStateChanged` (058);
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
| `BooksCodexExcelConfigData`, `ReliquaryCodexExcelConfigData` | present, used fields named | not read: nothing unlocks these types yet (see the codex index) |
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
  `disused_rows_are_not_indexed`, `a_viewpoint_is_keyed_by_scene_group_and_config`.
- `codex/record.rs`: `a_new_unlock_notifies_once_and_a_repeat_is_silent`,
  `kills_count_even_after_the_entry_is_unlocked`, `weapon_promote_only_raises_the_max_level`,
  `an_obtained_weapon_records_its_promote_level`,
  `backfill_unlocks_finished_quests_and_held_materials` (a main quest finished once, restarted),
  `backfill_unlocks_the_entries_of_started_and_read_tips_silently`,
  `fix_208001_reopens_viewed_tutorials_whose_tip_is_unpaid`, `fix_208001_runs_once_per_codex`.
- `codex/handlers.rs`: `kill_counts_answer_0_until_the_entry_is_unlocked`,
  `a_repeated_codex_id_fails_the_query`, `viewing_marks_only_unlocked_unviewed_ids`,
  `the_full_notify_lists_unviewed_then_viewed_ids`, `set_read_needs_an_unlocked_push_tip_entry`,
  `viewing_an_unread_tutorial_reads_it_and_pays_its_reward`,
  `one_finished_tutorial_in_a_view_refuses_every_reward_but_still_reads`.
- `save.rs`: `both_parts_round_trip`, `both_parts_match_golden_bytes`,
  `ids_the_pack_lost_are_dropped_on_load`.
- `tests/pack.rs` (real pack): the 7.2 index sizes and the kill entries of a slime, an Invoker
  Archdeacon (`describeId` 21005) and a crane (`describeId` of another crane).
- Seam route (032's `seam/achievement.rs`): wiring, no unit test; the co-op kill check and the
  Archdeacon check below cover it in game.

In-game checks, on `crates/open-shen-feature-achievement/INDEX.md`:

- [ ] **In-game:** once player-watcher handles `TRIGGER_UNLOCK_TRANS_POINT` (no 7.2 achievement
  finishes on a single waypoint), unlock Mondstadt waypoints; achievement 80031 counts each one
  and pops up as finished at 23.
- [ ] **In-game:** claim a finished achievement; the primogems arrive and the entry shows the
  claimed mark; relog and it stays claimed.
- [ ] **In-game:** kill a monster type never killed before; the Archive's living beings page shows
  it with a kill count of 1.
- [ ] **In-game:** in co-op, let one player hit a monster and another land the kill; both players'
  Archive pages show the kill.
- [ ] **In-game:** obtain a new weapon; the Archive's weapon page lists it; ascend it and the page
  shows the higher ascension.
- [ ] **In-game:** complete every achievement of a small category and claim the category reward;
  the reward arrives and the category shows claimed.
- [ ] **In-game:** obtain 100 of material 101301 (console); achievement 81056 pops up as finished
  and the next stage, 81057, shows 100 towards its 600 in the achievements menu.
- [ ] **In-game:** after that, log out and back in; no 81056 popup shows again and 81057 still
  shows 100 towards its 600.
- [ ] **In-game** (on 032's `seam/INDEX.md`): defeat an Invoker Archdeacon (monster 22100101) for
  the first time; the Archive's living beings page unlocks its entry with a kill count of 1.

## References

- hk4e-sources: `gameserver/src/player/achievement/player_achievement_comp.cpp` (`addWatcher`,
  `onWatcherProgressUpdate`, `finishAchievement`, `takeAchievementReward`,
  `takeAchievementGoalReward`, `getGoalProgress`, `notifyAllData`),
  `gameserver/src/player/player_codex_comp.cpp` (`recordCodex`, `recordAnimalCodex`,
  `onMonsterBeKilledByHateList`, `recordWeaponCodex`, `tryUpdateWeaponMaxPromoteLevelAndNotify`,
  `recordReliquaryCodex`, `recordQuestCodexOnLogin`, `recordMaterialCodexOnLogin`, `viewCodex`,
  `setCodexPushtipsLastRead`, `getCodexMonsterBeKilledNum`, `checkAndModifyPushTipsCodex`),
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
- [ ] 017 rows: books and reliquary codex tables (not read; see Data).
- [x] `codex/index.rs`: tests with `todo!()` bodies, then the index.
- [x] `codex/state.rs`, `codex/record.rs`: tests, then implementation; codex handlers.
- [x] `achievement/claim.rs` and `watch.rs`: tests, then implementation; achievement handlers.
- [x] `save.proto`, `save.rs`, golden tests; both login burst hooks.
- [x] Create `crates/open-shen-feature-achievement/INDEX.md` with the in-game items; full gate.
- [x] Game wiring (032): the `feature-achievement` Cargo feature in `all-logic`, the plugin in
  `stock_plugins`, `seam/achievement.rs` routing `BossKilledByHate` to `record`.
- [x] `open_shen::feature::achievement` re-export and the changelog line for the feature.

## Open questions

1. Tutorials started before this feature existed never got their Archive entry: entries unlock
   only on a live `PushTipsChanged` start, and the spawn backfill rebuilds only quest and
   material entries, so those tutorials never show and never pay. Should the spawn backfill also
   unlock the `PUSHTIPS` entry of every held tip in `Start` or `Read` (not official)? Related:
   official data fix 208001 (`checkAndModifyPushTipsCodex`) moves a viewed tutorial whose tip is
   still `Start` or `Read` back to unviewed, which would let tutorials viewed before the reward
   existed pay. Recommended: yes to both, as one-off login repairs. Closed 11-21: both built (see
   Progress).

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
