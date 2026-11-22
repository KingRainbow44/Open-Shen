# Index of `open-shen-script-feature-exploration/`

The binding crate for feature-exploration (plan 053): the blossom, city level, offering level,
Aranara and group link `ScriptLib` functions, each on the scene owner's records.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/blossom.rs`: The blossom schedule reads and writes, `RefreshBlossomDropRewardByGroupId`
  and `RefreshBlossomGroup` (a camp move, or the core's `RefreshGroup` then the next round), the
  `WorldOwnerBlossomScheduleInfoNotify` to the group's viewers and `EVENT_BLOSSOM_PROGRESS_FINISH`.
  - [ ] **In-game:** at today's Mondstadt blossom on group 133001375 (scene 3), touch it; the
    monsters spawn, the progress bar fills with each kill, and the last kill ends the round.
- `src/group_link.rs`: `ActivateGroupLinkBundle`, `DeactivateGroupLinkBundle`,
  `FinishGroupLinkBundle`, their `ByBundleId` forms and `updateBundleMarkShowStateByGroupId` on
  069's `group_link` for the scene owner, a group read through `bundle_of_group`.
  - [ ] **In-game:** run `open-shen-cli activity calendar set activity 2016001 2016
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z` and relog, then `grouplink register 20160112 2016`
    and `tp 2031 230 -686 3` (scene 3, group 133001184, `V3_1/CampChallenge`); walk into the
    camp so its challenge starts and defeat the hilichurls until it succeeds. Its
    `FinishGroupLinkBundle` clears the camp's map mark (`GroupLinkDeleteNotify` for 20160112),
    and `grouplink finish 20160112` afterwards replies that the bundle was refused.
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
- `src/testing.rs`: Test harness: the owner entered into scene 3 through the handshake, groups 7
  (one camp's and, with 8, one group link bundle's, a gadget at the born point so the owner views it, recording the finish and
  collected events) and 8, a blossom refresh and camp, four Aranara rows, the owner's records set
  by each test, the `Record` probe.
