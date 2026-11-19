# Index of `avatar/`

The `player-core/avatars` part: the avatar roster on the shared avatar entity, obtaining avatars,
the avatar save part and the avatar login notifies.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `info.rs`: `avatar_info` (prop map, fight props, life state, skill levels, inherent proud skills,
  equip guids, then the game's `WorldAvatarView` fill of the world-owned fields),
  `avatar_data_notify` (team fields from `team::fill_avatar_data`), `notify_all` (the
  `AvatarDataNotify` burst part), `write_scene_info` for `AvatarSceneInfo` with its weapon
  (gadget id from the weapon row, empty ability and renderer blocks), `level_prop_pair` (the
  `PROP_LEVEL` pair of `SceneEntityInfo.prop_list`).
  - [ ] **In-game:** finish the born screen with a fresh account and open the party screen; the
    chosen traveler is listed at level 1 with the default wind glider.
  - [ ] **In-game:** finish the born screen; the HP bar is full and the attributes page shows the
    traveler's level 1 base HP, ATK and DEF.
- `mod.rs`: `register`, `AvatarCore`, `AvatarDepots`, `Roster`, `ChooseAvatar`, `by_id`,
  `by_guid`, `count`, `choose_avatar`, the burst rank, the `Spawned` rebuild of the item
  summaries, roster, depots, scene info and prop sources, which hides avatars the pack lacks and
  repeated avatar ids.
- `obtain.rs`: `obtain`, `ObtainOutcome`, `AddNotify`, `AvatarAddNotify`, the initial weapon
  granted and worn.
  - [ ] **In-game:** finish the born screen with a fresh account; the traveler holds its starting
    sword on the field and in the weapon screen.
- `persist.rs`: `AVATARS`, the `player-core/avatars` entry, `ChooseAvatar`, every depot's skill
  levels and the worn weapon's link included.
- `props.rs`: `base_props`, `max_energy`, `rebuild_base` and `rebuild_equip` for
  `PropSources::Base` and `Equip`, `fight_prop_map` totals.
  - [ ] **In-game:** finish the born screen and open the traveler's attributes page; the ATK
    shown includes the Dull Blade's 23 base ATK.
  - [x] **In-game:** finish the born screen, log out, wait for the save, log in again; no born
    screen shows and the same traveler is on the field at level 1.
- `skill.rs`: `DepotState`, `ProudSkillId`, `open_depot` (the skills and inherent proud skills a
  depot opens, official `checkOpenSkillDepot`).
  - [ ] **In-game:** finish the born screen with a fresh account; the client leaves the loading
    screen and the traveler's talents page shows the normal attack at level 1.
