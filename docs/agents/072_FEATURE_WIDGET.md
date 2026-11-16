# Human - Widget

"World / player / features"

"Pure logic, outbox + events"

"Equipment as entities, materials as a map"

"Own schema, modelled on official"

"Own resource pack repo"

---

# Agent - Widget

## Scope

Builds `crates/open-shen-feature-widget`: gadgets in the bag. The player side of every widget:
which widget sits in the quick-use slot and in the attach-avatar slot, the quick slot list,
cooldowns (per widget and per cooldown group), per-kind state (collector points, detector hints,
lunch box, portable waypoints, background toggles, shield values), and for each use the world
action it asks for. Widget kinds are built in three stages; activity-only kinds are answered and
not built.

Left to other plans: spawning, tracking and destroying widget gadgets in the scene, distance and
combat destruction, detecting gather points and chests, capturing animals, and adding ability
groups to avatars (048_WORLD_GADGET, 044_WORLD_ABILITY, through 032_GAME_SEAM); the request
handlers that cross the seam (032, below); item consumption (055); transfers to a portable
waypoint (041 through player-core's `TransferPlayer`).

## Depends on

- 020, 021: as every leaf (`Plugin`, `Registrar`, `HandlerCtx`, `Outbox`, `WallClock`, `Timers`,
  `PersistEntry`, `SignalQueue`).
- 032_GAME_SEAM: transactions (`transact`, `Rejected`); this plan adds a seam file
  `seam/widget.rs` with the crossing handlers and an executor for `WidgetEffect` (reported to the
  lead; 032 is not edited here). `player_core::intent::TransferPlayer`.
- 054, 055 player-core: `item::count(&World, Entity, ItemId) -> u32`, `item::Cost`,
  `item::check_cost(&World, Entity, &Cost, ActionReason)`, `item::pay(&mut World, CostToken)`,
  `item::grant(.., ActionReason) -> GrantReport`, with the `ActionReason::USE_WIDGET_*` constants
  (008's generated names); `PlayerEventKind::ItemsLost { items, reason }` (a widget material
  reaching 0 clears its slot) and `ItemsObtained`. 056: `avatar::by_guid`. 020: `ActiveTeam`.
- 058, 059 player-quest: `player_quest::trigger(&mut World, Entity, QuestTrigger::UseWidget
  { widget_id })`.
- 061_WATCHER: `player_watcher::report(&mut World, Entity, WatcherTriggerType, param, delta)`
  for 061's widget rows (`PLACE_MIRACLE_RING`).
- 003_TYPES: `ItemId`, `Guid`, `SceneId`, `Vec3`, `UnixMillis`, `Retcode` (constants spelled as
  the generated proto names, `Retcode::ITEM_IN_COOLDOWN`), `GadgetId`.

Crate dependencies: `open-shen-ecs`, `open-shen-player-core`, `open-shen-player-quest`,
`open-shen-player-watcher`, `open-shen-resources`, `open-shen-types`, `open-shen-proto`.
- 018_RESOURCE_PACK: the name map for the obfuscated `$type` keys of
  `BinOutput/WidgetNew/ConfigWidgetNew.json` (Data), filled from the 7.2 client.
- 031_GAME_LOGIN_SAVE: `AccountPermissions` on the player entity; 003_TYPES:
  `PermissionNode`, `PermissionSet::allows` (negated nodes included).

## Design

### Module layout

```
crates/open-shen-feature-widget/
  proto/save.proto   WidgetCompBin
  src/lib.rs         PLUGIN
  src/kind.rs        WidgetKind, kind_of(material) from config
  src/config.rs      WidgetConfig: per material cooldown, group, consume flag, limits
  src/slot.rs        WidgetSlots, quick slot list, attach-avatar slot
  src/cooldown.rs    Cooldowns, check and start
  src/state.rs       WidgetState (per-kind detail map)
  src/use_plan.rs    check_quick_use, apply_quick_use, WidgetUsePlan, WidgetEffect
  src/anchor.rs      portable waypoints and bonfires
  src/fireworks.rs   Fireworks: reform data and launch schemes, its own saved component
  src/report.rs      WidgetReportReq and world results (hints, collected, capture)
  src/handlers.rs    side-local requests
  src/persist.rs
```

### Kinds (`kind.rs`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WidgetKind {
    AnchorPoint, Bonfire, LunchBox, AttachAvatar, GadgetCreator, GadgetBuilder, OpenPage,
    ToyInstrument, ToyCrystal, QuickHitTree, AddBuffToy,
    ClientDetector, OneoffGatherPointDetector, TreasureMapDetector, LightStone, ClientCollector,
    Camera, ScanCamera, TakePhoto, CaptureAnimal,
    AbilityGroupGenerator, AttachAbilityGroup, UseAttachAbilityTrigger, ThunderBirdFeather,
    WeatherWizard, Background, FireworksLauncher,
    Activity,          // activity gacha, aranara controller, coin collect, dig scanner, rock
                       // board, miracle ring, water sprite: stub-only (human ruling)
}
pub fn kind_of(config: &WidgetConfigTable, material: ItemId) -> Option<WidgetKind>;
```

Each kind, its player-side state, the world effect a successful use asks for, and its stage. The
kind set and names follow the official `widget_*.cpp` classes; behaviour per kind is read from
them while each is built.

| Kind | Player state | World effect | Stage |
|---|---|---|---|
| `AnchorPoint` (portable waypoint) | up to the config count of `{ id, scene, pos, rot, end }`, last use time | `SpawnGadget` the waypoint; teleport is `TransferPlayer` | 1 |
| `Bonfire` | last use time | `SpawnGadget`; nearby bonfires go on combat (world) | 1 |
| `LunchBox` | slot to food item map | none (eating is item use, 032) | 1 |
| `AttachAvatar` | material, cooldown end | `AttachAbility` to the current avatar | 1 |
| `GadgetCreator` | none | `SpawnGadget` or `RetractGadget` (oldest first past the cap) | 1 |
| `GadgetBuilder` | none | `SpawnGadget` with a lifetime | 1 |
| `OpenPage` | none | none, the client opens a page | 1 |
| `ToyInstrument`, `ToyCrystal`, `QuickHitTree`, `AddBuffToy` | cooldown only | `AddAvatarBuff` for the buff toy, else none | 1 |
| `ClientDetector` (treasure seeking seelie, compasses) | cooldown result | `DetectNearby { what: Chest or the config target }` | 2 |
| `OneoffGatherPointDetector` | per material: hint valid, centre, group, config | `FindGatherPoint { material }`, answered by `GatherHint` | 2 |
| `TreasureMapDetector` | region detected | `DetectTreasureSpots { region }`, answered by spot list | 2 |
| `LightStone` | hint, centre, group, config | `FindSkyCrystal`, answered by `GatherHint` | 2 |
| `ClientCollector` (wind catcher style) | per material current points | none on use; `WidgetReportReq` adds points | 2 |
| `Camera`, `ScanCamera`, `TakePhoto` | none | `ScanEntity { entity_id }` for scan quests | 2 |
| `CaptureAnimal` | skill flag | `CaptureMonster { entity_id }`, answered with the drop | 2 |
| `AbilityGroupGenerator`, `AttachAbilityGroup`, `UseAttachAbilityTrigger`, `ThunderBirdFeather` | attached flag, material | `AttachAbilityGroup` / `DetachAbilityGroup` on the team | 3 |
| `WeatherWizard` | shield value | `SetTeamGlobalValue` (shield) | 3 |
| `Background` | active flag | `AttachAbilityGroup` while active | 3 |
| `FireworksLauncher` | reform data, schemes | `SpawnGadget` per launch | 3 |
| `Activity` | none | none: `QuickUseWidgetRsp { WIDGET_NOT_ACTIVE }` | stub |

### Config (`config.rs`)

```rust
pub struct WidgetConfig {
    pub material: ItemId,
    pub kind: WidgetKind,
    pub cooldown: Duration,
    pub cooldown_on_fail: Option<Duration>,
    pub group: Option<CdGroupId>,
    pub consume: ConsumeMode,              // enum, not a bool
    pub gadget: Option<GadgetId>,
    pub lasting: Option<Duration>,
    pub max_in_scene: u32,
    pub max_by_player: u32,
    pub invalid_scenes: Vec<SceneId>,
    pub allow_in_dungeon: DungeonRule,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum ConsumeMode { Keep, ConsumeOne }
#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum DungeonRule { Allowed, Forbidden }
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)] pub struct CdGroupId(pub u32);
```

Built at load from `ConfigWidgetNew.json` (`widgetConfigMap`, `cdGroupConfigMap`,
`gadgetConfigMap`). Field names there are readable; only `$type` is obfuscated. Each `$type` hash
is resolved to its config class name by analysis of the 7.2 client (runtime inspection or static
analysis of the class that deserializes the config), recorded in 018's name map with how it was
obtained; a kind is never inferred from field shapes. The older, named
`BinOutput/Widget/ConfigWidget.json` (26 materials) cross-checks the recovered names: a material
present in both must map to the same kind, or the pack build fails. Every kind is built once its
name is recovered. A material whose type stays unresolved is reported by the pack validation and
every use answers `INVALID_WIDGET_MATERIAL_ID`.

### Slots (`slot.rs`)

```rust
#[derive(Component, Debug, Default)]
pub struct WidgetSlots {
    pub quick_use: Option<ItemId>,
    pub attach_avatar: Option<AttachedWidget>,
    pub quick_list: Vec<ItemId>,            // 7.2 quick slot wheel
    pub quick_list_extra: u32,              // the obfuscated second field, kept as sent
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttachedWidget { pub material: ItemId, pub cd_over: UnixMillis }

pub fn set_slot(slots: &mut WidgetSlots, tags: &[WidgetSlotTag], material: ItemId,
    op: WidgetSlotOp, owned: u32, config: &WidgetConfig) -> Result<Vec<WidgetSlotData>, Retcode>;
```

Attach: owned count above 0 (`INVALID_WIDGET_MATERIAL_ID`); the quick-use tag needs an equipable
kind (`INVALID_QUICK_USE_WIDGET`); the attach-avatar tag needs `AttachAvatar`
(`ALREADY_ATTACH_WIDGET` when one is there). Detach of an empty slot: `ALREADY_DETTACH_WIDGET`. Each
change sends `WidgetSlotChangeNotify`. When an `ItemsLost` leaves a slotted material at
`item::count` 0, the slot clears with the same notify (official `onLoseItemEvent`).

### Cooldowns (`cooldown.rs`)

```rust
#[derive(Component, Debug, Default)]
pub struct Cooldowns {
    pub by_material: BTreeMap<ItemId, CooldownEntry>,
    pub by_group: BTreeMap<CdGroupId, CooldownEntry>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CooldownEntry { pub last_use: UnixMillis, pub outcome: UseOutcome }
#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum UseOutcome { Success, Fail }

pub fn ready_at(cd: &Cooldowns, config: &WidgetConfig, groups: &CdGroupTable) -> UnixMillis;
pub fn start(cd: &mut Cooldowns, config: &WidgetConfig, now: UnixMillis, outcome: UseOutcome);
```

`ready_at` is the later of the material's `last_use + cooldown` (or `cooldown_on_fail` after a
failed detection) and the group's `last_use + coolDownSuccess|coolDownFail`. A use before it is
`ITEM_IN_COOLDOWN`. `is_force_ignore_cd` in the request skips the cooldown check only when the
caller's `AccountPermissions` (031) allow `testing.widget.ignore_cd` (003's grammar, so a negated
`-testing.widget.ignore_cd` withholds it from a holder of `testing.*`); for anyone else the flag is
ignored and logged at `debug!`. The cooldown still starts after the use. `WidgetUpdateExtraCDReq`
with `E_SKILL_SHARED` starts the named group as a success. `WidgetCoolDownNotify` carries both maps
after every change.

### Using a widget (`use_plan.rs`)

`QuickUseWidgetReq`, `WidgetDoBagReq`, `UseWidgetCreateGadgetReq`, `UseWidgetRetractGadgetReq`,
`WidgetCaptureAnimalReq` and `AnchorPointOpReq` change the world, so the game's seam handles them
as transactions (032 mechanism 5). This crate gives the player-side halves:

```rust
pub struct WidgetUsePlan { material: ItemId, kind: WidgetKind, cost: Option<CostToken>,
                           effect: WidgetEffect }

#[derive(Clone, Debug, PartialEq)]
pub enum WidgetEffect {
    None,
    SpawnGadget { gadget: GadgetId, pos: Vec3, rot: Vec3, lasting: Option<Duration>,
                  max_in_scene: u32, max_by_player: u32 },
    RetractGadget { entity_id: u32 },
    FindGatherPoint { material: ItemId },
    FindSkyCrystal { material: ItemId },
    DetectNearby { material: ItemId, gadget: Option<GadgetId> },
    DetectTreasureSpots { material: ItemId },
    ScanEntity { entity_id: u32 },
    CaptureMonster { entity_id: u32, material: ItemId },
    AttachAbility { avatar: Guid, group: String },
    DetachAbility { avatar: Guid, group: String },
    AddAvatarBuff { avatar: Guid, buff: u32 },
    SetShield { value: u32 },
    Transfer { scene: SceneId, pos: Vec3, rot: Vec3 },
}

pub fn check_quick_use(world: &World, player: Entity, req: &QuickUseWidgetReq)
    -> Result<WidgetUsePlan, Retcode>;
pub fn check_bag_use(world: &World, player: Entity, req: &WidgetDoBagReq)
    -> Result<WidgetUsePlan, Retcode>;
pub fn apply_use(world: &mut World, player: Entity, plan: WidgetUsePlan) -> WidgetEffect;
```

Player-side checks, in order: a quick-use material set (`WIDGET_NOT_SET_QUICK_USE`); owned
(`INVALID_WIDGET_MATERIAL_ID`); kind known and not `Activity` (`WIDGET_NOT_ACTIVE`); the request's
`param` oneof matches the kind (`WIDGET_QUICK_USE_REQ_PARAM_ERROR`); cooldown (`ITEM_IN_COOLDOWN`);
`ConsumeOne` needs `check_cost` of one. The seam adds the world-side checks (in combat
`WIDGET_IN_COMBAT`, home scene `CANT_USE_WIDGET_IN_HOME_SCENE`, invalid scene or dungeon, distance
and counts) before calling `apply_use`. `apply_use` pays, starts the cooldown (success), updates the
kind's state, calls `player_quest::trigger(QuestTrigger::UseWidget { widget_id })` and the kind's
`player_watcher::report`, and returns the effect for the seam to execute. A detection that finds
nothing reports back (below) and restarts the cooldown as `Fail`.

### Per-kind state (`state.rs`, `anchor.rs`, `report.rs`)

```rust
#[derive(Component, Debug, Default)]
pub struct WidgetState {
    pub anchors: Vec<AnchorPoint>,
    pub last_anchor_use: Option<UnixMillis>,
    pub last_bonfire_use: Option<UnixMillis>,
    pub lunch_box: BTreeMap<u32, ItemId>,
    pub detectors: BTreeMap<ItemId, DetectorHint>,     // one-off gather and light stone
    pub collectors: BTreeMap<ItemId, u32>,             // client collector points
    pub backgrounds: BTreeSet<ItemId>,
    pub shield: u32,
    pub capture_skill_flag: u32,
    pub next_widget_id: u32,
}
pub struct AnchorPoint { pub id: u32, pub scene: SceneId, pub pos: Vec3, pub rot: Vec3,
                         pub end: UnixMillis }
pub struct DetectorHint { pub valid: bool, pub centre: Vec3, pub group: u32, pub config: u32 }
```

- Anchor points: placing one beyond the config count fails `WIDGET_ANCHOR_POINT_FULL`; expired ones
  are dropped at login and on each `AnchorPointOpReq`; op "use" (teleport) with an unknown id is
  `WIDGET_ANCHOR_POINT_NOT_FOUND` and otherwise becomes `WidgetEffect::Transfer`; op "remove"
  deletes and sends `AnchorPointDataNotify`. The gadget itself is respawned by the seam on scene
  entry from this list (the official `tryCreateAnchorPointGadgetAndEnterScene`).
- World answers come back as events routed by the seam into plain calls here:

```rust
pub fn on_gather_hint(world: &mut World, player: Entity, material: ItemId,
    hint: Option<DetectorHint>);
pub fn on_treasure_spots(world: &mut World, player: Entity, region: u32, spots: Vec<Vec3>);
pub fn on_capture(world: &mut World, player: Entity, material: ItemId, result: Result<(), Retcode>);
pub fn on_gather_collected(world: &mut World, player: Entity, group: u32, config: u32);
```

  `on_gather_hint` stores the hint and sends `OneoffGatherPointDetectorDataNotify` or
  `SkyCrystalDetectorDataUpdateNotify`; `on_gather_collected` clears a hint that pointed at the
  collected point (official `onOneoffGatherCollected`).
- `WidgetReportReq`: `is_client_collect` adds `rechargePoints` up to `maxPoints` for the collector
  (`ClientCollectorDataNotify`), `is_clear_hint` and `is_clear_sky_crystal_hint` clear a hint
  (`WIDGET_DETECTOR_NO_HINT_TO_CLEAR` when none), `weather_wizard_shield_value` sets the shield.

### Side-local requests (`handlers.rs`, `on_request` in this crate)

`SetWidgetSlotReq`, `GetWidgetSlotReq`, `SetUpLunchBoxWidgetReq`, `SetWidgetQuickSlotListReq`,
`GetWidgetQuickSlotListReq`, `WidgetReportReq`, `WidgetUpdateExtraCDReq`,
`ChangeWidgetBackgroundActiveStateReq` (the toggle itself; the ability attach is a
`WidgetEffect` the crate pushes as an intent `ApplyWidgetEffect { uid, effect }`, since no
transaction check is needed), `ReformFireworksReq`.

### Fireworks (`fireworks.rs`)

A separate component with its own tag, as the official `PlayerFireworksComp`:

```rust
#[derive(Component, Debug, Default)]
pub struct Fireworks {
    pub reforms: BTreeMap<u32, Vec<FireworksParam>>,   // fireworks id -> reform params
    pub last_launch_scheme: u32,
    pub schemes: BTreeMap<u32, LaunchScheme>,          // scheme id
}
pub struct LaunchScheme { pub fireworks: Vec<u32>, pub params: Vec<FireworksParam> }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FireworksParam { pub kind: u32, pub value: i32 }
```

`ReformFireworksReq` replaces one fireworks id's reform params and sends
`FireworksReformDataNotify` for it (official `onReformFireworks`); `LaunchFireworksReq` (seam) reads
a scheme, stores it as `last_launch_scheme` and sends `FireworksLaunchDataNotify` (official
`onLaunchFireworks`). The `FireworksLauncher` widget kind spawns the gadgets.

### Co-op view

`RemotePlayerWidgetNotify` shows other players' slotted widgets. The crate emits
`WidgetSlotsChanged { uid, slots }`; the seam resends the notify to the other players of the
scene (it needs the scene's player list). Stage 3.

## Persistence

Two tags, scope `Player`, schema 1 each. `feature-widget/widget` holds `WidgetSlots`,
`Cooldowns` and `WidgetState`:

```proto
message WidgetCompBin {
  uint32 quick_use_material = 1;
  AttachedWidgetBin attach_avatar = 2;
  repeated uint32 quick_list = 3;
  uint32 quick_list_extra = 4;
  repeated CooldownBin material_cooldowns = 5;
  repeated CooldownBin group_cooldowns = 6;
  repeated AnchorPointBin anchors = 7;
  uint64 last_anchor_use_ms = 8;
  uint64 last_bonfire_use_ms = 9;
  map<uint32, uint32> lunch_box = 10;
  repeated DetectorHintBin detectors = 11;
  map<uint32, uint32> collector_points = 12;
  repeated uint32 backgrounds = 13;
  uint32 shield = 14;
  uint32 capture_skill_flag = 15;
  uint32 next_widget_id = 16;
  reserved 17;
}
```

`feature-widget/fireworks` holds `Fireworks`, mirroring the official `PlayerFireworksCompBin`:

```proto
message FireworksCompBin {
  repeated FireworksReformBin reforms = 1;
  uint32 last_launch_scheme_id = 2;
  repeated FireworksLaunchSchemeBin schemes = 3;
}
message FireworksReformBin { uint32 id = 1; repeated FireworksParamBin params = 2; }
message FireworksLaunchSchemeBin { uint32 scheme_id = 1; repeated uint32 fireworks_ids = 2;
                                   repeated FireworksParamBin params = 3; }
message FireworksParamBin { uint32 kind = 1; int32 value = 2; }
```

`CooldownBin { uint32 id = 1; uint64 last_use_ms = 2; bool success = 3; }`, mirroring the official
`WidgetCoolDownInfoBin`. Spawned widget gadgets are world runtime state and are not saved; only
anchor points persist, as officially. Official counterparts: `PlayerWidgetCompBin` (34) and
`PlayerFireworksCompBin` (56).

## Events and intents

- Published intent: `ApplyWidgetEffect { uid, effect: WidgetEffect }` (for the side-local
  requests that still touch the world).
- Crossing handlers in the game seam call `check_quick_use`, `check_bag_use`, `apply_use`.
- Consumed through the seam (world events, names assumed for 048): `WidgetGatherHint`,
  `WidgetTreasureSpots`, `WidgetCaptureResult`, and 048's `Gathered` (one-off gather), routed
  into the `on_*` calls above.
- Consumed directly: `PlayerEventKind::ItemsLost` and `ItemsObtained` (slots),
  `PlayerPhase::Login` (expire anchors, notifies).
- Published event: `WidgetSlotsChanged { uid, slots }`. Quest and watcher progress go through
  `player_quest::trigger` and `player_watcher::report` from `apply_use`; no leaf event is
  published for them.

## Packets

In this crate (`on_request`): the side-local list above. In the game seam (`on_request`, after
both checks): `QuickUseWidgetReq`, `WidgetDoBagReq`, `UseWidgetCreateGadgetReq`,
`UseWidgetRetractGadgetReq`, `WidgetCaptureAnimalReq`, `AnchorPointOpReq`, `LaunchFireworksReq`.

Order for a quick use: item notifies (consumed material), `WidgetCoolDownNotify`, the world
effect's notifies (gadget appear, `WidgetGadgetDataNotify` from 048), then `QuickUseWidgetRsp`
(carrying the detector or collector data when the effect answered in the same settle).

Login burst (031): `AllWidgetDataNotify`, `AnchorPointDataNotify`,
`AllWidgetBackgroundActiveStateNotify`, `WidgetCoolDownNotify`, then `FireworksReformDataNotify`
and `FireworksLaunchDataNotify` (the official fireworks `notifyAllData` order).
`WidgetGadgetAllDataNotify` is 048's.

## Data

| Source | Use | 7.2 status |
|---|---|---|
| `BinOutput/WidgetNew/ConfigWidgetNew.json` | widget, cooldown group and gadget configs | present; `$type` obfuscated, names recovered from the 7.2 client into 018's name map |
| `BinOutput/Widget/ConfigWidget.json` | named kinds for 26 materials | present, older, cross-check of the recovered names |
| `WidgetExcelConfigData`, `WidgetGeneralExcelConfigData`, `WidgetUseableExcelConfigData`, `WidgetActiveExcelConfigData` | active regions, dungeon rules | most fields obfuscated; located through the 3.4 field names of the official widget configs in 018's name map, reported where that fails |
| `MaterialExcelConfigData` | `materialType == MATERIAL_WIDGET` | present (055) |
| `WidgetCameraScanExcelConfigData` | scan ids for cameras | present |

A material whose `$type` the client analysis could not resolve stays unusable and is listed in the
pack validation report.

## Tests

Unit tests:

- `kind.rs`: `kind_of_reads_the_recovered_type_name`,
  `a_recovered_name_that_disagrees_with_the_old_config_fails_the_build`,
  `a_material_with_no_known_kind_has_no_kind`.
- `slot.rs`: `setting_quick_use_needs_an_owned_equipable_widget`,
  `a_second_attach_avatar_widget_is_refused`, `losing_the_last_slotted_material_clears_the_slot`.
- `cooldown.rs`: `a_group_cooldown_blocks_every_widget_of_the_group`,
  `a_failed_detection_uses_the_fail_cooldown`, `the_later_of_material_and_group_cooldown_wins`,
  `force_ignore_cd_is_ignored_without_the_testing_node`,
  `force_ignore_cd_skips_the_cooldown_for_a_holder_of_the_testing_node`,
  `a_negated_testing_node_withholds_force_ignore_cd`.
- `use_plan.rs`: `a_param_that_does_not_match_the_kind_is_refused`,
  `a_consuming_widget_without_stock_is_refused_before_cooldown_starts`,
  `apply_use_returns_the_spawn_effect_for_a_gadget_builder`,
  `an_activity_widget_answers_not_active`, `a_use_triggers_the_use_widget_quest_trigger`.
- `anchor.rs`: `placing_past_the_anchor_cap_is_refused`, `expired_anchors_are_dropped_at_login`,
  `using_an_anchor_returns_a_transfer_effect`.
- `report.rs`: `collector_points_stop_at_max_points`, `clearing_a_missing_hint_is_refused`,
  `collecting_the_hinted_point_clears_the_hint`.
- `persist.rs`: `widget_state_round_trips`, `fireworks_round_trip_under_their_own_tag`.
- `fireworks.rs`: `reforming_replaces_only_that_fireworks_params`,
  `launching_records_the_last_scheme`.

In-game checks, recorded in the crate's `INDEX.md`:

- [ ] **In-game:** equip a widget from the gadget bag into the quick-use slot; the slot icon
  shows it after a relog.
- [ ] **In-game:** place a portable waypoint, walk away, teleport to it from the map; the
  waypoint gadget stands where placed and the teleport lands there.
- [ ] **In-game:** use a gadget with a cooldown twice in a row; the second use is refused and the
  cooldown ring counts down.
- [ ] **In-game (stage 2):** use an ore or crystal detector near a one-off gather point; the hint
  circle appears; collecting the point clears it.
- [ ] **In-game (stage 2):** with a wind-catcher style collector, collect points in the field;
  the point count rises to its maximum.
- [ ] **In-game (stage 3):** toggle a background widget; its effect appears on the active
  character and survives a character switch.

## References

- hk4e-sources: `gameserver/src/player/player_fireworks_comp.cpp` (`onReformFireworks`,
  `onLaunchFireworks`, `notifyAllData`), `gameserver/src/player/widget/player_widget_comp.cpp`
  (`commonCheckWidgetBeforeUse`, `quickUseWidgetNew`, `setSlot`, `useAnchorPoint`,
  `checkUseBonfireWidget`, `onLoseItemEvent`, `onOneoffGatherCollected`), `widget_base.cpp`,
  `widget_gadget_mgr.cpp` (world-side lifecycle, for 048), each `widget_*.cpp` for its kind,
  `hk4e_proto` `bin.server` `PlayerWidgetCompBin`, `WidgetDetailBin`.
- Grasscutter: `src/main/java/emu/grasscutter/server/packet/recv/HandlerQuickUseWidgetReq.java`,
  `HandlerSetWidgetSlotReq.java`, `HandlerWidgetDoBagReq.java`.
- AstaPS: `src/main/java/emu/grasscutter/server/packet/recv/HandlerQuickUseWidgetReq.java`,
  `HandlerGetWidgetQuickSlotListReq.java`, `HandlerSetUpLunchBoxWidgetReq.java`,
  `game/player/WidgetPetHelper.java`.
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_widget.proto`, `retcode.proto`.
- animegamedata2: `BinOutput/WidgetNew/ConfigWidgetNew.json`, `BinOutput/Widget/ConfigWidget.json`,
  `ExcelBinOutput/WidgetExcelConfigData.json`, `WidgetGeneral`, `WidgetUseable`.

## Tasks

- [ ] Create the crate and its `INDEX.md` entry; add the widget config loader to
  `open-shen-resources` (`binout/widget.rs`) with the fallback kind map and tests.
- [ ] Recover every `ConfigWidgetNew` `$type` name from the 7.2 client, record how each was
  obtained, and hand them to 018's name map (report to 018's owner); list what stays unresolved.
- [ ] `config.rs`, `kind.rs`: tests, then implementation.
- [ ] `cooldown.rs`, `slot.rs`: tests, then implementation and their handlers.
- [ ] Stage 1: `use_plan.rs` for stage 1 kinds and `anchor.rs`; tests first; hand the seam
  handler list to the lead for 032.
- [ ] Stage 2: detectors, collector, cameras, capture; `report.rs` and the `on_*` calls.
- [ ] Stage 3: ability-group kinds, weather wizard, background, `fireworks.rs` with its own tag,
  remote widget view.
- [ ] Register `testing.widget.ignore_cd` in 034's node list (report to 034's owner).
- [ ] `persist.rs` with a round trip; login notifies; in-game items; full gate.
- [ ] Add the retcodes used here to 003's `retcodes!` list (report to 003's owner).

## Open questions

None.
