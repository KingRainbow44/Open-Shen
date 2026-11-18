# Index of `open-shen-script/`

The core script crate (plan 053): the `ScriptLib` table group Lua calls, the binding API every
`open-shen-script-<provider>` crate builds on, the function catalogue and the stubs for every
unbound name.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/bind.rs`: `bind`, `Ret`, `bind_function` (catalogue and double-binding checks), the call
  path through `host` and `current_frame`, and the per-name failure throttle.
- `src/catalogue.rs`: `CATALOGUE`, all 465 names with `FnClass`, provider crate, `Origin`,
  `Milestone` and `Fallback`; `entry`.
- `src/cx.rs`: `ScriptCx`, the lent world and frame, with the group lookups bindings share.
- `src/error.rs`: `ScriptError`.
- `src/exec.rs`: `ExecuteGroupLua` and `ExecuteActiveGroupLua`, the nested call through
  `ENVS_REGISTRY` with a pushed `CallFrame`.
- `src/fns/client.rs`: `ShowReminder` (`DungeonShowReminderNotify` to the scene).
  - [ ] **In-game:** trigger a group whose action calls `ScriptLib.ShowReminder` (for example a
    seelie in group 133001004 reaching its last point); the reminder text shows on screen.
- `src/fns/entity.rs`: `KillEntityByConfigId`, `RemoveEntityByConfigId`.
- `src/fns/group.rs`: Group variables (own and by group), suites, `RefreshGroup`, group timers,
  time axes, `GetContextGroupId`.
  - [ ] **In-game:** walk into region 47012 of group 133001047 (scene 3, near x 1724, z -1525);
    its enter region trigger runs `AddExtraGroupSuite` and the suite 2 gadgets appear.
  - [ ] **In-game:** solve an open-world puzzle whose script counts progress in a group variable
    and refreshes to a reward suite (`SetGroupVariableValue`, `RefreshGroup`); the chest appears
    when the last step is done.
- `src/fns/log.rs`: `PrintContextLog`, `PrintLog`, `PrintGroupWarning`.
- `src/fns/mod.rs`: The core's installer list.
- `src/fns/player.rs`: `MarkPlayerAction`, `MarkGroupLuaAction` (telemetry, `trace!`).
- `src/fns/scene.rs`: `GetSceneUidList`, `GetServerTime`.
- `src/frame.rs`: `CallFrame`, `FrameSource`, `CallStack`, `current_frame` over 046's
  `CurrentCall`.
- `src/lib.rs`: `PLUGIN` (`script`), the installer pushed into 046's `VmInstallers`,
  `script_lib`, the public binding API.
- `src/testing.rs`: Test harness: a world from the real plugins, a test member builder, the
  `Record` probe, `group_script`.
- `src/unimplemented.rs`: The `ScriptLib` `__index` stub for unbound names and their fallbacks.
  - [ ] **In-game:** with server logging at `warn`, play through an area for ten minutes; each
    unimplemented `ScriptLib` function appears at most once in the log.
- `tests/catalogue.rs`: Ignored test that counts the `ScriptLib` calls under
  `$OPEN_SHEN_TEST_PACK/Scripts` and fails on a called name missing from `CATALOGUE`.
