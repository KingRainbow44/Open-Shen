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
- 017_RESOURCES_TABLES: `Area::Achievement` (rows below), `reward::items`; `MonsterExcelConfigData`
  (`describeId`), `WeaponExcelConfigData`, `MaterialExcelConfigData`, `ReliquaryExcelConfigData`
  (`setId`).
- 054_PLAYER_BASIC, 055_PLAYER_ITEM: `PlayerEvent { uid, player, kind }` with
  `PlayerEventKind::ItemsObtained { items: Vec<ObtainedItem>, reason }` and `WeaponPromoted {
  guid, item_id, promote_level }`; `ItemStacks::iter` for the backfill; `item::grant(&mut World,
  Entity, &[ItemCount], ActionReason) -> GrantReport` with `ActionReason::{ACHIEVEMENT_REWARD,
  ACHIEVEMENT_GOAL_REWARD}`.
- 058_QUEST_CORE: `ParentQuestStateChanged { uid, main_id, state }` (a main quest finishes when
  `state` is `ParentQuestState::Finished`); `parent_state(&World, Entity, MainQuestId)` for the
  backfill.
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

Crate dependencies: `open-shen-player-core`, `open-shen-player-watcher`,
`open-shen-player-quest`, `open-shen-ecs`, `open-shen-resources`, `open-shen-proto`, `bevy_ecs`,
`thiserror`, `tracing`.

## Design

### Module layout

```
crates/open-shen-feature-achievement/
  proto/save.proto          AchievementsCompBin, CodexCompBin
  src/lib.rs                PLUGIN
  src/achievement/state.rs  Achievements, AchievementId, GoalId, Status
  src/achievement/watch.rs  registration, WatcherProgressed subscriber
  src/achievement/claim.rs  take_rewards, take_goal_rewards (pure checks)
  src/achievement/handlers.rs
  src/codex/types.rs        CodexType, CodexInput
  src/codex/index.rs        CodexIndex, codex_ids_for (pure)
  src/codex/state.rs        Codex, KillCounts
  src/codex/record.rs       record, backfill
  src/codex/handlers.rs
  src/save.rs
```

### Achievements

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AchievementId(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GoalId(pub u32);

#[derive(Component, Debug, Default)]
pub struct Achievements {
    pub entries: BTreeMap<AchievementId, Entry>,   // only finished or taken ones are stored
    pub taken_goals: BTreeSet<GoalId>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry { pub status: Status, pub finished_at: UnixMillis }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status { Finished, RewardTaken }          // Unfinished is the absence of an entry
```

Rules:

- The watcher of an achievement is `WatcherId::new(WatcherKind::Achievement, id)` (the official
  `PlayerAchievementComp::addWatcher` keys watchers by achievement id; the kind keeps the id apart
  from other tables' rows with the same number). On `PlayerPhase::Spawned`, every row that is not
  `isDisuse` and has no entry gets `add(world, player, watcher, &row.trigger_config)` with
  `progress` as the total: every unfinished achievement is a live watcher, about 1,900 per player,
  which costs memory and no time because 061 indexes watchers by trigger type. 061 keeps the
  progress.
- `WatcherProgressed` whose `watcher_id.kind` is `Achievement`, with `status ==
  WatcherStatus::Finished` and no entry
  inserts `Finished` with `finished_at = now`, removes the watcher when
  `isDeleteWatcherAfterFinish`, and reports achievement progress to 061 (the trigger
  `TRIGGER_TARGET_ACHIEVEMENT_PROGRESS` counts finished achievements). Every change sends
  `AchievementUpdateNotify` with the one achievement.
- Status in the client message: no entry is `STATUS_UNFINISHED` with the watcher's `cur` and
  `total`; `Finished` is `STATUS_FINISHED`; `RewardTaken` is `STATUS_REWARD_TAKEN`; both of the
  latter report `cur = total = progress`.
- `preStageAchievementId` chains are display only: each stage is its own watcher (agent).

Claims (`claim.rs`, pure over the component and the tables):

```rust
pub(crate) fn claimable(state: &Achievements, ids: &[AchievementId]) -> Vec<AchievementId>;
pub(crate) fn goal_complete(state: &Achievements, goal: GoalId, rows: &AchievementTables) -> bool;
```

- `TakeAchievementRewardReq { id_list }`: claims every id whose entry is `Finished`, in request
  order, grants the `finishRewardId` items in one `grant(.., ActionReason::ACHIEVEMENT_REWARD)`,
  sets `RewardTaken`. Ids not claimable are skipped; none claimable answers `REWARD_HAS_TAKEN`
  when all were taken, else `FAIL` (agent: retcode.proto has no achievement code). Response
  `TakeAchievementRewardRsp { item_list, id_list }` with the claimed ids.
- `TakeAchievementGoalRewardReq { id_list }`: a goal is complete when every non-disused
  achievement whose `goalId` is the goal has an entry (agent, verify against `getGoalProgress`);
  taken goals answer `REWARD_HAS_TAKEN` (the AstaPS 7.1 note shows 629 for this case). Grants the
  goal's `finishRewardId` with `ActionReason::ACHIEVEMENT_GOAL_REWARD`.
- Login burst, rank 3400: `AchievementAllDataNotify { achievement_list, reward_taken_goal_id_list }`
  with every non-disused achievement (2,073 rows minus 163 disused).

### Codex types and inputs

```rust
code_enum! { pub enum CodexType: u32 {   // define.proto CodexType
    Quest = 1 => "CODEX_TYPE_QUEST", Weapon = 2 => "CODEX_TYPE_WEAPON",
    Animal = 3 => "CODEX_TYPE_ANIMAL", Material = 4 => "CODEX_TYPE_MATERIAL",
    Books = 5 => "CODEX_TYPE_BOOKS", Pushtips = 6 => "CODEX_TYPE_PUSHTIPS",
    View = 7 => "CODEX_TYPE_VIEW", Reliquary = 8 => "CODEX_TYPE_RELIQUARY",
}}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodexInput {
    MonsterKilled { monster_id: MonsterId },
    AnimalCaptured { animal_id: u32 },
    AnimalSeen { animal_id: u32 },
    ItemObtained { item: ItemId },
    WeaponPromoted { item: ItemId, promote_level: u32 },
    MainQuestFinished { main_quest_id: MainQuestId },
    ViewpointUnlocked { group_id: GroupId, config_id: ConfigId },
    PushTipsAdded { push_tip_id: u32 },   // from PushTipsChanged entering PushTipsState::Start
}

/// The single entry point; the seam calls it for world events, subscribers for player events.
pub fn record(world: &mut World, player: Entity, input: CodexInput);
```

### The codex index

Built once per world at `init_world` from `GameData`:

```rust
#[derive(Resource, Debug, Default)]
pub struct CodexIndex {
    by_describe: HashMap<u32, u32>,           // MonsterDescribe id -> AnimalCodex id
    monster_describe: HashMap<MonsterId, u32>,
    by_animal: HashMap<u32, u32>,             // capture and seen ids -> AnimalCodex id
    by_weapon: HashMap<ItemId, u32>,
    by_material: HashMap<ItemId, (CodexType, u32)>,   // MaterialCodex or BooksCodex
    by_relic: HashMap<ItemId, u32>,           // each of a ReliquaryCodex row's five pieces
    by_main_quest: HashMap<MainQuestId, u32>,
    by_view: HashMap<(GroupId, ConfigId), u32>,
    by_push_tip: HashMap<u32, u32>,
    count_type: HashMap<u32, CountType>,      // AnimalCodex countType: kill, capture, fish
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CountType { Kill, Capture, Fish }

/// Pure: which codex entries an input unlocks, and which counter it bumps.
pub fn codex_ids_for(index: &CodexIndex, input: &CodexInput) -> Lookup;
pub struct Lookup { pub unlock: Option<(CodexType, u32)>, pub count: Option<(u32, CountType)> }
```

Mapping, from the 7.2 tables:

| Input | Table and key | Codex type |
|---|---|---|
| `MonsterKilled` | `MonsterExcelConfigData.describeId` to `AnimalCodexExcelConfigData.describeId` (`CODEX_MONSTER`, count kill) | Animal |
| `AnimalCaptured`, `AnimalSeen` | `AnimalCodexExcelConfigData` rows with count capture or fish, or `isSeenActive` | Animal |
| `ItemObtained` weapon | `WeaponCodexExcelConfigData.weaponId` | Weapon |
| `ItemObtained` material | `MaterialCodexExcelConfigData.materialId`, else `BooksCodexExcelConfigData.materialId` | Material, Books |
| `ItemObtained` relic | `ReliquaryCodexExcelConfigData` (`capId`, `cupId`, `flowerId`, `leatherId`, `sandId`) | Reliquary |
| `WeaponPromoted` | `WeaponCodexExcelConfigData.weaponId` | Weapon (max promote level) |
| `MainQuestFinished` | `QuestCodexExcelConfigData.parentQuestId` | Quest |
| `ViewpointUnlocked` | `ViewCodexExcelConfigData` (`groupId`, `configId`) | View |
| `PushTipsAdded` | `PushTipsCodexExcelConfigData.pushTipId` | Pushtips |

A relic unlocks its set's codex entry on any piece (agent, verify against
`recordReliquaryCodex`). Rows marked `isDisuse` are left out of the index.

### Codex state

```rust
#[derive(Component, Debug, Default)]
pub struct Codex {
    pub types: BTreeMap<CodexType, TypeData>,
    pub counts: BTreeMap<u32, KillCounts>,     // AnimalCodex id
    pub recent_push_tips: VecDeque<u32>,       // newest first, at most 10 (agent)
    pub last_read_push_tip: Option<(u32, u32)>,// (type id, codex id)
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TypeData {
    pub unlocked: BTreeSet<u32>,
    pub viewed: BTreeSet<u32>,
    pub weapon_max_promote: BTreeMap<u32, u32>,   // codex id -> level, Weapon only
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KillCounts { pub killed: u32, pub captured: u32 }
```

`record`:

1. `codex_ids_for`; nothing found returns.
2. A count bumps `killed` or `captured` (saturating).
3. An unlock not yet in `unlocked` inserts it and sends `CodexDataUpdateNotify { type, id }`;
   `View` and `Animal` unlocks also report `TRIGGER_UNLOCK_SCENERY_CODEX` or
   `TRIGGER_UNLOCK_SPECIFIC_ANIMAL_CODEX` to 061 with the codex id.
4. `WeaponPromoted` raises `weapon_max_promote` if higher and sends the notify with
   `weapon_max_promote_level`.

Backfill on `PlayerPhase::Spawned` (as the official `recordQuestCodexOnLogin` and
`recordMaterialCodexOnLogin`): quest entries for finished main quests, and material and book
entries for items in the bag, are inserted without notifies. This repairs saves made before this
plugin was enabled.

Requests:

- `QueryCodexMonsterBeKilledNumReq { codex_id_list }`: the two count lists in request order, 0
  for unknown ids.
- `ViewCodexReq { type_data_list }`: marks each listed id viewed when unlocked; answers the
  viewed state and empty push tip reward lists (push tip rewards are 061's, agent).
- `SetCodexPushtipsReadReq { type_id, codex_id }`: sets `last_read_push_tip`, pushes the id to
  the front of `recent_push_tips`.
- Login burst, rank 3500: `CodexDataFullNotify` with every type's unlocked ids, `have_viewed_list`
  aligned with `codex_id_list`, weapon promote map, recent and last read push tips.

### Seam rows (for 032)

- `BossKilledByHate { monster_id, uids, .. }`: `record(MonsterKilled)` for every uid in `uids`,
  on that player's entity (the official `PlayerCodexComp::onMonsterBeKilledByHateList`
  credits every engaged player). A `Disappear` kill raises no event and credits nobody. The kill
  is recorded from this event only, never also from `MonsterDied`, so a killer on the hate list
  counts once.
- The env animal capture and seen events (049) and the viewpoint unlock event (048):
  `record(AnimalCaptured | AnimalSeen | ViewpointUnlocked)`.

Player-side events this crate subscribes to itself: 054's `ItemsObtained` (one input per obtained
item) and `WeaponPromoted`, 058's `ParentQuestStateChanged` with `Finished`, 061's `PushTipsChanged`
(filtered to `state == PushTipsState::Start`, recorded as the codex input `PushTipsAdded`) and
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
message AchievementBin { uint32 id = 1; uint32 status = 2; uint64 finished_at_ms = 3; }
message CodexCompBin {
  repeated CodexTypeBin types = 1;            // ascending type
  repeated KillCountBin counts = 2;           // ascending codex id
  repeated uint32 recent_push_tips = 3;
  uint32 last_read_type = 4;
  uint32 last_read_codex = 5;
}
message CodexTypeBin {
  uint32 type = 1;
  repeated uint32 unlocked = 2;
  repeated uint32 viewed = 3;
  repeated PromoteBin weapon_max_promote = 4;
}
message PromoteBin { uint32 codex_id = 1; uint32 level = 2; }
message KillCountBin { uint32 codex_id = 1; uint32 killed = 2; uint32 captured = 3; }
```

Modelled on the official `AchievementBin`, `PlayerAchievementCompBin`, `CodexTypeDataBin` and
`PlayerCodexCompBin`. The official kept kill counts in the scene component; they live here
because only the codex reads them (agent). Watcher progress is 061's part. The messages are
entered in the crate's own `proto/schema.lock` (010).

## Events and intents

Consumed: `WatcherProgressed`, `PushTipsChanged` (061, `Start` only);
`PlayerEventKind::{ItemsObtained, WeaponPromoted}` (054, 055); `ParentQuestStateChanged` (058);
`PlayerPhase::Spawned`. Called by the seam: `record` for world events. Watcher reports: achievement
progress, the two codex triggers. Published: none (no crate below may react; quests that need an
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
| `WeaponCodexExcelConfigData`, `MaterialCodexExcelConfigData`, `BooksCodexExcelConfigData`, `ReliquaryCodexExcelConfigData`, `QuestCodexExcelConfigData`, `ViewCodexExcelConfigData`, `PushTipsCodexExcelConfigData` | present, used fields named | |
| `MonsterExcelConfigData` (`describeId`), `MonsterDescribeExcelConfigData` | present | already loaded for 049 |

Nothing here is blocked on data. Achievements whose triggers 061 cannot evaluate yet simply never
finish.

## Tests

Unit tests:

- `achievement/claim.rs`: `claimable_keeps_only_finished_ids`,
  `a_goal_is_complete_when_every_active_achievement_of_it_is_finished`,
  `disused_achievements_do_not_block_a_goal`.
- `achievement/watch.rs` (in-process world):
  `spawn_adds_a_watcher_for_every_unfinished_achievement`,
  `a_finished_watcher_marks_the_achievement_finished_once`,
  `delete_after_finish_removes_the_watcher`,
  `progress_of_a_non_achievement_watcher_is_ignored`.
- `achievement/handlers.rs`: `claiming_twice_answers_reward_has_taken`,
  `a_claim_grants_every_claimable_reward_in_one_grant`.
- `codex/index.rs`: `a_monster_kill_maps_through_describe_id_to_its_animal_entry`,
  `a_book_material_maps_to_the_books_type`, `any_relic_piece_maps_to_its_set_entry`,
  `disused_rows_are_not_indexed`.
- Seam route (032's, pure part): `a_hate_list_kill_records_every_engaged_player_once`.
- `codex/record.rs`: `a_new_unlock_notifies_once_and_a_repeat_is_silent`,
  `kills_count_even_after_the_entry_is_unlocked`,
  `weapon_promote_only_raises_the_max_level`,
  `backfill_unlocks_finished_quests_without_notifies`.
- `save.rs`: `both_parts_round_trip`, `both_parts_match_golden_bytes`.

In-game checks, on `crates/open-shen-feature-achievement/INDEX.md`:

- [ ] **In-game:** open a waypoint for the first time; the achievement it completes pops up and
  shows as finished in the achievements menu.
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

## References

- hk4e-sources: `gameserver/src/player/achievement/player_achievement_comp.cpp` (`addWatcher`,
  `onWatcherProgressUpdate`, `finishAchievement`, `takeAchievementReward`,
  `takeAchievementGoalReward`, `getGoalProgress`, `notifyAllData`),
  `gameserver/src/player/player_codex_comp.cpp` (`recordCodex`, `recordAnimalCodex`,
  `onMonsterBeKilledByHateList`, `recordWeaponCodex`, `tryUpdateWeaponMaxPromoteLevelAndNotify`,
  `recordReliquaryCodex`, `recordQuestCodexOnLogin`, `recordMaterialCodexOnLogin`, `viewCodex`,
  `setCodexPushtipsLastRead`, `getCodexMonsterBeKilledNum`), `AchievementBin`,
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

- [ ] Report to the lead: the seam rows for 032 (the codex route moves to `BossKilledByHate`);
  049 raises `BossKilledByHate` on every non-`Disappear` monster death; 017 exempts the goal table
  from rule 4; the two burst ranks match 031. This crate registers no `CondKind` (054's table
  names none for it).
- [ ] 017 rows: achievement, goal and every codex table.
- [ ] `codex/index.rs`: tests with `todo!()` bodies, then the index.
- [ ] `codex/state.rs`, `codex/record.rs`: tests, then implementation; codex handlers.
- [ ] `achievement/claim.rs` and `watch.rs`: tests, then implementation; achievement handlers.
- [ ] `save.proto`, `save.rs`, golden tests; both login burst hooks.
- [ ] Create `crates/open-shen-feature-achievement/INDEX.md` with the in-game items; full gate.

## Open questions

None.
