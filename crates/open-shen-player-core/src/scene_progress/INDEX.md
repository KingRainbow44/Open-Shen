# Index of `scene_progress/`

The `player-core/scene-progress` part: the teleport points, areas, world scene locks, forces,
map pins, gadget chain levels, tree hits and seen monsters a player owns.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `chains.rs`: `GadgetChains` (official `gadget_chain_level_map_`), `chain_level`,
  `set_chain_level` (clamped to `maxLevel`, `ChainNotify` for `GadgetChainLevelChangeNotify`,
  `GadgetChainLevelChanged`), `chain_buff` (the level's `buffList` entry), the `Login` seeding
  from `GadgetChainExcelConfigData` and `GadgetChainLevelUpdateNotify` in the login burst, and
  `send_owner_levels`, 7.2's `SceneOwnerGadgetChainLevelNotify` with the owner's levels for a guest
  entering the world.
- `map_layers.rs`: `MapLayers` (the 7.2 map layers quests unlocked and the groups the client
  asked for), `set_map_layers` (the recovered `SET_MAP_LAYER_UNLOCK_STATE`: a layer the pack
  places in no scene refuses the list), `unlock_map_layer_group` and its `UnlockMapLayerGroupReq`
  handler (a group placed in no scene `FAIL`), each raising `MapLayersChanged` only when it moved
  something, the `EnterMapLayerReq` handler (retcode 0, the layer kept nowhere), and
  `map_layer_scenes` and `map_layer_group_scenes` (every layer scene, with its unlocked layers,
  and with the asked-for groups and those of the unlocked layers).
- `marks/mod.rs`: `MapMarks`, `MapMark` (positions compared by bits), `MarkOp`, `mark_map` (official
  `onMarkMapReq` without the word filter, `MAX_MAP_MARKS` 350), the `MarkMapReq` and
  `DeleteMapMarkListReq` handlers,
  `notify_all_marks` (`AllMarkPointNotify`, which the seam sends on each scene entry) and the
  login hook clearing pins on scenes whose row deletes them.
- `marks/tips.rs`: `element_trial_points` (each element trial dungeon's entrance point, once) and
  the `GetMapMarkTipsReq` handler (official `onGetMapMarkTipsReq`: one `DUNGEON_ELEMENT_TRIAL`
  entry, sent even when empty).
- `mod.rs`: `SceneProgress` (`iter`), `is_point_unlocked` (official `Scene::isPointUnlocked`),
  `is_area_unlocked`, `unlocked_map_tags` (the region switcher's reached nations),
  `check_client_unlock`, `unlock_point` with `ScenePointUnlockNotify`
  (refused for a point `hold_unexplored` holds until `release_unexplored`, official
  `not_explored_set`), `unlock_area` with `SceneAreaUnlockNotify`, `unlock_all` (only the points of
  its `MapCategory`, and the areas only for `All`, `Statues` and `World`; skips a held point
  and one an activity cond locks again on expiry;
  leaves a door to its quest when a step locks it or each dungeon is a story one or a step's
  `ENTER_DUNGEON` goal; returns `Unlocked`, whose `events` the caller emits),
  `set_point_hidden`, `set_points_hidden` (one notify for the list),
  `lock_point`, `lock_points` (one notify for the list, none when a point fails),
  `relock_points` (drops unlock records back to the config's lock and counts them, for the
  console), `relock_event_points` (relocks the recorded expiring points none of whose conds is
  held),
  `unfreeze_group_limit` with `UnfreezeGroupLimitNotify`, the `GetScenePointRsp` (with its
  `belong_uid`) and `GetSceneAreaRsp` fills, `MapAreas`, `change_map_area` with
  `MapAreaChangeNotify`, `map_areas` (a changed area's state, else the `MapAreaConfigData` row, open when `MistOpen`), `open_all` (one notify), `unlock_scene` and
  `lock_scene` (official `unlockPlayerWorldScene` and `lockPlayerWorldScene`, `SceneUnlocked`
  and `SceneLocked`), `set_forces` (`ForceState`, `ForceChanged` per change).
- `persist.rs`: `SCENE_PROGRESS`, the `player-core/scene-progress` entry with the changed map
  areas, the world scene lock, the unlocked forces, the map pins, the gadget chains, the
  obtained wood types, the map layers and groups and the seen monsters; a transient dungeon's points and the held
  entrances are never saved.
- `seen_monsters.rs`: `SeenMonsters` (official `monster_seen_set_`), `add_seen_monster` (official
  `addSeenMonster`: no row `FAIL`, a repeat silent, a new id kept with `AddSeenMonsterNotify` and
  `MonsterSeen`), the `SeeMonsterReq` handler and `AllSeenMonsterNotify` in the login burst, before
  the gadget chains.
- `trees.rs`: Official `hitTree` past its scene and type checks: `HitTrees` (runtime, the last
  drop and the remembered trees), `HitTreeRules` (`CONST_VALUE_HIT_TREE_DROP_PARAM` and
  `_PROB`), `hit` (cooldown, spot match, least recently hit eviction, chance by drops),
  `QuickHitLimits` and `quick_hit` (official `getWidgetQuickHitTreeOutput` for one tree type:
  each tree spent, the drops it still owed) and the saved `ObtainedWoodTypes`.
