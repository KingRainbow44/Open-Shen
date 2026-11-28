# Index of `open-shen-script-world-home/`

The binding crate for world-home (plan 053): the home `ScriptLib` functions, bound into the
core's `ScriptLib` through `open-shen-script`'s binding API.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/home.rs`: `UpdateStakeHomePlayRecord`: world-home's `add_stake_play` on the frame's group,
  -1 when refused. In-game check under HOM-81 (the stake piece's own script calls it).
- `src/lib.rs`: `PLUGIN` (`script-world-home`, with world-home's), the installer pushed into 046's
  `VmInstallers` after the core's.
- `src/testing.rs`: Test harness: the owner restored, scene 3 spawned as the test's scene kind
  in its world kind, group 7 running a call on `EVENT_LUA_NOTIFY`, the `Record` probe; a stake
  piece names group 7, and the owner can be stood in the scene.
