# Index of `open-shen-script-player-quest/`

The binding crate for player-quest (plan 053): the quest state reads, `AddQuestProgress` and
`FinishRandTask`, bound into the core's `ScriptLib` through `open-shen-script`'s binding API.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/lib.rs`: `PLUGIN` (`script-player-quest`), the installer pushed into 046's `VmInstallers`
  after the core's.
- `src/quest.rs`: `GetQuestState` (the avatar's player, 0 on any miss), `GetQuestStateByUid` (a
  player in the frame's scene), `GetHostQuestState` (the scene owner, big world and rooms only)
  and `AddQuestProgress` (player-quest's `lua_notify` for the scene owner only, -1 for an empty
  key), `FinishRandTask` (-1 without a group or outside the big world, else 0: no rand task
  spawns, so no group is one's).
  - [ ] **In-game:** a quest step completed by a group script's quest progress (a puzzle inside
    a quest); the quest advances as soon as the puzzle is solved.
  - [ ] **In-game:** in co-op, the guest solves a puzzle in the host's world that reports quest
    progress; only the host's quest advances.
- `src/testing.rs`: Test harness: group 7 running a call on `EVENT_LUA_NOTIFY`, one quest
  finished by the Lua notify key `Q90101`, a guest, owned scene entities, the `Record` probe.
