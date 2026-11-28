# Index of `open-shen-script-world-home/`

The binding crate for world-home (plan 053): the home `ScriptLib` functions, bound into the
core's `ScriptLib` through `open-shen-script`'s binding API.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/home.rs`: `StartHomeGallery`: world-play's `start_home` for the frame's scene players and
  the given owner; `UpdateStakeHomePlayRecord`: world-home's `add_stake_play` on the frame's
  group; both -1 when refused. In-game checks under HOM-81 (the pieces' own scripts call them).
- `src/lib.rs`: `PLUGIN` (`script-world-home`, with world-home's), the installer pushed into 046's
  `VmInstallers` after the core's.
- `src/testing.rs`: Test harness: the owner restored, scene 3 spawned as the test's scene kind
  in its world kind, group 7 running a call on `EVENT_LUA_NOTIFY`, the `Record` probe; a stake
  piece names group 7, a balloon gallery row plays on it, and the owner can be stood in the
  scene.
