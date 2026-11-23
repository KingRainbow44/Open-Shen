# Index of `equip/`

Wearing and taking off weapons and artifacts on the avatar entity: the relation part of the
equipment, the props come from `avatar/props.rs`.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `mod.rs`: `EquipSlot` (the client's `EquipType`, `relic_index`), `check_wear` and `wear`
  (official `EquipComp::wearEquip`: a swap with the item's wearer, a weapon of another type
  refused), `check_takeoff` and `takeoff` (the weapon stays on), `equip_change_notify` (the
  `AvatarEquipChangeNotify` of one slot), the `EquipChanged` event per changed avatar.
  - [x] **In-game:** equip a weapon from the bag on an avatar; the weapon shows on the field and
    in the character screen, and the attributes page adds its base ATK and sub stat.
  - [ ] **In-game:** equip a weapon held by another avatar; the two avatars swap weapons and both
    attribute pages change.
  - [ ] **In-game:** equip an artifact, then take it off; its main and sub stats show on the
    attributes page while worn and leave with it.
  - [x] **In-game:** equip two artifacts of one set; the set's two-piece bonus shows as active and
    its prop is on the attributes page.
