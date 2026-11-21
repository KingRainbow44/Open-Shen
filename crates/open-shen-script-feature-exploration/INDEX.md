# Index of `open-shen-script-feature-exploration/`

The binding crate for feature-exploration (plan 053): the blossom, city level, offering level and
Aranara `ScriptLib` functions, each on the scene owner's records.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/blossom.rs`: The blossom schedule reads and writes, `RefreshBlossomDropRewardByGroupId`
  and `RefreshBlossomGroup` (a camp move, or the core's `RefreshGroup` then the next round), the
  `WorldOwnerBlossomScheduleInfoNotify` to the group's viewers and `EVENT_BLOSSOM_PROGRESS_FINISH`.
  - [ ] **In-game:** at today's Mondstadt blossom on group 133001375 (scene 3), touch it; the
    monsters spawn, the progress bar fills with each kill, and the last kill ends the round.
- `src/lib.rs`: `PLUGIN` (`script-feature-exploration`), the installer pushed into 046's
  `VmInstallers` after the core's.
- `src/owner.rs`: `GetHostCityLevel`, `GetOfferingLevel`,
  `GetAranaraCollectableCountByTypeAndState` and `RecieveAllAranaraCollectionByType` (with
  `EVENT_ARANARA_COLLECTION_COLLECTED` on its active group); `scene_owner`.
  - [ ] **In-game:** with Aranara pages collectable (quest 7302515 finished), load group
    133301087 (scene 3, `V3_0/AranaraCollection`); mailbox gadget 87001 shows a state from 201
    to 203 by the page count, and picking the worktop option collects them and resets it to 0.
  - [ ] **In-game:** with the Frostbearing Tree (offering 1) at level 8 or more, let group
    133008191 (scene 3, Dragonspine) load; its `GetOfferingLevel` puts gadget 191001 in state
    902 (903 at level 12).
- `src/testing.rs`: Test harness: the owner entered into scene 3 through the handshake, groups 7
  (one camp's, a gadget at the born point so the owner views it, recording the finish and
  collected events) and 8, a blossom refresh and camp, four Aranara rows, the owner's records set
  by each test, the `Record` probe.
