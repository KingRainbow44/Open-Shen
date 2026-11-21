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
    pub kind: Option<WidgetKind>,
    pub group: CdGroupId,
    pub consume: ConsumeMode,              // enum, not a bool
    pub slots: Vec<SlotTag>,               // from `tags`; empty for a bag-only widget
    pub cooldown: Duration,                // the row's own `coolDown`: anchor points only
    pub gadget: Option<GadgetId>,
    pub lasting: Option<Duration>,
    pub max_in_scene: u32,
    pub max_by_player: u32,
    pub invalid_scenes: Vec<SceneId>,
    pub ability_group: Option<String>,
    pub buff: Option<u32>,
    pub hint_radius: u32,
    pub max_points: u32,
    pub recharge_points: u32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum ConsumeMode { Keep, ConsumeOne }
#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum SlotTag { QuickUse, AttachAvatar }
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)] pub struct CdGroupId(pub u32);
```

Built from 017's `WidgetTables` (`open-shen-resources` `binout/widget.rs`, `Area::Widget`), which
reads `ConfigWidgetNew.json` (`widgetConfigMap`, `cdGroupConfigMap`; `gadgetConfigMap` is the
world's, 048) and the older `BinOutput/Widget/ConfigWidget.json`. Official 3.4 already reads
`ConfigWidgetNew` (`WidgetJsonNewConfig`): slots come from each row's `tags` (`ActionPanel`,
`FlyAttach`) and cooldowns from its `cdGroup`, both readable in 7.2, so slots and cooldowns work
for every material whatever its kind. Only `$type` is obfuscated. Each `$type` hash is resolved to
its config class name by analysis of the 7.2 client, recorded in 018's name map with how it was
obtained; a kind is never inferred from field shapes. Until then the fallback kind map is the
legacy `ConfigWidget.json`: the material's named `$type` there (25 of 104 materials resolve; the
blessing camera's class has no kind). `kind_of_type` reads both the 3.4 `ConfigWidgetToy*` names
and the legacy `ConfigWidget*` ones; a recovered name that disagrees with the legacy one leaves the
material without a kind (the pack build's own cross-check is 018's). A material with no kind is
listed by `kind::unresolved` and every use answers `INVALID_WIDGET_MATERIAL_ID`. The lunch box
sets are the union of every row's `reviveMaterials` and of `healMaterials`
(`noticeAddHpMaterials`, `otherAddHpMaterials`), as official `rewriteWidgetConfig`.

### Slots (`slot.rs`)

```rust
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct WidgetSlots {
    pub quick_use: Option<ItemId>,
    pub attach_avatar: Option<ItemId>,
    pub quick_list: Vec<ItemId>,            // 7.2 quick slot wheel
    pub quick_list_extra: u32,              // the obfuscated second field, kept as sent
}

pub fn check_usable(world: &World, player: Entity, data: &ResourcePack, material: ItemId)
    -> Result<WidgetConfig, Retcode>;
pub fn set_slot(slots: &mut WidgetSlots, data: &ResourcePack, config: &WidgetConfig,
    op: WidgetSlotOp) -> Vec<SlotChange>;
```

Official `setSlot`, which ignores the request's `tag_list`: the config's own tags pick the slots.
No widget row is `FAIL`. An attach first passes official `commonCheckWidgetBeforeUse`
(`check_usable`: material row `NOT_FOUND_CONFIG`, owned `ITEM_COUNT_IS_ZERO`, widget row
`INVALID_QUICK_USE_WIDGET`, activity `WIDGET_NOT_ACTIVE`, which an attach still passes). Per tag,
an attach clears every slot of the widget already there, then takes it; a detach clears the slot,
and an empty one clears silently. Each change sends `WidgetSlotChangeNotify` (material 0 on a
detach), then `WidgetSlotsChanged` goes out for the co-op view. `GetWidgetSlotRsp` lists quick use
then attach avatar, an empty one as material 0, inactive (official `packSlotInfo`). Official
`onLoseItemEvent` only touches an attach-ability-group widget in the quick-use slot, so a material
reaching 0 keeps its slot here too. `GetWidgetQuickSlotListReq` (the 7.2 client's 6949 burst)
answers with `quick_list` and its extra field; `SetWidgetQuickSlotListReq` stores both as sent.

### Cooldowns (`cooldown.rs`)

```rust
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Cooldowns { pub groups: BTreeMap<CdGroupId, CooldownEntry> }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CooldownEntry { pub last_use: UnixMillis, pub outcome: UseOutcome }
#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum UseOutcome { Success, Fail }

pub fn duration(tables: &WidgetTables, group: CdGroupId, outcome: UseOutcome) -> Duration;
pub fn check(cd: &Cooldowns, tables: &WidgetTables, group: CdGroupId, now: UnixMillis)
    -> Result<(), Retcode>;
pub fn start_and_notify(world: &mut World, player: Entity, group: CdGroupId, outcome: UseOutcome);
```

Official 3.4 keeps cooldowns per group only (`checkWidgetGroupCoolDown`,
`updateWidgetGroupCoolDown`): a group with no config row is `NOT_FOUND_CONFIG`, a use before
`last_use + coolDownSuccess|coolDownFail` is `ITEM_IN_COOLDOWN`, and a started group without a
config row lasts 60 s on success and 5 s on failure. `isUnderTimeScale` is read but runs on the
wall clock. `is_force_ignore_cd` skips the check only for a holder of `testing.widget.ignore_cd`
(`IGNORE_CD_NODE`, 003's grammar, so `-testing.widget.ignore_cd` withholds it from a holder of
`testing.*`); for anyone else it is ignored and logged at `debug!`. Permissions are passed in by the
seam (`UseContext`), since no `AccountPermissions` component exists (034 keeps them on the
locator). The cooldown still starts after the use. `WidgetCoolDownNotify` carries the one group
that changed, its end time in ms, as official.

### Using a widget (`use_plan.rs`)

`QuickUseWidgetReq`, `WidgetDoBagReq`, `UseWidgetCreateGadgetReq`, `UseWidgetRetractGadgetReq`,
`WidgetCaptureAnimalReq` and `AnchorPointOpReq` change the world, so the game's seam handles them
as transactions (032 mechanism 5). This crate gives the player-side halves:

```rust
pub struct UseContext<'a> { pub scene: SceneId, pub permissions: &'a PermissionSet }
pub struct WidgetUsePlan { pub material: ItemId, pub kind: WidgetKind, pub group: CdGroupId,
                           pub effect: WidgetEffect, cost: Option<CostToken>, anchor: .. }

#[derive(Clone, Debug, PartialEq)]
pub enum WidgetEffect {
    None,
    SpawnGadget { gadget: GadgetId, pos: Vec3, rot: Vec3, lasting: Option<Duration>,
                  max_in_scene: u32, max_by_player: u32 },
    FindGatherPoint { material: ItemId },
    FindSkyCrystal { material: ItemId },
    DetectNearby { material: ItemId, gadget: Option<GadgetId> },
    DetectTreasureSpots { material: ItemId },
    ScanEntity { entity_id: u32 },
    AttachAbility { group: String },      // to the current avatar, the seam picks it
    DetachAbility { group: String },
    AddAvatarBuff { buff: u32 },
    Transfer { scene: SceneId, pos: Vec3, rot: Vec3 },
}

pub fn check_quick_use(world: &World, player: Entity, req: &QuickUseWidgetReq, cx: &UseContext)
    -> Result<WidgetUsePlan, Retcode>;
pub fn check_bag_use(world: &World, player: Entity, req: &WidgetDoBagReq, cx: &UseContext)
    -> Result<WidgetUsePlan, Retcode>;
pub fn apply_use(world: &mut World, player: Entity, plan: WidgetUsePlan) -> WidgetEffect;
pub fn on_detect_failed(world: &mut World, player: Entity, material: ItemId);
```

Player-side checks, in order (official `quickUseWidgetNew`): a quick-use material set
(`WIDGET_NOT_SET_QUICK_USE`); `check_usable` (above); kind known (`INVALID_WIDGET_MATERIAL_ID`)
and not `Activity` (`WIDGET_NOT_ACTIVE`); the group cooldown; the request's `param` oneof matches
the kind (`WIDGET_QUICK_USE_REQ_PARAM_ERROR`: location for gadget builder, bonfire and anchor
point, camera info for cameras); an anchor point's `check_place`; `ConsumeOne` needs `check_cost`
of one. A bag use (official `WidgetDoBagReq`) needs a row with no tags (`FAIL` otherwise) and runs
the same checks without the slot. The seam adds the world-side checks (in combat
`WIDGET_IN_COMBAT`, home scene `CANT_USE_WIDGET_IN_HOME_SCENE`, own world, distance and counts)
before calling `apply_use`. `apply_use` pays, starts the group as a success, keeps the kind's
state (anchor placed, bonfire time) and returns the effect for the seam to execute. A detection
that finds nothing calls `on_detect_failed`, which restarts the group as `Fail`. Kinds whose use is
not built yet (client collector, capture, attach ability group, attach ability trigger, feather,
weather wizard, background, fireworks launcher) answer `FAIL`. The quest trigger waits on 059's
`QuestTrigger::UseWidget`.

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
  uint32 attach_avatar_material = 2;
  repeated uint32 quick_list = 3;
  uint32 quick_list_extra = 4;
  repeated CooldownBin group_cooldowns = 5;
  repeated AnchorPointBin anchors = 6;
  uint64 last_anchor_use_ms = 7;
  uint64 last_bonfire_use_ms = 8;
  map<uint32, uint32> lunch_box = 9;
  repeated DetectorHintBin detectors = 10;
  DetectorHintBin sky_crystal = 11;
  map<uint32, uint32> collector_points = 12;
  repeated uint32 backgrounds = 13;
  uint32 shield = 14;
  uint32 next_widget_id = 15;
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

`CooldownBin { uint32 id = 1; uint64 last_use_ms = 2; bool success = 3; }`, keyed by group, as
the official `WidgetCoolDownInfoBin`. Spawned widget gadgets are world runtime state and are not
saved; only anchor points persist, as officially. Official counterparts: `PlayerWidgetCompBin`
(34) and `PlayerFireworksCompBin` (56).

## Events and intents

- Published intent: `ApplyWidgetEffect { uid, effect: WidgetEffect }` (for the side-local
  requests that still touch the world).
- Crossing handlers in the game seam call `check_quick_use`, `check_bag_use`, `apply_use`.
- Consumed through the seam (world events, names assumed for 048): `WidgetGatherHint`,
  `WidgetTreasureSpots`, `WidgetCaptureResult`, and 048's `Gathered` (one-off gather), routed
  into the `on_*` calls above.
- Consumed directly: `PlayerPhase::Login` (expire anchors); the burst at `RANK_WIDGET`.
- Published event: `WidgetSlotsChanged { uid, slots }`. Quest and watcher progress will go
  through `player_quest::trigger` and `player_watcher::report` from `apply_use` once 059 has
  `QuestTrigger::UseWidget`; no leaf event is published for them.

## Packets

In this crate (`on_request`): the side-local list above. In the game seam (`on_request`, after
both checks): `QuickUseWidgetReq`, `WidgetDoBagReq`, `UseWidgetCreateGadgetReq`,
`UseWidgetRetractGadgetReq`, `WidgetCaptureAnimalReq`, `AnchorPointOpReq`, `LaunchFireworksReq`.

Order for a quick use: item notifies (consumed material), `WidgetCoolDownNotify`, the world
effect's notifies (gadget appear, `WidgetGadgetDataNotify` from 048), then `QuickUseWidgetRsp`
(carrying the detector or collector data when the effect answered in the same settle).

Login burst (031, rank `RANK_WIDGET` 4000): `AllWidgetDataNotify` alone carries anchors, lunch
box, slots, cooldown groups, collectors, backgrounds, weather wizard shield, sky crystal and the
quick slot list (official `notifyAllData`), then `FireworksReformDataNotify` and
`FireworksLaunchDataNotify` (the official fireworks `notifyAllData` order).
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
  `an_obfuscated_type_falls_back_to_the_legacy_name`,
  `a_recovered_name_that_disagrees_with_the_old_config_has_no_kind`,
  `a_material_with_no_known_kind_has_no_kind`.
- `slot.rs`: `setting_quick_use_needs_an_owned_widget_with_a_config`,
  `an_activity_widget_still_takes_its_slot`,
  `a_second_attach_avatar_widget_replaces_the_first_and_its_other_slot`,
  `detaching_clears_the_slot_and_an_empty_slot_detaches_silently`,
  `the_slot_list_names_both_slots_in_official_order`.
- `cooldown.rs`: `a_group_cooldown_blocks_every_widget_of_the_group`,
  `a_failed_detection_uses_the_fail_cooldown`, `a_group_without_a_config_row_is_not_found`,
  `force_ignore_cd_is_ignored_without_the_testing_node`,
  `force_ignore_cd_skips_the_cooldown_for_a_holder_of_the_testing_node`,
  `a_negated_testing_node_withholds_force_ignore_cd`.
- `use_plan.rs`: `a_param_that_does_not_match_the_kind_is_refused`,
  `a_consuming_widget_without_stock_is_refused_before_cooldown_starts`,
  `apply_use_returns_the_spawn_effect_for_a_gadget_builder`,
  `an_activity_widget_answers_not_active`, `a_widget_with_no_known_kind_is_an_invalid_material`,
  `force_ignore_cd_needs_the_testing_node`,
  `a_detector_asks_for_the_gather_point_and_a_miss_uses_the_fail_cooldown`,
  `a_bag_use_places_an_anchor_point`; `a_use_triggers_the_use_widget_quest_trigger` waits on 059.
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

- [x] Create the crate and its `INDEX.md` entry; add the widget config loader to
  `open-shen-resources` (`binout/widget.rs`) with the fallback kind map and tests.
- [ ] Recover every `ConfigWidgetNew` `$type` name from the 7.2 client, record how each was
  obtained, and hand them to 018's name map (report to 018's owner); list what stays unresolved.
- [x] `config.rs`, `kind.rs`: tests, then implementation.
- [x] `cooldown.rs`, `slot.rs`: tests, then implementation and their handlers (slots, the 7.2
  quick slot list, group cooldowns).
- [ ] `WidgetUpdateExtraCDReq`: official needs the `ConfigWidgetUseAttachAbilityGroup` row's
  `sharedCdGroup` and the capture widget's skill flag, so it waits on the kind recovery and
  capture.
- [x] Stage 1: `use_plan.rs` for stage 1 kinds and `anchor.rs`; tests first; hand the seam
  handler list to the lead for 032.
- [ ] Stage 1: the `UseWidget` quest trigger from `apply_use`, once 059 adds
  `QuestTrigger::UseWidget`.
- [x] Stage 2: detectors (`FindGatherPoint`, `FindSkyCrystal`, `DetectNearby`,
  `DetectTreasureSpots`), collector reports, camera scans; `report.rs` with `on_gather_hint` and
  `on_gather_collected`.
- [ ] Stage 2: capture (`WidgetCaptureAnimalReq`, `on_capture`), the treasure spot answer
  (`on_treasure_spots`) and the collector's own quick use.
- [x] Stage 3: background toggle, `fireworks.rs` with its own tag (state, notifies), remote widget
  view event (`WidgetSlotsChanged`).
- [ ] Stage 3: the attach ability group, attach ability trigger, feather and weather wizard uses,
  and `ReformFireworksReq` (official checks it against the fireworks excel tables, not loaded yet).
- [x] The crate checks `testing.widget.ignore_cd` (`cooldown::IGNORE_CD_NODE`).
- [ ] Register `testing.widget.ignore_cd` in 034's node list (report to 034's owner).
- [x] `persist.rs` with a round trip; login notifies; in-game items; full gate.
- [x] Add the retcodes used here to 003's `retcodes!` list.

## Open questions

None.

## Progress

- [11-20-2026] (23:13:06) Built on `feat/feature-widget-quick-use`: `Area::Widget` with
  `WidgetTables` (`ConfigWidgetNew.json` rows and cooldown groups, the legacy `ConfigWidget.json`
  `$type` per material, the lunch box sets), the crate with `kind`, `config`, `cooldown`, `slot`,
  `state`, `anchor`, `use_plan`, `report`, `fireworks`, `handlers`, `persist`, the
  `GetWidgetQuickSlotListReq` answer, and twelve retcodes in 003's list. Design changed to match
  official 3.4, which already reads `ConfigWidgetNew`: slots from the row's tags (no
  `ALREADY_ATTACH_WIDGET`, a detach of an empty slot is silent), cooldowns per group only, one
  `AllWidgetDataNotify` at login, no slot clear on `ItemsLost`. Agent picks: the fallback kind map
  is the legacy file's named `$type` by material (25 of 104 resolve), never a hash shared with
  another material; permissions reach `check_quick_use` through `UseContext` from the seam;
  effects name no avatar, the seam picks the current one; anchor ids count from 1; kinds without
  a reason of their own pay with `PLAYER_USE_ITEM`; `isUnderTimeScale` runs on the wall clock;
  the lunch box sets take every row's lists rather than finding the lunch box class. Not wired
  into the game here: the stock plugin list, the seam handlers (`QuickUseWidgetReq`,
  `WidgetDoBagReq`, `AnchorPointOpReq`, `UseWidgetCreateGadgetReq`, `UseWidgetRetractGadgetReq`,
  `WidgetCaptureAnimalReq`, `LaunchFireworksReq`) and the `ApplyWidgetEffect` executor (032).
  The 7.2 protocol has no `GetWidgetQuickSlotListRsp` (name translation 9610) or
  `SetWidgetQuickSlotListReq` yet, so the answer is dropped by the gate until 009 maps it.
