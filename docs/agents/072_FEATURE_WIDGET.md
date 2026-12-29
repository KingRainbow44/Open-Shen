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
  (008's generated names). 056: `avatar::by_guid`. 020: `ActiveTeam`.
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
- 003_TYPES: `PermissionNode`, `PermissionSet::allows` (negated nodes included); the seam passes
  the caller's permissions in through `UseContext`.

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
  src/detect.rs      one-off gather point detector uses: GatherFound, apply_gather_search
  src/hit_tree.rs    the quick hit tree's armed flag, reach and tree pick
  src/handlers.rs    side-local requests
  src/persist.rs
```

### Kinds (`kind.rs`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WidgetKind {
    AnchorPoint, Bonfire, LunchBox, GadgetCreator, GadgetBuilder, OpenPage,
    ToyInstrument, ToyCrystal, QuickHitTree, AddBuffToy,
    ClientDetector, OneoffGatherPointDetector, TreasureMapDetector, LightStone, ClientCollector,
    Camera, ScanCamera, TakePhoto, CaptureAnimal,
    AbilityGroupGenerator, AttachAbilityGroup, UseAttachAbilityTrigger, ThunderBirdFeather,
    WeatherWizard, Background, FireworksLauncher,
    Activity,          // activity gacha, aranara controller, coin collect, dig scanner, rock
                       // board, miracle ring, water sprite: stub-only (human ruling), a quick
                       // use is refused; the miracle ring runs through its own requests (below)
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
| `AbilityGroupGenerator` (legacy `AttachAvatar`: seelies, Endora) | the attach-avatar slot | `AttachAbility` when the attach-avatar slot takes it, `DetachAbility` when it leaves, on the team when the row's `isTeam` is set and on the avatar alone (official none filter) otherwise; a quick use answers `FAIL` (official `WidgetBase::onQuickUse`) | 1 |
| `GadgetCreator` (official `WidgetTeapotCreator`) | none | `CreateGadget` or `RetractGadget` | 1 |
| `GadgetBuilder` | none | `SpawnGadget` with a lifetime | 1 |
| `OpenPage` | none | none, the client opens a page | 1 |
| `ToyInstrument`, `QuickHitTree`, `AddBuffToy` | cooldown only | `AddAvatarBuff` or `AddTeamBuff` for the buff toy, by the buff's type, else none | 1 |
| `ToyCrystal` | cooldown only (the meter is 069's regional play var) | none in the world: its ability group rides the quick-use slot, and a quick use spends `energyCost` from its `meterType` regional play var before its group starts, `WIDGET_TOY_CRYSTAL_ENERGY_NOT_ENOUGH` when short (The crystal toy) | 2 |
| `ClientDetector` (treasure seeking seelie, compasses) | cooldown result | `DetectNearby`: none in the world, the client detects and the script's `SetClientDetectorCoolDownResult` starts the group | 2 |
| `OneoffGatherPointDetector` | per material: hint valid, centre, group, config | `FindGatherPoint { material }`, searched by the seam within the quick use and settled by `detect::apply_gather_search` | 2 |
| `TreasureMapDetector` | region detected | `DetectTreasureSpots`: `ACTIVITY_CLOSE` while no treasure map activity is open, which is always until one is built | 2 |
| `LightStone` | hint, centre, group, config | `FindSkyCrystal`, not built (regional play energy and level) | 2 |
| `ClientCollector` (wind catcher style) | per material current points | none in the world: a quick use spends a point (official `WidgetClientCollector::onQuickUse`), `WIDGET_CLIENT_COLLECTOR_NEED_POINTS` when none is left, and the Rsp carries its `client_collector_data`; `WidgetReportReq` adds points | 2 |
| `Camera` | none | `ScanEntity { entity_id }`: `EVENT_USE_WIDGET_TOY_FOX_CAMERA` on the entity's group | 2 |
| `ScanCamera` | none | none: a quick use answers `FAIL` (official `WidgetBase::onQuickUse`) | 2 |
| `TakePhoto` | none | none | 2 |
| `CaptureAnimal` | skill flag (set by `WidgetUpdateExtraCDReq`, saved) | `CaptureMonster { entity_id }`, answered with the drop; a quick use toggles its second group as the attach ability group it extends | 2 |
| `AttachAbilityGroup` (official `ConfigWidgetUseAttachAbilityGroup`) | attached flag per material, unsaved as official | a quick use toggles `abilityGroupNameSecond` (none filter) with `WidgetUseAttachAbilityGroupChangeNotify` and starts the group unless `isUpdateCDAfterAbilityTrigger`; leaving quick use takes it off silently; an avatar change takes it off with the notify unless the row skips it or waits for the trigger | 3 |
| `UseAttachAbilityTrigger`, `ThunderBirdFeather` | none | `abilityGroupName` follows the quick-use slot (team when `isTeam`); a quick use starts the group when it is not 0 and asks for nothing | 3 |
| `WeatherWizard` | shield value | its ability group with the attach-avatar slot, as the generator it extends (official `WidgetWeatherWizard`); while slotted, `SetTeamGlobalValue` sets `levelSGVKey` to the `gadgetChainId` chain's level when slotted, on that chain's level change and after a scene entry (which also sends `WidgetWeatherWizardDataNotify`); a quick use answers `FAIL` | 3 |
| `Background` | active flag | `AttachAbilityGroup` while active | 3 |
| `FireworksLauncher` | reform data, schemes | `SpawnGadget` per launch | 3 |
| `Activity` | none | none: `QuickUseWidgetRsp { WIDGET_NOT_ACTIVE }`; the miracle ring runs through `UseMiracleRingReq` instead (The miracle ring) | stub |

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
    pub ability_scope: AbilityScope,      // from `isTeam`
    pub ability_group_second: Option<String>, // what an attach ability group toggles
    pub cd_after_trigger: bool,           // `isUpdateCDAfterAbilityTrigger`
    pub keep_on_avatar_change: bool,      // `isSkipTakeOffAbilityGroupWhenChangeAvatar`
    pub shared_group: Option<CdGroupId>,  // `sharedCdGroup`
    pub buff: Option<u32>,
    pub hint_radius: u32,
    pub hint_group: u32,                  // one-off detectors: a find clears the group's others
    pub gather_point_type: u32,
    pub grid_search_range: u32,           // in Remote mesh cells
    pub nearby_radius: u32,
    pub camera_id: u32,                   // `cameraID`, keys the camera scan excel
    pub max_points: u32,
    pub recharge_points: u32,
    pub shield_max: u32,
    pub gadget_chain: Option<u32>,        // the weather wizard's `gadgetChainId`
    pub level_sgv_key: Option<String>,    // and its `levelSGVKey`
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum ConsumeMode { Keep, ConsumeOne }
#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum SlotTag { QuickUse, AttachAvatar }
#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum AbilityScope { Team, NoneFilter }
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)] pub struct CdGroupId(pub u32);
```

Built from 017's `WidgetTables` (`open-shen-resources` `binout/widget.rs`, `Area::Widget`), which
reads `ConfigWidgetNew.json` (`widgetConfigMap`, `cdGroupConfigMap`, and `gadgetConfigMap` for the
seam's gadget checks) and the older `BinOutput/Widget/ConfigWidget.json`. Official 3.4 already reads
`ConfigWidgetNew` (`WidgetJsonNewConfig`): slots come from each row's `tags` (`ActionPanel`,
`FlyAttach`) and cooldowns from its `cdGroup`, both readable in 7.2, so slots and cooldowns work
for every material whatever its kind. Only `$type` is obfuscated. Each `$type` hash is resolved to
its config class name by analysis of the 7.2 client, recorded in 018's name map with how it was
obtained; a kind is never inferred from field shapes. Until then the fallback kind map is the
legacy `ConfigWidget.json`: the material's named `$type` there (26 of 104 materials resolve,
counting the 7.2 teapot's alias in `kind.rs`; the blessing camera's class has no kind).
`kind_of_type` reads both the 3.4 `ConfigWidgetToy*` names and the legacy `ConfigWidget*` ones.
3.4 has no attach avatar class, and the 7.2 file gives the
legacy `ConfigWidgetAttachAvatar` rows the same `$type` hash as the ability group generator, so
legacy `AttachAvatar` reads as `AbilityGroupGenerator`. A recovered name that disagrees with the
legacy one leaves the material without a kind (the pack build's own cross-check is 018's). A material with no kind is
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
detach). An `AbilityGroupGenerator` taking or leaving the attach-avatar slot pushes
`ApplyWidgetEffect` with `AttachAbility` or `DetachAbility` for its group (official
`onAttachAvatar`, `onDetachAvatar`); official `onLogin` re-adds the group of a slotted one
(`WidgetAbilityGroupGenerator::onLogin`, which the weather wizard inherits): here `slot::on_spawned`
pushes the same `AttachAbility` from the `Spawned` hook, since world-ability's groups are runtime
and start empty in every world the player is restored into, a login included. A slotted feather's or
attach ability trigger's group comes back the same way from the quick-use slot (official
`WidgetThunderBirdFeather::onLogin`, `WidgetUseAttachAbilityTrigger::onLogin`). Then
`WidgetSlotsChanged` goes out for the co-op view. `GetWidgetSlotRsp` lists quick use then attach
avatar, an empty one as material 0, inactive (official `packSlotInfo`), a slotted one as
`active::shown_active` (official `isActive`: a `Resident` widget always, an `Activity` one as its
last check found). That check (official `WidgetBase::onCheckActiveTimer`): `active::arm`, on each
slot change and on `Spawned`, keeps the found-active set (`ActiveChecks`, unsaved) to the slotted
activity widgets, checks them at once and then each `CHECK_PERIOD` (1 s) with `is_active`, and
each flip (`active::record`) sends `WidgetActiveChangeNotify` with the widget's slot data; a
widget leaving its slot drops out silently. The slot change notify of an attach carries the same
flag, after the check. Official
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
/// Now on the wall clock and on the player's game time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clocks { pub wall: UnixMillis, pub game: UnixMillis }
impl Clocks {
    pub fn of(world: &World, player: Entity) -> Self;
    pub fn for_group(self, tables: &WidgetTables, group: CdGroupId) -> UnixMillis;
}
pub fn settle(cd: &mut Cooldowns, state: &mut WidgetState, tables: &WidgetTables,
    clocks: Clocks);   // pure
pub fn settle_player(world: &mut World, player: Entity);
pub fn clear(world: &mut World, player: Entity) -> usize;
```

Official 3.4 keeps cooldowns per group only (`checkWidgetGroupCoolDown`,
`updateWidgetGroupCoolDown`): a group with no config row is `NOT_FOUND_CONFIG`, a use before
`last_use + coolDownSuccess|coolDownFail` is `ITEM_IN_COOLDOWN`, and a started group without a
config row lasts 60 s on success and 5 s on failure. An `isUnderTimeScale` group stamps and checks
the player's game time instead of the wall clock (official `getPlayerTimeMs`; the 7.2 client
reads the capture net's shared group 23 so). `is_force_ignore_cd` skips the check only for a holder of `testing.widget.ignore_cd`
(`IGNORE_CD_NODE`, 003's grammar, so `-testing.widget.ignore_cd` withholds it from a holder of
`testing.*`); for anyone else it is ignored and logged at `debug!`. Permissions are passed in by the
seam (`UseContext`), since no `AccountPermissions` component exists (034 keeps them on the
locator). The cooldown still starts after the use. `WidgetCoolDownNotify` carries the one group
that changed, its end time in ms, as official.

Official stores each group's `last_use_time` (ms) and the end is `last_use + length`, read
against the clock; the anchor point keeps its own last use the same way. Official's clock never
runs back, ours can (034's `time` command): a use stamped on a clock later rewound would leave
a cooldown longer than its group. `settle` brings every group's `last_use` down to its own clock's now
(`Clocks::for_group`) and the anchor and bonfire last uses down to the wall clock, so no
cooldown outlasts its own length; a game time group saved with a wall-clock stamp (before the
group counted game time) is far past the game time and so restarts at it, instead of locking the
7.2 client's button for decades; a lowered offset takes
a running world's `WallClock` back too, so `settle_player` runs on every `PlayerPhase::Login`
(a relog into the same world included) and the clamped values are what the save keeps. `clear` (034's `widget clearcd`) drops every
group and the anchor and bonfire uses and sends each dropped group with time 0, as official's
ignore-cd notify does, then the anchor point notify.

### Script reads (`cooldown.rs`, `capture.rs`)

053's `open-shen-script-feature-widget` reads three things here (its "M8 widget bindings"):

```rust
// cooldown.rs
pub fn set_detector_result(world: &mut World, player: Entity, material: ItemId,
    outcome: UseOutcome) -> Result<(), Retcode>;
// capture.rs
pub fn match_tags(data: &ResourcePack, material: ItemId, monster: MonsterId) -> BTreeSet<u32>;
```

- `IsWidgetEquipped` reads `WidgetSlots::get(SlotTag::QuickUse)` directly: official
  `findSlotWidget` looks up `ActionPanel` (data value 1), the quick-use slot.
- `set_detector_result` is official `setClientDetectorCoolDownResult`: `NOT_FOUND_CONFIG` unless
  the material's kind is `ClientDetector`, else `start_and_notify` on its group with the outcome.
- `match_tags` is official `getWidgetCaptureMonsterMatchTagsSet`: empty unless the material's
  kind is `CaptureAnimal`; else the row's non-zero `captureTagArray` (017's
  `WidgetRow::capture_tag_array`) entries in the monster's capture tags (017's
  `MonsterTables::capture_tags`).
- Kinds come from `kind_of` as everywhere else: 7.2's 220058 detector and its three capture rows
  have no kind until the `$type` recovery task, so they read as no detector and no capture widget.

### Using a widget (`use_plan.rs`)

`QuickUseWidgetReq`, `WidgetDoBagReq`, `UseWidgetCreateGadgetReq`, `UseWidgetRetractGadgetReq`,
`WidgetCaptureAnimalReq` and `AnchorPointOpReq` change the world, so the game's seam handles them
as transactions (032 mechanism 5). This crate gives the player-side halves:

```rust
pub struct UseContext<'a> { pub scene: SceneId, pub avatar_pos: Vec3, pub avatar_rot: Vec3,
                           pub in_own_world: bool, pub permissions: &'a PermissionSet }
pub struct WidgetUsePlan { pub material: ItemId, pub kind: WidgetKind, pub group: CdGroupId,
                           pub effect: WidgetEffect, cost: Option<CostToken>, anchor: .. }

#[derive(Clone, Debug, PartialEq)]
pub enum WidgetEffect {
    None,
    SpawnGadget { gadget: GadgetId, pos: Vec3, rot: Vec3, lasting: Option<Duration>,
                  max_in_scene: u32, max_by_player: u32, anchor: Option<u32> },
    FindGatherPoint { material: ItemId },
    FindSkyCrystal { material: ItemId },
    DetectNearby { material: ItemId, gadget: Option<GadgetId> },
    DetectTreasureSpots { material: ItemId },
    ScanEntity { entity_id: u32 },
    AttachAbility { group: String, scope: AbilityScope }, // the seam picks the current avatar
    DetachAbility { group: String, scope: AbilityScope },
    AddAvatarBuff { buff: u32 },
    AddTeamBuff { buff: u32 },
    Transfer { scene: SceneId, pos: Vec3, rot: Vec3 },
    CreateGadget { gadget: GadgetId, pos: Vec3, rot: Vec3, retract: Retract },
    RetractGadget { entity_id: u32 },
    SetTeamGlobalValue { key: String, value: f32 },   // on the scene's team entity
}
pub enum Retract { Oldest, Nothing }      // RETRACT_AND_CREATE, or a plain create
pub enum CreatorOp { Create, Retract, RetractAndCreate }   // WidgetCreatorOpType 0, 1, 2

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
the kind (`WIDGET_QUICK_USE_REQ_PARAM_ERROR`: location for gadget builder and bonfire, camera
info for cameras); `ConsumeOne` needs `check_cost` of one, except for an attach ability group or
capture widget, whose quick use pays nothing (official `WidgetAttachAbilityGroup::onQuickUse`;
a capture net is paid on the catch). A bag use (official `onWidgetDoBagReq`
and `doBag`) answers `FAIL` for a material with no widget row, then runs `check_usable`; only an
anchor point, a bonfire, a buff toy or a gadget creator is used from the bag, slot tags or not,
with the same checks minus the slot. Every other kind answers `FAIL` (official
`WidgetBase::onDoBagUse`). A gadget creator (official `WidgetGadgetCreator::onDoBagUse`,
`onQuickUse` and `doAction`) needs the creator param (`widget_creator_info` from the bag,
`creator_info` for a quick use), else `FAIL`: op 0 creates at the param's location, op 2
(`RETRACT_AND_CREATE`) does too after retracting the player's oldest gadget of the row's
`gadgetId`, both behind the group cooldown; op 1 (`RETRACT`) retracts the param's entity (0 is
`FAIL`) and checks and starts no cooldown. The row is never consumed. 7.2's teapot 220026 is a
gadget creator through its `$type` `DIKGGOAFEFN` (018's name map, read through an alias in
`kind.rs` meanwhile). An anchor point follows official `checkUseAnchorPoint` and
`useAnchorPoint` instead: outside the player's own big world (`UseContext::in_own_world`, official
`isInMyPlayerWorld`, never a home) it is `NOT_IN_SELF_SCENE`; no param and no group cooldown; the
first anchor row's invalid scenes, count of unexpired anchors (`WIDGET_ANCHOR_POINT_FULL`) and
own `coolDown` decide; it is placed at the current avatar's position and rotation from
`UseContext`, never at the request's location. The seam adds the world-side checks (below)
before calling `apply_use`. `apply_use` pays, starts the group as a success, keeps the kind's
state (expired anchors dropped, then the anchor placed and its id written into the
`SpawnGadget` effect; bonfire time) and returns the effect for the seam to execute; an anchor
point starts no group cooldown. A detection
that finds nothing calls `on_detect_failed`, which restarts the group as `Fail`. `apply_use` starts
no group for `RetractGadget`, nor for a client detector (official
`WidgetClientDetector::onQuickUse` pays and leaves the group to the script's
`SetClientDetectorCoolDownResult`), unless the 7.2 client sent its own detection: a quick use
carrying `client_detector_info` reads as `UseParam::ClientDetection`, whose config list being
non-empty is the `DetectNearby` effect's `found`; `apply_use` starts the group with that outcome
and the seam answers `client_detector_result` (client recovery, 11-26 entry; kept by the human,
11-28-2026, FEA-197's miss check shows whether a miss sends the list). A one-off gather point
detector never reaches `apply_use`: the
seam searches, then `detect::apply_gather_search` settles the use as official
`WidgetOneoffGatherPointDetector::onQuickUse` (below). A scan camera's quick use answers `FAIL`
(official `WidgetScanCamera` has no `onQuickUse` of its own). An attach ability group or capture widget's quick use toggles its
second group (`attach_group.rs`); a feather or attach ability trigger only starts its group.
A client collector's quick use spends one of its points after the stock and group checks (none left
is `WIDGET_CLIENT_COLLECTOR_NEED_POINTS`), pays, starts the group and answers
`client_collector_data` with the points left; no notify goes, as official. Kinds whose use is not
built yet (background, fireworks launcher) answer
`FAIL`, and so do an ability group generator and a weather wizard, whose quick use official
refuses.

`WidgetUpdateExtraCDReq` (official `doUpdateExtraCDGroup`, `attach_group.rs`) echoes the
material, type and group. The material must be the quick-use widget
(`WIDGET_NOT_SET_QUICK_USE`, else `FAIL`), have a widget row and pass the use checks; the kind
must be an attach ability group or capture widget, the type `E_SKILL_SHARED` and the group the
row's `sharedCdGroup`, else `FAIL`. A group still cooling down answers its retcode and the group's
`cool_data`; otherwise the group starts as a success, and a capture widget gets its skill flag
and the `cool_data`, while any other kind answers `FAIL` with the group started, as official.

The quick-use widget's toggled group comes off (official
`PlayerWidgetComp::takeoffUseAttachAbilityGroupWidget`, `attach_group::take_off`: an attached second
group goes, and `WidgetUseAttachAbilityGroupChangeNotify` with `is_attach` false goes whether or not
it was on) when the avatar enters a vehicle (official `onEnterVehicleEvent`, world-gadget's
`VehicleEntered`) and after every scene entry (official `onPostEnterSceneEvent`, world-scene's
`TransferFinished`). An avatar change does the same unless the row keeps the group or waits for its
trigger. Losing items (official `onLoseItemEvent`, player-core's `ItemsLost`) touches only the
quick-use attach ability group or capture widget, and only when its own material was lost: a row
with `isUpdateCDAfterAbilityTrigger` starts its group as a success and takes the group off; a
consumed row with none left then runs official `WidgetAttachAbilityGroup::onDetachAvatar`, which
adds the row's `abilityGroupName` (none filter), and sends `WidgetSlotChangeNotify` detaching the
attach-avatar slot with material 0, while the quick-use slot keeps the widget, all as official.

### Capture (`capture.rs`, `src/open-shen-game/src/seam/widget/capture.rs`)

```rust
pub fn check_capture(world: &World, player: Entity, material: ItemId) -> Result<WidgetConfig, Retcode>;
pub fn is_armed(world: &World, player: Entity, material: ItemId) -> bool;
pub fn disarm(world: &mut World, player: Entity, material: ItemId);
pub fn can_capture(data: &ResourcePack, material: ItemId, monster: MonsterId) -> bool;
pub struct CaptureLoot { pub drops: Vec<DropId>, pub trifles: Vec<ItemId> }
pub fn loot(data: &ResourcePack, material: ItemId, monster: MonsterId) -> Result<CaptureLoot, Retcode>;
```

`WidgetCaptureAnimalReq` (7.2 29287, Rsp 24436) is the seam's, in official
`PlayerWidgetComp::doCapture` then `WidgetCaptureAnimal::onDoCapture` order: no quick-use widget
`WIDGET_NOT_SET_QUICK_USE`; another material `FAIL`; then the Rsp names the material; no widget row
`FAIL`; `check_usable`; a widget that toggles no group, or one that is no capture widget (official
`WidgetBase::onDoCapture`), `FAIL` (`check_capture`). No scene is `AVATAR_NOT_ON_SCENE`; then the
Rsp echoes `pos`; a skill no shared cooldown armed (`is_armed`, official `skill_flag_`) is
`ITEM_IN_COOLDOWN`. From here every answer disarms the skill except these two, which keep it: no
current avatar `FAIL`, and the target farther from the avatar than the default check distance
(`CONST_VALUE_DISTANCE_CHECK`, world-gadget's `InteractDistance::reject_m`) `DISTANCE_LONG`. Entity
0 or none in the scene is `WIDGET_CAPTURE_ANIMAL_NOT_EXIST`; not a monster, or a monster
`can_capture` refuses (official `checkMonsterCanCapture`: every non-zero `captureTagArray` tag among
the monster's capture tags, and at least one), `WIDGET_CAPTURE_ANIMAL_CAN_NOT_CAPTURE`; a consumed
row without one in stock `ITEM_COUNT_NOT_ENOUGH`; a monster with no `CaptureExcelConfigData` row
`NOT_FOUND_CONFIG` (`loot`, official `checkAndGetDropResult`: per widget tag, the monster row's
entry for that tag gives a `dropID` and an `itemID`). The drops are rolled at the player's level
from the drop overlay (`079_SERVER_DATA.md#drop-trees`); loot the bag can't take is
`WIDGET_CAPTURE_ANIMAL_DROP_BAG_LIMIT`, and a drop that fails to roll yields nothing. Then the row's
material is paid (`USE_WIDGET_CAPTURE_ANIMAL`), the drops go to the bag (`CAPTURE_ANIMAL_SUCC`,
official `addItemBatch`), each trifle item lies at the monster as an owner-only trifle (official
`tryCreateTrifleGadget`; one with no material row, or a fake absorbate, ends the list), quest's
`QuestTrigger::CaptureSucc` is raised (official `CaptureSuccEvent`), `EVENT_ANY_MONSTER_CAPTURE`
goes to the monster's group, the Rsp names the entity, the monster leaves with vision
`CAPTURE_DISAPPEAR` (param the uid) and `EVENT_ANY_MONSTER_CAPTURE_AND_DISAPPEAR` follows. Both
group events carry the entity as source, `param1` the material, `param2` the monster id and `param4`
its monster type (official skips `param3`). Each tag's `CaptureTagsExcelConfigData` row gives its
drop and its trifle their item limit type, and a tag without one yields nothing, as official (055). `CaptureSuccEvent`'s codex observer (official `onCaptureSuccEvent`) is the seam's
`record_catch` after the quest trigger, for a widget whose row sets `isEnterCodex` (017's
`is_enter_codex`, `WidgetConfig::enters_codex`): 067 unlocks the animal's entry. Its per-monster
count observer is not built (067's open question 4). 061's `CAPTURE_ANIMAL` watchers then step
on player-watcher's `AnimalCaptured`, carrying the material, the monster, the monster row's
`describeId` (none without a row) and `match_tags` (the widget's tags the monster also has),
read on the layout the human ruled under Open questions.

Linnea's own net (7.2, FEA-385): her aimed shot at an animal runs the post-3.4 ability action
`CaptureAnimalByAvatar` (045), whose unnamed `IICNFAPHEGO` list holds the capture tags (1001 to
1003, the key her target predicate also lists). World-ability emits `AvatarCaptureRequested` for
an invoke on the sender's avatar or anything it owns, aimed at a target, and the seam
(`seam/widget/avatar_capture.rs`) settles it as a net would, with the action's tags in place of a
widget's. `avatar_net::NetParam` reads `CONST_VALUE_AVATAR_LINNEA_SKILL_CAPTURE_PARAM`: slot 0 the
one avatar that may catch (10000130), slot 1 the catches a week (5), slot 4 the quest animals of
76189 to 76191, which cost no net (agent pick, so those quests always finish); slots 2 (200003)
and 3 (1004270000, a reminder row) are not read. `AvatarNets::check` refuses, in order, a target
not in the sender's `PlayerView`, one that is no monster, another avatar and a spent week (reset
at Monday's reset, assumed: 079#avatar-net-reset-and-refusal), all before any drop is rolled. Then
`can_capture_with` and `loot_with` (the tag-list cores of `can_capture` and `loot`), bag room,
`avatar_net::spend` (the week's count saved in `WidgetCompBin`), the drops, the trifles, quest's
`AvatarCaptureAnimal` (059's `AVATAR_CAPTURE_ANIMAL`, which now needs this plugin) and the net's
group events, `AnyMonsterCapture`, the `CAPTURE_DISAPPEAR` despawn and
`AnyMonsterCaptureAndDisappear`, with param1 0 (no material), so group scripts listening for a
capture (133303025, 133303032, 133303033, 133008034) move on. No pay, no `CaptureSucc`, codex
entry or `AnimalCaptured` watcher step: the Fandom wiki says such a catch counts toward no Zoo
Tycoon achievement. A refused shot does nothing; the 7.2 `AvatarLinneaSkillCaptureNotify`
(retcode and the week's count) has no v72 message yet, so the client is told nothing beyond the
disappear. 7.2's second `CaptureAnimalByAvatar` site aims at the gadgets 73045051 and 73045146;
the seam ignores any target that is no monster, so that branch does nothing. The GM
`widget catch <monster_id>` (034) settles the same request from the current avatar at the nearest
such monster in view and answers with the refusal, if any.

### Per-kind state (`state.rs`, `anchor.rs`, `report.rs`)

```rust
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct WidgetState {
    pub anchors: Vec<AnchorPoint>,
    pub last_anchor_use: Option<UnixMillis>,
    pub last_bonfire_use: Option<UnixMillis>,
    pub lunch_box: BTreeMap<u32, ItemId>,
    pub detectors: BTreeMap<ItemId, DetectorHint>,     // one-off gather point detectors
    pub sky_crystal: Option<DetectorHint>,             // light stone
    pub collectors: BTreeMap<ItemId, u32>,             // client collector points
    pub backgrounds: BTreeSet<ItemId>,
    pub shield: u32,
    pub next_widget_id: u32,
}
pub struct AnchorPoint { pub id: u32, pub scene: SceneId, pub pos: Vec3, pub rot: Vec3,
                         pub end: UnixMillis }
pub struct DetectorHint { pub centre: Vec3, pub group: u32, pub config: u32 }
```

- Anchor points: placing one beyond the config count of unexpired ones fails
  `WIDGET_ANCHOR_POINT_FULL`; expired ones are dropped at login, before each placing and on each
  `AnchorPointOpReq`; op "use" (teleport) with an unknown id is
  `WIDGET_ANCHOR_POINT_NOT_FOUND` and otherwise becomes `WidgetEffect::Transfer`; op "remove"
  deletes and sends `AnchorPointDataNotify`.
- Anchor expiry timer (official `refreshAllWidgets` and `refreshAnchorPoints`): one wall timer
  per player at the earliest end of a live anchor (`anchor::next_expiry`), re-armed by
  `anchor::arm_expiry` from the `Spawned` hook (timers are runtime, as forge's), after each placing
  and after each `AnchorPointOpReq`. When it fires, the expired anchors go, `AnchorPointDataNotify`
  is sent if any went, `AnchorPointsExpired { uid }` is emitted for the seam to take their
  gadgets (vision `MISS`), and the next end is armed. Official arms only an end due within a day
  and leaves the rest to its daily refresh, which this crate lacks; here the timer waits for the
  end however far (agent).
- The anchor gadget is respawned by the seam on `TransferFinished` in the player's own world
  (official `onPostEnterSceneEvent`, `tryCreateAnchorPointGadgetAndEnterScene`): each anchor of
  the entered scene with no gadget standing gets the first anchor row's gadget at its place.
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
  collected point (official `onOneoffGatherCollected`) and sends it back with `is_hint_valid`
  false, centre, group and config kept (official `fillClientData` of a cleared widget). The one-off gather point detector's own
  use answers in its Rsp instead (`detect.rs`, below); `on_gather_hint` stays for the sky crystal.
- `WidgetReportReq`: a material with no widget row or kind is `INVALID_WIDGET_MATERIAL_ID`
  (official `findBaseWidget`, whose widget outlives the last item); otherwise only the material's
  own kind reads the request (official `onClientReport` of that widget), and a flag meant for
  another kind is ignored: retcode 0, except a collector's report without `is_client_collect`,
  which official answers `FAIL` (-1). A collector's `is_client_collect` needs the
  collector in the quick-use slot (`WIDGET_NOT_SET_QUICK_USE`), then owned
  (`INVALID_WIDGET_MATERIAL_ID`), and adds `rechargePoints` up to `maxPoints`
  (`ClientCollectorDataNotify`); a one-off gather point detector's `is_clear_hint` and a light
  stone's `is_clear_sky_crystal_hint` clear its hint (`WIDGET_DETECTOR_NO_HINT_TO_CLEAR` or
  `WIDGET_SKY_CRYSTAL_NO_HINT_TO_CLEAR` when none; the cleared detector hint goes out invalid);
  the weather wizard's `weather_wizard_shield_value` sets the shield whatever bools ride along,
  `FAIL` past the row's `shieldMax`.

### One-off gather point detectors (`detect.rs`)

```rust
pub enum GatherFound {
    NotOwnWorld, NoAvatar, AllCollected,
    Nearby,                    // a point still to gather lies within `nearbyRadius`
    Found(DetectorHint),       // the nearest point beyond it, centre already scattered
    NotFound,
}
pub struct GatherAnswer { pub result: Result<(), Retcode>,
                          pub data: Option<OneoffGatherPointDetectorData> }
pub fn apply_gather_search(world: &mut World, player: Entity, plan: WidgetUsePlan,
    found: GatherFound) -> GatherAnswer;
```

Official `WidgetOneoffGatherPointDetector::onQuickUse` after the group cooldown, in its order:
outside the own world the data says only the material and no hint, `SUCC`; a hint still valid is
`PREV_DETECTED_GATHER_NOT_FOUND` with that hint's data; no current avatar `AVATAR_NOT_ON_SCENE`
with no data; every point got is `SUCC` with `is_all_collected`; a point within the nearby radius
`WIDGET_ALREADY_WITHIN_NEARBY_RADIUS` with no data; a find stores the hint, clears every other
detector's hint in the row's `hintGroup` (official `procHintGroup`, one
`OneoffGatherPointDetectorDataNotify` when any went, the taken ones invalid), pays and answers its data; nothing found is
`SUCC` with no hint. Only a find pays and starts the group as `Success`; every other answer starts
it as `Fail`. The data is official `fillClientData`: material, hint flag, centre, group, config
and the row's `hintRadius`. A quick use sends no notify of its own besides the hint group's, as
official. After every scene entry (official `PlayerWidgetComp::onPostEnterSceneEvent`,
`notifyAllOneoffGatherPointDetectorData`, world-scene's `TransferFinished`) the seam sends
`OneoffGatherPointDetectorDataNotify` with every held hint (`report::notify_detectors`, which
also lists any hint just cleared with `is_hint_valid` false; official lists every detector widget
it holds, and the 7.2 client keeps a circle that a list leaves out), before
the quick-use group's take-off. The 7.2 client reports `is_clear_hint` itself only when the
hinted point's own gadget map mark is added, as that gadget loads near the player; a scene change
alone sends nothing (11-29 L28-4 entry). The 7.2 data has three fields with no base or v72 mapping
(Open questions); until they are recovered they stay unset.

### The light stone (`light_stone.rs`, `src/open-shen-game/src/seam/widget/light_stone.rs`)

Official `WidgetLightStone` (FEA-204). Its level is its gadget chain's (`gadgetChainId` 100003,
player-core `chain_level`, 0 without a record). 017's `WidgetRow` reads `levelCdGroupIdArray`,
`levelEnergyLimitArray`, `quickUseOpenLevel`, `skyCrystalDetectorOpenLevel` and
`quickUseCostEnergy` (absent from every 7.2 row: official's default 1); `energyType` is absent too
and official's default is the light stone energy (var 2600), the only value read.

```rust
pub fn level(world: &World, player: Entity, config: &WidgetConfig) -> u32;
pub fn cd_group(config: &WidgetConfig, level: u32) -> CdGroupId;     // getQuickUseCdGroupId
pub fn energy_limit(config: &WidgetConfig, level: u32) -> u32;       // getLightStoneEnergyLimit
pub fn slotted_energy_limit(world: &World, player: Entity) -> Option<f32>;
pub fn slotted_level(world: &World, player: Entity) -> u32;          // 0 off the action panel
pub fn group_effect(config: &WidgetConfig, slotted: bool, play_enabled: bool)
    -> Option<WidgetEffect>;                                          // checkAndRefresh...Group
pub fn slotted_group_effect(world: &World, player: Entity, play_enabled: bool)
    -> Option<WidgetEffect>;
pub struct LightStoneSlotChanged { pub uid: Uid, pub material: ItemId, pub slotted: bool } // event
pub fn check_charge(config: &WidgetConfig, level: u32, in_own_world: bool, energy: f32)
    -> Result<f32, Retcode>;                                          // the energy left
pub enum SkyCrystalFound { HintStanding, AllCollected, NoAvatar, Found(DetectorHint), NotFound }
pub fn settle_search(world: &mut World, player: Entity, found: SkyCrystalFound)
    -> SkyCrystalDetectorQuickUseResult;
```

- Cooldown: `check_use` reads the light stone's group at its level, the last one past the array
  and 0 for none (official `getQuickUseCdGroupId`), and `apply_use` starts that group as success.
- Energy: 069's `regional_play` takes the light stone energy's lock and range from a
  `LightStoneLimit(fn(&World, Entity) -> Option<f32>)` resource the seam inserts over
  `slotted_energy_limit`: `None` (the light stone off the action panel) keeps `set_var` refused
  (official `isVarCanBeModified`), else the level's `levelEnergyLimitArray` entry, 0 past it, is
  the maximum (`getMaxVarValue`). Without the resource the var stays locked, as before.
- Quick use (the seam, behind `feature-exploration`), official `onQuickUse` order: level below
  `quickUseOpenLevel` `WIDGET_LIGHT_STONE_LEVEL_NOT_ENOUGH`; outside the own world
  `MP_NOT_IN_MY_WORLD`; the energy (truncated, as official) below the cost
  `WIDGET_LIGHT_STONE_ENERGY_NOT_ENOUGH`; a level past `levelCdGroupIdArray` `NOT_FOUND_CONFIG`;
  then the energy is set to what is left, the group starts as success and, from
  `skyCrystalDetectorOpenLevel`, the sky crystal search fills the Rsp's
  `sky_crystal_detector_quick_use_result` with its own retcode. The use answers `SUCC` whatever
  the search found. Without `feature-exploration` the light stone keeps the plain use.
- Search (official `doSkyCrystalDetector`): a held hint whose point is not got answers
  `WIDGET_SKY_CRYSTAL_HINT_ALREADY_EXIST`, checked before the scene scripts are read; a got one
  is dropped silently and the search goes on; every `gatherPointType` point of the main world got
  is `WIDGET_SKY_CRYSTAL_ALL_COLLECTED`; no current avatar `CAN_NOT_FIND_AVATAR`; then the points
  of the grid cells within `gridSearchRange` whose 3D distance is below `nearbyRadius`, at any
  height (official's `nearbyRadius` band on z, keyed by `fillOneoffGatherPointTypeToMesh`, adds
  nothing past that distance), not got, give the nearest; none is
  `WIDGET_SKY_CRYSTAL_NOT_FOUND`. A find is stored as the hint, its centre moved by
  `hintRadius * rand(0, 0.5)` at a random angle on x and y (official moves the height, not z),
  and its data answered; no notify, as official.
- What raises the energy: 045's `AddRegionalPlayVarValue` and `SetRegionalPlayVarValue` and
  069's item use `ITEM_USE_ADD_REGIONAL_PLAY_VAR` (the energy item 101713, used on gain), all
  through 069's `add_var` and `set_var`, so `LightStoneLimit` locks and caps them.
- The ability group (`abilityGroupName`, `Light_Stone_Play_TeamBuff_Widget` on the team as
  `isTeam`), official `checkAndRefreshLightStoneAbilityGroup`: `group_effect` attaches it while
  the stone is on the action panel and the light stone play is enabled, else detaches it (a
  detach of a group not held changes nothing). `set_slot_req` emits `LightStoneSlotChanged` when
  the stone enters or leaves quick use (official `onSetActionPanel`, `onClearActionPanel`); the
  seam then runs 069's `light_stone_slot_changed` (on a slot, the team's `energySGV` and
  `levelSGV` when the light stone is the last held play, official
  `checkUpdateRelatedTeamEntitySgv`) and requests the group effect with its answer as the play's
  state. The light stone play's start and end (069's status hook, official `onEnabled` and
  `onDisabled`) request `slotted_group_effect`. As official `onLogin`, a stone slotted at spawn
  gets its group whatever the play (`slot::on_spawned`). The seam inserts 069's `LightStoneLevel`
  over `slotted_level`.
- Tests: feature-widget `light_stone_level_groups_fall_back_to_the_last`,
  `a_light_stone_quick_use_takes_its_level_group`,
  `the_energy_limit_and_level_read_only_while_the_light_stone_is_slotted`,
  `the_light_stone_group_is_on_only_while_slotted_with_its_play_enabled`,
  `a_slotted_light_stone_gets_its_group_back_when_the_player_spawns` (`slot.rs`),
  `the_light_stone_entering_or_leaving_quick_use_tells_the_seam` (`slot.rs`),
  `a_light_stone_charge_is_refused_in_a_fixed_check_order`,
  `a_charge_leaves_the_truncated_energy_less_the_cost`,
  `a_find_stores_the_hint_and_answers_its_data`,
  `a_standing_hint_answers_hint_already_exist_and_keeps_it`,
  `a_miss_drops_a_got_hint_and_answers_not_found`; feature-exploration
  `the_light_stone_energy_is_locked_until_the_widget_is_slotted`,
  `the_light_stone_energy_is_clamped_to_the_slotted_limit`; resources
  `a_widget_row_reads_its_light_stone_fields`; game
  `a_sky_crystal_is_found_at_any_height_within_the_nearby_radius`,
  `the_sky_crystal_hint_moves_on_x_and_height`,
  `below_the_search_level_a_quick_use_only_spends_and_starts_its_group`,
  `a_search_that_finds_nothing_still_answers_the_quick_use`.
  The quick use in the client is an in-game check (FEA-204).

### The crystal toy (`toy_crystal.rs`, `src/open-shen-game/src/seam/widget/toy_crystal.rs`)

Official `WidgetToyCrystal` (FEA-322), the Michiae Matsuri crystal 220049. 017's `WidgetRow`
reads `energyCost` (6 in 7.2) and `meterType` (`MichiaeMatsuriCrystalEnergy`, var 2501), the
config keeps them as `energy_cost` and `meter` (`None` for a name with no var).

```rust
pub fn check_energy(cost: f32, energy: f32) -> Result<f32, Retcode>; // the energy left
```

- Slot: official `WidgetToyCrystal` extends the attach ability trigger and overrides only `init`
  and `onQuickUse`, so its ability group (`DynamicAbility_MichiaeMatsuri_Crystal`, `isTeam`)
  rides the quick-use slot in any scene, as the trigger's does (`slot::ability_effect`).

- Quick use (the seam, behind `feature-exploration`), official `quickUseWidgetNew` then
  `onQuickUse`: the slot, the active check and the group cooldown come first (`check_quick_use`);
  then official `strictSubVarValue`: no meter, a cost not above 0 or a meter below the cost answers
  `WIDGET_TOY_CRYSTAL_ENERGY_NOT_ENOUGH` (1598 in 7.2, whose own toast has no text) and starts no
  group; else 069's `set_var` writes what is left, which sends `RegionalPlayInfoNotify` and the
  play's crystal energy SGV, and the group starts as success. A `set_var` refusal (no held play
  owns the meter) is 1598 too, as official's `setVarValue` failure is.
- Without `feature-exploration` the crystal keeps the plain use, its group only.
- Tests: feature-widget `a_crystal_toy_spends_its_cost_from_the_meter`,
  `a_crystal_toy_short_of_energy_or_free_is_refused`,
  `a_crystal_toy_carries_its_ability_group_in_quick_use`; resources
  `a_widget_row_reads_its_crystal_toy_fields`; game
  `a_crystal_quick_use_spends_its_energy_and_starts_its_group`,
  `a_crystal_quick_use_short_of_energy_is_refused_before_its_group_starts`. The quick use in the
  client is an in-game check (FEA-322).

### Quick hit tree (`hit_tree.rs`, `src/open-shen-game/src/seam/widget/hit_tree.rs`)

The Boon of the Elder Tree (220059, the hit tree `$type`) extends the attach ability trigger in
official 3.4, so its ability group rides the quick-use slot like the trigger's. Its quick use
(official `WidgetQuickHitTree::onQuickUse`) starts its group when it has one and arms
`WidgetState::hit_tree_armed` (official `last_use_toy_hit_tree_flag_`, unsaved). The ability then
sends `WidgetQuickHitTreeReq` with the trees around the avatar.

```rust
pub struct HitTreeReach { pub radius: f32, pub tolerance: f32, pub limit: u32 }
pub fn check_armed(world: &World, player: Entity) -> Result<HitTreeReach, Retcode>;
pub fn disarm(world: &mut World, player: Entity);
pub fn pick_trees(reach: &HitTreeReach, avatar: Vec3, trees: &[(Vec3, u32)])
    -> BTreeMap<u32, Vec<Vec3>>;
// player-core scene_progress/trees.rs
pub struct QuickHitLimits { pub capacity: usize, pub drops_per_tree: u32 }
pub fn quick_hit(trees: &mut HitTrees, limits: &QuickHitLimits, tree_type: u32,
    spots: &[Vec3], now: UnixMillis) -> u32;
```

Official `PlayerSceneComp::widgetQuickHitTree`, every refusal `FAIL`: the first hit tree row
(`findWidgetConfig<ConfigWidgetToyHitTree>`), its material in the quick-use slot, a positive
`hitRadius` and `hitNumLimit`, the armed flag (`check_armed`); a big world scene, no more trees
than `hitNumLimit`, a current avatar; then the flag is cleared. `pick_trees` keeps each tree of a
valid tree type within `hitRadius + hitRadiusTolerance` of the avatar, by tree type in id order,
farthest first (official `std::greater<HitTreeSortInfo>`); none left is
`QUICK_HIT_TREE_EMPTY_TREES`.

Official `getWidgetQuickHitTreeOutput`, per tree type: `CONST_VALUE_HIT_TREE_DROP_PARAM` slot 0
(trees remembered) and slot 2 (drops a tree gives), either missing or 0 `FAIL`. `quick_hit`
works on a copy of the hit tree memory 032's plain hits share: a remembered spot of another type
is skipped, a new spot is remembered (the least recently hit one forgotten when full), each tree
is stamped hit now and owes its remaining drops, then counts as spent. No drop cooldown or chance
applies. A type with drops owed checks the bag for every item its `TreeDropExcelConfigData` drop
can reach (official `checkFrontLooseGrantDropItems`); a full bag answers `ITEM_EXCEED_LIMIT` and
leaves that type's memory as it was. Otherwise the copy is kept, the drop time set, the drop
rolled once per owed drop straight into the bag (`HIT_TREE_DROP`), the tree type marked obtained
and 075's obtain wood watcher told. No type granting anything, with no other refusal, is
`QUICK_HIT_TREE_EMPTY_TREES`. The roll and the grant run under `ITEM_LIMIT_HIT_TREE_DROP` (1501),
as plain hits do, so 055's item output limits apply to both. Not built: the talent extra drop
(7.2's tree drop rows have no `talentExtraDropId`).

Tests: `quick_hit` (full drops for a new tree, the rest for a tree plain hits already dropped,
nothing for a spent one, another type's spot skipped, a full memory forgetting the least recently
hit tree), `check_armed` and `disarm` through a quick use, `pick_trees` (types, reach with the
tolerance, order), the slot carrying the ability group. In-game: FEA-322's checks.

The 7.2 `QuickUseWidgetReq.material_id` (1591) is not read: the 7.2 client fills it only on the
ability-driven quick use beside a client or new detector param, and official 3.4's request has
no material to match it to (Open questions).

### The miracle ring (`miracle_ring.rs`, `src/open-shen-game/src/seam/widget/miracle_ring.rs`)

Official `PlayerMiracleRingComp` and the gadget's `MiracleRingComp`. Official 3.4 has no widget
class for it: the client sends its own three requests, so the kind stays `Activity` for a quick
use.

```rust
pub struct MiracleRing {              // component; saved: last_take_reward_s, delivered
    pub last_take_reward_s: u32,
    pub delivered: BTreeMap<MiracleTag, u32>,
    pub placed: Option<PlacedRing>,   // unsaved, as official resets it at login
    pub last_use_s: u32,              // unsaved, official `last_use_time_`
}
pub struct RingRules { material, gadget, use_cd, combat_reach_m, reward_cd_s, deliver_value,
                       drop_count, random_drop_prob, add_pack }
pub fn check_use(..) / check_place(..) / check_retract(..) / check_deliver(..)
pub fn value_delivery(pack, rules, weapons: &[Result<ItemId, Retcode>], items) -> Result<Delivery, Retcode>
pub fn roll_drop(pack, rules, delivered, &mut WorldRng) -> Option<DropId>
pub fn check_food_equip(pack, item, kind: ItemType, locked) -> Result<ItemId, Retcode>
pub fn split_reward(pack, items, add_pack, room: impl Fn(ItemId) -> u32) -> Result<Reward, Retcode>
```

- Data: the widget row of class `ConfigWidgetToyMiracleRing` (material, `createGadgetId`,
  `cdGroup`, `combatDestroyDistance`), the `CONST_VALUE_MIRACLE_RING_*` rows, 017's
  `MiracleRingExcelConfigData` (value and tags by item) and `MiracleRingDropExcelConfigData`
  (a tag's drop, slot 0), all in the 7.2 pack.
- `UseMiracleRingReq`: `check_use` (open state 1407, row, avatar, scene, no dungeon, the ring's
  own last use plus its group's success time `ITEM_IN_COOLDOWN`, the reward cooldown
  `MIRACLE_RING_CD`), then op 1 places (`check_place`: a placed ring, the avatar, 20 m, a fighting
  avatar within `combatDestroyDistance` `WIDGET_IN_COMBAT`; spawned at state 201 when tags wait)
  and op 2 retracts silently; both stamp the last use and send the material's
  `WidgetCoolDownNotify` (`normal_cool_down_data_list`, never the group's).
- `MiracleRingDeliverItemReq`: the gadget (`ENTITY_NOT_EXIST`), `check_deliver`, the guids in
  `check_food_equip` (twice, unowned or not a weapon or reliquary `FAIL`, locked
  `EQUIP_IS_LOCKED`, a weapon with an `enhanceRule` `FAIL`; a reliquary fails at its value
  lookup), `value_delivery` (an item
  without a real tag `FAIL`, a zero count `FAIL`, under the deliver value 9201, at or past it plus
  the largest value 9205), the stock checks, then the pay, the tags (only those with a drop), the
  data notify and state 201.
- The ring's death (`GadgetDieHooks`): open state, own ring, delivered tags (9204), then
  `drop_count` rolls of `roll_drop` and 054's `roll_drop` under `ITEM_LIMIT_MIRACLE_RING_REWARD`;
  `split_reward` with 055's `room_for` (an item other than a weapon, reliquary, virtual item or
  material fails the whole reward; the add pack list's materials always enter the bag), the rest
  dropped as trifles at the ring; the reward time and empty tags. Always
  `MiracleRingDropResultNotify` and the data notify.
- The ring goes with `MiracleRingDestroyNotify` on its owner's avatar entering combat, the owner
  losing sight of it (official `onExitPlayerView`, 040's `ViewHooks::exited`), the owner leaving
  its scene (also when the scene took the gadget first), and the 60 s leash check past 100 m. A
  ring that dies while not the one placed leaves the placed ring alone.
- `MiracleRingTakeRewardReq`: plain success, as official.
- Watchers: `PLACE_MIRACLE_RING`, `MIRACLE_RING_DELIVER_ITEM`, `MIRACLE_RING_TAKE_REWARD`, one
  each, through 061's leaf entries.
- Tests: every pure check, the value and tag count, the roll and split, the notify and the save
  round trip; the seam's spawn, death and destroy are in-game checks (FEA-372).

### The game seam (`src/open-shen-game/src/seam/widget.rs`)

Registered with feature-widget and world-gadget. Handlers (each answers its Rsp with the retcode):

- `QuickUseWidgetReq` (official `onQuickUseWidgetReq`, `quickUseWidgetNew`): a location, or a
  creator's location, with a non-finite pos or rot is `FLOAT_ERROR`; the Rsp carries the
  quick-use material once one is slotted; `check_quick_use`, the world checks, `apply_use`, then
  the effect.
- `WidgetDoBagReq` (official `onWidgetDoBagReq`, `doBag`): the same float check, `check_bag_use`,
  the world checks, `apply_use`, then the effect. The Rsp's `material_id` stays 0, as official.
- `UseWidgetCreateGadgetReq`: official 3.4 has no handler; answered as a bag use of op 0 at the
  request's pos and rot (agent). `UseWidgetRetractGadgetReq` has no command id in any version, so
  it is not registered.
- `AnchorPointOpReq` (official `onAnchorPointOpReq`): op 1 teleports, op 2 removes, anything else
  `FAIL`; the Rsp echoes op and id. A remove outside the player's own big world is
  `NOT_IN_SELF_SCENE` (official `removeAnchorPoint`); a teleport reads the world owner's anchors,
  or the player's own in a home (official `transferToAnchorPoint`). An anchor gone from the list,
  removed or expired, takes its gadget with vision `MISS` (official `refreshAnchorPoints`). 7.2
  maps the request to 27029 (009).
- `ApplyWidgetEffect` intent: the effect for the uid's player, refusals logged at `debug!`.

World checks before `apply_use` (pure functions, tested):

- `CreateGadget` (official `WidgetGadgetMgr::onCreate`, `checkBeforeUse`, `checkGadgetCreate`):
  a dungeon is `NOT_IN_WORLD_SCENE`; the world gadget row (`gadgetConfigMap`, 017's
  `WidgetGadgetRow`) missing is `NOT_FOUND_CONFIG`; the player's count of the gadget at
  `maxCountByPlayer` is `GADGET_BUILDER_EXCEED_MAX_COUNT`; no current avatar `CAN_NOT_FIND_AVATAR`;
  the location farther than `distanceDestroyDistance` from it `DISTANCE_LONG`; with
  `isCombatDestroy`, any player of the scene within `combatDestroyDistance` of it in combat
  `WIDGET_IN_COMBAT`. A refusal of these last four restarts the group as `Fail` (official
  `updateWidgetGroupCoolDown(.., false)`). `RETRACT_AND_CREATE` retracts first, as official, so
  its own old gadget never counts.
- `SpawnGadget` (official `WidgetGadgetBuilder::onQuickUse`, `checkGadgetBuilderCount`): no
  current avatar is `AVATAR_NOT_ON_SCENE`, then a home scene `CANT_USE_WIDGET_IN_HOME_SCENE`; a
  gadget builder adds the location farther than the default check distance (const
  `CONST_VALUE_DISTANCE_CHECK`, world-gadget's `InteractDistance::reject_m`) from the avatar,
  `NaN` included, `DISTANCE_LONG`, and the scene's live gadgets of its id at `max_in_scene` or the
  player's at `max_by_player` `GADGET_BUILDER_EXCEED_MAX_COUNT`. Nothing is retracted to make
  room; gadgets past their lasting time go (vision `MISS`) before the count, as well as on their
  own timer (below). These checks run after the player
  side's cooldown and stock checks, where official runs them first.
- `RetractGadget`: only a gadget the player's creator made (official `onRetract` knows no
  other), else `FAIL`. `AddAvatarBuff`: a current avatar, else `FAIL`. A buff toy whose buff has
  no row, or a type neither avatar nor team, is refused by the plan (`FAIL`), so nothing is paid
  and no group starts, as official `doBag` answers before `updateWidgetGroupCoolDown`.
- The creator's distance check refuses a `NaN` place too (official `Distance <= max`).
- `ScanEntity` (official `WidgetCamera::onQuickUse`): the player's scene, else `FAIL`; the
  target entity in it, else `ENTITY_NOT_EXIST`; the scan row for the widget's `cameraID` and the
  target's config id (avatar, monster or gadget id, else 0; 017's `camera_scans` from
  `WidgetCameraScanExcelConfigData`), else `WIDGET_CAMERA_SCAN_ID_ERROR`; the target's group,
  else `GROUP_NOT_EXIST`.
- `DetectTreasureSpots` (official `WidgetTreasureMapDetector::onQuickUse`): no scene
  `AVATAR_NOT_ON_SCENE`, outside the own world `NOT_IN_SELF_SCENE`, no current avatar
  `AVATAR_NOT_ON_SCENE`, then `ACTIVITY_CLOSE`, since no treasure map activity is built to be
  open. Nothing is paid and no group starts, as official.
- The treasure map detector's play team entity (official `WidgetTreasureMapDetector::onQuickUse`,
  `killTreasureDetectorEntity`, `onClearActionPanel`, `onLogout`), in the seam's
  `widget/treasure_detector.rs`: past the activity check every quick use kills that detector's
  entity; a find broadcasts the spots, then spawns a play team entity of the row's `gadgetId` for
  the player in their scene (`Scene::addPlayTeamEntity`, abilities from its gadget config), sends
  its `SyncScenePlayTeamEntityNotify` to the scene and arms a wall timer of the row's
  `gadgetDuration` seconds (017's `WidgetRow::gadget_duration_s`), and only then starts the
  cooldown group. A kill despawns the entity with a `DelScenePlayTeamEntityNotify` to its scene
  and cancels the timer; the timer's end, the detector leaving the quick-use slot
  (`WidgetSlotsChanged`) and the player leaving the world (official `onLogout`) kill it. Each
  detector material keeps its own entity, as official's fields are per widget.
  `Scene::notifyPlayTeamEntity` and `delPlayTeamEntity` live in world-scene's `team/entities.rs`,
  shared with 070's scene play battle. Tests on the coop test world: the entity lives until its
  timer, a second find replaces it, the slot clear and a leave kill it, another detector's stays.

`FindGatherPoint` runs inside the quick use, in `widget/detect.rs` (official
`searchNeareastAvailableOneoffGatherPoint`), and its answer goes to `detect::apply_gather_search`
and into the Rsp's `detector_data`: outside the own world (`UseContext::in_own_world`) it is
`NotOwnWorld`; no current avatar `NoAvatar`; when the player holds every point of the row's
`gatherPointType` (official `isGotAllOneoffGatherByPointType`: the dead one-offs of that type in
every scene against the count in the main world scene 3; no scene 3 is never all) it is
`AllCollected`; then the one-off points of that type in the Remote mesh cells within
`gridSearchRange` of the avatar's cell (045's `SceneGroups::oneoff_gathers`, official
`foreachOneoffGatherPointTypeNearPos`) that are not dead in their group (loaded `GroupRecords`, else
the block store's saved state) are measured on the plane: any closer than `nearbyRadius` is
`Nearby`, else the nearest is `Found` with its centre moved to a random spot within half the
`hintRadius` (official `sqrt(rand) * hintRadius / 2` at a random angle, height kept). The
world owner's hint on a point clears when the point is gathered (048's `Gathered`) or dies
(`GadgetDied`), official `addOneOffRecord` calling `onOneoffGatherCollected`.

Effects (`execute`): `CreateGadget` and `SpawnGadget` spawn the gadget in the player's scene,
interactable, tagged `WidgetGadget { owner, scene, pos, placed, end, source }` (`source` a creator,
an anchor id or a plain placement, as official keeps three lists); a creator's spawn sends
`WidgetGadgetDataNotify` with the player's creator entities of that gadget (official
`createGadgetAndEnterScene`). A retract (official `destroyGadgetAndLeaveScene`) despawns with
vision `MISS` (official sends `DIE`, on which the 7.3 client keeps a gadget no
`LifeStateChangeNotify` called dead) and, for a creator's gadget, sends `WidgetGadgetDestroyNotify` then
`WidgetGadgetDataNotify`. The buff toy's buff goes where its row's `serverBuffType` says (official
`PlayerAvatarComp::addServerBuff`): `AddAvatarBuff` to the current avatar (world-combat
`add_avatar_buff`), `AddTeamBuff` to the team (`add_team_buff`), both on the buff's own time;
`AttachAbility` and `DetachAbility` to world-ability's `attach_ability_groups` and
`detach_ability_groups` (`Team` or `Avatars`); `Transfer` to `begin_transfer` with reason
`AnchorPoint` (enter reason 60, official `transferToAnchorPoint`).
`DetectNearby` and `None` do nothing in the world; `FindSkyCrystal` is not built. A camera scan
raises `EVENT_USE_WIDGET_TOY_FOX_CAMERA` on the target's group at once (`raise_now`, official
`Group::handleEvent`; source entity the target, `param1` the camera, `param2` the scan id, `param3`
the target's config id, the uid) before `apply_use` starts the group. Order: a creator spawns
before `apply_use`, so its cooldown notify follows the gadget, as official; every other kind pays
and starts its group first, and an effect that fails after that is logged at `debug!` and the use
still answers `SUCC` (official `useAnchorPoint` ignores a failed gadget create). The player's
widget gadgets in a scene go (vision `MISS`, with a creator's notifies) when the player leaves it
(official `destroyGadgetByScene`).

Widget gadget lifetime, each rule a timer or hook on the gadget entity, so a despawned gadget
drops its own timer:

- Lasting time (official `refreshGadgetBuilders` on the `refreshAllWidgets` timer): a placed
  gadget with a lasting time goes at its end.
  Anchor gadgets follow their anchor point (above), not this timer.
- Distance (official `tryStartTimer`, every 5 s, and `destroyGadgetFarAway`): a creator's gadget
  whose `gadgetConfigMap` row has `isDistanceDestroy` goes (`MISS`, with the creator notifies) when
  the player's scene is another or the current avatar stands farther than
  `distanceDestroyDistance` from where it was placed; with no current avatar nothing goes.
- Combat (official `onEnterCombat` and `destroyGadgetCombatNearBy`): when a player's current
  avatar starts fighting (world-combat's `InCombat` added), each of their creator gadgets with
  `isCombatDestroy` in the same scene within `combatDestroyDistance` of the avatar goes. Official
  also removes the world owner's bonfires near the fighters (`removeNearbyBonfiresOnEnterCombat`)
  closer than the bonfire row's `combatDestroyDistance`, with `MISS`; here only the fighting
  avatar's position counts, as `InCombat` does not name the monster.
- Login: the seam sends `WidgetGadgetAllDataNotify` at `RANK_WIDGET`, after
  `AllWidgetDataNotify` (official `WidgetGadgetMgr::notifyAllData`): the player's creator gadgets
  grouped by gadget id.

The teapot gadget (70500025) opens the client's realm page through its `uiInteract`
(`UI/open_homeworld_page`), with no server interaction; the page sends `TryEnterHomeReq`
(075's `enter.rs`, 033's `home_entry.rs`), or `HomeChooseModuleReq` (075's `unlock.rs`) before a
realm is chosen.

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
`FireworksReformDataNotify` for it (official `onReformFireworks`): the fireworks is owned and has a
`FireworksExcelConfigData` row, the request names each of the row's params once (no other), a
reformable one inside `valueRange`, any other at `standardValue`. `LaunchFireworksReq` (official
`onLaunchFireworks`, player state only, so a crate handler) checks the scheme id is 1 to 3, at most
`CONST_VALUE_FIREWORKS_LAUNCH_PARAM` slot 0 fireworks, each owned with a fireworks row, and every
launch param type once inside its `FireworksLaunchExcelConfigData` `adjustRange`; it stores the
scheme, makes it `last_launch_scheme` and sends `FireworksLaunchDataNotify`. Every refusal is
`FAIL`. The `FireworksLauncher` widget kind spawns the gadgets.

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
  repeated uint32 capture_skill = 16;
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
- Consumed through the seam (world events, names assumed for 048): `WidgetTreasureSpots`, not
  built, into `on_treasure_spots`; 048's `Gathered` and `GadgetDied` into `on_gather_collected`
  for the world owner. The one-off gather point search answers inside the quick use, and a capture
  inside its request, so no `WidgetGatherHint` or `WidgetCaptureResult` event exists.
- Consumed through the seam: world-gadget's `VehicleEntered` (`attach_group::take_off`);
  world-scene's `AvatarSwitched` (`attach_group::on_avatar_changed`)
  and `TransferFinished` (`weather_wizard::refresh`, `report::notify_detectors` and
  `attach_group::take_off`, official `PostEnterSceneEvent`).
- Consumed directly: `PlayerPhase::Login` (settle the cooldowns, expire anchors);
  `PlayerPhase::Spawned` (expire
  anchors, arm the anchor expiry timer, re-add each slot's ability group); the burst at
  `RANK_WIDGET`; player-core's `GadgetChainLevelChanged` for the weather wizard and `ItemsLost`
  for the quick-use attach ability group (`attach_group::on_player_event`).
- Published event: `WidgetSlotsChanged { uid, slots }`. `AnchorPointsExpired { uid }` when the
  expiry timer drops anchors. Quest and watcher progress will go
  through `player_quest::trigger` and `player_watcher::report` from `apply_use` once 059 has
  `QuestTrigger::UseWidget`; no leaf event is published for them.

## Packets

In this crate (`on_request`): the side-local list above. In the game seam (`on_request`, after
both checks): `QuickUseWidgetReq`, `WidgetDoBagReq`, `UseWidgetCreateGadgetReq`,
`UseWidgetRetractGadgetReq`, `WidgetCaptureAnimalReq`, `AnchorPointOpReq`,
`WidgetQuickHitTreeReq`.

Order for a quick use: item notifies (consumed material), `WidgetCoolDownNotify`, the world
effect's notifies (gadget appear, `WidgetGadgetDataNotify` from 048), then `QuickUseWidgetRsp`
(carrying the detector or collector data when the effect answered in the same settle).

Login burst (031, rank `RANK_WIDGET` 4000): `AllWidgetDataNotify` alone carries anchors, lunch
box, slots, cooldown groups, collectors, backgrounds, weather wizard shield, sky crystal and the
quick slot list (official `notifyAllData`). 7.2 has no single anchor cooldown time: both
`AllWidgetDataNotify` (696) and `AnchorPointDataNotify` (13) carry
`anchor_point_material_next_usable_time_list` instead, which `anchor::usable_time_list` fills
with one pair keyed by the waypoint material, holding the next placing time in seconds; the 7.2
client looks each key up as a material and skips a miss. The quick slot list's second field
(`quick_list_extra`) rides `AllWidgetDataNotify` at 340 on 7.2. `FireworksReformDataNotify` and `FireworksLaunchDataNotify` go at their own rank,
`RANK_FIREWORKS` 6000 (official `PlayerFireworksComp`, the 60th component), in the official
fireworks `notifyAllData` order.
`WidgetGadgetAllDataNotify` follows `AllWidgetDataNotify` at the same rank, from the seam.

## Data

| Source | Use | 7.2 status |
|---|---|---|
| `BinOutput/WidgetNew/ConfigWidgetNew.json` | widget, cooldown group and gadget configs | present; `$type` obfuscated, names recovered from the 7.2 client into 018's name map |
| `BinOutput/Widget/ConfigWidget.json` | named kinds for 26 materials | present, older, cross-check of the recovered names |
| `WidgetExcelConfigData`, `WidgetGeneralExcelConfigData`, `WidgetUseableExcelConfigData`, `WidgetActiveExcelConfigData` | active regions, dungeon rules | most fields obfuscated; located through the 3.4 field names of the official widget configs in 018's name map, reported where that fails |
| `MaterialExcelConfigData` | `materialType == MATERIAL_WIDGET` | present (055) |
| `FireworksExcelConfigData`, `FireworksLaunchExcelConfigData` | reform params by material, launch param ranges | present: 18 fireworks (the 18 `MATERIAL_FIREWORKS` materials), 4 launch params spelled `INTEVAL` |
| `WidgetCameraScanExcelConfigData` | scan ids for cameras, by `cameraID` and `configID` (017's `WidgetTables::camera_scans`) | present; 7.2's second row names targets in a `gadgetIdList` 3.4 has no field for, so it keys config id 0 and the list is unread |

A material whose `$type` the client analysis could not resolve stays unusable and is listed in the
pack validation report.

## Tests

Unit tests:

- `kind.rs`: `kind_of_reads_the_recovered_type_name`,
  `an_obfuscated_type_falls_back_to_the_legacy_name`,
  `a_recovered_name_that_disagrees_with_the_old_config_has_no_kind`,
  `the_legacy_attach_avatar_is_the_ability_group_generator`,
  `the_adepti_abode_is_a_gadget_creator`, `the_7_2_teapot_type_is_a_gadget_creator`,
  `a_material_with_no_known_kind_has_no_kind`.
- `slot.rs`: `setting_quick_use_needs_an_owned_widget_with_a_config`,
  `an_activity_widget_still_takes_its_slot`,
  `a_second_attach_avatar_widget_replaces_the_first_and_its_other_slot`,
  `the_attach_avatar_slot_adds_and_removes_its_ability_group`,
  `a_feather_or_trigger_carries_its_ability_group_in_quick_use`,
  `detaching_clears_the_slot_and_an_empty_slot_detaches_silently`,
  `the_slot_list_names_both_slots_in_order`,
  `a_slotted_generator_gets_its_group_back_when_the_player_spawns`,
  `a_slotted_feather_gets_its_group_back_with_the_seelie_when_the_player_spawns`.
- `cooldown.rs`: `a_group_cooldown_blocks_every_widget_of_the_group`,
  `a_failed_detection_uses_the_fail_cooldown`, `a_group_without_a_config_row_is_not_found`,
  `force_ignore_cd_is_ignored_without_the_testing_node`,
  `force_ignore_cd_skips_the_cooldown_for_a_holder_of_the_testing_node`,
  `a_negated_testing_node_withholds_force_ignore_cd`,
  `a_use_stamped_on_a_clock_later_rewound_lasts_no_longer_than_its_group`,
  `settling_keeps_a_use_stamped_before_now`, `settling_a_player_keeps_the_clamped_uses`,
  `a_wall_stamped_use_of_a_game_time_group_restarts_at_the_game_time`,
  `a_relog_settles_a_game_time_group_on_the_player_time`,
  `clearing_drops_every_cooldown_and_sends_each_group_ready`.
- `cooldown.rs` (script reads): `a_detector_result_starts_the_detector_group_with_its_outcome`,
  `a_detector_result_for_a_widget_that_is_no_detector_is_not_found`.
- `capture.rs`: `the_match_tags_are_the_widget_tags_the_monster_also_has`,
  `a_widget_that_is_no_capture_widget_matches_nothing`,
  `only_a_monster_with_every_widget_tag_can_be_captured`,
  `the_loot_is_each_widget_tags_drop_and_trifle_item`,
  `a_capture_needs_the_slotted_usable_capture_widget`,
  `the_skill_flag_is_armed_per_widget_and_disarmed`.
- Game `seam/widget/capture.rs`: `a_monster_within_reach_is_the_prey`,
  `only_a_missing_avatar_or_a_long_reach_keeps_the_skill`.
- 059 `content/items.rs`:
  `a_capture_counts_for_a_listed_monster_or_widget_and_an_empty_list_takes_any`,
  `a_tag_list_needs_a_listed_tag_the_widget_and_monster_share`.
- `use_plan.rs`: `a_param_that_does_not_match_the_kind_is_refused`,
  `stock_is_checked_before_the_group_cooldown`,
  `apply_use_returns_the_spawn_effect_for_a_gadget_builder`,
  `an_activity_widget_answers_not_active`, `an_ability_group_generator_has_no_quick_use`,
  `a_feather_or_trigger_quick_use_starts_its_group_and_asks_for_nothing`,
  `a_widget_with_no_known_kind_is_an_invalid_material`, `force_ignore_cd_needs_the_testing_node`,
  `a_detector_asks_for_the_gather_point_and_a_miss_uses_the_fail_cooldown`,
  `a_bag_use_places_the_anchor_point_at_the_avatar_whatever_the_request_says`,
  `an_anchor_point_needs_no_location_and_skips_the_group_cooldown`,
  `an_expired_anchor_point_makes_room_for_the_next`,
  `only_an_anchor_point_bonfire_buff_or_creator_widget_is_used_from_the_bag`,
  `a_bag_use_of_a_material_with_no_widget_row_fails_before_the_use_checks`,
  `a_gadget_creator_creates_where_the_request_says_behind_its_group_cooldown`,
  `retract_and_create_asks_to_retract_the_oldest_first`,
  `a_creator_retract_needs_an_entity_and_skips_the_group_cooldown`,
  `a_gadget_creator_without_its_creator_param_fails`,
  `an_anchor_point_outside_the_players_own_world_is_refused`,
  `a_client_detector_use_leaves_its_group_to_the_script`,
  `a_scan_camera_has_no_quick_use`,
  `a_collector_quick_use_spends_a_point_and_none_left_is_refused`,
  `a_buff_toy_gives_an_avatar_buff_to_the_avatar_and_a_team_buff_to_the_team`,
  `a_buff_toy_whose_buff_has_no_row_is_refused_before_its_group_starts`;
  `a_use_triggers_the_use_widget_quest_trigger` waits on 059.
- `detect.rs`: `a_find_pays_starts_the_group_and_answers_the_hint`,
  `a_miss_keeps_the_item_and_starts_the_fail_cooldown`,
  `a_valid_hint_answers_prev_detected_with_that_hint`,
  `outside_the_own_world_the_hint_is_never_read`,
  `nearby_and_no_avatar_answer_without_data`, `every_point_got_answers_all_collected`,
  `a_find_clears_the_other_hints_of_its_hint_group`.
- 017 `binout/widget.rs`: `a_widget_gadget_row_reads_its_caps_and_distances`,
  `a_widget_row_reads_its_detector_and_camera_fields`,
  `camera_scans_key_the_scan_id_by_camera_and_config`.
- 045 `oneoff_gather.rs`: `one_off_gather_points_are_indexed_by_type_and_remote_cell`,
  `the_dead_one_offs_of_a_group_are_read_loaded_then_saved`.
- Game `seam/widget/detect.rs`: `a_point_inside_the_nearby_radius_ends_the_search`,
  `the_nearest_point_past_the_nearby_radius_is_found`,
  `the_hint_centre_lands_within_half_the_hint_radius`,
  `every_point_is_got_only_against_the_main_world_count`,
  `the_treasure_detector_is_refused_in_check_order`.
- Game `seam/widget/treasure_detector.rs`:
  `a_found_spot_s_entity_reaches_the_scene_and_dies_with_its_timer`,
  `a_new_use_kills_the_last_entity_and_its_timer`,
  `leaving_the_quick_use_slot_kills_only_that_detector_s_entity`,
  `leaving_the_world_kills_every_detector_s_entity`.
- Game `seam/widget.rs`: `a_non_finite_location_is_a_float_error`,
  `the_creator_is_refused_in_a_dungeon_and_past_the_player_cap`,
  `a_place_beyond_the_destroy_distance_is_too_long`,
  `a_fighting_player_nearby_refuses_a_combat_destroyed_gadget`,
  `the_oldest_widget_gadget_is_the_first_placed`,
  `a_creator_location_is_float_checked_like_a_plain_one`,
  `the_avatar_is_checked_before_the_home_scene`,
  `a_gadget_builder_is_refused_past_its_reach_and_caps_and_retracts_nothing`,
  `a_remove_needs_the_own_world_and_a_teleport_reads_the_hosts_anchors`,
  `only_a_gadget_whose_anchor_is_gone_is_orphaned`,
  `a_creator_gadget_in_another_scene_or_too_far_is_destroyed`,
  `a_fight_within_reach_destroys_a_combat_destroyed_gadget`,
  `only_the_entered_scenes_anchors_without_a_gadget_respawn`,
  `the_login_lists_the_creator_gadgets_by_gadget_id`.
- `anchor.rs`: `placing_past_the_anchor_cap_is_refused`,
  `an_expired_anchor_no_longer_counts_toward_the_cap`, `expired_anchors_are_dropped_at_login`,
  `using_an_anchor_returns_a_transfer_effect`,
  `the_expiry_timer_waits_for_the_earliest_live_end`,
  `the_expiry_timer_drops_the_anchor_at_its_end_and_tells_the_client`.
- `report.rs`: `collector_points_stop_at_max_points`,
  `a_collect_report_needs_the_collector_slotted_then_owned`,
  `a_hint_left_by_the_last_detector_can_still_be_cleared`,
  `a_shield_value_past_the_maximum_is_refused`, `clearing_a_missing_hint_is_refused`,
  `collecting_the_hinted_point_clears_the_hint`, `a_flag_meant_for_another_kind_is_ignored`,
  `a_light_stone_clears_its_sky_crystal_hint`,
  `the_weather_wizard_sets_its_shield_whatever_flags_ride_along`.
- `handlers.rs`: `the_login_burst_sends_all_widget_data_and_fireworks_at_their_own_ranks`.
- `persist.rs`: `widget_state_round_trips`, `fireworks_round_trip_under_their_own_tag`.
- `fireworks.rs`: `reforming_replaces_only_that_fireworks_params`,
  `launching_records_the_last_scheme`, `a_reform_inside_the_rows_ranges_is_kept_and_sent_back`,
  `a_reform_off_the_row_fails`, `a_launch_keeps_its_scheme_and_sends_every_scheme`,
  `a_launch_off_its_slots_stock_or_ranges_fails`.
- `attach_group.rs`: `a_quick_use_toggles_the_second_group_on_and_off`,
  `a_widget_that_waits_for_its_trigger_starts_no_group`,
  `clearing_the_quick_use_slot_takes_an_attached_group_off_silently`,
  `an_avatar_change_takes_the_group_off_unless_the_trigger_owns_it`,
  `a_shared_cooldown_arms_the_capture_skill_and_answers_the_group`,
  `an_extra_cooldown_needs_the_slotted_widget_its_shared_group_and_the_skill_type`,
  `a_shared_group_on_a_widget_that_is_no_capture_widget_starts_but_fails`,
  `taking_off_drops_an_attached_group_and_tells_the_client_either_way`,
  `losing_a_widget_that_waits_for_its_trigger_starts_its_group_and_takes_it_off`,
  `losing_the_last_consumed_widget_adds_its_first_group_and_detaches_the_avatar_slot`.
- `weather_wizard.rs`: `slotting_the_wizard_sets_its_chain_level_and_sends_its_shield`,
  `only_the_wizards_own_chain_moves_its_value`,
  `entering_a_scene_without_the_wizard_or_its_chain_record_sets_nothing`.
- `config.rs`: `an_attach_ability_group_row_carries_its_second_group_and_shared_group`.
- 017 `excel/fireworks.rs`: `a_fireworks_row_reads_its_free_and_pinned_params`,
  `a_launch_row_reads_the_dumps_interval_spelling`; `binout/widget.rs`:
  `a_weather_wizard_row_reads_its_shield_max_and_chain_value`,
  `an_attach_ability_group_row_reads_its_second_group_and_shared_group`.
- Game `console/frontend.rs`: `help_lists_the_other_nodes_the_caller_holds`.

In-game checks live in `docs/CATALOGUE.md` (10, the FEA features) under the feature each proves:

- `slot.rs`: FEA-183.
- `cooldown.rs`: FEA-184.
- `anchor.rs`: FEA-191.
- `attach_group.rs` (the seelie in the attach-avatar slot): FEA-192.
- `detect.rs`, `report.rs`: FEA-196 (one-off gather point detectors), FEA-199 (collectors), FEA-205
  (the treasure map detector).
- The camera scan: FEA-198. Background widgets: FEA-201 (blocked there on client recovery of their
  kind).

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
- [x] Recover every `ConfigWidgetNew` `$type` name from the 7.2 client, record how each was
  obtained, and hand them to 018's name map (report to 018's owner); list what stays unresolved.
  (FEA-182, Progress 12-03-2026 17:55:00.)
  - [x] 25 of 45 recovered (Progress 11-24-2026 06:30:00), read through `kind.rs`'s
    `RECOVERED_TYPES` until 018's map names them; the 20 left need the client's type registry
    read at runtime.
  - [x] 12 more named by a runtime read of the 7.2 client's widget config table, and one of the
    25 corrected (`BPNGHEGFPJL` is `ConfigWidgetToyInstrument`); 8 post-4.0 classes have no
    official name (listed in the entry).
- [x] `config.rs`, `kind.rs`: tests, then implementation.
- [x] `cooldown.rs`, `slot.rs`: tests, then implementation and their handlers (slots, the 7.2
  quick slot list, group cooldowns).
- [x] A cooldown stamped on a clock later rewound clamped to its own length on spawn; tests
  first.
- [x] `clear` for 034's `widget clearcd`; test first.
- [x] `WidgetUpdateExtraCDReq`: official needs the `ConfigWidgetUseAttachAbilityGroup` row's
  `sharedCdGroup` and the capture widget's skill flag, so it waits on the kind recovery and
  capture.
  - [x] Built on official `doUpdateExtraCDGroup` with the skill flag saved; 7.2's capture nets
    reach it once the `$type` recovery task names their kind.
- [x] Stage 1: `use_plan.rs` for stage 1 kinds and `anchor.rs`; tests first; hand the seam
  handler list to the lead for 032.
- [x] Stage 1: `GadgetCreator` (official `WidgetTeapotCreator` from `ConfigWidgetToyAdeptiAbode`,
  `ConfigWidgetToyCreateGadgetBase`, `UseWidgetCreateGadgetReq`); tests first.
  - [x] 7.2's teapot 220026 (`$type` `DIKGGOAFEFN`, no legacy row) is a gadget creator on
    client behaviour (018's name map entry); read through an alias in `kind.rs` until a pack
    built with the entry names it.
- [x] The game seam's widget handlers and the `ApplyWidgetEffect` executor (`seam/widget.rs`).
- [x] Widget gadgets: lasting time, distance and combat destruction (official
  `destroyGadgetFarAway`, `destroyGadgetCombatNearBy`), the login `WidgetGadgetAllDataNotify` and
  the anchor gadget respawn on scene entry.
  - [x] The bonfire's `MISS` on expiry and its combat removal, now that 220006 is named.
- [x] The detector and scan effects in the seam: `FindGatherPoint` with the Rsp's detector data
  (045's one-off gather point index), `DetectNearby`, `ScanEntity` with 017's camera scans, the
  treasure map detector's `ACTIVITY_CLOSE`, the owner's hint cleared on gather or death; tests
  first.
- [x] `OneoffGatherPointDetectorDataNotify` after every scene entry (official
  `notifyAllOneoffGatherPointDetectorData` from `onPostEnterSceneEvent`).
- [x] The 7.2 detector data's scene (4): the hint keeps the scene it was found in. The map layer
  (7) goes out as 0 and field 1 stays unmapped (Open questions).
- [x] The 7.2 client detector's own detection on the quick use (`client_detector_info`) and its
  answer (`client_detector_result`).
- [x] `FindSkyCrystal` (official `WidgetLightStone::onQuickUse`): the light stone's level, its
  energy range on the action panel, the quick use's checks, spend and level group, and
  `doSkyCrystalDetector`, as designed under "The light stone". FEA-204.
  - [x] The team entity's energy SGV and the ability group refresh on a slot change (official
    `checkUpdateRelatedTeamEntitySgv`, `checkAndRefreshLightStoneAbilityGroup`), as designed under
    "The light stone" (Progress 12-03-2026).
- [x] The crystal toy's energy (official `WidgetToyCrystal::onQuickUse`): its `energyCost` spent
  from its `meterType` meter before its group starts, as designed under "The crystal toy".
  FEA-322.
- [x] The treasure map detector's detection (`detectTreasureSpot`): 062's `treasure_map::detect`,
  asked by the seam's `widget/detect.rs` (FEA-205).
  - [x] Its play team entity and timer (official `WidgetTreasureMapDetector::onQuickUse`,
    `onClearActionPanel`, `killTreasureDetectorEntity`), as designed under the quick use
    effects (Progress, 12-03).
- [x] Stage 1: the attach-avatar slot adds and removes an `AbilityGroupGenerator`'s group.
- [x] Stage 1: re-add a slotted `AbilityGroupGenerator`'s group at login (official `onLogin`).
- [x] Anchor points: drop expired ones on a timer at the next end time (official
  `refreshAllWidgets`), not only at login, on placing and on `AnchorPointOpReq`.
- [x] Stage 1: the `UseWidget` quest trigger from `apply_use`, once 059 adds
  `QuestTrigger::UseWidget`.
- [x] Stage 2: detectors (`FindGatherPoint`, `FindSkyCrystal`, `DetectNearby`,
  `DetectTreasureSpots`), collector reports, camera scans; `report.rs` with `on_gather_hint` and
  `on_gather_collected`.
- [x] Script reads for 053's widget bindings: `cooldown::set_detector_result` and
  `capture::match_tags`, as designed under "Script reads"; tests first.
- [x] Stage 2: capture (`WidgetCaptureAnimalReq`, `on_capture`), the treasure spot answer
  (`on_treasure_spots`) and the collector's own quick use.
  - [x] Capture (official `doCapture`, `onDoCapture`) in the seam with `capture.rs`'s checks and
    loot, its quest contents (059), and the collector's quick use; tests first.
  - [x] The treasure spot answer: the detection answers inside the quick use
    (`TreasureMapDetectorDataNotify` to the world, FEA-205), so no `on_treasure_spots` or
    `WidgetTreasureSpots` event exists.
  - [x] 061's `CAPTURE_ANIMAL` watcher, built on the param layout the human ruled (Open
    questions): the capture feeds `AnimalCaptured`; tests first (FEA-195).
- [x] Stage 3: background toggle, `fireworks.rs` with its own tag (state, notifies), remote widget
  view event (`WidgetSlotsChanged`).
- [x] Stage 3: the attach ability group, attach ability trigger, feather and weather wizard uses,
  and `ReformFireworksReq` (official checks it against the fireworks excel tables, not loaded yet).
  - [x] `LaunchFireworksReq` with its official checks, in the crate.
  - [x] An attach ability group's take-off when the widget is lost or the avatar enters a
    vehicle, and the login re-add of a feather's, trigger's and weather wizard's group (with the
    generator's, under the gadget life task).
- [x] The crate checks `testing.widget.ignore_cd` (`cooldown::IGNORE_CD_NODE`).
- [x] Register `testing.widget.ignore_cd` in 034's node list (report to 034's owner).
- [x] `persist.rs` with a round trip; login notifies; in-game items; full gate.
- [x] Add the retcodes used here to 003's `retcodes!` list.
- [x] Register `PLUGIN` in the game's stock plugins behind the `feature-widget` Cargo feature.
- [ ] Client recovery: the 7.2 `MiracleRingDataNotify` in the maintainer-supplied 7.2 version
  dump has no `miracle_ring_cd` field (3.4 has it), so the reward cooldown `data_notify` fills
  never reaches the 7.2 client. Find where the 7.2 client takes that cooldown from, if the
  in-game run shows a wrong one (FEA-372).

## Open questions

- 061's `CAPTURE_ANIMAL` watcher (official `CaptureAnimalWatcher`) reads a material id, a monster
  id set and a capture tag set from `CaptureAnimalWatcherParam`, but hk4e-sources holds no parse
  for it: which `WatcherExcelConfigData` params, or `param_str` parts, carry each? Not built
  until answered.
  - Client recovery (11-23-2026), by value from the 7.2 client's data, awaiting a ruling: the five
    7.2 rows that use it (achievements 80127 to 80129, 81182 and 81183) put the material in param 1
    (220043, a capture net), a capture tag in param 3 (1002, in that net's `captureTagArray` and in
    every listed monster's capture row) and a `;`-joined monster id list in param 4 (wisps 28050101
    to 28050109, birds 28030401 to 28030411, each with a capture row). Param 2 is empty on every
    row, so official's fourth set, `describe_id_set`, has no 7.2 source.
  - Built on the assumed answer (2026-11-30): the layout above, 0-based p0 the material, p2 the
    capture tags, p3 the monsters, and p1, the one slot left, read as the describe ids.
  - Answered (human, 11-28-2026): build with this layout, as built.
- Client recovery, partly answered (11-26 entry): the 7.2 client files the hint circle's map mark
  under the detector data's scene (4) and always passes the map layer (7), so 0 reads as a layer
  too. Which map layer an underground hint needs, and what the uint32 at 1 (copied into the mark
  unread on that path) means, are not recovered; both go out as 0.
- The 7.2 `QuickUseWidgetReq` carries `material_id` (1591), which official 3.4's request lacks:
  3.4 always uses the quick-use slot's widget. The 7.2 client fills it only on the
  ability-driven quick use (0x14A5EA640), from the ability's own material and beside a client or
  new detector param; the button sends none. Should the server use it to pick the widget, refuse
  one that is not slotted, or keep ignoring it? Ignored until answered.
- Official 3.4's `WidgetClientCollector::onClientReport` decompiles to -1 (`FAIL`) after a
  successful collect as well as without `is_client_collect`; Open Shen answers `SUCC` to a
  collect. Follow official and answer `FAIL` to every collector report? Answered (human,
  11-28-2026): keep `SUCC` until a 7.2 in-game check shows the client wants `FAIL`, as built.
- Client recovery (12-04, B-36): the Sorush widget (220076 and 220079, `ConfigWidgetSorush`,
  gadgets 45002001 and 45002002, tags `ActionPanel` and `FlyAttach`) is the 7.2 client's way to a
  Sorush ride, through `QuickUseWidgetReq`'s `sorush_info` (pos 9, rot 12, slot 5), with
  `AllWidgetDataNotify`'s `sorush_widget_data` (`is_need_destroy` 4). The 3.4 server has no Sorush
  widget, so what the server creates and sends, and whether the client then boards on its own, need
  a read of the 7.2 client. A console-spawned Sorush owned by the player shows no board prompt.
  Nothing built until then; QST-171's Sorush check waits on it. Narrowed 12-04 (Progress): the
  client boards and leaves through `VehicleInteractReq` on its own and reads only the retcode of
  `QuickUseWidgetRsp`; still open are which entity the server creates for the request (the
  widget row names gadget 45002001) and the field numbers of the request's three extra bools.
  Answered and built 12-27 (Progress): the server seats the player itself.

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
  a reason of their own pay with `PLAYER_USE_ITEM`;
  the lunch box sets take every row's lists rather than finding the lunch box class. Not wired
  into the game here: the stock plugin list, the seam handlers (`QuickUseWidgetReq`,
  `WidgetDoBagReq`, `AnchorPointOpReq`, `UseWidgetCreateGadgetReq`, `UseWidgetRetractGadgetReq`,
  `WidgetCaptureAnimalReq`, `LaunchFireworksReq`) and the `ApplyWidgetEffect` executor (032).
  The 7.2 protocol has no `GetWidgetQuickSlotListRsp` (name translation 9610) or
  `SetWidgetQuickSlotListReq` yet, so the answer is dropped by the gate until 009 maps it.
- [11-21-2026] (00:15:03) Review fixes on `feat/feature-widget-quick-use`: an anchor point is
  placed at the current avatar from `UseContext` (never the request's location), checked against
  the first anchor row without the group cooldown, and expired anchors leave the cap; a bag use
  takes rows with slot tags; legacy `AttachAvatar` reads as `AbilityGroupGenerator`, whose group
  follows the attach-avatar slot and whose quick use answers `FAIL`; `ConfigWidgetToyAdeptiAbode`
  maps to `GadgetCreator` (use answers `FAIL`); reports need an owned widget, a collect the
  collector in quick use, a shield value at most `shieldMax` (now read into `WidgetRow`); the
  fireworks notifies go at `RANK_FIREWORKS` 6000; the plugin is in the game's stock plugins
  behind `feature-widget`. Correction to the build line: the quick slot list's extra value and
  `next_anchor_point_usable_time` do not reach the 7.2 client: its `AllWidgetDataNotify` mapping
  has `material_id_list` but neither of those fields, and its `AnchorPointDataNotify` maps no
  field (009).
- [11-21-2026] (00:36:11) Second review fixes on `feat/feature-widget-quick-use`: a bag use answers
  `FAIL` for a material with no widget row and for every kind but the anchor point, bonfire and
  buff toy; a report needs the widget owned only for a collect, after the quick-use slot, so a
  hint left by the last detector can still be cleared; `isTeam` is read into `WidgetRow` and
  carried as `AbilityScope` on `AttachAbility` and `DetachAbility`; the weather wizard's ability
  group follows the attach-avatar slot like the generator's.
- [11-21-2026] (23:16:38) On `feat/script-widget-bindings`, for 053's widget bindings:
  `cooldown::set_detector_result` and `capture::match_tags`, as designed under "Script reads";
  tests seen failing on `todo!()` first. The pack test pins the 7.2 gaps the `$type` recovery task
  closes: 220058 (the Sumeru detector) and the capture nets 220043, 220050 and 220073 have no
  kind, so the detector result answers `NOT_FOUND_CONFIG` for 220058 and every 7.2 capture tag
  match is empty.
- [11-22-2026] (05:40:00) On `feat/game-widget-use`: the seam's `widget.rs` answers
  `QuickUseWidgetReq`, `WidgetDoBagReq`, `UseWidgetCreateGadgetReq` and `AnchorPointOpReq` and
  runs `ApplyWidgetEffect`; the `GadgetCreator` kind creates, retracts and creates, or retracts
  (official `WidgetGadgetCreator::doAction`, `WidgetGadgetMgr::onCreate`), with 017's new
  `WidgetGadgetRow` from `gadgetConfigMap` for the creator's checks; six retcodes added to 003's
  list. Tests seen failing on `todo!()` first. Agent picks: `UseWidgetCreateGadgetReq`, which
  official 3.4 leaves unhandled, is a bag create at its place; permissions are not in the world, so
  `is_force_ignore_cd` is ignored; widget gadgets spawn at level 1 with no owner entity; a
  `SpawnGadget` world check is only the home scene and the current avatar. Gap: 7.2's teapot
  220026 has an obfuscated `$type` (`DIKGGOAFEFN`) with no legacy row and the 7.2 client analysis
  has no type names yet, so it has no kind and its Place answers `INVALID_WIDGET_MATERIAL_ID`
  until the `$type` recovery task names it (the human ruling on 072 rules out guessing from
  fields).
  `UseWidgetRetractGadgetReq` has no command id in any version and stays unregistered.
- [11-22-2026] (18:30:00) Review fixes on `feat/game-widget-use`: the teapot's `$type`
  `DIKGGOAFEFN` is a gadget creator on client behaviour (its Place sends `widget_creator_info`,
  which official 3.4 reads only in `WidgetGadgetCreator::onDoBagUse`), recorded in 018's name map
  and read through an alias meanwhile, so the teapot checks are unblocked; a gadget builder
  follows official (avatar before home, default check distance, `GADGET_BUILDER_EXCEED_MAX_COUNT`
  past the caps, nothing retracted, lasting time ending at the next use); `NaN` places are
  `DISTANCE_LONG` and creator locations are float checked; anchors need the own world to place or
  remove, a teleport reads the host's anchors with enter reason `ANCHOR_POINT`, and a removed or
  expired anchor takes its gadget; a retract sees creator gadgets only and widget gadget notifies
  are a creator's only; leaving a scene sends a creator's notifies; a paid use whose effect fails
  answers `SUCC`. Tests seen failing on `todo!()` first. Agent pick: a creator location that is
  not finite is `FLOAT_ERROR` before official's `DISTANCE_LONG` would catch it, so a `NaN`
  rotation never reaches the scene.
- [11-22-2026] (11:01:28) Second review fixes on `feat/game-widget-use`, docs only: the kind map
  count says 26 of 104 with the teapot alias, the test lists carry the round's seven new tests,
  and 041 lists `TransferReason::AnchorPoint` (60). Commit `ed3c39be` alone does not build: its
  `UseContext::in_own_world` and `SpawnGadget.anchor` reach the seam only in `6b2b79e2`.
- [11-22-2026] (16:54:01) Design on `feat/game-widget-detectors` for the detector and scan effects
  (sections "One-off gather point detectors" and "The game seam"), read from official 3.4: the
  one-off gather point detector searches inside the quick use and answers in the Rsp, pays only on
  a find and starts the group as `Fail` otherwise; a client detector's use starts no group; a
  camera scan raises `EVENT_USE_WIDGET_TOY_FOX_CAMERA` on the target's group; a scan camera's
  quick use is `FAIL`; the treasure map detector answers `ACTIVITY_CLOSE` with no treasure map
  activity built. Not built: the sky crystal detector (regional play) and treasure detection.
  Agent pick: the hint cleared on a gather or a death is the world owner's, as official records
  the one-off on the scene's own player.
- [11-22-2026] (18:32:08) `fix/proto-v72-widget-ids` (009): v72 maps `AnchorPointOpReq` 27029
  (op 2, id 15), `AnchorPointOpRsp`'s op 12 and id 9, `GetWidgetQuickSlotListRsp` 9610,
  `SetWidgetQuickSlotListReq` 7927 and `SetWidgetQuickSlotListRsp` 29311, all from the 7.2
  client, so the anchor op and the quick slot list handlers reach the 7.2 client. No code change
  here; the in-game checks are unticked in the protocol's `v72/INDEX.md`.
- [11-22-2026] (19:23:55) On `feat/feature-widget-stage3`, not yet compiled: 017 loads
  `FireworksExcelConfigData` and `FireworksLaunchExcelConfigData` into `WidgetTables` and reads the
  attach ability group and weather wizard row fields; the crate answers `ReformFireworksReq`,
  `LaunchFireworksReq` and `WidgetUpdateExtraCDReq` with their official checks, toggles the attach
  ability group's second group (also for capture widgets, which extend it), carries the feather's
  and attach ability trigger's group with the quick-use slot, and sets the weather wizard's chain
  level through the new `WidgetEffect::SetTeamGlobalValue`; the seam runs that effect on the
  player's team entity and routes `AvatarSwitched` and `TransferFinished`; `help` lists
  `testing.widget.ignore_cd` under "other nodes". The tests were written before the code, but the
  no-compile rule meant they were not seen failing on `todo!()`. Agent picks: a fireworks is a
  material with a fireworks row (7.2's 18 rows are exactly its `MATERIAL_FIREWORKS` materials, and
  017 has no such material type); a pack without `CONST_VALUE_FIREWORKS_LAUNCH_PARAM` refuses every
  launch; `LaunchFireworksReq` is a crate handler, not the seam's, since official touches player
  state only; the weather wizard sets the chain level (official `updateRelatedTeamEntitySgv`), not
  the shield; `TransferFinished` stands for official `PostEnterSceneEvent`, so a same-scene
  teleport refreshes it too; the seam keeps its own team entity lookup, since world-scene's is
  crate-private; `help` lists only the other nodes the caller holds. 7.2 reach: only 220027 and
  220029 to 220031 resolve to `AttachAbilityGroup`; the feather, trigger, weather wizard and
  capture rows wait on the `$type` recovery task, and 220091 shares 220029's `$type` with no
  legacy row, so it has no kind.
- [11-23-2026] (04:56:02) On `feat/feature-widget-rest`: the generator's login
  re-add and the anchor expiry timer were already built by `d4eacf42` (their boxes ticked now); a
  slotted feather's or trigger's group comes back at spawn too; the quick-use widget's toggled group
  comes off on a vehicle entry (world-gadget's `VehicleEntered`) and after every scene entry, and a
  loss of its own material runs official `onLoseItemEvent`; the collector's quick use spends a
  point; `WidgetCaptureAnimalReq` is the seam's (`seam/widget/capture.rs`) with `capture.rs`'s
  checks and loot, 017's `CaptureTag` now reads `dropID` and `itemID`, four retcodes joined 003's
  list, and 059's three capture contents read the new `QuestTrigger::CaptureSucc`. Tests written
  before the code and seen failing on `todo!()` first. Agent picks: the tags excel is
  not read (above); drops are rolled before the bag check, which official runs per drop id. Not
  built: 061's `CAPTURE_ANIMAL` watcher (Open questions), the codex and per-monster capture counts.
- [11-23-2026] (06:10:36) M8 plan tick sweep against main: ticked the widget gadget life task
  (`src/open-shen-game/src/seam/widget.rs`: `lasting_ended`, `sweep_far_away`,
  `destroy_combat_nearby`, `notify_all_gadget_data` for `WidgetGadgetAllDataNotify`,
  `respawn_anchor_gadgets` on `TransferFinished`; the bonfire subtask stays open), the detector
  and scan task (`quick_use` with `seam/widget/detect.rs`: `find_gather_point`, `scan`,
  `refuse_treasure` answering `ACTIVITY_CLOSE`, the owner's hint cleared in `gathered` and
  `gadget_died`; `DetectNearby` does nothing in the world, as designed) and the `UseWidget`
  quest trigger (raised by the seam's `quick_use` and `do_bag` after a use goes through, rather
  than from `apply_use`). Still blocked: the `$type` recovery, the bonfire row, `FindSkyCrystal`,
  treasure detection and the `CAPTURE_ANIMAL` param layout.
- [11-23-2026] (06:27:23) Client recovery batch 2 on `fix/proto-v72-client-recovered-ids-2`, static analysis of the 7.2
  client, report only. The `$type` classes of the capture nets (220043, 220046, 220050 and 220073
  share `BJDIOFNCDCA`) and of the feather were not recovered: neither the `$type` values nor the
  config class names occur in the 7.2 executable (searched as ASCII and UTF-16 text and as the
  C# string switch hash), so static analysis of the binary cannot tie a value to its class. The
  recovery task stays open for runtime inspection. The `CAPTURE_ANIMAL` param layout found in the
  7.2 data is recorded under Open questions.
- [11-23-2026] (23:20:00) On `feat/m8-small-leftovers` (rewind follow-up): after `time reset`
  from +8 h, the quick-use widget 220027 and the Serenitea Pot kept cooldowns stamped on the
  moved clock. Official stores `last_use_time` and reads `last_use + length`, as we do; its clock
  never runs back. `settle` clamps every group's last use and the anchor and bonfire last uses
  to the world's clock on spawn, so a cooldown lasts at most its own length. Tests written first
  and seen failing on `todo!()` stubs. In-game check on the crate's `INDEX.md`, not run.
- [11-23-2026] (23:30:00) `cooldown::clear` for 034's new `widget clearcd`: every group, the
  anchor and the bonfire use dropped, each group sent with time 0. Test
  `clearing_drops_every_cooldown_and_sends_each_group_ready`, seen failing on a `todo!()` first.
- [11-24-2026] (06:30:00) `$type` recovery and the bonfire (`feat/m8-recovery-r3`):
  - Named by a legacy `ConfigWidget.json` name on one of the type's rows (one `$type` is one class,
    so the name holds for its other rows): `AGAMNLEIMPF` `ToyClintCollector`, `BNPBPADCCIP`
    `AddBuff`, `BPNGHEGFPJL` `ToyOpenPage`, `CBPCAHKFPNL` `ToyWaterSprite`, `DBDDDDGMNND`
    `ToyAbilityGroupGenerator`, `GIKIBABBIPO` `ToyClintDetector`, `HIPJMEDMBNO`
    `ToyMiracleRing`, `HNCFFPEJDPL` `ToyGadgetBuilder`, `LAGGOAJNAML` `UseAttachAbilityGroup`,
    `LHBECPIOJCM` `ToyTreasureMapDetector`, `MDFBMCJMCFI` `ToyOneoffGatherPointDetector`,
    `MIHPFGFBMEC` `ToyTakePhoto`.
  - Named by fields only one 3.4 class (hk4e-sources' `ConfigWidgetNew` readers) has:
    `AAOGPILGKKL` `ScanCamera` (`scanType`), `BJDIOFNCDCA` `CaptureAnimal` (`captureTagArray`),
    `DDECJCBIBNB` `ToyCamera` (`cameraID`), `DIKGGOAFEFN` `ToyAdeptiAbode` (already read),
    `DLLBAMHDDOL` `CoinCollect` (`energyLimit`, `skillEnergyCost`), `FBLCMELPKCG` `ToyCrystal`
    (`energyCost`, `meterType`), `GDHOBMCFAHB` `WeatherWizard` (`shieldMax`, `levelSGVKey`),
    `GJKILFFOEKN` `ToyHitTree` (`hitNumLimit`), `LMLHEICPNOG` `ToyFeather` (`showHint`),
    `MFHKLODLEDM` `ToyBonfire` (`combatDestroyDistance` with `coolDown`), `MJDPJJBINAD`
    `ToyAnchorPoint` (`invalidSceneIds`), `OPDOKGCHLGG` `ToyLunchBox` (`healMaterials`),
    `PJONBJIKAPC` `LightStone` (`skyCrystalDetectorOpenLevel`).
  - Unresolved: `JPOOPJPKPOC` (legacy `ConfigWidgetBlessingCamera`, which has no `WidgetKind`);
    `ACCDEIOPFLP`, `CGFHBPBIJEB`, `DIIICBCIHNK`, `FAJAABMDEJF`, `NECAEHECONI` (each fits
    `UseAttachAbilityTrigger` and the six classes under it); `CAFNKBOKIPM`, `CEGMHLEJAOJ`,
    `CPCPHFGKGMP`, `GBOKAEILIOK`, `HFCFOMFPEFM`, `LAPLOKJKPAB`, `OGGDFHPOGDO` (each fits
    `ToyCreateGadgetBase` and the four classes under it); `PMAMJFPOLLE` (`ToyOpenPage` or
    `ToyInstrument`; `BPNGHEGFPJL` is the first, which does not prove this one the second);
    `IJBCBPNOOIB` (only base fields); `DGKFGMOOFAJ`, `FLKLMICONBL`, `GHHMNCEOPPN`,
    `MGNMPOBMBOD`, `PIFIPONNLFD` (fields no 3.4 class has).
  - The 7.2 pack resolves 72 of its 104 widgets (26 before). Bonfire: `WidgetRow` reads
    `combatDestroyDistance`; the seam's placed bonfire (`Source::Bonfire`) leaves with `MISS` at
    its lasting time, and a fight starting closer than the bonfire row's `combatDestroyDistance`
    (strictly, as official) to the fighting avatar takes every bonfire of the world in that scene
    with `MISS`. Official also measures from the monster that started the fight; world-combat's
    `InCombat` does not name it, so only the avatar counts. Tests seen failing first. In-game
    checks on the crate's and the seam's `INDEX.md`, not run.
- [11-24-2026] (08:31:42) In-game fixes on `fix/game-ingame-lead4-fails-2`: the capture net's
  shared group 23 is `isUnderTimeScale`, and official stamps such a group on `getPlayerTimeMs`;
  the 7.2 client read our wall-clock end against the player's game time and locked E with a
  1794859000 s ring, so `now_of` picks the clock per group. An attach ability group's quick use
  paid one net per Z press (official `onQuickUse` pays nothing, `onDoCapture` pays on the catch),
  so the last net could never be shot. `settle_player` moved from `Spawned` to `Login`, since a
  relog into a running world after `time reset` spawns nothing. The login and quick use tests
  were seen failing first; the player time assertion was written with the fix. In-game checks on
  the crate's `INDEX.md`, not run.
- [11-24-2026] (09:47:09) In-game fix on `fix/feature-widget-capture-net-extra-cd`: after the
  game time fix the capture net's E stayed locked (1794055000 s) and sent no
  `WidgetUpdateExtraCDReq`. The login `AllWidgetDataNotify` carried group 23 with a wall-clock
  end saved before the group counted game time, and `settle` only clamped against the wall clock,
  so the stamp stayed and the client read it against the player's game time (display = end / 1000
  minus the game time in seconds, both runs). `settle` now clamps each group on its own clock
  (`Clocks::for_group`), so such a stamp restarts at the game time. Tests seen failing on
  `todo!()` first. In-game check on the crate's `INDEX.md`, not run.
- [11-24-2026] (22:58:00) Geoculus hint on `fix/world-glide-and-detector`: the 7.2 client drew
  no hint circle for a valid quick use find. Official 3.4's quick use answers only the Rsp (plus
  the hint group's notify), which Open Shen already matched; what was missing is official
  `onPostEnterSceneEvent`'s `notifyAllOneoffGatherPointDetectorData`, now sent by the seam on
  `TransferFinished`. The circle itself likely needs the three 7.2 data fields with no mapping,
  recorded as client recovery under Open questions. Wiring only, so no new unit test; the
  in-game checks on the seam's `widget.rs` and `widget/detect.rs` entries, not run.
- [11-24-2026] (23:17:11) Client recovery on `fix/proto-v72-gcg-update-controller` (009), for the
  Geoculus hint (B-9): base `OneoffGatherPointDetectorData` gains `scene_id` (8) and
  `map_layer_id` (9), which 7.2 reads at 4 and 7. 4 is named in the 7.2 version dump; 7 carries
  the obfuscated name of `GroupLinkBundle`'s map layer id. Field 1 (a uint32 that also sits in
  two other 7.2-only hint-like messages) stays unrecovered, and so does what the client does with
  any of the three before it draws the circle, so the scene filter is still a guess. The hint
  keeps no scene or map layer, so `report::detector_data` leaves both unset; filling the scene
  needs the hint to record the scene it was found in. `WidgetReportReq`'s three 7.2 bools (8,
  11 and 2, base `is_client_collect`, `is_clear_sky_crystal_hint` and `is_clear_hint`) share no
  obfuscated name with a mapped field and were not read in the client; still unmapped.
- [11-25-2026] (16:00:00) On `feat/feature-codex-and-home-costume-entry`: the capture widget's
  codex observer (official `onCaptureSuccEvent`): 017's `WidgetRow::is_enter_codex` (7.2
  `isEnterCodex`, set on net 220043), `WidgetConfig::enters_codex`, and the seam's capture
  records the catch with 067 when it is set. The 017 parse test extended first. In-game check
  under QST-244, not run.
- [11-25-2026] (17:47:00) on `fix/game-clock-rewind-deadlines`: `anchor::on_clock_rewound` moves every portable waypoint's
  `end` back by `WallClockRewound::back`, re-arms the expiry timer and resends
  `AnchorPointDataNotify` (agent: keep the time left, never grant time). The cooldown stamps
  (`cooldown::settle`) still wait for the next login. Test seen failing first; in-game check under
  FEA-191, not run.
- [11-25-2026] (18:27:37) on `fix/game-clock-rewind-stamps`: `cooldown::on_clock_rewound` moves every wall clock
  group's `last_use` and the bonfire use back by `WallClockRewound::back` and resends the moved
  groups in one `WidgetCoolDownNotify`; an `isUnderTimeScale` group is left alone, since the
  player's `PausableClock` keeps counting through a rewind. `anchor::on_clock_rewound` moves
  `last_anchor_use` too, so the resent `AnchorPointDataNotify` carries the moved
  `next_usable_time` (agent: keep the time left, never grant time; `settle` stays for a save
  stamped on a later clock). Tests seen failing first; in-game checks under FEA-184 and FEA-191,
  not run. FEA-184's ticked relog check is unticked, since a live rewind now moves the stamp first.
- [11-26-2026] (03:55:09) B-9 and CAT-3 on `fix/feature-widget-detector-hint-and-cooldown`,
  client recovery (static, the 7.2 client; nothing for 079):
  - The one-off gather detector's Rsp handler (0x1490CC4C0) checks the all-collected and hint
    valid bools, then (0x1490CC7E0) keeps the data by material and adds a map mark in the scene at
    4 (0x24), at the centre, with the radius, the map layer at 7 and the uint32 at 1. The mark
    container is per scene, created on demand, so the hint sent with scene 0 was drawn on no map.
    `DetectorHint` gains `scene` (saved as `DetectorHintBin.scene_id`), set from the scene the
    search ran in, and `detector_data` sends it. A hint saved before has scene 0 until its point
    is gathered.
  - The 7.2 `QuickUseWidgetReq` carries `client_detector_info` at 18636 (config ids at 2), and
    `QuickUseWidgetRsp` `client_detector_result` at 9577. The client detector widget's use
    callback (0x14907F1E0) reads only the result's bool at 6: set on a retcode 0 answer it plays
    the found branch, unset the miss branch, and with no result the miss branch. No 7.2 ability
    calls `SetToysCD_*`, so the script never starts the group. Agent pick: the quick use starts the
    detector group as a success when the client listed a config, a failure when the list is empty,
    and answers `is_success` the same; the configs are not checked against the scene (official
    3.4 trusts the client's ability the same way). Whether the client sends the info on a miss at
    all is not recovered; FEA-197's miss check says what to record.
  - Proto: base `WidgetClientDetectorInfo`, `ClientDetectorResult` (`is_success` is an Open Shen
    name, guessed) and the two oneof members, mapped in v72 (009). Tests seen failing first; the
    in-game checks under FEA-196 and FEA-197, not run.
- [11-26-2026] (14:02:09) L17-3 on `fix/feature-widget-team-buff-toy`: the buff toy (220028, the
  Waverider Repair Toolbox) carries buff 600202, a team buff, and the effect only added avatar
  buffs, so the use started its group and healed nothing. Official `doBag` calls
  `PlayerAvatarComp::addServerBuff`, which adds an avatar buff to the current avatar, a team buff
  through `addTeamBuff` and refuses any other type; on a refusal it answers -1 before the group
  starts. The plan now reads the buff's row: `AddAvatarBuff` or the new `AddTeamBuff`, and a buff
  with no row or another type is refused before anything is paid. Tests seen failing first; the
  FEA-187 in-game check is reworded for the Waverider, not run.
- [11-26-2026] (14:07:20) L17-4 on `fix/feature-widget-detector-hint-clear`:
  - Gathering the hinted point sent `OneoffGatherPointDetectorDataNotify {}` and the 7.2 client
    kept the circle. Official 3.4 never drops a detector from the notify: `onOneoffGatherCollected`
    (and a reported clear) only sets the widget's `is_hint_valid_` false, and
    `notifyAllOneoffGatherPointDetectorData` fills every detector widget, so the cleared one goes
    out with `is_hint_valid` false and its old centre, group and config. `notify_detectors` now
    takes the hints a change cleared and lists them that way after the held ones; the gather, a
    reported `is_clear_hint` and `procHintGroup` pass theirs, a scene entry passes none (agent:
    the state keeps no cleared hints, so a later notify omits them where official repeats them
    invalid). Whether the 7.2 notify handler drops the circle on the invalid entry is not
    recovered; FEA-196's gather check decides it.
  - The two `GadgetInteractRsp` with retcode 504 answer two more `GadgetInteractReq` the client
    sent in the same millisecond as the first (the gate trace shows three Reqs); official
    `onGadgetInteractReq` answers every Req, 504 (`findEntity` fails) once the gathered gadget is
    gone, with the entity, op and gadget id set. No change.
  - The 7.2 client sends `WidgetReportReq` with an unmapped bool at 11 for the detector during
    each scene entry, before `PostEnterSceneReq`; the v72 map knows only `material_id` and the
    shield, so its three bools (`is_client_collect`, `is_clear_sky_crystal_hint`,
    `is_clear_hint`) are dropped. Mapping them is protocol work outside this change. Tests seen
    failing first; FEA-196's gather check, not run.
- [11-26-2026] (14:28:50) L17-4 follow-up on `fix/feature-widget-report-clear-hint`, client
  recovery (static, the 7.2 client; nothing for 079): `WidgetReportReq`'s three bools are mapped
  in v72 (009): `is_client_collect` 2, `is_clear_sky_crystal_hint` 8, `is_clear_hint` 11.
  - The widget module has one 5815 sender (0x14CCB1090), taking the material, three bools and
    the shield. The weather wizard reports its shield with every bool clear. The client
    collector's quick-use button sets 2, and only when its points are below the maximum.
  - The detector module, when a gather point it holds a hint for is gathered (0x1490CCA60), sends
    8 for a hint built from `SkyCrystalDetectorData` (it stamps those with one fixed scene) and
    11 for any other, so a one-off gather detector's hint is cleared with 11; that is the bool
    the client sends for 220002 on scene entry.
  - `report::report` already follows official `onClientReport` for these names: a held detector
    hint is cleared, none is `WIDGET_DETECTOR_NO_HINT_TO_CLEAR`, as official's 685. No Open Shen
    code changes. Where it still differs from official, which hands the request only to the
    material's own widget kind: a flag meant for another kind is answered with an error
    (`is_clear_hint` on a non-detector, `is_client_collect` on a non-collector) or clears the
    sky crystal hint (`is_clear_sky_crystal_hint` on any material), where official ignores it
    and answers 0. Left for a later change.
  - Golden test seen failing first; in-game check under FEA-196, not run.
- [11-26-2026] (16:20:00) On `fix/feature-widget-report-by-kind`: `report::report` routes by the
  material's own kind, as official `PlayerWidgetComp::onClientReport` hands the request to that
  widget's `onClientReport`: a detector reads only `is_clear_hint`, a light stone only
  `is_clear_sky_crystal_hint`, the weather wizard only its shield, every other kind answers 0
  without reading anything. A collector's report without `is_client_collect` answers `FAIL`, as
  official's collector returns -1 on that path; official's decompile returns -1 on a collector's
  successful collect too, which stays `SUCC` here (Open questions). Tests seen failing first.
  The buff toy keeps its own `buff_effect` rather than world-combat's `add_server_buff`: the type
  check has to stay in the use plan to refuse before the cooldown, and `add_server_buff` takes an
  avatar, so a team buff would newly need a current avatar.
- [11-26-2026] (18:21:55) From 009 (`fix/proto-v72-recover-fields-b`): 7.2 carries the portable waypoint cooldown as
  `anchor_point_material_next_usable_time_list`, a `Uint32Pair` list (`AnchorPointDataNotify`
  13, `AllWidgetDataNotify` 696, now in base), instead of `next_usable_time`; nothing fills it
  yet, and what the pair's key holds is not recovered (PRO-104). `QuickUseWidgetReq`'s
  `is_force_ignore_cd` decodes at 758.
- [11-26-2026] (19:18:00) On `feat/feature-widget-build-recovered-fields`: `anchor::usable_time_list`
  fills the 7.2 cooldown list in `AnchorPointDataNotify` and `AllWidgetDataNotify`. The pair key
  is not probed, so the list carries both readings: the waypoint material's pair and one pair per
  anchor id, all with the next placing time. Test
  `the_cooldown_list_keys_the_next_use_by_the_waypoint_material_and_each_anchor`, seen failing
  first. The key check is recorded under PRO-104, not run; FEA-191's cooldown ring check is
  unticked for a rerun, since the ring may now read the list.
- [11-26-2026] (20:33:27) L18-7 on `fix/feature-widget-waverider-toolbox-heal`, L17-3's rerun: the
  toolbox's buff 600202 reached the team and its cooldown started, but the Waverider's HP never
  rose. Official 3.4 heals nothing in the widget: buff 600202 is `Vehicle_Skiff_Normal_ServerBuff_Handler`'s
  `SERVER_Skiff_Normal_HealFromItem_Handler` (`BuffData`), a modifier the client adds to the
  rider, whose `Predicated` (the boat's `_ABILITY_Skiff_AvatarIn_Mark`, set by the seated team
  buff 600201) attaches `UNIQUE_Skiff_Normal_HealFromItem` to the boat. Its `HealHP` (half the
  boat's max HP) arrives as an action invoke at local id 32827 on the boat, run by the server
  (`healHPHandler` on any creature), which sends the HP update. The gate trace shows the client
  sending all of it; our server ran the invoke on the copy of the ability 7.2 dumps under
  `Temp/GadgetAbilities`, whose types and keys are obfuscated, so the heal was an unknown action
  relayed only. 044's loader now keeps the plain copy of a name in both dumps (044, 11-26 entry).
  The `ADD` notify without `is_modifier_added` is official: `Buff::toClient` sends whether the
  client has reported the modifier, false until it does. Tests seen failing first; the FEA-187
  in-game check is unticked for a rerun, not run.
- [11-26-2026] (22:10:00) L18-13 on `fix/feature-widget-client-only-quick-use-check`, client
  recovery (static, the 7.2 client; nothing for 079), docs only. The Windsong Lyre's quick use sent
  no `QuickUseWidgetReq`. The 7.2 quick-use button (0x150EDEED0) asks the slotted widget's virtual
  `LOHDPAINKBB` for a result `{ ok, param, local, report }` and sends the request (0x150EDB460, then
  the 9655 sender 0x14CCB1A20) only when `ok` is set and `local` is not; the base widget answers
  nothing.
  - Open page (0x14FD34650): any config of the one-string `pageName` class or the field-less class
    that extends it opens the page and answers `local`, so `BPNGHEGFPJL` (the lyres, 220025 and
    the others) and `PMAMJFPOLLE` (220033, 220056, 220109, 220110) never reach the server. Which
    of the two is official's `ToyInstrument` stays open; the client treats them the same.
  - Take photo (0x1513D6980, the widget reading the three camera effect strings and
    `hasCameraEffect`): opens the photo mode and answers `local`; `MIHPFGFBMEC` sends nothing.
  - The attach ability trigger family (0x1473A7930 and its four overrides, the crystal's
    0x14ED07660 among them; one checks a condition first) answers `ok` with no param and not
    `local`, so the crystal (`FBLCMELPKCG`, 220049) and the quick hit tree (`GJKILFFOEKN`, 220059,
    whose config extends the trigger config and is read by no widget code of its own) send a bare
    quick use. The hit tree's
    ability also sends `WidgetQuickHitTreeReq`, which nothing here answers yet.
  - FEA-322 is narrowed to the crystal and quick hit tree kinds and its check reworded to 220059
    (group 30, 5 s); the lyre check keeps its FAIL line. Watcher type 24 is already
    `TRIGGER_OPEN_INSTRUMENT_WIDGET_PAGE` in the 7.2 client codes and credited by 061's
    `on_event_type_notify` (official `onWatcherEventTypeNotify`), so the server needs nothing more
    for the lyre. The 7.2 `QuickUseWidgetReq` also carries a uint32 (instance offset 0x28) that
    the ability-driven quick use (0x14A5EA640) fills with the material; v72 does not map it.
    In-game check under FEA-322, not run.
- [11-26-2026] (22:37:39) On `feat/feature-widget-quick-hit-tree`: The Boon of the Elder Tree
  (220059) gives wood (FEA-360), as official `widgetQuickHitTree` and
  `getWidgetQuickHitTreeOutput` do (design under "Quick hit tree"). The hit tree row now carries
  its ability group in the quick-use slot, as official's class extends the attach ability
  trigger; its quick use starts group 30 and arms `WidgetState::hit_tree_armed`; the seam's
  `WidgetQuickHitTreeReq` handler checks, disarms, picks the trees and grants each type's owed
  drops through player-core's `quick_hit`, straight to the bag. 017's `WidgetRow` reads
  `hitRadius`, `hitRadiusTolerance` and `hitNumLimit` (8, 0.5 and 20 in the 7.2 pack). Not built:
  the talent extra drop (no `talentExtraDropId` in 7.2) and the `ITEM_LIMIT_HIT_TREE_DROP` item
  limit. 009 maps the 7.2 `QuickUseWidgetReq.material_id` at 1591; the client fills it only on
  the ability-driven quick use beside a detector param, official 3.4 has no such field, so the
  server leaves it unread (Open questions). The ToyCrystal (220049) extends the same trigger in
  official 3.4 and still does not carry its ability group (not in this task). Tests seen failing
  first; FEA-360's and PRO-306's in-game checks not run.
- [11-28-2026] (09:03:18) Coverage sweep of the 15 open items against main
  (`docs/plan-sweep-077-070-009-072-066-050`). No small GAP, so no code changed.
  - DONE, the treasure map detector's detection: `treasure_map::detect` in feature-activity,
    called from the seam's `widget/detect.rs` (`search_treasure`), with tests
    `the_detector_finds_a_spot_in_range_and_marks_the_region`,
    `the_detector_answers_far_away_not_found_and_finished_today` and
    `the_treasure_detector_is_refused_in_check_order` (FEA-205).
  - STALE, the treasure spot answer: the detection answers inside the quick use, so the
    `on_treasure_spots` call and the `WidgetTreasureSpots` event of the design are not meant any
    more; ticked as covered by FEA-205.
  - GAP, not built (large): the detector's play team entity and timer. On a find official adds a
    play team entity for the player (`Scene::addPlayTeamEntity`, `notifyPlayTeamEntity`), arms a
    timer from a detector config field the decompile shows only as struct offset 84 (likely
    `gadgetDuration`, 1800 on 7.2's 220013 and 220037), and kills the entity on the timer,
    `onClearActionPanel`, logout and the next quick use. Not built: Open Shen has no play team
    entity yet (the burst's `SyncScenePlayTeamEntityNotify` goes out empty), so this needs that
    entity kind in world-scene first, and it shows only against a real client.
  - BLOCKED, kept open: the `$type` recovery (client recovery, FEA-182), `FindSkyCrystal` (079
    "Death zone and regional play configs", FEA-204), the `CAPTURE_ANIMAL` watcher (Open
    questions, FEA-195).
  - STALE, the 9 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under FEA-183 to FEA-201, where their state lives (FEA-183, FEA-184, FEA-191, FEA-192
    and FEA-196 have ticked ones there; none was run in this task). The list now names the
    catalogue features per file.
- [11-28-2026] (17:05:00) FEA-182 on `feat/world-ability-client-recovery`: the 20 unresolved
  `$type` names are not class names in the 7.2 dump, and the obfuscated widget keys
  (`ANJPPGKNHOM`, `PBDAPEPEFGL` and the rest) are not dump field names either, unlike the excel
  and ability action keys, so the dump's class tree cannot match them. Still a runtime read:
  hook the 7.2 client's config type lookup while `ConfigWidgetNew` loads and log each `$type`
  string with the class it resolves to, then match those classes' base classes to the 3.4
  `ConfigWidget*` tree (the resolver was not located in this batch).
- [11-29-2026] (01:35:00) FEA-182 and FEA-201's check on `docs/proto-v72-recovery-batch-11-29`:
  no native string of the 7.2 client carries a `$type` name either (searched for
  `LAGGOAJNAML`, `ACCDEIOPFLP` and `JPOOPJPKPOC`), so the registry is filled at run time and
  nothing static ties a name to a class. Live trace wanted, needing no resolver address: after
  login, walk the widget config table the client keeps per material id and, for each of the 104
  widget materials, log the runtime class of its config object and that class's base chain;
  match the 20 unresolved `$type`s' rows to the class chains under `UseAttachAbilityTrigger`,
  `ToyCreateGadgetBase` and the rest of the 3.4 `ConfigWidget*` tree by the fields each class
  declares. The background widget's kind (FEA-201) falls out of the same read: the class of the
  config behind a material `ChangeWidgetBackgroundActiveStateReq` toggles.
- [11-29-2026] (12:21:27) L28-4 on `fix/feature-widget-report-on-leave`, client recovery
  (static, the 7.2 client; nothing for 079): entering another scene with a Geoculus hint shown
  sent no `WidgetReportReq`, and FEA-196's check expected one.
  - The only `is_clear_hint` sender (0x1490CCA60) walks the held hints and reports the one whose
    group and config match a gadget, then drops that hint locally (0x1490CCC90). Its one caller
    (0x1490CC9C0) runs from the map mark module's add of a gadget's own mark (0x14D636E80),
    reached when a gadget's mark list is set up (0x15443F2A0, 0x15443FAB0 and the rest). So the
    client clears a hint when the hinted Geoculus itself loads near the player and gets its map
    icon; nothing on a scene change reaches it. The earlier "on each scene entry" report (L17-4)
    was the hinted point loading again at an arrival beside it.
  - The resend at each scene entry does not suppress it: official 3.4's `onPostEnterSceneEvent`
    calls `notifyAllOneoffGatherPointDetectorData` the same way. No Open Shen code changes;
    FEA-196's check is reworded to walk up to the hinted Geoculus, not run.
- [11-30-2026] (02:50:00) `CAPTURE_ANIMAL` (FEA-195) built on `feat/watcher-kinds-assumed-answers`
  on the assumed answer to the first open question (061, 11-30 entry): the capture feeds
  player-watcher's `AnimalCaptured` after quest's `CaptureSucc`, and achievements 80127 to 80129,
  81182 and 81183 step on it. Tests written first and seen failing on a `todo!()` stub. In-game
  checks under FEA-195, not run.
- [11-30-2026] (05:13:32) On `feat/features-misc-gaps`: the light stone (FEA-204) built as designed
  under "The light stone": 017's `WidgetRow` reads its level arrays, open levels and optional cost,
  `light_stone.rs` its level, group, cap, charge and search settle, 069's `regional_play` its energy
  through the seam's `LightStoneLimit`, the seam's `widget/light_stone.rs` the quick use and the sky
  crystal search; the retcodes 1593 to 1595, 1597 and 1599 join 003's `retcodes!`. Official 3.4
  read: `widget_light_stone.cpp` and `light_stone_regional_play.cpp`; the defaults of the two fields
  every 7.2 row leaves out (`energyType` the light stone energy, `quickUseCostEnergy` 1) from
  `ConfigWidgetNew.h`. The feature-widget tests were seen failing on `todo!()` stubs first; the
  regional play and seam tests were written before their code but run only after it. In-game checks
  under FEA-204, not run.
- [11-30-2026] (05:54:52) On `feat/features-misc-gaps` (FEA-204, review): the sky crystal search
  keeps every height within `nearbyRadius`, as official's 3D distance check (the "above the avatar"
  filter dropped), and reads the held hint before the scene scripts; the seam's spend-then-search
  order gained two world tests and the charge test an energy-before-config case. FEA-204 carries a
  `partial:` tag for what raises the energy and the widget's ability group, and its first two
  in-game checks wait on that prerequisite. Tests for the search seen failing first.
- [12-01-2026] (17:40:00) The miracle ring (FEA-372) built on `feat/feature-activity-miracle-ring`
  as designed under "The miracle ring", from official 3.4's `player_miracle_ring_comp.cpp`,
  `miracle_ring_handler.cpp` and the gadget's `miracle_ring_comp.cpp`. Its quick use stays
  refused under the kind table's human ruling; the ring runs through its own requests. 017 reads the two miracle ring excels and the row's
  `createGadgetId`, 003 gains the 9201 to 9208 retcodes, `EQUIP_IS_LOCKED` and
  `ITEM_LIMIT_MIRACLE_RING_REWARD`, the save part is `feature-widget/miracle-ring`. Not built:
  the weapon `isCanFood` check (no 7.2 row values a weapon) and the extra drop roll official makes
  only for the ground drop's params. Tests seen failing on `todo!()` stubs first. In-game checks
  under FEA-372, not run.
- [12-01-2026] (18:26:32) Miracle ring review fixes on `feat/feature-activity-miracle-ring`: the
  owner losing sight of the ring takes it (official `onExitPlayerView`, through 040's
  `ViewHooks::exited`); leaving a scene that despawned the gadget first still clears the placed
  ring; a dying ring that is not the one placed leaves it alone; `check_food_equip` adds official's
  pre-value guid order (lock, then a weapon's `isCanFood`, a reliquary reaching its value lookup);
  `split_reward` fails the whole reward on an item type other than weapon, reliquary, virtual or
  material, and applies the add pack list to materials only. Official's worn check stays in the
  stock check after the value (`checkSubItemBatch`). Tests for the split and guid check seen
  failing on `todo!()` first. In-game checks under FEA-372, not run.
- [12-01-2026] Widget active check (`WidgetActiveExcelConfigData`, FEA-321 reworked), design:
  official 3.4 `commonCheckWidgetBeforeUse` ends in `WidgetBase::checkIsWidgetActive`, answering
  `WIDGET_NOT_ACTIVE` (1587): a `Resident` widget (`businessType`, absent is resident) always
  passes; an `Activity` one needs its active row, a current scene, and either its own scene or the
  row's guest flag (`KGFAOCOEDMO`), then any started gallery of the scene (`NAHGKIAMFIP`), region
  holding the player (`FNIHLIGOIIP`, `group,config;...`), scene (`KHCJDCKBJAD`) or city
  (`GHJKMJNFPMO`) of the row. Resources: `WidgetBusinessType`, `WidgetRow::business_type`,
  `WidgetActive` (official `rewriteConfig`: a region entry not of two numbers fails the load),
  `WidgetTables::active`. Feature-widget: `active::{WidgetPlace, WidgetPlaceRead, is_active}`,
  called from `check_usable` in place of the `Activity` kind stand-in (the kind's own use still
  answers not active, as its plays are not built); the seam installs `WidgetPlaceRead` (owner,
  scene, city of the current level 1 area, running galleries, regions holding the current
  avatar). Unit tests for the row reads, the place match and `check_usable`; the refusal itself
  is an in-game check. Not built: official's 1 s active check timer of a slotted activity widget
  and its `WidgetActiveChangeNotify` (`is_active` of the slot data). Tests seen failing first;
  the in-game check under FEA-321 is not run.
- [12-01-2026] (19:23:18) Widget active review fixes (FEA-321): the place reads a city only from
  a current area in the player's current scene, through feature-exploration's `city_of_area` (no
  city without that feature); `WidgetBusinessType` takes any other value as `Unknown`, which needs
  an active row as official treats every type but `Resident`. FEA-322 notes that the crystal
  widget 220049 is an activity widget, active only in scene 7. The business type test failed
  first.
- [12-01-2026] (22:51:29) On `feat/world-ability-regional-play-vars` (FEA-204): what raises the
  light stone energy is built (045's two var actions, 069's item use), so FEA-204's quick use
  checks run after `give 101713 3`. Two checks added under FEA-204 (the item and the charge
  point's action), not run.
- [12-02-2026] On `feat/feature-exploration-avatar-animal-capture` (FEA-385, QST-59, QST-286):
  Linnea's own net, design under Capture. Built in feature-widget rather than
  feature-exploration: the net's checks and loot are the capture widget's, over the action's
  tags. Not built: `AvatarLinneaSkillCaptureNotify` (no v72 message) and any login sync of the
  week's count; whether the 7.2 client sends the action as an ability invoke is a client recovery
  item on the as-Linnea checks, and the GM twin stands in for it. Tests seen failing on `todo!()`
  first. In-game checks under FEA-385, QST-59 and QST-286, not run.
- [12-02-2026] Review fixes on `feat/feature-exploration-avatar-animal-capture` (FEA-385): the
  limit, the catching avatar and the free quest animals come from the 7.2 const (`NetParam`), the
  wiki's constant is gone; the target must be in the sender's view; the count is checked before
  the roll; the group capture events are raised; the GM `widget catch` reports the refusal. Tests
  seen failing on `todo!()` first. In-game checks under FEA-385, not run.
- [12-02-2026] On `fix/proto-v72-capture-abyss-pari` (FEA-385): the 7.2 client sends
  `CaptureAnimalByAvatar` as an ability invoke (static, likely; 009 12-02), so the aimed shot
  check no longer waits on client recovery. `AvatarLinneaSkillCaptureNotify` is mapped on 5923
  with only its retcode read; the server does not send it yet.
- [12-02-2026] On `feat/player-quest-abyss-war-messages` (FEA-385): a catch refused for the
  week's spent nets sends `AvatarLinneaSkillCaptureNotify` with retcode 14780
  (`RET_SKILL_CAPTURE_OVER_LIMIT`, `avatar_net::SKILL_CAPTURE_OVER_LIMIT`; base `retcode.proto`
  lacks it), from `NetRefusal::notify`, so the aimed shot and the GM `widget catch` both send it;
  the other refusals send nothing, since the 7.2 client reads only that retcode. Whether official
  also sends the notify on a catch is not known (079 "Avatar net reset and refusal"). Test
  `only_the_spent_week_tells_the_client_its_over_limit_retcode`, seen failing on `todo!()` first.
  In-game check under FEA-385, not run.
- [12-02-2026] On `fix/game-small-followups` (FEA-385): no login sync of the week's count is
  built. The 7.2 client's `AvatarLinneaSkillCaptureNotify` handler reads only the retcode (009
  12-02), and no other message carries the count (Starlight's 7.0 protocol names it only on that
  notify, as `cur_week_capture_num`), so the client keeps no count a login send could fill.
  Whether official sends anything at login stays in 079 "Avatar net reset and refusal".
- [12-02-2026] On `feat/feature-widget-active-check` (FEA-321): official's 1 s active check of a
  slotted activity widget, design under Slots. One repeating timer per player stands in for
  official's timer per widget, re-armed on each slot change, so a check's phase can shift by under
  a second. `GetWidgetSlotRsp`, `AllWidgetDataNotify`, the co-op slot list and an attach's
  `WidgetSlotChangeNotify` now carry the check's flag in place of a fixed `is_active`. Tests seen
  failing on `todo!()` first. In-game check under FEA-321, not run.
- [12-03-2026] (00:08:08) Stale lines on `docs/stale-plan-lines-a21`, docs only: the stage 2 capture
  task is ticked, as each of its three sub-items is.
- [12-03-2026] `feat/feature-exploration-regional-play-timers` (FEA-204): the light stone's team
  SGVs and `Light_Stone_Play_TeamBuff_Widget` follow the slot, the play and the login, as designed
  under "The light stone". Tests written first and seen failing on `todo!()` stubs. In-game checks
  under FEA-204, not run.
- [12-03-2026] (02:45:00) On `feat/feature-widget-treasure-detector-entity` (FEA-205): the
  treasure map detector's play team entity and timer, as designed under the quick use effects.
  017's `WidgetRow` reads `gadgetDuration` (official `ConfigWidgetToyTreasureMapDetector`'s
  `gadget_duration`, the field the 11-28 sweep saw only as an offset; 1800 on 220013 and 220037).
  A find now sends the spots and the entity before the cooldown, as official. The player leaving
  the world stands in for official `onLogout`. Tests seen failing on `todo!()` first; the in-game
  check under FEA-205 not run.
- [12-03-2026] (17:55:00) On `feat/resources-client-runtime-recovery-12-03`, FEA-182 and
  FEA-201, client recovery (runtime read of the 7.2 client; nothing for 079):
  - The 7.2 client loads `ConfigWidgetNew` at start into one global manager's table, material to
    config object (132 rows, the pack's 104 among them). Every pack `$type` maps to exactly one
    runtime class and no class to two `$type`s, so a `$type` names a class. The class tree (base
    chains from the 7.2 dump) and the official 3.4 to 4.0 widget data's class per material name
    the classes: `CGFHBPBIJEB` `ConfigWidgetActivityGacha`, `CAFNKBOKIPM`
    `ConfigWidgetDigScanner`, `DIIICBCIHNK` `ConfigWidgetUseAttachAbilityTrigger`, `FAJAABMDEJF`
    `ConfigWidgetAranaraController`, `FLKLMICONBL` `ConfigWidgetFishing`, `GBOKAEILIOK`
    `ConfigWidgetRockBoardDetector`, `HFCFOMFPEFM` `ConfigWidgetToyCreateGadgetBase` (the class
    the abode, dig scanner, fireworks and rock board classes extend), `JPOOPJPKPOC`
    `ConfigWidgetToyBlessingCamera`, `MGNMPOBMBOD` `ConfigWidgetSorush` (official 4.0 name),
    `OGGDFHPOGDO` `ConfigWidgetFireworksLauncher`, `PMAMJFPOLLE` `ConfigWidgetToyOpenPage`.
    The tree agrees with 3.4 where both have the class: coin collect, crystal and hit tree extend
    the trigger class, capture extends the attach ability group class, the weather wizard the
    generator.
  - Correction: `BPNGHEGFPJL` (the lyres, 220025 and others) is a field-less subclass of
    `PMAMJFPOLLE`'s class, so it is `ConfigWidgetToyInstrument`, as official 3.4 names those
    materials, not `ConfigWidgetToyOpenPage`. Both kinds take the same use path. The pack's
    converted rows still say `ConfigWidgetToyOpenPage` (018's name map, reported).
  - Kinds: `Fishing` reads as `Background` (official `WidgetFishing` extends `WidgetBackground`
    and only changes its type index), which gives FEA-201 its background widget (220065).
    `BlessingCamera`, `Sorush` and `ToyCreateGadgetBase` itself have no widget the 3.4 server
    registers, so they stay without a kind, as official.
  - No name exists for 8 post-4.0 classes (the client's class names are obfuscated and no
    official data names them): `ACCDEIOPFLP`, `NECAEHECONI`, `GHHMNCEOPPN` and `DGKFGMOOFAJ`
    extend `ConfigWidgetUseAttachAbilityTrigger`; `CEGMHLEJAOJ`, `CPCPHFGKGMP` and
    `LAPLOKJKPAB` extend `ConfigWidgetToyCreateGadgetBase`; `PIFIPONNLFD` extends
    `ConfigWidgetBackground`; `IJBCBPNOOIB` extends the base class with one field of its own.
    They stay without a kind: the 3.4 server builds a widget only for an exact registered class.
  - The live pack now resolves 89 of 104 widgets. Tests seen failing first:
    `the_runtime_read_types_take_their_class_kind`,
    `a_class_that_builds_no_widget_has_no_kind` and the pack test
    `the_recovered_and_legacy_names_resolve_89_of_the_7_2_widgets`. In-game: FEA-201's check
    reworded for 220065, not run.
- [12-04-2026] (02:47:15) On `fix/game-sorush-and-airflow` (B-36, QST-171), client recovery by
  static read of the 7.2 client, no code change:
  - The 9655 sender (0x14CCB1A20) fills `sorush_info` (1214) from a param of kind 4: `pos` and
    `rot` from the param, `slot` from its uint32, plus three bools the param also carries (message
    instance offsets 0x28, 0x29, 0x2A). The maintainer-supplied 7.2 version dump lists only `pos`
    9, `rot` 12 and `slot` 5, so the bools' field numbers are not recovered. The same sender has a
    seventh oneof member at 3166 the dump also lacks.
  - The Sorush manager's use (0x1490E2500) sends that param with the bools at 0x28 and 0x29 clear
    and the one at 0x2A set to the negated caller flag; when a Sorush of the player is already out
    (0x1490E2400) it opens a confirm page instead, whose accept (0x14C748C10) sends the param with
    0x29 set and 0x2A from the page.
  - The `QuickUseWidgetRsp` handler (0x14CCB3720) has no Sorush branch: it reads the retcode
    (682, 686 and 1598 have their own toasts, any other nonzero one the generic retcode popup)
    and the material.
  - Leaving a Sorush is the client's own `VehicleInteractReq` (sender 0x14B328CE0: entity 2,
    `OUT`, seat 13, `is_need_destroy` 11), sent from the manager (0x1490E1AB0 keeps it,
    0x1490E1C00 destroys it). Boarding is an ability action (0x14A5C6AA0) that sends
    `VehicleInteractReq` `IN` for the vehicle entity the avatar holds, not the F prompt
    (0x14A34C470, the skiff's path). A console Sorush with no prompt is therefore expected.
  - On a `VehicleInteractRsp`-raised event with `OUT` for the local player the manager may move
    the avatar back to a stored spot (0x1490E2150).
  - The B-36 popup "-1-4302" is the client's generic popup for a reply with retcode -1 (also seen
    on `QuestDestroyNpcRsp`, 059 12-01). The gate trace has no reply with -1 to that player between
    02:17Z and 02:19:44Z, so its source stays unknown.
  - Not built: what the server creates for the request (the widget row names gadget 45002001,
    `distanceToAvatar` 1, `heightToAvatar` 2, `destroyDistance` 80) and whether the board action
    needs the vehicle to come from that request are not readable statically. The server keeps
    answering `INVALID_WIDGET_MATERIAL_ID` (220076 has no kind). QST-171's Sorush check names the
    runtime read that settles it.
- [12-05-2026] (09:03:30) On `fix/game-miracle-ring-reward` (B-55): the charged ring dies through
  its `KillSelf` ability, whose queued leave despawned it ahead of the death pipeline's `OnDie`, so
  `ring_died` never ran (no reward, no drop result, the ring left placed). Fixed in world-gadget's
  `kill_self.rs` (045 Progress 12-05); the view-exit and scene teardown destroys are unchanged.
  The regression is pinned by world-gadget's `kill_self` tests: the game crate cannot run the
  `KillSelf` action, so its ring tests reach the reward through `die_by_script` (which passed
  before the fix too) and check a view-exit destroy grants nothing. The FEA-372 finish check
  keeps its FAIL line until it is run in-game.
- [12-05-2026] On `fix/feature-widget-toy-crystal-energy` (FEA-322): the crystal toy's quick use
  spends its `energyCost` from its `meterType` meter as official `WidgetToyCrystal::onQuickUse`
  does, after the slot, active and cooldown checks and before its group starts; a short meter
  answers `WIDGET_TOY_CRYSTAL_ENERGY_NOT_ENOUGH` (1598, added to 003's list) and starts no group.
  017's `WidgetRow` reads `energyCost` and `meterType`. A `set_var` refusal (no held play owns
  the meter) answers 1598 too, as official's `strictSubVarValue` returns `setVarValue`'s failure.
  The crystal's ability group rides the quick-use slot as the attach ability trigger it extends
  in official 3.4.
- [12-06-2026] (10:55:31) Client recovery, the widget rows the pack lacks: a passive runtime read
  of the 7.2 client's widget config map lists 132 widgets, the pack 105, so 27 are missing:
  200005 to 200007, 220114 to 220118, 220120 to 220132 and 220134 to 220139 (220133 is already in
  the pack). Every field of each, the runtime class and the pack `$type` its class shares, was
  read for the pack tooling to add. Kinds: 200007 `ConfigWidgetToyGadgetBuilder`; 220114
  `ConfigWidgetToyCamera`; 220115, 220120 and 220137 `ConfigWidgetToyAbilityGroupGenerator`;
  220116, 220117 and 220129 `ConfigWidgetToyOpenPage`; 220118 and 220139
  `ConfigWidgetToyTakePhoto`; 220122, 220128 and 220135 `ConfigWidgetScanCamera`; 220127
  `ConfigWidgetToyAnchorPoint`; 220121 and 220138 share a class with a pack row, as do 220124 to
  220126, 220131 and 220134. Six classes have no pack peer, so their `$type` is still unknown:
  200005 and 200006 (one class), 220123, 220130, 220132 and 220136.
  - The 7.2 cooldown groups add 46 to 51 (`coolDownSuccess` 5, 5, 120, 60, 5 and 5); group 1 is
    120 in the client against the pack's 300.
  - Pack rows that differ from the client: 220106 sits in cooldown group 46, not 24, and 220133
    carries `allowCityId` 8, which its pack row lacks.
- [12-06-2026] (11:42:24) On `fix/feature-widget-refusal-toast` (A-41, FEA-322), no code change:
  the crystal's 1598 toast opened empty in-game. Official 3.4 answers the short meter with 1598
  and sets only the retcode and the material, as the server does. The 7.2 `QuickUseWidgetRsp`
  handler toasts 1598 on its own, like 682 and 686, but only those two have a `Ret` row in
  `ManualTextMapConfigData`; `RetWidgetToyCrystalEnergyNotEnough` has none, in 7.2 or in 3.x's
  data, so the toast has no text. FEA-322's check now expects the empty toast.
- [12-06-2026] `feat/feature-activity-partials` (FEA-360): audit only. The quick hit tree's roll
  (`roll_drop`) and grant already run under `ITEM_LIMIT_HIT_TREE_DROP`, official's
  `getWidgetQuickHitTreeOutput` reason, since 055's output limits landed, so that part of the
  partial is closed; the talent extra drop stays open.
- [12-06-2026] (19:53:25) Client recovery on `feat/client-recovery-partials` (FEA-191, PRO-104,
  FEA-183): the 7.2 cooldown pair list reader (0x15187F5E0, called by the 29928 handler and the
  1743 handler 0x14CCB0880) looks each pair's key up in a typed id dictionary, skipping a miss,
  and sets that entry's cooldown group to the value times 1000; `Uint32Pair` keeps `value` before
  `key` in the client class, so the key is the material. `anchor::usable_time_list` now sends the
  material's pair alone (test
  `the_cooldown_list_keys_the_next_use_by_the_waypoint_material_alone`, seen failing first). The
  1743 handler hands `material_id_list` (1931) and the uint32 at 340 to the quick slot setter
  (0x150EDF4D0) that the quick slot list reply handler (0x14CCAFBF0) feeds its list and
  `EHHHNEBOJIL`, so `AllWidgetDataNotify.EHHHNEBOJIL` is mapped at 340 and the relogged
  wheel gets `quick_list_extra` back.
- [12-24-2026] (07:00:00) On `fix/placed-widgets`: `ToyCreateGadgetBase` is a gadget creator now, against
  the 12-03 entry. The 7.3 client's placing widget (`DJBKOLMFNLM`, 0x14B58E5F0) takes any config of that
  class or one under it; the 3.4 server's missing widget says nothing about these later items. So 220098
  (`EIDINCDAEMB`, a subclass with no field), 220106, 220121 and 220138 are placed as the teapot is.
  220088 stays without a kind: its `doBagType` is `None`. In-game: FEA-189.
- [12-27-2026] (03:10:00) On `feat/server-0115`, FEA-437: Sorush's widget is usable. Static read of the 7.3
  client:
  - The widget's use (0x14882ED10) sends `sorush_info` with `pos` and `rot`, 1 m before and 2 m above
    the avatar, slot 0 and `is_enter_vehicle`. Corrects 12-04: the client sends no
    `VehicleInteractReq` `IN` for her, the server makes the vehicle and seats the player with its
    `VehicleInteractRsp`.
  - On her the same button asks to get off with `is_destroy_vehicle`. Near the place of boarding a page
    fades the screen (0x14FC6C370) and asks with `is_can_shot_transfer` too; the client then moves the
    avatar back itself, to the `enter_pos` and `enter_rot` of the boarding reply, so for her these
    hold the avatar's place and not the vehicle's. The exits come with `USE_WIDGET_TP` and
    `USE_WIDGET_NOT_TP`.
  - Both uses start cooldown group 36: no use follows another within 3 s.
  - She flies in the level 1 areas 30 and 31 of scene 3 and in the three `DUNGEON_SORUSH_PLOT`
    dungeons, the one type the client's widget rows let her into. No table names the areas for her, so
    `widgets/sorush.rs` does. An active row in the pack still wins.
  - Her ability group, on the team while she is slotted, shows her beside the avatar and greys her
    out in a fight. A pack without `DynamicAbility_Toys_Sorush` only lacks that.
  - `SorushWidgetData.is_need_destroy` turns on the client's leash (0x14882E250): a mark at the place of
    boarding and a warning on the way to the row's `destroyDistance` of 80 m. When the official
    server sets it is unknown, so it stays off and nothing binds her to that place.
  - `is_destroy_vehicle` clear, or `VehicleInteractReq.is_need_destroy`, leaves her there without her rider:
    her held skill gets off that way and sends its waves on. She goes with the next call, with her
    owner's scene or once the owner loses sight of her, which is past `destroyDistance`.
  - Ending the flight outside her area and with the widget put away is our choice.
- [12-27-2026] (06:15:00) On `feat/server-0116`, FEA-416, FEA-182, FEA-201: three gadgets of Fontaine do
  something. Static read of the 7.3 client:
  - Wind generator 220089 (`NOAMDEHLMDJ`): a plain quick use, sent only while gliding, whose success
    triggers `Activity_WindFieldItem` on the client. It is an attach ability trigger.
  - Zoom lens 220093 (`PIFIPONNLFD`): both its buttons send `ChangeWidgetBackgroundActiveStateReq`. It is
    a background widget. A background widget left on now gets its group back when the player spawns.
  - Crystalfly Trap 220088 (`NBCLJEHMLFN`): the bag sends `WidgetDoBagReq` with the creator param and
    `CREATE`. Corrects 12-24. The client opens the trap's page from the state
    `WispCageDataNotify` gives: 1 takes ore, 2 says it is not finished, 3 asks for the reward.
    The gadget shows 201 while it runs, 202 when full and 0 again once its cores are taken; it stays
    and takes ore again. The page checks 30 ores (`WispCageExcelConfigData`, 10 energy each, 300
    needed), ore past that is not taken, the time is `CONST_VALUE_WISP_CAGE_COLLECT_TIME`, and the
    reward is its drop row's preview, as the pack has no drop 21210000 and the preview's count is
    fixed.
  - The 7.2 protocol has no known `WispCageTakeRewardReq` or `WispCageDiscardReq`, so placing and
    feeding are `FEATURE_CLOSED` for that client. A trap filled on 7.3 waits for the next 7.3 login.
  - The trap has its own save part, `feature-widget/wisp-cage`: an older server keeps a part it
    doesn't know, but drops the unknown fields of one it does.
  - The use of `CONST_VALUE_WISP_CAGE_USE_CD` and what `WispCageClosePageReq` is for are unknown.
  - The glasses 220133 open their page alone and need nothing. No use on the server, all of past
    events: the Xiao Lanterns 200005 and 200006, the camera 220019, the compass 220080, the
    Joyspars 220082 and 220083, the letters 220099 and 220100, the mirrors 220085 and 220113 and the
    imaging device 220114.
