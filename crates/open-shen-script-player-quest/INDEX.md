# Index of `open-shen-script-player-quest/`

The binding crate for player-quest (plan 053): the quest state reads, `AddQuestProgress` and
`FinishRandTask`, bound into the core's `ScriptLib` through `open-shen-script`'s binding API.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/lib.rs`: `PLUGIN` (`script-player-quest`), the installer pushed into 046's `VmInstallers`
  after the core's, and the `ItemGivingFinished` subscriber.
- `src/quest.rs`: `GetQuestState` (the avatar's player, 0 on any miss), `GetQuestStateByUid` (a
  player in the frame's scene), `GetHostQuestState` (the scene owner, in the big world, rooms
  and `INVOLVE_ONLY_SINGLE` dungeons) and `AddQuestProgress` (player-quest's `lua_notify` for the
  scene owner only, -1 for an empty key), `FinishRandTask` (-1 without a group or outside the
  big world, else 0: no rand task spawns, so no group is one's), `ActiveGadgetItemGiving`
  (player-quest's `activate_gadget` for the scene owner; -1 unless a block group script lists
  that gadget config). `on_item_giving_finished`: a gadget hand-in raises
  `EVENT_GADGET_GIVING_FINISHED` (config id, giving id, uid) on that group in the player's scene.
  - [ ] **In-game:** enter dungeon 1139 (scene 20134), or `tp 499 613 -1606 20134` (group
    220134001's block anchor); its `GROUP_LOAD` trigger activates gadget giving 10000101 on
    gadget 1001, and interacting with that gadget opens the item giving panel.
  - [ ] **In-game:** at that gadget, hand in an item; group 220134001's
    `EVENT_GADGET_GIVING_FINISHED` trigger sets gadget 1001 to state 101 or 102. Waits on
    `ItemGivingReq`'s 7.2 command.
  - [ ] **In-game:** a quest step completed by a group script's quest progress (a puzzle inside
    a quest); the quest advances as soon as the puzzle is solved.
  - [ ] **In-game:** in co-op, the guest solves a puzzle in the host's world that reports quest
    progress; only the host's quest advances.
  - [ ] **In-game:** with quest 300007 accepted, enter single-player plot dungeon 1155 (scene
    20150) and start the quest step group 220150001 waits on; its `EVENT_QUEST_START` trigger
    fires, where before `GetHostQuestState` answered -1 in a dungeon.
- `src/testing.rs`: Test harness: group 7 running a call on `EVENT_LUA_NOTIFY` and recording
  `EVENT_GADGET_GIVING_FINISHED`, one quest
  finished by the Lua notify key `Q90101`, a guest, owned scene entities, the `Record` probe.
