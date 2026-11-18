# Index of `item/`

The `player-core/items` part: weapon entities, granting them, the store notifies and the items
save part.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `equipment.rs`: `Weapon`, `EquipLock`, `EquipInit`, `ItemError`, the weapon spawn with its guid
  and `initialLockState` lock, and `EquipSummary` with `write_summaries`, which the avatars'
  `Spawned` hook runs.
- `grant.rs`: `grant_equipment`, `GrantReport`, `ObtainedItem`; the grant sends its
  `StoreItemChangeNotify` at once.
  - [ ] **In-game:** finish the born screen with a fresh account and open the weapon tab of the
    bag; the Dull Blade is listed at level 1 and shown as equipped by the traveler.
- `mod.rs`: `register`, the burst rank.
- `notify.rs`: `item_proto`, `notify_all` (`StoreWeightLimitNotify`, `PlayerStoreNotify`), the
  store change notify.
  - [ ] **In-game:** finish the born screen, log out, wait for the save, log in again; the weapon
    tab still lists the Dull Blade on the traveler and the bag header shows 2000 weapons as the
    limit.
- `persist.rs`: `ITEMS`, the `player-core/items` entry, weapons only.
