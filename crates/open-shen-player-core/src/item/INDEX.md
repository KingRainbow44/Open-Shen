# Index of `item/`

The `player-core/items` part: the stack map with the currencies and furniture, weapon and
artifact entities, granting and paying, bag limits, the store notifies and the items save part.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `destroy.rs`: `DestroyMaterialReq` (no on-scene check), official `destroyItemAndReturnMaterial`:
  `check_destroy` (official `validDestroyMaterial`: zero counts, guids held short, rows without
  `DESTROY_RETURN_MATERIAL` or with unequal return lists, then the material and gear checks),
  `destroy` (pays with `DESTROY_MATERIAL`, then each summed return whole when the bag takes it,
  else cut to its stack room, an unknown id left out, no exceed notify) and
  `on_destroy_material`, whose response lists the returns with a count; `on_drop_item`, the
  `DropItemReq` handler, answers `SUCC` and drops nothing, as official.
- `equipment.rs`: `Weapon`, `Reliquary`, `EquipLock`, `EquipInit`, `ItemError`, the weapon spawn
  with its guid and `initialLockState` lock, the artifact spawn with its rolled main and sub stats,
  `EquipSummary` for weapons and artifacts, `write_summaries`, which the avatars' `Spawned` hook
  runs, and `set_lock`, official `setEquipLockState`, whose store change carries the new lock.
  `on_set_is_auto_unlock_specific_equip`: `SetIsAutoUnlockSpecificEquipReq` saves prop 10044.
  `TrialEquip` and `spawn_trial_equip`: a trial avatar's gear, its child, so outside the bag.
- `exact.rs`: Admin grants with chosen stats, bag check first: `grant_weapon` (`WeaponGrant`: level,
  ascension, rank, against the promote and affix rows) and `grant_artifact` (`ArtifactGrant`: main
  stat and one affix per roll, only what rolling could give).
- `exchange.rs`: `McoinExchangeHcoinReq`, official `mcoinExchangeHcoin`: `exchange_mcoin` (zero
  or off the `CONST_VALUE_PRODUCT_PARAM` ratio `FAIL`, the Genesis check, a Primogem wrap
  `HCOIN_EXCEED_LIMIT`, then the payment and `add_hcoin`) and `on_mcoin_exchange_hcoin`, whose
  response echoes both counts.
- `expire.rs`: Expiring materials on the `Server/MaterialDelete.json` rows, official
  `checkMaterialDelete` and `takeMaterialDeleteReturnItem`: `MaterialDeletes` (delete time in
  seconds to count per material), `DeleteReturns` (deleted and owed returns), `returns_for`
  (official `multiplyFloatToUInt`), batches recorded on grant and spent earliest first, the
  wall timer moved only earlier, `check_material_delete` and `check_all` (on `Spawned`, the
  timer, after each grant and before a take), `take_returns` and the
  `TakeMaterialDeleteReturnReq` handler (`MaterialDeleteReturnNotify`; seed returns never
  granted), and `delete_info` for the bag.
- `grant.rs`: `grant`, `check_grant`, `check_loose` (its sets with no notify from
  `loose_exceeded`), `check_drop_loose` (official `checkFrontLooseGrantDropItems`: `check_loose`
  on every item a drop could give, before the roll), `grant_or_mail` (`SendOverflowMail`, carrying the item limit type) and
  `grant_or_send_mail` (official `grantRewardsOrSendMail`, the caller's mail id on it),
  `grant_with_stack_limit`, `room_for`, `GrantReport`, `GrantOrMail`, `ObtainedItem`, and
  `grant_equipment`, whose `StoreItemChangeNotify` goes out at once. `check_grant` and
  `loose_exceeded` count what an on-gain item would add. `announce_obtained` is the tail every
  grant with a hint shares. `check_grant` first runs
  the output caps' check and `grant` their filter (`limits/output.rs`); it asks feature-activity's
  `SlabTokenCheck` about item 122 and `AsterCurrencyCheck` about items 109 and 110, and checks
  and adds roguelike coins A, B and C (132 to 134) through the roguelike kind's
  `RoguelikeCoinGrant` (no roguelike open: `ACTIVITY_CLOSE`, `room_for` 0, a grant lost). `grant`
  loses Genesis; recharge adds it with `add_mcoin` (official `addMcoin`: debt first, props
  notify, no hint), the exchange adds Primogems with `add_hcoin` (official `addHcoin`, the same
  way). A material added records its expiry batch, and `grant` checks the added ids for expiry.
  A currency grant repays its `CurrencyDebt` first; a resin grant calls 054's
  `resin::on_changed`. Adventure exp goes to 054's
  `add_exp`, and its overflow transform is granted in the same grant; avatar exp goes to 056's
  `avatar::add_exp` for each active-team avatar, friendship exp (105) to 056's
  `fetter::add_team_exp`. `grant_with_stack_limit` cuts each material and
  furniture line to its stack room first, as official `addItemBatchWithStackLimit`; `clip_to_stacks` is that cut alone. A full store refused by either check sends
  `CheckAddItemExceedLimitNotify` when the `ActionReason` shows it; `grant_or_mail` never does.
  The checks cap Legendary Key at `LegendaryKeyLimit`; `grant` does not. Materials stack past
  `stackLimit` in `grant`, and furniture added to a held stack is clipped at it, each furniture
  line in turn; the checks refuse a full stack or a new kind past its own kind limit, and
  `check_grant` refuses virtual furniture with `FAIL`. Artifacts are pieces under the artifact
  limits, as weapons under theirs. A `useOnGain` name card or profile picture item unlocks the
  card (with `UnlockNameCardNotify`) or the picture, a weapon skin item unlocks the skins its
  param lists, a trace effect item the one its param names (with `AvatarGainTraceEffectNotify`), a
  costume item its costume, a 7.2 talent material item adds its avatar's
  constellation material per use, an extra prop item raises the `ChooseAvatar` avatar's extra
  props by the used count, a chest item rolls its drop as a random chest into the same grant, a
  phlogiston item raises `CurPhlogiston` up to `CONST_VALUE_PLAYER_PHLOGISTON_LIMIT`, and an
  avatar card runs 056's
  `gain_from_card` with the grant's reason and counts as one use per line; each is reported
  obtained at the used count and never stored, the rest of the line logged and reported lost.
  A book's `ITEM_USE_UNLOCK_CODEX`, the four `ITEM_USE_GAIN_GCG_*` ops and a maze time item's
  `ITEM_USE_ADD_DUNGEON_COND_TIME` run nothing here: the codex, feature-gcg and the game seam's
  dungeon glue act on the `ItemUsed`. An item of the four 7.2-only unlock ops (music game book
  theme, profile frame, alchemy simulation item, ice creature gadget) is only added to the
  player's `UsedUnlocks`.
- `limits/drop_count.rs`: Official `checkAndRecordBeforeDrop`, run by `roll_drop`: `DropCounts`
  (each drop row's rolls today, ever and per activity type since one of its schedules began) against
  the row's `DropCountLimits`, the roll's limit type against the row's `sourceType` (none and GM
  pass), and `ActivityBeginTimes`, each activity type's calendar begins; `LimitTypeCounts` and
  `check_and_record_output_count` (official `checkAndRecordItemLimitOutputCount`), the outputs
  under a limit type against its `OutputControlLimit` row's counts; `RewardCounts` and
  `check_and_record_reward` (official `checkAndRecordBeforeReward`), the same checks for a
  reward against its `RewardControlRow`; `check_and_record_mail_reward`, that check on an
  item-less template's row reward, false too for a reward with no row.
- `limits/mod.rs`: `BagLimits` and `Limit`, the soft and hard limits from the four item limit
  constants and the pack weight, with the 7.2 values as defaults; `BagOverrides` and
  `BagLimits::overridden`, the configured store limits over them; `LegendaryKeyLimit`, default 3;
  `stack_kinds`, the material or furniture stacks a kind limit counts, and the weapon and artifact
  counts.
- `limits/obtain_total.rs`: Official `checkAndModifyTotalObtainCountAndModifyItemCount`:
  `ObtainTotals` (all ever obtained of each `globalItemLimit` material or weapon) and the cut both
  output filters start with, counted on a grant, not on a drop.
- `limits/output.rs`: Official item output caps: `ItemLimitRecords` and `ItemLimitRecord` (the
  per limit type counts since the last refresh, capped keys only, none for a type capping
  nothing), `check_output_limit` (official
  `checkOutputLimitBeforeCheckAddItemBatch`, 649 for a line past twice its cap on a forbidding
  row) and `limit_output` (official `checkOutputLimitAndModifyItemParams`, line by line after the
  total obtain cut: such a line cut, the rest counted), `roll_drop` (official
  `DropUtils::dropItems`, every drop roll: 017's roll, `RollError::Refused` past its row's
  counts, then `limit_drop`, official `checkOutputLimitAndModifyItemParamsOnDrop`, the total
  obtain cut, then each line alone, a forbidden one left out, nothing counted) and `count_output`, each after the
  daily, weekly or monthly refresh; every cap forbids under `CONST_VALUE_OUTPUT_LIMIT_SWITCH`.
- `mod.rs`: `register`, the burst rank (the store, the cooldowns, then 054's resin change),
  `ItemClass`, `AppliedVirtual`, `classify` (materials without `useOnGain`, `UsedOnGain` for the
  name card, profile picture, gain avatar, weapon skin, trace effect, extra prop, book unlock
  codex, slab buff
  (a `Material` when its buff has no row), random chest, phlogiston, card game card,
  face, back and field ops, and the four 7.2-only unlock ops,
  furniture, artifacts the pack's weights can roll, and a city's reputation exp item, the
  treasure map token, the slab token, the fleur fair token and the chess exp, obtained for their
  feature to apply),
  `stack_limit` (material or furniture row), `ActionReason` (the official type, exceed notify flag,
  message type and item limit type, `limited` official's two-argument constructor) and the
  `BagLimits` (the pack's under the preset's `BagOverrides`) and `LegendaryKeyLimit` world
  defaults.
- `notify.rs`: `item_proto` (weapons and artifacts; an expiring material's stack carries its
  `delete_info`), `notify_all` (`StoreWeightLimitNotify` from
  `BagLimits`, `PlayerStoreNotify`, then an empty 7.2 `ReliquaryPendingDataNotify`, without which
  the 7.2 client never sends an unlock), the immediate store change, and `StoreBatch` with the
  `flush_store` react system (`StoreItemChangeNotify` with equipment, material and furniture
  stacks, `StoreItemDelNotify` with the guids of stacks paid to zero, then one `ItemAddHintNotify`
  per grant, overflow transform results in their own list too), `flush_item_notifies` (one
  player's props and batch sent at once), `send_exceed_limit`, the immediate
  `CheckAddItemExceedLimitNotify` with the full stacks and stores, and `auto_pick_drop_info`
  (official `triggerItemAddEvent`'s `GadgetAutoPickDropInfoNotify`: equipment and stacks by guid,
  the rest summed per id).
- `pay.rs`: `Cost`, `CostToken` (`and` joins two), `check_cost` and `pay` for currencies,
  materials, `ActivityCoins`, slab tokens (item 122, through feature-activity's
  `SlabTokenSpend`), roguelike coins A, B and C (132 to 134, through its `RoguelikeCoinSpend`)
  and Aster credit and token (109 and 110, through its `AsterCurrencySpend`; a short
  material is `ITEM_COUNT_NOT_ENOUGH`; a material spends its earliest expiry batches),
  `check_equipment_cost` for weapons and artifacts (owned, unlocked, not worn, named once; `pay`
  despawns them), `ItemsLost`; paying resin calls 054's `resin::on_changed`.
- `persist.rs`: `ITEMS`, the `player-core/items` entry: stacks, weapons, artifacts, the item
  history, the cooldowns, the currency debt, the main stat guarantee counts, the expiry batches, the owed delete returns, the
  item limit counts, the drop row, limit type and reward counts, the obtain totals and the
  `UsedUnlocks`; trial gear is not saved.
- `relic/dust.rs`: Dust of Enlightenment: `ReliquaryDustReq` rerolls a full level artifact's
  enhancements toward two picked sub stats into a `PendingReshape` on it, `ReliquaryDustConfirmReq`
  keeps or drops it, `DustProgress` counts toward the better reshapes, and `send_pending` lists
  what waits (`ReliquaryPendingDataNotify`).
- `relic/guarantee.rs`: The artifact main stat guarantee, official `generateReliquaryMainPropId`
  past the plain roll: `MainPropGuarantees` (official `reliquary_guarantee_depot_map_`, per
  guarantee depot each guarantee row's `GuaranteeCount`), `guarantee_depot` (a rank 5 artifact whose
  main depot a guarantee row names and whose set's `guaranteeDepotId` is 1 or 2), `settle_main_prop`
  (every row's miss counted, a count outside its range restarted, the most overdue main prop of
  the artifact's depot forced and its count redrawn; a roll no row names changes nothing) and
  `main_prop`, which `relic::roll_new` runs.
- `relic/mod.rs`: Artifact stat rolls, official `generateMainPropId` and `generateAppendPropId` with
  the randomness passed in: `roll_main`, `roll_append` (a new sub stat by group, or a held one past
  three), `initial_appends`, `roll_new` (the main roll through the guarantee), and `rollable`, which `classify` asks: true only when
  every weighted main prop leaves enough weighted sub stat groups for `appendPropNum` rolls.
- `relic/offer.rs`: The Artifact Transmuter: `ReliquaryOffers` (six week cycle, kept progress,
  elixirs made, pieces defined per set), `ReliquaryOfferReq` (artifacts and exp materials into
  elixirs), `ReliquaryPurchaseReq` (elixirs into a piece with picked stats, its `ChosenProps`
  guaranteed enhancements by `add_rolls`), and `send_offers` (`ReliquaryOfferPurchaseNotify`).
- `relic/lock.rs`: `LockAssistance` (the general options, each set's custom plans and closed
  recommended ones), its requests, the batch lock, and the lock a new five-star artifact comes with.
- `relic/plan.rs`: Fast Equip: `EquipPlans` (a character's saved search plans per element and tab,
  kept as sent), their get, save and reset requests, and the stat preview of a set of artifacts.
- `relic/salvage.rs`: `ReliquaryTransferReq`, the artifact salvage: unenhanced, unlocked and unworn
  artifacts into exp materials, the rest kept on prop 10055.
- `relic/strongbox.rs`: `ReliquaryDecomposeReq`, the artifact strongbox, official
  `processReliquaryDecomposeReq`: open state 1600, the recipe, the guid counts and repeats, each
  artifact in the bag and at the recipe's rank, `check_equipment_cost` (a locked artifact
  `EQUIP_IS_LOCKED`, a worn one `FAIL` as official), then the recipe's drop rolled per target
  (all artifacts, fewer than taken), the artifacts paid and the rolled ones granted; the response
  lists their guids. A recipe without a drop id answers `FAIL`.
- `relic/upgrade.rs`: Artifact upgrade, official `reliquaryUpgrade` and `Reliquary::addExp`:
  `apply_exp` (levels, and one sub stat roll per `addPropLevels` entry crossed), `check_upgrade`
  (food artifacts and `ITEM_USE_ADD_RELIQUARY_EXP` materials, the target, a repeat or a
  stranger's food `FAIL`, Mora at the rank's cost ratio, the wasted food refusal),
  `roll_power_up` (official `randomPowerUpRate`, 1 when no row is weighted), `upgrade`, the
  `ReliquaryUpgradeReq` handler and the `RelicUpgraded` event; a worn artifact's avatar props are
  rebuilt.
- `stacks.rs`: `ItemStacks`, `Stack`, `ItemHistory` (`contains`), `UsedUnlocks` (`contains`, the
  7.2-only unlock items used on gain, none applied yet), `count`, `CurrencyDebt`,
  `set_debt` (the console's debt props), `charge_back` and `ChargeBackError` (official
  `subHcoinNegative`, the `ChargeBack` offline op's), `real_balance`, and `Currency` with its item
  ids, props, debt props, and not-enough and exceed-limit retcodes; `ActivityCoins`, the
  activity coins 7.2 avatar picks are priced in that no kind keeps (115, 127, 128, 137, 139,
  151, 152 and 190), which `count` reads; `count` reads roguelike coins A, B and C (132 to 134)
  through `RoguelikeCoinGrant`.
- `star.rs`: `SetFoodStarStateReq` and `SetReliquaryStarStateReq`, answered `FEATURE_CLOSED`: no
  starred state is kept.
- `use_item/cooldown.rs`: `ItemCooldowns`, official `item_cd_map_` in the player's game time: the
  cooldown check and start (`ItemCdGroupTimeNotify` at once), and `notify_all_cooldowns`, the
  login burst's notify that drops the ended ones.
- `use_item/mod.rs`: Item use, official `checkUseItem` and `useItem`: `UseTarget` and `UseTargets`
  (the seam's view of the field, the current, the chosen and the born screen's avatar), `check_use`
  (count, a weapon or artifact guid `ITEM_NOT_USABLE`, use limit, use level, cooldown, the seam's
  `allowed` verdict, held count, the use target, the satiation filter, then each op's own check, the
  revive dish's and the craft unlocks' included: an unlock item whose param names no recipe, forge,
  combine or furniture suite row is `FAIL`), `consume` (pays, runs `ADD_ITEM`, `COMBINE_ITEM`
  (exactly its param 0 at once, else `ITEM_COMBINE_COUNT_NOT_ENOUGH`, for one fixed line),
  `OPEN_RANDOM_CHEST`, the 7.2 `ADD_GADGET_CHAIN_LEVEL` and, on the `PLAYER_AVATAR` target (none is
  `CAN_NOT_FIND_AVATAR`), 056's `add_extra_prop` for `ADD_AVATAR_EXTRA_PROPERTY`, returns
  `ItemEffect`s for the energy, stamina, `ADD_CUR_HP`, `RELIVE_AVATAR`, `ADD_SERVER_BUFF`,
  `MAKE_GADGET` ops and the satiation fill, and `Picked` with what a selector chest's pick granted,
  emits `ItemUsed`, starts the cooldown), `gained_effects` (the same `ItemEffect`s for a material
  used on gain), `selected_items` (a selector chest's pick lines under each
  op's limit, as a battle pass claim checks them), `UseOpClaims`, `claim_use_op` and
  `claim_checked_use_op` (a claiming feature's own refusal, run before the item is taken). An item
  with any other op or target answers `ITEM_NOT_USABLE` and is kept.
- `weapon/awaken.rs`: Weapon refinement, official `onWeaponAwakenReq`, `checkWeaponAwaken` and
  `weaponAwaken` on the 7.2 shape (copies in `item_guid_list`, the `awakenMaterial` count):
  `refine` (one official step per copy or material, each paying `awakenCosts` at the rank it
  starts at), `check_awaken`, `awaken` and the `WeaponAwakenReq` handler with the affix maps and
  the wearer, the `WeaponRefined` event; a worn weapon's avatar props are rebuilt.
- `weapon/enhance.rs`: `WeaponQuestSnezhnayaEnhanceReq`, the Exaiphanes Blade at the statues of
  Snezhnaya: each statue a talk offers it at counts once (`EnhancedAt`), and the count picks the
  level, ascension and rank of the blade; the ascension's player level is checked, and what rose
  goes out as `WeaponUpgraded`, `WeaponPromoted` (one per ascension) and `WeaponRefined`; a refusal
  answers too, as the statue's scene waits for it.
- `weapon/mod.rs`: Weapon upgrade math (food exp, Mora, the wasted food refusal, level walk,
  returned ores) and official `checkWeaponUpgradeAndReturnItems`, `weaponPromote`: `check_upgrade`
  (a missing target `ITEM_NOT_EXIST`; the target, a repeat, a stranger's or an `enhanceRule` food
  `FAIL`; a full bag for the returned ores is no refusal and shows no notify), `upgrade` (grants
  the returned ores that fit their stacks), `check_promote` (its Mora cut by
  `reduced_promote_mora`, official `modifyWeaponPromoteCostScoinCostByTalent`: the best
  `PROUD_EFFECT_WEAPON_PROMOTE_REDUCE_SCOIN` passive of the player's characters for the weapon's
  type), `promote`, the `WeaponUpgradeReq`,
  `CalcWeaponUpgradeReturnItemsReq` (`ITEM_EXCEED_LIMIT` with the list when the ores won't fit)
  and `WeaponPromoteReq` handlers, the `WeaponUpgraded` and `WeaponPromoted` events; a worn
  weapon's avatar props and scene info are rebuilt. `WeaponSaleRatio`, the activity sale ratio
  feature-activity installs: each food and ore's exp times it, the returned ores counted on the
  leftover divided by it, the Mora on the plain exp.
- `weapon/tps.rs`: `TpsWeapon`, a gun of the shooter (`ITEM_TPS_WEAPON`): a bag item with a guid and
  no level, its place among those carried and its unlocked accessories; `grant_tps_weapon`, `check_carry`
  and `carry` within the pack's `SlotLimits`, `unlock_accessory`, its `Item.tps_weapon`. Kept in the items part.
