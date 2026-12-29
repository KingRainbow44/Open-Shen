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
- 058, 059 player-quest, through the game seam (032), so this crate names no quest type:
  `cook::RecipeUnlocked { uid, recipe_id }` becomes `player_quest::trigger(&mut World, Entity,
  QuestTrigger::RecipeUnlocked { recipe_id })`, and `cook::is_recipe_unlocked` fills in
  `WorldReads::recipe_unlocked` (mechanism 8) for 059's recipe contents.
- 061_WATCHER: `report_with(&mut World, Entity, WatcherTriggerType, &T, matcher)`,
  `set_leaf_refresh`, `table::{Cx, id_set}`, and a `Leaf` entry per craft trigger in its
  `HANDLERS`.

## Design

### Module layout

```
crates/open-shen-feature-craft/
  Cargo.toml          deps: open-shen-ecs, open-shen-player-core, open-shen-player-watcher,
                      open-shen-resources, open-shen-types, open-shen-proto, bevy_ecs,
                      thiserror, tracing
  proto/save.proto    CookCompBin, ForgeCompBin, CombineCompBin
  src/lib.rs          PLUGIN, the burst ranks, the forge point refill events
  src/cook.rs         Cooking state, quality, proficiency, specialty, OPEN_STATE (9)
  src/compound.rs     CompoundQueues, enqueue, take, boost
  src/forge.rs        ForgeQueues, start, take, stop, timer, OPEN_STATE (37)
  src/combine.rs      UnlockedCombines, combine and convert, OPEN_STATE (30)
  src/life.rs         LifeEffect, gathered from an avatar's proud skills
  src/persist.rs      the three PersistEntry consts and their save/load functions
  src/roll.rs         binomial draws over WorldRng, item map helpers
  src/unlock.rs       recipe, forge and combine unlocks from used items
  src/watchers.rs     the craft triggers reported to player-watcher, their matchers and refreshes
  tests/pack.rs       the open state ids against the 7.2 rows
```

As built, each module's handlers sit next to its logic, so there is no `handlers.rs`. There is no
`open.rs` (each craft keeps its own `OPEN_STATE`).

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

As built, ids are plain `u32`, times are whole unix seconds (`VecDeque<u32>`, `start_secs`,
`single_secs`) and a forge queue keeps a saved `finished` count instead of frozen proud skills.

Open states are `basic::is_open(world, player, cook::OPEN_STATE)` and the like; the ids are
Grasscutter's `OpenState` numbers (cook 9, combine 30, forge 37), pinned by `tests/pack.rs`
against the 7.2 `OpenStateConfigData` rows. The compound pot checks no open state, as official
`onPlayerCompoundMaterialReq`.

### Forge points (`forge.rs`)

Built as official (`PlayerForgeComp::tryRefreshForgePoint`, `doRefreshForgePoint`,
`tryConsumeForgePoint`, `tryReturnForgePoint`, `notifyCurForgePoint`). The balance is 054's
`PlayerProp::ForgePoint` (10029), written with `basic::set_prop`, which saves it with the other
`Feature` props and queues the `PlayerPropNotify` the official `notifyCurForgePoint` sends. Seven
7.2 `Forge` rows (11001 to 11007) carry a non-zero `forgePoint`.

```rust
pub fn day_limit(pack: &ResourcePack) -> u32;          // CONST_VALUE_FORGE_POINT_DAY_LIMIT
pub fn refresh_due(last: UnixMillis, last_boundary: UnixMillis) -> bool;
pub fn try_refresh_points(world: &mut World, player: Entity);
fn return_points(world: &mut World, player: Entity, per_item: u32, unfinished: u32);
```

- Refill: only while `forge::OPEN_STATE` is open. Due when `last_point_refresh` is 0 or lies before
  054's `DailyReset.last_boundary` (the official same-day test against the region's daily reset,
  054). A refill sets the balance to `day_limit` (it does not add) and stores the wall clock's
  now. It runs on `PlayerPhase::Spawned` (the official `onLogin`), on `DailyRefresh` and on
  `OpenStateChanged` for `forge::OPEN_STATE`.
- Consume: `forgePoint * forge_count`, saturating; more than the balance is
  `FORGE_POINT_NOT_ENOUGH`. Checked in `start` after the queue and stack checks and before the
  item cost, the official position; paid in `start` right after the items, where official pays
  them first (agent).
- Return: a stop through `manipulate` gives back `forgePoint * unfinished` when the row's
  `forgePoint` is non-zero and `forge::OPEN_STATE` is open, capped at `day_limit`.

### Cooking (`cook.rs`)

```rust
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Cooking {
    pub grade: u32,                                  // client shows it; never raised in 3.4 code
    pub recipes: BTreeMap<u32, u32>,                 // unlocked recipe -> proficiency
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct CookResult {
    pub qte_quality: u32,                            // 1..=3; an auto cook answers 3
    pub count: u32,
    pub proficiency: u32,
    pub items: Vec<ItemCount>,                       // normal output, item_list
    pub extra: Vec<ItemCount>,                       // specialty and multi-output, extra_item_list
}

pub fn is_unlocked(world: &World, player: Entity, recipe: &CookRecipeRow) -> bool;
pub fn cook(world: &mut World, player: Entity, req: &PlayerCookReq)
    -> Result<CookResult, Retcode>;
pub fn qte_range_ratio(world: &World, player: Entity, req: &PlayerCookArgsReq)
    -> Result<f32, Retcode>;
pub fn roll_auto_qualities(weights: &[u32], count: u32, rng: &mut WorldRng)
    -> BTreeMap<u32, u32>;                           // quality -> dishes
```

A cook is auto after the official `is_auto_qte = qte_quality == 0 || cook_count > 1`, otherwise
manual with that quality. `cook` checks and applies in one call, in the official
`onPlayerCookReq` order, each failure returning its code:

1. Open state `cook::OPEN_STATE` (9) closed: `OPEN_STATE_NOT_OPEN`, before anything else.
2. A `cook_count` of 0 cooks one, as official.
3. The assist avatar not owned: `CAN_NOT_FIND_AVATAR`.
4. Recipe row missing: `RECIPE_NOT_EXIST`. Neither default unlocked nor in `Cooking::recipes`:
   `RECIPE_LOCKED`. A quality above 3: `FAIL` (logged as the official "max_qte_quality").
5. A `CookCanNotCook` life effect matching the recipe: `AVATAR_CAN_NOT_COOK`.
6. Auto mode and proficiency below `maxProficiency`: `RECIPE_NOT_AUTO_QTE`.
7. `check_cost` over `inputVec` times `count`: `ITEM_COUNT_NOT_ENOUGH` on failure; then
   `check_grant` over the dishes.

Then it applies:

1. Qualities: manual is one dish of its quality; auto is `roll_auto_qualities(qteQualityWeightVec)`,
   one weighted draw per dish (at most 1000), so a 0,0,100 recipe always yields perfect.
2. Per quality, output `qualityOutputVec[quality - 1]` times its count.
3. Specialty, as the official `bonusReplaceOutput`: a `CookBonus` row for `(assist avatar,
   recipe)` of type `COOK_BONUS_REPLACE` applies to every quality group, not only perfect. The
   rate is `complexParamVec[quality - 1]` percent from the table (the 3.4 vector on row 2004 is
   `10, 10, 15`; Grasscutter's 25/20/15 by rank is not used), scaled by the largest
   `CookAddBonusProb` ratio (`modifyBonusPercentProudSkill`). One binomial draw over the group's
   count gives how many items become `paramVec[0]`; those move from `items` to `extra`. A row
   whose `complexParamVec` is shorter than the quality, or whose `paramVec` is empty or names an
   unknown dish, replaces nothing and logs, as official.
4. Life effects of the assist avatar, and team-target ones of the active team:
   `CookPerfectMultiOutput` and `CookProbMultiOutput` add extra dishes. Rolls use `WorldRng`.
5. `pay(cost)`, then `grant(items ++ extra)`, both with `ActionReason::COOK`.
6. Proficiency: a perfect cook (auto cooks answer perfect) adds `1 + CookExtraProficiency`,
   capped at `maxProficiency`; a `CookBonus` row of the proficiency type adds its `paramVec[0]`.
   Each add that lifts the recipe from below its max to the max reports `SKILLED_AT_RECIPE`
   (official `addRecipeProficiency`'s `triggerSkilledAtRecipe`).
7. Reports `DO_COOK` with the answered quality (3 for an auto cook) and the dish count, as
   official's `PlayerCookEvent` at the end of `onPlayerCookReq`.

`PlayerCookArgsReq` returns `qte_range_ratio`: the largest `CookWidenJudgeArea` ratio of the
assist avatar and team-target holders (agent: max, not sum, as the official `max_widen_ratio`
local suggests), 0 without one, as official.

`PlayerRandomCookReq` is not handled. Official answers `Retcode::SUCC` with no effect, but no
client this server supports has a `PlayerRandomCookRsp` class or command id (the 6.5, 6.6, 7.0
and 7.2 dumps), so the answer could not be encoded for anyone, and the 7.2 client never sends
the request.

### Ability cooking (`cook.rs`)

```rust
pub fn ability_cook(world: &mut World, player: Entity, avatar: AvatarId)
    -> Result<Vec<ItemCount>, Retcode>;
```

The entry point for a cook that an ability starts instead of the cooking menu. Its one 7.2 user is
Escoffier's held skill: when its `Escoffier_CookFood_Progress` global value reaches 150 the ability
runs `RequestEscoffierFood`, and `EscoffierFoodListenMixin` then waits for the dish, branching on
items 108558, 108606, 108822, 108823, 108824 and 108825 (7.2
`ConfigAbility_Avatar_Escoffier.json`). No official source covers it (post-3.4), so the message
the client sends, how the dish is chosen and whether ingredients are paid are to be recovered from
the 7.2 client and marked as recovered.

The `CONST_VALUE_AVATAR_ESCOFFIER_SKILL_COOK_DROP_PARAM` row is three weights (60, 30, 10) then
their drop trees (21600016 to 21600018). One of the trees the pack has is picked by weight, rolled
once through player-core's `roll_drop` at the player's level, checked and granted under
`ACTION_REASON_TYPE_AVATAR_ESCOFFIER_SKILL_COOK` (1201). Older packs lack 21600018 (`079#escoffier-cook-drops`), so
there the other two take its share. A row missing a slot, a zero total, a pack without any of the
trees or a refused roll answers `FAIL`, logged with the power-of-two gate.

Only the player's own Escoffier in the team cooks (`ActiveTeam`), on the field or not, since her
machine stands while others fight and their hits fill it: a trial one, one outside the team or none
is refused `AVATAR_NOT_ON_SCENE` (103) and uses up no cook.

The weekly cap is 10: after that check, a cook is refused
`ESCOFFIER_SKILL_COOK_OVER_LIMIT` (14241) once the week's count reaches
`CookRules::escoffier_weekly_cap`, `[game.craft] escoffier_weekly_cook_cap` through the game preset (0
refuses every cook). A granted dish counts one in `EscoffierCooks`, saved in the `feature-craft/cook`
part (`CookCompBin` 5 and 6) beside the time the count last started again. The week is player-core's:
Monday at the `DailyRules` reset. The first login, cook or daily refresh of a new week sets the count
to 0 and the time to now, as does any other week, so a clock set back starts it again too (player-core's
weekly item limits do the same). The reply carries both values, refused or not, and
`AvatarEscoffierSkillCookDataNotify` (7.2 9613, 7.3 24915) sends them at login and to a player online
as the week turns.

```rust
pub struct CookRules { pub escoffier_weekly_cap: u32 } // 10
pub(crate) struct EscoffierCooks { pub(crate) last_refresh: UnixMillis, pub(crate) cooks: u32 }
/// The const row's (weight, tree) pairs; `None` unless all six slots parse.
fn cook_drops(constants: &ConstValues) -> Option<Vec<(u32, DropId)>>;
/// `below(total)` lands in one pair's share; `None` for a zero or overflowing total.
fn pick_drop(drops: &[(u32, DropId)], below: &mut dyn FnMut(u32) -> u32) -> Option<DropId>;
/// Starts the count again in any other week.
fn refresh_week(world: &mut World, player: Entity) -> bool;
```

Tests: `escoffier_cook_drops_read_three_weights_then_their_trees`,
`the_cook_tree_is_picked_by_its_weight`, `an_ability_cook_grants_the_picked_trees_dish`,
`an_ability_cook_rolls_among_the_trees_the_pack_has`,
`an_ability_cook_for_an_avatar_the_player_lacks_is_refused`,
`an_ability_cook_off_the_field_or_as_a_trial_takes_no_cook`,
`a_clock_set_back_to_an_earlier_week_starts_the_cooks_again`,
`a_weekly_cap_of_zero_refuses_every_ability_cook`, `ten_ability_cooks_fit_in_a_week_by_default`,
`the_weekly_cook_cap_refuses_until_the_next_week`,
`the_cook_reply_counts_the_weeks_cooks_beside_their_refresh_time`, `a_login_sends_the_weeks_cooks`,
`a_new_week_resends_an_empty_cook_count_once`, `cook_and_compound_state_round_trip`; game
`the_escoffier_weekly_cook_cap_defaults_to_ten`. The dish in the client is an in-game check
(FEA-106).

The client asks with `AvatarEscoffierSkillCookReq` (base 1781, 7.2 2787, no field), recovered from
the 7.2 client. `on_escoffier_cook` answers it with `AvatarEscoffierSkillCookRsp` (base 1777, 7.2
2713): the dish in `item_list`, or `retcode` when nothing is granted. Taken from AstaPS's 7.x
handling (`HandlerAvatarEscoffierSkillCookReq`): the request alone triggers the cook, the request
stands for Escoffier (avatar 10000112), and the reply shape. Not taken from AstaPS: its dish
weights and its weekly limit of 1000 (Open question 3), its 2.5 second cooldown after a grant, its
pot session tracking, and its error retcode 1 (this answers `ability_cook`'s refusal).
The request is the only caller: the seam does not route 045's `AbilityCookRequested`, so one
hold cannot cook twice (Open question 4).

### Compound queues (`compound.rs`)

One FIFO of output times (unix seconds) per compound id; an item is ready when its time is past.

```rust
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct CompoundQueues {
    pub unlocked: BTreeSet<u32>,
    pub queues: BTreeMap<u32, VecDeque<u32>>,
}

pub struct Boosted {
    pub status: CompoundBoostTakeStatusType,
    pub taken: Vec<ItemCount>,
    pub queues: Vec<CompoundQueueData>,
}

pub struct CompoundTakeAll {
    pub taken: Vec<ItemCount>,
    pub failed: Vec<Retcode>,
}

pub fn is_unlocked(world: &World, player: Entity, row: &CompoundRow) -> bool;
pub fn ready(queue: &VecDeque<u32>, now: u32) -> u32;
pub fn queue_data(compound_id: u32, queue: &VecDeque<u32>, now: u32) -> CompoundQueueData;
pub fn enqueue(world: &mut World, player: Entity, req: &PlayerCompoundMaterialReq)
    -> Result<CompoundQueueData, Retcode>;
pub fn take(world: &mut World, player: Entity, group_id: u32, compound_id: u32)
    -> Result<Vec<ItemCount>, Retcode>;
pub fn take_all(world: &mut World, player: Entity) -> Result<CompoundTakeAll, Retcode>;
pub fn boost(world: &mut World, player: Entity, req: &PlayerCompoundMaterialBoostReq)
    -> Result<Boosted, Retcode>;
```

- `enqueue` (`PlayerCompoundMaterialReq`): a zero count or missing row `FAIL`; locked id
  `RECIPE_LOCKED`; `check_cost(inputVec * count)` (`ITEM_COUNT_NOT_ENOUGH`) and the output grant
  check; more busy queues than `CONST_VALUE_COMPOUND_QUEUE_MAX_COUNT` `COMPOUND_BUSY_QUEUE`;
  `len + count > queueSize` `COMPOUND_QUEUE_FULL`. Then it pays with `ActionReason::COMPOUND`;
  each new item's time is `max(last item time, now) + costTime` seconds, so items process one at
  a time. The response carries the queue's `CompoundQueueData`. A successful request reports
  `DO_COMPOUND` once, whatever its count (official `PlayerCompoundEvent`).
- `take` (`TakeCompoundOutputReq`): every id of `groupID == compound_group_id` when that is
  non-zero (an unknown group `NOT_FOUND_CONFIG`), else `compound_id`, as official
  `internalTakeCompoundOutput`. Nothing ready: `COMPOUND_NOT_FINISH`. Grants `outputVec * ready`
  (a `COMPOUND_RANDOM_COOK` row instead calls `drop::roll` once with `count` = ready and the
  player's level).
- `take_all` (`TakeCompoundOutputReq.is_claim_all`, 7.2 only), shaped like the forge `take_all`:
  `take(0, id)` on each compound with a ready item, in id order, so unfinished items stay queued
  and a random row is always the lone id official rolls. Each refused take (a full bag, a queued
  id whose row left the pack) adds its retcode to `CompoundTakeAll::failed`, sent as
  `TakeCompoundOutputRsp.retcode_list`, and the rest are still taken; the response retcode stays
  0. Only nothing ready at all is `COMPOUND_NOT_FINISH`. The flag wins over the group and compound
  ids, which the 7.2 client leaves 0. Official 3.4 has no claim-all, so the loop, the per-compound
  retcodes and `item_list` merged by item id are agent picks.
- `boost` (`PlayerCompoundMaterialBoostReq`): needs the `CONST_VALUE_COMPOUND_BOOST_ITEM_ID` key
  item (`COMPOUND_BOOST_ITEM_NOT_EXIST`); the `CompoundBoost` row keyed by the consumed item gives
  `boostTime` seconds per item. Pays `consume_material_count`, subtracts `boostTime * count`
  from every not-yet-ready item of the target group (or every group with `is_boost_all`), never
  below `now`. Then it takes what became ready; `take_status` is `BoostAndTake`, `BagFull` when
  the take is refused with `ITEM_EXCEED_LIMIT`, or `BoostOnly` otherwise.
- A `COMPOUND_RANDOM_COOK` row checks every item its drop can give with the loose bag check
  (official `checkFrontLooseGrantDropItems`) on enqueue and again on take, before paying or
  draining the queue; a drop id with no row is `NOT_FOUND_CONFIG`.
- `queue_data`: `output_count` = ready, `wait_count` = not ready, `output_time` = the unix
  seconds of the next not-ready item, 0 when none. The 7.2 client settles the count order AstaPS
  swaps: it multiplies `wait_count` (field 9) by the per-item time on top of `output_time` (10)
  for the time every item is done, so `wait_count` is the not-ready count, as built.

### Forging (`forge.rs`)

```rust
#[derive(Component, Clone, Debug, Default)]
pub struct ForgeQueues {
    pub unlocked: BTreeSet<u32>,
    pub queues: BTreeMap<u32, ForgeQueue>,           // queue id -> queue
    pub last_point_refresh: UnixMillis,              // 0 until the first forge point refill
    pub timer: Option<TimerId>,                      // runtime only, not saved
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForgeQueue {
    pub forge_id: u32,
    pub avatar_id: AvatarId,
    pub count: u32,
    pub finished: u32,                               // moved only by `sync`, saved
    pub taken: u32,
    pub start_secs: u32,
    pub single_secs: u32,                            // item time after life effects
}

pub struct ForgeTake { pub output: Vec<ItemCount>, pub extra: Vec<ItemCount>,
    pub returned: Vec<ItemCount> }
pub struct ForgeTakeAll { pub take: ForgeTake, pub failed: Vec<Retcode> }

pub fn max_queues(updates: &Table<ForgeUpdateRow>, player_level: u32) -> u32;
pub fn queue_data(queue_id: u32, queue: &ForgeQueue) -> ForgeQueueData;
pub fn is_unlocked(world: &World, player: Entity, row: &ForgeRow) -> bool;
pub fn start(world: &mut World, player: Entity, req: &ForgeStartReq) -> Result<u32, Retcode>;
pub fn manipulate(world: &mut World, player: Entity, queue_id: u32, stop: bool)
    -> Result<ForgeTake, Retcode>;
pub fn take_all(world: &mut World, player: Entity) -> ForgeTakeAll;
pub fn sync(world: &mut World, player: Entity);
```

- `max_queues`: the `forgeQueueNum` of the highest `ForgeUpdate` row whose `playerLevel` the
  player reached; 0 below the first row, as official `getMaxForgeQueueNum`.
- `start` checks in the official `startForge` order: open state `forge::OPEN_STATE`
  (`OPEN_STATE_NOT_OPEN`); the chosen avatar held and a non-zero `forge_count` (`FAIL`); row
  exists (`NOT_FOUND_CONFIG`); `playerLevel` reached (`PLAYER_LEVEL_LESS_THAN`); unlocked or
  default shown (`FORGE_IS_LOCKED`); `WorldLevel` in `effectiveWorldLevels`
  (`FORGE_WORLD_LEVEL_NOT_MATCH`); queues below `max_queues` (`FORGE_QUEUE_FULL`); `forge_count`
  within `queueNum` (`FORGE_QUEUE_CAPACITY`); a material output that would pass its stack limit
  counting live queues (`FORGE_OUTPUT_STACK_LIMIT`); forge points (`FORGE_POINT_NOT_ENOUGH`,
  above); `check_cost(materialItems * count + 202 (mora) * scoinCost * count)`.
- `start` then pays the items with `ActionReason::FORGE_COST` and the forge points; `single =
  round((1 - reduce) * forgeTime)` seconds, at least 1, where `reduce` is the largest
  `ForgeReduceTime` effect of the chosen avatar whose forge types list the row's type (an empty
  list matches none, as official `startForge`; the empty-matches-all rule of
  `foreachProudForgeConfig` covers only `ForgeAddExtraProb` and `ForgeReturnMaterial`, not
  built); the queue id is one past the highest live id, 1 with none (official
  `genNewForgeQueueId`), and no id past `u32::MAX` is `FAIL` before payment; nothing about ids
  is saved. It answers the new queue id and sends `ForgeQueueDataNotify` before the response.
- `sync` (official `tryUpdateForgeQueues`): `finished = min(count, (now - start) / single)` per
  queue; the changed queues go out in `ForgeQueueDataNotify`, and one `Clock::Wall` timer per
  player is re-armed at the earliest next item finish. It runs on every start, claim and timer
  fire, and on `PlayerPhase::Spawned`, which rebuilds the timer from saved start times (020
  timers are not saved). A queue whose next item is due more than one item time from now can only
  come from 034's admin clock set back since its start; `sync` moves its start so the finished
  items stay finished and the next one is due one item time from now (agent).
- `manipulate` (`ForgeQueueManipulateReq`, official `manipulateForge`): unknown id
  `FORGE_QUEUE_NOT_FOUND`. It grants `(finished - taken) * resultItemCount` of `resultItemId`,
  plus, when the row has `mainRandomDropId`, one `drop::roll` with `count` = the items taken and
  the player's level (official `DropUtils::dropItems`, which queues the drop that many times). A
  stop also refunds `materialItems` and mora for the unfinished items with
  `ActionReason::FORGE_RETURN`, returns their forge points (above), and removes the queue; a
  queue with every item taken is removed too. Nothing to take or return: `FORGE_QUEUE_EMPTY`.
  The points go back before the grant checks, as official `calcForgeQueueReturnItems`: a stop
  refused with `ITEM_EXCEED_LIMIT` keeps the queue with its points already returned (capped at
  the day limit). Kept on purpose for official parity. `extra` stays empty: `ForgeAddExtraProb`
  is not built. A claim that took items (a stop with none finished takes none) reports
  `DO_FORGE` and `FORGE_WEAPON` with the items taken and the rank of each weapon in `output`, as
  official's `PlayerForgeEvent`; `take_all` reports once per queue it claims.
- `take_all` for the take-all request (`TakeAllForgeOutputReq`): runs the claim of `manipulate`
  on every queue with `finished > taken`, in queue id order, and merges the grants into one
  `ForgeTake`. A queue with nothing finished is skipped and keeps running; a fully taken queue is
  removed. A queue whose claim fails keeps its items and adds its retcode to
  `ForgeTakeAll::failed`, sent as `retcode_list`, which the 7.2 client shows one message each
  for. With nothing to take anywhere it answers `SUCC` with empty lists (AstaPS's handler;
  post-3.4, no official source), confirmed by an in-game check.

### Combine and conversion (`combine.rs`)

```rust
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct UnlockedCombines(pub BTreeSet<u32>);

pub struct Combined {
    pub cost: Vec<ItemCount>,                        // one combine's materials, cost_item_list
    pub result: Vec<ItemCount>,                      // one combine's result, result_item_list
    pub random: Vec<ItemCount>,                      // total_random_item_list
    pub returned: Vec<ItemCount>,                    // total_return_item_list
    pub extra: Vec<ItemCount>,                       // total_extra_item_list
}

pub fn is_unlocked(world: &World, player: Entity, row: &CombineRow) -> bool;
pub fn combine(world: &mut World, player: Entity, req: &CombineReq) -> Result<Combined, Retcode>;
pub fn return_share(cost: &BTreeMap<ItemId, u32>, batch: u32, ratio: f32, rng: &mut WorldRng)
    -> Option<BTreeMap<ItemId, u32>>;
```

- `combine` checks in the official `onCombineReq` order: open state `combine::OPEN_STATE`
  (`OPEN_STATE_NOT_OPEN`); a zero count (`FAIL`); the avatar in `avatar_guid`
  (`CAN_NOT_FIND_AVATAR`); row (`NOT_FOUND_CONFIG`); `playerLevel` (`PLAYER_LEVEL_LESS_THAN`);
  unlocked or `isDefaultShow` (`COMBINE_IS_LOCKED`). There is no count cap, as official: the
  talent rolls come before the cost check, and `roll::binomial` draws exactly up to 2^20 trials
  (above the largest 7.2 stack limit, 1,000,000) and from a normal approximation past that, so a
  huge `combine_count` is refused promptly.
- Then: result `resultItemId * resultItemCount * count`, none for a row without a
  `resultItemId` (the 7.2 drop-only converts 51001 to 51005 and 51011); a row with `dropId`
  calls `drop::roll` once with `count` = the combine count and the player's level (official
  `DropUtils::dropItems`); life effects of the chosen avatar matching the row's combine type:
  `CombineMultiplyOutput` (one binomial draw over the count) into `extra`,
  `CombineReturnMaterial` (`return_share` of the materials) into `returned`, which is taken off
  the cost. `check_cost` over the materials less the returned share plus mora, then the grant
  check; grants with `ActionReason::COMBINE`, or `ActionReason::CONVERT` for
  `RECIPE_TYPE_CONVERT` rows. A combine or convert that granted reports `DO_COMBINE` and
  `COMBINE_ITEM` with its count and the row's `combineType` (official `PlayerCombineEvent`).
- Conversion is the same request on convert rows. `ConvertAdditional` limits (daily caps keyed by a
  `LimitConstValue` name) are blocked: two of its four fields are obfuscated (see Data).

### Life effects (`life.rs`)

```rust
pub enum EffectTarget { None, Solo, Team }             // official EffectTargetType
pub struct CookFilter { pub foods: Vec<CookFoodType>, pub methods: Vec<CookMethodType> }

pub enum LifeEffect {
    CookExtraProficiency { amount: u32, filter: CookFilter, target: EffectTarget },
    CookWidenJudgeArea { ratio: f32, filter: CookFilter, target: EffectTarget },
    CookAddBonusProb { ratio: f32, filter: CookFilter, target: EffectTarget },
    CookPerfectMultiOutput { probability: f32, filter: CookFilter, extra_ratio: f32 },
    CookProbMultiOutput { probability: f32, filter: CookFilter, extra_count: u32,
        qualities: Vec<u32>, extra_quality: u32 },
    CookCanNotCook,
    ForgeReduceTime { forge_types: Vec<u32>, ratio: f32 },
    CombineReturnMaterial { probability_per_10000: u32, combine_types: Vec<u32>, ratio: f32 },
    CombineMultiplyOutput { probability_per_10000: u32, combine_types: Vec<u32>, ratio: f32 },
}

pub fn parse(row: &ProudSkillRow) -> Option<LifeEffect>;
pub fn proud_skills(world: &World, avatar: Entity) -> Vec<ProudSkillId>;
pub fn effects_of(world: &World, avatar: Entity) -> Vec<(ProudSkillId, LifeEffect)>;
```

Built from `ProudSkillExcelConfigData` rows with a `lifeEffectType` and their `paramList` and
`lifeEffectParams` (51 rows in 7.2). Types not listed here (expedition, fishing, hit tree, food
use, and the forge extra output and material return) are skipped. Each variant's parameter
positions are read from the official `LifeEffect*` parsers and pinned by one golden row test
each; an empty cook filter list matches every food type or method, as official.

### Unlocks (`unlock.rs`)

- As built, rows marked `isDefaultUnlocked` or `isDefaultShow` count as unlocked without being
  stored, as official, so nothing is added on login.
- `ItemUsed` (official `internalUseItem`): the material's `itemUse` op
  `ITEM_USE_UNLOCK_COOK_RECIPE`, `ITEM_USE_UNLOCK_FORGE` or `ITEM_USE_UNLOCK_COMBINE`
  (`ItemUseOp::UnlockCookRecipe`, `UnlockForge`, `UnlockCombine`) with param 0 as the id. The
  three ops are claimed with player-core's `claim_use_op` at world init, so `check_use` lets the
  items through. An already unlocked id is logged at `debug!` and does nothing (the item is
  already consumed; the official server does the same); an unknown id or unparsable param logs at
  `warn!`. A recipe counts as unlocked when default or stored (`isRecipeUnlocked`); a forge or
  combine only when stored (`unlockForgeByFormula`, `unlockCombineByFormula`).
- Notifies, as official: a recipe sends `CookRecipeDataNotify` at proficiency 0; a forge
  `ForgeFormulaDataNotify { is_locked: false }` then `MarkNewNotify` (`MARK_NEW_TYPE_FORGE`); a
  combine `CombineFormulaDataNotify { is_locked: false }` then `MarkNewNotify`
  (`MARK_NEW_TYPE_COMBINE`). `CompoundUnlockNotify` has no item op in 7.2 and is not sent.
- A learned recipe is official `UnlockRecipeEvent`, raised before `CookRecipeDataNotify`: it
  reports `UNLOCK_RECIPE` and `UNLOCK_SPECIFIC_RECIPE_OR`, and emits `cook::RecipeUnlocked
  { uid, recipe_id }`, which the seam turns into `QuestTrigger::RecipeUnlocked` for 059's
  `UNLOCKED_RECIPE` content (official `PlayerQuestComp::onUnlockRecipeEvent`).
- A stored forge raises official `triggerUnlockForge` after its `MarkNewNotify` (see Watcher
  reports). Player-core's `check_use` refuses an unlock item whose param 0 is not an id naming a
  row of its table with `FAIL`, before the item is paid (official `checkItemUseConfig`).
- A formula refuses a forge or combine row whose `unlock_method` is not `FORMULA`, logged at
  `warn!` before the already-unlocked check (official `unlockForgeByFormula`,
  `unlockCombineByFormula`). The pack seeds the column from official 3.4, rows newer than 3.4
  reading `FORMULA` when a 7.2 formula item names them (`079#forge-and-combine-unlock-methods`); a
  pack without the column reads `None` and keeps the unchecked unlock.
- A combine row whose seeded method is `QUEST` (3.4's rows 16003 to 16007; 16003 crafts the item
  main quest 1012's step 101211 waits on) is unlocked from its start step's accept until its end
  step finishes or fails, or its parent quest ends (official `isUnlockCombineByQuest`, param 0 the
  start step and param 1 the end step). Craft reads the steps through
  `combine::CombineQuestReads`, which the game's quest glue installs; without it the rows stay
  locked. The glue's `QuestStateChanged` handler runs `combine::on_quest_accepted` on an accept,
  sending `CombineFormulaDataNotify { is_locked: false }` and `MarkNewNotify` for each row the step
  opens (official `unlockCombineByQuest`), and `combine::on_quest_ended` on a finish, sending
  `{ is_locked: true }` for each row it closes (`lockCombineByQuest`). A failed step sends nothing,
  as official raises no finish event on a fail; the server still reads the row as locked. Its
  `ParentQuestStateChanged` handler runs `combine::on_parent_quest_ended` on a parent's finish,
  fail or cancel, sending `{ is_locked: true }` for each row whose end step is one of the parent's
  steps (official `lockCombineByParentQuest`). No 3.4 forge row unlocks by quest. The
  `SEA_LAMP_QUEST` and `ACTIVITY_COND_MEET` combine rows (limited events) stay locked.

### Watcher reports (`watchers.rs`)

Official `PlayerWatcherComp` subscribes its craft watchers to the craft comps' events; here each
success path calls `watchers.rs`, which runs player-watcher's `report_with` with the official
class's match (`player/watcher/watcher.cpp`). Each kind is a `Leaf` entry in 061's `HANDLERS`.

```rust
pub(crate) struct CookReport { pub quality: u32, pub count: u32 }
pub(crate) struct ForgeReport { pub count: u32, pub weapon_ranks: Vec<u32> }
pub(crate) struct CombineReport { pub count: u32, pub combine_type: u32 }

pub(crate) fn install_refreshes(world: &mut World);
pub(crate) fn cooked(world: &mut World, player: Entity, report: &CookReport);
pub(crate) fn skilled(world: &mut World, player: Entity);
pub(crate) fn compounded(world: &mut World, player: Entity);
pub(crate) fn forged(world: &mut World, player: Entity, report: &ForgeReport);
pub(crate) fn combined(world: &mut World, player: Entity, report: &CombineReport);
pub(crate) fn recipe_unlocked(world: &mut World, player: Entity);
pub(crate) fn forge_unlocked(world: &mut World, player: Entity);

impl Cooking {
    pub fn unlocked(&self, recipes: &Table<CookRecipeRow>) -> BTreeSet<u32>;
    pub fn maxed(&self, recipes: &Table<CookRecipeRow>) -> u32;
}
pub fn is_recipe_unlocked(world: &World, player: Entity, recipe_id: u32) -> bool;
```

| Kind (7.2 rows) | Official class | Step |
|---|---|---|
| `DO_COOK` (24) | `DoCookWatcher` | param 0 the quality (empty is 0), param 1 non-zero to count cooks below it instead of at or above it; `Add(count)` |
| `SKILLED_AT_RECIPE` (3) | `SkilledAtRecipeWatcher`, refreshable | `Max` of `Cooking::maxed`, on each recipe that reaches its max and on add |
| `UNLOCK_RECIPE` (4) | `UnlockRecipeWatcher`, refreshable | `Add(1)` per learned recipe; on add, `Max` of `Cooking::unlocked`'s size |
| `UNLOCK_SPECIFIC_RECIPE_OR` (1) | `UnlockSpecificRecipeOrWatcher`, refreshable | `Set` to how many of param 0's recipes (`;` or `,` list) are unlocked, on each learned recipe and on add |
| `UNLOCK_SPECIFIC_FORGE_OR` (0) | `UnlockSpecificForgeOrWatcher`, refreshable | `Set` to how many of param 0's forges are unlocked, on each forge a formula stores and on add |
| `DO_COMPOUND` (2) | `DoCompoundWatcher` | `Add(1)` per processing request |
| `DO_FORGE` (9) | `DoForgeWatcher` | `Add(items taken)` |
| `FORGE_WEAPON` (2) | `ForgeWeaponWatcher` | `Add(items taken)` when an output weapon has param 0's `rankLevel` |
| `DO_COMBINE` (1) | `DoCombineWatcher` | `Add(1)` per combine |
| `COMBINE_ITEM` (6) | `CombineItemCountWatcher` | `Add(count)` when param 0 is the row's `combineType` |

- The param slots are read off the 7.2 rows, since official `rewriteAndCheckWatcherParam` has no
  decompiled body: each class's param struct has the fields in that order (`DoCookWatcherParam`
  `quality, is_less`), and the rows fill them so (`DO_COOK` `["2", "1"]` on achievements 81017
  and 81018, `["1", ""]` elsewhere; `FORGE_WEAPON` `["4"]`; `COMBINE_ITEM` `["8"]`, `["7"]`,
  `["10"]`; `UNLOCK_SPECIFIC_RECIPE_OR` `["2009"]`).
- `Cooking::unlocked` is official `getRecipeDataMap`'s keys: the stored recipes and the default
  rows its `onLogin` adds. `Cooking::maxed` is official `countMaxProficiencyRecipes`: stored
  recipes at or above their row's max, a recipe with no row skipped.
- `UNLOCK_SPECIFIC_FORGE_OR` (`UnlockSpecificForgeOrWatcher`, official `triggerUnlockForge`):
  no 7.2 row has the kind, so its slot follows the param struct as the others do
  (`UnlockSpecificForgeOrWatcherParam` holds one field, `forge_id_set`, read as param 0's list).
  Its count is official `isForgeUnlocked` over the listed rows: shown by default or stored. That
  official check also counts quest unlocks, but no 3.4 forge row unlocks by quest.
- All of these rows belong to achievements (067), the battle pass (064), handbook targets (069)
  and H5 and reunion watchers (062); they move once their owner adds them.

### Errors

Handlers return a retcode. As built there is no `CraftError`: a forge queue saved with a zero item
time is refused in `load` as `PartError::Invalid`, since it would never finish.

## Persistence

Three tags, scope `Player`, each schema 1, payloads in `proto/save.proto`:

```proto
message CookCompBin {
  uint32 grade = 1;
  map<uint32, uint32> recipe_proficiency = 2;    // recipe id -> proficiency
  repeated uint32 unlocked_compounds = 3;
  map<uint32, CompoundQueueBin> compound_queues = 4;
}
message CompoundQueueBin { repeated uint32 output_secs = 1; }
message ForgeCompBin {
  reserved 1;                                    // was last_queue_id
  map<uint32, ForgeQueueBin> queues = 2;
  repeated uint32 unlocked_forges = 3;
  fixed64 last_point_refresh_ms = 4;
}
message ForgeQueueBin {
  uint32 forge_id = 1; uint32 avatar_id = 2; uint32 count = 3; uint32 taken = 4;
  uint32 start_secs = 5; uint32 single_secs = 6; uint32 finished = 7;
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
- The ability cook request, when it reaches the server inside an ability invoke, arrives as 045's
  `AbilityCookRequested`, which the seam (032) does not route; only the client's own
  `AvatarEscoffierSkillCookReq` calls `cook::ability_cook` (Packets, Open question 4).
- Published: `cook::RecipeUnlocked { uid, recipe_id }`, once per recipe learned, routed by the
  seam (032) to `player_quest::trigger(QuestTrigger::RecipeUnlocked { recipe_id })`. Leaves
  cannot subscribe to another leaf, so achievements (067) and activities (062) see crafting only
  through the watcher reports.
- Published: `cook::FoodCooked { uid, group_id, config_id, item_id }`, once per dish line of a
  successful `PlayerCookReq` whose `cooking_gadget_group_id` and `cooking_gadget_config_id` are
  both set (the pot the 7.2 client cooks at, taken from the request unchecked), extra dishes left
  out; routed by the seam (032) to `QuestTrigger::FoodCooked` for 059's `FINISH_ANY_FOOD_COOK`.
  Assumed: 3.4 has no quest pot, so the per-dish reading is ours; the content's `param_str` lists
  dishes (108880, 108881), which is what it is matched against.
- Watcher reports (`player_watcher::report_with`, Watcher reports above): `DO_COOK`,
  `SKILLED_AT_RECIPE`, `UNLOCK_RECIPE`, `UNLOCK_SPECIFIC_RECIPE_OR`, `DO_COMPOUND`, `DO_FORGE`,
  `FORGE_WEAPON`, `DO_COMBINE`, `COMBINE_ITEM`.
- No intents and no world events: crafting needs no scene.

## Packets

All handled with `on_request` in this crate; each response follows the item notifies its pay and
grant cause (020), so the client sees `StoreItemChangeNotify`, `ItemAddHintNotify`, then the
response.

| Request | Response | Notes |
|---|---|---|
| `PlayerCookReq` | `PlayerCookRsp` | `recipe_data` carries the new proficiency |
| `PlayerCookArgsReq` | `PlayerCookArgsRsp` | `qte_range_ratio` |
| `GetCompoundDataReq` | `GetCompoundDataRsp` | |
| `PlayerCompoundMaterialReq` | `PlayerCompoundMaterialRsp` | |
| `TakeCompoundOutputReq` | `TakeCompoundOutputRsp` | |
| `PlayerCompoundMaterialBoostReq` | `PlayerCompoundMaterialBoostRsp` | |
| `ForgeGetQueueDataReq` | `ForgeGetQueueDataRsp` | `max_queue_num` |
| `ForgeStartReq` | `ForgeStartRsp` | `ForgeQueueDataNotify` before the Rsp |
| `ForgeQueueManipulateReq` | `ForgeQueueManipulateRsp` | `removed_forge_queue_list` in a notify |
| `CombineReq` | `CombineRsp` | |
| `TakeAllForgeOutputReq` | `TakeAllForgeOutputRsp` | not in 3.4; `ForgeQueueDataNotify` before the Rsp |
| `AvatarEscoffierSkillCookReq` | `AvatarEscoffierSkillCookRsp` | Escoffier's dish, `ability_cook`; 7.2 2787 and 2713 |

Sent on login (031 data burst): `CookDataNotify`, then `CompoundDataNotify` and
`AvatarEscoffierSkillCookDataNotify` at rank 1300,
`ForgeDataNotify` at rank 2100, `CombineDataNotify` at rank 4300, each registered with
`Registrar::login_notify`. Unlock notifies are listed above. Forge point changes go out as 054's
`PlayerPropNotify` for `ForgePoint`, after the item notifies and before the response.

The take-all forge request is not in 3.4, so it enters base with M4, when this plan is built (009's
"Base gaps" rule): under the AstaPS names `TakeAllForgeOutputReq` (no fields) and
`TakeAllForgeOutputRsp` (`output_item_list`, `extra_output_item_list`, `return_item_list` of
`ItemHint`, `retcode`, and one repeated `int32` AstaPS leaves unnamed, named `retcode_list` here
because the 7.2 client shows each entry as a retcode message),
recorded in 008's `names.toml` as Open Shen names with the obfuscated 7.2 names, structural field
numbers in 7.2 field order, `(open_shen.command) = N` with the next stable command id after the
highest in `base/proto/schema.lock`, `(open_shen.entity_id) = true` on any entity id field (none
expected: the messages carry only items), and the base lock blessed in the same commit (008).
The 6.5, 6.6 and 7.0 clients have it too: Starlight-Protocol's dumps define both messages for V65
(20654, 24431), V66 (5734, 2198) and V70 (25566, 21083), with the same five response fields, so
each of those crates maps them by hand (the port read only the split files, which lack them),
pinned by golden tests. The response carries `take_all`'s output, extra output and returned
items.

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

- `cook.rs`: `a_zero_count_cooks_one_dish`, `an_unknown_assist_avatar_is_refused_first`,
  `a_closed_cook_state_is_refused_before_any_payment`,
  `a_locked_recipe_is_refused_before_any_payment`, `a_quality_above_perfect_fails`,
  `auto_cooking_below_max_proficiency_is_refused`, `a_short_ingredient_is_item_count_not_enough`,
  `only_a_perfect_cook_raises_proficiency`, `proficiency_never_exceeds_the_recipe_max`,
  `auto_cooking_at_max_proficiency_answers_perfect_with_the_rolled_dishes`,
  `auto_qualities_follow_the_weight_vector`,
  `a_specialty_replaces_dishes_of_every_quality_at_that_qualitys_percent`,
  `a_specialty_with_an_unknown_dish_replaces_nothing`,
  `add_bonus_prob_scales_the_specialty_percent_by_the_largest_ratio`,
  `add_bonus_prob_counts_team_talents_of_the_team_and_solo_ones_of_the_assist`,
  `the_assists_specialty_is_cooked_by_the_req`, `an_avatar_that_cannot_cook_is_refused`,
  `a_perfect_multi_output_talent_adds_extra_dishes_only_on_perfect`,
  `the_args_ratio_is_zero_without_a_widening_talent`,
  `an_ability_cook_with_no_recovered_rule_answers_fail`,
  `an_ability_cook_for_an_avatar_the_player_lacks_is_refused`,
  `a_cook_counts_its_dishes_toward_do_cook`,
  `reaching_full_proficiency_counts_toward_skilled_at_recipe`.
- `compound.rs`: `queued_items_finish_one_after_another`,
  `enqueueing_past_the_queue_size_is_refused`, `a_locked_compound_is_refused`,
  `a_random_compound_is_refused_while_its_dish_is_at_the_stack_limit`,
  `taking_a_random_compound_into_a_full_bag_keeps_the_queue`,
  `taking_with_nothing_ready_fails_with_not_finish`, `taking_by_group_collects_every_ready_compound`,
  `claiming_all_takes_every_finished_output_and_leaves_unfinished_items`,
  `claiming_all_with_nothing_finished_fails_with_not_finish`,
  `claiming_all_rolls_a_ready_random_compound_beside_the_others`,
  `claiming_all_takes_the_rest_when_one_compound_is_refused`,
  `a_lone_random_take_skips_the_strict_check_past_the_soft_kind_limit`,
  `an_unknown_group_is_not_found_config`, `boosting_never_moves_an_item_before_now`,
  `a_partial_boost_shortens_the_waiting_items_and_takes_nothing`,
  `boosting_without_the_boost_item_is_refused`,
  `queue_data_reports_zero_output_time_when_everything_is_ready`,
  `the_login_notify_lists_default_compounds_and_live_queues`,
  `each_processing_request_counts_one_do_compound`.
- `forge.rs`: `max_queues_takes_the_highest_row_reached_and_zero_below_the_first`,
  `finished_items_follow_the_single_time_and_stop_at_the_count`, `a_closed_forge_is_refused`,
  `a_queue_stamped_before_the_clock_went_back_keeps_its_finished_items`,
  `starting_pays_materials_mora_and_points_and_opens_a_queue`,
  `queue_ids_restart_at_one_once_every_queue_is_collected`,
  `no_queue_id_past_the_highest_live_one_is_refused_before_paying`,
  `the_queue_cap_and_the_per_queue_capacity_are_enforced`,
  `a_forge_outside_its_world_levels_is_refused`,
  `too_few_forge_points_is_refused_before_any_payment`, `a_reduce_time_talent_halves_the_item_time`,
  `taking_before_anything_finishes_is_forge_queue_empty`,
  `the_timer_notifies_each_finished_item_and_taking_all_removes_the_queue`,
  `stopping_takes_the_finished_and_refunds_the_rest_with_points`,
  `points_refill_once_per_reset_and_only_while_the_forge_is_open`,
  `the_login_notify_lists_default_forges_and_the_queue_cap`,
  `take_all_collects_every_finished_item_and_keeps_unfinished_queues`,
  `take_all_with_nothing_finished_succeeds_with_empty_lists`,
  `take_all_reports_a_queue_without_its_row_and_claims_the_rest`,
  `the_timer_is_rescheduled_from_saved_start_times_on_spawn`,
  `stopping_returns_points_capped_at_the_day_limit`,
  `a_claim_counts_the_items_taken_toward_do_forge`.
- `combine.rs`: `combining_pays_materials_and_mora_and_grants_the_result`,
  `a_zero_count_and_an_unknown_avatar_are_refused_in_check_order`,
  `talents_multiply_the_output_and_return_half_the_materials`,
  `a_convert_row_grants_with_the_convert_reason`,
  `a_drop_only_convert_grants_only_the_dropped_items`,
  `a_huge_count_with_a_talented_avatar_is_refused_without_paying`,
  `a_closed_alchemy_table_is_refused`, `return_share_splits_by_cost_share_and_draws_the_remainders`,
  `a_combine_counts_once_toward_do_combine`,
  `combine_item_counts_the_combined_items_of_its_type`.
- `life.rs`: one golden per variant from a 7.2 row
  (`combine_multiply_output_reads_probability_types_and_ratio_from_row_22301`,
  `combine_return_material_reads_probability_types_and_ratio_from_row_42301`,
  `forge_reduce_time_reads_types_and_ratio_from_row_22501`,
  `cook_perfect_multi_output_reads_a_fraction_food_types_and_ratio_from_row_32301`,
  `cook_prob_multi_output_reads_every_param_from_row_462301`,
  `cook_can_not_cook_takes_no_params_from_row_522301`), plus
  `cook_add_bonus_prob_reads_its_ratio_filters_and_team_target` and
  `effects_of_other_features_and_malformed_rows_are_skipped`.
- `unlock.rs`: `using_a_recipe_item_unlocks_its_recipe_at_zero_proficiency`,
  `an_unlocked_recipe_keeps_its_proficiency_and_sends_nothing`,
  `a_forge_formula_unlocks_its_forge_once_with_the_formula_and_mark_new_notifies`,
  `a_forge_unlock_marks_the_forge_new`,
  `a_combine_formula_unlocks_its_combine_with_the_formula_and_mark_new_notifies`,
  `an_item_naming_an_unknown_row_unlocks_nothing`,
  `a_learned_recipe_counts_toward_unlock_recipe`,
  `a_specific_recipe_watcher_counts_its_listed_recipes_unlocked`,
  `a_specific_forge_watcher_counts_its_listed_forges_unlocked`,
  `a_learned_recipe_is_published_for_the_quests`.
- `watchers.rs`: `do_cook_counts_cooks_at_or_above_its_quality`,
  `do_cook_with_its_below_flag_counts_only_cooks_under_its_quality`,
  `forge_weapon_counts_a_take_holding_a_weapon_of_its_rank`,
  `combine_item_counts_only_its_combine_type`,
  `an_unlock_recipe_watcher_added_late_counts_default_and_learned_recipes`,
  `a_skilled_at_recipe_watcher_added_late_counts_only_maxed_recipes`.
- `persist.rs`: `cook_and_compound_state_round_trip`,
  `forge_queues_round_trip_without_the_runtime_timer`,
  `a_forge_queue_with_zero_item_time_is_invalid`.
- `roll.rs`: `binomial_takes_every_trial_at_certainty_and_none_at_zero`,
  `binomial_over_u32_max_trials_answers_near_the_mean`.
- `lib.rs`: `burst_ranks_match_the_game_table`; `proto.rs`: `schema_matches_the_lock_file`.
- `tests/pack.rs`: `open_state_ids_match_the_7_2_open_state_rows`, skipped unless
  `OPEN_SHEN_TEST_PACK` names a pack.
- The protocol's `v65`, `v66` and `v70` crates: `tests/golden.rs`
  `<version>_take_all_forge_output_messages_read_the_<client>_numbering`.

In-game checks live in `docs/CATALOGUE.md` (10, the FEA features) under the feature each
proves:

- `cook.rs`: FEA-101, FEA-102, FEA-103, FEA-105, FEA-106 (the dish pick, blocked with it).
- `compound.rs`: FEA-107, FEA-108.
- `forge.rs`: FEA-113, FEA-114, FEA-115, FEA-116.
- `combine.rs`: FEA-118.
- `unlock.rs`: FEA-99.
- `watchers.rs`: FEA-104, FEA-111, FEA-117, FEA-119.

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
- [x] `cook.rs`: `cook` and the args handler, with tests written alongside them (not watched
  failing first).
- [x] `compound.rs`: queues, take, boost, handlers, with tests written alongside them.
- [x] `forge.rs`: start, take, stop, take-all, forge points, timer and `Spawned` reschedule, with
  tests on a hand-set wall clock, written alongside them (take-all's seen failing first).
- [x] Add `TakeAllForgeOutputReq` and `TakeAllForgeOutputRsp` to base and `names.toml` (009's
  "Base gaps" hand edit, 008) with the next stable command id each and a blessed base lock, then
  handle them.
- [x] `ability_cook`: the const row's tree picked by weight and rolled, built on the assumed
  answer to Open question 3 (FEA-106).
  - [x] The weekly cap: `ESCOFFIER_SKILL_COOK_OVER_LIMIT` at `[game.craft]
    escoffier_weekly_cook_cap`, 10 by default, over a saved weekly count, and the data notify.
  - [ ] Tree 21600018: server data (`079#escoffier-cook-drops`), with the next pack.
- [x] Handle `AvatarEscoffierSkillCookReq` with `on_escoffier_cook`, answering
  `AvatarEscoffierSkillCookRsp` from `ability_cook` (AstaPS's reply shape).
- [x] Read the target rule of `LifeEffectCookAddBonusProb` in `modifyBonusPercentProudSkill` and
  pin it with a golden row test (a hand-built row: no 7.2 row has the type).
- [x] `combine.rs`: combine and convert, with tests written alongside them.
- [x] `unlock.rs`: default unlocks, and the recipe, forge and combine unlocks from used items
  with their data and `MarkNewNotify` notifies.
- [x] `watchers.rs` and the craft `Leaf` entries in 061's `HANDLERS`: the cook, skilled,
  compound, forge, forge weapon, combine, combine item, recipe unlock and specific recipe reports
  with their refreshes, and `cook::RecipeUnlocked` to player-quest for
  `QUEST_CONTENT_UNLOCKED_RECIPE` (the finish condition of 7.2 quests 40015, subquests 4001503 and
  4001530, and 77681, subquests 7768109 and 7768110) through the seam; tests first.
- [x] The rest of official unlocks: the `triggerUnlockForge` watcher report
  (`UNLOCK_SPECIFIC_FORGE_OR`), player-core's `check_op` refusing an unlock op whose param names
  no recipe, forge or combine row, and the `unlock_method == FORMULA` check on forge and combine
  rows over the pack's 3.4-seeded column.
- [x] `persist.rs` and `proto/save.proto`: the three entries, with round-trip tests written
  alongside them.
- [x] Login notifies through `login_notify` at ranks 1300, 2100, 4300; record the in-game items in
  `INDEX.md`.
- [x] Add the retcodes used here to 003's `retcodes!` list (report to 003's owner).
- [x] Full gate from `rust.md`.
- [x] `compound::unlock_compound(world, player, compound_id)`, official
  `PlayerCookComp::unlockCompoundId` (refused when held, unknown or default unlocked; else stored
  and `CompoundUnlockNotify`), for 069's fishing catch; tests first.

## Open questions

1. Does the 7.2 client show each `TakeCompoundOutputRsp.retcode_list` entry (7.2 field 11) as a
   retcode message? It is mapped from the dump name alone, the one
   `TakeAllForgeOutputRsp.retcode_list` carries; the compound handler was not read. Agent
   recommendation: the claim-all in-game check with one dish at its stack limit settles it.
   Answered (human, 11-21-2026): keep the claim all as built; the display is an in-game check.
2. Should a claim all also send `CompoundDataNotify`? Official take never does; AstaPS sends one
   after its claim all. Agent recommendation: not sent; add it only if the claim-all in-game check
   shows the pot's queues stale afterwards. Answered (human, 11-21-2026): not sent, as built.
3. How is Escoffier's dish chosen, and is there a weekly limit? The 7.2
   `CONST_VALUE_AVATAR_ESCOFFIER_SKILL_COOK_DROP_PARAM` row reads `60, 30, 10, 21600016,
   21600017, 21600018`, three drop ids beside what look like their chances, and
   `CONST_VALUE_AVATAR_ESCOFFIER_SKILL_COOK_PARAM` reads `10, 200000, 9, 10000112, 3, 1.6`, whose
   meanings are unknown past Escoffier's avatar id. AstaPS instead rolls fixed weights over the six
   dishes (65 for 108824, 10 each for 108822 and 108825, 5 each for 108823, 108606 and 108558),
   doubles the dish 65% of the time and caps 1000 cooks a week, with a data notify at the cap. The
   two disagree and the drop trees are server-side (`079#escoffier-cook-drops`), so nothing is
   picked. Agent recommendation: the const reading, a weighted pick of one drop id rolled through
   `drop::roll`, once server-only data fills the three trees; the limit waits on the data notify's
   fields.
   Settled (12-26-2026): the const reading, with 10 cooks a week, which is likely the 10 that
   `CONST_VALUE_AVATAR_ESCOFFIER_SKILL_COOK_PARAM` starts with.
4. The client sends `AvatarEscoffierSkillCookReq` and 045's ability runtime raises
   `AbilityCookRequested` from `RequestEscoffierFood`; both called `ability_cook`, so a recovered
   rule would grant twice if both fire for one cook. Which one stays? Agent recommendation: the
   request, as AstaPS grants only on it, and the seam row drops `AbilityCookRequested`. Taken as
   an assumption until answered (11-23-2026): the seam row is removed.
   Answered (human, 11-28-2026): keep the request, as built.

## Progress

- [11-19-2026] (04:32:47) Built `crates/open-shen-feature-craft` (cook, compound, forge, combine,
  life effects, three save parts, login notifies) and `Area::Craft`, registered in
  `stock_plugins` behind the game's `feature-craft` Cargo feature. Deviations from the design, all
  to follow hk4e-sources: a zero `cook_count` cooks one; default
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
- [11-19-2026] (05:16:32) Review fixes. From `cook.rs` on, the first build wrote its tests with the
  implementation and never watched them fail; the Tasks above now say so. Cooking refuses with
  `OPEN_STATE_NOT_OPEN` while open state 9 is closed, as official; the earlier entry's claim that
  it checks none is removed. `roll::binomial` draws a normal approximation past 65536 trials, so
  a huge `combine_count` with a combine talent is refused promptly. A drop-only convert row grants
  only its drop. Random compounds run the loose bag check over their drop on enqueue and take,
  before paying or draining. Forge queue ids are one past the highest live id, and
  `ForgeCompBin` field 1 (`last_queue_id`) is reserved in a blessed lock. Added `tests/pack.rs`
  (open state pins) and `a_convert_row_grants_with_the_convert_reason`. Kept for official
  parity, now in Forging: a stop returns forge points before its grant checks, and
  `ForgeReduceTime` with an empty type list matches no forge. Design subsections now describe
  what was built. These fixes' tests were seen failing first, except the two pins, which were
  checked by breaking the pinned value.
- [11-19-2026] (05:58:10) Recovered from static analysis of the 7.2 client and mapped in v72
  (protocol `fix(proto-v72)`): cmd ids of `ForgeStartReq` 5943, `ForgeGetQueueDataReq` 1147,
  `TakeAllForgeOutputReq` 20915, `TakeAllForgeOutputRsp` 5436, `GetCompoundDataReq` 29739,
  `TakeCompoundOutputReq` 1715, `PlayerCompoundMaterialBoostReq` 3054 and `PlayerCookArgsReq`
  3024 with their fields; `ForgeQueueData`, `CompoundQueueData`, the output and return lists of
  `ForgeQueueManipulateRsp`, `CombineRsp`'s `result_item_list` and `total_random_item_list`, and
  `PlayerCookRsp.extra_item_list`. `TakeAllForgeOutputReq`/`Rsp` entered base (commands 1732,
  1733) and `forge::take_all` handles it, tests seen failing first. Not mapped: `CombineRsp`'s
  `total_return_item_list` and `total_extra_item_list`, since the 7.2 client treats its three
  remaining lists (3, 5, 11) identically; `TakeCompoundOutputReq`'s 7.2 claim-all bool (10),
  which base lacks. `PlayerRandomCookReq` stays unhandled: no client has a `PlayerRandomCookRsp`.
- [11-19-2026] (06:02:08) Second review fixes. `roll::binomial` draws exactly up to 2^20 trials,
  above the largest 7.2 stack limit (1,000,000), so every payable count gets the exact draw.
  `TakeAllForgeOutputReq`/`Rsp` are mapped in v65, v66 and v70 from Starlight-Protocol's dumps
  (protocol `fix(proto-v65)`, `fix(proto-v66)`, `fix(proto-v70)`), golden tests seen failing
  first; the "7.2-only" claims here and in 009 are corrected. The Design subsections for forge
  points, cooking, ability cooking, compounds, forging, combine and life effects, and the Tests
  list, now carry the built signatures and test names; the compound `queue_data` note cites the
  recovered 7.2 fields, and the `forge.rs` task is ticked.
- [11-19-2026] (21:59:49) Server-side-only data this plan meets is recorded in 079 entry
  `079#strongbox-output-pools`.
- [11-20-2026] (11:30:16) From 009's batch 4 (`fix/proto-v72-batch-4`), recovered from the 7.2
  client: `TakeCompoundOutputReq.is_claim_all` is 7.2 field 10, set by the claim all button with no
  group or compound; base gains it at 3 beside the old fields. The handler does not read it yet.
- [11-20-2026] (12:12:35) `TakeCompoundOutputReq.is_claim_all` is handled by `compound::take_all`
  (Design, Compound queues): every queued compound through the official take loop, all or
  nothing. Official 3.4 has no claim all, so the id set and the random row rule are agent picks.
  Tests `claiming_all_takes_every_finished_output_and_leaves_unfinished_items`,
  `claiming_all_with_nothing_finished_fails_with_not_finish` and
  `claiming_all_rolls_a_ready_random_compound_beside_the_others`, seen failing on a `todo!()`
  stub first. A random row now rolls its drop wherever it is taken, not only as the lone id. The
  claim all in-game check is on the `compound.rs` index entry, unticked.
- [11-20-2026] (12:41:47) Review fixes: `take` is back on the official rule (a random row rolls
  only as the lone id, no strict check on an empty output, grant order kept). `take_all` now runs
  `take` per ready compound like the forge `take_all`, returns `CompoundTakeAll` and sends refused
  compounds' retcodes in `TakeCompoundOutputRsp.retcode_list`, which the protocol now names in
  base and maps to 7.2 field 11 (009). Tests
  `claiming_all_takes_the_rest_when_one_compound_is_refused` and
  `a_lone_random_take_skips_the_strict_check_past_the_soft_kind_limit`, seen failing first. Open
  questions 1 and 2 added; one more claim-all in-game check on `compound.rs`, unticked.
- [11-21-2026] (02:10:21) On `feat/feature-craft-social-leftovers`: `LifeEffectCookAddBonusProb`
  follows official `foreachProudCookConfig` (read in `modifyBonusPercentProudSkill`): a team-target
  talent counts from any scene team avatar, any other only on the assist, and the filters match
  the recipe's food type and method, as `cook_effects` already did. Pinned by
  `add_bonus_prob_counts_team_talents_of_the_team_and_solo_ones_of_the_assist` on hand-built rows
  (the 7.2 table has no `PROUD_EFFECT_COOK_ADD_BONUS_PROB` row), checked by breaking the target
  filter. `unlock.rs` built as Unlocks describes, `ItemUseOp` gained the three unlock ops (017),
  tests seen failing on `todo!()` stubs first; it also sends official's `MarkNewNotify` for forge
  and combine unlocks, which the first design left out. The 16 craft retcodes are in 003's
  `retcodes!` list. Two in-game checks on `unlock.rs`, unticked. Still not built: the formula
  unlock method check, the unlock quest and watcher reports, and the unlock item config check in
  player-core.
- [11-21-2026] (02:44:33) On `feat/feature-craft-social-leftovers`, review fixes: the `unlock.rs` task is split,
  with an open task for the unlock quest and watcher reports (7.2 quests 40015 and 77681), the
  formula unlock method check and the unlock item config check; an unticked in-game check for a
  combine formula item on `unlock.rs`; progress lines for the craft retcodes in 003 and the
  unlock item ops in 017.
- [11-22-2026] (17:02:37) Design on `feat/feature-craft-watcher-reports` (Watcher reports, Unlocks,
  Events and intents): the success paths of cook, compound, forge and combine and the recipe
  unlock report the official 3.4 craft watcher classes through `watchers.rs`, each a `Leaf`
  entry in 061; `UNLOCK_RECIPE`, `UNLOCK_SPECIFIC_RECIPE_OR` and `SKILLED_AT_RECIPE` install
  their refreshes with `set_leaf_refresh`. A learned recipe emits `cook::RecipeUnlocked`, which
  the seam routes to `QuestTrigger::RecipeUnlocked`, and `cook::is_recipe_unlocked` fills in
  059's `WorldReads::recipe_unlocked`, so this crate needs no player-quest dependency (the plan's
  direct `trigger` call is replaced). Not built: `UNLOCK_SPECIFIC_FORGE_OR` (no 7.2 row, and its
  refresh counts quest unlocks this crate lacks). Six in-game checks, unticked.
- [11-23-2026] (03:56:27) M8 batch B8 on `feat/game-ability-item-cook-routes`: 032's seam row is
  built (`seam/craft.rs`), so an `AbilityCookRequested` from 045 reaches `ability_cook`, which
  still answers `FAIL` until the 7.2 rule is recovered (the open recovery task above).
- [11-23-2026] (05:16:48) Client recovery on `fix/proto-v72-client-recovered-ids`, static analysis
  of the 7.2 client, partial; the recovery task stays open and `ability_cook` still answers `FAIL`.
  Found: the reply is 2713 (AstaPS: `AvatarEscoffierSkillCookRsp`); its handler shows `item_list` as
  a reward and hands its fields 11 and 8 to the Escoffier skill model, which keeps them and fires a
  change event on 11's value. A 7.2 notify on 9613 fills the same two model values from its fields 5
  and 8 (AstaPS: `AvatarEscoffierSkillCookDataNotify`, 7.2 id unknown there). Not recovered: the
  request's 7.2 cmd id (AstaPS: empty body, 7.1 29232; the one empty sender found in that module was
  a primogem purchase), how the dish is chosen and what it costs. Base has none of the three
  messages, so nothing is mapped.
- [11-23-2026] (06:27:23) Client recovery batch 2 on `fix/proto-v72-client-recovered-ids-2`, static analysis of the 7.2
  client. The cook request is 7.2 2787 with no field: the 7.1 client's only sender of 29232
  (AstaPS's 7.1 id for the request) builds that empty message in a five-argument method, and the
  7.2 client has exactly one method of the same shape, which builds and sends 2787, an empty class.
  Base has no message for it, so nothing is mapped here. Still not recovered: how the dish is
  chosen and what it costs; `ability_cook` still answers `FAIL` and the recovery task stays open.
- [11-23-2026] (06:48:35) Protocol: base now has `AvatarEscoffierSkillCookReq` (command 1781, no field), mapped
  to 7.2 2787 with a golden test, next to the cook reply 1777 (7.2 2713) and data notify 1778
  (7.2 9613). Not wired: `ability_cook` does not handle the request yet and still answers `FAIL`.
- [11-23-2026] (06:58:00) On `feat/proto-base-escoffier-and-reward-plan`: base has `AvatarEscoffierSkillCookRsp` (1777,
  7.2 2713) and `AvatarEscoffierSkillCookDataNotify` (1778, 7.2 9613) now, but the request's 7.2
  cmd id is still unrecovered, so nothing sends them and `ability_cook` still answers `FAIL`. The
  two cook counts stay unmapped on 7.2 until the client shows which is the refresh time.
- [11-23-2026] (06:59:56) On `feat/feature-craft-escoffier-and-video-key-text`:
  `AvatarEscoffierSkillCookReq` is handled by `cook::on_escoffier_cook`, which answers
  `AvatarEscoffierSkillCookRsp` from `ability_cook` (Ability cooking says which parts follow
  AstaPS). No unit test: the handler only maps `ability_cook`'s result, which
  `an_ability_cook_with_no_recovered_rule_answers_fail` covers. Not built: the dish rule and the
  weekly limit with its data notify (Open question 3; the drop trees are
  `079#escoffier-cook-drops`). Open question 4 asks which of the request and the seam event keeps
  calling `ability_cook`. One in-game check on `cook.rs`, unticked. Gate: fmt, workspace clippy
  and the tests of feature-craft and the game (all features) pass.
- [11-23-2026] (07:40:11) Client recovery batch 3 on `fix/proto-v72-client-recovered-ids-3`: the Escoffier cook counts
  pair up by their 7.2 field names: the reply's 11 is the notify's 5 and the reply's 8 the
  notify's 8. Both handlers store the pair in the skill model, which fires an update when the
  first one changes; nothing found reads them back, so which is `last_refresh_time` is still not
  recovered and both stay unmapped.
- [11-23-2026] (08:09:04) Integration M review fixes, on `fix/game-integration-m-review`:
  `ability_cook` refuses an avatar the player does not own (`CAN_NOT_FIND_AVATAR`, agent retcode;
  AstaPS checks ownership too) before its logged `FAIL`, and the seam's `AbilityCookRequested`
  row is removed (Open question 4's recommendation, banked as an assumption), so the cook request
  is the only caller and one hold cannot cook twice. Not built: AstaPS's 2.5 second grant
  cooldown, which only follows a grant and no grant rule is recovered (Open question 3). The
  cook in-game check now names the first hold since the server started, as the refusal is
  logged once per process. Test: `an_ability_cook_for_an_avatar_the_player_lacks_is_refused`,
  seen failing against a `todo!()` stub first.
- [11-23-2026] (11:24:23) On `feat/feature-exploration-fishing`: `unlock_compound` designed for
  069's fishing catch (a fish row's `compoundId`).
- [11-23-2026] (12:19:52) On `feat/feature-exploration-fishing`: `unlock_compound` built for 069's catch, its tests seen failing on a `todo!()`
  stub first. Gate: fmt, workspace clippy with `-D warnings` and workspace tests pass.
- [11-23-2026] (16:12:55) Integration R review fix on `fix/game-integration-r-review`: a forge queue stamped at a later
  admin clock keeps its finished items and has its next item due one item time from now. Test
  written before the code; failed first and passed the gate.
- [11-25-2026] (04:45:39) On `fix/player-core-daily-roll-future-stamp`: a forge point refill stamped
  on a later day (034's admin clock went back) is due again through 054's `on_later_day`. Test seen
  failing first. Gate: fmt, workspace clippy with `-D warnings` and workspace tests pass.
- [11-25-2026] (17:47:00) on `fix/game-clock-rewind-deadlines`: `forge::on_clock_rewound` moves every queue's `start_secs`
  back by `WallClockRewound::back_secs`, re-syncs the timer and resends every queue in one
  `ForgeQueueDataNotify` (agent: keep the time left, never grant time; `restart_if_ahead` stays
  for a save stamped on a later clock). Test seen failing first; in-game check under FEA-113, not
  run.
- [11-25-2026] (22:23:28) `feat/proto-v72-combat-and-preview-leftovers`: L12-1's dead bench buttons came from the page's character pick reading
  two player module lists only `AvatarPriorityListNotify` creates; the avatar burst now sends it
  empty (056). In-game check under ACC-287, not run.
- [11-25-2026] (23:16:45) on `fix/player-core-daily-reset-later-clock`: 054's daily reset follows the later clock
  rule now (q151, never grant twice), so the forge point refill drops its `on_later_day` case: a
  refill stamped at a later clock holds until the player's reset boundary passes it. Test
  `a_point_refill_at_a_later_clock_holds_until_a_reset_passes_it` replaces the stale one, seen
  failing first.
- [11-26-2026] (00:16:23) on `fix/world-home-furniture-make-after-clock-rewind`: compound queues
  had no `WallClockRewound` handler, so an item queued at a later clock kept its later output
  time after a set-back. `compound::on_clock_rewound` moves every queued output time back by
  `back_secs` and resends `CompoundDataNotify`, the rule forge and furniture crafting follow
  (agent). Test `a_clock_set_back_keeps_each_queue_its_time_left_and_resends_it`, seen failing
  first; in-game check under FEA-107, not run.
- [11-26-2026] (06:20:55) On `feat/feature-craft-unlocks-and-env-animal-codex`, task "The rest of
  official unlocks", as official 3.4: `UNLOCK_SPECIFIC_FORGE_OR` is a 061 leaf reported by
  `watchers::forge_unlocked` after a formula stores a forge, refreshed on add (param 0's list, the
  one field of its param struct; `forge::is_unlocked` per row, as no 3.4 forge unlocks by
  quest), and player-core's `check_op` answers `FAIL` for an unlock item whose param names no row.
  Not built: the `FORMULA` method check, as the 7.2 rows lack the column (server data, 079 entry
  added). Tests `a_specific_forge_watcher_counts_its_listed_forges_unlocked` and player-core's
  `an_unlock_item_naming_no_row_is_refused_and_kept`, `an_unlock_item_naming_a_row_is_used`,
  seen failing on `todo!()` stubs first. In-game check under FEA-100, not run.
- [11-26-2026] (06:57:00) On `feat/feature-craft-formula-unlock-method`, the `FORMULA` method
  check, as official 3.4: `unlock_forge` and `unlock_combine` refuse a row whose seeded
  `unlock_method` is not `FORMULA` before the already-unlocked check; a pack without the column
  (`None`) unlocks as before. The resource pack tool seeds `unlockMethod` and `unlockParam` from
  official 3.4 (format 2.13), rows newer than 3.4 reading `FORMULA` when a 7.2 material's unlock
  item names them, `NONE` otherwise (agent pick, 079 entry reworked into a seed note). Tests
  `a_formula_unlocks_no_forge_or_combine_whose_method_is_not_formula` and
  `a_row_without_the_seeded_method_still_unlocks_by_formula`, the first seen failing before the
  check; resources' loader tests and the real pack craft test. In-game check under FEA-100, not
  run.
- [11-28-2026] (08:15:02) Coverage sweep of the 24 open items against main
  (`docs/plan-sweep-062-068-075-061-043`). No GAP, so no code changed.
  - DONE, `watchers.rs` and the craft leaves with the `QUEST_CONTENT_UNLOCKED_RECIPE` route:
    feature-craft `watchers.rs` (`do_cook_counts_cooks_at_or_above_its_quality` and the five
    beside it), `unlock.rs` `a_learned_recipe_is_published_for_the_quests`, the seam's
    `seam/craft.rs` `RecipeUnlocked` route and player-quest `content/craft.rs` (QST-56).
  - STALE, the 22 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under FEA-99 to FEA-119, where their state lives (several are ticked there, none here,
    as none was run in this task). The Escoffier dish check had no copy there and now sits under
    FEA-106, unticked. The list now names the catalogue features per file.
  - BLOCKED, kept open: Escoffier's dish (`RequestEscoffierFood`, `ability_cook`): 079
    "Escoffier cook drops" and Open questions 3 and 4 (FEA-106).
- [11-28-2026] (09:12:38) The strongbox (`ReliquaryDecomposeReq`, 055's `strongbox.rs`) is built for recipes 1
  to 14, whose drop ids the pack now seeds; only the 7.2-only recipes 15 to 40 stay blocked
  (`079#strongbox-output-pools`). 017 reads `ReliquaryDecomposeExcelConfigData` into
  `CraftTables::reliquary_decomposes`, so the "Not read here" and "blocked on data" lines above
  are out of date.
- [11-30-2026] (05:26:32) On `feat/features-misc-gaps` (FEA-106): `ability_cook` built on the
  assumed answer to Open question 3, as designed under "Ability cooking": the const row's trees
  picked by weight, one rolled through `roll_drop` and granted under `COOK`; no weekly limit. The
  pack lacks the three trees, so the live answer stays `FAIL` (079 dated line). Tests seen failing
  first. In-game check under FEA-106, not run.
- [11-30-2026] (05:55:10) On `feat/features-misc-gaps` (FEA-106, review): `ability_cook` refuses
  with `ESCOFFIER_SKILL_COOK_OVER_LIMIT` once the week's saved count reaches `[game.craft]
  escoffier_weekly_cook_cap`, 0 by default, so no cook grants a dish until the real cap is known
  (079 dated line). `pick_drop` refuses an overflowing weight total. FEA-106 is back to open with
  a `partial:` tag. Tests seen failing first.
- [12-01-2026] On `feat/proto-v72-gcg-pve-artistry-cook` (PRO-321, 009): `PlayerCookReq` gains
  `cooking_gadget_config_id` 5 and `cooking_gadget_group_id` 6, the pot the 7.2 client cooks at
  (7.2 13 and 2). Map only: `cook` reads neither yet. Follow-up: produce the pot's
  `[group, config]` for 059's `FINISH_ANY_FOOD_COOK` quest content (`FoodCooked`) from them.
- [12-01-2026] (12:17:22) On `feat/feature-craft-cook-pot-quest` (QST-59, QST-286): `cook`
  publishes `FoodCooked` per dish line when the request names a pot (Events and intents), and the
  seam's `craft.rs` raises it as `QuestTrigger::FoodCooked`. 059's `FINISH_ANY_FOOD_COOK` now
  needs feature-craft instead of the unbuilt producer name, so mains 76033 and 76059 open at
  accept. Tests seen failing on a `todo!()` stub first. In-game checks under QST-59 and QST-286,
  not run.
- [12-05-2026] On `fix/resin-craft-release-audit` (release audit): quest-gated combines built as
  official `isUnlockCombineByQuest` (Unlocks); they were locked for good, so step 101211 of main
  quest 1012 (obtain item 100490, combine 16003) could not finish. A parent quest's end locks them
  too (`lockCombineByParentQuest`). Tests seen failing on `todo!()` stubs first. In-game check
  under FEA-405, not run.
- [12-26-2026] (17:40:00) On `feat/server-0114` (FEA-105, FEA-106): the weekly cap defaults to 10, the
  reply and the data notify carry the week's count and the time it last started again (named in 7.2
  and 7.3), sent at login and as the week turns, and a cook rolls among the trees the pack has.
  `CookCompBin` 5 now holds that time (it was the last cook's), so an old save keeps its count.
  Open question 3 is settled. Tests seen failing first. In-game checks not run.
- [12-26-2026] (18:20:00) On `feat/server-0114`, review: a cook needs the player's own Escoffier on the
  field (103 else), any other week starts the count again, and the dish is granted under reason 1201.
  Tests seen failing first. In-game checks not run.
- [12-26-2026] (22:40:00) On `feat/server-0114`: a cook takes the player's own Escoffier anywhere in the
  team, since her machine now stays as the character changes (048, same date). Test seen failing
  first. In-game checks not run.
