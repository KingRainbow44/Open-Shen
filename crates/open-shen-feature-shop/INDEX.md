# Index of `open-shen-feature-shop/`

Shops, the battle pass and recharge (plan 064): goods limits and refresh cycles, rotating goods,
buying, battle pass seasons from operator calendar entries, and recharge products, bought for
free behind `[game.shop] free_recharge` or granted by admin.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.feature_shop`.
- `proto/save.proto`: Save messages `ShopCompBin`, `BattlePassCompBin` and `RechargeCompBin` with
  their records (`RechargeCompBin`: cards, mcoin purchase counts and their last clear); pinned by
  `proto/schema.lock`.
- `src/battle_pass/handlers.rs`: The login notify (rank 3000), the schedule and mission notifies,
  `TakeBattlePassMissionPointReq` (capped at the cycle point limit; the schedule notify even when
  nothing was taken), `TakeBeyondBattlePassMissionPointReq` and `TakeBeyondBattlePassRewardReq`
  (`FAIL`: no Beyond pass season runs), `TakeBattlePassRewardReq` (each option on its own, from
  the plans the schedule's options are drawn with, a level's track from one plan's list at most; the
  taken list marks every other plan's reward of a taken level's track taken; with a pick, room for
  each selector chest's pick is checked first and the chest used at once, the reply showing what it
  granted, or the chest itself when its use is refused),
  `SetBattlePassViewedReq` (both notifies' own `is_viewed` follows the schedule's),
  `BattlePassSetRewardPlanReq` (the plan goes to every tier the
  schedule offers, an option's 1-based position; the reply listing them, then the schedule
  notify),
  `GetBattlePassProductReq` (official `checkCanBuyBattlePass` first, a refusal's retcode with no
  product; then the play type's product id and price tier, official 3.4's play type codes), the
  schedule's `product_info`,
  `BuyBattlePassLevelReq` (`buy_levels`, official `tryBuyBattlePassLevel` retcodes: no schedule or
  no schedule row 1541, a level past the last or past `u32` 1543, zero levels `FAIL`),
  `unlock_paid` for the admin grant and the Gnostic Hymn order (official
  `normalUnlockPaidBattlePass`: the schedule notify, then the purchase notify with play type 1),
  the schedule's `is_extra_paid_reward_taken`, and `paid_platform_flags` 2 on a paid track;
  every schedule offers each tier's plan, the schedule row's `levelRewardIndexId` until one is
  chosen, or a `Server/BattlePassRewardPlan.json` row's options and plan (both notifies'
  `battle_pass_plan`), claims following that row's plans until one is chosen.
- `src/battle_pass/mod.rs`: `BattlePass` (`extra_taken`: the extra or upgrade product bought),
  `Track`, `RewardTag` and `MissionStatus`.
- `src/battle_pass/points.rs`: `add_points`, official `addPoint`: leftover points stay at the last
  level, which takes no more.
- `src/battle_pass/purchase.rs`: The battle pass products of a recharge order: `check_purchase`
  (official `checkCanBuyBattlePass`, no close lead) and `buy` (official `takePlayProduct`: the
  Gnostic Hymn's paid track; the Chorus and the upgrade add the extra points and reward), and the
  Gnostic Hymn item (`ITEM_USE_UNLOCK_PAID_BATTLE_PASS_NORMAL`): `check_hymn_item` refuses it as a
  purchase is refused, and its `ItemUsed` buys the normal track.
- `src/battle_pass/schedule.rs`: `season_now` (an open calendar entry first, else the pack's season),
  `BattlePass::runs_in` (which season a saved pass belongs to), `BattlePassWindows`, `RawSeasonEntry`,
  `apply_battle_pass_windows`, `cycle_at`, and the season and mission refresh on login, daily
  refresh, open state 1300 opening and every window change, none before the first calendar;
  the daily refresh, the open state and a calendar that moves the running season send the
  schedule whether the pass changed or not, any other calendar only a changed pass; a
  closed season leaves the pass alone, cross watchers restart weekly, missions are watchers re-added on
  spawn, and the reminder mail.
- `src/lib.rs`: `PLUGIN` (`feature-shop`), its registrations and the burst rank pins.
- `src/proto.rs`: The generated save messages and the schema lock test.
- `src/recharge.rs`: `Product`, `grant_product` (an unknown product refused before anything
  else, then official `processOrder`'s purchase count clear
  at `CONST_VALUE_PRODUCT_PARAM` slot 4 and the day's card primogems first, then crystal products
  with the first-purchase bonus once per config id, cards with their crystals or, past
  `totalLimitDays`, the replacement crystals, the admin's paid pass, and the battle pass play
  products; `OrderFinishNotify.add_mcoin`
  the crystals paid), the card daily primogems, the mall product lists with the mcoin
  amounts and purchase counts, `PlayerRechargeDataNotify` (rank 2800: every mcoin, card and
  battle pass product's price tier, and the Welkin card's days left), `RechargeReq` (with
  `[game.shop] free_recharge`, official `onRecharge`'s checks, the reply, then the order granted
  at once for free; off, retcode 661, the one top-up refusal the 7.2 client singles out) and
  `TakeResinCardDailyRewardReq`.
- `src/save.rs`: The `feature-shop/shop`, `feature-shop/battle-pass` and `feature-shop/recharge`
  save parts; unknown track and status codes are dropped on load.
- `src/shop/buy.rs`: `check_shop_open` (official `isShopOpen`, its activity clause first),
  `check_buy` (official `checkBuyGoods` order; goods of an activity sheet not open are `FAIL`) and
  `apply_buy` (pay, grant, record, the purchase to the shop watchers, `ShopSoldOut` once the buy
  leaves every goods of the type at its limit, and the save request); `is_sold_out`.
- `src/shop/goods.rs`: `goods_view`: visibility, level range, quest, trust rank and treasure hunt
  region preconditions, the bought-out ones (`pre_goods_ids`, `shown_pre_goods_ids` for the
  client and `bought_out`) and the activity
  sheet's display, the bought count of the current cycle, the buy limit after the realm depot's
  limit strategies and what is left, the pick-one group check, the city discount
  price and the special keys single limit.
- `src/shop/handlers.rs`: `GetShopmallDataReq`, `GetShopReq` (with the mall products on the
  package and crystal tabs, and the recommend tab built from `ShopmallRecommendRow`s),
  `GetShopBatchReq` (each listed shop once as `GetShopReq` builds it, the refused ones left out),
  `BuyGoodsReq` (the recommend tab buys from the goods' own shop), `BatchBuyGoodsReq` (card shop,
  Beyond exchange and realm depot only, stops at its first refusal) and
  `GetActivityShopSheetInfoReq` (`shop/sheets.rs`).
- `src/shop/mod.rs`: `ShopRecords`, `GoodsRecord`, `ShopRules` (the rotation anchor and
  `free_recharge` and `automatic_battle_pass`, both on by default, which the game's preset sets from `[game.shop]`) and
  `HomeReads` (the trust rank, which the game installs).
- `src/shop/refresh.rs`: Official day, week and month counts at the reset hour, `still_counts`
  (a purchase in a later cycle holds), `next_refresh` and the day, week and wall clock helpers.
- `src/shop/rotate.rs`: `Window` and `selling_item`, official `getSellingItemId`.
- `src/shop/sheets.rs`: `ScheduleReads` and `ScheduleWindow` (the activity calendar's schedule
  windows, which the game installs), `activity_shop_closed` (an activity shop with no opening
  schedule), `SheetGate` and `sheet_gate` (official `isActivityGoodsDisplaySatisfied` and
  `checkBuyActivityGoods`: a sheet whose conds hold sells, an ahead preview one only shows) and
  official `onGetActivityShopSheetInfoReq`: an activity shop with no opening schedule is 706, a
  shop no schedule sells for `FAIL`, else each sheet of the opening schedule from its open day's
  reset (the schedule begin on day 1) to the schedule end.
- `src/shop/watchers.rs`: `ShopBuy` (official `PlayerBuyShopEvent`) and `report_buy` to the
  `TRIGGER_BUY_SHOP_GOODS`, `_COUNT`, `_ITEM_ID` and `_AND` leaves; a row naming material types
  counts a material whose 3.4 type code it lists.
- `src/testing.rs`: Test-only shop, a two-goods shop to sell out, activity shop (sheets and their
  goods), realm depot goods, a pick-one pair, a discounted city goods, a shop of bought-out
  preconditions, battle pass (selector chests, one picking a weapon) and product tables over
  made-up items, and a `Harness` with one level 30 player that catches its mails and can install
  schedule windows, a trust rank and a city reputation level.
- `tests/pack.rs`: Skipped unless `OPEN_SHEN_TEST_PACK` names a pack: the 7.2 rotating goods, the
  battle pass reward lists and schedule fields, the Welkin card's product id, the recommend
  tab's row, a realm depot limit strategy, a city discount and a single limit, and the souvenir
  and bargain goods' pre goods.
