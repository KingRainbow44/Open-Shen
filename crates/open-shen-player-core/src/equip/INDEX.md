# Index of `equip/`

Wearing and taking off weapons and artifacts on the avatar entity: the relation part of the
equipment, the props come from `avatar/props/mod.rs`.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `mod.rs`: `EquipSlot` (the client's `EquipType`, `relic_index`), `check_wear` and `wear`
  (official `EquipComp::wearEquip`: a swap with the item's wearer, a weapon of another type
  or the shooter's refused), `check_takeoff` and `takeoff` (the weapon stays on), `equip_change_notify` (the
  `AvatarEquipChangeNotify` of one slot), `EquipChange` and the `EquipChanged` event, one per
  official `internalWearEquip` or `internalTakeOffEquip` in official order (a swap's take-offs
  first).
