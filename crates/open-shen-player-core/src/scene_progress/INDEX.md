# Index of `scene_progress/`

The `player-core/scene-progress` part: the teleport points and areas a player has unlocked.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `mod.rs`: `SceneProgress`, `is_point_unlocked` (official `Scene::isPointUnlocked`),
  `is_area_unlocked`, `check_client_unlock`, `unlock_point` with `ScenePointUnlockNotify`,
  `unlock_area` with `SceneAreaUnlockNotify`, `unlock_all`, `set_point_hidden`,
  `set_points_hidden` (one notify for the list), `lock_point`,
  `lock_points` (one notify for the list, none when a point fails),
  `unfreeze_group_limit` with `UnfreezeGroupLimitNotify`, the `GetScenePointRsp` (with its
  `belong_uid`) and `GetSceneAreaRsp` fills, `MapAreas`, `change_map_area` with
  `MapAreaChangeNotify`, and `map_areas` (a changed area's state, else the `MapAreaConfigData` row, open when `MistOpen`).
  - [ ] **In-game:** walk up to a locked waypoint near Mondstadt and activate it; the unlock
    animation plays and the map shows it unlocked, also after a relog.
- `persist.rs`: `SCENE_PROGRESS`, the `player-core/scene-progress` entry with the changed map
  areas; a transient dungeon's points are never saved.
