# Index of `avatar/`

The `player-core/avatars` part: the avatar roster on the shared avatar entity, obtaining avatars,
the avatar save part and the avatar login notifies.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `info.rs`: `avatar_info` (prop map, fight props, life state), `avatar_data_notify` (team fields
  from `team::fill_avatar_data`), `notify_all` (the `AvatarDataNotify` burst part),
  `write_scene_info` for `AvatarSceneInfo`.
  - [ ] **In-game:** finish the born screen with a fresh account and open the party screen; the
    chosen traveler is listed at level 1 with the default wind glider.
  - [ ] **In-game:** finish the born screen; the HP bar is full and the attributes page shows the
    traveler's level 1 base HP, ATK and DEF.
- `mod.rs`: `register`, `AvatarCore`, `AvatarDepots`, `Roster`, `ChooseAvatar`, `by_id`,
  `by_guid`, `count`, `choose_avatar`, the burst rank, the `Spawned` rebuild of the roster, scene
  info and base props, which hides avatars the pack lacks and repeated avatar ids.
- `obtain.rs`: `obtain`, `ObtainOutcome`, `AddNotify`, `AvatarAddNotify`.
  - [ ] **In-game:** finish the born screen with a fresh account; the traveler holds its starting
    sword on the field and in the weapon screen (needs the initial weapon grant of plan 055).
- `persist.rs`: `AVATARS`, the `player-core/avatars` entry, `ChooseAvatar` included.
- `props.rs`: `base_props`, `rebuild_base` for `PropSources::Base`, `fight_prop_map` totals.
  - [ ] **In-game:** finish the born screen, log out, wait for the save, log in again; no born
    screen shows and the same traveler is on the field at level 1.
