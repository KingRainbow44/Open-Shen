# Index of `avatar/`

The `player-core/avatars` part: the avatar roster on the shared avatar entity, obtaining avatars,
the avatar save part and the avatar login notifies.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `info.rs`: `avatar_info`, `avatar_data_notify` (team fields from `team::fill_avatar_data`),
  `notify_all` (the `AvatarDataNotify` burst part), `write_scene_info` for `AvatarSceneInfo`.
  - [ ] **In-game:** finish the born screen with a fresh account and open the party screen; the
    chosen traveler is listed at level 1 with the default wind glider.
- `mod.rs`: `register`, `AvatarCore`, `AvatarDepots`, `Roster`, `by_id`, `count`, the `Spawned`
  rebuild of the roster and scene info.
- `obtain.rs`: `obtain`, `ObtainOutcome`, `AddNotify`, `AvatarAddNotify`.
- `persist.rs`: `AVATARS`, the `player-core/avatars` entry.
  - [ ] **In-game:** finish the born screen, log out, wait for the save, log in again; no born
    screen shows and the same traveler is on the field at level 1.
