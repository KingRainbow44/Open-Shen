# Index of `open-shen-script-feature-exploration/`

The binding crate for feature-exploration (plan 053): the blossom, bounty, city level, offering
level, Aranara, group link and region search `ScriptLib` functions, each on the scene owner's
records, `StopFishing`, and the death zone and regional play functions.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/lib.rs`: `PLUGIN` (`script-feature-exploration`), the installer pushed into 046's
  `VmInstallers` after the core's.
- `src/open_world/blossom.rs`: The blossom schedule reads and writes (a state set hands the camp
  group's variables to `BlossomProgressFinished`), `RefreshBlossomDropRewardByGroupId` and
  `RefreshBlossomGroup` (a camp move, or the core's `RefreshGroup` then the next round), the
  `WorldOwnerBlossomScheduleInfoNotify` to the group's viewers and `EVENT_BLOSSOM_PROGRESS_FINISH`.
  `CreateBlossomChestByGroupId` checks feature-exploration's `chest_plan`, creates the chest through
  world-gadget's `chest::blossom::create` for every player in the world, and sends
  `BlossomChestCreateNotify` to the group's viewers.
- `src/open_world/fishing.rs`: `StopFishing`, 0 for a player in the frame's scene after
  world-gadget's fish pool exit with its notify (official `exitCurFishPool`), -1 otherwise.
- `src/open_world/group_link.rs`: `ActivateGroupLinkBundle`, `DeactivateGroupLinkBundle`,
  `FinishGroupLinkBundle`, their `ByBundleId` forms and `updateBundleMarkShowStateByGroupId` on
  069's `group_link` for the scene owner, a group read through `bundle_of_group`.
- `src/open_world/hunting.rs`: `RefreshHuntingClueGroup` (feature-exploration's `clue_spawns` on the
  group's script points: the clue monsters, the clue gather at level 1 for the owner's eyes
  only, or the bounty with its level route; a failed spawn is skipped) and `GetHuntingMonsterExtraSuiteIndexVec`
  (`extra_suites`).
- `src/open_world/mod.rs`: Open-world binding module list: blossoms, fishing, group links, hunting,
  region searches and regional plays.
- `src/open_world/region_search.rs`: `AddRegionSearchProgress` and `AddRegionRecycleProgress` on the
  scene owner's held plays (069's `region_search`): 0 for a region some region search play searches,
  -1 otherwise or without the owner. A search add then sends the world the owner's
  `RegionSearchNotify`; a recycle add sends nothing.
- `src/open_world/regional_play.rs`: `GetDeathZoneStatus` and `ChangeDeathZone` on the owner's death
  zone map (feature-exploration's `open_world::regional_play::death_zone`, over its zone configs:
  the game's matched zones or the optional `Server/ConfigDeathZone.json`; id 0 is the frame's
  group's zone): the status 1 or 0, a changed zone sending the world `DeathZoneInfoNotify` and
  raising `EVENT_DEATH_ZONE_STATUS_CHANGE` on the zone's active groups, -1 for a zone the config or
  map lacks. `GetRegionalPlayVarValue`, `SetRegionalPlayVarValue`, `AddRegionalPlayVarValue` and
  `SetDarkPressureLevel` over feature-exploration's `open_world::regional_play` (an online uid's
  held play, its range; the context player's last play): -1 when refused, 0.0 for a var no held play
  set.
- `src/owner.rs`: `GetHostCityLevel`, `GetOfferingLevel`,
  `GetAranaraCollectableCountByTypeAndState` and `RecieveAllAranaraCollectionByType` (with
  `EVENT_ARANARA_COLLECTION_COLLECTED` on its active group); `scene_owner`.
- `src/testing.rs`: Test harness: the owner entered into scene 3 through the handshake, groups 7
  (one camp's and a monster clue group, a gadget at the born point so the owner views it, a
  blossom chest config and two points, recording the finish and collected events; its load
  refreshes a live camp to suite 2, whose refresh creates the outcrop config), 8 (with 7,
  one group link bundle's), 9 (a gather clue group), 10 (a final group, and a second bundle's)
  and 11 (a clue group whose clue monster fails to spawn), with `camped` the camp live before the
  loads and 12 (900 gadgets) loading in the same settle, a blossom refresh, camp and chest,
  hunting group, clue and bounty rows, four Aranara rows, one region search play and its search,
  two death zones (one over groups 7 and 8, group 7 recording the status change event), the
  Michiae Matsuri play over scene 7 with its erosion rows (`put_michiae` starts it),
  the owner's records set by each test,
  the `Record` probe.
