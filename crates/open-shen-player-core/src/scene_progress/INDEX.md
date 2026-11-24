# Index of `scene_progress/`

The `player-core/scene-progress` part: the teleport points, areas, world scene locks, forces,
map pins and gadget chain levels a player owns.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `chains.rs`: `GadgetChains` (official `gadget_chain_level_map_`), `chain_level`,
  `set_chain_level` (clamped to `maxLevel`, `ChainNotify` for `GadgetChainLevelChangeNotify`,
  `GadgetChainLevelChanged`), the `Login` seeding from `GadgetChainExcelConfigData` and
  `GadgetChainLevelUpdateNotify` in the login burst.
- `marks.rs`: `MapMarks`, `MapMark` (positions compared by bits), `MarkOp`, `mark_map` (official
  `onMarkMapReq` without the word filter, `MAX_MAP_MARKS` 350), the `MarkMapReq` handler and
  `notify_all_marks` (`AllMarkPointNotify`, which the seam sends on each scene entry).
  - [x] **In-game:** add, rename and remove a custom map pin; each change shows on the map and the
    pins survive a relog.
- `mod.rs`: `SceneProgress` (`iter`), `is_point_unlocked` (official `Scene::isPointUnlocked`),
  `is_area_unlocked`, `check_client_unlock`, `unlock_point` with `ScenePointUnlockNotify`,
  `unlock_area` with `SceneAreaUnlockNotify`, `unlock_all` (leaves a door to its quest when a
  step locks it or each dungeon is a story one or a step's `ENTER_DUNGEON` goal; returns
  `Unlocked`, whose `events` the caller emits),
  `set_point_hidden`, `set_points_hidden` (one notify for the list),
  `lock_point`, `lock_points` (one notify for the list, none when a point fails),
  `relock_points` (drops unlock records back to the config's lock and counts them, for the
  console),
  `unfreeze_group_limit` with `UnfreezeGroupLimitNotify`, the `GetScenePointRsp` (with its
  `belong_uid`) and `GetSceneAreaRsp` fills, `MapAreas`, `change_map_area` with
  `MapAreaChangeNotify`, `map_areas` (a changed area's state, else the `MapAreaConfigData` row, open when `MistOpen`), `open_all` (one notify), `unlock_scene` and
  `lock_scene` (official `unlockPlayerWorldScene` and `lockPlayerWorldScene`, `SceneUnlocked`
  and `SceneLocked`), `set_forces` (`ForceState`, `ForceChanged` per change).
  - [x] **In-game:** walk up to a locked waypoint near Mondstadt and activate it; the unlock
    animation plays and the map shows it unlocked, also after a relog.
  - [ ] **In-game:** on a fresh account before Prologue Act II, run `unlockmap @<uid>`, then
    `tp 1762 238 -962 3 @<uid>`; the Fatui hideout door offers no F option for Chasing Shadows
    (point 113), Eula's story quest (point 262) or dungeon 1302 (point 1862).
  - [ ] **In-game:** on an account that has not finished quest 500103, run `unlockmap @<uid>`,
    then `tp -1875 55 9072 3 @<uid>`; mirror door 1307 offers no F option for dungeon 1213.
- `persist.rs`: `SCENE_PROGRESS`, the `player-core/scene-progress` entry with the changed map
  areas, the world scene lock, the unlocked forces, the map pins and the gadget chains; a
  transient dungeon's points are never saved.
