# Index of `open-shen-script-feature-widget/`

The binding crate for feature-widget (plan 053): the widget slot, detector cooldown and capture
tag `ScriptLib` functions, bound into the core's `ScriptLib` through `open-shen-script`'s binding
API.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/lib.rs`: `PLUGIN` (`script-feature-widget`), the installer pushed into 046's
  `VmInstallers` after the core's.
- `src/testing.rs`: Test harness: the owner and a guest restored, group 7 running a call on
  `EVENT_LUA_NOTIFY`, a detector, Kamera and capture net row, the detector's cooldown group, one
  monster's capture tags, the `Record` probe.
- `src/widget.rs`: `IsWidgetEquipped` (the quick-use slot of a player standing in the scene),
  `SetWidgetClientDetectorCoolDown` (feature-widget's `set_detector_result` on the scene owner; 5
  for no client detector) and `IsInWidgetCaptureMonsterMatchTags` (`capture::match_tags`).
  - [x] **In-game:** once a group-link bundle loads photograph group 133003101 (scene 3,
    dynamic, calendar), `give 220018 1`, put the Kamera in the quick-use slot and
    `tp 2404 313 -1688 3`; picking the worktop option on gadget 101001 starts the photo gallery.
    With the Kamera only in the bag, the "not equipped" reminder shows instead.
  - [ ] **In-game:** `give 220003 1`, put the detector in the quick-use slot,
    `tp 764 409 1475 3` (scene 3, Liyue, statue point 74) and use it. Unverified: no 7.2 ability
    names a `SetToysCD_*` function and the seam does not run `QuickUseWidgetReq` yet; once
    `SetToysCD_LY_Success` runs, the cooldown ring counts down 30 s (5 s after a miss).
