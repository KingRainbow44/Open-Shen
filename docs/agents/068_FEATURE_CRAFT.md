# Human - Craft

"World / player / features"

"Pure logic, outbox + events"

"Equipment as entities, materials as a map"

"Own schema, modelled on official"

"Own resource pack repo"

"World first"

---

# Agent - Craft

## Scope

Builds `crates/open-shen-feature-craft`: cooking (recipes, proficiency, manual and auto quality,
character specialty dishes), compound queues (the cooking pot's timed "processing"), forging
(timed queues, wall-clock completion, stop and refund), combine (crafting bench) and material
conversion (combine recipes of type convert). It also applies the avatar life effects (passive
talents) these crafts read.

Left to other plans: removing and adding items, bag limits and item hints (055_PLAYER_ITEM); the
artifact strongbox (`ReliquaryDecomposeReq`, 055, blocked on data);
avatar proud skills (056_PLAYER_AVATAR); open states and player level (054_PLAYER_BASIC); quest
progress (058); watcher progress (061); furniture making, which looks similar but is home state
(075_FEATURE_HOME); food use and satiation (032 item use, 042 world-combat); running the
ability action that asks for an ability cook (045). The ability cook itself (Escoffier's skill) is
this crate's `cook::ability_cook`. No world crate is touched: nothing here needs a scene.

## Depends on

- 020_ECS_CORE: `Plugin`, `Registrar`, `HandlerCtx`, `Outbox`, `Recipient`, `WallClock`,
  `WorldRng`, `GameData`, `PlayerUid`, `Timers`, `TimerSpec`, `TimerId`, `Clock::Wall`, `PlayerPhase`,
  seam `PlayerLevel`, `WorldLevel`.
- 021_ECS_PERSIST_MOVE: `PersistEntry`, `changed_on_root`, `SaveCx`, `LoadCx`, `PartError`.
- 015_SAVE_FORMAT: string tags `<crate short name>/<component>`; payloads `<Component>CompBin`.
- 017_RESOURCES_TABLES: `Table`, `Row`, `ResourcePack`; this plan adds an `Area::Craft` (below).
- 003_TYPES: `ItemId`, `ItemCount { item, count }`, `AvatarId`, `Guid`, `UnixMillis`, `Retcode`
  (constants spelled as the generated proto names without `RETCODE_`, `Retcode::RECIPE_LOCKED`).
- 031_GAME_LOGIN_SAVE: `Registrar::login_notify` with ranks 1300 (Cook and Compound), 2100
  (Forge) and 4300 (Combine) from its burst table.
- 054_PLAYER_BASIC: `basic::is_open(&World, Entity, OpenStateId) -> bool`; `basic::prop`,
  `basic::set_prop` and `PlayerProp::ForgePoint` (a `Feature` prop this crate writes);
  `DailyReset`; `PlayerEvent` with `PlayerEventKind::OpenStateChanged { id, value }` and
  `PlayerEventKind::DailyRefresh { boundaries }`.
- 055_PLAYER_ITEM: `item::Cost(pub Vec<ItemCount>)`, `item::check_cost(&World, Entity, &Cost,
  ActionReason) -> Result<CostToken, Retcode>`, `item::pay(&mut World, CostToken)`,
  `item::grant(&mut World, Entity, &[ItemCount], ActionReason) -> GrantReport` (infallible; the
  hints are `GrantReport.obtained`), `item::count(&World, Entity, ItemId) -> u32`,
  `ActionReason::{COOK, COMPOUND, COMPOUND_BOOST, FORGE_COST, FORGE_OUTPUT, FORGE_RETURN, COMBINE,
  CONVERT}` (008's generated constants), and `PlayerEventKind::ItemUsed { item_id, count,
  target }`, emitted by 055 after a successful use.
- 056_PLAYER_AVATAR: `avatar::by_id(&World, Entity, AvatarId) -> Option<Entity>`,
  `avatar::by_guid(&World, Entity, Guid) -> Option<Entity>`, `avatar::proud_skills(&World,
  Entity) -> impl Iterator<Item = ProudSkillId>`, `ProudSkillId`.
- 058, 059 player-quest: `player_quest::trigger(&mut World, Entity, QuestTrigger::RecipeUnlocked
  { recipe_id })`.
- 061_WATCHER: `player_watcher::report(&mut World, Entity, WatcherTriggerType, param: u32,
  delta: u32)` with the official trigger enum.

## Design

### Module layout

```
crates/open-shen-feature-craft/
  Cargo.toml          deps: open-shen-ecs, open-shen-player-core, open-shen-player-quest,
                      open-shen-player-watcher, open-shen-resources, open-shen-types,
                      open-shen-proto, bevy_ecs, thiserror, tracing
  proto/save.proto    CookCompBin, ForgeCompBin, CombineCompBin
  src/lib.rs          PLUGIN, CraftError
  src/cook.rs         Cooking state, quality, proficiency, specialty
  src/compound.rs     CompoundQueues, enqueue, take, boost
  src/forge.rs        ForgeQueues, start, take, stop, timer
  src/combine.rs      UnlockedCombines, combine and convert
  src/life.rs         LifeEffect, gathered from an avatar's proud skills
  src/unlock.rs       default unlocks, item-use unlocks, unlock notifies
  src/open.rs         OpenStateId consts COOK (9), COMBINE (30), FORGE (37)
  src/persist.rs      the three PersistEntry consts and their save/load functions
  src/handlers.rs     packet handlers, registered in lib.rs
```

### Components (all on the player entity)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RecipeId(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CompoundId(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ForgeId(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CombineId(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ForgeQueueId(pub u32);

#[derive(Component, Debug, Default)]
pub struct Cooking {
    pub grade: u32,                                  // client shows it; never raised in 3.4 code
    pub recipes: BTreeMap<RecipeId, u32>,            // unlocked recipe -> proficiency
}

#[derive(Component, Debug, Default)]
pub struct CompoundQueues {
    pub unlocked: BTreeSet<CompoundId>,
    pub queues: BTreeMap<CompoundId, VecDeque<UnixMillis>>,   // output time per queued item
}

#[derive(Component, Debug, Default)]
pub struct ForgeQueues {
    pub unlocked: BTreeSet<ForgeId>,
    pub queues: BTreeMap<ForgeQueueId, ForgeQueue>,
    pub last_queue_id: u32,
    pub last_point_refresh: UnixMillis,              // 0 until the first forge point refill
    pub timer: Option<TimerId>,                      // runtime only, not saved
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForgeQueue {
    pub forge_id: ForgeId,
    pub avatar_id: Option<AvatarId>,
    pub count: u32,
    pub taken: u32,
    pub start: UnixMillis,
    pub single: Duration,                            // forge time after life effects
    pub proud_skills: Vec<ProudSkillId>,             // effects frozen at start, as official
}

#[derive(Component, Debug, Default)]
pub struct UnlockedCombines(pub BTreeSet<CombineId>);
```

Open states are `basic::is_open(world, player, open::COOK)` and the like; the ids are
Grasscutter's `OpenState` numbers, pinned by a test against the 7.2 `OpenStateConfigData` rows.
The compound pot has no open state of its own and uses `COOK` (agent).

### Forge points (`forge.rs`)

Built as official (`PlayerForgeComp::tryRefreshForgePoint`, `doRefreshForgePoint`,
`tryConsumeForgePoint`, `tryReturnForgePoint`, `notifyCurForgePoint`). The balance is 054's
`PlayerProp::ForgePoint` (10029), written with `basic::set_prop`, which saves it with the other
`Feature` props and queues the `PlayerPropNotify` the official `notifyCurForgePoint` sends. Seven
7.2 `Forge` rows (11001 to 11007) carry a non-zero `forgePoint`.

```rust
pub fn day_limit(pack: &ResourcePack) -> u32;          // CONST_VALUE_FORGE_POINT_DAY_LIMIT
pub fn refresh_due(last: UnixMillis, last_boundary: UnixMillis) -> bool;
pub fn try_refresh_points(world: &mut World, player: Entity, now: UnixMillis);
pub fn consume_points(world: &mut World, player: Entity, per_item: u32, count: u32)
    -> Result<(), Retcode>;
pub fn return_points(world: &mut World, player: Entity, per_item: u32, unfinished: u32);
```

- Refill: only while `open::FORGE` is open. Due when `last_point_refresh` is 0 or lies before
  054's `DailyReset.last_boundary` (the official same-day test against the region's daily reset,
  054). A refill sets the balance to `day_limit` (it does not add) and stores `now`. It runs on
  `PlayerPhase::Spawned` (the official `onLogin`), on `DailyRefresh` and on `OpenStateChanged`
  for `open::FORGE`.
- Consume: `forgePoint * forge_count` with a checked multiply; more than the balance is
  `FORGE_POINT_NOT_ENOUGH`. Checked in `check_start` after the queue checks and before the item
  cost, the official position; paid in `start` with the items.
- Return: `stop` gives back `forgePoint * unfinished` when the row's `forgePoint` is non-zero and
  `open::FORGE` is open, capped at `day_limit`.

### Cooking (`cook.rs`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CookQuality { Failed = 1, Normal = 2, Perfect = 3 }   // qte_quality 1..=3

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CookMode { Manual(CookQuality), Auto }

pub struct CookPlan {
    recipe: RecipeId,
    count: u32,
    mode: CookMode,
    assist: Option<Entity>,
    cost: CostToken,
}

pub struct CookResult {
    pub items: Vec<ItemCount>,        // normal output, item_list
    pub extra: Vec<ItemCount>,        // specialty and multi-output, extra_item_list
    pub proficiency: u32,
}

pub fn mode_of(qte_quality: u32, count: u32) -> Result<CookMode, Retcode>;
pub fn check_cook(world: &World, player: Entity, req: &PlayerCookReq) -> Result<CookPlan, Retcode>;
pub fn cook(world: &mut World, player: Entity, plan: CookPlan) -> CookResult;
pub fn roll_auto_qualities(weights: [u32; 3], count: u32, rng: &mut WorldRng)
    -> BTreeMap<CookQuality, u32>;
pub fn qte_range_ratio(row: &CookRecipeRow, effects: &[LifeEffect]) -> f32;
```

`mode_of`, after the official `is_auto_qte = qte_quality == 0 || cook_count > 1`: auto when either
holds, otherwise manual with that quality; a quality above 3 is `Retcode::FAIL` (logged as the
official "max_qte_quality is"). `check_cook` runs in order, each failure returning its code:

1. `cook_count == 0`: `FAIL`. Open state `open::COOK` closed: `OPEN_STATE_NOT_OPEN`.
2. Recipe row missing: `RECIPE_NOT_EXIST`. Not in `Cooking::recipes`: `RECIPE_LOCKED`.
3. `assist_avatar != 0` and not owned: `CAN_NOT_FIND_AVATAR`. The assist avatar carries a
   `CookCanNotCook` life effect for this recipe's food type: `AVATAR_CAN_NOT_COOK`.
4. Auto mode and proficiency below `maxProficiency`: `RECIPE_NOT_AUTO_QTE`.
5. `check_cost` over `inputVec` times `count`: `ITEM_COUNT_NOT_ENOUGH` on failure.

`cook`:

1. Qualities: manual is `{quality: count}`; auto is `roll_auto_qualities(qteQualityWeightVec)`,
   one weighted draw per item, so a 0,0,100 recipe always yields perfect.
2. Per quality, output `qualityOutputVec[quality - 1]` times its count.
3. Specialty, as the official `bonusReplaceOutput`: a `CookBonus` row for `(assist avatar,
   recipe)` of type `COOK_BONUS_REPLACE` applies to every quality group, not only perfect. The
   rate is `complexParamVec[quality - 1]` percent from the table (the 3.4 vector on row 2004 is
   `10, 10, 15`; Grasscutter's 25/20/15 by rank is not used), raised by the largest
   `CookAddBonusProb` effect (`modifyBonusPercentProudSkill`). One binomial draw over the group's
   count gives how many items become `paramVec[0]`; those move from `items` to `extra`. A row
   whose `complexParamVec` is shorter than the quality, or whose `paramVec` is empty, replaces
   nothing and logs, as official.
4. Life effects of the assist avatar: `CookPerfectMultiOutput` adds `param` extra items on each
   perfect item; `CookProbMultiOutput` adds one extra item with probability `param`. Rolls use
   `WorldRng`.
5. `pay(cost, ActionReason::COOK)`, then `grant(items ++ extra, ActionReason::COOK)`.
6. Proficiency: only `Manual(Perfect)` adds `1 + CookExtraProficiency` effects, capped at
   `maxProficiency`. Crossing the cap reports `WatcherTriggerType::SkilledAtRecipe` with the
   recipe id. Every cook reports `Cook` with the count.

`PlayerCookArgsReq` returns `qte_range_ratio`: 1.0, widened by the largest
`CookWidenJudgeArea` effect of the assist avatar (agent: max, not sum, as the official
`max_widen_ratio` local suggests).

`PlayerRandomCookReq` answers `Retcode::SUCC` with no effect, as the official handler does.

### Ability cooking (`cook.rs`)

```rust
pub struct AbilityCook { pub avatar: AvatarId }
pub fn ability_cook(world: &mut World, player: Entity, req: AbilityCook)
    -> Result<Vec<ItemCount>, Retcode>;
```

The entry point for a cook that an ability starts instead of the cooking menu. Its one 7.2 user is
Escoffier's held skill: when its `Escoffier_CookFood_Progress` global value reaches 150 the ability
runs `RequestEscoffierFood`, and `EscoffierFoodListenMixin` then waits for the dish, branching on
items 108558, 108606, 108822, 108823, 108824 and 108825 (7.2
`ConfigAbility_Avatar_Escoffier.json`). No official source covers it (post-3.4), so the message
the client sends, how the dish is chosen and whether ingredients are paid are recovered from the
7.2 client and marked as recovered. `ability_cook` then grants through `item::grant` with
`ActionReason::COOK` and reports `Cook`, as a menu cook does. Until a rule is recovered it answers
`FAIL`, logged once, never a guessed dish. The request reaches this crate either as its own
command (`on_request` here) or, if it arrives inside an ability invoke, as a seam event from 045.

### Compound queues (`compound.rs`)

One FIFO of output times per compound id; an item is ready when its time is past.

```rust
pub fn enqueue(queues: &mut CompoundQueues, row: &CompoundRow, count: u32, now: UnixMillis)
    -> Result<(), Retcode>;
pub fn ready(queue: &VecDeque<UnixMillis>, now: UnixMillis) -> u32;
pub fn take(queues: &mut CompoundQueues, ids: &[CompoundId], now: UnixMillis)
    -> BTreeMap<CompoundId, u32>;
pub fn boost(queues: &mut CompoundQueues, ids: &[CompoundId], by: Duration, now: UnixMillis);
pub fn queue_data(id: CompoundId, queue: &VecDeque<UnixMillis>, now: UnixMillis)
    -> CompoundQueueData;
```

- `enqueue`: locked id `RECIPE_LOCKED`; `len + count > queueSize` `COMPOUND_QUEUE_FULL`; each new
  item's time is `max(last item time, now) + costTime` seconds, so items process one at a time.
- `PlayerCompoundMaterialReq`: `check_cost(inputVec * count)` then `enqueue`, then `pay` with
  `ActionReason::COMPOUND`; the response carries the queue's `CompoundQueueData`.
- `TakeCompoundOutputReq`: ids are `compound_id` when non-zero, else every id of `groupID ==
  compound_group_id`. Nothing ready: `COMPOUND_NOT_FINISH`. Grants `outputVec * ready` (a
  `dropId` row instead calls `drop::roll` once with `count` = ready and the player's level).
- `PlayerCompoundMaterialBoostReq`: `CompoundBoost` row keyed by the consumed item gives
  `boostTime` seconds per item. Pays `consume_material_count`, subtracts `boostTime * count`
  from every not-yet-ready item of the target group (or every group with `is_boost_all`), never
  below `now`. Then it takes what became ready; `take_status` is `BoostAndTake`, or `BoostOnly`
  when nothing finished (agent; `BagFull` is not produced while `grant` cannot fail).
- `queue_data`: `output_count` = ready, `wait_count` = not ready, `output_time` = seconds of the
  next not-ready item, 0 when none. These follow the base field names, although AstaPS sends the
  two counts swapped relative to them; the cooking pot in-game check settles which the client
  reads.

### Forging (`forge.rs`)

```rust
pub fn max_queues(updates: &[ForgeUpdateRow], player_level: u32) -> u32;
pub fn finished(queue: &ForgeQueue, now: UnixMillis) -> u32;
pub fn queue_data(id: ForgeQueueId, queue: &ForgeQueue, now: UnixMillis) -> ForgeQueueData;
pub fn check_start(world: &World, player: Entity, req: &ForgeStartReq)
    -> Result<ForgePlan, Retcode>;
pub fn start(world: &mut World, player: Entity, plan: ForgePlan) -> ForgeQueueId;
pub fn take_output(world: &mut World, player: Entity, id: ForgeQueueId)
    -> Result<ForgeTake, Retcode>;
pub fn stop(world: &mut World, player: Entity, id: ForgeQueueId) -> Result<ForgeTake, Retcode>;
pub fn take_all(world: &mut World, player: Entity) -> Result<ForgeTake, Retcode>;

pub struct ForgeTake { pub output: GrantReport, pub extra: GrantReport, pub returned: GrantReport }
```

- `max_queues`: the `forgeQueueNum` of the highest `ForgeUpdate` row whose `playerLevel` the
  player reached; 1 below the first row.
- `check_start`, in the official `startForge` order: open state `open::FORGE`
  (`OPEN_STATE_NOT_OPEN`); row exists (`NOT_FOUND_CONFIG`); `playerLevel` reached
  (`PLAYER_LEVEL_LESS_THAN`); unlocked (`FORGE_IS_LOCKED`); `WorldLevel` in
  `effectiveWorldLevels` (`FORGE_WORLD_LEVEL_NOT_MATCH`); queues below `max_queues`
  (`FORGE_QUEUE_FULL`); `forge_count` within `queueNum` (`FORGE_QUEUE_CAPACITY`); forge points
  (`FORGE_POINT_NOT_ENOUGH`, above); `check_cost(materialItems * count + 202 (mora) * scoinCost *
  count)`.
- `start`: pays the items with `ActionReason::FORGE_COST` and the forge points; `single = round((1 -
  reduce) * forgeTime)` seconds, where `reduce` is the largest `ForgeReduceTime` effect of the
  chosen avatar; queue id is `last_queue_id + 1`; reschedules the timer; reports
  `WatcherTriggerType::DoForge` on take, not on start (official order).
- `finished = min(count, (now - start) / single)`. `take_output` grants `(finished - taken) *
  resultItemCount` of `resultItemId`, or, when the row has no result item, one `drop::roll` of
  `mainRandomDropId` with `count` = the items taken and the player's level (official
  `DropUtils::dropItems`, which queues the drop that many times); `ForgeAddExtraProb` rolls one
  extra output per item. A queue with every item taken is removed. Nothing to take:
  `FORGE_QUEUE_EMPTY`; unknown id: `FORGE_QUEUE_NOT_FOUND`.
- `stop`: takes what is finished first, then refunds `materialItems` and mora for the unfinished
  items with `ActionReason::FORGE_RETURN`, returns their forge points (above), and removes the
  queue.
- `take_all(world, player) -> Result<ForgeTake, Retcode>` for the 7.2 take-all request: runs
  `take_output` on every queue with `finished > taken`, in queue id order, and merges the grants
  into one `ForgeTake`. A queue with nothing finished is skipped and keeps running; a fully taken
  queue is removed. With nothing to take anywhere it answers `SUCC` with empty lists (AstaPS's
  handler; post-3.4, no official source), confirmed by an in-game check.
- Timer: one `Clock::Wall` timer per player at the earliest next item finish; when it fires, it
  sends `ForgeQueueDataNotify` for the queues that changed and schedules the next. Rebuilt from
  saved start times on `PlayerPhase::Spawned` (020 timers are not saved).

### Combine and conversion (`combine.rs`)

```rust
pub fn check_combine(world: &World, player: Entity, req: &CombineReq)
    -> Result<CombinePlan, Retcode>;
pub fn combine(world: &mut World, player: Entity, plan: CombinePlan) -> CombineRsp;
```

- `check_combine`: open state `open::COMBINE`; row (`FAIL`); unlocked or `isDefaultShow`
  (`COMBINE_IS_LOCKED`); `playerLevel`; `combine_count` 1..=9999 (`COMBINE_COUNT_TOO_LARGE`, agent
  cap); cost `materialItems * count` plus mora (`ITEM_COMBINE_COUNT_NOT_ENOUGH`).
- `combine`: result `resultItemId * resultItemCount * count`; a row with `dropId` calls `drop::roll`
  once with `count` = the combine count and the player's level (official `DropUtils::dropItems`);
  life effects of the avatar in `avatar_guid`: `CombineMultiplyOutput` (probability, multiplier) per
  count into `total_extra_item_list`, `CombineReturnMaterial` and `CombineReturnCityMaterial` refund
  materials into `total_return_item_list`. Grants with `ActionReason::COMBINE`, or
  `ActionReason::CONVERT` for `RECIPE_TYPE_CONVERT` rows; reports `WatcherTriggerType::DoCombine`.
- Conversion is the same request on convert rows. `ConvertAdditional` limits (daily caps keyed by a
  `LimitConstValue` name) are blocked: two of its four fields are obfuscated (see Data).

### Life effects (`life.rs`)

```rust
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LifeEffect {
    CookCanNotCook { food_type: u32 },
    CookWidenJudgeArea { ratio: f32 },
    CookAddBonusProb { percent: f32 },
    CookExtraProficiency { amount: u32 },
    CookPerfectMultiOutput { extra: u32 },
    CookProbMultiOutput { probability: f32 },
    ForgeReduceTime { ratio: f32 },
    ForgeAddExtraProb { probability: f32 },
    ForgeReturnMaterial { probability: f32 },
    CombineMultiplyOutput { probability: f32, multiplier: u32 },
    CombineReturnMaterial { probability: f32 },
}

pub fn effects_of(pack: &ResourcePack, skills: impl Iterator<Item = ProudSkillId>)
    -> Vec<LifeEffect>;
```

Built from `ProudSkillExcelConfigData` rows with a `lifeEffectType` and their `paramList` and
`lifeEffectParams` (51 rows in 7.2). Types not listed here (expedition, fishing, hit tree, food
use) belong to other features and are skipped. Each variant's parameter positions are read from
the official `LifeEffect*` parsers and pinned by one golden row test each.

### Unlocks (`unlock.rs`)

- `PlayerPhase::FirstLogin` and every `Spawned`: add rows marked `isDefaultUnlocked` (cook,
  compound) that are missing, so a new pack's default recipe appears without a migration.
- `ItemUsed`: the material's `itemUse` op `ITEM_USE_UNLOCK_COOK_RECIPE`, `ITEM_USE_UNLOCK_FORGE`
  or `ITEM_USE_UNLOCK_COMBINE` with param 0 as the id. An already unlocked id is logged at
  `debug!` and does nothing (the item is already consumed; the official server does the same).
- Notifies: `CookRecipeDataNotify`, `ForgeFormulaDataNotify { is_locked: false }`,
  `CombineFormulaDataNotify { is_locked: false }`, `CompoundUnlockNotify`.
- Quest-gated forge and combine locks (`lockForgeByQuest`) are not built: the 7.2 tables carry no
  named quest field (Data).

### Errors

Handlers return a retcode, so the only error type is for load:

```rust
#[derive(Debug, thiserror::Error)]
pub enum CraftError {
    #[error("forge queue {0} saved with zero item time")]
    ZeroForgeTime(u32),
}
```

It maps into `PartError::Invalid` in `load`; a zero time would divide by zero in `finished`.

## Persistence

Three tags, scope `Player`, each schema 1, payloads in `proto/save.proto`:

```proto
message CookCompBin {
  uint32 grade = 1;
  map<uint32, uint32> recipe_proficiency = 2;    // recipe id -> proficiency
  repeated uint32 unlocked_compounds = 3;
  map<uint32, CompoundQueueBin> compound_queues = 4;
}
message CompoundQueueBin { repeated uint64 output_ms = 1; }
message ForgeCompBin {
  uint32 last_queue_id = 1;
  map<uint32, ForgeQueueBin> queues = 2;
  repeated uint32 unlocked_forges = 3;
  fixed64 last_point_refresh_ms = 4;
}
message ForgeQueueBin {
  uint32 forge_id = 1; uint32 avatar_id = 2; uint32 count = 3; uint32 taken = 4;
  uint64 start_ms = 5; uint32 single_secs = 6; repeated uint32 proud_skills = 7;
}
message CombineCompBin { repeated uint32 unlocked_combines = 1; }
```

| Tag | Component | Official counterpart |
|---|---|---|
| `feature-craft/cook` | `Cooking`, `CompoundQueues` | `PlayerCookCompBin` (10) |
| `feature-craft/forge` | `ForgeQueues` | `PlayerForgeCompBin` (18) |
| `feature-craft/combine` | `UnlockedCombines` | `PlayerCombineCompBin` (37) |

Compounds share the cook tag, as officially (agent). The forge point balance, which the official
bin keeps as `forge_point`, is saved by 054 as the `ForgePoint` prop; this tag keeps only the
refill time (the official `last_refresh_time`).

## Events and intents

- Consumed: `r.on_event::<PlayerEvent>` matching `PlayerEventKind::ItemUsed` (unlocks, emitted
  by 055), `PlayerEventKind::OpenStateChanged` (sends the data notify when a craft opens and
  refills forge points when the forge opens, emitted by 054) and `PlayerEventKind::DailyRefresh`
  (forge point refill, 054), subscribed directly (same side).
- The ability cook request, when it reaches the server inside an ability invoke, arrives as a seam
  event from 045 (mechanism 1, routed by 032) and calls `cook::ability_cook`.
- Published: none. Leaves cannot subscribe to another leaf, so achievements (067) and activities
  (062) see crafting only through the watcher reports below.
- Watcher reports (`player_watcher::report`): `Cook`, `SkilledAtRecipe`, `DoForge`, `DoCombine`,
  `UnlockForge`. Quest trigger: `player_quest::trigger(QuestTrigger::RecipeUnlocked
  { recipe_id })` when a cook recipe unlocks.
- No intents and no world events: crafting needs no scene.

## Packets

All handled with `on_request` in this crate; each response follows the item notifies its pay and
grant cause (020), so the client sees `StoreItemChangeNotify`, `ItemAddHintNotify`, then the
response.

| Request | Response | Notes |
|---|---|---|
| `PlayerCookReq` | `PlayerCookRsp` | `recipe_data` carries the new proficiency |
| `PlayerCookArgsReq` | `PlayerCookArgsRsp` | `qte_range_ratio` |
| `PlayerRandomCookReq` | `PlayerRandomCookRsp` | always success, no effect |
| `GetCompoundDataReq` | `GetCompoundDataRsp` | |
| `PlayerCompoundMaterialReq` | `PlayerCompoundMaterialRsp` | |
| `TakeCompoundOutputReq` | `TakeCompoundOutputRsp` | |
| `PlayerCompoundMaterialBoostReq` | `PlayerCompoundMaterialBoostRsp` | |
| `ForgeGetQueueDataReq` | `ForgeGetQueueDataRsp` | `max_queue_num` |
| `ForgeStartReq` | `ForgeStartRsp` | `ForgeQueueDataNotify` before the Rsp |
| `ForgeQueueManipulateReq` | `ForgeQueueManipulateRsp` | `removed_forge_queue_list` in a notify |
| `CombineReq` | `CombineRsp` | |
| `TakeAllForgeOutputReq` | `TakeAllForgeOutputRsp` | 7.2-only; `ForgeQueueDataNotify` before the Rsp |
| ability cook request (recovered) | recovered | Escoffier's dish; message recovered from the 7.2 client |

Sent on login (031 data burst): `CookDataNotify`, then `CompoundDataNotify` at rank 1300,
`ForgeDataNotify` at rank 2100, `CombineDataNotify` at rank 4300, each registered with
`Registrar::login_notify`. Unlock notifies are listed above. Forge point changes go out as 054's
`PlayerPropNotify` for `ForgePoint`, after the item notifies and before the response.

The take-all forge request is 7.2-only, so it enters base with M4, when this plan is built (009's
"Base gaps" rule): under the AstaPS names `TakeAllForgeOutputReq` (no fields) and
`TakeAllForgeOutputRsp` (`output_item_list`, `extra_output_item_list`, `return_item_list` of
`ItemHint`, `retcode`, and one repeated `int32` AstaPS leaves unnamed and empty, here empty too),
recorded in 008's `names.toml` as Open Shen names with the obfuscated 7.2 names, structural field
numbers in 7.2 field order, `(open_shen.command) = N` with the next stable command id after the
highest in `base/proto/schema.lock`, `(open_shen.entity_id) = true` on any entity id field (none
expected: the messages carry only items), and the base lock blessed in the same commit (008).
Older versions lack it (`NotInVersion`). The response carries `take_all`'s output, extra output
and returned items.

## Data

New `Area::Craft` in 017 with these rows (all excel, all present in the 7.2 data):

| Table | Key | Fields used |
|---|---|---|
| `CookRecipeExcelConfigData` | `id` | `foodType`, `inputVec`, `maxProficiency`, `qteParam`, `qteQualityWeightVec`, `qualityOutputVec`, `isDefaultUnlocked` |
| `CookBonusExcelConfigData` | `(avatarId, recipeId)` | `bonusType`, `paramVec`, `complexParamVec` |
| `CompoundExcelConfigData` | `id` | `groupID`, `costTime`, `queueSize`, `inputVec`, `outputVec`, `dropId`, `isDefaultUnlocked` |
| `CompoundBoostExcelConfigData` | `id` (item) | `boostTime` |
| `ForgeExcelConfigData` | `id` | `forgeTime`, `queueNum`, `materialItems`, `scoinCost`, `resultItemId`, `resultItemCount`, `mainRandomDropId`, `playerLevel`, `effectiveWorldLevels`, `forgePoint` |
| `ForgeUpdateExcelConfigData` | `playerLevel` | `forgeQueueNum` |
| `CombineExcelConfigData` | `combineId` | `recipeType`, `combineType`, `materialItems`, `scoinCost`, `resultItemId`, `resultItemCount`, `dropId`, `playerLevel`, `isDefaultShow` |
| `ProudSkillExcelConfigData` | `proudSkillId` | `lifeEffectType`, `lifeEffectParams`, `paramList` |
| `MaterialExcelConfigData` | `id` | `itemUse` (owned by 055, read here) |
| `ConstValueExcelConfigData` | `name` | `CONST_VALUE_FORGE_POINT_DAY_LIMIT` (400000 in 7.2) |

Not read here: `ReliquaryDecomposeExcelConfigData`, whose 40 rows hold only `id`,
`maxReliquaryNum`, `needReliquaryCount`, `needReliquaryRankLevel`, `rewardPreviewId` and
`effectDescTextMapHash`; the strongbox output set is not in the 7.2 data and needs a `Server/`
overlay table, so the strongbox is blocked (055 owns it).

Blocked or partial: `ConvertAdditionalExcelConfigData` (limit fields obfuscated, needs 018's name
map); quest-gated forge and combine unlocks (no named field); `ForgeRandom` is unused in 7.2 rows
that matter. `forgeTime` and `costTime` are read as seconds (Grasscutter's and AstaPS's reading),
confirmed by an in-game check.

## Tests

Unit tests, next to the code:

- `cook.rs`: `a_zero_quality_or_a_count_above_one_is_auto_mode`,
  `an_ability_cook_with_no_recovered_rule_answers_fail`,
  `auto_cooking_below_max_proficiency_is_refused`,
  `only_a_manual_perfect_cook_raises_proficiency`, `proficiency_never_exceeds_the_recipe_max`,
  `reaching_max_proficiency_reports_skilled_at_recipe_once`,
  `auto_qualities_follow_the_weight_vector`, `a_locked_recipe_is_refused_before_any_payment`,
  `a_specialty_replaces_dishes_of_every_quality_at_that_qualitys_percent`,
  `add_bonus_prob_raises_the_specialty_percent_by_the_largest_effect`,
  `an_avatar_that_cannot_cook_a_food_type_is_refused`.
- `compound.rs`: `queued_items_finish_one_after_another`,
  `enqueueing_past_the_queue_size_is_refused`, `taking_by_group_collects_every_ready_compound`,
  `taking_with_nothing_ready_fails_with_not_finish`, `boosting_never_moves_an_item_before_now`,
  `queue_data_reports_zero_output_time_when_everything_is_ready`.
- `forge.rs`: `max_queues_follow_the_player_level_rows`,
  `finished_counts_whole_items_since_start`, `taking_output_twice_grants_each_item_once`,
  `stopping_refunds_only_unfinished_items`, `a_forge_outside_its_world_levels_is_refused`,
  `reduce_time_rounds_the_single_item_time_to_whole_seconds`,
  `the_timer_is_rescheduled_from_saved_start_times_on_spawn`,
  `forge_points_refill_to_the_day_limit_once_per_daily_boundary`,
  `forge_points_do_not_refill_while_the_forge_is_closed`,
  `a_forge_costing_more_points_than_the_balance_is_refused`,
  `stopping_returns_points_for_unfinished_items_capped_at_the_day_limit`,
  `take_all_collects_every_finished_item_and_keeps_unfinished_queues`,
  `take_all_with_nothing_finished_succeeds_with_empty_lists`.
- `combine.rs`: `combining_pays_materials_and_mora_times_count`,
  `a_convert_row_grants_with_the_convert_reason`.
- `open.rs`: `open_state_ids_match_the_7_2_open_state_rows`.
- `life.rs`: one golden per variant from a 7.2 row, for example
  `combine_multiply_output_reads_probability_and_multiplier_from_row_22301`.
- `persist.rs`: `cook_state_round_trips_through_its_comp_bin`,
  `a_forge_queue_with_zero_time_fails_to_load`.

In-game checks, recorded on each file in the crate's `INDEX.md`:

- [ ] **In-game:** cook an unlocked dish manually and hit the perfect zone; the dish arrives, the
  proficiency bar rises by one, and the ingredients drop by the recipe amounts.
- [ ] **In-game:** on a recipe at full proficiency, auto-cook five; five dishes arrive with no
  minigame. On a recipe below full, the auto option is refused.
- [ ] **In-game:** cook a character's specialty recipe with that character selected; at least one
  specialty dish appears over a few perfect cooks.
- [ ] **In-game:** start processing two meat at the cooking pot, wait for the timer, collect; the
  processed items arrive and the queue empties. While one item waits and one is ready, the pot
  shows one ready and one waiting, not the reverse (base field order of `CompoundQueueData`).
- [ ] **In-game:** start forging enhancement ores at the blacksmith, log out, wait past the shown
  time, log in; the queue shows finished and claiming grants the ores.
- [ ] **In-game:** cancel a forge before it finishes; materials and mora come back.
- [ ] **In-game:** start two forges, wait until both have finished items, use the claim-all
  button; every finished item arrives in one response and unfinished items keep forging.
- [ ] **In-game:** with a fresh account past the forge open state, forge on a row with a
  `forgePoint` cost; the forge point balance drops by the cost and is full again after the next
  daily reset.
- [ ] **In-game:** hold Escoffier's elemental skill until its cook progress fills; the dish the
  recovered rule picks arrives and the matching light effect plays.
- [ ] **In-game:** combine a material and convert one at the crafting bench; both results arrive
  and the costs are taken.
- [ ] **In-game:** use a recipe item from the bag; the recipe appears in the cooking menu at once.

## References

- hk4e-sources: `gameserver/src/player/cook/player_cook_comp.cpp` (`onPlayerCookReq`: auto rule,
  retcode order, proficiency only on quality 3, `randAutoCookQualityMap`, `bonusReplaceOutput`
  and `modifyBonusPercentProudSkill`: per-quality binomial replacement, `addRecipeProficiency`),
  `gameserver/src/player/forge/player_forge_comp.cpp` (`startForge` check order and time
  reduction, `getMaxForgeQueueNum`, `calcForgeQueueReturnItems`, `onTimer`; forge points in
  `tryRefreshForgePoint`, `doRefreshForgePoint`, `tryConsumeForgePoint`, `tryReturnForgePoint`,
  `notifyCurForgePoint`, `onLogin`, `onDailyRefresh`, `onOpenStateChange`),
  `gameserver/src/player/combine/player_combine_comp.cpp` (`onCombineReq`,
  unlock by quest and formula), `hk4e_proto` `bin.server`
  `PlayerCookCompBin`, `PlayerForgeCompBin`, `PlayerCombineCompBin`.
- Grasscutter: `src/main/java/emu/grasscutter/game/managers/cooking/CookingManager.java`,
  `game/managers/cooking/CookingCompoundManager.java`, `game/managers/forging/ForgingManager.java`,
  `game/combine/CombineManger.java`.
- AstaPS: `src/main/java/emu/grasscutter/game/managers/forging/ForgingManager.java` (take-all),
  `game/managers/cooking/ActiveCookCompoundData.java`, `game/combine/CombineManger.java`,
  `server/packet/recv/HandlerTakeAllForgeOutputReq.java`.
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_player.proto` (cook, compound),
  `cmd_item.proto` (forge, combine), `retcode.proto`.
- animegamedata2: `ExcelBinOutput/CookRecipeExcelConfigData.json`, `CookBonus`, `Compound`,
  `CompoundBoost`, `Forge`, `ForgeUpdate`, `Combine`, `ConvertAdditional`,
  `ProudSkillExcelConfigData.json`, `ConstValueExcelConfigData.json`;
  `BinOutput/Ability/Temp/AvatarAbilities/ConfigAbility_Avatar_Escoffier.json`
  (`RequestEscoffierFood`, `EscoffierFoodListenMixin`).

## Tasks

- [x] Create the crate (Cargo.toml, `src/lib.rs` with an empty `PLUGIN`), add it to the workspace
  and `crates/INDEX.md`.
- [x] Add the `Area::Craft` rows to `open-shen-resources` with parsing tests on 7.2-shaped JSON.
- [x] `life.rs`: golden row tests, then `effects_of`.
- [x] `cook.rs`: tests with `todo!()` stubs, then `mode_of`, `check_cook`, `cook`, args handler.
- [x] `compound.rs`: tests, then queues, take, boost, handlers.
- [ ] `forge.rs`: tests (paused clock), then start, take, stop, take-all, forge points, timer and
  `Spawned` reschedule.
- [ ] Add `TakeAllForgeOutputReq` and `TakeAllForgeOutputRsp` to base and `names.toml` (009's
  "Base gaps" hand edit, 008) with the next stable command id each and a blessed base lock, then
  handle them.
- [ ] Recover from the 7.2 client what `RequestEscoffierFood` sends, how the dish is chosen and
  what it costs; record how it was obtained, then implement `ability_cook` and its handler. Report
  what cannot be recovered.
- [ ] Read the target rule of `LifeEffectCookAddBonusProb` in `modifyBonusPercentProudSkill` and
  pin it with a golden row test.
- [x] `combine.rs`: tests, then combine and convert.
- [ ] `unlock.rs`: default and item-use unlocks with their notifies.
- [x] `persist.rs` and `proto/save.proto`: round-trip tests, then the three entries.
- [x] Login notifies through `login_notify` at ranks 1300, 2100, 4300; record the in-game items in
  `INDEX.md`.
- [ ] Add the retcodes used here to 003's `retcodes!` list (report to 003's owner).
- [ ] Full gate from `rust.md`.

## Open questions

None.

## Progress

- [11-19-2026] (04:32:47) Built `crates/open-shen-feature-craft` (cook, compound, forge, combine,
  life effects, three save parts, login notifies) and `Area::Craft`, registered in
  `stock_plugins` behind the game's `feature-craft` Cargo feature. Deviations from the design, all
  to follow hk4e-sources: a zero `cook_count` cooks one; cooking checks no open state; default
  recipes, compounds, forges and combines count as unlocked without being stored; the args ratio
  starts at 0; `max_queues` is 0 below the first `ForgeUpdate` row; a forge needs a held avatar
  (`FAIL` otherwise) and a material output past its stack limit is `FORGE_OUTPUT_STACK_LIMIT`;
  compound times and forge times are stored as whole unix seconds; `CraftError` is a
  `PartError::Invalid`. Forge points are checked with the items and paid with them, where
  official pays them first (agent). Not built: take-all forge output (its 7.2 request id is not
  recovered), `PlayerRandomCookReq` (no base command), `ability_cook` beyond a logged `FAIL`,
  item-use unlocks (no `ItemUsed` event yet), watcher reports and the `RecipeUnlocked` quest
  trigger (061 and the quest trigger are not on main), `MarkNewNotify` on level up, and the 003
  `retcodes!` additions. The v72 cmd ids of `PlayerCookArgsReq`, `PlayerRandomCookReq`,
  `GetCompoundDataReq`, `TakeCompoundOutputReq`, `PlayerCompoundMaterialBoostReq`,
  `ForgeStartReq` and `ForgeGetQueueDataReq` and the missing v72 fields of `ForgeQueueData`,
  `CompoundQueueData`, `ForgeQueueManipulateRsp`, `CombineRsp` and `PlayerCookRsp` are still to
  be recovered from the 7.2 client. All in-game checks are unticked.
