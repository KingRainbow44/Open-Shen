# Index of `open-shen-script-feature-ugc/`

The binding crate for feature-ugc (plan 053): the five custom dungeon `ScriptLib` reads, bound
into the core's `ScriptLib` through `open-shen-script`'s binding API.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/custom_dungeon.rs`: `EnterCustomDungeonOfficialEdit` (11057 `NOT_IN_CUSTOM_DUNGEON` in a
  dungeon scene with its owner, else -1), `GetCurrentCustomDungeonParamVec`,
  `GetCurrentCustomDungeonForbidSkill`, `GetCustomDungeonOpenRoomVec` and
  `GetCustomDungeonCoinNum`, each answering official's value with no current custom dungeon. No
  in-game check: no 7.2 script calls them and no player can enter a custom dungeon.
- `src/lib.rs`: `PLUGIN` (`script-feature-ugc`), the installer pushed into 046's `VmInstallers`
  after the core's.
- `src/testing.rs`: Test harness: the owner restored, scene 3 spawned as the test's scene kind,
  group 7 running a call on `EVENT_LUA_NOTIFY`, the `Record` probe.
