# Index of `item/`

The `player-core/items` part: the stack map with the currencies, weapon entities, granting and
paying, bag limits, the store notifies and the items save part.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `equipment.rs`: `Weapon`, `EquipLock`, `EquipInit`, `ItemError`, the weapon spawn with its guid
  and `initialLockState` lock, and `EquipSummary` with `write_summaries`, which the avatars'
  `Spawned` hook runs.
- `grant.rs`: `grant`, `check_grant`, `check_loose`, `grant_or_mail` (`SendOverflowMail`),
  `room_for`, `GrantReport`, `GrantOrMail`, `ObtainedItem`, and `grant_equipment`, whose
  `StoreItemChangeNotify` goes out at once. A currency grant repays its `CurrencyDebt` first; a
  resin grant calls 054's `resin::on_changed`. Adventure exp goes to 054's `add_exp`, and its
  overflow transform is granted in the same grant. A full store refused by either check sends
  `CheckAddItemExceedLimitNotify` when the `ActionReason` shows it; `grant_or_mail` never does.
  The checks cap Legendary Key at `LegendaryKeyLimit`; `grant` does not. Materials stack past
  `stackLimit` in `grant`; the checks refuse a full stack or a new kind past the kind limit.
  - [ ] **In-game:** at adventure rank 60, grant 100 adventure exp through a command; Mora rises
    by 1000 and the pickup popup lists it as converted.
  - [ ] **In-game:** finish the born screen with a fresh account and open the weapon tab of the
    bag; the Dull Blade is listed at level 1 and shown as equipped by the traveler.
  - [ ] **In-game:** grant 1000 Mora and a Dull Blade in one command grant; the Mora counter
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
  constants and the pack weight, with the 7.2 values as defaults; `LegendaryKeyLimit`, default 3;
  `material_kinds`, the material stacks a kind limit counts.
- `mod.rs`: `register`, the burst rank (the store, then 054's resin change), `ItemClass`,
  `AppliedVirtual`, `classify` (materials without `useOnGain` included), `stack_limit`,
  `ActionReason` (the official type, exceed notify flag and message type) and the `BagLimits` and
  `LegendaryKeyLimit` world defaults.
- `notify.rs`: `item_proto`, `notify_all` (`StoreWeightLimitNotify` from `BagLimits`,
  `PlayerStoreNotify`), the immediate store change, and `StoreBatch` with the `flush_store` react
  system (`StoreItemChangeNotify` with weapons and material stacks, then one `ItemAddHintNotify`
  per grant, overflow transform results in their own list too), and `send_exceed_limit`, the
  immediate `CheckAddItemExceedLimitNotify` with the full stacks and stores.
  - [ ] **In-game:** pick a Windwheel Aster, open the materials tab; it is listed with its count.
    Log out, wait for the save, log in; the tab lists the same count.
  - [ ] **In-game:** finish the born screen, log out, wait for the save, log in again; the weapon
    tab still lists the Dull Blade on the traveler and the bag header shows 2000 weapons as the
    limit.
- `pay.rs`: `Cost`, `CostToken`, `check_cost` and `pay` for currencies, `ItemsLost`; paying resin
  calls 054's `resin::on_changed`.
- `persist.rs`: `ITEMS`, the `player-core/items` entry: stacks, weapons, the item history and the
  currency debt.
  - [ ] **In-game:** grant Mora, log out, wait for the save, log in again; the bag shows the same
    Mora count.
- `stacks.rs`: `ItemStacks`, `Stack`, `ItemHistory`, `count`, `CurrencyDebt`, and `Currency` with
  its item ids, props, debt props, and not-enough and exceed-limit retcodes.
