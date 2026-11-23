# Index of `open-shen-script-world-home/`

The binding crate for world-home (plan 053): the home `ScriptLib` functions, bound into the
core's `ScriptLib` through `open-shen-script`'s binding API.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/home.rs`: `UpdateStakeHomePlayRecord`, -1 as official without a home group record type
  for the group. No in-game check: no 7.2 script calls it and no home group loads.
- `src/lib.rs`: `PLUGIN` (`script-world-home`), the installer pushed into 046's `VmInstallers`
  after the core's.
- `src/testing.rs`: Test harness: the owner restored, scene 3 spawned as the test's scene kind
  in its world kind, group 7 running a call on `EVENT_LUA_NOTIFY`, the `Record` probe.
