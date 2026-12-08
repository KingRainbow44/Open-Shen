# Index of `open-shen-feature-home/`

The Serenitea Pot, player side (plan 075): realms, furniture formulas, suites and music, trust
rank rewards, the realm currency jar and companionship exp, furniture crafting, companions, the
wood exchange, the merchant's owner copy, blueprints and the entry checks. The home world itself
is 052's.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.feature_home`.
- `proto/save.proto`: Save messages `HomeCompBin` and its parts, `HomeMakeCopyBin`; pinned by
  `proto/schema.lock`.
- `src/blueprint.rs`: `Blueprints` (filled slots with their `Placement`, `CopyOption` and
  `SlotOrigin`, and the `FriendCopyOption`), the slot list from the slot table, create (called
  by the game's seam with `CreateHome`: the layout check this side can read, in a friend's realm
  the home's option and realm, every answer there followed by the agreed
  `PlayerApplyCreateBlueprintResultNotify`), slot option, delete (a saved slot only locally),
  search (`LastSearch`), save to slot (the first empty slot keeps the searched code) and
  `preview` (called by the game's seam with `PreviewHome`), each answered from
  `on_blueprint_reply` after the game's `BlueprintCall`; the friend option (own home, kept by the
  home as `HomeFriendCopy` with `keep_home_option`, sent to the whole home), the owner-confirm
  apply (`WaitingApply`, the ask to an owner elsewhere as `AwayOwnerCall`, `owner_unreachable`,
  the owner's answer here or relayed with `on_apply_result_away`, the 10 s run-out with
  `ran_out_away`, `on_leaving`), `notify_info` (the home's option) and the create, slot option,
  search and preview cooldowns (`LastGoneOn`, the smallest `CONST_VALUE_HOME_BLUEPRINT_CD_LIMIT`
  slot).
- `src/enter.rs`: `EnterHome`, `EnterTarget`, `TryEnterHomeReq`'s player-side checks; a refusal
  is answered here, anything else is the game's.
- `src/lib.rs`: `PLUGIN`, the open state ids, the login burst (comp info at `RANK_HOME`, the
  rest at `RANK_HOME_DATA`), the player event router.
- `src/make/mod.rs`: `FurnitureMaking`, `MakeSlot`, `max_slots`, `MakeSlotFallback`, start, take
  (fast finish, the return talent, first-make `AddHomeExp`), 7.2's `take_all` (with the taken
  make ids) and slot unlock count, cancel, friend help (`apply_help`), the visitor's help
  (`check_help`, `check_can_accelerate`, `speed_up`, `help_owner`, `SendFurnitureHelp`,
  `help_sent` counting only a queued help), the home root's `HomeMakeCopy` fed by
  `MakeSlotsChanged` through `store_copy`, the finish timer, `on_clock_rewound` (every
  craft moved back by a live rewind).
- `src/make/return_share.rs`: The furniture return talent's parser and material share.
- `src/persist.rs`: The `feature-home/home` part (every module's comfort, suites with guids,
  the blueprint slots, the wood exchange counts, the helps given) and the home root's
  `feature-home/make-copy` (`HomeMakeCopy`).
- `src/proto.rs`: The generated save messages and the schema lock test.
- `src/shop/mod.rs`: `LimitedShopInfo`, `DjinnSpot`, `on_refreshed`, `on_spot_rolled` (052's roll
  outside the home; a newer week drops every realm's spot).
- `src/shop/wood.rs`: `WoodExchanges` (each wood's count this week), `refreshed` and
  `next_refresh_secs` (weeks turn Monday at the daily reset), `GetHomeExchangeWoodInfoReq` (limit,
  count, next refresh) and `HomeExchangeWoodReq` (capped by the wood's weekly limit).
- `src/snapshot/companion.rs`: `Companions`, `HomeAvatarTalkReq` (a deployed companion only), reward
  events keyed by order and served highest first with the suite's guid,
  `HomeAvatarRewardEventGetReq`, the notifies (`notify_event_data` for the home's scene init).
- `src/snapshot/mod.rs`: `HomeSnapshot` (with the trust exp, the current realm's room and comfort
  parts and every suite id ever saved), `ArrangementFacts`, `on_arrangement`, `on_comfort`,
  `on_level`, `LayoutChange` and `on_layout` (032 calls it after each save or realm change),
  `FurnitureCurModuleArrangeCountNotify` from the snapshot's furniture counts (also the answer to
  `GetFurnitureCurModuleArrangeCountReq`), `basic_info`, `comfort_info` and `mark_points` (the
  realm map `on_owner_left` kept) for a player outside the home; `on_companion_costume` dresses a
  companion in the kept map and sends it (official `modifySnapShotAvatarCostume`).
- `src/snapshot/resource.rs`: `Accrual`, `RealmResources`, `Terms`, `accrue`, `take_all`,
  `next_refresh`, the refresh timer, both take requests and `on_clock_rewound` (both stores moved
  back by a live rewind, then resent).
- `src/snapshot/trust.rs`: `TrustRewards`, `AddHomeExp`, `HomeExpReason`, `take_level_reward`
  (built, unregistered: 7.2 has no command id for its request).
- `src/testing.rs`: Test-only `Harness` over a hand-built home pack, with `join` and `leave` for
  a second player and `outbound` (every packet with its recipient).
- `src/unlock.rs`: `HomeUnlock` (with the home scenes entered and their blocks granted, filled by
  `record_granted` for 052's default furniture), the first realm choice, the unlock item ops,
  seen realms, the
  friend option and the comp info, formula, suite and bgm notifies (the all-unlocked bgm list
  with every default row, official `sendAllUnlockedBgmIdListNotify`); `unlock_module` (official
  `unlockModule`) makes a module the first realm, creating the home, when none is chosen.
- `src/watchers.rs`: The home watcher reports (formula and music counts, crafts, trust rank,
  realm currency, companion talks, rewards and companionship exp, the arrangement watchers and
  the companions shown after a save, `install_refreshes` for the arrangement watchers' recount
  on add, `self_home_entered` and `home_room_entered`, `plant_gathered` and `plant_sown` for 032, and
  `wood_obtained` with the obtained wood types' refresh for 032's tree drops).
- `tests/pack.rs`: The open state ids, craft and blueprint slot counts, constants and wood
  exchange limits against the 7.2 pack.
