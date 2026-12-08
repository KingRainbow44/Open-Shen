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
  for no client detector) and `IsInWidgetCaptureMonsterMatchTags` (`widgets::capture::match_tags`).
