# Index of `open-shen-feature-home/`

The Serenitea Pot, player side (plan 075): realms, furniture formulas, suites and music, trust
rank rewards, the realm currency jar and companionship exp, furniture crafting, companions, the
wood exchange, the merchant's owner copy, blueprints and the entry checks. The home world itself
is 052's.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.feature_home`.
- `proto/save.proto`: Save message `HomeCompBin` and its parts; pinned by `proto/schema.lock`.
- `src/blueprint.rs`: `Blueprints` (filled slots with their `Placement` and `CopyOption`), the
  slot list from the slot table, create (the layout check this side can read, a friend's home
  refused), slot option, delete, search (`LastSearch`) and `preview` (called by the game's seam
  with `PreviewHome`), each answered from `on_blueprint_reply` after the game's `BlueprintCall`;
  `notify_info`.
  - [x] **In-game:** in your realm, open the blueprint page from the Tubby menu; it lists 20
    empty slots, and the server log shows no unhandled 1177.
  - [x] **In-game:** in your realm's exterior, create a blueprint from the current layout into a
    slot; the slot shows a ten-digit share code, this realm and the block; relog and it is still
    there.
  - [x] **In-game:** on a second account, search the first account's share code in its own
    realm, enter edit mode in the same block and preview it; the layout shows as a preview.
  - [x] **In-game:** turn a slot's copy option off, then search its code from the second
    account; the search answers the invalid share code message.
  - [x] **In-game:** delete a filled slot; it empties, and a search for its code finds nothing.
- `src/companion.rs`: `Companions`, `HomeAvatarTalkReq` (a deployed companion only), reward
  events keyed by order and served highest first with the suite's guid,
  `HomeAvatarRewardEventGetReq`, the notifies (`notify_event_data` for the home's scene init).
  - [ ] **In-game:** place a companion in a suite named by one of their events; the reward icon
    appears and claiming grants it once.
  - [ ] **In-game:** with a reward icon showing, move its suite and save; the icon shows on the
    moved suite.
  - [x] **In-game:** talk to a placed companion, relog; the talk stays finished.
- `src/enter.rs`: `EnterHome`, `EnterTarget`, `TryEnterHomeReq`'s player-side checks; a refusal
  is answered here, anything else is the game's.
  - [x] **In-game:** before choosing a realm, place the pot and press F; the realm choice page
    opens and the client sends no `TryEnterHomeReq`.
- `src/lib.rs`: `PLUGIN`, the open state ids, the login burst (comp info at `RANK_HOME`, the
  rest at `RANK_HOME_DATA`), the player event router.
- `src/make.rs`: `FurnitureMaking`, `MakeSlot`, `max_slots`, `MakeSlotFallback`, start, take
  (fast finish, the return talent, first-make `AddHomeExp`), cancel, friend help, the finish timer.
  - [ ] **In-game:** start a furniture craft, relog after its time, claim; the furniture arrives
    in the furnishing inventory and trust rank exp rises on the first craft only.
  - [ ] **In-game:** at each trust rank reached, open the furniture craft screen; the slot count
    matches the level row's `furnitureMakeSlotCount`.
- `src/persist.rs`: The `feature-home/home` part (every module's comfort, suites with guids,
  the blueprint slots, the wood exchange counts).
- `src/proto.rs`: The generated save messages and the schema lock test.
- `src/resource.rs`: `Accrual`, `RealmResources`, `Terms`, `accrue`, `take_all`, `next_refresh`,
  the refresh timer and both take requests.
  - [ ] **In-game:** blocked on recovering `HomeResourceTakeHomeCoinReq`'s 7.2 id: wait two
    hours with comfort above zero, open the realm currency jar; the stored amount matches rate
    times hours and claiming adds it to the currency.
- `src/return_share.rs`: The furniture return talent's parser and material share.
- `src/shop.rs`: `LimitedShopInfo`, `DjinnSpot`, `on_refreshed`, `on_spot_rolled` (052's roll
  outside the home; a newer week drops every realm's spot).
- `src/snapshot.rs`: `HomeSnapshot` (with the trust exp, the current realm's room and comfort
  parts and every suite id ever saved), `ArrangementFacts`, `on_arrangement`, `on_comfort`,
  `on_level`, `LayoutChange` and `on_layout` (032 calls it after each save or realm change),
  `FurnitureCurModuleArrangeCountNotify` from the snapshot's furniture counts (also the answer to
  `GetFurnitureCurModuleArrangeCountReq`), and `basic_info` and `comfort_info` for a player
  outside the home.
  - [x] **In-game:** with home hosting (033), place a furnishing in the realm and save, then log
    in again outside the home; the furnishing inventory shows that piece as placed.
  - [x] **In-game:** enter your realm; the gate trace shows `GetFurnitureCurModuleArrangeCountReq`
    (498) answered by `FurnitureCurModuleArrangeCountNotify` listing the realm's placed
    furnishings, and the server log shows no unhandled 498.
- `src/testing.rs`: Test-only `Harness` over a hand-built home pack.
- `src/trust.rs`: `TrustRewards`, `AddHomeExp`, `HomeExpReason`, `take_level_reward` (built,
  unregistered: 7.2 has no command id for its request).
- `src/unlock.rs`: `HomeUnlock` (with the home scenes entered and their blocks granted, filled by
  `record_granted` for 052's default furniture), the first realm choice, the unlock item ops,
  seen realms, the
  friend option and the comp info, formula, suite and bgm notifies; `unlock_module` (official
  `unlockModule`) makes a module the first realm, creating the home, when none is chosen.
  - [x] **In-game:** finish the Serenitea Pot unlock, place the pot and press F; the realm
    choice page opens; pick a realm; the page closes and you load into that realm.
  - [x] **In-game:** use a furnishing blueprint; the item is consumed and the furnishing shows
    as craftable at the craft screen.
- `src/watchers.rs`: The home watcher reports (formula and music counts, crafts, trust rank,
  realm currency, companion talks, rewards and companionship exp, the arrangement watchers and
  the companions shown after a save, `install_refreshes` for the arrangement watchers' recount
  on add, `self_home_entered` and `home_room_entered`, `plant_gathered` for 032, and
  `wood_obtained` with the obtained wood types' refresh for 032's tree drops).
  - [ ] **In-game:** with achievement 81087 (`HOME_FIELD_GATHER_COUNT`, field 372501) open,
    harvest ripe crops from a field furnishing 372501; its progress moves by one per pick.
  - [x] **In-game:** enter your own realm from the pot; achievement 81049
    (`ENTER_SELF_HOME`) completes.
  - [x] **In-game:** place a companion in the realm and save; achievement 81079
    (`HOME_AVATAR_IN_COUNT`) completes.
  - [x] **In-game:** place 50 furnishings in the current realm and save; achievement 81071
    (`ARRANGEMENT_FURNITURE_COUNT`, type 0) completes, and its progress before that matches the
    placed count.
  - [x] **In-game:** place furnishing 373501 and save; achievement 81086
    (`ARRANGEMENT_FURNITURE`) completes.
  - [ ] **In-game:** raise a realm's adeptal energy to 20000 and save; achievement 81050
    (`HOME_MODULE_COMFORT_VALUE`) completes.
  - [ ] **In-game:** with investigation target 61103 (`HOME_ENTER_ROOM`) open in the handbook,
    walk into a friend's mansion; the target completes.
  - [ ] **In-game:** with investigation target 61240 (`FURNITURE_SUITE_TYPE`) open in the
    handbook, place a furnishing set and save; its progress counts the set.
  - [ ] **In-game:** raise the realm's adeptal energy to comfort level 2 and save; investigation
    target 61162 (`HOME_COMFORT_LEVEL`, level 2) completes, and on an account already past level
    2 it completes as soon as the handbook chapter opens.
- `src/wood.rs`: `WoodExchanges` (each wood's count this week), `refreshed` and
  `next_refresh_secs` (weeks turn Monday at the daily reset), `GetHomeExchangeWoodInfoReq` (limit,
  count, next refresh) and `HomeExchangeWoodReq` (capped by the wood's weekly limit).
  - [x] **In-game:** at the wood exchange, trade exchange materials (ores) for a wood; the costs and
    gains match the row.
  - [x] **In-game:** open Convert Wood in the realm; each wood shows its weekly limit (e.g. 0/50)
    and converting one raises the count.
- `tests/pack.rs`: The open state ids, craft and blueprint slot counts, constants and wood
  exchange limits against the 7.2 pack.
