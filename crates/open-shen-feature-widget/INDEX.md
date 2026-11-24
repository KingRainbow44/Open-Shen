# Index of `open-shen-feature-widget/`

Gadgets in the bag, player side (plan 072): which widget sits in which slot, the 7.2 quick slot
list, cooldown groups, the player-side checks of a use and the world effect it asks for, anchor
points, detector hints, collectors, background toggles, attach ability groups, the weather wizard
and fireworks.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.feature_widget`.
- `proto/save.proto`: Save messages `WidgetCompBin` (with the armed capture skills),
  `CooldownBin`, `AnchorPointBin`, `DetectorHintBin`, `VectorBin`, `FireworksCompBin` and its
  reform, scheme and param messages; pinned by `proto/schema.lock`.
- `src/anchor.rs`: Portable waypoints: `anchor_config`, `check_place` (invalid scene, full of
  unexpired anchors, cooldown), `place`, `expire` at login, `on_anchor_op` for the seam's
  `AnchorPointOpReq` (teleport is `WidgetEffect::Transfer`), `AnchorPointDataNotify`; the expiry
  timer (official `refreshAllWidgets`): `next_expiry`, `arm_expiry` on spawn, placing and each op,
  its firing notifying and emitting `AnchorPointsExpired`.
  - [x] **In-game:** once the portable waypoint's kind is recovered, place a portable waypoint,
    walk away and teleport to it from the map; the waypoint gadget stands where the character
    stood and the teleport lands there.
  - [x] **In-game:** `give 220005 1` (the portable waypoint, `$type` `MJDPJJBINAD`), place one and
    stay online past its lasting time; the waypoint leaves the map and its gadget vanishes.
- `src/attach_group.rs`: Attach ability group widgets (official
  `ConfigWidgetUseAttachAbilityGroup` and the capture class under it): a quick use toggles the
  second group (`WidgetUseAttachAbilityGroupChangeNotify`), leaving quick use takes it off
  silently, the quick use pays nothing (a capture net is paid on the catch), `take_off`
  (official `takeoffUseAttachAbilityGroupWidget`, on a vehicle or scene
  entry) and `on_avatar_changed` take it off with a notify, a loss of its own material runs
  official `onLoseItemEvent` (`ItemsLost`), and `WidgetUpdateExtraCDReq` starts the shared group
  and arms a capture widget's skill.
  - [x] **In-game:** `give 220027 1`, slot it in quick use, use it and teleport to a waypoint; the
    serve ability is off after the teleport.
  - [x] **In-game:** `give 220027 1`, slot it in quick use and use it; the serve ability comes on,
    a second use takes it off, and switching character while it is on takes it off.
  - [ ] **In-game:** `give 220043 1` (a capture net, `$type` `BJDIOFNCDCA`), slot it and use its
    skill; the shared cooldown ring starts and a second use inside it is refused.
  - [ ] **In-game:** `give 220043 2`, slot it and press Z twice; the bag still holds 2 nets. Press
    Z, shoot with E: the E button counts its 10 s down instead of a huge number and unlocks.
- `src/capture.rs`: `match_tags` (official `getWidgetCaptureMonsterMatchTagsSet`): a capture
  widget's non-zero `captureTagArray` tags the monster's capture row also lists; `check_capture`
  (official `doCapture` before the world), `is_armed` and `disarm` (the skill flag),
  `can_capture` (official `checkMonsterCanCapture`), `loot` (official `checkAndGetDropResult`:
  each tag's drop and trifle item).
- `src/config.rs`: `WidgetConfig` from a `WidgetRow`, `CdGroupId`, `ConsumeMode`, `SlotTag`,
  `AbilityScope` (`isTeam`).
- `src/cooldown.rs`: `Cooldowns` by cooldown group (official `checkWidgetGroupCoolDown`, 60 s and
  5 s defaults; `now_of`: an `isUnderTimeScale` group counts the player's game time),
  `start_and_notify` (`WidgetCoolDownNotify`), `may_ignore` with `IGNORE_CD_NODE` (`testing.widget.ignore_cd`), `set_detector_result` (official
  `setClientDetectorCoolDownResult`: a client detector's group, else `NOT_FOUND_CONFIG`),
  `Clocks` (wall and game time), `settle`/`settle_player` (at each login, a use stamped past its
  group's clock restarts at now: a rewind, or a wall stamp left on a game time group), `clear`
  (every group, anchor and bonfire cooldown, each group sent as ready).
  - [ ] **In-game:** `time shift +8h`, relog, quick-use the widget in slot (e.g. 220027), then
    `time reset` and relog; the widget's cooldown ring shows at most its own length, not 8 h more.
  - [ ] **In-game:** on an account whose capture net E button showed a huge number, relog, slot
    220043 and press Z; E shows no ring or at most 10 s, then shoots and sends its extra CD.
- `src/detect.rs`: `apply_gather_search` (official `WidgetOneoffGatherPointDetector::onQuickUse`
  past the cooldown) settles a one-off gather point detector's quick use from the seam's
  `GatherFound`: own world, held hint (`PREV_DETECTED_GATHER_NOT_FOUND`), avatar, all collected,
  nearby radius, find; only a find pays and starts the group as success, clearing the other hints
  of its `hintGroup`. `GatherAnswer` carries the retcode and the Rsp's detector data.
- `src/fireworks.rs`: `Fireworks`, `reform`, `launch`, `FireworksReformDataNotify` and
  `FireworksLaunchDataNotify`, sent in the login burst at their own rank; `ReformFireworksReq`
  and `LaunchFireworksReq` checked against the fireworks excel rows (official
  `onReformFireworks`, `onLaunchFireworks`).
  - [x] **In-game:** with a fireworks in the bag, change its colour on the customize page and
    relog; the colour stays.
  - [x] **In-game:** save a launch scheme with two fireworks and launch it, then relog; the
    launch page opens on that scheme with its fireworks and params.
- `src/handlers.rs`: `GetWidgetSlotReq`, `SetWidgetSlotReq`, `GetWidgetQuickSlotListReq`,
  `SetWidgetQuickSlotListReq`, `SetUpLunchBoxWidgetReq` (`check_lunch_box`), `WidgetReportReq`,
  `ChangeWidgetBackgroundActiveStateReq` (`change_background`), the login burst's
  `AllWidgetDataNotify`.
  - [ ] **In-game:** once the 7.2 protocol maps `GetWidgetQuickSlotListRsp`, run `openstate all`
    on an account in the opening quests; the gate trace shows each `GetWidgetQuickSlotListReq`
    answered and the burst stops short of the rate limit.
  - [ ] **In-game:** once a background widget's kind is recovered, toggle it on; its effect
    appears on the active character and survives a character switch.
- `src/kind.rs`: `WidgetKind`, `kind_of_type` (the 25 recovered 7.2 `$type`s in
  `RECOVERED_TYPES`, 3.4 `ConfigWidgetToy*` and legacy `ConfigWidget*` class names; legacy
  `AttachAvatar` is `AbilityGroupGenerator`, `AdeptiAbode` and 7.2's teapot `$type`
  `DIKGGOAFEFN` are `GadgetCreator`), `kind_of` (recovered `$type` first, then the legacy name;
  a disagreement has no kind), `bonfire` (the bonfire row, official
  `findWidgetConfig<ConfigWidgetToyBonfire>`), `unresolved`.
  - [x] **In-game:** `give 220008 1` (the lunch box, `$type` `OPDOKGCHLGG`, no legacy row), slot
    it and set a heal food; quick use is accepted instead of refused as an invalid material.
- `src/lib.rs`: `PLUGIN` (`feature-widget`), the burst ranks `RANK_WIDGET` and `RANK_FIREWORKS`,
  the `WidgetSlotsChanged` and `AnchorPointsExpired` events, the `ApplyWidgetEffect` intent.
- `src/persist.rs`: The `feature-widget/widget` and `feature-widget/fireworks` save parts.
- `src/proto.rs`: The generated save messages and the schema lock test.
- `src/report.rs`: `report` (collector points for the slotted, owned collector, hint clears,
  weather wizard shield up to `shieldMax`),
  `on_gather_hint`, `on_gather_collected` (untouched state when no hint points at the point),
  `detector_data` (official `fillClientData`), the detector, sky crystal and collector client data,
  `collector_data` for a collector's quick use Rsp.
  - [ ] **In-game:** (stage 2) once the seam answers `FindGatherPoint`, use an ore detector near
    a one-off gather point; the hint circle appears, and collecting the point clears it.
  - [ ] **In-game:** (stage 2) with a wind-catcher style collector in the quick-use slot, collect
    points in the field; the point count rises to its maximum.
  - [ ] **In-game:** with that collector holding points, use it; the point count drops by one,
    and with none left the use is refused.
- `src/slot.rs`: `WidgetSlots`, `check_usable` (official `commonCheckWidgetBeforeUse`), `set_slot`
  (official `setSlot`: the config's tags pick the slots), `set_slot_req` (an ability group
  generator's or weather wizard's group follows the attach-avatar slot, a feather's or attach
  ability trigger's the quick-use slot, through `ApplyWidgetEffect`; a toggled attach group comes
  off with its widget), `on_spawned` (official `onLogin`: each slot's group again in each world),
  `slot_list`.
  - [ ] **In-game:** once the feather's kind is recovered, slot it in quick use; its ability
    applies to the team, and clearing the slot removes it.
  - [ ] **In-game:** once the feather's kind is recovered, slot it in quick use and relog; its
    ability is on the team again.
  - [x] **In-game:** equip a widget from the gadget bag into the quick-use slot; the slot icon
    shows it after a relog.
  - [x] **In-game:** `give 220014 1`, equip the seelie into the attach-avatar slot, then relog;
    the seelie still follows the active character.
- `src/state.rs`: `WidgetState`, `AnchorPoint`, `DetectorHint`.
- `src/testing.rs`: Test-only widget rows, two capture rows and `Harness` over a hand-built pack,
  with spawn hooks, a clock that fires timers, and the recorded effects and expired anchors.
- `src/use_plan.rs`: `check_quick_use`, `check_bag_use` (anchor point, bonfire, buff toy and
  gadget creator only), `effect_of`, `apply_use` (toggles an attach group; a feather or trigger
  only starts its group), `on_detect_failed`, `WidgetUsePlan`, `WidgetEffect`, `Retract`, `CreatorOp`, `UseParam`, `UseContext` (scene, current avatar position
  and rotation, own world, permissions); an anchor point needs the own world, goes at the
  avatar without the group cooldown, and its id rides on the `SpawnGadget` effect; a gadget
  creator (official `doAction`) creates, retracts and creates, or retracts, the last without the
  group cooldown; a client detector's use leaves its group to the script, a scan camera's quick
  use is `FAIL`, a camera's needs its camera param, a collector's spends a point
  (`WIDGET_CLIENT_COLLECTOR_NEED_POINTS` when none is left).
  - [x] **In-game:** `give 220017 2`, slot the gadget builder 220017 in quick use and
    use it twice in a row; the second use is refused and the cooldown ring counts down.
- `src/weather_wizard.rs`: The slotted weather wizard sets its gadget chain level as the team
  entity's `levelSGVKey` (`WidgetEffect::SetTeamGlobalValue`) when slotted, on its chain's level
  change and through `refresh` after a scene entry, which also sends its shield.
  - [ ] **In-game:** once the weather wizard's kind is recovered, slot it and step its weather
    chain up; the weather it controls follows the chain level, also after a teleport.
- `tests/pack.rs`: Skipped unless `OPEN_SHEN_TEST_PACK` names a pack: the 7.2 widget and
  cooldown group counts, the 26 kinds the legacy names and the teapot resolve, the 18 fireworks
  and four launch rows, 220029's second group, the gadget builder's config, the Sumeru detector and capture nets left without a kind, the teapot 220026's
  kind, row and gadget config.
