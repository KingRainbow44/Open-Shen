# Index of `item/`

The `player-core/items` part: the stack map with the currencies and furniture, weapon and
artifact entities, granting and paying, bag limits, the store notifies and the items save part.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `awaken.rs`: Weapon refinement, official `onWeaponAwakenReq`, `checkWeaponAwaken` and
  `weaponAwaken` on the 7.2 shape (copies in `item_guid_list`, the `awakenMaterial` count):
  `refine` (one official step per copy or material, each paying `awakenCosts` at the rank it
  starts at), `check_awaken`, `awaken` and the `WeaponAwakenReq` handler with the affix maps and
  the wearer, the `WeaponRefined` event; a worn weapon's avatar props are rebuilt.
  - [x] **In-game:** refine a weapon with a duplicate of itself; the result screen shows rank 2,
    the duplicate leaves the bag, the Mora shown is spent, and the weapon's passive text shows
    its rank 2 values.
  - [x] **In-game:** refine a weapon with two duplicates at once; it reaches rank 3 and both
    duplicates and both steps' Mora are spent.
  - [ ] **In-game:** refine a weapon whose refinement takes a material (such as one with
    `awakenMaterial` 200103) with one of that material; it reaches rank 2 and the material
    count drops by one.
- `cooldown.rs`: `ItemCooldowns`, official `item_cd_map_` in the player's game time: the
  cooldown check and start (`ItemCdGroupTimeNotify` at once), and `notify_all_cooldowns`, the
  login burst's notify that drops the ended ones.
  - [x] **In-game:** eat a stamina dish, log out and back in within five minutes; the dish still
    shows its cooldown in the bag.
- `destroy.rs`: `DestroyMaterialReq` (no on-scene check), official `destroyItemAndReturnMaterial`:
  `check_destroy` (official `validDestroyMaterial`: zero counts, guids held short, rows without
  `DESTROY_RETURN_MATERIAL` or with unequal return lists, then the material and gear checks),
  `destroy` (pays with `DESTROY_MATERIAL`, then each summed return whole when the bag takes it,
  else cut to its stack room, an unknown id left out, no exceed notify) and
  `on_destroy_material`, whose response lists the returns with a count.
  - [x] **In-game:** `give 11301 1 @100000005` (Cool Steel), then destroy it from the bag's
    weapon page; it leaves the bag and three Enhancement Ore (104011) are added.
  - [x] **In-game:** `give 100011 5 @100000005`, then destroy two from the bag's material page;
    three are left and nothing is added.
  - [ ] **In-game:** on a pack with `Server/ReliquaryMainStatWeight.json` and
    `Server/ReliquarySubStatWeight.json`, `give 51110 1 @100000005` (a one-star artifact), then
    destroy it from the bag's artifact page; it leaves the bag and Mora rises by 420.
- `equipment.rs`: `Weapon`, `Reliquary`, `EquipLock`, `EquipInit`, `ItemError`, the weapon spawn
  with its guid and `initialLockState` lock, the artifact spawn with its rolled main and sub stats,
  `EquipSummary` for weapons and artifacts, `write_summaries`, which the avatars' `Spawned` hook
  runs, and `set_lock`, official `setEquipLockState`, whose store change carries the new lock.
  `TrialEquip` and `spawn_trial_equip`: a trial avatar's gear, its child, so outside the bag.
  - [x] **In-game:** lock a weapon in the bag, then unlock it; the gate trace shows
    `ReliquaryPendingDataNotify` on 229 in the login burst and a `SetEquipLockStateReq` with
    `is_locked` false on the unlock click, the lock icon shows and clears on the tile and the
    detail pane, and after a relog the weapon keeps the last state.
- `grant.rs`: `grant`, `check_grant`, `check_loose` (its sets with no notify from
  `loose_exceeded`), `grant_or_mail` (`SendOverflowMail`),
  `grant_with_stack_limit`, `room_for`, `GrantReport`, `GrantOrMail`, `ObtainedItem`, and
  `grant_equipment`, whose `StoreItemChangeNotify` goes out at once. `grant` loses Genesis;
  recharge adds it with `add_mcoin` (official `addMcoin`: debt first, props notify, no hint).
  A currency grant repays its `CurrencyDebt` first; a resin grant calls 054's
  `resin::on_changed`. Adventure exp goes to 054's
  `add_exp`, and its overflow transform is granted in the same grant; avatar exp goes to 056's
  `avatar::add_exp` for each active-team avatar, friendship exp (105) to 056's
  `fetter::add_team_exp`. `grant_with_stack_limit` cuts each material and
  furniture line to its stack room first, as official `addItemBatchWithStackLimit`. A full store refused by either check sends
  `CheckAddItemExceedLimitNotify` when the `ActionReason` shows it; `grant_or_mail` never does.
  The checks cap Legendary Key at `LegendaryKeyLimit`; `grant` does not. Materials stack past
  `stackLimit` in `grant`, and furniture added to a held stack is clipped at it, each furniture
  line in turn; the checks refuse a full stack or a new kind past its own kind limit, and
  `check_grant` refuses virtual furniture with `FAIL`. Artifacts are pieces under the artifact
  limits, as weapons under theirs. A `useOnGain` name card or profile picture item unlocks the
  card (with `UnlockNameCardNotify`) or the picture, a weapon skin item unlocks the skins its
  param lists, a costume item its costume, a 7.2 talent material item adds its avatar's
  constellation material per use, and an avatar card runs 056's
  `gain_from_card` with the grant's reason and counts as one use per line; each is reported
  obtained at the used count and never stored, the rest of the line logged and reported lost.
  A book's `ITEM_USE_UNLOCK_CODEX` and the four `ITEM_USE_GAIN_GCG_*` ops run nothing here: the
  codex and feature-gcg unlock them on the `ItemUsed`.
  - [ ] **In-game:** with feature-achievement's books codex merged, grant book item 100178
    through a command; the Archive's books page lists entry 50001001 with the new-entry dot, the
    bag holds no 100178, and the entry stays after a relog.
  - [ ] **In-game:** grant a name card item (210002) through a command; the unlock popup shows
    and the profile page lists the card as unlocked, also after a relog.
  - [ ] **In-game:** on a pack with `Server/ReliquaryMainStatWeight.json` and
    `Server/ReliquarySubStatWeight.json`, open a common Mondstadt chest (drop tag `解谜低级蒙德`);
    it opens, Mora, the materials and a 1 to 3 star artifact reach the bag, and the artifact's
    detail shows a main stat and its sub stats. On a pack without both overlays, the same chest
    refuses and stays closed.
  - [ ] **In-game:** with 2700 artifacts in the bag (the 7.2 soft limit, or a lower
    `[game.player.bag] relics` soft limit), open a chest that can drop an artifact; the full-bag
    notice shows and nothing is picked up.
  - [ ] **In-game:** at adventure rank 60, grant 100 adventure exp through a command; Mora rises
    by 1000 and the pickup popup lists it as converted.
  - [x] **In-game:** with a four-avatar field team, grant 1000 of item 101 (avatar exp) through a
    command; each of the four gains 1000 exp in its details, an avatar off the team gains none.
  - [x] **In-game:** finish the born screen with a fresh account and open the weapon tab of the
    bag; the Dull Blade is listed at level 1 and shown as equipped by the traveler.
  - [x] **In-game:** grant 1000 Mora and a Dull Blade in one command grant; the Mora counter
    rises by 1000, the blade appears in the weapon tab, and the pickup popup lists both.
  - [ ] **In-game:** with the weapon bag at its soft limit, open a chest whose drop is only Mora
    and a weapon; nothing from the chest is picked up. With weapon room, the same chest's Mora and
    weapon reach the bag.
  - [ ] **In-game:** fill the weapon bag to the soft limit, then claim a quest reward of only a
    weapon and Mora; nothing reaches the bag and the whole reward arrives by mail. With weapon
    room, the same reward reaches the bag.
  - [ ] **In-game:** finish the born screen with a fresh account, then obtain a second Dull Blade;
    the pickup popup does not mark it as new.
  - [ ] **In-game:** once a world pickup calls `check_loose`, fill the weapon bag to its soft
    limit and open a chest that drops a weapon; the client shows its full bag notice and nothing
    from the chest is picked up.
- `limits.rs`: `BagLimits` and `Limit`, the soft and hard limits from the four item limit
  constants and the pack weight, with the 7.2 values as defaults; `BagOverrides` and
  `BagLimits::overridden`, the configured store limits over them; `LegendaryKeyLimit`, default 3;
  `stack_kinds`, the material or furniture stacks a kind limit counts, and the weapon and artifact
  counts.
- `mod.rs`: `register`, the burst rank (the store, the cooldowns, then 054's resin change),
  `ItemClass`, `AppliedVirtual`, `classify` (materials without `useOnGain`, `UsedOnGain` for the
  name card, profile picture, gain avatar, weapon skin, book unlock codex and card game card,
  face, back and field ops,
  furniture, artifacts the pack's weights can roll, and a city's reputation exp item, obtained
  for the city's feature to apply),
  `stack_limit` (material or furniture row), `ActionReason` (the official type, exceed notify flag
  and message type) and the `BagLimits` (the pack's under the preset's `BagOverrides`) and
  `LegendaryKeyLimit` world defaults.
- `notify.rs`: `item_proto` (weapons and artifacts), `notify_all` (`StoreWeightLimitNotify` from
  `BagLimits`, `PlayerStoreNotify`, then an empty 7.2 `ReliquaryPendingDataNotify`, without which
  the 7.2 client never sends an unlock), the immediate store change, and `StoreBatch` with the
  `flush_store` react system (`StoreItemChangeNotify` with equipment, material and furniture
  stacks, `StoreItemDelNotify` with the guids of stacks paid to zero, then one `ItemAddHintNotify`
  per grant, overflow transform results in their own list too), `flush_item_notifies` (one
  player's props and batch sent at once), `send_exceed_limit`, the immediate
  `CheckAddItemExceedLimitNotify` with the full stacks and stores, and `auto_pick_drop_info`
  (official `triggerItemAddEvent`'s `GadgetAutoPickDropInfoNotify`: equipment and stacks by guid,
  the rest summed per id).
  - [ ] **In-game:** pick a Windwheel Aster, open the materials tab; it is listed with its count.
    Log out, wait for the save, log in; the tab lists the same count.
  - [x] **In-game:** finish the born screen, log out, wait for the save, log in again; the weapon
    tab still lists the Dull Blade on the traveler and the bag header shows 2000 weapons as the
    limit.
- `pay.rs`: `Cost`, `CostToken` (`and` joins two), `check_cost` and `pay` for currencies and
  materials (a short material is `ITEM_COUNT_NOT_ENOUGH`), `check_equipment_cost` for weapons and
  artifacts (owned, unlocked, not worn, named once; `pay` despawns them), `ItemsLost`; paying resin
  calls 054's `resin::on_changed`.
- `persist.rs`: `ITEMS`, the `player-core/items` entry: stacks, weapons, artifacts, the item
  history, the cooldowns and the currency debt; trial gear is not saved.
  - [x] **In-game:** obtain an artifact, note its main and sub stats, log out, wait for the save,
    log in; the bag shows the same artifact with the same stats.
  - [x] **In-game:** grant Mora, log out, wait for the save, log in again; the bag shows the same
    Mora count.
- `relic.rs`: Artifact stat rolls, official `generateMainPropId` and `generateAppendPropId` with
  the randomness passed in: `roll_main`, `roll_append` (a new sub stat by group, or a held one past
  three), `initial_appends`, `roll_new`, and `rollable`, which `classify` asks: true only when
  every weighted main prop leaves enough weighted sub stat groups for `appendPropNum` rolls.
- `relic_upgrade.rs`: Artifact upgrade, official `reliquaryUpgrade` and `Reliquary::addExp`:
  `apply_exp` (levels, and one sub stat roll per `addPropLevels` entry crossed), `check_upgrade`
  (food artifacts and `ITEM_USE_ADD_RELIQUARY_EXP` materials, the target, a repeat or a
  stranger's food `FAIL`, Mora at the rank's cost ratio, the wasted food refusal),
  `roll_power_up` (official `randomPowerUpRate`, 1 when no row is weighted), `upgrade`, the
  `ReliquaryUpgradeReq` handler and the `RelicUpgraded` event; a worn artifact's avatar props are
  rebuilt.
  - [x] **In-game:** level an artifact from +0 to +4 with Sanctifying Unction; the result screen
    shows +4 and one sub stat added or raised, never the main stat, and the Mora shown is spent.
  - [x] **In-game:** feed an artifact with another artifact; the fed one leaves the bag and the
    level bar rises.
- `stacks.rs`: `ItemStacks`, `Stack`, `ItemHistory` (`contains`), `count`, `CurrencyDebt`,
  `set_debt` (the console's debt props), `charge_back` and `ChargeBackError` (official
  `subHcoinNegative`, the `ChargeBack` offline op's), `real_balance`, and `Currency` with its item
  ids, props, debt props, and not-enough and exceed-limit retcodes.
- `use_item.rs`: Item use, official `checkUseItem` and `useItem`: `UseTarget` and `UseTargets`
  (the seam's view of the field, the current and the chosen avatar), `check_use` (count, a weapon
  or artifact guid `ITEM_NOT_USABLE`, use limit, use level, cooldown, held count, the use target,
  the satiation filter, then each op's own check, the revive dish's included), `consume` (pays,
  runs `ADD_ITEM` and `OPEN_RANDOM_CHEST`, returns `ItemEffect`s for the energy, stamina,
  `ADD_CUR_HP`, `RELIVE_AVATAR`, `ADD_SERVER_BUFF` ops and the satiation fill, emits `ItemUsed`,
  starts the cooldown), `UseOpClaims` and `claim_use_op`. An item with any other op or the
  `PLAYER_AVATAR` target answers `ITEM_NOT_USABLE` and is kept.
  - [ ] **In-game:** sprint until the stamina wheel is half empty, eat a stamina dish (108034);
    the wheel rises by 40 and the dish shows a five minute cooldown.
  - [x] **In-game:** use two Fragile Resin; resin rises by 120 and two leave the bag.
  - [x] **In-game:** eat a Sweet Madame with an injured avatar; its HP bar rises, up to max HP.
  - [x] **In-game:** eat a Sweet Madame on an avatar missing more than 22% of max HP plus 1200;
    its HP bar rises by exactly 22% of max HP plus 1200.
- `weapon.rs`: Weapon upgrade math (food exp, Mora, the wasted food refusal, level walk, returned
  ores) and official `checkWeaponUpgradeAndReturnItems`, `weaponPromote`: `check_upgrade` (a
  missing target `ITEM_NOT_EXIST`; the target, a repeat, a stranger's or an `enhanceRule` food
  `FAIL`; a full bag for the returned ores is no refusal and shows no notify), `upgrade` (grants
  the returned ores that fit their stacks), `check_promote`, `promote`, the `WeaponUpgradeReq`,
  `CalcWeaponUpgradeReturnItemsReq` (`ITEM_EXCEED_LIMIT` with the list when the ores won't fit)
  and `WeaponPromoteReq` handlers, the `WeaponUpgraded` and `WeaponPromoted` events; a worn
  weapon's avatar props and scene info are rebuilt.
  - [x] **In-game:** level a five-star weapon with one Mystic Enhancement Ore; it shows level 7
    and 1000 Mora is spent.
  - [x] **In-game:** level a weapon with enhancement ores past its cap; the cost the upgrade
    screen previewed is what is spent, and the overflow returns as enhancement ores in the result
    popup.
  - [x] **In-game:** feed a weapon with a spare Dull Blade; the blade leaves the bag and the
    level bar rises.
  - [x] **In-game:** lock a weapon, then try to use it as enhancement material; it cannot be
    selected, or the upgrade is refused.
  - [x] **In-game:** ascend a weapon at its level cap with the materials; the cap shown rises, the
    materials and Mora leave the bag, and the worn weapon's base ATK on the attributes page
    rises.
