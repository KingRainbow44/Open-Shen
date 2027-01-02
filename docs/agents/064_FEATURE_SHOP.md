# Human - Shop, Battle Pass and Recharge

"UGC / custom dungeons, Limited-time activities, Recharge / payment"

"World / player / features"

"Pure logic, outbox + events"

"Own resource pack repo"

"Equipment as entities, materials as a map"

---

# Agent - Shop, Battle Pass and Recharge

## Scope

Builds `crates/open-shen-feature-shop` (plugin `feature-shop`) with three modules:

- **Shop**: shops and goods from `ShopExcelConfigData` and `ShopGoodsExcelConfigData`, visibility
  and preconditions, buy limits with daily, weekly and monthly refresh cycles, rotating goods,
  buying as one transaction, batch buying.
- **Battle pass**: seasons from operator entries in multi's calendar, levels and points, missions
  as watchers, the free and paid reward tracks and their claims, buying levels. The paid track is
  unlocked by a free recharge of a battle pass product, or by an admin product grant through the
  battle pass kind of 035's `GrantProduct` op and 034's `recharge` command.
- **Recharge**: products listed in the mall from the `Product*` tables; with `[game.shop]
  free_recharge` (on by default, the owner's decision) a client purchase is completed by the
  game server at once and for free, delivered as official delivers a finished order; off, every
  client purchase is refused; an admin command grants a product, which applies its effect
  (crystals, the daily card, the paid battle pass).

Left to other plans: the admin command and its permission (`034_GAME_COMMANDS`, `035_ADMIN`); the
calendar service, its `BattlePassSeason` entries and the admin command that sets them
(`036_MULTI_SERVICES`, `035_ADMIN`); currency debt and the `ChargeBack` offline op a recharge
reversal would use (`055_PLAYER_ITEM`, `015_SAVE_FORMAT`); item and currency storage
(`055_PLAYER_ITEM`); watcher progress (`061_WATCHER`); home realm, card game and city reputation
shops whose preconditions read other leaves' state (`075_FEATURE_HOME`, `074_FEATURE_GCG`,
`069_FEATURE_EXPLORATION`). Activity shop sheets are built here (official
`onGetActivityShopSheetInfoReq`); the activity calendar they read is 062's, through the seam.

## Depends on

- 020_ECS_CORE, 021_ECS_PERSIST_MOVE, 031_GAME_LOGIN_SAVE: `Plugin`, `Registrar`, `HandlerCtx`,
  `Outbox`, `WallClock`, `GameData`, `PersistEntry`, `changed_on_root`, `PlayerPhase::{Spawned,
  Login}`, `Registrar::login_notify`, `LoginRank(3000)` for `BattlePassAllDataNotify`
  (031's burst table names 062 for it; this plan owns it), `LoginRank(2800)` for
  `PlayerRechargeDataNotify`, `player_core::intent::RequestSave`.
- 003_TYPES: `Uid`, `ItemId`, `ItemCount { item, count }`, `QuestId`, `RewardId`,
  `UnixMillis`, `Retcode`.
- 017_RESOURCES_TABLES: `Area::Shop` (rows below), `reward::items`.
- 054_PLAYER_BASIC: the `PlayerLevel` component (020), `OpenStates::is_open(OpenStateId)`,
  `PlayerEventKind::DailyRefresh`, `DailyRules`, `next_boundary(now, rules)`.
- 055_PLAYER_ITEM: `item::Cost`, `item::check_cost(&World, Entity, &Cost, ActionReason) ->
  Result<CostToken, Retcode>`, `CostToken::and`, `item::check_grant(&World, Entity,
  &[ItemCount]) -> Result<(), Retcode>`, `item::pay(&mut World, CostToken)`,
  `item::grant(&mut World, Entity, &[ItemCount], ActionReason) -> GrantReport`,
  `ActionReason::{SHOP, BATTLE_PASS_LEVEL_REWARD, BATTLE_PASS_PAID_REWARD, RECHARGE,
  RECHARGE_CARD, RECHARGE_CARD_DAILY}`, `Currency` (Mora 202, Primogem 201, Genesis 203),
  `add_mcoin(&mut World, Entity, u32)` for crystals, `charge_back` and its `ChargeBack {
  currency, amount }` offline op (reversals, below).
- 058_QUEST_CORE: `is_quest_finished(&World, Entity, QuestId) -> bool`.
- 036_MULTI_SERVICES: the calendar's `CalendarEntry` of kind `CalendarKind::BattlePassSeason`
  (code 3, `id` the season id, `ref_id` the `BattlePassScheduleExcelConfigData` row, `begin`,
  `end`), set by operators through `activity.calendar.set` (035: CLI kind `battle-pass`, API kind
  `CALENDAR_KIND_BATTLE_PASS_SEASON`), fetched with `R.multi.activity.global.get` and
  refreshed on `R.game.activity.changed`; the game glue hands them to `apply_battle_pass_windows`.
- 061_WATCHER: `WatcherId { kind, id }` with `WatcherKind::BattlePass`, `WatcherConfig`, `add`,
  `remove`, `progress`, event
  `WatcherProgressed`, `report(&mut World, Entity, WatcherTriggerType, param, delta)` with
  `WatcherTriggerType::BuyShopGoods` (`TRIGGER_BUY_SHOP_GOODS`).
- 054's `player_core::intent::SendMail { to: Uid, mail: OutgoingMail }` (defined in 054, executed
  by 065) for the battle pass end-of-season mail.

Crate dependencies: `open-shen-player-core`, `open-shen-player-quest`, `open-shen-player-watcher`,
`open-shen-common`, `open-shen-ecs`, `open-shen-resources`, `open-shen-proto`, `bevy_ecs`,
`thiserror`, `tracing`.

## Design

### Module layout

```
crates/open-shen-feature-shop/
  proto/save.proto        ShopCompBin, BattlePassCompBin, RechargeCompBin
  proto/schema.lock
  src/lib.rs              PLUGIN
  src/shop/goods.rs       GoodsCtx, goods_view, remaining (pure)
  src/shop/refresh.rs     RefreshCycle, period_start, next_refresh, periods_passed (pure)
  src/shop/rotate.rs      selling_item (pure)
  src/shop/buy.rs         check_buy, apply_buy, BuyError
  src/shop/handlers.rs    GetShopmallDataReq, GetShopReq (the recommend tab too), BuyGoodsReq,
                          BatchBuyGoodsReq, GetActivityShopSheetInfoReq
  src/shop/sheets.rs      ScheduleReads, ScheduleWindow, the activity shop sheets
  src/battle_pass/mod.rs       BattlePass, Track, RewardTag, MissionStatus
  src/battle_pass/schedule.rs  BattlePassWindows, apply_battle_pass_windows, current
                               schedule, start and finish, mission refresh
  src/battle_pass/points.rs    add_points, level math (pure)
  src/battle_pass/handlers.rs  the battle pass requests
  src/recharge.rs         Product, products listing, RechargeReq refusal, grant_product
  src/save.rs             three PersistEntry consts
```

### Shop: goods and limits

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefreshCycle { None, Daily(u32), Weekly(u32), Monthly(u32) }   // refreshParam periods

/// Start of the cycle that contains `at`; cycles of N periods count from the Unix epoch's
/// first period (agent, verify against getPassedDays/Weeks/Months).
pub fn period_start(cycle: RefreshCycle, at: UnixMillis, rules: DailyRules) -> UnixMillis;
pub fn next_refresh(cycle: RefreshCycle, now: UnixMillis, rules: DailyRules)
    -> Option<UnixMillis>;

#[derive(Component, Debug, Default)]
pub struct ShopRecords { goods: BTreeMap<u32, GoodsRecord> }        // by goods id
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GoodsRecord { pub bought: u32, pub last_buy: UnixMillis }

pub struct GoodsCtx<'a> {
    pub now: UnixMillis,
    pub player_level: u32,
    pub rules: DailyRules,
    pub quest_finished: &'a dyn Fn(QuestId) -> bool,
    pub sheet_shown: bool,                  // isActivityGoodsDisplaySatisfied, see activity shops
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GoodsView { pub visible: Visibility, pub bought: u32, pub remaining: Remaining,
                       pub next_refresh: Option<UnixMillis> }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visibility { Hidden, Shown, Buyable }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Remaining { Unlimited, Left(u32) }

pub fn goods_view(row: &ShopGoodsRow, record: Option<&GoodsRecord>, cx: &GoodsCtx) -> GoodsView;
```

Rules, from `ShopGoodsExcelConfigData` fields:

- `Hidden` outside `beginTime..endTime` (strings `YYYY-MM-DD hh:mm:ss`, region local time; absent
  means unbounded), below `minShowLevel`, or with a precondition this crate cannot evaluate.
- `Buyable` needs `minPlayerLevel <= level <= maxPlayerLevel` and the precondition. Evaluated
  here: none, `SHOP_PRECONDITION_QUEST_FINISH`, `_ALL`, `_ANY`, and `SHOP_PRECONDITION_HOME_LEVEL`
  (the trust rank at least `preconditionParam`, official `checkPreconditionSatisfy`; the realm
  depot's goods). The trust rank comes through `HomeReads { level }` (032 mechanism 8), which the
  game installs over `HomeSnapshot::level` when the home feature is in; without it the rank reads
  0. It is read only for the realm depot and a trust rank precondition. A guest in another's world
  reads its own rank, as official: the snapshot is a player part every guest loads.
  `SHOP_PRECONDITION_DONE_TEASURE_HUNT_V4_REGION` (7.2's spelling; 3.4 has only its seelie twin,
  official `isRegionDoneByOpenDay` on the opening `TreasureSeelieActivity`) holds when the
  treasure hunt V4 activity has done the region in slot 0 of `preconditionParamList` (`"6"`, a
  `TreasureHuntV4ExcelCongfigData` id); a blank or garbled slot never holds, as official's
  `strToNum` failure. The shop reads it through `CondKind::TreasureHuntV4RegionDone` with
  `[region, 0]`, which 062's treasure hunt V4 kind registers ("Treasure hunt V4 regions"); until
  that region is done the goods are listed but not sold (official checks preconditions at the buy
  only).
  `SHOP_PRECONDITION_SPECIFY`, `_REST` and `_SHEET_REST` (official `checkPreconditionSatisfy`)
  hold once every pre goods is bought out this cycle: at its buy limit after strategies, or bought
  once when unlimited (`checkGoodsBoughtNumSatisfy`). The pre goods (official
  `getPreGoodsIdVecByShopType` and `BySheetId`, `pre_goods_ids`) are the goods in slot 0 of the
  list for `_SPECIFY`, every other goods of the shop type outside a sheet for `_REST`, and every
  other goods of the sheet for `_SHEET_REST`, whatever its shop; none never holds.
  `ShopGoods.pre_goods_id_list` carries them ascending, but a `_SPECIFY` goods sends its scalar
  `preconditionParam` (official `fillPreGoodsIdList`, `shown_pre_goods_ids`).
  `SHOP_PRECONDITION_GCG_LEVEL` (the card shop) holds once the Invokation level reaches slot 0 of
  `preconditionParamList`, read through `CondKind::GcgLevel`; a blank or garbled slot never holds.
  Every other precondition (under 40 goods each) reads another leaf and hides the goods until a
  read for it exists.
- `bought` counts only if `period_start(cycle, last_buy) == period_start(cycle, now)`, so a cycle
  boundary resets it without a timer. `RefreshCycle::None` never resets. A purchase in a later
  cycle than now's, which only a clock rewind leaves, also counts: it holds through its own cycle
  (`still_counts`), the later clock rule.
- `buyLimit` 0 or absent is `Unlimited`; `isBuyOnce` forces a limit of 1 with no refresh.
- `limitStrategyList` applies to the realm depot (shop type 1048) only, as official
  `changeBuyLimitByLimitCondition`: each strategy whose cond holds (a cond other than
  `SHOP_PRECONDITION_HOME_LEVEL` always holds; that one needs the trust rank at least
  `limitCondParam`) raises the limit to `limitNum` if higher. 7.2 scrambles `limitNum`
  (`PNPPNFOPPIJ`); the mapping rests on it being the strategy's only unknown key, as the 3.4
  data has no shop 1048 rows to match by value. `GoodsView::buy_limit`
  carries the result, which `GetShopReq` shows and `check_buy` counts against.
- `chooseOneGroupId` (official `isNChooseOneBought`): a goods of a group closes while any goods
  of the group was bought this cycle, or once it was itself ever bought (official keeps past
  cycles' purchases in a history record; a record here keeps its count until the next buy, which
  a closed goods never gets). A closed goods shows one bought and none left
  (`GoodsCtx::choose_one_bought`), and `check_buy` refuses it with `GOODS_BUY_NUM_NOT_ENOUGH`.
  `BuyGoodsRsp` lists the whole group by goods id, each member whether the player sees it or not,
  up to a rotating member selling nothing (official `fillNChooseOneGoodsData`). 7.2's one
  group, 1003001 (goods 1003105 to 1003110), sits behind the treasure hunt region precondition,
  so it sells only once the treasure hunt V4 activity answers that read.
- `ShopSpecialKeysDataExcelConfigData` (official `fillShopGoodsData`): a goods with a row there
  gets `ShopGoods.single_limit`, its `singleLimit` capped by the buy limit left (the limit after
  strategies, minus the shown bought count), the row's own value for an unlimited goods or one
  bought past its limit (official subtracts unsigned and wraps). It is
  the most one buy may take in the client's picker; official checks no buy against it. 7.2
  scrambles `singleLimit` (`MLLJAOFLIBO`); official 3.4's rows match it by value.
- Shop-level refresh (`ShopExcelConfigData.refreshType`, one row: Paimon's monthly shop) sets
  `Shop.next_refresh_time`; goods keep their own cycles.

### Shop: activity shops

A shop type with an `ActivityShopOverallExcelConfigData` row is an activity shop, open only while
one of its schedules is open (official `isShopOpen`'s activity clause, before the shop row and
its open state: `SHOP_NOT_OPEN` for `GetShopReq`, `BuyGoodsReq`, the recommend tab and the sheet
request). Its goods follow their `secondarySheetId` row:

```rust
/// Official `isActivityGoodsDisplaySatisfied` and `checkBuyActivityGoods` of one goods row.
pub(crate) enum SheetGate { Free, Hidden, Preview, Open }   // Free: not an activity shop's goods
pub(crate) fn sheet_gate(world: &World, row: &ShopGoodsRow) -> SheetGate;
```

- `Open` when every cond of the sheet holds (official `isActivitySheetValid`, the rows name no
  `condComb`, so AND): none holds, `TIME_EQUAL_GREATER` holds from `begin_secs_by_open_day` of
  its first param on the opening schedule, and any other kind (quest, sea lamp, the post-3.4
  alchemy phase) never holds.
- Not open: `Preview` when the sheet has `isAheadPreview`, else `Hidden`; no opening schedule or
  no sheet row is `Hidden`.
- `Hidden` hides the goods (`GoodsCtx::sheet_shown`); `check_buy` refuses `Hidden` and `Preview`
  with `FAIL`, right after the shop open check, as official `checkBuyGoods` answers -1.
- Tests: feature-shop `an_activity_shop_with_no_opening_schedule_refuses_get_shop_and_buy`,
  `an_activity_shop_lists_goods_of_open_and_previewed_sheets`,
  `goods_of_a_sheet_not_yet_open_are_not_sold_until_its_day`; resources
  `a_sheet_reads_its_ahead_preview_flag`. In-game under FEA-41.

### Shop: rotating goods

A goods row with a `rotateId` sells a different item each period, as the official
`PlayerShopComp::getSellingItemId`:

```rust
/// Periods of `cycle` from `anchor` to `now`, as getPassedDays, getPassedWeeks, getPassedMonths.
pub fn periods_passed(cycle: RefreshCycle, anchor: UnixMillis, now: UnixMillis, rules: DailyRules)
    -> u32;
/// The item on sale now: the rotate list (ordered by `rotateOrder`) at `periods % len`.
pub fn selling_item(row: &ShopGoodsRow, rotate: &[ShopRotateRow], anchor: UnixMillis,
    now: UnixMillis, rules: DailyRules) -> Option<ItemId>;
```

- The period count follows the row's `refreshType` and `refreshParam`: monthly and weekly count
  whole periods of `refreshParam` months or weeks; daily counts days and divides by
  `refreshParam`. A row with `refreshParam` 0 or an empty rotate list sells nothing and logs
  `warn!` once, as the official code refuses it.
- The anchor is the goods row's own `beginTime`, the official anchor; every 7.2 rotating row has
  one (`2020-10-01 04:00:01`, monthly, seven rows of Paimon's Bargains). The optional
  `[game.shop] rotate_anchor` (RFC 3339) overrides it for every rotating row, for an operator who
  wants another month's character first.
- `GetShopReq` shows the selling item in the goods' `goods_item`; `check_buy` grants the selling
  item computed at check time; the bought count resets with the row's cycle as for any goods.

### Shop: buying

```rust
pub struct BuyPlan { goods_id: u32, count: u32, cost: CostToken, grant: Vec<ItemCount> }

pub fn check_buy(world: &World, player: Entity, shop_type: u32, client: &ShopGoods,
    count: u32) -> Result<BuyPlan, Retcode>;
pub fn apply_buy(world: &mut World, player: Entity, plan: BuyPlan);
```

`check_buy`, first failure answers, in official `checkBuyGoods` order: goods row exists in
`shop_type` (`GOODS_NOT_EXIST`); the shop is open (`SHOP_NOT_OPEN`, from `openStateType` through
`OpenStates::is_open`); the player level in range and the activity sheet selling (`FAIL`); the
selling item (`FAIL` for a rotating row selling nothing) equals the client's
(`SHOP_CONTENT_NOT_MATCH`); visible and in time (`GOODS_NOT_IN_TIME`); `count >= 1`
(`GOODS_BUY_NUM_ERROR`); within `remaining`, a closed pick-one goods having none
(`GOODS_BUY_NUM_NOT_ENOUGH`); the precondition (`FAIL`, as official answers -1); the client's cost
list and coin prices equal the row's, Mora at the discounted price (`SHOP_CONTENT_NOT_MATCH`); cost
`costItems * count` plus the discounted Mora price, `costHcoin` and `costMcoin` times count, built
into one `Cost`, through `check_cost` (its retcode, `SCOIN_NOT_ENOUGH` and friends, comes back as
is); room for `itemCount * count` through `check_grant` (`ITEM_EXCEED_LIMIT`).

`apply_buy`: `pay`, `grant(.., ActionReason::SHOP)`, update the record (`bought` reset first when
the cycle moved), then the purchase goes to the shop watchers below.

`BatchBuyGoodsReq` checks every entry first (one shop type, at most 20 entries,
`SHOP_BATCH_BUY_COUNT_LIMIT` above that, agent) and applies all or none.

City reputation discount (official `getShopScoinDiscountRate`, `getDiscountScoin`): a shop row
with `cityId` and `cityDiscountLevel` takes `scoinDiscountRate` percent of each Mora price once
the city's reputation level reaches `cityDiscountLevel`, read through player-core's
`CondKind::CityReputationLevel` (exploration's evaluator). The price rounds down to a multiple of
5; a rate of 0 or past 99, or a cut to 5 or less, charges the row price. `GoodsView::scoin` is
the price `GetShopReq` shows, `check_buy` compares with the client's and `Cost` charges. Official
also needs the city's reputation open (`checkCityReputationOpen`); the cond reads the level only.
`discountRate` and `originalPrice` stay display fields; `ShopmallGoodsSaleConfigData`'s timed
sale prices are not applied.

### Shop: watcher reports

Each purchase is official `PlayerBuyShopEvent { shop_type, item_id, shop_id, goods_id, buy_count }`
(raised in `internalBuyGoods` after the record): `item_id` is the item sold, after rotation,
`shop_id` the `ShopExcelConfigData` row's own id (not its type), `buy_count` the goods bought.
`shop/watchers.rs` reports it to the four official 3.4 watchers on that event, each a `Leaf` kind
of 061:

```rust
/// Official `PlayerBuyShopEvent`.
pub(crate) struct ShopBuy { pub shop_type: u32, pub shop_id: u32, pub goods_id: u32,
                            pub item: ItemId, pub count: u32 }
pub(crate) fn report_buy(world: &mut World, player: Entity, buy: &ShopBuy);
```

| Trigger | 7.2 rows | Params | Step |
|---|---|---|---|
| `TRIGGER_BUY_SHOP_GOODS` | 3 | p0 shop types, p1 material types | 1 per purchase |
| `TRIGGER_BUY_SHOP_GOODS_COUNT` | 6 | p0 shop types, p1 material types | `buy_count` |
| `TRIGGER_BUY_SHOP_ITEM_ID` | 1 | p0 shop types, p1 item ids | `buy_count` |
| `TRIGGER_BUY_SHOP_GOODS_AND` | 1 | p0 the shop id, p1 goods ids | marks the goods; 1 once every listed goods is marked |

- The slots follow the official param fields (`shop_type_set`, `goods_type_set`,
  `material_type_set`, `item_id_set`, `shop_id`, `goods_id_set`) and every 7.2 row. Lists are `;`
  or `,` separated. An empty shop type, item or goods list matches nothing (official
  `isContains`); an empty material type list skips the type check.
- `_AND` keeps the goods bought in the watcher's vars (official `var_map_`), so it reads them
  through 061's `report_with_cx`; the other three use `report_with`.
- A row naming material types counts a material whose 3.4 type code it lists (official: the
  item must be a material, and its `material_type` in the set). `ShopBuy` carries the material
  row's type and 017's `MaterialType::code` gives the 3.4 code. The 7.2 rows name 33
  (`MATERIAL_FISH_ROD`) and 42 (`MATERIAL_GCG_CARD`), both 3.4 codes, and 53 and 57, which the
  3.4 enum lacks: those two need the 7.2 client's codes for the post-3.4 names (client
  recovery) and count nothing until then. Of the nine `BUY_SHOP_GOODS` and
  `BUY_SHOP_GOODS_COUNT` rows only handbook target 60050 names no type.

### Battle pass

```rust
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct BattlePass {
    pub season_id: Option<u32>,         // the calendar entry whose level, track and claims these are
    pub schedule_id: Option<u32>,       // its schedule row while that season runs, else None
    pub level: u32,
    pub point: u32,                     // points inside the current level
    pub cycle_points: u32,
    pub track: Track,
    pub taken: BTreeSet<RewardTag>,
    pub viewed: bool,
    pub mail_sent: bool,
    pub missions: BTreeMap<u32, MissionStatus>,
    pub last_refresh: UnixMillis,       // daily and cycle missions
    pub weekly_refresh: UnixMillis,     // the cross watchers
    pub cross_watchers: BTreeSet<u32>,  // official cross_schedule_weekly_watcher_set_
    pub reward_plans: BTreeMap<u32, u32>, // 7.2 only: tier (an option's 1-based position) ->
                                          // chosen plan; absent is the option's default plan
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Track { #[default] Free, Paid }
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct RewardTag { pub level: u32, pub track: Track, pub reward_id: RewardId }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MissionStatus { Unfinished, Finished, PointTaken }

/// Pure level math: carries points over level boundaries, stops at the last level.
pub fn add_points(level: u32, point: u32, amount: u32, need: impl Fn(u32) -> Option<u32>)
    -> (u32, u32);
```

Schedule (`schedule.rs`): seasons are operator entries in multi's calendar (036), kind
`BattlePassSeason`, each with its own season id, the `BattlePassScheduleExcelConfigData` row it
runs (`ref_id`) and a begin and an end, set through admin with `activity.calendar.set`. No data
has a season window (the excel rows carry placeholder 1998 dates, and no overlay table holds
seasons), so there are no pack entries and no battle pass runs until an operator adds a season.

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Season { pub schedule_id: u32, pub begin: UnixMillis, pub end: UnixMillis }
/// The calendar's BattlePassSeason entries, by season id; one copy per world.
#[derive(Resource, Debug, Default)]
pub struct BattlePassWindows { revision: Option<u64>, by_season: BTreeMap<u32, Season> }
/// 036's entry fields, as the glue hands them over.
pub struct RawSeasonEntry { pub id: u32, pub ref_id: u32, pub begin: UnixMillis,
    pub end: UnixMillis, pub conditions: Vec<(u32, Vec<u32>)>, pub payload: Vec<u8> }
/// Replaces the copy when `revision` is newer, then runs the schedule refresh for every player.
pub fn apply_battle_pass_windows(world: &mut World, revision: u64,
    entries: impl IntoIterator<Item = RawSeasonEntry>);
```

The current season is the entry open now; an entry naming a schedule row with no excel row, or
carrying conditions or a payload (a season is region-wide, agent), is skipped with `warn!`;
overlapping entries keep the one that begins later. A season id is new per run, so an operator can
rerun one schedule row as a fresh season. Nothing refreshes until the first calendar is applied;
a new world applies the game's newest fetched copy at once (036 glue) and fetches its own
off-task, so only a login before the game's first fetch lands changes no pass. On `Login`,
`DailyRefresh`, open state 1300 opening and every `apply_battle_pass_windows`, as official
`tryRefreshSchedule` and `tryRefreshMission`:

1. Another season id opens while one runs (`schedule_id` set): finish it, dropping every mission
   and clearing `schedule_id` and `last_refresh`. While no season is open the pass, missions
   included, is left alone.
2. An open season while none runs: a `season_id` other than the open one resets the pass first;
   then the season's schedule missions are added. A season that closes and reopens under the same
   id finds its pass still running and changes nothing, so no mission can be claimed twice.
3. Each new week the cross-schedule watchers (`..._CYCLE_CROSS_SCHEDULE`, kept in
   `cross_watchers`) are removed and added again, season or not; the missions are not touched.
4. Inside a season, on a new day, the daily missions are replaced; when the cycle index moves
   (cycles of the schedule row's `cycleList` days from the Monday of the season begin), the
   schedule's cycle missions and every cross mission are dropped and the forced ones plus the
   rest up to `CONST_VALUE_BATTLE_PASS_MISSION_REFRESH` added, and `cycle_points` resets. An added
   mission whose watcher is already done (a cross watcher this week) starts `Finished`.
   Rows with no `refreshType` are daily.

Missions are watchers: `add(world, player, WatcherId::new(WatcherKind::BattlePass, mission.id),
&mission.trigger_config)`; a cross mission's watcher belongs to `cross_watchers` and outlives the
mission. Every mission and cross watcher is added again on spawn, since watchers load dormant.
`WatcherProgressed` for an unfinished mission at its target sets `Finished`; any other progress
of a live unfinished mission sends `BattlePassMissionUpdateNotify`.

The daily refresh and open state 1300 end with `BattlePassCurScheduleUpdateNotify`, the schedule
changed or not (official `tryRefreshSchedule(true)` notifies an unchanged one too); the login's
sends nothing, the login burst does. A calendar fetch has no official counterpart: it notifies
every pass it changed, and an unchanged pass only when the fetch moved the running season (the
first calendar, or an entry opened, closed or moved). The login burst can still run before the
game's first calendar lands (right after a start), and a season removed and set again under the same id changes no pass, so
without that the client keeps the schedule it last saw until a relog; every other fetch (each
spawn refetches the calendar) leaves unchanged passes alone, as official notifies per player.

Requests:

- `TakeBattlePassMissionPointReq { mission_id_list }`: each `Finished` mission adds `addPoint`
  through `add_points` and becomes `PointTaken`; others are skipped; none valid answers `FAIL`.
  All but schedule missions add at most what is left under the schedule row's
  `cycle_point_upper_limit` (official `isMissionLimitByCyclePoint`).
  Sends `BattlePassMissionUpdateNotify`, `BattlePassCurScheduleUpdateNotify`, then the response.
  With a season running and a non-empty list the schedule notify goes out even when nothing was
  taken, before the `FAIL` (official `takeMissionPoint`, then its handler's `-1`); no season or
  an empty list answers `FAIL` alone.
- `TakeBattlePassRewardReq { take_option_list }`: each tag needs `level <= state.level`, its
  track unlocked (`Paid` needs `Paid` or `PaidExtra`), not taken; items are
  `reward::items(reward_id)`; with a non-zero `option_idx`, the bag must first hold each selector
  chest's (`MATERIAL_SELECTABLE_CHEST`) pick: `ITEM_USE_GRANT_SELECT_REWARD` picks under
  `ITEM_LIMIT_USE_ITEM_REWARD`, `ITEM_USE_ADD_SELECT_ITEM` picks under `ITEM_LIMIT_USE_ITEM` (one
  past the list names item 0, so it fails), then the reward and picks together unlimited; a
  refusal takes nothing (official `checkCanTakeBattlePassReward`). The granted chest is then used
  at once with that pick, and the reply's `item_list` shows what the pick granted in its place, or
  the chest when its use is refused (official `takeBattlePassReward` shows the pick from the row
  whatever the use did). All-or-nothing; taken answers `REWARD_HAS_TAKEN`.
- `BuyBattlePassLevelReq { buy_level }` (official `tryBuyBattlePassLevel`): no current schedule
  or no row for it is `BATTLE_PASS_NO_SCHEDULE`, zero levels `FAIL`, a target level past the last
  `BATTLE_PASS_LEVEL_OVERFLOW` (official `SAFE_ADD` saturates, so a count past `u32` is the same),
  then `buyLevelCostCoinNum` primogems per level (multiplied saturating, as `SAFE_MULTIPLY`).
  Official checks `isBattlePassClosed` (`FEATURE_CLOSED`) first; Open Shen has no feature switch
  (as 033 and 056), so the battle pass is never closed.
- `SetBattlePassViewedReq { schedule_id }`: sets `viewed`, with no notify (official). Both
  schedule notifies carry `viewed` twice: in the schedule and as their own `is_viewed`, which
  the 7.2 client reads to skip the season cutscene (agent pick: the same flag, as nothing else
  reports a view).
- `GetBattlePassProductReq`: official `checkCanBuyBattlePass` (`check_purchase`) first; a refusal
  answers its retcode (1542 for a pass already bought, `FAIL` for the upgrade without the Hymn or
  an unknown play type) with no schedule or product. Otherwise it answers the product id and price
  tier of the requested play type from `ProductPlayDetailConfigData` (official
  `getFirstProductIdByPlayType`, the first non-internal product id; official 3.4's play type codes
  1 normal, 2 extra, 3 upgrade, so 7.2's two discount types are refused) with `RETCODE_SUCC`;
  buying them goes through `RechargeReq` (Recharge, below). The schedule's `product_info`
  names all five battle pass products the same way (normal, extra, upgrade and 7.2's normal and
  extra discounts; the 7.2 purchase page prices its cards only once all five have a price), and
  its `paid_platform_flags` is 2 (official `getPlatformFlag` off PS4 and PS5) on a paid track,
  0 on a free one (agent pick: no platform is kept per player).

The cycle point cap sits under two scrambled keys in 7.2, both 10000 in every row, as are 3.4's
`cyclePointUpperLimit` and `extraPaidAddPoint`; 017 reads it through `KJCEFNKLGBO` (Data).

Reward plans (7.2 only): the 7.2 client draws the level track from the reward plan of each
tier, not from the schedule row's `levelRewardIndexId` alone. The 7.2 reward rows are keyed by
plan (`GKOBCLIJOGM` 1 to 4, 50 levels each) and `BattlePassRewardPlanExcelConfigData` names the
four plans. With no option the client shows an empty track and the `00 Grade` placeholder, then
stops answering (tester run on `d98c9f692`). The proto repository maps them from the
maintainer-supplied 7.2 version dump: `BattlePassSchedule.reward_plan_option_list` (7.2 field 2)
of `BattlePassRewardPlanOption { battle_pass_plan (11), option_value (7), option_flag (3) }`,
the last two neutral names whose meaning the 7.2 client holds, and `battle_pass_plan` on
`BattlePassAllDataNotify` (12) and `BattlePassCurScheduleUpdateNotify` (3).

Their meaning, recovered from the 7.2 client (batch 7, 009): `option_value` is a level band, the
key of a band in `BattlePassLevelExcelConfigData`'s band column (obfuscated, unread by 017): 1 is
levels 1 to 10, 2 is 11 to 20, up to 5 for 41 to 50. The track adds, per option, one reward entry
for every level of its band, taken from the option's `battle_pass_plan` row (a
`BattlePassRewardPlanExcelConfigData` plan, 1 to 4); an option whose band the client does not
know adds nothing, and a band without an option shows no rewards. `option_flag` only picks which
of two texts the plan impact dialog shows on that band's row. So a schedule sends one option per
band, `option_value` 1 to 5, which is what the default below sends.

```rust
const REWARD_PLAN_TIERS: u32 = 5;      // AstaPS's tier count
fn default_options(schedule: &BattlePassScheduleRow) -> Vec<RewardPlanOption>; // row or 5 tiers
fn reward_plan_options(pass: &BattlePass, schedule: &BattlePassScheduleRow)
    -> Vec<BattlePassRewardPlanOption>;           // every schedule_proto, and the claims' plans
fn notify_plan(world: &World, player: Entity) -> u32;            // the notifies' battle_pass_plan
fn tiers(schedule: &BattlePassScheduleRow)
    -> impl Iterator<Item = (u32, RewardPlanOption)>;  // each default option by 1-based position
fn set_reward_plan(world: &mut World, player: Entity, plan: u32)
    -> Result<Vec<u32>, Retcode>;                                  // the tiers it set
pub(crate) fn on_set_reward_plan(world: &mut World, ctx: &HandlerCtx,
    req: BattlePassSetRewardPlanReq);   // on_notify: the reply goes out before the notify
```

Every schedule carries five options, tier `t` as `{ battle_pass_plan: reward_plans[t] or the
schedule row's levelRewardIndexId, option_value: t, option_flag: false }` (agent pick: AstaPS's
values, its 7.2 tree parking the tier and the flag). An unchosen tier holds the schedule row's
`levelRewardIndexId` (agent pick): the rows official 3.4 paid from, plan 1 on every 7.2-era
schedule as AstaPS sends (its one schedule, 6700, has index 1), and plans 2 to 4 on schedules
2000 to 4800, whose index `BattlePassRewardPlanExcelConfigData` keys its plans by. The notifies'
own plan stays unset, as AstaPS sends it.

The server-only default has a home: 017 reads the optional `Server/BattlePassRewardPlan.json` onto
`BattlePassScheduleRow::reward_plan`, one row per schedule id: `{"scheduleId": 2101, "plan": 1,
"options": [{"optionValue": 1, "optionFlag": false, "battlePassPlan": 1}, ...]}`. The option
fields carry the base proto's `BattlePassRewardPlanOption` names (`option_value`, `option_flag`,
`battle_pass_plan`), not the 7.2 wire numbers. A schedule with a row sends the row's options in
its order instead of the five plan 1 options, a chosen plan still winning its tier (keyed by the
option's 1-based position, which with options listed by band is the band), and both notifies' `battle_pass_plan` carries the row's `plan`, also
after a choice: what official sends there once a plan is chosen is unknown
(`079#battle-pass-reward-plans`), so it is kept. Claims on any schedule pay from the plans its
options are drawn with (`reward_plan_options`, the one source for the track and the claims), the
row's until the player chooses. A schedule without a row keeps everything above unchanged. A row
for a schedule the excel lacks, a schedule listed twice, a row with no options, or an option whose
`optionValue` is not a band of `BattlePassLevelExcelConfigData`'s band column (017) fails the load
(the last two would draw an empty track again).

`BattlePassSetRewardPlanReq { battle_pass_plan, is_no_remind }` (7.2 25062, plan at 7, the bool at
10, read from the client; the reply 3808 with AstaPS's numbers): official 3.4 has no plans, so it
is AstaPS's handling (agent pick). The request names no tier, so the plan goes to every tier the
running schedule offers (1 to 5 without a plan row, one per row option by position with one, so
a choice always lands on the options drawn and a save keyed 1 to 5 before plan rows still
matches), and the reply lists those tiers as affected; `is_no_remind` is not kept (its meaning was not recovered). No season running answers `BATTLE_PASS_NO_SCHEDULE`; a plan no reward row is indexed
by (7.2: 1 to 4) answers `FAIL` and changes nothing. Success sends the reply with the plan, then
`BattlePassCurScheduleUpdateNotify` with the new options, and saves (AstaPS's order, the only
source; the handler places its own reply).
A new season resets the plans with the rest of the pass.

Claims follow the plan: `TakeBattlePassRewardReq` accepts a reward from the level's row of any plan
a tier holds, the same plans the options tell the client, since the 7.2 reward rows are indexed
by plan and the level ranges of the tiers are unrecovered. A level's track pays from one plan's
list at most (agent pick, banked for the human): a claim is refused unless the rewards already
taken on that level and track plus the new one all sit in one plan's list, so neither a switch
nor a plan row offering two plans pays a level twice. Official 3.4 keys a level and track once
and has no plans; AstaPS keys taken rewards by id alone, which pays each of the four 7.2 plans'
fates once more per switch. A reward shared by every plan (7.2's paid `1010xxx`) taken alone
leaves the slot open to any plan. `reward_taken_list` lists the taken rewards plus every plan's
reward of a taken level's track that the rule now refuses, so after a switch the 7.2 client
shows the new plan's reward of a claimed level as claimed, with no red dot. Nothing new is
saved: the extra entries follow from the taken rewards, so a relog keeps them and a save from
before this rule (a level taken under plan 1 only) shows the other plans taken as well.

```rust
fn within_one_plan(rows: &[BattlePassRewardRow], taken: &BTreeSet<RewardTag>, tag: RewardTag)
    -> bool;                                   // the claim check and the taken list alike
fn taken_tags(taken: &BTreeSet<RewardTag>, rewards: &MultiTable<BattlePassRewardRow>)
    -> BTreeSet<RewardTag>;                    // reward_taken_list: taken, then refused
```

A choice saved before tiers were keyed by position, under a plan row's `option_value`s, is lost
(it matches no tier and the row's plan is drawn again): no shipped pack carries a plan row, so no
such save exists outside a dev pack.
`SetBattlePassViewedReq` is 21064 with `schedule_id` at 6, read from the 7.2 client's packet.
Test: a unit test that the login notify's schedule carries the five options; the drawn track is
an in-game check. With a plan row: `a_plan_row_sends_its_options_and_its_plan`,
`a_chosen_plan_lands_on_each_option_of_the_plan_row_by_position`,
`a_choice_saved_on_tiers_one_to_five_draws_on_every_option_of_a_plan_row`,
`a_reward_follows_the_plan_rows_plan_until_one_is_chosen`, the test row with option values 10,
10 and 0 (not 7.2 bands; it pins the keying by position).

### Recharge

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Product {
    Mcoin { config_id: u32 },
    Card { config_id: u32 },
    BattlePass,                  // the admin unlock of the paid track
    Play { config_id: u32 },     // a ProductPlayDetailConfigData row, taken as its play type
}

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Recharge {
    pub cards: BTreeMap<u32, Card>,                         // by card config id
    pub mcoin_bought: BTreeMap<u32, u32>,                   // purchases by mcoin config id
    pub mcoin_refreshed: UnixMillis,                        // when mcoin_bought last cleared
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Card { pub expire: UnixMillis, pub last_reward: UnixMillis }

/// Official `processOrder`: 034 and 035 after their permission check, or a checked free order.
pub fn grant_product(world: &mut World, player: Entity, product: Product) -> Result<(), Retcode>;

// recharge.rs; `on_recharge` places its own reply (`on_notify`).
pub(crate) fn on_recharge(world: &mut World, ctx: &HandlerCtx, req: RechargeReq);
fn check_order(world: &mut World, player: Entity, req: &RechargeReq) -> Result<Product, Retcode>;
// battle_pass/purchase.rs
pub(crate) fn check_purchase(world: &mut World, player: Entity, schedule_id: u32,
    play_type: ProductPlayType) -> Result<(), Retcode>;   // official checkCanBuyBattlePass
pub(crate) fn buy(world: &mut World, player: Entity, play_type: ProductPlayType)
    -> Result<(), Retcode>;                               // official takePlayProduct
```

- Listing: `GetShopReq` for `SHOP_TYPE_MCOIN` fills `mcoin_product_list` from
  `ProductMcoinDetailConfigData` (product id string from `ProductIdConfigData` by config id,
  price tier, `mcoinNum`, `mcoinFirst`, `mcoinNonFirst` and the player's purchases as
  `bought_num`, official `productConfigToClient`); for `SHOP_TYPE_PACKAGE`, `card_product_list`
  from `ProductCardDetailConfigData` (Blessing of the Welkin Moon: 300 crystals, 90 primogems a day,
  30 days, 180 days maximum), each with `card_product_type` 1 (`CARD_PRODUCT_TYPE_HCOIN`; 2 is a
  resin card): at 0 the 7.2 client leaves the card page's crystal and daily counts blank and shows
  the prefab's "Valid for 00 days!" text. The 7.2 client lists a product only when sdk's
  `listPriceTier` names its price tier; sdk names every tier these two tables use, in USD, when
  `[sdk] pack_path` is set (024), and none otherwise, which empties both tabs.
- Login burst, rank 2800 (official `PlayerRechargeComp`, construction index 28):
  `PlayerRechargeDataNotify`, official `notifyAllData`. `product_price_tier_list` is official
  `findDisplayProductTierMap` over the mcoin and card products, plus every battle pass product,
  7.2's two discounts included, which the 7.2 client prices from this list (a deviation from
  3.4): each config id's product id (as `GetShopRsp`) with the row's price tier, ordered by product id, the
  mcoin row first on a shared id; sdk's `listPriceTier` names those tiers too. `card_product_remain_days` is the Welkin (`CARD_PRODUCT_TYPE_HCOIN`) card's `remain_days`,
  0 without one. Without this notify the 7.2 client never asks sdk for prices and both tabs stay
  empty. The resin card notify official sends first is skipped: 7.2 has no resin card product.
  The products of the tables 017 does not load (gacha ticket, concert) are not listed.
- `RechargeReq` with `[game.shop] free_recharge` on (the default; the project owner's decision,
  which replaces the earlier refuse-everything rule): no payment provider exists, so the game
  server completes the purchase itself. Official `onRecharge` runs first: `refreshProductLimit`,
  then the first named product of mcoin, card, play (official's order; a concert product has no
  table here and a request naming none is refused), looked up by product id through
  `ProductIdConfigData` (any row, internal ids included) and checked as official checks it. A
  crystal pack needs the client's price tier, `mcoin_base`, `mcoin_non_first`, `mcoin_first` and
  `bought_num` to match the row and the purchase count, so a stale page is refused. A card needs
  the price tier, `mcoin_base` and `hcoin_per_day` to match, a Welkin-type row, and no run
  already past `totalLimitDays` (official `isCardProductRemainDaysValid`: refused, where an admin
  grant pays the replacement crystals). A play product needs the price tier and
  `check_purchase` on the schedule the client names: no season, or another schedule, is
  `BATTLE_PASS_NO_SCHEDULE`; the Gnostic Hymn (normal) on a paid pass, or the Chorus (extra) on
  a paid pass or after the extra was taken, is `BATTLE_PASS_HAS_BUYED` (1542, added to the types
  crate); the upgrade needs the paid track (else `FAIL`) and no extra taken (else 1542); the
  extra and upgrade need the bag to take the schedule's `extraPaidRewardId`; a 7.2 discount play
  type is `FAIL`. Official's purchase close lead (`getBattlePassPurchaseCloseAheadMinutes`) has
  no 7.2 const and is not applied; the minors hint and per-config feature switches are not
  modelled. The reply goes out first, `RechargeRsp { product_id, retcode }`, carrying the
  client's product id even when refused, as official; on success `grant_product` then runs the
  order at once (official `processOrder` after the payment), whose notifies follow the reply.
- With `free_recharge` off, `RechargeReq` answers `RechargeRsp { retcode: 661 }` with no
  `product_id` and grants nothing. Official `onRecharge` with its recharge system switched off
  (`isRechargeSystemClosed`) sends `FEATURE_CLOSED` (142); 661 instead is a deviation, the one
  code the 7.2 client's `RechargeRsp` handler singles out (any other non-zero code goes to its
  generic retcode display, and `FAIL` showed nothing). The base protocol names 661
  `RESIN_EXCEED_LIMIT`, so `recharge.rs` keeps it as `REFUSED_TOP_UP`. The client skips its
  purchase state reset for 661.
- What the 7.2 client does after a successful `RechargeRsp` (official: it starts the sdk payment
  for the product id, and the order's `OrderFinishNotify` arrives later) is not recovered: no
  sdk payment endpoint is built, and the in-game checks record whether the purchase page closes
  on the reply and the order's notifies, and whether the client calls the sdk.
- `grant_product(Mcoin)` is official `takeMcoinProduct`: `mcoinNum` crystals plus `mcoinFirst`
  when the config id's `mcoin_bought` is 0, `mcoinNonFirst` otherwise, through 055's
  `add_mcoin` (official `addMcoin`, whose reason only logs); the count goes up by one, then
  `OrderFinishNotify` carries the product id, the crystals added (`add_mcoin`, 7.2's 8, from
  009's batch 12) and the Welkin card's days left. An unknown config id
  is `FAIL`. The base and first-purchase amounts sit under the scrambled keys `JOFJIBOPADH` and
  `LLGFGIFNACC`, equal on all six 7.2 rows (60, 300, 980, 1980, 3280, 6480), so 017 reads one into
  each by alias and which is which does not matter.
- `grant_product(Card)` is official `takeCardProduct`: it adds `days` to `remain_days`, grants
  `mcoinBase` crystals, then the day's primogems. A running card whose claim days left already
  pass `totalLimitDays` adds no days: it grants `replaceMcoinNum` crystals instead (official
  `replaceCardProductWithMcoin`) and the order still finishes. On `Login` and 054's
  `DailyRefresh` an active card grants `hcoinPerDay` primogems once per reset day and sends
  `CardProductRewardNotify`; `OrderFinishNotify.add_mcoin` is the crystals paid. A claim stamped
  at a later clock (the wall clock set back since, live or across a restart) counts as claimed
  through its own day, and the days left count from the day after it, so neither the reward nor
  the days come back (agent: never grant time; official `isSameDay` has no rewind).
- Every `grant_product` first checks the product exists (a known mcoin row, a known Welkin-type
  card row, or the pass), else `FAIL` with nothing changed, as `processOrder` looks the product
  up before anything else; it then runs `refreshProductLimit` and
  `tryGrantCardProductDailyReward`, so a card past its limit still pays the day's unclaimed
  primogems. `refreshProductLimit` (also on `Login`, `DailyRefresh` and in the mall list) clears
  every `mcoin_bought` count and sets `mcoin_refreshed` to now once `CONST_VALUE_PRODUCT_PARAM`
  slot 4 (official `mcoin_product_refresh_time_`, unix seconds; 1790118000 in 7.2) is newer than
  `mcoin_refreshed` and already passed; without the const nothing clears.
- `grant_product(Play)` is official `takePlayProduct` on the running season, refused as
  `check_purchase` refuses (official would pay the row's replacement crystals; 7.2's play rows
  carry none, and the checked `RechargeReq` makes the case unreachable), then `OrderFinishNotify`
  with no crystals. The Hymn is `grant_product(BattlePass)`'s unlock below. The Chorus and the
  upgrade (official `extraUnlockPaidBattlePass`, `upgradeFromNormalToExtra`) set the track to
  `Paid` and `BattlePass::extra_taken` (official `is_extra_paid_reward_taken`, sent in the
  schedule), add `extraPaidAddPoint` points through `add_points` (no cycle cap), send
  `BattlePassCurScheduleUpdateNotify`, then `BattlePassBuySuccNotify` with the play type, the
  points and the reward's items, then grant `extraPaidRewardId` (checked first, so official's
  over-limit mail is never needed). 017 reads `extraPaidRewardId` (named in 7.2) and
  `extraPaidAddPoint` through the scrambled `KMGNKDNHNOM` (agent pick: the cycle cap reads the
  other key, and both are 10000 on every 7.2 row, as is AstaPS-Resource's `extraPaidAddPoint`).
- `grant_product(BattlePass)` sets `BattlePass.track` to `Paid`, sends `BattlePassBuySuccNotify`
  and `BattlePassCurScheduleUpdateNotify`; refused with `BATTLE_PASS_NO_SCHEDULE` when no season
  runs for the player and `FAIL` when the track is already paid. Admin names it with 035's
  `PRODUCT_KIND_BATTLE_PASS` (API `GrantProduct.Kind.BATTLE_PASS`, CLI `player recharge <uid>
  battle-pass`) and 034's `recharge battle-pass`; the op's `config_id` is ignored.
- The Gnostic Hymn item (7.2's 1201, `ITEM_USE_UNLOCK_PAID_BATTLE_PASS_NORMAL`, no params): the
  crate claims the op with 055's `claim_checked_use_op`, whose check is `check_purchase` of
  `BattlePassNormal` on the running season (`BATTLE_PASS_NO_SCHEDULE` with none, 1542 on a paid
  track), so a refused item stays in the bag. On its `ItemUsed`, `buy(BattlePassNormal)` unlocks
  the paid track as the Hymn product does (`BattlePassBuySuccNotify`, the schedule update).
- Every grant pushes `RequestSave`.
- Tests: the checks and grants above through `on_recharge` in `recharge.rs` (the first-purchase
  bonus, a stale page, the Welkin and its limit, each battle pass product, the refusals, the
  switch off answering 661); what the 7.2 client shows is in-game only.
- Reversals: this crate keeps no reversal logic. A recharge reversal, once recharge does anything,
  is 035's admin API appending 055's `ChargeBack { currency, amount }` offline op for the granted
  currency; 055's `charge_back` takes the balance to 0 and keeps the rest as debt, which later
  grants repay first.

### As built

Official 3.4 over the text above, where they differ:

- Refresh cycles: `refreshParam` is the week day or month day of the reset, and a daily cycle
  counts `refreshParam` days from the row's `beginTime` (official `getPassedDays`, `getPassedWeeks`,
  `getPassedMonths`); a purchase before the row's begin counts none. `isBuyOnce` is never read by
  official, so it is not applied. Goods without times stay unbounded (agent; 3.4 has no such row).
- Buying: the content match compares a coin price only when the client sent one (the 7.2
  `ShopGoods` lacks two of them); `check_grant`'s own retcode answers a full bag.
  `BatchBuyGoodsReq` is official: shop 2000 only (`SHOP_BATCH_BUY_SHOP_LIMIT`), fewer entries than
  `CONST_VALUE_BATCH_BUY_GOODS_COUNT_LIMIT`, entries bought one by one until the first refusal.
  Its 7.2 request is recovered from the client (009): 1447, the goods list at
  11, the shop type at 13. Besides a generic batch buy (any shop type the caller passes), the
  7.2 client sends it from the Beyond exchange shop (103000, `SHOP_TYPE_BEYOND_EXCHANGE`) to
  buy its coins, one entry per coin kind, so shop 103000 is let through too (open question,
  decided). The 7.2 Realm Depot page (1048) buys through it as well, so 1048 is let through too
  (7.2 deviation: official 3.4's `onBatchBuyGoodsReq` admits 2000 alone); every other shop is
  still refused.
- Card shop entry (client recovery, 12-06): the 7.2 client opens the card shop (217,
  `SHOP_TYPE_GCG_CARD`) from Prince's (NPC 1713) free talk 6171301 in the Cat's Tail, option
  "View the Card Shop's Commodities." (talks 6171304 and 6171308, dialog action
  `GCG/open_GcgShopPage`; the two differ only in `QUEST_COND_GCG_SHOP_NEW_GOODS` 0 or 1). Both
  also need `QUEST_COND_OPEN_STATE_EQUAL` 3309 (quest 7066521), and the page opens a tab only
  with 3311 (card game level 1) and the `GCGShopTab` row's own open state. Every condition is
  the client's own, so the server owes nothing beyond those open states and `GetShopReq`.
- Shop type codes come from AnimeGameDataModels' table, open state codes from Grasscutter; 16 newer
  7.2 shop type names have no code and their shops answer `FAIL` until the client codes are
  recovered. A product id is the config id's first non-internal row.
- Battle pass: the 7.2 reward lists sit under scrambled keys whose values AstaPS-Resource's named
  rows match one for one, so 017 reads them by alias and reward claims work. The cycle point cap
  is read the same way (both scrambled keys and both 3.4 candidates are 10000 in every row) and
  caps the daily, cycle and cross-schedule points as official. Leftover points stay at the last level,
  which takes no more (official `addPoint`). Reward claims take each option on its own, any taken
  answers success, every refusal is `FAIL` (official `onTakeBattlePassRewardReq`); a choice
  chest claimed with an `option_idx` is opened with that pick at once, one without arrives whole
  (12-05). Tags are `(level, track, reward_id)`; the extra
  product is the paid track plus `extra_taken`, its reward granted at purchase.
- Missions follow official `tryRefreshMission` (steps 3 and 4 above): cross watchers restart
  each week without touching the missions, cross missions join the cycle missions at a cycle
  change, and a finished season drops every mission. Official draws the non-forced cycle missions
  at random; no 7.2 schedule has more than the const allows, so all are kept. In 7.2 every
  `CYCLE` row is disused, so the 12 cross rows are the only weekly missions.
- A season closing leaves the pass alone (official keeps the schedule's bin); only another season
  id finishes it and starts over. A season reopened under the same id finds it still running, as
  official refuses to restart a schedule it already holds.
- A mission becomes finished only while its live watcher is: a login can queue a re-added
  watcher's event that the new day's refresh then replaces.
- The two Original Resin missions (72004, 73006, `TRIGGER_CONSUME_RESIN`) move on every Original
  Resin paid, through the player-watcher route the Reunion Gifts added (084, FEA-399); before it
  they never moved.
- The pass waits for the first calendar: world start fetches it off-task, and a refresh against
  the empty copy would have ended every running season.
- The season mail is official `internalCheckSendNotifyMail`: once, `mailDayCount` days after the
  season begin, open state 1301, the season end as its argument; no end-of-season mail. Its
  template's reward first passes 055's `check_and_record_mail_reward` under
  `BATTLE_PASS_NOTIFY_MAIL_REWARD`; a refused or unknown one sends nothing and leaves `mail_sent`
  unset, so a later refresh tries again, as official.
- `GetBattlePassProductReq` answers with official 3.4's play type codes (1 to 3), not recovered
  from the 7.2 client; a 7.2 discount type's code is refused with `FAIL`. `BuyBattlePassLevelReq` is base command 1782 (7.2 4815); `on_buy_level` answers
  it through `buy_levels` with official's retcode-only reply.
- Recharge: crystals go through 055's `add_mcoin` (official `addMcoin`: debt first, the props
  notify only, no item hint), since `grant` refuses Genesis as official `addVirtualItem` does. The
  save keeps cards, mcoin purchase counts by config id and the time they last cleared.
- `[game.shop] rotate_anchor` is parsed at config load (not RFC 3339, or before 1970, refuses the
  start); the game's world preset inserts it as `ShopRules`, and the plugin's init only fills in
  the default when no preset did.
- The recommend tab (shop type 900) is official `getShopmallRecommendShop`: each
  `ShopmallRecommendConfigData` row whose conds hold (level, begin and end time; the rows name
  no `condComb`, so official's default AND) lists its goods and its products; 7.2 has one row,
  the Welkin card from level 1. `BuyGoodsReq` for 900 buys through the goods' own shop.
  Official hides the tab when card products are unsupported; they always are here.

## Persistence

| Tag | Component | Message | Schema |
|---|---|---|---|
| `feature-shop/shop` | `ShopRecords` | `ShopCompBin { repeated GoodsRecordBin goods = 1; }` | 1 |
| `feature-shop/battle-pass` | `BattlePass` | `BattlePassCompBin` | 1 |
| `feature-shop/recharge` | `Recharge` | `RechargeCompBin` | 1 |

```proto
// package open_shen.feature_shop
message GoodsRecordBin { uint32 goods_id = 1; uint32 bought = 2; uint64 last_buy_ms = 3; }
message BattlePassCompBin {
  uint32 season_id = 1;                // 0 = none
  uint32 schedule_id = 2;              // 0 = no season running
  uint32 level = 3;
  uint32 point = 4;
  uint32 cycle_points = 5;
  uint32 track = 6;                    // 1 free, 2 paid
  repeated RewardTakenBin taken = 7;
  bool viewed = 8;
  repeated MissionBin missions = 9;
  bool mail_sent = 10;
  uint64 last_refresh_ms = 11;
  uint64 weekly_refresh_ms = 12;
  repeated uint32 cross_watchers = 13;
  repeated RewardPlanBin reward_plans = 14;  // ascending tier
  bool extra_taken = 15;               // the extra or upgrade product was bought
}
message RewardPlanBin { uint32 tier = 1; uint32 plan = 2; }
message RewardTakenBin { uint32 level = 1; uint32 track = 2; uint32 reward_id = 3; }
message MissionBin { uint32 mission_id = 1; uint32 status = 2; }
message RechargeCompBin {
  repeated CardBin cards = 1;
  repeated McoinBin mcoins = 2;
  uint64 mcoin_refreshed_ms = 3;
}
message CardBin { uint32 config_id = 1; uint64 expire_ms = 2; uint64 last_reward_ms = 3; }
message McoinBin { uint32 config_id = 1; uint32 bought = 2; }
```

The messages are entered in the crate's own `proto/schema.lock` (one lock per package, 010).
Goods records for goods
ids missing from the pack are kept (agent). Modelled on the official `ShopRecordBin`,
`BattlePassScheduleBin`, `BattlePassMissionBin` and `PlayerRechargeCompBin`.

## Events and intents

Consumed: `WatcherProgressed` (061); `PlayerPhase::{Spawned, Login}` (031); `DailyRefresh` and
`OpenStateChanged` (054). Called by
the game: `apply_battle_pass_windows` (036 glue, with the calendar's `BattlePassSeason` entries,
at world creation and on every `ActivityChangedNotify`). Pushed:
`player_core::intent::SendMail` (battle pass reminder mail), `RequestSave` (031). Watcher reports:
`BuyShopGoods`, `BuyShopGoodsCount`, `BuyShopItemId`, `BuyShopGoodsAnd`. Published: none (no
crate below may depend on a purchase; quests that react to a purchase see the item through 055's
`ItemsObtained`).

## Packets

Handled: `GetShopmallDataReq`, `GetShopReq`, `BuyGoodsReq`, `BatchBuyGoodsReq`,
`GetActivityShopSheetInfoReq` (official, below; 7.2 command id 26076), `TakeBattlePassMissionPointReq`,
`TakeBattlePassRewardReq`, `BuyBattlePassLevelReq`, `SetBattlePassViewedReq`,
`BattlePassSetRewardPlanReq` (7.2 only), `GetBattlePassProductReq`, `RechargeReq`, `TakeResinCardDailyRewardReq` (no resin card product
exists in 7.2 data: answers `FAIL`).

Sent: `PlayerRechargeDataNotify` (login burst, rank 2800), `BattlePassAllDataNotify` (login
burst, rank 3000), `BattlePassMissionUpdateNotify`,
`BattlePassCurScheduleUpdateNotify`, `BattlePassBuySuccNotify`, `OrderFinishNotify`,
`CardProductRewardNotify`, the responses.

Orderings: a buy sends cost and grant item notifies, then `BuyGoodsRsp` carrying the goods with
its new `bought_num`. A mission point claim sends the mission notify, then the schedule notify,
then the response. A reward plan choice sends the response, then the schedule notify. An admin
product grant sends item notifies, then `OrderFinishNotify`. A free recharge sends
`RechargeRsp` first, then the order's notifies as an admin grant, `OrderFinishNotify` last.

## Data

| Table | 7.2 | Notes |
|---|---|---|
| `ShopExcelConfigData` | present, 200 rows; named `shopId`, `shopType`, `openStateType`, `refreshType`, `refreshParam`, `cityId` | four further keys obfuscated, unused |
| `ShopGoodsExcelConfigData` | present, 5,282 rows; every field used here is named | three obfuscated keys unused |
| `ShopRotateExcelConfigData` | present, 22 rows (`rotateId`, `itemId`, `rotateOrder`) | the rotate lists of the 7 rotating goods rows, which are monthly with `beginTime` 2020-10-01 |
| `BattlePassScheduleExcelConfigData` | present; dates are 1998 placeholders, the cycle point cap under two scrambled keys (both 10000) | the rows a season runs; windows come only from operator `BattlePassSeason` calendar entries, never from an overlay table; the cap read through `KJCEFNKLGBO` |
| `BattlePassLevelExcelConfigData`, `BattlePassMissionExcelConfigData` | present, named | |
| `BattlePassRewardExcelConfigData` | present; the index and the free and paid reward lists are scrambled keys | read by alias, matched by value against AstaPS-Resource |
| `ShopmallRecommendConfigData` | present, 1 row; the cond param is a scrambled key | the recommend tab; the param read by alias, matched by value against AstaPS-Resource's `param1Str` |
| `ProductIdConfigData`, `ProductMcoinDetailConfigData`, `ProductCardDetailConfigData`, `ProductPlayDetailConfigData` | present; the mcoin base and first-purchase amounts under two scrambled keys, equal on every row | listing and grants; the two amounts read by alias |
| `ActivityShopOverallExcelConfigData`, `ActivityShopSheetExcelConfigData` | present, 25 and 43 rows, named | the activity shop sheets; every shop type name has a code (the four post-3.4 ones, `TOY_BATTLE`, `FILMFEST`, `ALCHEMY_SIM` and `LANTERN_RITE_V6`, recovered from the 7.2 client) |

Shop buying works on 7.2 data as it is. The battle pass runs once an operator adds a season.

## Tests

Unit tests:

- `refresh.rs`: `a_daily_cycle_starts_at_the_reset_hour`,
  `a_weekly_cycle_starts_on_monday_at_the_reset_hour`,
  `a_monthly_cycle_starts_on_the_first_at_the_reset_hour`,
  `no_cycle_never_refreshes`, `periods_passed_counts_days_weeks_and_months`,
  `a_purchase_in_a_later_cycle_holds_through_that_cycle_after_a_rewind`.
- `rotate.rs`: `the_selling_item_moves_one_step_per_period_from_the_anchor`,
  `the_rotate_list_wraps_around`, `the_configured_anchor_overrides_the_row_begin_time`,
  `a_zero_refresh_param_sells_nothing`.
- `goods.rs`: `goods_outside_their_window_are_hidden`,
  `goods_below_min_show_level_are_hidden`, `bought_resets_after_a_cycle_boundary`,
  `buy_once_goods_allow_exactly_one_purchase`,
  `an_unknown_precondition_hides_the_goods`, `quest_finish_any_needs_one_of_the_quests`.
- `buy.rs`: `a_cost_mismatch_with_the_client_fails_with_content_not_match`,
  `buying_more_than_remaining_fails_with_buy_num_not_enough`,
  `a_rejected_buy_charges_nothing`, `a_batch_with_one_bad_entry_buys_nothing`,
  `a_buy_moves_the_shop_watchers`.
- `shop/watchers.rs`: `buy_shop_goods_counts_one_per_purchase_in_a_listed_shop_type`,
  `buy_shop_goods_count_adds_the_goods_bought`, `a_row_naming_a_material_type_counts_nothing`,
  `buy_shop_item_id_needs_the_shop_type_and_the_item`,
  `buy_shop_goods_and_adds_one_once_every_listed_goods_was_bought`.
- game `config.rs`: `a_shop_rotate_anchor_reads_as_unix_millis`,
  `a_rotate_anchor_that_is_not_rfc_3339_or_before_1970_is_refused`.
- `points.rs`: `points_carry_over_level_boundaries`, `points_stop_at_the_last_level`.
- `schedule.rs`: `a_new_schedule_resets_the_pass_and_adds_its_missions`,
  `a_new_season_of_the_same_schedule_row_resets_the_pass`,
  `a_season_entry_with_conditions_is_skipped`,
  `no_calendar_entry_means_no_current_schedule`, `a_window_change_refreshes_every_player`,
  `cycle_missions_reset_at_each_cycle_boundary`,
  `the_end_mail_is_pushed_once_when_rewards_were_left`,
  `a_login_before_the_first_calendar_gets_its_running_season_once_the_calendar_lands`,
  `a_season_closing_while_online_is_notified_as_no_schedule`,
  `a_season_set_again_while_online_is_notified`.
- `battle_pass/handlers.rs`: `a_paid_reward_needs_the_paid_track`,
  `a_reward_above_the_current_level_is_refused`,
  `choosing_a_plan_answers_then_redraws_the_schedule_on_every_tier`,
  `a_plan_the_pack_lacks_or_a_choice_without_a_season_is_refused`,
  `a_reward_follows_the_chosen_plan`,
  `a_level_taken_under_one_plan_is_not_paid_again_after_a_switch`,
  `the_taken_list_marks_a_claimed_levels_track_taken_on_every_plan`,
  `a_claimed_levels_other_plans_stay_taken_after_a_relog`,
  `a_switched_plan_pays_no_paid_reward_of_a_level_the_old_plan_paid`,
  `a_shared_paid_reward_taken_alone_leaves_the_switched_plans_list_open`,
  `a_plan_row_on_two_plans_pays_a_level_from_one_of_them`,
  `a_schedule_on_another_reward_index_offers_and_pays_that_plan`.
- `recharge.rs`: `a_top_up_with_free_recharge_off_is_refused_with_the_code_the_7_2_client_singles_out`,
  `a_free_crystal_pack_pays_the_first_purchase_bonus_then_the_normal_one`,
  `a_crystal_pack_bought_from_a_stale_page_is_refused`,
  `a_free_welkin_runs_the_card_and_pays_its_crystals_and_todays_primogems`,
  `a_free_welkin_past_the_total_limit_is_refused_rather_than_replaced`,
  `a_free_gnostic_hymn_unlocks_the_paid_track_once`,
  `a_free_gnostic_chorus_unlocks_the_paid_track_with_its_points_and_reward`,
  `the_upgrade_needs_the_hymn_and_adds_the_chorus_once`,
  `a_pass_with_no_season_another_schedule_a_wrong_tier_or_a_discount_type_is_refused`,
  `the_recharge_data_lists_every_product_by_id_with_its_tier`,
  `product_tiers_skip_rows_without_an_id_and_keep_the_first_of_a_shared_one`,
  `the_recharge_data_carries_the_welkin_days_left`,
  `the_welkin_card_is_listed_as_an_hcoin_card`,
  `a_card_grant_runs_the_card_and_gives_its_crystals_and_todays_primogems`,
  `a_card_grant_past_the_total_limit_gives_its_replacement_crystals`,
  `a_card_grant_past_the_total_limit_still_pays_the_unclaimed_days_primogems`,
  `the_const_refresh_time_clears_the_purchase_counts_once`,
  `the_card_daily_reward_is_granted_once_per_reset_day`,
  `a_claim_at_a_later_clock_blocks_a_relog_after_the_clock_went_back`,
  `a_claim_at_a_later_clock_blocks_through_that_day_after_a_live_rewind`,
  `an_mcoin_grant_adds_the_first_purchase_bonus_once_then_the_non_first_bonus`,
  `an_mcoin_order_finish_carries_the_welkin_days_left`,
  `the_mall_lists_the_products_with_the_card_days_left` (with the mcoin amounts and purchases),
  `an_unknown_mcoin_or_card_is_refused`, `granting_the_paid_pass_needs_a_season`,
  `an_unknown_product_neither_pays_the_card_day_nor_clears_the_counts`.
- resources `excel/shop.rs`: `a_7_2_mcoin_row_reads_its_scrambled_base_and_first_purchase_amounts`,
  `a_7_2_battle_pass_schedule_reads_its_extra_reward_and_scrambled_extra_points`.
- game `config.rs`: `free_recharge_defaults_to_true`.
- player-core `item/stacks.rs`: `add_mcoin_repays_the_debt_before_adding_crystals`.
- `save.rs`: `each_part_round_trips`, `each_part_matches_its_golden_bytes`,
  `schema_matches_the_lock_file`.

In-game checks live in `docs/CATALOGUE.md` (10.2 Shops, 10.3 Battle pass, 10.4 Top-up and
recharge) under the feature each proves:

- Shop lists, buys and limits: FEA-32, FEA-36.
- Rotating goods and `[game.shop] rotate_anchor`: FEA-35.
- Shop watchers, Aravinay's shop and Marjorie's souvenir shop: FEA-39.
- The Recommended and Crystal Top-Up tabs: FEA-37.
- Top-ups with `free_recharge` off and on: FEA-60, FEA-61.
- Blessing of the Welkin Moon: FEA-63.
- Console and admin product grants: FEA-65.
- A season set through admin, its missions and level rewards: FEA-43, FEA-46, FEA-48.
- Reward plans and plan switches: FEA-51, FEA-52.
- The Gnostic Hymn, the Chorus, the upgrade and the console's paid track unlock: FEA-56.

## References

- hk4e-sources: `gameserver/src/player/shop/player_shop_comp.cpp` (`onGetShopReq`,
  `onBuyGoodsReq`, `onBatchBuyGoodsReq`, `checkBuyGoods`, `checkPreconditionSatisfy`,
  `refreshAndGetShopGoodsBoughtNum`, `getPassedDays`, `getPassedWeeks`, `getPassedMonths`,
  `getNextRefreshTime`, `getSellingItemId`, `internalBuyGoods`),
  `gameserver/src/player/watcher/watcher.cpp` (`BuyShopGoodsWatcher`, `BuyShopGoodsCountWatcher`,
  `BuyShopItemIdWatcher` and `BuyShopGoodsAndWatcher` `tryUpdateProgressImpl`),
  `gameserver/src/player/event/event.h` (`PlayerBuyShopEvent`),
  `gameserver/src/player/battle_pass/player_battle_pass_comp.cpp`
  (`tryRefreshSchedule`, `tryRefreshMission`, `takeMissionPoint`, `takeBattlePassReward`,
  `tryBuyBattlePassLevel`, `unlockPaidBattlePass`, `internalCheckSendNotifyMail`),
  `gameserver/src/player/recharge/player_recharge_comp.cpp` (`takeMcoinProduct`,
  `takeCardProduct`, `tryGrantCardProductDailyReward`, `notifyAllData`),
  `hk4e_data/src/txt_data_manual/ShopmallExcelConfig.cpp` (`findDisplayProductTierMap`),
  `hk4e_data/src/db_data_manual/db_battle_pass_config_mgr.cpp` (schedules from the database),
  `ShopRecordBin`, `BattlePassScheduleBin` and `PlayerRechargeCompBin` in
  `hk4e_proto/src/server_only/bin.server.pb.cc`.
- Grasscutter: `src/main/java/emu/grasscutter/game/shop/ShopSystem.java`, `ShopLimit.java`,
  `src/main/java/emu/grasscutter/game/battlepass/BattlePassManager.java`,
  `BattlePassMission.java`, `src/main/resources/defaults/data/Shop.json`.
- AstaPS: `src/main/java/emu/grasscutter/game/shop/`, `src/main/java/emu/grasscutter/game/
  battlepass/`, `src/test/java/emu/grasscutter/game/battlepass/BattlePassWeeklyResetTest.java`.
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_shop.proto`, `cmd_battle_pass.proto`,
  `cmd_recharge.proto`.
- animegamedata2: `ExcelBinOutput/ShopGoodsExcelConfigData.json`, `ShopExcelConfigData.json`,
  `BattlePass*ExcelConfigData.json`, `Product*ConfigData.json`.

## Tasks

- [x] Report to the lead: rank 3000 belongs to 064 (031's table says 062); the name map entries
  for 018; `grant_product` for 034 and 035; the `BattlePassSeason` calendar entries for 036 and
  their admin command for 035; `[game.shop] rotate_anchor` for 022's config.
- [x] 017 rows for every table in Data.
- [x] `refresh.rs`, `rotate.rs` and `goods.rs`: tests with `todo!()` bodies, then implementation.
- [x] `buy.rs` and shop handlers.
- [x] `points.rs`, `state.rs`, `schedule.rs` tests, then implementation; battle pass handlers.
- [x] `recharge.rs` tests, then implementation: listing, refusals, card runs and daily primogems,
  the paid pass grant.
- [x] The card's crystals and the crystal products: 055's `add_mcoin`, and 017 reads the mcoin
  base and first-purchase keys by alias (equal on every row).
- [x] `[game.shop] rotate_anchor` into `ShopRules`, once 022's config has the section.
- [x] `shop/watchers.rs` tests, then the four `PlayerBuyShopEvent` watchers from `apply_buy`, with
  061's `Leaf` entries and `report_with_cx`.
- [x] Material type rows: 017's `MaterialType::code` and `ShopBuy::material_type`.
- [x] Rows naming 53 and 57: the 7.2 client's codes for the post-3.4 material type names.
- [x] The paid track's admin unlock: `Product::BattlePass` from a `BATTLE_PASS` kind on 035's
  `GrantProduct` and `GrantProductOp`, and 034's `recharge battle-pass`.
- [x] Report to the lead: `grant_product` returns `Result<(), Retcode>`, so 034's `GrantReport`
  return is stale, and the paid track needs the battle pass kind above in 034 and 035.
- [x] `save.proto`, `save.rs`, golden tests; login burst hook.
- [x] Create `crates/open-shen-feature-shop/INDEX.md` with the in-game items; full gate.
- [x] The 7.2 reward plans (Battle pass, Reward plans): plan 1 options on every schedule, the
  proto repository's 7.2 numbering and `SetBattlePassViewedReq`'s 7.2 cmd id.
- [x] Review fixes: `refreshProductLimit` at the const time, the pre-take card daily reward and
  `OrderFinishNotify.add_mcoin`.
- [x] `BattlePassSetRewardPlanReq`/`Rsp` and a saved plan per tier, with the 7.2 cmd ids read from
  the client; the default stays plan 1 (agent pick) until the open question below is answered.
- [x] Integration L review fixes: an unchosen tier holds the schedule row's `levelRewardIndexId`
  in both the options and the claims, a level's track pays at most one plan's list, the plan
  reply goes out before the schedule notify, and `grant_product` refuses an unknown product
  before the refreshes.
- [x] A schedule's server-only default plan from 017's optional `Server/BattlePassRewardPlan.json`
  (Battle pass, Reward plans): its options and the notifies' plan, claims from its plans until
  one is chosen; tests first.
- [x] Tester fixes: every refresh but the login's notifies the schedule, so a season set or
  removed while online and a calendar landing after the login burst reach the client.
- [x] Integration N review fixes: a plan choice lands on the option values the schedule offers
  and the reply lists them, one function draws the plans for the track and the claims, a calendar
  fetch that moves no season notifies only changed passes, and a mission point claim taking
  nothing still sends the schedule notify; tests first.
- [x] Tester 4 fixes: a switched plan's untaken rewards of a claimed level pay (AstaPS), and
  `RechargeReq` answers official's closed recharge system, `FEATURE_CLOSED`; tests first.
- [x] Integration O review fixes: a reward plan choice is keyed by tier, the option's 1-based
  position, so a plan row repeating `option_value` or using 0 keeps every choice and the
  claims on it.
- [x] Integration P review fixes: a level's track pays from one plan's list at most again, and
  `reward_taken_list` marks every other plan's reward of a taken level's track taken, so a switch
  neither pays twice nor leaves a red dot; tests first.
- [x] Official `refreshProductLimit`: once `getMcoinProductRefreshTime` passes the saved
  `mcoin_product_refresh_time`, the crystal products' purchase counts reset and the first-purchase
  bonus returns. Find where that time lives first (a 7.2 const row, or a 079 entry if only the
  official server held it).

- [x] Reward plan rows: a row whose `optionValue` is not a level band fails the load (017's band
  column); tests first.
- [x] Battle pass prices: the product ids and price tiers in the schedule's `product_info`,
  `PlayerRechargeDataNotify`, `GetBattlePassProductRsp` and sdk's `listPriceTier`; tests first.
- [x] Free recharge (owner decision, replaces the refuse-everything rule): `[game.shop]
  free_recharge`, on by default, completes a client's `RechargeReq` at once and for free after
  official `onRecharge`'s checks (crystal packs, the Welkin card, the Gnostic Hymn, Chorus and
  upgrade with `extra_taken` saved); off keeps the 661 refusal; tests for the grant rules.

## Open questions

- Which reward plan does a player hold before choosing one, per tier: the schedule row's
  `levelRewardIndexId` (built: plan 1 on every 7.2-era schedule, as AstaPS sends), or none until
  the client's plan prompt answers? Official 3.4 has no plans; `079#battle-pass-reward-plans`
  says how to record it. Answered (human, 11-23-2026): plan 1 per tier, as built.
- What does `BattlePassSetRewardPlanRsp`'s bool at 15 mean, and when does the server set it? The
  7.2 client fires one event for it instead of reading the tier list; base has no field for it or
  for the unread bool at 12, so 064 never sets either. `079#battle-pass-reward-plans` records it.
  Answered (human, 11-23-2026): it waits on that server data.
- ~~The 7.2 Beyond exchange shop (103000) buys its coins with `BatchBuyGoodsReq`, which official
  3.4's batch buy refuses for any shop but 2000 (`SHOP_BATCH_BUY_SHOP_LIMIT`), so that buy fails
  on Open Shen. Keep the official rule, or let the batch buy take shop 103000 too (or any shop)?~~
  Decided: official 3.4 wins except where the 7.2 client needs otherwise, so shops 2000 and
  103000 are allowed and every other shop answers `SHOP_BATCH_BUY_SHOP_LIMIT`. The 7.2 realm
  depot (1048) was later found to buy the same way (in-game, 12-05) and is allowed on that rule.

## Progress

- [11-19-2026] (21:59:49) Server-side-only data this plan meets is recorded in 079 entry
  `079#battle-pass-seasons`.
- [11-21-2026] (05:31:07) Built `open-shen-feature-shop`: the shop (refresh cycles, rotation, buying, batch
  buying), the battle pass (calendar seasons, points, missions as watchers, reward claims, the
  reminder mail, level buying as logic) and recharge (listing, refusals, card runs and daily
  primogems, the paid pass grant), three save parts and the rank 3000 login notify; 017's
  `Area::Shop` and the retcodes; the game registers `PLUGIN` behind `feature-shop` and hands the
  calendar's `BattlePassSeason` entries to `apply_battle_pass_windows`. Deviations from the
  design are under As built. Not built: the card's crystals and the crystal products (no genesis
  crystal grant), `[game.shop] rotate_anchor` (022), 034's `recharge` command and 035's
  `GrantProduct` op. The 7.2 client has no command id for `BatchBuyGoodsReq`,
  `GetActivityShopSheetInfoReq`, `RechargeReq`, `TakeBattlePassMissionPointReq`,
  `GetBattlePassProductReq` and `SetBattlePassViewedReq`; their handlers answer the base messages.
  player-watcher has no leaf entry for `TRIGGER_BUY_SHOP_GOODS`, so the purchase report is
  dropped until it gets one. In-game checks are recorded unticked in the crate's `INDEX.md`.
- [11-21-2026] (07:06:18) Review fixes: the pass waits for the first calendar; a closed season
  keeps the pass and drops its missions; cross watchers restart weekly in `cross_watchers` (save
  field 13) and cross missions join the cycle draw; every mission's watcher is re-added on spawn;
  open state 1300 opening refreshes the pass; the cycle point cap is read by alias and applied; a
  card runs until its expiry day and pays the day before `OrderFinishNotify`; the recommend tab
  and its buys; `open_shen::feature::shop`. Design, Persistence, Data and the in-game list follow
  the build. Open: the paid track's admin unlock (035 and 034 need a battle pass kind).
- [11-21-2026] (07:32:23) Orchestrator fixes after review round 2: a closed season leaves the
  pass alone and a same-id reopen changes nothing; a stale finished event is dropped.
- [11-21-2026] (09:15:00) The recharge tabs need sdk's price tiers: 024's `listPriceTier` now
  lists the tiers of `ProductMcoinDetailConfigData` and `ProductCardDetailConfigData` from
  `[sdk] pack_path`. The 7.2 numbering also maps `ShopGoods` `buy_limit` (11), `single_limit`
  (1983), `disable_type` (8) and `pre_goods_id_list` (14) now (009).
- [11-21-2026] (10:35:24) Built `PlayerRechargeDataNotify` at login burst rank 2800 (official
  `PlayerRechargeComp::notifyAllData`): every mcoin and card product id with its price tier, and
  the Welkin card's days left. The 7.2 client asks sdk's `listPriceTier` only after it, so the
  Crystal Top-Up and Recommended tabs listed nothing before; 024's `t_price` is now an array for
  the same client. The in-game check is unticked.
- [11-21-2026] (12:26:53) The Welkin `ShopCardProduct` now carries `card_product_type` 1
  (`CARD_PRODUCT_TYPE_HCOIN`), read from the 7.2 client's card page; only hcoin rows are listed,
  and the 7.2 data has no resin card. Test seen failing first; the in-game check is unticked.
- [11-21-2026] (13:07:53) Review fixes: the ticked Crystal Top-Up check is unticked, since the card
  products it lists now carry `card_product_type`; the Tests list names the Welkin hcoin test and
  carries the Welkin page check.
- [11-23-2026] (02:32:08) The paid track's admin unlock is built on
  `feat/feature-shop-battle-pass-unlock`: 034's `recharge battle-pass` and 035's `BATTLE_PASS`
  product kind reach `grant_product(Product::BattlePass)`. Gate passed; the in-game check is
  unticked, not run.
- [11-22-2026] (16:46:28) Design: `[game.shop] rotate_anchor` parsed at config load and inserted
  by the game's world preset as `ShopRules` (As built); the purchase reported as official
  `PlayerBuyShopEvent` to the four shop watchers (Shop: watcher reports), replacing the dropped
  `report(BuyShopGoods, goods_id, count)`. Material type rows stay unmatched until 017 reads the
  type codes; 53 and 57 are client values.
- [11-23-2026] (02:52:42) Built as designed, the tests seen failing on `todo!()` stubs first:
  `[game.shop] rotate_anchor` read at config load into the preset's `ShopRules`, and
  `shop/watchers.rs` reporting each purchase to the four shop watchers from `apply_buy`. fmt,
  clippy and the shop, watcher and game tests pass, the 7.2 pack tests included. The three
  in-game checks are recorded unticked.
- [11-23-2026] (04:26:27) Tester FAIL on `d98c9f692` (season 1, schedule 7200, set while logged
  in): the pass opened but the level page was blank and the UI stopped answering. Root cause: the
  7.2 reward plans (Battle pass, Reward plans), which the schedule never carries because the v72
  numbering drops `BattlePassSchedule` field 2. Schedule row 7200 and its 7.2 level and reward
  rows are present in the pack, and the fields sent match official `BattlePassSchedule::toClient`
  except `product_info`, which Grasscutter also leaves out without an empty track. Not built:
  the fields need the proto repository, two of them the 7.2 client, the default plan official
  data (`079#battle-pass-reward-plans`). The same run logged an undecodable cmd 21064 with field
  6 = 7200 as the pass opened, AstaPS's 7.2 `SetBattlePassViewedReq`, so the viewed flag can be
  wired once the proto repository maps it.
- [11-23-2026] (04:42:04) Reward plans built test first (the golden and unit tests seen failing
  before the regeneration and the implementation): the proto repository names
  `BattlePassRewardPlanOption`, `BattlePassSchedule.reward_plan_option_list` and the notifies'
  `battle_pass_plan` from the 7.2 version dump, and maps `SetBattlePassViewedReq` to 21064 from
  the client's packet; every schedule sends five options of plan 1 (agent pick). Not built:
  `BattlePassSetRewardPlanReq`/`Rsp` (cmd ids only in the single-file export). The in-game
  checks are unticked.
- [11-23-2026] (04:59:41) Built the crystals on `feat/feature-shop-crystal-products`, official
  `takeMcoinProduct` and `takeCardProduct`: crystal products pay `mcoinNum` plus `mcoinFirst` on a
  config id's first purchase and `mcoinNonFirst` after, counted in the recharge save; a card pays
  its `mcoinBase`, and past `totalLimitDays` its `replaceMcoinNum` instead of days; the mall lists
  the mcoin amounts and purchase counts. Crystals go through 055's new `add_mcoin`. Tests seen
  failing on `todo!()` stubs first; fmt, clippy and the player-core, resources, feature-shop and
  game tests pass. The two in-game checks are unticked, not run. Not built: official's purchase
  count reset at `McoinProductRefreshTime`.
- [11-23-2026] (06:10:36) M8 plan tick sweep against main: every buildable task is ticked; the
  reward plan request stays blocked on its 7.2 cmd ids and the open question. Added a task for
  official's crystal product purchase count reset (`refreshProductLimit`), which the crystal
  products change left out.
- [11-23-2026] (05:16:48) Client recovery on `fix/proto-v72-client-recovered-ids`, static analysis
  of the 7.2 client, report only. The battle pass schedule's reward plan options: the
  `BattlePassAllDataNotify` handler copies each option into a 12-byte record on the schedule model
  (the uint32 at 7, the bool at 3 and the plan at 11) and no client code outside the UI reads them,
  so what 7 and 3 mean was not recovered. The plan at 11 carries the same 7.2 field name as
  `BattlePassSetRewardPlanReq`'s plan at 7 and its reply's at 3. That pair is 7.2-only and base has
  neither message, so neither is mapped: the request is 25062 with a uint32 at 7 and a bool at 10;
  the reply is 3808, whose handler reads a retcode, a bool that fires one UI event and a repeated
  uint32 it splits into tier entries for another; their field numbers were not read from its parser.
- [11-23-2026] (06:08:27) Integration I and J review fixes on `fix/game-integration-ij-review`:
  `refreshProductLimit` clears the mcoin purchase counts once `CONST_VALUE_PRODUCT_PARAM` slot 4
  passes (saved as `RechargeCompBin.mcoin_refreshed_ms`, field 3), every grant first pays the
  day's unclaimed card primogems as `processOrder`, and `OrderFinishNotify.add_mcoin` carries the
  crystals. The battle pass plan findings stay as built: nothing recovered says what the
  notifies' own `battle_pass_plan` or the option count means, and 50 levels make five tiers of
  ten as plausible as four plans. The new tests were seen failing on `todo!()` stubs first; fmt,
  workspace clippy and the feature-shop and game tests pass.
- [11-23-2026] (06:58:00) Built on `feat/proto-base-escoffier-and-reward-plan`, tests seen failing on a `todo!()` stub
  first: `BattlePassSetRewardPlanReq` gives every tier the plan (AstaPS's handling; the request
  names no tier), saved per tier in `BattlePassCompBin.reward_plans` (14) and sent back in the
  schedule's options; plan 1 stays the default. Claims check the rows of the plans held, and a level
  paid under one plan is not paid again under another. Gate: fmt, workspace clippy, and the proto,
  transport, resources, feature-shop, player-watcher and game (all features) tests pass. The
  in-game check is unticked, not run.
- [11-23-2026] (07:40:11) Client recovery batch 3 on `fix/proto-v72-client-recovered-ids-3`:
  `TakeBattlePassMissionPointReq` (7.2 4994, `mission_id_list` 15) and `RechargeReq` (7.2 7780,
  `card_product` 4, `concert_product` 6, `mcoin_product` 11) are mapped, so the mission point
  claim and the crystal top-up choice the tester logged reach their handlers on 7.2.
  `play_product` stays unmapped (two 7.2 fields have its shape). `BattlePassSetRewardPlanRsp`'s
  5, 9 and 3 are now read from the client: its handler shows a non-zero `retcode` as an error,
  else, when the bool at 15 is set, fires one event and skips the tier list, else splits the
  tiers at 5. It never reads the plan at 3 or the bool at 12. Base has neither bool; what 15
  means is open (Open questions).
- [11-23-2026] (07:45:48) Integration L review fixes on `fix/game-integration-l-review`: an
  unchosen tier holds the schedule row's `levelRewardIndexId` in the options and the claims alike
  (schedules 2000 to 4800 told plan 1 but paid only their own index before), a level's track pays
  at most one plan's list (a shared reward of the new plan still pays), the plan reply now goes
  out before the schedule notify as AstaPS sends it, and `grant_product` refuses an unknown
  product before the mcoin count clear and the card primogems, as `processOrder`. The
  `BattlePassSetRewardPlanRsp` bool the 7.2 client reads is the proto repository's. Tests seen
  failing on `todo!()` stubs first; fmt, workspace clippy and the resources, feature-shop,
  player-core, player-quest, feature-activity and game (all features) tests pass.
- [11-23-2026] (07:04:18) Designed on `feat/resources-reward-plan-and-death-zone-overlays`
  (Battle pass, Reward plans): a schedule's `Server/BattlePassRewardPlan.json` row, read by 017,
  sends its options and its `plan` in both notifies and pays claims from its plans until one is
  chosen; a schedule without a row is unchanged. Tests written against `todo!()` stubs; not yet
  compiled.
- [11-23-2026] (07:34:19) Built as designed, the three new tests seen failing on `todo!()` stubs
  first. Gate: fmt and workspace clippy pass; the resources, feature-shop, feature-exploration,
  script-feature-exploration and game (all features) tests pass. The in-game check is unticked,
  not run.
- [11-23-2026] (07:39:14) Tester fixes on `fix/feature-shop-activity-tester-findings` (run on
  `5266f4c5d`): a season set while online sent no battle pass packet, and a login now and then
  had no season. Both came from the refresh notifying only a changed pass: the login burst can
  run before the world's off-task calendar fetch lands, and a season removed and set again under
  the same id changes nothing, so the client kept the empty schedule until a relog. Every
  notifying refresh now sends `BattlePassCurScheduleUpdateNotify`, changed or not, as official
  `tryRefreshSchedule`; the calendar landing after the burst then shows the pass. The three new
  tests were seen failing without the fix. Gate: fmt, workspace clippy with `-D warnings`, and the
  feature-shop, feature-activity and game (all features) tests pass. The two in-game checks are
  unticked, not run.
- [11-23-2026] (08:54:38) Integration N review fixes on `fix/game-integration-n-review`:
  `BattlePassSetRewardPlanReq` stored the plan on tiers 1 to 5 and the schedule looked it up by each
  option's `option_value`, so a plan row whose options are not 1 to 5 drew and paid the row's plan
  forever; the choice now goes to the option values the schedule offers and the reply lists them.
  `row_plans`, `claimable_plans` and `plan_on_tier` are gone: the claims read `reward_plan_options`.
  The notifies' `battle_pass_plan` keeps the row's `plan` after a choice (unknown, 079). A
  calendar fetch, which every spawn makes, sent every unchanged pass in the world a schedule notify;
  only one that moves the running season does now. A mission point claim taking nothing now sends
  the schedule notify before `FAIL`, as official `takeMissionPoint`. Tests:
  `a_chosen_plan_lands_on_the_option_values_the_plan_row_offers` (replacing
  `a_chosen_plan_wins_over_the_plan_rows_option`, the test row's options now 10 and 20),
  `a_mission_point_claim_taking_nothing_still_resends_the_schedule`,
  `a_calendar_fetch_that_moves_no_season_sends_an_unchanged_pass_nothing`, each seen failing against
  `todo!()` stubs first. Gate: fmt, workspace clippy with `-D warnings`, and the transport,
  resources, feature-shop, feature-gcg, multi, world-gadget, feature-exploration and game (all
  features) tests pass. The two new in-game checks are unticked, not run.
- [11-23-2026] (08:50:16) Client recovery batch 4 on `fix/proto-v72-client-recovered-ids-4`:
  `RechargeReq`'s `play_product` is 7.2 field 2 (product id 1, price tier 2, schedule id 3), so a
  battle pass purchase reaches the handler on 7.2. Its sender reads the schedule id from the battle
  pass module and matches the 7.0 client's sender for the battle pass shop page. The other message
  of that shape, at 12, is built by a newer battle pass purchase page that base has no field for; it
  stays unmapped. The in-game check is recorded in the v72 `INDEX.md`, not run.
- [11-23-2026] (09:48:51) Tester fixes on `fix/feature-shop-tester4-findings` (run on
  `03a4ce4fd`): after level 1's plan 1 free reward and a switch to plan 2, the 7.2 client drew a
  red dot on level 1's plan 2 free reward that the one-plan rule refused with `FAIL`, so it never
  cleared. AstaPS, the reference for plans, keys taken rewards by reward id and pays any plan's
  row, so the one-plan rule (an agent pick) is gone and the dot and the claim agree. The crystal
  top-up answered `FAIL` and the client showed nothing; official `onRecharge` answers a closed
  recharge system with `FEATURE_CLOSED` (142) before reading the product, which `RechargeReq` now
  sends. The three rewritten tests were seen failing against the old rules first. Gate: fmt,
  workspace clippy with `-D warnings` and workspace tests pass. The three new or changed in-game
  checks and the unticked plan 2 claim check are not run.
- [11-23-2026] (10:07:25) Integration O review fixes on `fix/game-integration-o-review`: a chosen
  reward plan is keyed by tier, the offered option's 1-based position, not `option_value`, which a
  7.2 plan row can repeat or leave 0; the reply lists tiers 1 to n. Saves keyed 1 to 5 still match,
  and no pack ships a plan row, so no save holds `option_value` keys to migrate. The notifies'
  `battle_pass_plan` stays the row's `plan` after a choice: AstaPS never writes that field, so
  nothing says it follows the choice. Tests:
  `a_chosen_plan_lands_on_each_option_of_the_plan_row_by_position` (replacing
  `a_chosen_plan_lands_on_the_option_values_the_plan_row_offers`),
  `a_choice_saved_on_tiers_one_to_five_draws_on_every_option_of_a_plan_row`. Each seen failing
  against the old behaviour first; gate: fmt, workspace clippy with `-D warnings` and workspace
  tests pass. In-game checks recorded, not run.
- [11-23-2026] (11:13:30) Client recovery batch 5 on `fix/proto-v72-client-recovered-ids-5` (009,
  report only): the 7.2 `RechargeRsp` handler closes the waiting overlay on any non-zero retcode,
  then either shows a fixed dialog (when the page set one of two flags) or hands the retcode to the
  client's generic retcode display, the same call other replies use; 142 gets no special case. Only
  661 is singled out (it skips the purchase state reset). What the generic display shows for 142
  depends on the client's retcode text table and was not read.
- [11-23-2026] (11:44:36) Integration P review fixes on `fix/feature-shop-integration-p-review`: dropping the
  one-plan rule paid every level once per plan, so cycling the four 7.2 plans paid each plan's
  fates and primogems again; a plan row offering two plans paid a level twice with no switch. The
  rule is back, and `reward_taken_list` now also lists every plan's reward of a taken level's
  track that the rule refuses, so the switched plan shows the level claimed with no red dot (agent
  pick, banked for the human; no save change, so a relog and an older save behave alike). A
  choice saved under a plan row's `option_value`s is accepted as lost: no shipped pack has a row.
  Six tests replace `a_level_taken_under_one_plan_pays_the_new_plans_reward_after_a_switch` and
  `a_switched_plan_pays_its_own_paid_list_but_not_a_shared_reward_twice`, seen failing on
  `todo!()` stubs first. Gate: fmt, workspace clippy with `-D warnings` and workspace tests pass.
  In-game checks recorded, not run.
- [11-23-2026] (12:53:28) A refused top-up answers `RechargeRsp` retcode 661 instead of
  `FEATURE_CLOSED` (142): 661 is the one code the 7.2 client's handler singles out. Deviation
  from official 3.4, recorded in the `RechargeReq` design line. The types crate gains
  `Retcode::RESIN_EXCEED_LIMIT` (661, its base protocol name); `recharge.rs` names it
  `REFUSED_TOP_UP`. Test: `a_recharge_is_refused_with_the_code_the_7_2_top_up_singles_out`. The
  top-up in-game check is reworded (overlay closes, page still answers, message for 661
  recorded), not run.
- [11-23-2026] (13:20:41) Client recovery batch 6 (009): `GetBattlePassProductReq` is 7.2 21283
  (`battle_pass_product_play_type` 12) and `BuyBattlePassLevelReq`, now base command 1782, is
  4815 (`buy_level` 13), both from the client's getters and writers and the in-game lead's logged
  packets. `on_buy_level` registers the level purchase over `buy_levels`. The product reply still
  has no product id or price tier, so the purchase page may still show no price; the in-game
  checks are recorded in the v72 `INDEX.md` and this crate's index, not run.
- [11-23-2026] (14:15:39) Client recovery batch 7 (009), read from the 7.2 client:
  - Reward plan options: `option_value` is a level band (1 to 5, ten levels each), not a tier;
    design text above updated. The in-game R01 row with options `(10, 10, 0)` is a synthetic test
    row: no 7.2 band is 10 or 0, so every option adds nothing and the track is empty, which is the
    symptom; no wire or handler change is needed. Not built (needs a design line
    here and in 017): reading the band column so a plan row whose `optionValue` is not a band
    fails the load, and the claim rule's "level ranges of the tiers are unrecovered", now
    settled (a level's plan is the plan of the option whose band holds it). Why "Change Reward"
    stays dead on an empty track was not traced; the plan page sends
    `BattlePassSetRewardPlanReq` only after three picks.
  - Price: `GetBattlePassProductRsp` (20634) already maps `product_id` (4) and `price_tier` (9),
    which `on_get_product` leaves empty. On the reply the 7.2 client checks the retcode, then the
    purchase page looks the product id up in the product id table and its play detail and starts
    the payment. The price it shows comes from the sdk price list by product id, which the client
    fills from `PlayerRechargeDataNotify.product_price_tier_list`. For a price, the server must
    send the battle pass product ids in the schedule's `product_info` (7.2 has five strings there;
    v72 maps only the normal 7 and upgrade 1 ids), list those ids with their tiers in
    `product_price_tier_list` (today only the mcoin and card products), have sdk's
    `listPriceTier` name those tiers (today only the mcoin and card tiers), and fill
    `product_id` and `price_tier` in the product reply. The pack holds the rows
    (`ProductIdConfigData`'s battle pass ids, `ProductPlayDetailConfigData` 201 to 203 with tiers
    10, 20 and 12). Not built here; the purchase itself stays `FEATURE_CLOSED`.
- [11-23-2026] (16:12:55) Integration R review fixes on `fix/game-integration-r-review`: `buy_levels`
  answers a season without its schedule row `BATTLE_PASS_NO_SCHEDULE` and a level count past `u32`
  `BATTLE_PASS_LEVEL_OVERFLOW`, as official. The feature switch check (142) is not built: no
  feature switch exists. Tests written before the code; failed first and passed the gate.
- [11-23-2026] (16:45:00) `fix/world-home-batch7-follow-ups`, batch 7's battle pass follow-ups:
  - Plan rows: 017 reads `BattlePassLevelExcelConfigData`'s band column (`DFNKAOGBKEB`) as
    `BattlePassLevelRow::band`, and `attach_reward_plans` fails a row whose `optionValue` is no
    band (0 included). Test `an_option_value_that_is_no_level_band_fails_the_load`. The R01 plan
    row check on this crate's index is reworded to a banded row; a pack still carrying the R01 row
    (10, 10, 0) now fails to load until that row lists bands.
  - Price: 017 loads `ProductPlayDetailConfigData` (`ProductPlayRow`, `ProductPlayType`,
    `play_product`, `battle_pass_products`). The schedule's `product_info` names the normal,
    extra and upgrade products (7.2's other three strings are unmapped, so only normal and
    upgrade reach the client), `PlayerRechargeDataNotify` lists the three products' tiers,
    `GetBattlePassProductRsp` answers the play type's product id and tier, and sdk's
    `listPriceTier` names `Tier_10`, `Tier_12` and `Tier_20`. The request's play type codes are
    official 3.4's, not read from the 7.2 client; the discount types' `Tier_bp_*` tiers have no
    USD price and are left out. `checkCanBuyBattlePass` is not built. Tests
    `the_product_request_answers_the_play_types_product_and_tier`,
    `the_schedule_names_the_normal_and_upgrade_products` and two 017 tests, seen failing on
    `todo!()` stubs first; the recharge data test's new rows had no stub behind them, so it was
    not seen failing. In-game check for the pass price recorded, not run.
  - Not built: the claim rule's per-band plan (a level's plan is the plan of the option whose band
    holds it); the claims still pay from any plan the options are drawn with.
- [11-23-2026] (17:40:55) Free recharge on `feat/feature-shop-free-recharge`, the project owner's
  decision replacing "refuse every top-up with 661": `[game.shop] free_recharge` (on by default;
  the example config and the wiki configuration page document it) makes `RechargeReq` run
  official `onRecharge`'s checks, answer with the product id, then grant the order through
  `grant_product` as official `processOrder` would after payment. New: `Product::Play` (official
  `takePlayProduct`: the Gnostic Hymn's paid track, the Chorus and the upgrade with
  `extraPaidAddPoint` points and the `extraPaidRewardId` reward), `BattlePass::extra_taken`
  (saved as `BattlePassCompBin` field 15, sent as `is_extra_paid_reward_taken`),
  `Retcode::BATTLE_PASS_HAS_BUYED` (1542), 017's `extra_paid_reward_id`, `extra_paid_add_point`
  and `ShopTables::config_id`. Off, the 661 refusal stays. Not built: the sdk payment the 7.2
  client may start after a successful reply (not recovered), the gacha ticket, Beyond and
  `RechargeReq` field 12 products (no mapped field), the 7.2 discount play types (no 3.4
  behaviour), concert products (empty table, none loaded) and the platform packages and gift
  cards (not bought through `RechargeReq`). The eight new top-up tests were seen failing against
  `todo!()` stubs of `check_order` and `purchase::buy`; the switch-off test covers unchanged
  behaviour and the config default test was not run against a stub. Gate: fmt, workspace clippy
  with `-D warnings` and workspace tests pass. In-game checks recorded, not run.
- [11-23-2026] (21:30:00) Battle pass purchase page (in-game T2-1) on
  `fix/feature-shop-battle-pass-purchase-page`, design, read from the 7.2 client:
  - Prices: the purchase page prices its two cards only once every one of the five product ids
    in the schedule's `product_info` has an sdk price (normal, extra, upgrade, normal discount,
    extra discount); one missing id keeps both cards on the hourglass and sends nothing. v72
    mapped two of them, swapped: the client reads normal at 1, upgrade at 7, extra at 5, the extra
    discount at 4 and the normal discount at 8. Build: base `BattlePassProduct` gains
    `normal_discount_product_id` (4) and `extra_discount_product_id` (5) and v72 maps all five;
    017's `ProductPlayType` names the two discount types (`BattlePassNormalDiscount`,
    `BattlePassExtraDiscount`; no request code recovered, so `from_code` and `code` leave them
    out and a purchase of one is still `FAIL`); `battle_pass_products` takes them, so
    `PlayerRechargeDataNotify` lists their tiers and 024's `listPriceTier` prices `Tier_bp_N` on
    the `Tier_N` ladder (agent pick: the USD price of the `bp` tiers is not recovered).
  - Close: on `BattlePassBuySuccNotify` for play types 1, 2, 4 and 5 the page opens a result
    dialog (the item popup when `item_list` has items) and closes when that dialog closes; the
    upgrade (3) redraws it with the Chorus bought. v72 now maps `product_play_type` (2) and `add_point`
    (5), which never reached the client before.
  - Paid on this platform: the client tests `paid_platform_flags & (1 << category)` (category 2
    on PS4 and PS5, 1 elsewhere, official `getPlatformFlag`), a bit official
    `unlockPaidBattlePass` sets. v72 maps `paid_platform_flags` at 7 and `cur_cycle_points` at
    14. The schedule sends flag 2 on a paid track, 0 on a free one (agent pick: no platform is
    kept per player, and the 7.2 PC client is the one client).
  - `OrderFinishNotify`: official `processOrder` puts the Welkin's days left on every order but
    packages and gift cards, so a battle pass order keeps them; no change, a test pins it.
  - Tests: v72 goldens for the schedule and the purchase notify; `product_info` names all five
    products; the paid flag follows the track; the recharge data lists the discount products;
    017 parses the discount types; 024 prices `Tier_bp_5` and lists it beside `Tier_5`; a play
    order carries the Welkin's days. In-game checks reworded on this crate's index.
- [11-24-2026] (08:40:00) In-game L4-5 on `fix/game-ingame-lead4-fails-2`: the first login after
  the daily reset sent yesterday's missions in `BattlePassAllDataNotify`, then the new day in an
  update. The player's world had unloaded, so the login started a new one whose off-task calendar
  fetch landed after the burst, and the `Login` refresh ran against no windows. Official
  `onLogin` refreshes before `notifyAllData` against a region-wide schedule. The game now keeps
  its newest fetched calendar (`LatestCalendar`, also fetched once at start) and a world applies
  it at once when its own is older, so the login refresh sees the season. Tests seen failing on
  `todo!()` stubs first. In-game check on the game crate's `INDEX.md`, not run.
- [11-25-2026] (12:10:00) In-game B-8 on `fix/game-city-shop-and-fall-shield`: "Browse items."
  at Marjorie (shop 201) answered "undergoing renovations" and sent no `GetShopReq`, with open
  state 1002 on and quest 31101 finished. The gate is client talk data, not a shop notify: NPC
  1435's 7.2 talk 41707 (the shop) begins on open state 1002 and quest 35901 finished, single
  player only, while talk 6143501 (the renovation line) begins while 35901 is not received or
  unfinished, so the test account had not finished it. 35901 is hidden (main 359), accepted
  once hidden quest 35725 finishes. Official 3.4 sends nothing for shops at
  login, and its `isShopOpen` on `GetShopReq` checks no quest (feature switch, activity
  schedule, open state), so no code changed; the two in-game checks name 35901 as their
  precondition.
- [11-25-2026] (04:45:39) On `fix/player-core-daily-roll-future-stamp`: a battle pass
  `weekly_refresh` later than now (034's admin clock went back) restarts the cross watchers like a
  new week. Test seen failing first. Gate: fmt, workspace clippy with `-D warnings` and workspace
  tests pass.
- [11-25-2026] (12:46:53) In-game B-21 on `fix/feature-shop-gnostic-hymn-page`, read from the
  7.2 client:
  - Cutscene: the pass's open path plays the season cutscene while the notifies' own bool (7.2
    `BattlePassAllDataNotify` 13, `BattlePassCurScheduleUpdateNotify` 15, the dump name of the
    schedule's `is_viewed`) is false, and opens the level page only when it and the schedule's
    `is_viewed` are both true. Base names the notifies' `unknown_01` `is_viewed`, v72 maps it, and
    both notifies send the schedule's `viewed`. Test seen failing first.
  - "Unlock Gnostic Hymn": the level tab shows it whenever payment is not a closed feature, paid
    or not, so it stays after the Hymn; no server change. The bought Hymn card sends nothing.
  - Page close: official sends the Hymn's purchase notify with no items and play type 1, as here;
    the client then opens a result dialog whose close closes the page. Why it stayed open is not
    recovered (a dialog that failed to open, or a client flag skipping it); no server change.
  - Not mapped: the schedule's bool at 8 (the level page opens a dialog on it) and the notifies'
    second bool (8 and 10); their meaning is not recovered.
- [11-25-2026] (10:55:00) Second report of Marjorie's renovation line, on
  `fix/game-souvenir-shop-talk`: on build 20218308f "Browse items." sent `NpcTalkReq` 6143501
  after the base talk 40192, before and after world quest 20504's talk 2050403 finished, and no
  `GetShopReq`. Same cause as the 12:10 entry: the account has no quest 359 at all, since its
  prologue stops at 35100, so 357 never starts, 35725 never finishes and 35901 is never accepted.
  Talk 6143501 begins on 35901 not received, and the shop talks 41707 and 6143505 need it
  finished. Quest 20504 touches neither. Official 3.4 accepts 35901 on 35725 finished and
  finishes it on `FINISH_PLOT` 35901 or the progress 359011 that sub quest 30904's begin exec
  adds; both are built here. The earlier same-day shop open on this account came from talk
  2050401's own dialog. An account with 35901 finished (09:14 run) sent 40192, then 41707,
  then `GetShopReq` with shop type 1002: the wire carries the goods' shop type 1002, not the
  `ShopExcel` id 201 the "Browse items." check above names. No code changed; PRO-120 gets the
  check.
- [11-25-2026] (16:00:00) On `feat/feature-codex-and-home-costume-entry`: `BatchBuyGoodsReq`
  mapped in the 7.2 protocol (1447, list 11, shop type 13; client recovery in 009), so FEA-38's
  handler is reachable. No shop code changed. The 7.2 Beyond exchange shop's coin buy uses the
  same request and is refused by the official shop check (open question). In-game checks under
  FEA-38 and PRO-297, not run.
- [11-25-2026] (14:54:27) FEA-40 built for the 3.4 codes: 017's `MaterialType` reads every 3.4
  name with its code, and a shop row naming material types counts a bought material of a listed
  type (achievement 81138, fishing rods, and the card game rows naming 42). Rows naming 53 and 57
  stay at zero until the 7.2 client's codes for the post-3.4 names are recovered.
- [11-25-2026] (15:05:41) `BatchBuyGoodsReq` takes shop 103000 as well as 2000
  (`fix/game-template-mail-content`, open question decided), test first; in-game check under
  FEA-38, not run.
- [11-25-2026] (19:00:47) L11-8 on `fix/feature-shop-card-daily-rewind`: a Welkin daily reward
  taken at `time shift +1d` paid again after `time reset` and a relog the same real day, and the
  days left went 26 back to 27, since `isSameDay` and `getRemainRewardDays` compare the stamp's
  day for equality. `card_daily_reward` now treats a `last_reward` day at or after today as
  claimed, and `remain_days` counts from the later of today and the day after `last_reward`.
  Needs no `WallClockRewound` handler, as the stamp is left as saved. Tests seen failing first;
  in-game check under FEA-63, not run.
- [11-25-2026] (19:40:00) on `fix/game-clock-shift-time-notify`: the L11-8 follow-up. `refresh_missions` replaced the
  daily missions whenever `last_refresh` was not today's day, so a refresh stamped at a later clock
  (the wall clock set back since) refreshed them again and their points could be taken twice.
  A `last_refresh` day at or after today now counts as refreshed, as `card_daily_reward` does.
  Test `a_daily_refresh_at_a_later_clock_holds_through_that_day_after_a_rewind`, seen failing
  first; gate green. `refresh::same_day` lost its last caller and is removed.
- [11-25-2026] (20:40:00) on `fix/clock-rewind-weekly-and-fish-refresh`: the weekly side of the L11-8 rule. A `weekly_refresh`
  later than now no longer restarts the cross watchers (the 04:45:39 entry's rule, from before the
  later clock rule): the stamp holds through its own week, as the daily refresh holds through its
  day, so a `time reset` after a `time shift` into a later week never restarts them or lets their
  points be taken twice. Test
  `a_weekly_refresh_at_a_later_clock_holds_the_cross_watchers_through_that_week` replaces
  `a_weekly_refresh_stamped_in_a_later_week_is_stale_and_restarts_the_cross_watchers`, seen failing
  first. In-game check under FEA-46, not run.
- [11-25-2026] (22:30:00) on `fix/world-gadget-env-zone-later-day`: the goods side of the later
  clock rule. `same_cycle` compared the purchase's cycle with now's for equality, so a `time reset`
  after a `time shift` into a later cycle cleared a goods row's bought count and let its buy limit
  be bought twice. It is `still_counts` now: a purchase in a later cycle holds through it.
  Test `a_purchase_in_a_later_cycle_holds_through_that_cycle_after_a_rewind`, seen failing first.
  In-game check under FEA-34, not run.
- [11-25-2026] (22:36:09) Activity shop sheets (`feat/world-platform-rot-round-and-activity-sheets`,
  FEA-41), official 3.4 `onGetActivityShopSheetInfoReq`: 017 reads
  `ActivityShopOverallExcelConfigData` (by schedule, its shop type as a code) and
  `ActivityShopSheetExcelConfigData` (`open_day`, official `rewriteSheetConfig`: day 1, or the last
  `ACTIVITY_SHOP_SHEET_COND_TIME_EQUAL_GREATER` cond's first param). `shop/sheets.rs` answers with
  the sheets of the shop's first opening schedule (official `findOpeningActivityScheduleId`,
  `isScheduleBeginning`), each from `getBeginTimeByOpenDay` of its open day to the schedule end;
  an activity shop with no opening schedule is 706, as official `isShopOpen` says, and a shop no
  schedule sells for is `FAIL`. Schedule windows come from `ScheduleReads`, which the game's shop
  glue fills from 062's `ActivityCalendar` (the entry's times, its open conds unread); a world
  without feature-activity opens no activity shop. Not built: the activity clause of official
  `isShopOpen` in `GetShopReq` and `BuyGoodsReq`, and the goods' `secondary_sheet_id` display
  check (`isActivityGoodsDisplaySatisfied`). The 7.2 client still has no command id for the
  request, so nothing reaches the handler. Tests seen failing on `todo!()` first: resources
  `a_sheet_opens_on_its_last_time_cond_s_day_and_on_day_one_without_one`; feature-shop
  `an_opening_activity_shop_lists_its_sheets_from_their_open_day_to_the_schedule_end`,
  `an_activity_shop_with_no_opening_schedule_is_not_open` and
  `a_shop_that_sells_for_no_activity_schedule_has_no_sheets`. Also resources
  `an_activity_shop_row_reads_its_shop_type_as_a_code` and the pack test
  `the_real_pack_activity_shop_sheets_match_the_7_2_data` (run on a 7.2 pack). In-game check
  under FEA-41, blocked on the request's 7.2 command id.
- [11-25-2026] (23:16:45) on `fix/player-core-daily-reset-later-clock`: `apply_buy` stamped `last_buy` with now,
  so a goods row bought in a later cycle and again at a rewound clock lost the later cycle and
  its count reset once the clock came back to it. It keeps the later of the old `last_buy` and
  now (054's later clock rule, q151). Test
  `a_buy_at_a_rewound_clock_counts_for_the_later_cycle_it_holds`, seen failing first.
- [11-25-2026] (23:43:43) Activity shop follow-ups (`feat/feature-shop-activity-open-and-sheet-goods`,
  FEA-41, FEA-354), design under "Shop: activity shops": `check_shop_open` refuses an activity
  shop with no opening schedule with 706 before its shop row (official `isShopOpen`'s activity
  clause), so `GetShopReq`, `BuyGoodsReq`, the recommend tab and the sheet request all answer it;
  `sheet_gate` hides goods whose sheet is neither open nor an ahead preview (official
  `isActivityGoodsDisplaySatisfied`, through `GoodsCtx::sheet_shown`) and `check_buy` answers
  `FAIL` for goods whose sheet is not open (official `checkBuyActivityGoods`). Sheet conds are
  ANDed (no 7.2 row names a `condComb`); a `TIME_EQUAL_GREATER` cond holds from
  `begin_secs_by_open_day` of its day on the opening schedule, and any other kind never holds, so
  7.2's sheet 42 (an `ALCHEMY_SIM_PHASE` cond) stays shut. 017 reads `isAheadPreview`.
  `begin_secs_by_open_day` moved to player-core's `basic::daily`, shared with feature-activity.
  The 7.2 command id of `GetActivityShopSheetInfoReq` is 26076 (shop type at 1), read from the 7.2
  client's activity shop page sender; FEA-41's in-game check is no longer blocked. Tests seen
  failing first: feature-shop `an_activity_shop_with_no_opening_schedule_refuses_get_shop_and_buy`,
  `an_activity_shop_lists_goods_of_open_and_previewed_sheets`,
  `goods_of_a_sheet_not_yet_open_are_not_sold_until_its_day`; resources
  `a_sheet_reads_its_ahead_preview_flag`; proto-v72
  `v72_get_activity_shop_sheet_info_req_is_26076_with_the_shop_type_at_1` (written after the
  mapping). Not built: the 7.2 `ShopGoods.secondary_sheet_id` stays unmapped (PRO-120), quest and
  sea lamp sheet conds (no 7.2 sheet uses them). In-game checks under FEA-41, FEA-354 and PRO-302,
  not run.
- [11-26-2026] (06:53:09) On `fix/resources-post-34-enum-codes`: the 7.2 client's codes for the material types after 3.4
  (017), so the shop watcher rows naming 53 (achievement 82209, photograph poses) and 57
  (80373 to 80375, music game book themes) count; FEA-40 is built. The 16 shop type names 7.2
  shops use that the type table lacked now read with the client's codes (FEA-355). The two
  resources pin tests were seen failing first; the feature-shop test was rewritten for the new
  reading. In-game checks under FEA-40 and FEA-355, not run.
- [11-28-2026] (07:47:58) Coverage sweep of the 26 open items against main
  (`docs/plan-sweep-064-063-035`). No item is a GAP, so no code changed.
  - DONE, rows naming 53 and 57: built 11-26-2026 (FEA-40); feature-shop `shop/watchers.rs`
    `a_row_naming_post_3_4_material_types_counts_them_by_their_7_2_codes` and resources
    `excel/item.rs` `a_post_3_4_material_type_carries_the_7_2_client_s_code`.
  - STALE, the 25 open `**In-game:**` items of the Tests list (and its three ticked ones): copies
    of the checks `docs/CATALOGUE.md` holds under FEA-32 to FEA-65, where their state lives. The
    list now names the catalogue features.
- [11-30-2026] `feat/proto-v72-gaps` (FEA-53, mapping only): `BattlePassSetRewardPlanRsp` gains base
  `unknown_02` (7.2 12, the same field as the notifies' `unknown_02`, now mapped at 10 and 8) and
  `unknown_03` (15), 009 same date. Nothing sets either until 079 "Battle pass reward plans" says
  when official does.
- [12-01-2026] `feat/feature-shop-limit-strategy-discount` (FEA-375, FEA-376): the realm depot's
  `SHOP_PRECONDITION_HOME_LEVEL` goods and limit strategies, as official `checkPreconditionSatisfy`
  and `changeBuyLimitByLimitCondition` (design under "Shop: goods and limits"). 017 reads
  `preconditionParam` and `limitStrategyList` (the scrambled `limitNum` by its 7.2 key); the game
  installs `HomeReads` from the home feature's trust rank. Before this every realm depot goods
  was hidden as an unknown precondition. Tests seen failing first: feature-shop
  `a_realm_depot_limit_is_raised_once_the_trust_rank_reaches_its_strategy`,
  `a_limit_strategy_outside_the_realm_depot_is_not_applied`,
  `a_strategy_with_no_trust_rank_cond_always_holds_and_a_lower_one_keeps_the_limit`,
  `a_home_level_precondition_needs_the_trust_rank`,
  `a_realm_depot_goods_sells_from_its_trust_rank_and_past_its_base_limit_at_the_raised_one`;
  resources `a_7_2_realm_depot_row_reads_its_home_level_gates_and_scrambled_limit_num`. In-game
  checks under FEA-375 and FEA-376, not run.
- [12-01-2026] Same branch (FEA-377): pick-one goods, official `isNChooseOneBought` and
  `fillNChooseOneGoodsData` (design under "Shop: goods and limits"); 017 reads
  `chooseOneGroupId`. Tests seen failing first: feature-shop
  `a_pick_one_goods_closes_while_another_of_its_group_is_bought_this_cycle`,
  `a_pick_one_goods_once_bought_stays_closed_past_its_cycle`,
  `a_closed_pick_one_goods_shows_one_bought_and_none_left`,
  `a_pick_one_buy_answers_every_goods_of_its_group_and_closes_the_rest`. In-game check under
  FEA-377, not run and blocked on its goods' precondition.
- [12-01-2026] Same branch (FEA-378): the city reputation Mora discount, official
  `getShopScoinDiscountRate` and `getDiscountScoin` (design under "Shop: buying"); 017 reads
  `cityDiscountLevel` and `scoinDiscountRate`. Not built: the reputation open check (the cond
  reads the level only) and official `Shop.city_reputation_level`, which the 7.2 `Shop` message
  has no field for. Tests seen failing first: feature-shop
  `the_city_discount_takes_its_rate_and_rounds_down_to_a_multiple_of_5`,
  `a_discount_to_5_mora_or_less_or_a_rate_of_0_or_past_99_charges_the_whole_price`,
  `a_city_shop_lists_and_charges_its_reputation_discounted_mora_price`; resources
  `a_city_shop_row_reads_its_reputation_discount`. In-game check under FEA-378, not run.
- [12-01-2026] Same branch (FEA-379): `ShopSpecialKeysDataExcelConfigData`, the single buy
  limit official `fillShopGoodsData` sends (design under "Shop: goods and limits"); 017 loads the
  table as `ShopTables::special_keys`. Tests seen failing first: feature-shop
  `a_single_limit_is_capped_by_what_a_limited_goods_has_left`,
  `get_shop_sends_a_special_keys_goods_single_limit_capped_by_what_is_left`; resources
  `a_7_2_special_keys_row_reads_its_scrambled_single_limit`. In-game check under FEA-379, not run.
- [12-03-2026] FEA-377's waiting build on `feat/game-waiting-builds-a`: the treasure hunt region
  precondition `SHOP_PRECONDITION_DONE_TEASURE_HUNT_V4_REGION` (design under "Shop: goods and
  limits"), read through player-core's new `CondKind::TreasureHuntV4RegionDone`; 017 reads the
  precondition name. Not built: the treasure hunt V4 activity (5174) that would keep its regions
  and register the read, none on main, and its region groups are server data
  (`079#server-group-block-and-scene-lua`); until then 7.2's pick-one group 1003001 is listed and
  every buy refused. Tests seen failing first: feature-shop
  `a_treasure_hunt_region_precondition_needs_its_named_region_done`,
  `a_treasure_hunt_region_precondition_naming_no_region_is_never_met`; resources
  `a_7_2_pick_one_row_reads_its_treasure_hunt_region_precondition`. In-game checks under FEA-377,
  not run.
- [12-03-2026] On `feat/feature-activity-treasure-hunt-v4-regions`: 062's treasure hunt V4 kind
  keeps activity 5174's regions and registers `CondKind::TreasureHuntV4RegionDone`, so the pick-one
  group sells once region 6 is done. Its region groups are still not in the pack
  (`079#server-group-block-and-scene-lua`), so no region finishes in-game yet. In-game checks
  under FEA-377 and FEA-402, not run.
- [12-05-2026] On `fix/shop-bp-mail-release-audit`: the bought-out preconditions
  (`SHOP_PRECONDITION_SPECIFY`, `_REST`, `_SHEET_REST`), which hid the souvenir shops' Mora goods,
  and `ShopGoods.pre_goods_id_list` (design under "Shop: goods and limits"). Tests seen failing
  first. In-game check under FEA-404, not run.
- [12-05-2026] Same branch: `TakeBattlePassRewardReq` opens a selector chest claimed with an
  `option_idx` at once (official `takeBattlePassReward`; the 7.2 paid track's talent book and
  weapon chests), and its reply shows the pick; player-core's `selected_items` names it. Tests
  seen failing first. In-game check under FEA-50, not run.
- [12-05-2026] Review fixes: a claim with a pick checks room for it first (a full weapon bag
  refuses the claim instead of keeping the chest under a false popup); the reply shows what
  `consume` granted (`ItemEffect::Picked`) or the chest; `_SPECIFY` sends its scalar param. Tests
  seen failing first. FEA-50's ticked level 1 check unticked, as `on_take_reward` changed.
- [12-06-2026] `docs/client-recovery-12-06-2`: the card shop's entry read from the 7.2 client's
  Prince talks ("Card shop entry" under As built); FEA-38, PRO-297 and PRO-140's waiting lines
  become runnable steps.
- [12-06-2026] On `fix/world-home-gm-level` (B27): in the 7.2 client, the Beyond exchange shop
  page (103000) buys a row with `BuyGoodsReq`, not `BatchBuyGoodsReq`. The batch for 103000 stays
  the shop module's coin buy found statically; the page that sends it is not identified. FEA-38's
  103000 check now buys a row through the page; no server change.
- [12-06-2026] `feat/feature-activity-partials` (FEA-57): the reminder mail's template reward is
  checked before `mail_sent` is set, so a refused reward is retried at a later refresh, as
  official. Test seen failing first:
  `a_reminder_mail_whose_reward_is_refused_goes_out_at_a_later_refresh`. FEA-57's check is
  unticked for a rerun, not run.
- [12-09-2026] (03:01:21) `feat/player-core-item-use-ops` (FEA-430): the Gnostic Hymn item
  unlocks the paid track through `purchase.rs`'s `check_hymn_item` and `on_player_event`, which
  share `check_running` with `buy`. Tests: feature-shop
  `using_the_hymn_item_unlocks_the_paid_track_as_a_purchase` and
  `a_hymn_item_the_pass_cannot_take_is_refused_and_kept`. In-game: FEA-430, not run.
- [12-09-2026] (18:36:20) `fix/battle-pass-paid-display` (C-54 on PLT-295), read from the 7.2
  client: the battle pass page context sets the "Unlock Gnostic Hymn" button active on the level
  tab when closed function 23 is not listed, and reads nothing of the pass for it; its label is a
  fixed text. The schedule apply copies `unlock_status` (13) into the pass data, where "free" is
  `unlock_status == 1`, and keeps `paid_platform_flags` (7) on the module, where "paid on this
  platform" is `flags & (1 << category)`, category 2 on PS4 and PS5 and 1 elsewhere. The admin
  grant and the Hymn order share `unlock_paid`, which sends PAID and flag 2, so no server change;
  PLT-295's and ACC-219's checks now expect the Hymn badge's lock gone and a paid claim, as
  FEA-56's ticked console check does.
- [12-28-2026] `fix/feature-shop-gcg-level`: `SHOP_PRECONDITION_GCG_LEVEL` was an unknown
  precondition, so the card shop (2001, 2002) hid 996 goods: every golden card face, five backs or
  fields and all five Match Invitation Letter goods. It now holds from the Invokation level in slot
  0 of `preconditionParamList`, read through `CondKind::GcgLevel`; below it the goods show unsold,
  as for the trust rank. Tests seen failing first. In-game under FEA-438: buying a letter and a
  golden face passed on a 7.3 client at level 10, and the lock below a goods' level
  passed on 12-31-2026.
