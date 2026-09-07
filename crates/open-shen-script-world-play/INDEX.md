# Index of `open-shen-script-world-play/`

The binding crate for world-play (plan 053): the gallery and seal battle `ScriptLib` functions,
bound into the core's `ScriptLib` through `open-shen-script`'s binding API.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/gallery.rs`: `StartGallery`, `StopGallery` (`is_fail` the interrupt flag),
  `StopGalleryByReason`, `IsGalleryStart`, the progress inits, add, set and get,
  `SetGalleryRevivePoint`, `UpdatePlayerGalleryScore`, `GetGalleryUidList` and
  `GetGalleryTransaction`, each finding its gallery in the frame's scene.
  - [ ] **In-game:** start sub-quest 7221003 (quest 72210) by group 133217160 (scene 3, near
    x -4739, z -3708); the server sends `GalleryStartNotify` for gallery 9001 and logs no
    "ScriptLib.StartGallery is not bound" line, and the challenge's success or failure sends
    `GalleryStopNotify` for 9001 with no "ScriptLib.StopGallery is not bound" line. Its distance
    marker stays unset until `SetHandballGalleryBallPosAndRot` and a handball kind exist.
- `src/lib.rs`: `PLUGIN` (`script-world-play`), the installer pushed into 046's `VmInstallers`
  after the core's.
- `src/seal.rs`: `StartSealBattle` on a seal gadget of the frame's own group, the table read as
  official `createBattle` (a missing `battle_type` is keep alive).
  - [ ] **In-game:** at scene 3 group 133001106 (near x 1592, z -1615) pick the seal's worktop
    option; the progress ring appears around the seal and fills with each kill of group
    133001275's monsters. (Seen: the option starts the battle, the begin and progress notifies
    arrive with max 10 and radius 18, the monsters spawn, and it ends at its 100 s limit; kills
    not tried, the monsters are level 84 against a level 4 team.)
- `src/testing.rs`: Test harness: the owner in scene 3, control group 9 with a seal gadget, a
  plain gadget and revive point 901, three gallery rows (general, luminance stone, another
  scene), the `Record` probe.
