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
  nothing was taken), `TakeBattlePassRewardReq` (each option on its own, from the plans the
  schedule's options are drawn with, a level's track from one plan's list at most; the taken list
  marks every other plan's reward of a taken level's track taken),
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
  - [x] **In-game:** with a `battle-pass` calendar entry set through admin, open the Battle Pass
    level page; the reward track shows each level's rewards with a grade label instead of the
    `00 Grade` placeholder, the mission tab opens, and close and Escape still work.
  - [ ] **In-game:** open the Battle Pass of a fresh season and watch the cutscene, close it,
    relog and open it again; it opens on the level page with no cutscene or intro page, and the
    gate log shows no undecodable cmd 21064.
  - [x] **In-game:** with a `battle-pass` calendar entry and enough primogems, press "Purchase
    Level" on the level page and buy one level; the gate log shows no undecodable cmd 4815, the
    level rises by one and the schedule's level price in primogems is taken.
  - [x] **In-game:** with a `battle-pass` calendar entry, press "Unlock Gnostic Hymn"; the gate log
    shows no undecodable cmd 21283 and `GetBattlePassProductRsp` answers it on 20634.
  - [x] **In-game:** with a `battle-pass` calendar entry set through admin, choose reward plan 2
    on the level page; the track redraws with plan 2's rewards and keeps them after a relog, and
    a reached level's plan 2 free reward can be claimed.
  - [x] **In-game:** set a `battle-pass` calendar entry on schedule 3000 through admin and reach
    level 1 without choosing a plan; the track shows plan 3's rewards (`1003001` free) and the
    level 1 free reward can be claimed.
  - [x] **In-game:** with the paid track unlocked, claim level 1's paid rewards on plan 1, then
    choose plan 2; level 1's plan 2 paid rewards show as claimed with no red dot, and nothing more
    arrives.
  - [x] **In-game:** reach level 1, claim its plan 1 free reward, then choose plan 2; level 1's
    plan 2 free reward shows as claimed with no red dot, a claim of it is refused, and it still
    shows claimed after a relog.
  - [x] **In-game:** on a pack whose `Server/BattlePassRewardPlan.json` row for the running
    season's schedule puts its options on plans 1 and 2, reach level 1 and claim all; one plan's
    level 1 free reward arrives, and both plans show level 1's free reward as claimed.
  - [x] **In-game:** on a pack whose `Server/BattlePassRewardPlan.json` gives the running season's
    schedule plan 2 on every option, open the level page without choosing a plan; the track draws
    plan 2's rewards, and a reached level's plan 2 free reward can be claimed.
  - [ ] **In-game:** on a pack whose `Server/BattlePassRewardPlan.json` row for the running
    season's schedule lists bands 1 to 5 as `(1, t, 1), (2, t, 1), (3, f, 2), (4, f, 2),
    (5, f, 2)`, open the level page; levels 1 to 20 show plan 1's rewards and 21 to 50 plan 2's,
    and choosing plan 1 redraws every band with plan 1's rewards and keeps them after a relog.
  - [x] **In-game:** with a `battle-pass` calendar entry and `sdk.pack_path` set, open the
    "Unlock Gnostic Hymn" page; the Gnostic Hymn card shows $9.99 (`Tier_10`) and the Gnostic
    Chorus card $19.99 (`Tier_20`) instead of hourglasses, which needs all five products of the
    schedule's `product_info` priced.
  - [ ] **In-game:** with the Gnostic Hymn bought, press "Unlock Gnostic Hymn" (the 7.2 client
    keeps it) and then the Hymn card; the card reads "Purchase complete" and the gate trace shows
    no `GetBattlePassProductReq` for it, so the 7.2 client never reaches the 1542 refusal.
  - [x] **In-game:** with a `battle-pass` calendar entry and `free_recharge` on, buy the Gnostic
    Hymn; the gate trace shows `BattlePassCurScheduleUpdateNotify`, then `BattlePassBuySuccNotify`
    with `product_play_type` 1, and the client's purchase popup names the Gnostic Hymn.
  - [x] **In-game:** with a `battle-pass` calendar entry set through admin, finish a mission and
    claim its points; the pass level bar moves.
  - [ ] **In-game:** with a `battle-pass` calendar entry set through admin, reach level 1 (1000
    points): on day one `give 204 1000` (Realm Currency, weekly mission 73017, 675 points) and
    `give 101001 10` (Iron Chunk, daily mission 72003, 150 points) and claim both, then repeat the
    Iron Chunk daily on the next two server days. Claim the level 1 free reward; the items arrive
    and the reward shows as claimed after a relog.
- `src/battle_pass/mod.rs`: `BattlePass` (`extra_taken`: the extra or upgrade product bought),
  `Track`, `RewardTag` and `MissionStatus`.
- `src/battle_pass/points.rs`: `add_points`, official `addPoint`: leftover points stay at the last
  level, which takes no more.
- `src/battle_pass/purchase.rs`: The battle pass products of a recharge order: `check_purchase`
  (official `checkCanBuyBattlePass`, no close lead) and `buy` (official `takePlayProduct`: the
  Gnostic Hymn's paid track; the Chorus and the upgrade add the extra points and reward).
  - [ ] **In-game:** with a `battle-pass` calendar entry set through admin and `[game.shop]
    free_recharge` on, buy the Gnostic Hymn on the purchase page; the gate trace shows
    `BattlePassBuySuccNotify` on 23496 with play type 1 at 2, the Hymn card reads "Purchase
    complete", the Chorus card offers the upgrade, and without a relog the Hymn badge on the level
    page loses its lock (the schedule's `paid_platform_flags` 2 at 7) while "Unlock Gnostic Hymn"
    stays, and a reached level's paid reward can be claimed.
  - [ ] **In-game:** buy the Gnostic Hymn as above; a purchase result dialog opens, and closing it
    closes the purchase page. Record what shows if no dialog opens and the page stays.
  - [x] **In-game:** on a fresh `battle-pass` season with `free_recharge` on, buy the Gnostic
    Chorus; the paid track unlocks, the pass rises 10 levels and the season's Chorus reward
    (schedule 7200: reward 1000072) arrives.
  - [x] **In-game:** with the Gnostic Hymn bought and `free_recharge` on, open the purchase page
    and buy the upgrade to the Gnostic Chorus; the Chorus card first shows the upgrade's $11.99
    (`Tier_12`), the pass rises 10 levels, the Chorus reward arrives, and the redrawn page shows
    both cards as bought with no price to pay.
- `src/battle_pass/schedule.rs`: `BattlePassWindows`, `RawSeasonEntry`,
  `apply_battle_pass_windows`, `cycle_at`, and the season and mission refresh on login, daily
  refresh, open state 1300 opening and every window change, none before the first calendar;
  the daily refresh, the open state and a calendar that moves the running season send the
  schedule whether the pass changed or not, any other calendar only a changed pass; a
  closed season leaves the pass alone, cross watchers restart weekly, missions are watchers re-added on
  spawn, and the reminder mail.
  - [x] **In-game:** set a `battle-pass` calendar entry through admin while logged in; the pass
    opens without a relog and lists its missions.
  - [x] **In-game:** with a `battle-pass` entry set, remove it through admin while logged in; the
    pass leaves the Paimon menu without a relog. Set the same entry again; it comes back without a
    relog and the gate trace shows `BattlePassCurScheduleUpdateNotify` with `have_cur_schedule`.
  - [x] **In-game:** with a `battle-pass` entry set, restart the server and log in from the title
    screen, five times; the pass is in the Paimon menu every time, and when
    `BattlePassAllDataNotify` lacks `cur_schedule` a `BattlePassCurScheduleUpdateNotify` with it
    follows within seconds.
  - [x] **In-game:** with a `battle-pass` entry set, have a second player join the host's world;
    the host's gate trace shows no `BattlePassCurScheduleUpdateNotify` for the join.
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
  - [x] **In-game:** open the shop's Crystal Top-Up tab; the six crystal packs list with USD
    prices, and the Recommended tab lists its products.
  - [x] **In-game:** with `sdk.pack_path` set and `[game.shop] free_recharge = false`, open the
    crystal top-up page and press a Genesis Crystal pack; the waiting overlay closes, nothing is
    charged or granted, and the page answers clicks again (661 skips the client's purchase state
    reset). Record the message shown for 661.
  - [x] **In-game:** with `sdk.pack_path` set and `free_recharge` on, buy the 60 Genesis Crystal
    pack twice; the first purchase adds 120 crystals and the second 60, the purchase page closes
    each time, and the reopened Crystal Top-Up tab no longer shows that pack's first-purchase
    bonus. Record whether the client opens a payment page or calls the sdk after the reply.
  - [x] **In-game:** with `sdk.pack_path` set and `free_recharge` on, buy the Blessing of the
    Welkin Moon; 300 Genesis Crystals and the day's 90 primogems arrive, the purchase page
    closes, and the Welkin page shows its days left.
  - [x] **In-game:** grant the Welkin card with the admin command; the day's primogems arrive,
    and after the next daily reset the daily primogems arrive with the card notice.
  - [x] **In-game:** run `recharge card 101 @<uid>` on the console; 300 Genesis Crystals arrive
    with the card, and the shop's Welkin page shows its days left.
  - [x] **In-game:** run `recharge mcoin 6 @<uid>` twice on the console; the Genesis Crystals go
    up by 12960, then by 8080, and the reopened Crystal Top-Up tab no longer shows the 6480
    pack's first-purchase bonus.
  - [x] **In-game:** open the Blessing of the Welkin Moon in the shop; its page reads 300 crystals
    at once and 90 primogems a day for 30 days instead of the "Valid for 00 days! 0000" template,
    which needs `card_product_type` 1.
  - [x] **In-game:** with a `battle-pass` calendar entry set through admin, run `recharge
    battle-pass @<uid>` on the console; the Battle Pass shows the paid track unlocked without a
    relog, and a reached level's paid reward can be claimed.
- `src/save.rs`: The `feature-shop/shop`, `feature-shop/battle-pass` and `feature-shop/recharge`
  save parts; unknown track and status codes are dropped on load.
- `src/shop/buy.rs`: `check_buy` (official `checkBuyGoods` order) and `apply_buy` (pay, grant,
  record, the purchase to the shop watchers and the save request).
  - [x] **In-game:** buy one limited item; the count left drops by one, the cost leaves the bag and
    the item arrives; relog and the count is still lower.
  - [x] **In-game:** try to buy more than the remaining count from a city shop; the client shows
    the limit and nothing is charged.
- `src/shop/goods.rs`: `goods_view`: visibility, level range and quest preconditions, the bought
  count of the current cycle and what is left.
- `src/shop/handlers.rs`: `GetShopmallDataReq`, `GetShopReq` (with the mall products on the
  package and crystal tabs, and the recommend tab built from `ShopmallRecommendRow`s),
  `BuyGoodsReq` (the recommend tab buys from the goods' own shop), `BatchBuyGoodsReq` (card shop
  only, stops at its first refusal) and `GetActivityShopSheetInfoReq` (empty).
  - [x] **In-game:** open Paimon's Bargains; the stardust and starglitter tabs list their goods
    with prices, and an Intertwined Fate exchange offers up to its monthly limit of 5 minus what
    was bought this month.
  - [x] **In-game:** buy one Intertwined Fate from the stardust tab; the exchange then offers at
    most 4, the client capping at `buy_limit` (11) minus `bought_num` (15).
  - [x] **In-game:** open the shop's recommend tab; the Welkin card shows with its days left.
  - [ ] **In-game:** in single player, with hidden quest 35901 finished (`quest accept 35901
    --force`, then `quest finish 35901`), talk to Marjorie in Mondstadt and pick "Browse items.";
    the souvenir shop opens (`GetShopReq` 201). Before 35901 finishes she answers that the shop
    is under renovation (talk 6143501) and no `GetShopReq` is sent.
- `src/shop/mod.rs`: `ShopRecords`, `GoodsRecord` and `ShopRules` (the rotation anchor and
  `free_recharge`, on by default, which the game's preset sets from `[game.shop]`).
- `src/shop/refresh.rs`: Official day, week and month counts at the reset hour, `same_cycle`,
  `next_refresh` and the day, week and wall clock helpers.
  - [x] **In-game:** set `[game.daily] timezone = "America/New_York"`, restart, run
    `tp 2683 200 -1642 3` (Mondstadt), open Blanche's general goods (shop 1004) and select Wheat;
    its refresh countdown ends at 04:00 New York time (09:00 UTC in winter), not 04:00 UTC.
- `src/shop/rotate.rs`: `Window` and `selling_item`, official `getSellingItemId`.
  - [x] **In-game:** open Paimon's Bargains and look at the monthly character goods; the characters
    on sale match the official rotation for the current month from the 2020-10-01 anchor.
- `src/shop/watchers.rs`: `ShopBuy` (official `PlayerBuyShopEvent`) and `report_buy` to the
  `TRIGGER_BUY_SHOP_GOODS`, `_COUNT`, `_ITEM_ID` and `_AND` leaves; a row naming material types
  counts nothing, as resources keeps no material type codes.
  - [x] **In-game:** buy each of the five goods of Aravinay's shop (shop 516, goods 516001 to
    516005) once; hidden achievement 81230 shows as finished.
  - [x] **In-game:** with Adventurer Handbook target 60050 listed and quest 35901 finished, buy
    any goods from Marjorie's souvenir shop (shop 201, the one `SHOP_TYPE_CITY` shop); the target
    finishes.
- `src/testing.rs`: Test-only shop, battle pass and product tables over made-up items, and a
  `Harness` with one level 30 player that catches its mails.
- `tests/pack.rs`: Skipped unless `OPEN_SHEN_TEST_PACK` names a pack: the 7.2 rotating goods, the
  battle pass reward lists and schedule fields, the Welkin card's product id and the recommend
  tab's row.
