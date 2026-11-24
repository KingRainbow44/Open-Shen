# Index of `open-shen-script-feature-exploration/`

The binding crate for feature-exploration (plan 053): the blossom, bounty, city level, offering
level, Aranara, group link and region search `ScriptLib` functions, each on the scene owner's
records, `StopFishing`, and the death zone and regional play functions.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/blossom.rs`: The blossom schedule reads and writes, `RefreshBlossomDropRewardByGroupId`
  and `RefreshBlossomGroup` (a camp move, or the core's `RefreshGroup` then the next round), the
  `WorldOwnerBlossomScheduleInfoNotify` to the group's viewers and `EVENT_BLOSSOM_PROGRESS_FINISH`.
  `CreateBlossomChestByGroupId` checks feature-exploration's `chest_plan`, creates the chest
  through world-gadget's `blossom_chest::create` for every player in the world, and sends
  `BlossomChestCreateNotify` to the group's viewers.
  - [ ] **In-game:** at today's Mondstadt blossom on group 133001375 (scene 3), touch it; the
    monsters spawn, the progress bar fills with each kill, and the last kill ends the round.
  - [ ] **In-game:** `tp 1561 268 -1325 3` while group 133001375 holds today's blossom, touch it
    and kill the wave; the group's finish calls `CreateBlossomChestByGroupId(context, 133001375,
    375006)` and the chest appears at config 375006 with its resin prompt, as the script's
    gadget 70210106.
  - [ ] **In-game:** with a Mondstadt ley line blossom on the map (`BlossomBriefInfoNotify`),
    teleport straight to its camp (for camp 101002003, `tp 1798 245 -718 3`, group 133002369); the
    outcrop (gadget 70360056 for Wealth, 70360057 for Revelation) stands at the camp and the
    server log shows no `settle guard tripped`. Touch it, clear the monsters, and the blossom chest
    appears and is claimable for resin.
- `src/fishing.rs`: `StopFishing`, 0 for a player in the frame's scene after world-gadget's
  fish pool exit with its notify (official `exitCurFishPool`), -1 otherwise.
- `src/group_link.rs`: `ActivateGroupLinkBundle`, `DeactivateGroupLinkBundle`,
  `FinishGroupLinkBundle`, their `ByBundleId` forms and `updateBundleMarkShowStateByGroupId` on
  069's `group_link` for the scene owner, a group read through `bundle_of_group`.
  - [ ] **In-game:** run `open-shen-cli activity calendar set activity 2016001 2016
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z` and relog, then `grouplink register 20160112 2016`
    and `tp 2031 230 -686 3` (scene 3, group 133001184, `V3_1/CampChallenge`); walk into the
    camp so its challenge starts and defeat the hilichurls until it succeeds. Its
    `FinishGroupLinkBundle` clears the camp's map mark (`GroupLinkDeleteNotify` for 20160112),
    and `grouplink finish 20160112` afterwards replies that the bundle was refused.
- `src/hunting.rs`: `RefreshHuntingClueGroup` (feature-exploration's `clue_spawns` on the
  group's script points: the clue monsters, the clue gather at level 1 for the owner's eyes
  only, or the bounty with its level route; a failed spawn is skipped) and `GetHuntingMonsterExtraSuiteIndexVec`
  (`extra_suites`).
  - [ ] **In-game:** blocked until the seam installs `HuntingReads`. Take a Mondstadt bounty
    whose region is 102, `tp 1445 255 -1470 3`; group 133001445 loads and three of its five
    points (two for ref index 1004) hold clue monsters, one carrying the clue affix.
  - [ ] **In-game:** blocked as above. Follow the clues of a region 102 bounty to the final group
    133001434, `tp 1394 236 -1548 3`; the bounty monster stands on one of its five points.
  - [ ] **In-game:** blocked as above. Take the Inazuma bounty 33009 or 33010 (region 303), reach
    final group 133212187 at `tp -3517 202 -2790 3`; the bounty spawns on point 187060 and the
    group adds suites 5, 6 and 7 (33009) or 2 and 4 (33010).
  - [ ] **In-game:** blocked as above. Take bounty 13001 (its `routeId` 321300027) and follow
    its clues to the final group; the bounty monster walks its level route instead of standing
    on its point.
  - [ ] **In-game:** blocked as above. In co-op, the host takes a Mondstadt bounty whose region
    is 101 and follows it to gather clue group 133003626; both players `tp 2777 293 -1573 3`. The
    clue gather stands on one of the group's three points for the host, and the guest sees none.
- `src/lib.rs`: `PLUGIN` (`script-feature-exploration`), the installer pushed into 046's
  `VmInstallers` after the core's.
- `src/owner.rs`: `GetHostCityLevel`, `GetOfferingLevel`,
  `GetAranaraCollectableCountByTypeAndState` and `RecieveAllAranaraCollectionByType` (with
  `EVENT_ARANARA_COLLECTION_COLLECTED` on its active group); `scene_owner`.
  - [ ] **In-game:** away from Vanarana, accept with `--force` and finish steps 7309001, 7309201
    and 7309301 (each sets one Aranara collection collectable), then `tp -238 241 3470 3` so group
    133301087 (scene 3, `V3_0/AranaraCollection`) loads; mailbox gadget 87001 shows state 203 (201
    for one page, 202 for two), and picking worktop option 75 on gadget 87002 collects them and
    resets it to 0.
  - [ ] **In-game:** at `tp 1291 300 -1049 3` (scene 3, Dragonspine) run `quest accept 7014118
    --force` then `quest finish 7014118`, which moves group 133008191 to suite 3, the only one with
    the group load trigger. With `openstate 1406 1` and `give 107010 70`, offer the Frostbearing
    Tree (offering 1) up to level 8, then `tp 1934 198 -1266 3` and back so the group reloads; its
    `GetOfferingLevel` puts gadget 191001 in state 902 (903 at level 12).
- `src/region_search.rs`: `AddRegionSearchProgress` and `AddRegionRecycleProgress`: 0 for a
  region some region search play searches, -1 otherwise or without the owner; no play is ever
  open (079), so nothing is added. A search add then sends the world official's
  `RegionSearchNotify` with no plays; a recycle add sends nothing. No 7.2 group calls them.
- `src/regional_play.rs`: `GetDeathZoneStatus` and `ChangeDeathZone` on the owner's death zone
  map (feature-exploration's `death_zone`, over its zone configs: the game's matched zones or
  the optional `Server/ConfigDeathZone.json`; id 0
  is the frame's group's zone): the status 1 or 0, a changed zone sending the world
  `DeathZoneInfoNotify` and raising `EVENT_DEATH_ZONE_STATUS_CHANGE` on the zone's active groups,
  -1 for a zone the config or map lacks. `GetRegionalPlayVarValue`, `SetRegionalPlayVarValue`,
  `AddRegionalPlayVarValue` and `SetDarkPressureLevel` answer official's values for an empty
  regional play config (server-only, 079): -1, except 0.0 for `GetRegionalPlayVarValue`.
  - [ ] **In-game:** `tp -644 135 3750 3` (scene 3, group 133301142,
    `V3_0/DeathFieldStandard`); the group loads in its empty suite 3 (its monsters wait on quest
    7303510) and no Lua error follows. Under `RUST_LOG=open_shen_script=debug` the log shows the
    group's `TD_DeathFieldStandard GroupLoad` line with death zone state 1 (its zone from the
    `ConfigDeathZone` overlay), then its line that it set `SGV_DeathZoneState` from that state.
  - [ ] **In-game:** `tp -290 205 3311 3` (scene 3, group 133301302, `V3_0/DeathFieldPlay`);
    break the three nodes 302006 to 302008 with the dendro seeds beside them, kill every monster
    in the group: the suite 2 monsters 302001 to 302003 and the elite 302016 that node 302007
    spawns when it breaks. When the last one dies the core goes from 1 to 201; then use the core
    302005. It turns to state 202, the server log shows `ChangeDeathZone` refused, and chest
    302004 appears (suite 4). Leave the group's range and come back (or relog): its group load
    (play phase 3) logs `ChangeDeathZone` refused again and refreshes it to suite 3. No
    `DeathZoneInfoNotify` is sent: note whether the client lifts the erosion around the core.
  - [ ] **In-game:** on a pack whose `Server/ConfigDeathZone.json` has a zone, open by default,
    whose `groupList` holds 133301302, run the `V3_0/DeathFieldPlay` check above; using the core
    302005 now sends `DeathZoneInfoNotify` with that zone closed and the server log shows no
    refused `ChangeDeathZone`. Note whether the client lifts the erosion around the core, and that
    the zone stays closed after a relog.
  - [ ] **In-game:** blocked: group 177007001 (scene 7, `dynamic_load`) is registered by a
    server-only exec of quest 4004714 under activity 2011. Once it loads, `tp 373 302 312 7` and
    walk into region 1008; `AddRegionalPlayVarValue` answers -1 and template reminder 155 still
    shows.
- `src/testing.rs`: Test harness: the owner entered into scene 3 through the handshake, groups 7
  (one camp's and a monster clue group, a gadget at the born point so the owner views it, a
  blossom chest config and two points, recording the finish and collected events; its load
  refreshes a live camp to suite 2, whose refresh creates the outcrop config), 8 (with 7,
  one group link bundle's), 9 (a gather clue group), 10 (a final group, and a second bundle's)
  and 11 (a clue group whose clue monster fails to spawn), with `camped` the camp live before the
  loads and 12 (900 gadgets) loading in the same settle, a blossom refresh, camp and chest,
  hunting group, clue and bounty rows, four Aranara rows, one region search play and its search,
  two death zones (one over groups 7 and 8, group 7 recording the status change event),
  the owner's records set by each test,
  the `Record` probe.
