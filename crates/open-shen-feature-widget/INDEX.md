# Index of `open-shen-feature-widget/`

Gadgets in the bag, player side (plan 072): which widget sits in which slot, the 7.2 quick slot
list, cooldown groups, the player-side checks of a use and the world effect it asks for, anchor
points, detector hints, collectors, background toggles, attach ability groups, the weather wizard
and fireworks.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.feature_widget`.
- `proto/save.proto`: Save messages `WidgetCompBin` (with the armed capture skills and the
  avatar net's week),
  `MiracleRingCompBin` and `MiracleRingDropBin`, `WispCageCompBin`,
  `CooldownBin`, `AnchorPointBin`, `DetectorHintBin` (with its scene), `VectorBin`,
  `FireworksCompBin` and its reform, scheme and param messages; pinned by `proto/schema.lock`.
- `src/config.rs`: `WidgetConfig` from a `WidgetRow`, `CdGroupId`, `ConsumeMode`, `SlotTag`,
  `AbilityScope` (`isTeam`).
- `src/cooldown.rs`: `Cooldowns` by cooldown group (official `checkWidgetGroupCoolDown`, 60 s and
  5 s defaults; `now_of`: an `isUnderTimeScale` group counts the player's game time),
  `start_and_notify` (`WidgetCoolDownNotify`), `may_ignore` with `IGNORE_CD_NODE` (`testing.widget.ignore_cd`), `set_detector_result` (official
  `setClientDetectorCoolDownResult`: a client detector's group, else `NOT_FOUND_CONFIG`),
  `Clocks` (wall and game time), `settle`/`settle_player` (at each login, a use stamped past its
  group's clock restarts at now: a rewind, or a wall stamp left on a game time group),
  `on_clock_rewound` (a live rewind moves the wall groups and the bonfire use back and resends
  the groups), `clear` (every group, anchor and bonfire cooldown, each group sent as ready).
- `src/handlers.rs`: `GetWidgetSlotReq`, `SetWidgetSlotReq`, `GetWidgetQuickSlotListReq`,
  `SetWidgetQuickSlotListReq`, `SetUpLunchBoxWidgetReq` (`check_lunch_box`), `WidgetReportReq`,
  `ChangeWidgetBackgroundActiveStateReq` (`change_background`), `SetWidgetSettingReq`
  (`FEATURE_CLOSED`, no settings kept), the login burst's `AllWidgetDataNotify`.
- `src/kind.rs`: `WidgetKind`, `miracle_ring` (its row by class), `is_water_sprite` (by class,
  for 069's region search ability check), `kind_of_type` (the recovered
  7.2 `$type`s in `RECOVERED_TYPES`, 3.4 `ConfigWidgetToy*` and legacy `ConfigWidget*` class names;
  legacy `AttachAvatar` is `AbilityGroupGenerator`, `AdeptiAbode` and 7.2's teapot `$type`
  `DIKGGOAFEFN` are `GadgetCreator`), `kind_of` (recovered `$type` first, then the legacy name; a
  disagreement has no kind), `bonfire` (the bonfire row, official
  `findWidgetConfig<ConfigWidgetToyBonfire>`), `hit_tree` (the quick hit tree row), `unresolved`.
- `src/lib.rs`: `PLUGIN` (`feature-widget`), the burst ranks `RANK_WIDGET` and `RANK_FIREWORKS`,
  the `WidgetSlotsChanged`, `LightStoneSlotChanged` and `AnchorPointsExpired` events, the
  `ApplyWidgetEffect` intent.
- `src/persist.rs`: The `feature-widget/widget`, `feature-widget/fireworks`,
  `feature-widget/miracle-ring` and `feature-widget/wisp-cage` save parts.
- `src/proto.rs`: The generated save messages and the schema lock test.
- `src/report.rs`: `report` (official `onClientReport`, by the material's own kind: collector
  points for the slotted, owned collector, a detector's or light stone's hint clear, the weather
  wizard shield up to `shieldMax`; a flag meant for another kind is ignored, a collector without
  a collect answers `FAIL`),
  `on_gather_hint`, `on_gather_collected` (untouched state when no hint points at the point),
  `detector_data` (official `fillClientData`), the detector, sky crystal and collector client data,
  `collector_data` for a collector's quick use Rsp, `notify_detectors` (official
  `notifyAllOneoffGatherPointDetectorData`).
- `src/slot/active.rs`: Official `checkIsWidgetActive`: `WidgetPlace`, the `WidgetPlaceRead` the
  seam installs, `is_active` (a resident widget always, an activity one by its active row: own scene
  or the guest flag, then a started gallery, region, scene or city; without a row only Sorush, by
  `sorush::may_fly`); the 1 s check of a slotted
  activity widget (`arm` on slot changes and spawn, `record`, `WidgetActiveChangeNotify` and `WidgetActiveFlipped` on a flip)
  and `shown_active`, the slot data's `is_active`.
- `src/slot/mod.rs`: `WidgetSlots`, `check_usable` (official `commonCheckWidgetBeforeUse`, ending in
  `is_active`), `set_slot`
  (official `setSlot`: the config's tags pick the slots), `set_slot_req` (an ability group
  generator's or weather wizard's group follows the attach-avatar slot, a feather's, attach
  ability trigger's or quick hit tree's the quick-use slot, through `ApplyWidgetEffect`; a toggled attach group comes
  off with its widget; the light stone entering or leaving quick use emits
  `LightStoneSlotChanged`), `on_spawned` (official `onLogin`: each slot's group again in each
  world, a slotted light stone's and each background widget left on included),
  `slot_list` (each slot's `is_active` from `slot::active::shown_active`).
- `src/state.rs`: `WidgetState` (with the quick hit tree's unsaved armed flag), `AnchorPoint`,
  `DetectorHint`.
- `src/testing.rs`: Test-only widget rows, two capture rows and `Harness` over a hand-built pack,
  with spawn hooks, a clock that fires timers, and the recorded effects and expired anchors.
- `src/use_plan.rs`: `check_quick_use`, `check_bag_use` (anchor point, bonfire, buff toy,
  gadget creator and Crystalfly Trap only), `effect_of`, `apply_use` (toggles an attach group; a feather or trigger
  only starts its group, a quick hit tree also arms its tree request), `on_detect_failed`, `WidgetUsePlan`, `WidgetEffect`, `Retract`, `CreatorOp`, `UseParam`, `UseContext` (scene, current avatar position
  and rotation, own world, permissions); an anchor point needs the own world, goes at the
  avatar without the group cooldown, and its id rides on the `SpawnGadget` effect; a gadget
  creator (official `doAction`) creates, retracts and creates, or retracts, the last without the
  group cooldown; a client detector's use leaves its group to the script unless it carries the
  7.2 client's detection (`UseParam::ClientDetection`: the group starts with what it found), a
  scan camera's quick use is `FAIL`, a camera's needs its camera param, a collector's spends a point
  (`WIDGET_CLIENT_COLLECTOR_NEED_POINTS` when none is left).
- `src/widgets/anchor.rs`: Portable waypoints: `anchor_config`, `check_place` (invalid scene, full
  of unexpired anchors, cooldown), `place`, `expire` at login, `on_anchor_op` for the seam's
  `AnchorPointOpReq` (teleport is `WidgetEffect::Transfer`), `AnchorPointDataNotify`; the expiry
  timer (official `refreshAllWidgets`): `next_expiry`, `arm_expiry` on spawn, placing and each op,
  its firing notifying and emitting `AnchorPointsExpired`; `on_clock_rewound` moves every end
  and the placing cooldown back by a live rewind, re-arms and resends.
- `src/widgets/attach_group.rs`: Attach ability group widgets (official
  `ConfigWidgetUseAttachAbilityGroup` and the capture class under it): a quick use toggles the
  second group (`WidgetUseAttachAbilityGroupChangeNotify`), leaving quick use takes it off
  silently, the quick use pays nothing (a capture net is paid on the catch), `take_off`
  (official `takeoffUseAttachAbilityGroupWidget`, on a vehicle or scene
  entry) and `on_avatar_changed` take it off with a notify, a loss of its own material runs
  official `onLoseItemEvent` (`ItemsLost`), and `WidgetUpdateExtraCDReq` starts the shared group
  and arms a capture widget's skill.
- `src/widgets/capture/avatar_net.rs`: Linnea's own net: `NetParam` (the 7.2 const: her avatar, the
  week's limit, the free quest animals), `AvatarNets` (the week's catches, saved) with `check`
  (view, monster, avatar, then the count, as `NetRefusal`) and `spend`, reset at Monday's reset;
  `NetRefusal::notify`, the spent week's `AvatarLinneaSkillCaptureNotify` (retcode 14780).
- `src/widgets/capture/mod.rs`: `match_tags` (official `getWidgetCaptureMonsterMatchTagsSet`): a
  capture widget's non-zero `captureTagArray` tags the monster's capture row also lists;
  `check_capture` (official `doCapture` before the world), `is_armed` and `disarm` (the skill flag),
  `can_capture` (official `checkMonsterCanCapture`), `loot` (official `checkAndGetDropResult`:
  each tag with a `CaptureTagsRow` gives its drop and its trifle item, as a `CaptureDrop` and a
  `CaptureTrifle` with the row's limit type); `can_capture_with` and `loot_with` take a tag list
  in place of the widget's.
- `src/widgets/detect.rs`: `apply_gather_search` (official
  `WidgetOneoffGatherPointDetector::onQuickUse` past the cooldown) settles a one-off gather point
  detector's quick use from the seam's `GatherFound`: own world, held hint
  (`PREV_DETECTED_GATHER_NOT_FOUND`), avatar, all collected, nearby radius, find; only a find pays
  and starts the group as success, clearing the other hints of its `hintGroup`. `GatherAnswer`
  carries the retcode and the Rsp's detector data.
- `src/widgets/fireworks.rs`: `Fireworks`, `reform`, `launch`, `FireworksReformDataNotify` and
  `FireworksLaunchDataNotify`, sent in the login burst at their own rank; `ReformFireworksReq`
  and `LaunchFireworksReq` checked against the fireworks excel rows (official
  `onReformFireworks`, `onLaunchFireworks`).
- `src/widgets/hit_tree.rs`: The quick hit tree (official `widgetQuickHitTree` before the drops):
  `check_armed` (the hit tree row in quick use, its reach and tree limit, the quick use's flag),
  `disarm`, `pick_trees` (known tree types within reach, by type, farthest first),
  `HitTreeReach`.
- `src/widgets/light_stone.rs`: The light stone (official `WidgetLightStone`): `level` (its gadget
  chain's), `cd_group` and `energy_limit` by level, `slotted_energy_limit` (the cap while on the
  action panel, the seam's `LightStoneLimit`), `slotted_level` (the seam's `LightStoneLevel`),
  `group_effect` and `slotted_group_effect` (`Light_Stone_Play_TeamBuff_Widget` while slotted
  with its play on), `check_charge` (open level, own world, truncated
  energy against the cost, level in range), `settle_search` over the seam's `SkyCrystalFound`
  (the hint kept, dropped or stored, the Rsp's `SkyCrystalDetectorQuickUseResult`).
- `src/widgets/miracle_ring.rs`: The miracle ring (official `PlayerMiracleRingComp`): `MiracleRing`
  (saved reward time and delivered tags, the unsaved placed ring and last use), `RingRules`,
  `check_use`, `check_place`, `check_retract`, `check_deliver`, `check_food_equip`,
  `value_delivery`, `roll_drop`, `split_reward`, `MiracleRingDataNotify` and the material's cooldown
  notify, its login and open state 1407 notifies.
- `src/widgets/mod.rs`: Per-kind widget module list.
- `src/widgets/seeker.rs`: The treasure compass: `search_in` (an area's search at its offering level),
  `nearest` (the marks in reach, nearest first), `finish_use` (`SeekerDetectorDataNotify` and the group
  cooldown) and `SeekerDetectorRemoveReq`.
- `src/widgets/sorush.rs`: Sorush: `SorushAsk` (board, or get off with or without the way back), the areas
  and dungeon type she may fly in, `widget_of` her gadget, `may_stay`.
- `src/widgets/toy_crystal.rs`: The crystal toy (official `WidgetToyCrystal`): `check_energy`, its
  quick use's `strictSubVarValue` check (no meter, a cost not above 0 or a short meter is
  `WIDGET_TOY_CRYSTAL_ENERGY_NOT_ENOUGH`), giving the meter's energy left.
- `src/widgets/weather_wizard.rs`: The slotted weather wizard sets its gadget chain level as the
  team entity's `levelSGVKey` (`WidgetEffect::SetTeamGlobalValue`) when slotted, on its chain's
  level change and through `refresh` after a scene entry, which also sends its shield.
- `src/widgets/wisp_cage.rs`: The Crystalfly Trap: `WispCage` (the placed trap, saved once ore runs
  it, and the ore it last took), its state at a time, `check_ores` (no more than it needs) and the
  client's `WispCageData`.
- `tests/pack.rs`: Skipped unless `OPEN_SHEN_TEST_PACK` names a pack: the 7.2 widget and
  cooldown group counts, the 121 kinds the names resolve, the 18 fireworks
  and four launch rows, 220029's second group, the gadget builder's config, the Sumeru detector and capture nets left without a kind, the glasses 220133 in quick use with no kind, the teapot 220026's
  kind, row and gadget config, the quick hit tree's reach and tree limit, the miracle ring's rules
  and its 349 value and 6 drop rows, the Crystalfly Trap's ores, time and cores.
