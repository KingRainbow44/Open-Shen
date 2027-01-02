# Human - World Gadget

"World / player / features"

"Official model"

"Pure logic, outbox + events"

"One entity, components from both sides"

"World first"

"Own resource pack repo"

- Gadget states missing from 3.4: "Recover from client if possible. Use Grasscutter's values as a
  fallback. Verify in-game."
- Interaction distance: "Client-sided value. Recover from client. (I think the interaction
  distance is 8m, so use this as a default)"

---

# Agent - World Gadget

## Scope

Builds the gadget half of `crates/open-shen-world-gadget`: the gadget entity kind, its core
components and state machine, the classification of every official gadget component, the
interaction flow behind `GadgetInteractReq` (check, outcome, cost and reward through a 032
transaction), chests, world drops and pickup, gather points and their respawn, worktops and
options, platforms on routes, avatar and monster weapon gadgets, gadgets created by clients
(`EvtCreateGadgetNotify`), and the persisted gadget parts of a group.

Left to other plans: the monster and NPC kinds in the same crate (`049_WORLD_MONSTER_NPC`); what
spawns a group member and when (`046_WORLD_GROUP`, which calls the builders registered here);
paying costs and granting items (player-core through the seam, `032_GAME_SEAM`, `055_PLAYER_ITEM`);
gadget HP and fight properties (`042_WORLD_COMBAT_PROPS`); abilities on gadgets (`044`, `045`);
gadgets owned by plays and activities (`051_WORLD_PLAY`, feature plans); home gadgets (`052`).

## Depends on

- `046_WORLD_GROUP`: `FromGroup`, `GroupMembers`, `MemberKind`, `MemberBuilders`, `SpawnSpec`,
  `SpawnSource`, `RemoveMode`, `raise`, `GroupEvent`, `GroupTarget`, `EventType`,
  `on_member_died`, `DeathKind`, `GroupRecords`, `ScriptVm`, `SANDBOX_TABLES`.
- `019_LUA`: `GadgetScript`, `ConstTable`, `ChunkKey::Gadget`, `TableReader`.
- `020_ECS_CORE`: `Outbox`, `Recipient`, `emit`, `Event`, `Timers`, `WorldRng`, `GameData`,
  `PlayerIndex`, `Equipment`, `EquipSummary`, `Avatar`, `ChildOf`, `Registrar::persist`.
- `021_ECS_PERSIST_MOVE`: `PersistEntry`, `PersistScope::Group`, `SaveCx`, `DirtyCx`.
- `017_RESOURCES_TABLES`: `GadgetRow`, `GatherRow`, `GadgetInteractRow`, `MaterialRow`
  (`gadgetId` for drop appearance), `drop::roll`, `reward::items`; new rows listed under Data.
- `003_TYPES`: `GadgetId`, `ItemId`, `ItemCount`, `DropId`, `RewardId`, `ConfigId`, `EntityId`,
  `EntityCategory`, `Uid`, `PeerId`, `Guid`, `Retcode`, `Vec3`. This plan adds to 003's retcode
  list the base names it uses: `ENTITY_NOT_EXIST`, `DISTANCE_LONG`, `GADGET_NOT_INTERACTIVE`,
  `GADGET_NOT_GATHERABLE`, `CHEST_IS_LOCKED`, `WORKTOP_OPTION_NOT_EXIST`,
  `GADGET_INTERACT_COND_NOT_MEET`, `MP_NOT_IN_MY_WORLD`.
- `039_WORLD_SCENE_CORE`: `InScene { scene, id }`, `Transform`, `SceneRoot`, `WorldState.owner`,
  `spawn_entities(world, Vec<(Option<Entity>, SpawnSpec)>, VisionContext)`, `despawn_entities`,
  `spawn_entities_except`, `despawn_entities_except`, `SpawnSpec { scene, category, transform,
  visibility, authority, id }`, `SpawnId::{Allocate, FromClient, Reserved}`, `VisionContext { kind:
  VisionType, param }`, `AuthorityRule`, `InfoHooks::entity`, `SceneLayouts`, `players_in_scene`.
- `040_WORLD_SCENE_AOI`: `Visibility::{Range, OwnerOnly { uid, level }}`, `VisionLevel`,
  `viewers_of`, `GroupVisionType`.
- `055_PLAYER_ITEM` (through the seam): `check_loose` and `grant` for world pickups.
- `057_PLAYER_TEAM_PROGRESS` (through the seam): `dungeon_records::is_weekly_boss_chest`,
  `WeeklyBossRules`, `weekly_boss_cost`.
- `041_WORLD_SCENE_ENTER`: `OnField { slot, weapon_id }`, `CurrentAvatar`, `in_own_main_world`.
- `042_WORLD_COMBAT_PROPS`: `CreatureLevel(pub u32)` on creatures, `FightProps` inserted by
  `init_gadget_props(world, entity, &GadgetRow, level, creator)`, `CombatSet::Recalc`; 043's event
  `CreatureDied { entity, scene, killer, killer_entity, reason, attack_tag }`.
- `044_WORLD_ABILITY_RUNTIME` and `045_WORLD_ABILITY_ACTIONS`: `Executors`, `ActionCtx`,
  `MixinCtx`, `MixinHooks`, `ActionKind`, `MixinKind`, `ConfigAction`, `ConfigMixin`,
  `ExecError`, `owner_killed`, `init_creature_abilities`, `AbilitySet`.
- `049_WORLD_MONSTER_NPC` (same crate): `SpawnLevelOverride` on a scene.
- `022_SERVER_FACADE`: the `[game.world.drop]` config section (`max_split_count`).
- `003_TYPES`: `EntityId::is_client_allocated(mark)`, given the sender's version mark,
  `open_shen_proto::client_entity_mark(name)` (008), an any-bit mask over the client's peer field;
  `ENTITY_CLIENT_MARK`, the common mark, when the sender's version is unknown.
- `020_ECS_CORE`: `ProtocolVersion` on the player, the session's manifest version name, written by
  031's login from 013's `TunnelSessionOpen.protocol_version`.

## Design

### Module layout

```
crates/open-shen-world-gadget/src/
  lib.rs           PLUGIN, init_world (MemberBuilders, GADGET_STATE table)
  consts.rs        GadgetState, GadgetType, GadgetBornType, constant tables
  gadget.rs        Gadget, GadgetStateComp, Interactable, TalkState, spawn_gadget, scene info
  state.rs         set_state, set_interactable, revert_to_script
  interact/mod.rs  InteractOp, InteractPlan, InteractReward, InteractCost, plan, apply
  interact/check.rs  shared checks (visibility, distance, guest, oneoff)
  chest.rs         Chest component, chest plan and apply
  gather.rs        Gather component, gather plan and apply, respawn pass
  trifle.rs        Trifle (world drop item), spawn_world_drops, pickup, expiry
  worktop.rs       Worktop, set_options, del_option, SelectWorktopOptionReq
  env_animal.rs    EnvAnimal (official GadgetEnvAnimalComp): catch, far-away and timed disappear
  view.rs          View (official GadgetViewComp), SceneryViewed, view
  platform.rs      Platform, route start, stop, change; route data
  route.rs         SimRoute and the official scene route simulation
  gear.rs          Gear (official GearComp), gear_value, set_gear_value
  weapon.rs        WeaponGadget, sync_field_weapons (avatar weapon entities)
  client.rs        ClientGadget, EvtCreateGadgetNotify, EvtDestroyGadgetNotify, owner cleanup
  vehicle.rs       Vehicle (official GadgetVehicleComp), player vehicles, VehicleInteractReq
  death.rs         gadget death pipeline
  ability.rs       045 action executors and mixin hooks for gadget kinds
  persist.rs       GADGET_PARTS entry and payloads
  error.rs         GadgetError, SpawnError
  monster/, npc/   049
```

### Constants

```rust
pub const GADGET_STATE: ConstTable;   // values below
pub const GADGET_BORN_TYPE: ConstTable;   // NONE 0, GROUND 6: all official 3.4 binds
pub const ROUTE_TYPE: ConstTable;     // OneWay 0, Reciprocate 1, Loop 2 (official 3.4)
```

`GadgetState` values: official 3.4 table `Default` 0, `GatherDrop` 1, `ChestLocked` 101,
`ChestOpened` 102, `ChestTrap` 103, `ChestBramble` 104, `ChestFrozen` 105, `ChestRock` 106,
`ExcitedState` 200, `GearStart` 201, `GearStop` 202, `DestroyState` 300, `CrystalExplode` 303,
`CrystalDrain` 304, `StatueActive` 401. The 7.1-era scripts also use `GearAction1` 203,
`GearAction2` 204, `CrystalResonate1` 301, `CrystalResonate2` 302, `Action01` 901, `Action02` 902,
`Action03` 903, absent from the 3.4 table. Their 7.2 values are recovered from the 7.2 client by
client analysis of its gadget state enum, which carries every member above with the same value
(Grasscutter's table agrees). That enum also has `Ousia` 501, `Pneuma` 502, `LockOusia` 511 and
`LockPneuma` 512. No 7.2 script names them (`GadgetState.Ousia` etc.), so they are not listed,
but 67 group files spawn gadgets with a raw `state = 501` or `502` (one is scene 3 group 133402495),
which pass through as a `u32`; 511 and 512 appear nowhere. Each value is still verified in-game
on a gear puzzle.
Any other member reads as `UNKNOWN_CONSTANT` (019). States stay a plain `u32` on the wire and in
components: scripts set arbitrary numbers and the client animates them.

### Classification of the official gadget components

Attachment follows official `EntityMgr::addGadgetComp`: by `interactId`, `route_id`, gather
config, ability-gadget parameters, then by the excel `type`. Each row: official component,
attached for, Open Shen milestone and owner.

- `GadgetInteractComp`, any gadget with `interact_id` (`GadgetInteractExcelConfigData`): M2, here.
- `ChestComp`, type `Chest`: M2, here. `BossChestComp`, chest with `boss_chest`: M3, here (resin
  cost through 032). `BlossomChestComp`, `is_blossom_chest`: M8, here (`blossom_chest.rs`, built
  as designed under 069's "The blossom chest"), scheduling in `069_FEATURE_EXPLORATION`.
- `GatherComp`, gather gadgets (`GatherObject`, `point_type`): M2, here.
- `WorktopComp`, type `Worktop`, also on `SealGadget` and `CoinCollectLevelGadget`: M2, here.
- `PlatformComp`, a script `is_use_point_array` gadget or excel type `Platform`: M2, here.
- `GearComp`, type `Gear`: M2, here (`gear.rs`: the start and stop values 053's gear calls read).
- `TrifleComp`, world drop items (`DropItem`): M3, here.
- `GadgetClientComp`, gadgets created by `EvtCreateGadgetNotify`: M3, here.
- `GadgetAbilityComp`, server-created ability gadgets: M3, here with 044.
- `CrystalComp`, type `ElemCrystal`: M3, here (energy through 042).
- `GadgetGeneralRewardComp`, type `GeneralRewardPoint` (world boss rewards): M3, here.
- `StatueComp`, type `RewardStatue` (domain reward): M7, here, settle in 050.
- `QuestGadgetComp`, type `QuestGadget`: M5, here, quest hooks through the seam.
- `UIInteractComp`, type `UIInteractGadget`: M5, here.
- `GadgetViewComp`, type `ViewPoint`: M5, here (`view.rs`); official adds no exploration progress.
- `GadgetEnvAnimalComp`, type `EnvAnimal`: M2 (human, 2026-11-19), here (`env_animal.rs`).
- `GadgetVehicleComp`, type `Vehicle`: M8, here.
- `MassiveEntity` (non-component): M8, here.
- `WeaponGadget`, `AvatarWeaponGadget`, `MonsterWeaponGadget` (non-component entity classes):
  M1 for avatar weapons (avatar appear carries the weapon entity), M2 for monster weapons, here.
- `GadgetSealComp` and its three seal battles, `GadgetPlayComp` and `GadgetCruciblePlay`,
  `MpPlayRewardComp` (type `MpPlayRewardPoint`): M8, `051_WORLD_PLAY`.
- `HomeGatherComp`: `052_WORLD_HOME`.
- `OfferingComp` (type `OfferingGadget`), `DeshretObeliskComp`: M8, component here, progress in
  `069_FEATURE_EXPLORATION`. `Offering` holds the script's `offering_config.offering_id` and fills
  the appear's `offering_info`, which the 7.2 client needs to redraw an open offering panel;
  most post-3.4 groups lack the key (079#offering-gadget-ids). Official 3.4 drops a gadget whose
  offering id is invalid; ours still appears, with no `Offering` and no `offering_info`.
- `MiracleRingComp`, `WidgetGadgetComp` (type `WidgetGadget`): M8, component here, owner
  `072_FEATURE_WIDGET`.
- `FishPoolComp` (type `FishPool`) and `MonsterFishComp`: M8, here ("Fish pools"); the player
  half of the rules in `069_FEATURE_EXPLORATION`'s `fishing` and the seam.
- `CustomGadgetComp`, `FoundationComp`, `EchoShellComp`, `ScreenComp`, `NightCrowComp`,
  `RoguelikeOperatorComp`, `ActivityInteractComp`, `CoinCollectOperatorComp`: M8+, component
  here, rules in `062_FEATURE_ACTIVITY` or the activity's plan.

A gadget whose type has no built component spawns as a plain gadget (state, appear, die), so
the client still sees it; interacting with it returns `Retcode::GADGET_INTERACT_COND_NOT_MEET`.

`SceneGadgetInfo.gadget_type` carries the official 3.4 `ConfigEntityType` code of the excel type
(`AOE` 5, `Chest` 26, `Worktop` 30, `DangerZone` 55 to `CoinCollectLevelGadget` 72). The types 3.4
lacks carry the 7.2 client's entity type codes, recovered from it: `UgcSpecialGadget` 73,
`UgcTowerLevelUpGadget` 74, `JourneyGearOperatorGadget` 75, `CurveMoveGadget` 76 (226 rows),
`MagnetPlant` 77 (no 7.2 row) and `BrokenIce` 78. The client keeps 3.4's codes for every other
type.

### Gadget core (`gadget.rs`)

```rust
#[derive(Component, Clone, Debug)]
pub struct Gadget {
    pub gadget_id: GadgetId,
    pub kind: GadgetType,          // excel `type`
    pub born: GadgetBornType,
    pub owner: Option<Entity>,     // owner_entity_id
    pub prop_owner: Option<Entity>,
    pub script: Option<Arc<GadgetScript>>,   // group gadgets only
    pub mark_flag: u32,
    pub interact_id: Option<u32>,
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct GadgetStateComp(pub u32);

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interactable { Enabled, Disabled }

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TalkState(pub u32);

pub struct GadgetSpawn {
    pub scene: Entity, pub gadget_id: GadgetId, pub pos: Vec3, pub rot: Vec3, pub level: u32,
    pub born: GadgetBornType, pub state: u32, pub interact: Interactable,
    pub owner: Option<Entity>, pub script: Option<Arc<GadgetScript>>,
}

pub fn spawn_gadget(world: &mut World, spawn: GadgetSpawn) -> Result<Entity, SpawnError>;
/// Item effect `SpawnGadget` (032): at the player's current avatar, owned by that player.
pub fn spawn_at_avatar(world: &mut World, player: Entity, gadget_id: GadgetId)
    -> Result<Entity, SpawnError>;
pub fn scene_gadget_info(world: &World, gadget: Entity) -> Option<SceneGadgetInfo>;
```

`spawn_gadget`:

1. `GadgetRow` must exist (`SpawnError::UnknownGadget`). A script gadget whose
   `GadgetPropExcelConfigData` row has no curve at its level is refused
   (`SpawnError::NoGadgetCurve`, official `Gadget::init` failing in `assignProp`).
2. Spawn the entity with `Gadget`, `GadgetStateComp`, `Interactable`, `CreatureLevel` and the
   kind component from the classification above.
3. `spawn_entities(world, vec![(Some(entity), SpawnSpec { scene, category: Gadget, transform,
   visibility: Visibility::Range(level), authority: AuthorityRule::Viewer, id:
   SpawnId::Allocate })], VisionContext { kind: VISION_BORN, param: 0 })`: 039 allocates the id,
   inserts `InScene` and sends the appear batch. For a group gadget, `level` is the script's
   `vision_level` when set, else the level of the script's own `gadget_id` row, Normal without
   one (official `Gadget::init` through `GadgetScriptConfig::getVisionLevel`). Otherwise it is
   `VisionLevel::from_name` of `row.vision_level`, the name string 017 declares, Normal when it
   is empty.
   `VISION_LEVEL_HALF_REMOTE` (64 7.2 rows) is a level 040's `VisionLevel` lacks, so `from_name`
   gives `None` for those gadgets; until it is recovered (046's Tasks) they take 046's
   configurable `GroupLoadConfig::half_remote_level` (default Normal) here too. An `Err` despawns
   the entity again (`SpawnError::NoEntityId`).
4. Fight properties through 042 when the gadget config has HP; abilities through 044's
   `init_creature_abilities`.

`init_world` registers `scene_gadget_info` (and 049's monster and NPC info builders) in 039's
`InfoHooks::entity`, so appear notifies carry it.

The group builder (`MemberBuilders::spawn`, registered in `init_world`) turns a `GadgetScript`
into a `GadgetSpawn`: `state` from the script (absent is `Default`), `interact` from
`is_enable_interact` (019 reads absent as true; a gather row with `initDisableInteract` starts
disabled either way, as official `GatherComp::initByConfig` runs after the script flag),
inserts 040's `GroupVisionType(spec.vision_type)` before step 3 when it is non-zero. Over the
script start it takes the group's saved part (persist below), so the part reaches only the
first spawn after load, then a chest recorded in `opened_chests` (`ChestOpened`, disabled), all
before step 3 so the appear already carries them; then it raises
`GADGET_CREATE { param1: config_id, param2: gadget_id, source_eid }` to the group.

`MemberBuilders::remove` despawns with `VISION_MISS` (`Silent`) or with `VISION_DIE` (`Kill`).
A kill records the death and raises `ANY_GADGET_DIE` only for a gadget `killable` accepts, none
before 042: official KillGroupEntity gives a `LIFE_NONE` gadget only the `VISION_DIE` call, and
`onGroupGadgetDieEvent` runs from `Gadget::onDie` alone. No drops either way.
`MemberBuilders::killable` answers true for a gadget until it is dead, with or without HP, so 046's
`RemoveMode::KillIfAlive` kills it; it answers true for 049's monsters and false for NPCs. One kind
differs in the 7.3 game: the quest guide marker 70300203 (`SceneObj_Quest_QuestGuide_Position`, group
133308287) only leaves, with no death. Nothing in its row or config sets it apart and no script waits
for its death, so it dies here like the rest.

`scene_gadget_info` fills `gadget_id`, `group_id`, `config_id`, `owner_entity_id`,
`born_type`, `gadget_state`, `gadget_type` (excel type code), `gadget_talk_state` (`TalkState`,
the script's `talk_state` at spawn, as official `createGadget`), `is_enable_interact`, `interact_id`,
`mark_flag`, `draft_id` (the script's, kept as `DraftBoard`), `prop_owner_entity_id`,
`authority_peer_id`, and the `content` oneof from the kind
component: `trifle_item`, `gather_gadget { item_id, is_forbid_guest }`, `worktop { option_list,
is_guest_can_operate }`, `client_gadget`; `platform` from `Platform`. It also gives the
entity an `EntityAuthorityInfo.ability_info`, as official `Creature::toClient` always does,
defaulting it to empty only when no other hook filled it, so 044's hook keeps its sync state in
either registration order: the bramble, frozen and rock chests (states 104 to 106) turn
their prompt off only through a gadget ability (`AttachToGadgetStateMixin` adding
`EnableGadgetInteeMp`), and without the block the 7.2 client showed their prompt.

### State machine (`state.rs`)

```rust
pub fn set_state(world: &mut World, gadget: Entity, state: u32) -> Result<(), GadgetError>;
pub fn set_interactable(world: &mut World, gadget: Entity, value: Interactable)
    -> Result<(), GadgetError>;
pub fn revert_to_script(world: &mut World, gadget: Entity, script: &GadgetScript);
/// Official `setGadgetTalkState`: `GadgetTalkChangeNotify` to the viewers on a change only.
pub fn set_talk_state(world: &mut World, gadget: Entity, talk: u32) -> Result<(), GadgetError>;
/// Official `setState(state, is_update_start_time = true)`: the same state still restarts the clock.
pub fn reset_state(world: &mut World, gadget: Entity, state: u32) -> Result<(), GadgetError>;
pub fn state_begin_time(world: &World, gadget: Entity) -> Option<u32>;
```

State begin time (official `Gadget::state_begin_time_`, `GetGadgetStateBeginTime`): a
`StateBeginTime(u32)` component in unix seconds of the `WallClock`, as official
`TimeUtils::getNow`. `spawn_gadget` and `spawn_world_drops` write it (official `Gadget::init`
runs `setState(state, is_update_start_time = true)`, and `GearComp::init` writes it again); every
state change writes it whatever the caller (official writes it on any change); `reset_state` also
writes it when the state is unchanged, and sends nothing then. Official saves it nowhere, so a
gadget loaded from its saved part starts its clock at the spawn.

- Setting the current state is a no-op: no notify, no event (official `tryTriggerStateChangeEvent`
  fires on change only).
- On change: write the component and the state begin time, send `GadgetStateNotify {
  gadget_entity_id, gadget_state, is_enable_interact }` to the gadget's viewers, then raise `GADGET_STATE_CHANGE { param1: new,
  param2: config_id, param3: old, source_eid }` to its group (Grasscutter and AstaPS pass state and
  config id in that order; `param3` is agent), then emit `GadgetStateChanged`.
- `set_interactable` sends the same notify with the unchanged state.
- `revert_to_script` (046's `revert` builder, used by suite refresh) refuses, so 046 rebuilds
  the gadget, unless official `revertInitState` would accept: only a gear, a common chest or a
  gadget with no official comp (no nonzero `interact_id`, platform, script `point_type` or
  crucible play) reverts in place. It sets the script state and the script's
  `is_enable_interact` alone (official `revertInitState` never reruns `GatherComp::initByConfig`)
  and drops the group's saved parts (official `cleanBin`). A worktop, a platform or a gather
  point is rebuilt, so it comes back with its script options, stopped at its script spot or with
  its gather row's interact flag. A chest recorded in `opened_chests` stays `ChestOpened` and
  disabled, so a kept refresh never reopens it; 046's `clean` clears the records first, so under
  `ChestRecords::Clear` a kept chest closes again.
- State meaning the server enforces: a chest opens only from `Default` (official
  `ChestComp::interactCheck`), `ChestLocked` answers `Retcode::CHEST_IS_LOCKED`; everything else
  is the script's business.

### Interaction (`interact/`)

Handled by 032's `GadgetInteractReq` transaction; this module supplies its check and act halves.

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InteractOp { Start, Finish }              // InterOpType

/// InteractType, client codes; M2 has these, `PickItem` and the rest join with their kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InteractKind { Consume, Gather, OpenChest, EnvAnimal, GadgetEnvAnimal }
// Consume: only the interact row drives it, answers CONSUME (5), official
// `GadgetInteractComp::getInteractType`; EnvAnimal (049's monsters) answers NONE,
// GadgetEnvAnimal answers ENV_ANIMAL (13), official `GadgetEnvAnimalComp::getInteractType`

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InteractCost { pub items: Vec<ItemCount> }    // resin is item 106 (agent)

/// `Reward(RewardId)` joins with general rewards (M3), `ItemLimit::Monster` with 049.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InteractReward { None, Drop { drop: DropId, count: u32, owner_items: ItemLimit },
                          Items { items: Vec<ItemCount>, limit: ItemLimit } }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemLimit { None, Chest, Blossom(ItemLimitType), Gather, EnvAnimal }
impl InteractReward {
    /// The seam's `ActionReason::limited` code: `GATHER`, `ENV_ANIMAL`, a blossom's own;
    /// `Chest` and `None` give `NONE` until a chest's own code is built (055 output caps).
    pub const fn item_limit(&self) -> ItemLimitType;
    /// The fixed lines of `Items`; empty for `None` and a `Drop`, whose roll is the seam's.
    pub fn items(&self) -> &[ItemCount];
}

#[derive(Debug)]
pub struct InteractPlan {
    pub uid: Uid,
    pub gadget: Entity,
    pub gadget_id: GadgetId,
    pub kind: InteractKind,
    pub op: InteractOp,
    pub cost: Option<InteractCost>,
    pub reward: InteractReward,
    pub effect: InteractEffect,
}

/// `PickUp` joins with trifles (M3).
#[derive(Debug, PartialEq)]
pub enum InteractEffect {
    None,                                   // a Start op, or a pure acknowledgement
    SetState(u32),                          // the row's STATE action; interactability untouched
    OpenChest,
    Gather,
    Capture,                                // 049's env animal, or a gadget env animal
}

pub struct InteractApplied { pub drop_pos: Vec3, pub scene: Entity }

/// Interaction distance limits, read once from `ConstValues` (017).
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct InteractDistance { pub log_m: f32, pub reject_m: f32, pub reject_log_every: Duration }

/// `[game.world.interact_log]`, the log-only branch's throttle; official values are not in 3.4.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct InteractLogLimit { pub interval: Duration, pub limit: u32, pub min_count: u32 }

/// Runtime only, per player: the two official beyond-distance log aggregates.
#[derive(Component, Debug, Default)]
pub struct InteractLogRecord { pub beyond_reject: Option<DistanceLog>,
                               pub beyond_log: Option<DistanceLog>,
                               pub last_reject_flush: Option<UnixMillis>,
                               pub window_start: UnixMillis, pub window_count: u32 }
pub struct DistanceLog { pub min_m: f32, pub max_m: f32, pub check_m: f32, pub count: u32,
                         pub first_at: UnixMillis }

/// `reject_m` when `CONST_VALUE_DISTANCE_CHECK` is missing or unreadable.
pub const INTERACT_REJECT_FALLBACK_M: f32 = 50.0;

pub fn plan(world: &World, player: Entity, gadget_entity_id: EntityId, op: InteractOp)
    -> Result<InteractPlan, Retcode>;
pub fn apply(world: &mut World, plan: InteractPlan) -> InteractApplied;
```

`plan` runs on `&World` and changes nothing (032 transaction rule). Checks, first failure wins:

1. The entity exists, is a gadget, and is visible to the player: else `Retcode::ENTITY_NOT_EXIST`.
2. `Interactable::Enabled`: else `Retcode::GADGET_NOT_INTERACTIVE`.
3. Distance from the player's current avatar to the gadget, skipped when the gadget's interact
   type is `INTERACT_TYPE_PICK_ITEM` (1), as official 3.4 skips it. Above `reject_m`:
   `Retcode::DISTANCE_LONG` (520), logged each time with the avatar position, distance and limit.
   Above `log_m` only: the interaction goes on. This is the official 3.4 rule (hk4e-sources
   `onGadgetInteractReq`: hard reject above the default check distance, log-only above the gadget
   interact check distance; human ruling, superseding the earlier 8 m default).
   Both branches also feed a throttled aggregate, as official: the handler folds the distance into
   the player's `InteractLogRecord` (`plan` stays read-only), keeping min, max, count, the check
   distance and the first time, and writes it as one `warn!` when it flushes. The reject aggregate
   (official `tryRecordGadgetInteractBeyondDistanceLog`) flushes on the first record after login,
   then at most once per `reject_log_every`, and on disconnect. The log-only aggregate (official
   `tryRecordGadgetInteractBeyondCheckDistanceLog` with
   `SecurityUtils::checkAndUpdateAntiCheatLogCountRecord`) flushes at most `limit` times per
   `interval` window, only once it holds `min_count` records, and on disconnect. Official reads
   that throttle from its server security config, whose values are not in hk4e-sources, so
   `InteractLogLimit` defaults to `interval` 60 s, `limit` 1, `min_count` 1 (agent).

`InteractDistance` is read from `ConstValueExcelConfigData`: `log_m` from
`CONST_VALUE_GADGET_INTERACT_CHECK_DISTANCE` (5 in 7.2), `reject_m` from the first element of
`CONST_VALUE_DISTANCE_CHECK` (7.2 value `[50, 900]`) falling back to
`INTERACT_REJECT_FALLBACK_M`, and `reject_log_every` from its second element in seconds, falling
back to 900 s. Official 3.4 reads both from that row (`getDefaultCheckDistance`,
`getCheckDistanceAnticheatLogInterval`), but its loader is not in the decompiled source, so the
order is read from the magnitudes (agent): 50 is a distance in metres, 900 an interval in
seconds (`079#distance-check-const-slot-order`). The 7.2 client does not settle it: client
analysis found no read of `CONST_VALUE_DISTANCE_CHECK` (const id 145) in the 7.2 client's native
code (only an immediate id passed to its const value readers was searched), so the row reads as
server-only.
Neither is the client's own interaction range: the 7.2 client offers
interaction while the avatar is inside the gadget's intee trigger, radius 3.0 m by default and
overridden per gadget config (median 2.0 m, largest 50 m; recovered from the 7.2 client), so a
client-offered interaction is normally far inside both limits.
4. The kind's own check: chest (below), gather (below), trifle owner, worktop has no interact.
5. `GadgetInteractRow` when `interact_id` is set: `isGuestInteract` false refuses guests
   (`Retcode::NOT_IN_SELF_SCENE`, official 3.4); `isMpModeInteract` false refuses while the world
   is in co-op (`Retcode::MP_IN_MP_MODE`, official 3.4);
   `condList` entries the server cannot evaluate yet refuse with
   `Retcode::GADGET_INTERACT_COND_NOT_MEET` (agent: safer than ignoring them); `costItems` become
   the plan's cost; `actionList` with `INTERACT_ACTION_STATE` becomes `SetState`. A gadget with
   neither a kind component nor an `interact_id` answers `GADGET_INTERACT_COND_NOT_MEET`.
6. `Start` ops return a plan with `effect: None` and no reward (agent: the client sends
   `Start` for hold-to-interact; the reward comes with `Finish`). The row's cost stays on the
   plan: the seam checks it and pays nothing, as official `GadgetInteractComp::interactCheck`
   answers `ITEM_COUNT_NOT_ENOUGH` (609) on `Start` and `interact` pays on `Finish`.

`apply` writes the effect, never fails, and returns where drops land. Order per kind is given in
the kind sections. Rolling, checking and granting `reward` is the seam's, all before `apply`, as
official `ChestComp`, `GatherComp` and `MonsterEnvAnimalComp::interact` add the items before the
die event (human, official order): `Drop` goes through `drop::roll(pack, drop, count,
player_level, below)` with the plan's `count` (1 for a chest drop id, the row's for a tag) and the
interacting player's level, `Reward` through `reward::items`, then the seam splits the items (trifle
section). World drops and chests are world pickups: the seam checks the batch with 055's
`check_loose`, which refuses only when a store the batch needs is already full and then sends
the full-bag notice with `is_drop`, and grants the direct part with `grant` once it passes.
Gathering takes the strict `check_grant`, as official `GatherComp::interact`. The seam checks and
grants a chest under `OPEN_CHEST` and a gather under `GATHER` (official).

032's worked example and its `interact.rs` use this plan's `InteractPlan`, with `InteractCost`,
`InteractReward` and `InteractEffect` (agent).

### Chests (`chest.rs`)

```rust
#[derive(Component, Clone, Debug)]
pub struct Chest { pub drop: Option<DropId>,                       // script's `chest_drop_id`
                   pub drop_tag: Option<String>, pub level: u32,     // script's level
                   pub kind: ChestKind, pub auto_pick: bool }        // script's `autopick`
pub enum ChestKind { Common, Boss, Blossom }
// Not built in M2: `showcutscene`, and any `Boss` or `Blossom` behaviour.
```

- Drop id (human: follow official), looked up on `Finish` only: the script's nonzero
  `chest_drop_id` with a count of 1 (official reads 0 as none); the script's `drop_id` is its
  death drop (`death.rs`, count 1) and `drop_count` plays no part; neither is read by the
  chest. Without a
  `chest_drop_id`, `drop_tag` resolved through 017's `ChestDrops` (`Server/ChestDrop.json`) at
  the script's `level`: the tag's row at the highest `minLevel` not above it, with that row's
  `dropId` and `dropCount` (official `findDropIdCountByFallbackDropIdOrDropTag` and
  `findChestDropConfig`). Official answers -1 for a chest with neither, or whose tag has no row
  at its level: it resolves `(0, 0)`, which `buildDropParamForPlayer` rejects, before any state
  change. Here that chest takes a fallback (below), as the pack lacks the drops of the regions
  newer than 3.4 data.
- Fallback drop (human, 2026-12-13: "never answer -1 for a missing drop"): a group chest tries
  its `chest_drop_id`, then its `drop_tag` row; when neither is usable (no field, a tag with no
  row at its level, or a drop no drop table holds; for a boss chest also an empty row) it rolls a
  3.4 data tag of its `FallbackKind`, set at spawn: a boss chest by its `resin` (60 and up `公子`,
  else `无相之雷`), else by the gadget's config name, with Sumeru's tags (human, 2026-12-13:
  chests in regions newer than 3.4 data give the full Primogems, 2/5/10/10, which Mondstadt's
  lowest bands don't): `SearchPoint` `搜刮点解谜通用须弥`; a name with `Chest` and without
  `Empty` holding `CrudeChest` is a mora chest, `摩拉石箱须弥`; any other such name by its rarity:
  `_Lv2` `解谜中级须弥`, `_Lv3` and `_Lv4` `解谜高级须弥`, `_Lv5` `解谜超级须弥`, any other
  `解谜低级须弥`. The crude chests in the 7.2 gadget excel are 70217020
  (`SceneObj_Area_Xm_Property_Prop_SumeruCrudeChest_01`), 70217026 and 70217027
  (`SceneObj_Area_Fd_Property_Ani_Prop_FontaineCrudeChest_01`, `_02`), 70217046
  (`SceneObj_Area_Nk_Property_Prop_NodKraiCrudeChest_01`), 73003003
  (`SceneObj_Area_Nt_Property_Prop_NataCrudeChest_01`), 73138056
  (`SceneObj_Level_NK_Property_Ani_Prop_MoonCrudeChest_01`) and 73176013
  (`SceneObj_Area_Zd_Property_Ani_TrueIce_ZDCrudeChest_01`). Each Sumeru tag has one band from
  level 1 in 3.4 data. Other `Chest`-typed gadgets (conches, runes, murals,
  `SceneObj_Chest_Empty`) get none. A common chest rolls it at its script level lifted by the owner's world level
  (`group_spawn_level`), a boss chest at its dead level; the roll counts under the fallback drop
  row's `sourceType`, which the output check demands. A boss chest still claims through its
  resin, take count and weekly discount. Each fallback logs at debug with a running count. A
  client-made or quest-made chest has no fallback and still answers `FAIL`, and so does a pack
  without the fallback tag. A GM `group droptag` drops the chest's fallback, so a bad tag or
  level answers `FAIL`. A common chest on an empty row still opens empty, as official.
- Community fixes (human: "a pack overlay Server/ChestDropFix.json keyed (scene, group,
  config_id) -> chest_drop_id or drop_tag, read by the loader over the script's fields"): 017's
  `ChestDropFixes` row for the chest's scene, group and config id replaces the script's
  `chest_drop_id` with its `chestDropId` and the script's `drop_tag` with its `dropTag`, each only
  when the row gives it, in `Chest::from_script(script, fix)` at spawn; a `chestDropId` of 0
  clears the script's id, so a chest on an empty drop row can take a tag instead. The pack seeds
  the table empty; `docs/data/` says how to contribute a row.
- Check: state `Default`, any other state answers `Retcode::CHEST_IS_LOCKED`; only the world owner
  opens chests (official `isInMyPlayerWorld`; a guest gets `Retcode::NOT_IN_SELF_SCENE`); the
  three chests official names (group 133104622, configs 622005, 622018 and 622019) answer
  `CHEST_IS_LOCKED` until the world owner's city level passes 9, read through `CityLevelRead`
  for city 2 (Liyue, confirmed: official `ChestComp::interactCheck` passes 2 to `findCity`); a
  one-off chest whose loot is banned by its record (official `isBanLootByOneoff`) opens without a
  drop (not built in M2).
- Kind: official `EntityMgr::addGadgetComp` gives a `Chest` gadget `BossChestComp` when its
  script's `boss_chest.monster_config_id` is nonzero, else `BlossomChestComp` when
  `is_blossom_chest` is set, else `ChestComp`; `Chest.kind` copies that order from 019's
  `GadgetScript`. Until the boss component is built (M3), `Boss` chests answer
  `Retcode::GADGET_INTERACT_COND_NOT_MEET` on both ops, and so do `Blossom` chests that
  `blossom_chest::create` did not make (the seam claims those it made first), after the state
  and guest checks so those keep their retcodes (agent): opened as common chests they would roll
  at the script level, with no resin cost, `take_num` or `life_time`, and be recorded.
- Plan: `Drop { drop, count, owner_items: ItemLimit::Chest }`, `count` 1 for a `chest_drop_id`.
- Full bag (human): the seam rolls the reward, runs 055's `check_loose` on it, then `grant`s it
  (032's worked example). A refused `check_loose` answers the request before `apply`, so the
  chest is not opened, not recorded, and opens again once the bag has room.
- Boss chests (`ChestKind::Boss`) in the open world ask 057's
  `dungeon_records::is_weekly_boss_chest(rules, None, scene_id, group_id)` through the seam; when
  it holds, the resin cost is 057's `weekly_boss_cost` (official `BossChestComp::isWeeklyBossChest`
  and the weekly resin discount). Boss chests in dungeons are 050's, with `Some(dungeon)`.
- Apply, in official `ChestComp::interact` order (human), after the seam's grant:
  `on_member_died(Killed)` and `ANY_GADGET_DIE { param1: config_id }` (official
  `Group::onGroupGadgetDieEvent` on open, so one-off chests stay opened), emit `ChestOpened`,
  `Interactable::Disabled` without a notify, `set_state(ChestOpened)` (its `GadgetStateNotify`
  carries the disabled flag), record the chest in `GroupRecords::opened_chests`, then
  `leave_dead`: `LifeStateChangeNotify` dead and the `VISION_DIE` disappear (official
  `setEnableInteract(false)`, `setState(102)`, `changeLifeState(LIFE_DEAD)`,
  `leaveScene(VISION_DIE)`).
  7.2's Radiant Spincrystals (gadget 70217013) and search points (70210101) are `Chest` gadgets
  and go the same way (human: the 7.2 client kept both in the world until a relog while the
  opened gadget stayed). Being dead, it is not spawned when its group loads again; a refresh that
  keeps chest records clears the dead list, so it comes back opened.

### World boss chests (`boss_chest.rs`, M8)

Official 3.4 `BossChestComp` (`gameserver/src/gadget/boss_chest_comp.cpp`) with
`Monster::dropDie`'s boss half and `PlayerSceneComp`'s take counts, for chests outside dungeons.
A boss chest in a dungeon scene is the same component; its take count is the dungeon serial's
(`PlayerDungeonComp::refreshAndGetBossChestTakeNum`, `DungeonSerialConfig.max_take_num`) and a
guest's world level is not checked there (050 "Boss chests in dungeon scenes").

```rust
/// 019's `GadgetScript::boss_chest`: `boss_chest = { monster_config_id, resin, life_time, take_num }`.
pub struct BossChestConfig { pub monster_config_id: ConfigId, pub resin: u32,
    pub life_time: u32, pub take_num: u32 }
/// On a `ChestKind::Boss` gadget outside dungeons; saved as part 108 (official 102, 106 and 107
/// are taken here or there).
#[derive(Component)] pub struct BossChest { pub qualify: BTreeSet<Uid>,
    pub remain: BTreeSet<Uid>, /** unix s, 0 until its boss died */ pub dead_time: u32,
    pub dead_level: u32 }
/// Official `Group::boss_die_info_map_`: a boss that died before its chest existed.
#[derive(Component)] pub(crate) struct BossDeaths(BTreeMap<ConfigId, BossDeath>);
pub(crate) struct BossDeath { scene_s: u32, level: u32, surround: Vec<Uid> }
/// What the seam needs after `check`: the cost, the take limit and the roll at the dead level.
pub struct BossChestClaim { pub gadget: Entity, pub uid: Uid, pub scene_id: SceneId,
    pub group_id: GroupId, pub config_id: ConfigId, pub resin: u32, pub take_num: u32,
    /** `None` fails the roll at Finish, as official's -1 */ pub drop: Option<(DropId, u32)> }
pub fn is_boss_chest(world: &World, gadget: Entity) -> bool;
pub fn check(world: &World, player: Entity, gadget: Entity) -> Result<BossChestClaim, Retcode>;
pub fn apply(world: &mut World, claim: &BossChestClaim);
```

- Death (official `Monster::dropDie`): official's `rewriteGroup` gives a monster the
  `chest_config_id` of the gadget whose `boss_chest.monster_config_id` names it, so the monster
  pipeline, before `MonsterDied`, finds the group script's gadget naming the dead monster. The death is
  `BossDeath { scene_s, level, surround }`: scene time, the monster's level and `MonsterDied`'s
  `owners` (the stand-in for `getDropSurroundPlayers`, as the drops use). A live chest gadget at
  that config id activates at once with `BossChestActivateNotify` (8678) to its viewers; else
  the death goes into the group's `BossDeaths` (official `Group::onBossMonsterDie`). Saved with
  the group's gadget parts (`GroupGadgetsCompBin.boss_deaths`, official `GroupBin.boss_die_info_map`,
  `dead_time` in scene seconds) and dropped by `cleanBin`, on a load or a suite refresh. Parity
  with official, not a visible fix: no 3.4 boss chest group makes its chest on `GROUP_LOAD`, so
  only a reload between the death and a delayed chest (133102769's Oceanid, a 3 s time axis) shows
  it, and the lost time axis then needs its event raised by hand. A restarted scene clock reads
  every saved death as fresh, as official's does.
- Spawn (official `start`): a saved part restores the component and its life timer. Otherwise,
  with the boss monster alive, the chest stays inactive (official fails `start`); else it takes
  and clears the group's death, which activates it when no more than 300 scene seconds old and
  with a non-empty `surround`. The component is in place before the appear, so the first
  `SceneGadgetInfo.boss_chest` already carries it.
- Activate (official `onBossMonsterDie`): ignored once qualified or timed; `dead_level` from the
  death, `qualify` the surround players and the world owner, `remain` the same, `dead_time` now
  plus the script's `life_time` (0 is 604800, a week), the life timer started. At the timer the
  chest goes (official `destroySelf`: interact off, die event, dead, `VISION_DIE`).
- Appear (official `toClient`): `BossChestInfo { monster_config_id, resin, remain_uid_list,
  qualify_uid_list }`; the seam adds `uid_discount_map` for a weekly boss chest (057's discount
  info per qualified player in the scene).
- `check` in official `interactCheck` order up to the take count: a state other than 0 or 102
  `CHEST_IS_LOCKED`, `dead_time` 0 `CHEST_IS_LOCKED`, past it `BOSS_CHEST_LIFE_TIME_OVER`, a
  guest whose world level is below the host's `BOSS_CHEST_GUEST_WORLD_LEVEL`, not qualified
  `BOSS_CHEST_NO_QUALIFICATION`, not remaining `BOSS_CHEST_HAS_TAKEN`. The drop resolves as a
  common chest's (`chest::reward`) but at `dead_level` (official `getBossDeadLevel`).
- The seam (`interact.rs`, official `interactCheck` then `interact`): the week's takes of this
  chest (057) at or above `take_num` `BOSS_CHEST_WEEK_NUM_LIMIT`; open state 45 set if closed;
  the cost is the script's `resin`, or 057's weekly boss cost for a weekly boss chest; short of
  it `RESIN_NOT_ENOUGH`; Start stops there. Finish rolls the drop under
  `OPEN_WORLD_BOSS_CHEST` (empty `FAIL`), checks the bag, counts the take (057, which raises the
  watcher event), pays, grants, counts the weekly discount when taken, then `apply`.
- `apply`: the player leaves `remain`, state 102; the last one out destroys the chest.
- Cost type: official 3.4 spends original resin only and ignores `resin_cost_type`; condensed
  and the other 7.2 stand-ins are not offered for boss chests (open question).
- Tests (`todo!()` first): activation from a stored death and from a live chest with the notify,
  the 300 s window and a live boss, the check order, the drop at the dead level, `apply` with the
  last player, the life timer, the save part round trip; 019's table read; 057's week count; 061's
  watcher. The seam is in-game only.

### World drops and pickup (`trifle.rs`)

```rust
/// `[game.world.drop]`; `max_split_count` is official `MAX_SPLIT_COUNT`, 30 from 7.2 behaviour.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct DropConfig { pub max_split_count: u32 }                  // default 30 (7.2)

pub const TRIFLE_LIFETIME: Duration = Duration::from_secs(600);     // agent, see expiry

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Landing { Bag, Ground, ShownInBag }  // ShownInBag: bag plus official's fake trifle

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Landed { pub item: ItemCount, pub landing: Landing }

pub fn landing(pack: &ResourcePack, item: ItemId) -> Landing;                      // pure, tested
pub fn split_drops(pack: &ResourcePack, items: &[ItemCount], max_split_count: u32)
    -> Vec<Landed>;                                                                // pure, tested
pub fn bag_items(drops: &[Landed]) -> Vec<ItemCount>;          // Bag and ShownInBag, in order

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trifle { pub item: ItemCount, pub source: EntityId, pub reason: ActionReasonType,
                    pub fake: bool }

pub struct DropOrigin { pub scene: Entity, pub pos: Vec3, pub rot: Vec3, pub source: EntityId,
                        pub born: GadgetBornType, pub owner: Uid, pub reason: ActionReasonType }

pub fn drop_origin(world: &World, source: Entity, owner: Uid, reason: ActionReasonType)
    -> Option<DropOrigin>;
pub fn spawn_world_drops(world: &mut World, origin: &DropOrigin, drops: &[Landed]) -> Vec<Entity>;
```

Official 3.4 (`ChestComp::interact`, `DropUtils::dropAndSplitItems`, `Scene::dropItems`,
`Scene::dropItem`, `Scene::checkIsDirectAddDropItem`, `Scene::randDropItemPoint`,
`EntityMgr::createTrifle`, `EntityMgr::getBornTypeFromSourceEntity`, `TrifleComp`):

- Split (`split_drops`): each rolled line in order. A material whose row sets `isSplitDrop`
  (7.2: 287 rows) becomes `min(count, max_split_count)` single-count lines, then one line with the
  rest when the cap is short. A weapon or artifact line becomes one line per piece, as official
  `createItemBatch` makes one item per unit (it also clips at the store's hard limit, which no
  drop count reaches; not built). Any other line stays whole, items without a material row
  included.
  The value of official `MAX_SPLIT_COUNT` is not in the decompiled code, so
  `[game.world.drop] max_split_count` holds it, 30 by default from 7.2 behaviour.
- Landing (`landing`, official `checkIsDirectAddDropItem`): items 101, 102 and 105 always go to
  the bag (hard-coded in official), and so does a material whose row sets `autoEnterBag`. The 7.2
  data strips that field (no key by that name in the 7.2 or 7.1 data, and no obfuscated material
  key matches it), so 018's pack tool seeds the column from the official 3.4 values (pack format
  2.12, later materials false) and 017 reads it under the 3.4 name; only on a pack without the
  column does the optional `Server/DropMaterial` overlay's `autoPick` (seeded from
  AstaPS-Resource, as AstaPS uses it) stand in, verified in-game. A bag item whose material type is `MATERIAL_FAKE_ABSORBATE` or
  `MATERIAL_WOOD` is `ShownInBag`: official adds it and also spawns a fake trifle, which only plays
  the pickup. Everything else lies on the `Ground`, weapons and artifacts included.
- Spawn (`spawn_world_drops`), one trifle per `Ground` or `ShownInBag` line, for `origin.owner`
  only (official: the opener outside dungeons, `getDropSurroundPlayers` in dungeons, 050):
  - Gadget id: the item's `gadgetId` (material, weapon or reliquary row), else
    `CONST_VALUE_DEFAULT_MATERIAL_GADGET_ID` (7.2 value 70600065). A gadget id
    `GadgetExcelConfigData` lacks is skipped with a warning, as official `createTrifle` fails.
  - Position: official `randDropItemPoint(pos, index)`, with `index` the line's place among all
    landed lines: an angle uniform in `[0, 2pi)` and a distance uniform in
    `[0.1, 6 - 5 / (index + 1))` m around `origin.pos`, same height; rotation `origin.rot`.
  - `Visibility::OwnerOnly { uid: owner, level }` (official `only_vision_uid`), the level from
    the gadget row; born type from the source entity (a gadget gives `GADGET`, a monster `MONSTER_DIE`, an
    avatar `PLAYER`, else `NONE`; official gives a living monster `MONSTER_HIT`, but monsters
    have no life state before 042, so an HP-threshold drop sets `origin.born` itself until
    `drop_origin` reads 042's `Life`); state 0, interact enabled; no `FromGroup`.
    Appear with `VISION_MEET` (official `meet_context`).
  - No kind component (a drop gadget's excel type may be `GatherObject` or `EnergyBall`): only
    `Gadget`, `GadgetStateComp`, `Interactable` and `Trifle`.
  - `SceneGadgetInfo`: `owner_entity_id` is `Trifle.source` (official `source_entity_id`), and the
    content is `trifle_gadget { item }` (base field 67, `TrifleGadget.item` 1). The 7.2 protocol
    has no `trifle_item` (base 12): v72's `SceneGadgetInfo`, generated from the
    maintainer-supplied 7.2 version dump, has no `Item` field, nor has AstaPS's 7.2 proto, whose
    drop entity puts the item in `trifle_gadget.item`; `TrifleGadget` is a shared message. `Item` holds
    `item_id`, guid 0, and `material { count }`, or `equip` with a level 1 `weapon` or `reliquary`
    for those rows, or `furniture { count }` (agent: official sends the created item's guid and
    rolled stats; an artifact is rolled at pickup here).
- Pickup is `GadgetInteractReq` with kind `PickItem` (`INTERACT_TYPE_PICK_ITEM`, 1). `plan` skips
  the distance check and `record_distance` skips the logs (official skips both for type 1); a
  non-owner never sees the trifle, so answers `ENTITY_NOT_EXIST` (official checks
  `only_vision_uid` for 802 after the entity lookup; agent: the visibility check covers it). The
  plan is `Items([item])` with `ItemLimit::None` and effect `PickUp`, or no reward for a fake
  trifle. The seam checks it with `check_grant` (official `TrifleComp::interactCheck` is
  `checkAddItem`), grants it under the trifle's `reason` (official keeps the drop's
  `ACTION_REASON_OPEN_CHEST`), sends `DropHintNotify { position, item_id_list }`, then `apply`
  kills it: `LifeStateChangeNotify` dead and the `VISION_DIE` disappear (official
  `changeLifeState(LIFE_DEAD)`, `leaveScene(VISION_DIE)`). A refused check keeps the trifle.
  A `useOnGain` material (energy particles 2024 and 2025, `ITEM_USE_ADD_ALL_ENERGY`) is picked
  and dies, as official, but grants nothing: applying it waits for 042's energy (official
  `addItem` runs the item use). Any pickup, a fake one too, emits `TriflePicked` (uid, item;
  official `TrifleEvent`), which the game seam hands to 062's gacha activity as a gather target.
- Expiry: `TRIFLE_LIFETIME` on the wall clock, then dead and `VISION_DIE`, as official's timer
  callback. Official reads the lifetime from the gadget config's `timer.life_time` and keeps a
  trifle with none; gadget configs are not read yet, so 600 s stands in (agent).
- Runtime only: trifles are never saved (official `TrifleComp` has no bin), so a relog or a
  world unload drops them.

The seam (032) for a chest, in official order: roll, `split_drops`, then `check_loose` on every
landed line `classify` knows (a line it does not know only lies on the ground, where its pickup
refuses or applies it, or is a fake-shown bag item official's closed activity drops), `pay`,
`grant` of `bag_items` under `OPEN_CHEST` with one `DropHintNotify` per bag line at the chest,
`spawn_world_drops` from `drop_origin` read before `apply`, then `apply` (die event, state 102,
`VISION_DIE`). An auto-pick chest (official `is_auto_pick_`, from the script's `autopick`; 519
gadgets in the 7.2.0 pack) runs `check_grant` on the whole roll after `check_loose` and `pay`:
when it passes, `grant` takes every line and nothing drops, with no `DropHintNotify` (official
calls `addItemBatch` and skips `dropItems`); when it fails, its exceed notice shows, as
official's default reason does, and the roll lands as above. A roll holding a `useOnGain`
material fails that check (`classify` refuses it), so it drops. The seam's pre-roll refusal
(agent) refuses a drop that can reach an item `classify` refuses, except a `useOnGain` material
or the activity coins 131 and 145 when they land on the ground or are shown (human, 055); an
artifact the weights cannot roll or an unknown id still refuses, since its trifle could never
be picked. Official grants bag lines through
`addItemBatchWithStackLimit`; `grant` stands in until 055 has it. Gathering and env animals keep
the whole reward in the bag (official `GatherComp` and `MonsterEnvAnimalComp` call `addItem`).

### Gather points (`gather.rs`)

```rust
#[derive(Component, Clone, Debug)]
pub struct Gather { pub point_type: u32, pub item: ItemId, pub extra: Vec<ItemId>, pub forbid_guest: bool, pub born: GadgetBornType }
impl Gather { pub fn items(&self) -> Vec<ItemCount>; }   // extra first, then item, one each

/// `[game.world.gather]`: `respawn_after` 48 h without a save type (human), `check_every` 60 s.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct GatherConfig { pub respawn_after: Duration, pub check_every: Duration }

pub fn gather_row_for(pack: &ResourcePack, gadget: GadgetId, point_type: Option<u32>)
    -> Option<&GatherRow>;
pub fn created_gadget_id(pack: &ResourcePack, script: &GadgetScript) -> GadgetId;
fn respawn_due_gathers(world: &mut World, _: Fired);   // wall-clock timer, every check_every
```

- A gadget is a gather point when a `GatherRow` matches its `point_type` (group script, official)
  or, without one, a row names its gadget id and its excel type is not `Chest` (agent; 7.2 types
  4 search points `Chest`, and official needs a `point_type`). 7.2 has 763 rows.
- A group gadget whose `point_type` names a row spawns as that row's `gadget_id` (official
  `Group::getModifiedCreateGadgetId`); its type and components come from that row, while its
  vision level stays the script's (official `GadgetScriptConfig::getVisionLevel` reads the
  script's `gadget_id`, `spawn_gadget` step 3), matching 046's load mesh, which keeps the script's
  id as official `SceneScriptConfig::checkGadget` does. 12 of the 763 7.2 rows are not Normal.
  7.2 scripts place each of their 27,429 scene 3 gather points as the placeholder `GatherPoint`
  70500000 (one 70500001), which has no model, so without the swap the client draws nothing.
- Appear: a gather gadget's `born_type` is `IN_AIR` for a row with `pointLocation` `POINT_AIR`
  (fruit on its tree, 329 of the 763 7.2 rows) and `NONE` otherwise (official
  `GatherComp::toClient` overwrites the gadget's own born type).
- Check: `forbid_guest` refuses guests with `Retcode::FAIL` (official `GatherComp::interactCheck`
  answers -1); a banned one-off loot record refuses the same way (not built in M2).
- Plan: `Items(gather.items())` with `ItemLimit::Gather`, effect `Gather`: one of each of the
  row's `extraItemIdVec` (017's `GatherRow.extra_item_ids`), then one `item`, as official
  `GatherComp::interact` builds its batch (no chance roll, count 1 each); the seam grants the
  batch through `check_grant` and `grant` (official `GatherComp` checks strictly), so a
  `useOnGain` extra such as the light stone energy 101713 on sky crystals (point types 4012, 4013)
  is used, not stored, and point type 2073's phlogiston 120961 (`ITEM_USE_ADD_PHLOGISTON`, 055)
  raises the `CurPhlogiston` prop. A multi-state row's extras by gadget state are not built (7.2
  has one multi-state row, without extras).
- Apply, in the official `GatherComp` order: `DropHintNotify { item_id_list, position }` with the
  plan's reward lines (extra then item)
  at the gadget to the gatherer alone (official `PlayerItemComp::notifyDropHint`, after the
  grant's `StoreItemChangeNotify` and `ItemAddHintNotify`, which the seam sends at once with
  055's `flush_item_notifies`; its absence is the suspected cause of an Oculus vanishing
  unanimated); record
  `gather_refresh[config] = now` in the group's records; the gadget dies on its own path, not
  `death.rs` (`VISION_DIE`, records, `ANY_GADGET_DIE`, no drops; official
  `Group::onGroupGadgetDieEvent` and `changeLifeState(LIFE_DEAD)`); then raise
  `GATHER { param1: config_id, source_eid, uid }` and emit `Gathered`. Scripts see both events,
  `ANY_GADGET_DIE` first.
- Respawn: every `check_every` for active groups, a gathered point due (below) is
  spawned again in the active suites and its record cleared; a one-off point never comes back.
  At group load 046's `GroupLoadHooks::restored` clears the records of due points before the
  suites spawn (official `refreshDeletedGatherInfo` in `Group::init`), so they come back with the
  load. Official reads a missing refresh time as due, so the same hook also revives a dead point
  with a gather row (by `point_type`), no refresh record and no one-off record: a pick records a
  time, but a death by any other path does not. 046 expires stale one-off records before the
  hook runs, so a due one-off point freed by a replaceable version bump comes back too.
- Official periods go by save type: `GatherExcelConfigMgr::rewriteGatherExcelConfig` and
  `Group::getGatherRefreshTime` replace each row's refresh id through
  `ConstValueExcelConfigMgr::getGatherRefreshIdMap`, read from
  `CONST_VALUE_GATHER_SAVETYPE_TO_GATHERID` (7.2 `[990000, 990010, 990020, 990030]`, all
  `RefreshPolicyExcelConfigData` rows: a 172,800 s interval, then day-begin intervals of 1, 2 and 3
  days). The decompiled source lacks the loader that orders the slots; the official 3.4 `GatherData`
  save types (iron chunks `LOW`, white iron `MID`, crystal chunks `HIGH`, local specialties `OWN`)
  and the Fandom wiki's respawn times (24, 48 and 72 hours, 46 hours) fit one order only: `OWN` slot
  0, `LOW` 1, `MID` 2, `HIGH` 3 (`079#gather-respawn-and-gather-point-lists`). `GatherRow.save_type`
  (017's `GatherSaveType`) picks the policy and a point is due when official `isTimeToRefresh`
  (017's `RefreshPolicyRow::next_refresh` in 046's `RefreshZone`, day begin at local 00:00 as
  official `TimeUtils::getDayTime`) says so. An interval (`OWN`) point counts from its own pick. A
  day-begin point counts from its group's time for its save type, 046's
  `GroupRecords.gather_save_refresh` (official `group_refresh_time_map_`): set when the group's
  first point of that save type spawns (official `setGroupRefreshTimeMapInfo`, only if absent), read
  as 0 (due) when missing, and restarted at now once due, after the due points are freed, at every
  load (official `refreshGroupRefreshTimeMapInfo` in `Group::init`) and, as official has no pass for
  a loaded group, at every `check_every` pass too (agent: a pass stands for a reload, so a point
  picked after the time fell due waits for the next day begin rather than the next pass). The 604 of
  763 7.2 rows with no save type keep the flat `respawn_after`, 48 h (human).

### Gadget env animals (`env_animal.rs`)

Official 3.4 `GadgetEnvAnimalComp`, attached to every gadget of excel type `EnvAnimal` (34) by
`addGadgetComp`, after the gather config check. 7.2 has six: butterflies 70590006, 70590007,
70590038, 70590039 and fireflies 70590008, 70590040, each with a `Gadget` row in
`EnvAnimalGatherExcelConfigData`. No 7.2 group script places one; official spawns them through
`SceneEnvAnimalComp`, built as 049's `scene_env_animal.rs` on the pack's 7.1-era animal zones
(scenes 3, 4 and 9), which places them 5 to 40 m from an avatar. 034's console
`spawn gadget <id>` spawns on the avatar, inside the butterfly's 4 m escape radius, so the escape
clock starts at the first pass and never resets: a console butterfly flies off 2 to 3 s later.
The catch check below runs through the console; the far-away, alive-time and escape checks use a
spawned butterfly.
Crystalflies are not env animals: they are `GatherObject` gadgets (70590004 and kin, gather rows
by `point_type`) and stay on the gather path.

```rust
/// Unix seconds, 0 for unset, as official compares them.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EnvAnimal {
    far_away_since_s: u64, escape_since_s: u64, disappear_at_s: u64,
    blinks: u32,   // official `escape_num_`
}

/// `CONST_VALUE_ENV_ANIMAL_REFRESH` slots 1 (radius) and 2 (time), and the fireworm's blink.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct EnvAnimalRules { pub far_away: FarAway, pub fireworm: FirewormEscape }
pub struct FarAway { pub radius_m: u32, pub after_s: u32 }
/// `CONST_VALUE_FIREWORM_ESCAPE_PARMA` slots 0, 1 and 2; a missing slot reads 0.
pub struct FirewormEscape { pub radius_m: u32, pub appear_radius_m: u32, pub max_blinks: u32 }

impl EnvAnimalRules {
    pub fn from_const_values(values: &ConstValues) -> Result<Self, NoEnvAnimalRefresh>;
}
impl FirewormEscape { fn blinks_after(self, blinks: u32) -> bool; }

enum Leave { Die, Escape, Timeout, Blink }   // LIFE_DEAD then VISION_DIE; VISION_GATHER_ESCAPE
                                             // alone; Timeout also hands back a zone slot;
                                             // Blink is 049's `fireworm_blink`, then Escape
```

- Load: without readable refresh slots 1 and 2, `from_const_values` answers
  `NoEnvAnimalRefresh` (its message names `CONST_VALUE_ENV_ANIMAL_REFRESH`) and the game's pack
  load refuses the start, as official `checkEnvAnimalConfig` (human, 2026-11-19). The plugin
  inserts the rules from the same read; only a test world, whose pack never went through that
  load, runs without them and skips the far-away step.
- Spawn (official `start`): `disappear_at_s` is now plus the row's `aliveTime` when that is not
  0, and a 1 s wall-clock timer owned by the gadget runs the pass below until it leaves.
- Interact: `Start` plans nothing (`interactCheck` is 0). `Finish` takes the row by (`Gadget`,
  gadget id), else `FAIL` (-1); the reward is its `gatherItemList` without zero counts,
  `ItemLimit::EnvAnimal`, kind `GadgetEnvAnimal`, effect `Capture`. The seam checks it strictly
  with `check_grant` under `GADGET_ENV_ANIMAL` and grants it (official `checkAddItemBatch`,
  `addItemBatch`). Apply: `LifeStateChangeNotify` dead, then `VISION_PICKUP`, and no
  `GadgetInteracted`: official raises `INTERACT_GADGET` only from `QuestGadgetComp` (human,
  2026-11-19), same as 049's monster env animals.
- The pass (official `onUpdateTimer`), first match wins:
  1. Far away: with `far_from_all` (no current avatar of the gadget's scene within `radius_m`,
     3D distance, strict), the first such pass starts the clock. Once started, a pass with an
     avatar back in range resets it to 0 and still compares, so the animal dies at once; that is
     official (`isFarAwayAllPlayers`, then `far_away_start_time_ = 0` with no return). Past
     `after_s` (strictly) it leaves with `Leave::Die`.
  2. Alive time: `now > disappear_at_s` leaves with `Leave::Timeout`, `VISION_GATHER_ESCAPE`
     after 049's `release_zone` (official `onEnvAnimalTimeout`) for a gadget the scene spawner
     placed.
  3. Fireworm (official `firewormSpecialEscape`): 70590008 (hard-coded by official) blinks while
     `max_blinks` is over its `blinks` and both radii are non-zero (`blinks_after`). The slots
     follow official `checkEnvAnimalConfig`'s locals: 0 the escape radius, 1 the appear radius,
     2 the blink count (7.2: 3 m, 5 m, two blinks). Such a pass skips step 4: with a current
     avatar within `radius_m` (plane distance, strict) in a big world scene, 049's
     `fireworm_blink` spawns a new 70590008 `appear_radius_m` away on the plane (049's
     `ring_point`, an angle drawn in `[0, 2pi)` from `WorldRng`, the height kept) carrying
     `blinks + 1`, then
     this one leaves with `VISION_GATHER_ESCAPE`. Outside a big world nothing happens (official
     acts only on a `PlayerWorldScene`). Past its blinks it takes step 4 like any animal.
  4. Escape: without a row nothing happens. The first pass with a current avatar within
     `escapeRadius` (plane distance, strict) starts the clock, which never resets; past
     `escapeTime` (strictly) it leaves with `Leave::Escape`.
- Every leave (catch, die, escape) goes through official `Group::delEntity`: out of its group's
  members with `DeathKind::Removed` and into `GroupRecords::dead`, with no group event, the same
  record as 049's `capture`, so it stays gone until its group refreshes.
- `excludeWeathers` and the zone index are read only by `SceneEnvAnimalComp` for the animals it
  spawned (`onWeatherChange`, `onEnvAnimalTimeout`), so neither applies to a group gadget. Its
  spawn draw and 049's `on_weather_change` read `excludeWeathers`. The zone index is
  049's `EnvAnimalZone`, set by `createAnimal` (`setZoneIndex`) and read on the alive-time
  leave, which official skips at index 0.
- A catch emits `EnvAnimalCaught` (official `EnvAnimalEvent`), sends the catcher one
  `DropHintNotify` of its items at the animal (official `notifyDropHint`, before the death), and
  the seam counts it under `ITEM_LIMIT_ENV_ANIMAL` (official `checkAndRecordItemLimitOutputCount`),
  for gadget and monster env animals alike.
- Tests: the fireworm slots, `blinks_after` and the blink step as plain functions;
  the blink, the blink count running out and the blink outside a big world on a test world.

### Viewpoints (`view.rs`)

Official 3.4 `GadgetViewComp`, attached to excel type `ViewPoint` (45) by `addGadgetComp`. 7.2
has one such gadget, 70800028 (`SceneObj_Gear_Other_ViewPoint`), placed by 279
`ViewCodexExcelConfigData` rows keyed by scene, group and config. Of the 156 rows whose group a
block loads and whose script holds the config, 83 mark it `isOneoff`. The other 73, each the only
gadget of a one-suite group with no `refresh_id`, stay dead across a reload or relog through the
group's deleted-entity record (official `addDeletedEntityRecord`, saved in the group bin). A suite
refresh clears that record (official `recreateSuiteInitConfigEntity` calls
`clearDeletedEntityRecords`; 046's `clean`) and brings the viewpoint back, while a one-off record
survives it: quest finish execs `QUEST_EXEC_REFRESH_GROUP_SUITE` refresh six of those groups (quest
74005 refreshes group 133403728 to suite 1). An `interact_id` on the script takes the slot first,
as for `QuestGadget`.

Deviation from official (human decision): every viewpoint is one-off. The pack's optional
`Server/ViewpointOneoff.json` (018, read by 017 as `ViewpointOneoffs` in `SceneTables`) lists the
73 by `groupId` and `configId`, and 046's one-off check, where a death reads the script's
`isOneoff` (`records.rs`), also takes a gadget the overlay lists, so a viewed viewpoint gets a
one-off record and stays gone after a suite refresh too. No other `isOneoff` reader changes: the
one-off gather grid needs a gather `point_type`, which no viewpoint has.

```rust
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct View;

/// Official `ViewSceneryEvent`, to the viewing player; ids are 0 outside any group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SceneryViewed { pub uid: Uid, pub scene_id: SceneId, pub group_id: GroupId,
                           pub config_id: ConfigId }
```

- Info (official `toClient`): `SceneGadgetInfo.interact_id` is the gadget id.
- Interact: kind `View`, answering `INTERACT_TYPE_VIEW` (7); `interactCheck` is 0, so only the
  shared visibility and distance checks run. `Start` plans nothing. `Finish` has no cost or
  reward and effect `View`.
- Apply, official `GadgetViewComp::interact` order: `SceneryViewed`, then the group death
  (`report_death`: out of the members, the one-off record, `ANY_GADGET_DIE` with no killer),
  then `leave_dead` (`LifeStateChangeNotify` dead, `VISION_DIE`).
- The seam turns `SceneryViewed` into feature-achievement's `CodexInput::ViewpointUnlocked`
  (official `PlayerCodexComp::onViewScenery`), whose `CodexDataUpdateNotify` and save carry the
  entry; the one-off or deleted-entity record keeps the viewpoint gone after a relog.
- No exploration points (official adds none for a view) and no watcher: 3.4 has no
  `TRIGGER_UNLOCK_SCENERY_CODEX` watcher, and 7.2 names it only in activity watchers.
- Tests: the plan's kind, effect and the `Start` no-op; the event's ids; dead then `VISION_DIE`;
  `ANY_GADGET_DIE`; a one-off viewpoint stays gone after its group reloads; one without `isOneoff`
  stays gone after a reload but comes back after a suite refresh; one the overlay lists stays gone
  after a suite refresh and a reload; the info's `interact_id`. In-game: view the Starfell Lake
  viewpoint, then relog; on a pack carrying the overlay, view group 133403728's viewpoint, relog
  and reload the group.

### Worktops (`worktop.rs`)

```rust
#[derive(Component, Clone, Debug, Default)]
pub struct Worktop { pub options: BTreeSet<u32>, pub guest_can_operate: bool,
                     pub persistent: bool }   // `persistent` and `worktop_config.is_persistent`

pub fn set_options(world: &mut World, gadget: Entity, options: &[u32]) -> Result<(), GadgetError>;
pub fn del_option(world: &mut World, gadget: Entity, option: u32) -> Result<(), GadgetError>;
fn select_option(world: &mut World, ctx: &HandlerCtx, req: SelectWorktopOptionReq)
    -> SelectWorktopOptionRsp;
pub fn select_by_gm(world: &mut World, player: Entity, gadget: EntityId, option: u32)
    -> Result<WorktopSelected, Retcode>;
```

- Options start as the script's `worktop_config.init_options` (official
  `WorktopComp::initByConfig`; 592 7.2 group gadgets carry a `worktop_config`). They are saved
  only when the gadget is `persistent` and the config `is_persistent` (`Worktop.persistent`):
  official `Group::createGadget` sets the worktop's persistence only for both, and
  `WorktopComp::toBin` and `fromBin` skip a worktop without it, so its part keeps state and
  interactability and the options come back as `init_options`.
- `set_options` adds (official `SetWorktopOptionsByGroupId` appends) and `del_option` removes;
  each sends `WorktopOptionNotify { gadget_entity_id, option_list }` to viewers when the set
  changed.
- `SelectWorktopOptionReq`: the gadget must be visible; then, as official 3.4
  `onSelectWorktopOptionReq`, the current avatar must be within `InteractDistance::reject_m` of
  it, else `Retcode::DISTANCE_LONG` (520, nothing logged); then it must be a worktop, else
  `Retcode::ENTITY_NOT_EXIST`; a guest needs `guest_can_operate`, else
  `Retcode::MP_NOT_IN_MY_WORLD`; then it must hold the option, else
  `Retcode::WORKTOP_OPTION_NOT_EXIST` (official 3.4 order). Then raise
  `SELECT_OPTION { param1: config_id, param2: option, uid }` and emit `WorktopSelected`. The
  response comes after the triggers' notifies (`on_request`).
- `select_by_gm` runs that request path for 034's `worktop` command, every check kept, and
  returns the `WorktopSelected` it emitted instead of sending a response.

### Projectors (`projector.rs`)

`ProjectorOptionReq` (official 3.4 `onProjectorOptionReq`) answers `ProjectorOptionRsp`
echoing `op_type` and `entity_id` whatever the retcode. Order: no scene is `FAIL`; a home world
is `FAIL` (official's `getCurWorld<PlayerWorld>`); a guest is only logged, as official, unless
`ProjectorRules::owner_only` (`[game.world] strict_projector_owner`, off by default, stricter
than official) refuses with `MP_NOT_IN_MY_WORLD`; no gadget of the id in the player's scene,
another entity kind included (official's `findEntity<Gadget>`), is `ENTITY_NOT_EXIST`; a gadget
that is not a `Projector`, or one outside any group, is `FAIL`. Op 1 (create the screen)
stores the projector's entity id on its group (`GroupProjector`, official
`Group::setProjectorEntityId`), then sets `GEAR_START` (201); op 2 (destroy it) sets `DEFAULT`
(0) and leaves the stored id, as official never clears it; it goes with the group entity when
the group unloads. Both go through `set_state`; op 1 at 201, op 2 off 201 and any other op are
`FAIL`.

```rust
/// Official `Group::projector_entity_id_`: on the group entity, set by op 1 only.
#[derive(Component)]
pub struct GroupProjector(pub EntityId);

/// Official `ScreenComp`, fixed when the screen is created.
#[derive(Component)]
pub struct Screen { pub live_id: u32, pub projector: Option<EntityId> }
```

A `Screen` gadget (type 59) gets `Screen` at creation (`insert_kind`, official
`modifyGadgetParamByArgs` then `ScreenComp`): `live_id` is its script's first argument and
`projector` its group's `GroupProjector` at that moment; a screen with no argument, or outside a
group, has both 0 (official logs "screen should have a live_id config"). It appears with
`SceneGadgetInfo.screen_info` (`ScreenInfo { live_id = 1, projector_entity_id = 2 }`, the same
numbers in the 7.2 client's protocol). Official sends no screen update: a screen already
standing keeps what it was created with, and the group's Lua creates the screen on the
projector's state change (scene 1's group 111101178), after op 1 has stored the id. Unit tests:
the group store on op 1 and op 2, a screen's info at creation before and after op 1. In-game:
the screen shows the projector's picture.

### Platforms (`platform.rs`)

```rust
/// Official `MovingPlatformType`: `USE_CONFIG` 1, `ABILITY` 2 (`ability.rs`) and `ROUTE` 3.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatformKind { Config, PointArray, Ability }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatformRun { Stopped, Running }
/// The `RouteType` Lua table and `Route.route_type`, official 3.4 values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteType { OneWay = 0, Reciprocate = 1, Loop = 2 }
/// The `RouteRecordMode` Lua table, official 3.4 values; unknown codes read as `None`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RecordMode { #[default] None = 0, Prereach = 1, Reach = 2 }

#[derive(Component, Clone, Debug)]
pub struct Platform {
    pub kind: PlatformKind,
    pub route_id: u32,               // the scene route of a `Config` platform, 0 for none
    pub start_route: bool,           // script `start_route`, 019 reads absent as true
    pub run: PlatformRun,
    pub start_index: i32,            // official `route_index_`
    pub route_time_ms: u32,          // official `route_time_`, since `start_index` was reached
    pub start_scene_ms: u32,
    pub last_update_ms: u32,
    pub temp_start_ms: u32,
    pub from: Vec3,                  // official `platform_transform_`'s position
    pub first_trigger_remains: bool,
    pub stop_scene_ms: u32,
    pub point_array: Option<PointArrayRoute>,
    pub entered_sight: bool,
    pub reach_timer: Option<TimerId>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct PointArrayRoute { pub point_array_id: u32, pub route: Route,
                             pub record_mode: RecordMode }
pub struct PointArraySetup { pub point_array_id: u32, pub point_ids: Vec<u32>,
                             pub route_type: RouteType, pub turn_mode: bool,
                             pub record_mode: RecordMode }

pub fn start(world: &mut World, gadget: Entity) -> Result<(), GadgetError>;
pub fn stop(world: &mut World, gadget: Entity) -> Result<(), GadgetError>;
pub fn set_route(world: &mut World, gadget: Entity, route_id: u32) -> Result<(), GadgetError>;
pub fn set_point_array(world: &mut World, gadget: Entity, setup: PointArraySetup)
    -> Result<(), GadgetError>;
pub fn point_array_point(world: &World, scene: Entity, point_array_id: u32, point_id: u32)
    -> Option<&PlatformPoint>;
pub(crate) fn build_route(points: &[&PlatformPoint], route_type: RouteType, turn_mode: bool,
    at: Vec3) -> Option<Route>;
pub(crate) fn platform_info(world: &World, gadget: Entity) -> Option<PlatformInfo>;

// route.rs, official `PlatformRoute` for a scene route
pub(crate) struct SimRoute { /* points, kind, total_ms, by_time, reach_trigger */ }
impl SimRoute { pub(crate) fn new(route: &SceneRoute) -> Option<Self>; }
pub(crate) struct Simulated { pub index: i32, pub route_time_ms: u32, pub left_temp_ms: u32,
    pub pos: Vec3, pub from: Vec3, pub reached: Vec<i32>, pub stop: bool }
pub(crate) fn simulate(route: &SimRoute, platform: &Platform, at: Vec3, now: u32) -> Simulated;
pub(crate) fn temp_delay_ms(route: &SimRoute, index: i32, from: Vec3) -> u32;
pub(crate) fn next_check_ms(route: &SimRoute, simulated: &Simulated) -> Option<u32>;
```

- Attachment, official `Group::genGroupEntityParam` and `addGadgetComp`: a script
  `is_use_point_array` gadget gets a `PointArray` platform; otherwise an excel type `Platform`
  gadget gets a `Config` platform with the script `route_id` (0 when absent). A `route_id` on any
  other type attaches nothing, which replaces the earlier "any gadget with `route_id`". The
  platform sits beside whatever kind component the gadget has.
- Route simulation (human: "BUILD server-side platform route simulation, as official 3.4"), for
  `Config` platforms only: the route is 017's `SceneRoutes` row of the gadget's scene and
  `route_id` (the 7.2 dump's `BinOutput/LevelDesign/Routes`, 018), built by `route.rs`'s
  `SimRoute::new` as official `PlatformRoute::init`: one point per waypoint (reversed when
  `isForward` is false), a `Reciprocate` route appends its inner points backwards, `wait_ms` is
  `(int)(1000 * waitTime)`, each point's `to_next_ms` is `(int)(distance * 1000 / velocity)` of
  the next point (the next index wraps), and `total_ms` sums `wait + to_next` over every point of a
  `Loop` or `Reciprocate` route and over all but the last of a `OneWay` one. A waypoint below
  `targetVelocity` 1.19e-7 fails official's init, and so does a route with no points; official
  keeps that route half built (human, 2026-11-19: "follow official"), and so does `SimRoute`
  (`half_built`): only the points before the failing one, unreversed and unmirrored, every
  `to_next_ms` and `total_ms` 0, so a start still travels the temp route to point `start_index`
  and then stays there. A simulation whose `start_index` is not a point fails (`failed`): an update
  then writes and moves nothing and arms no timer, and a stop still stops and sends its notify
  without touching index, times or position. A half built route keeps `route_id` in
  `platform_info`; `set_route` to one keeps the id and the route but is refused with nothing sent
  (official `initRouteState` returns -1 there); `last_point` does not move to it; and
  `set_route_index_to_next` sets 0 (a half built point's `route_index`), or refuses on no next
  point. A `Config` platform has a route
  only when the row exists: `route_id` 0 or an undefined id is `UnknownRoute`; the
  route is looked up by the gadget's scene on each use, not kept on `Platform`. `from` starts at
  the script position; a restored platform with a saved route, or a flow disk platform under
  `MOVING_PLATFORM_USE_CONFIG`, spawns at point `route_index` of its scene route (official
  `initRouteState` with `is_use_last_index`), turned to that point's rotation (its reach dir) on a
  `ROT_ROUND` route only, as official `getPositionAndRotationByIndex`; any other route keeps the
  script rotation. `from` and `from_rot` take the spawn pose, as official `platform_transform_`.
  A disk's `is_started` sets no start time (official only sets one in `startMove`), so the
  platform runs from scene time 0 and appears with `start_scene_time` 0 wherever that puts it.
  Only the route index is saved (official `GadgetPlatformBin`); the rotation follows from it.
- Simulation state on `Platform` (official `PlatformComp`): `start_index` (`route_index_`, the
  last reached point), `route_time_ms` (time since it), `start_scene_ms`, `last_update_ms`,
  `temp_start_ms`, `from` (`platform_transform_`'s position), `first_trigger_remains` and the reach
  timer. `route::simulate(route, state, gadget position, now)` is official
  `simulatePlatformFromStartTime`: a running platform first follows the temp route from `from` to
  point `start_index` (until `start_scene_ms`; its reach is ignored unless `first_trigger_remains`),
  then `simulateRoute` from that point: a point is reached once the time since the previous point
  covers its travel time plus its own wait, which records its index when `hasReachEvent` and stops
  the walk when `reachStop`; a `OneWay` route ends at its last point and the platform stays
  started there unless that point is a `reachStop` reached for the first time, since official
  stops only at `reachStop` (`isInOneWayEnd` never calls `stopMove`). A restart at a `reachStop`
  end runs the temp route to that point with its reach ignored (`first_trigger_remains` is reset
  only by a route change, never by `start`, as official `is_first_trigger_remains_`), so it stays
  started too, and every later `start` is "already started"; a `Loop` or `Reciprocate`
  route takes the time modulo `total_ms`; at most 1,000 steps. Positions between points are linear;
  a scene route turns by its `rotType` as official `simulateTowardsThisPointByTime` (see the
  21:36:32 progress line), a point array as Reach events says, and every update writes the
  rotation to the gadget.
- Update (official `update`): simulate to the scene clock, store index, time and `from`, move the
  gadget's `Transform` to the simulated position, then arm the reach timer (official
  `checkNextReachTriggerPoint`) on the scene clock when the platform is not at a `OneWay` end: in
  the temp route its remaining time, else `wait + to_next` of the current point minus
  `route_time_ms`, as official (the next point's wait is not used), 1 when 0, at most 1,000 ms, an
  underflow giving 1,000. Ours, not official's: that waits up to 10 s, and never looks on a route
  without a reach point (`hasReachEvent` or `reachStop`), so the server keeps such a platform at
  its start and takes it away from a rider who drives out of sight of that (6017's moon ship). The
  timer updates, raises `PLATFORM_REACH_POINT` then `PLATFORM_ARRIVAL` for each recorded index
  (official `checkReachTriggerAndCheckStop`), then stops the platform when a `reachStop` point was
  reached; `first_trigger_remains` clears once anything was recorded or stopped. Both events go to
  the gadget's group: `source_eid`, `source_name` the config id as text, `param1` the config id,
  `param2` the route id, `param3` the point index (official `triggerReachEvent`), run at once
  through 046's `raise_now` (official `Group::handleEvent`), so the triggers' effects go out
  before the stop notify (human, 2026-11-19: official order). Inside a Lua call they still queue,
  as official queues an event for a group already handling one; for another group official runs
  it at once, which is not ported.
  Every view entry runs this update, as official `onEnterPlayerView`, so a restored running
  platform arms its reach timer on first view; a view exit runs it too (official
  `onExitPlayerView`), only while the platform is still placed in its scene's sight: a despawn
  takes it out first, as official `isOnScene` is false by then, so a vanishing platform raises
  nothing and sends no stop.
- `start`, official `startMove`: no route (see above, or a `PointArray` platform with no point
  array set) is `UnknownRoute`; a running platform is `Ok` with nothing sent ("already started");
  else `Running`, `stop_scene_ms` 0, then `PlatformStartRouteNotify { entity_id, platform,
  scene_time }` to the viewers. A `Config` platform starts a temp route: `temp_start_ms` and
  `last_update_ms` the scene clock (`PausableClock`), `from` the gadget's position,
  `start_scene_ms` the clock plus the travel time to point `start_index` and its wait; then an
  update and the reach check, so a start at a reach point it already passed records nothing. A
  `PointArray` platform takes `start_scene_ms` the clock. Official also emits
  `PlatformStartMoveEvent` to the scene owner for a script start (no consumer yet).
- `stop`, official `stopMove`: no route is `UnknownRoute`; a stopped platform is `Ok` with nothing
  sent; else a `Config` platform simulates to the clock, keeps the reached index and time, moves
  the gadget there, cancels the reach timer and raises `PLATFORM_ARRIVAL` alone for points reached
  since the last update; then `Stopped`, `start_scene_ms`, `last_update_ms` and `stop_scene_ms` the
  clock, and `PlatformStopRouteNotify` to the viewers. A stopped platform keeps its index, so a
  later `start` goes on from the point it stopped at.
- `set_route`, official `SetPlatformRouteId` then `changeRouteId`: the same route id is `Ok` with
  nothing sent, checked first as official; then a `PointArray` platform is `FixedRoute` (official
  "cannot change OffsetPlatform's route id"); route id 0 is `UnknownRoute`. Else an update of the
  old route (`PLATFORM_ARRIVAL` alone, and its stop), then the new id; an id with no route is
  `UnknownRoute` with the id kept and nothing sent, as official `initRouteState` fails after the
  change. Else `start_index` 0, `route_time_ms` 0, `stop_scene_ms` 0, `from` the gadget's position
  and `first_trigger_remains` set (official `initRouteState`); a running platform restarts its temp
  route at the scene clock without a start notify (`OnChangeRoute`); then
  `PlatformChangeRouteNotify` to the viewers.
- `set_point_array`, official `SetPlatformPointArray` then `setupRouteAndStartMove`: only a
  `PointArray` platform (else `NotAPlatform`); an empty point list or more than 1000 points
  (`MAX_ROUTE_POINT_NUM`), a point array 017's `ScenePointArrays` lacks for the gadget's scene
  (looked up before any point, as official `findScenePointArray`), a point id the array lacks, or a
  `Loop` or `Reciprocate` route of fewer than two points is `UnknownRoute(point_array_id)`. Then the
  route replaces the old one, `start_index` 0, and the platform starts even when running
  (`OnSetupPointArrayRoute`, with the start notify).
- `build_route`, official `PlatformRoute::initByPointArray` and `ArrayRoutePoint::toClient`, one
  `RoutePoint` per listed point in list order: `position`, `arrive_range`; `has_reach_event` stays
  false, since official `ArrayRoutePoint::toClient` never writes it (only `toMonsterRoutePoint`
  does; the simulation's reach flag is `isReachEvent`, or the last point of a `OneWay` route,
  `is_trigger_one_way_end`, true by default); `velocity` when above 0, else `time` when above 0,
  else neither; `rotation` when `rotAxis` is zero and `rotSpeed` 0, `rotation_speed { x, y, z:
  rotation, w: rotSpeed in radians }` when only `rotAxis` is zero, else `axis_speed { x, y, z:
  rotAxis, w: rotSpeed in radians }`. A `Reciprocate` route appends the inner points in reverse (`A
  B C` sends `A B C B`). `turn_mode` puts every point at the gadget's position. `route_type` is the
  `RouteType` code. The script's `record_mode` picks the saved point (below); `speed_level` and
  `arrive_range` reach the client only on a monster (049).
- `platform_info`, official `getPlatformInfo`: `route_id` for a `Config` platform with a route
  (0 for an undefined id, kept after a failed `set_route`, as official's null `route_ptr_`),
  `start_index`, `start_route_time` (`route_time_ms`), `start_scene_time` (the later of
  `start_scene_ms` and `last_update_ms`), `is_started`, `stop_scene_time`, `moving_platform_type`,
  `is_active` true, `start_rot` the gadget's rotation as a quaternion (official `fromEuler`, Unity
  order; official takes the simulated start transform, agent), `pos_offset` and `rot_offset`
  always present at official's `PlatformParam` default (all zero, the quaternion's `w` too), and
  the `route` of a `PointArray` platform. It fills
  `SceneGadgetInfo.platform` and the three notifies.
- First sight, official `onEnterPlayerView`: the first time the gadget enters any player's view
  (040's `ViewHooks::entered`, after the appear), a `start_route` platform with a route starts.
  The plan's "starts at spawn" is replaced.
- A suite refresh rebuilds a kept platform: official `PlatformComp` has no `revertInitState`, so
  the base refuses and `cleanSuite` removes it. This replaces "stops a started platform".
- `ROUTE_TYPE` (`RouteType`: `OneWay` 0, `Reciprocate` 1, `Loop` 2, official
  `script_lib_base`) joins `SANDBOX_TABLES`, and so does `ROUTE_RECORD_MODE` (`RouteRecordMode`:
  `None` 0, `Prereach` 1, `Reach` 2).
- Reach events: `PLATFORM_REACH_POINT { param1: config_id, param2: route_id, param3: point }`
  and `PLATFORM_ARRIVAL` with the same fields, raised by the reach timer as above. Every seelie
  puzzle finishes on the first (the court's `GearStart`, `StopPlatform`, the seelie's kill and the
  chest suite); seelie route 310600152 (group 131061695) stops at its `reachStop` points 2, 4 and 6
  and ends at point 10, the only one with `hasReachEvent`. A `PointArray` platform is simulated as
  official `ArrayRoutePoint::initByPointArray`: a leg's time is its distance over `velocity`, else
  its `time`, and a `rotSpeed` turn that takes longer sets it; a point turns to its rotation, by
  `rotSpeed` towards it, or spins about `rotAxis`; a `OneWay` route's last point raises a reach
  unless `isTriggerOneWayEnd` is false; the array's `isSimulateTempRouteByTime` times the temp
  route. Its reach events carry `param2` the point array id and `param3` the point's `point_id`.
  `GetPlatformPointArray` updates the platform and returns `{point_array_id, point_id}`, empty off
  a point array; `SetPlatformRouteIndexToNext` needs a stopped platform with a route and wraps
  `route_index` even on `OneWay`.
- `ClientScriptEventNotify`, official `SceneHandler::onClientScriptEventNotify`, handled in 046's
  `packet.rs`: the source entity is looked up in the sender's scene and must belong to a group,
  else dropped with a log; `event_type` must be `CLIENT_EXECUTE` 10, `AVATAR_NEAR_PLATFORM` 25 or
  `PLATFORM_ARRIVAL` 2701. The event takes `source_eid`, `source_name` (the config id as text),
  `target_eid`, `param1` to `param3` from the first three of `param_list`, and the sender's
  `uid`, and goes to the source's group. `AVATAR_NEAR_PLATFORM` overwrites `param1` with the
  source's config id. `PLATFORM_ARRIVAL` needs a monster on a point array route (official
  `Monster::getMonsterRoute`) whose point at `param1` has a reach event, read through 046's
  `MemberBuilders::arrival_point` (049's `MonsterRoute`); it then carries `param1` the config id,
  `param2` the point array id and `param3` the point id. Anything else is dropped with a log.

### Gears (`gear.rs`)

```rust
/// Official `GearComp` on excel type `Gear`; last times are kept for `ChangeGroupGadget` only.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Gear {
    pub start_value: u32, pub stop_value: u32,
    pub max_start_value: u32, pub max_stop_value: u32,
    pub start_last_time: u32, pub stop_last_time: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GearValue { Start, Stop }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GearSet { Changed, Unchanged }

pub fn gear_value(world: &World, gadget: Entity, which: GearValue) -> Option<u32>;
pub fn set_gear_value(world: &mut World, gadget: Entity, which: GearValue, value: u32)
    -> Result<GearSet, GadgetError>;
```

- Attached by `insert_kind` to excel type `Gear` (official `addGadgetComp` case 25), after the
  gather check, so a gather config wins as official's `else` does.
- The values start at 0, and so do the maxima and last times. Official `GearComp::initByConfig`
  copies six fields of the gadget json's `misc.gear`: `startElemType`, `startValue` (as the
  maximum), `startLastTime`, `stopElemType`, `stopValue` (as the maximum) and `stopLastTime`.
  None is read here, deliberately: nothing in official reads the elem types or last times after
  init, and no 7.2 config sets a maximum, as no official 3.4 config sets a non-zero one. The only
  7.2 block with more than `startElemType` is 70900006 `SceneObj_Gear_Combat_Shooter_Elec`, with
  `startLastTime: 16` and an obfuscated `JDELNJFEIPI: 8`, which is `stopLastTime` (Open
  questions), so that gadget spawns with last times 0 where official gives 16 and 8, which nothing
  reads. `ChangeGroupGadget` sets the maxima and last times (`start_value`, `start_last_time`,
  `stop_value`, `stop_last_time`, as official).
- `set_gear_value` is official `setStartValue` and `setStopValue`: the current value is
  `Unchanged` (official 1) with no notify; otherwise the value is stored, clamped to its maximum
  when it reaches it, and `EntityPropNotify { entity_id, prop_map: {PROP_GEAR_START_VAL 2001 or
  PROP_GEAR_STOP_VAL 2002: ival} }` goes to the gadget's viewers (official `notifyIntProp`;
  `shouldBroadcast` sends both gear props to viewers). Neither value is in `SceneGadgetInfo` or
  the appear's `prop_list` (official `Creature::toClient` sends only `PROP_LEVEL`), and neither
  is saved.
- Official `GearComp::start`: every gear gadget gets a repeating one-second wall timer from its
  spawn, owned by the gadget, which emits `GearTicked { gadget, now_s }` (unix seconds, official
  `now_ms / 1000`) while the gadget holds its `Gear`. 053's `script-world-gadget` runs the
  controller's `OnTimer(context, now)` from it; this crate never sees Lua.
- Gadget controllers: official `LuaConfigMgr::loadAllGadgetScript` reads `GadgetExcelConfig`'s
  `server_script`, trimmed, as `Gadget/<name>.lua`. Neither the 7.2 excel nor any 7.2
  `ConfigGadget` carries that name (checked: no field of either names a `Scripts/Gadget` file),
  so 017's optional `Server/GadgetController.json` overlay (018) maps gadget id to controller,
  seeded from AstaPS-Resource's fan-made `Server/GadgetMapping.json` (agent). Without the overlay
  no gadget has a controller and every controller call is official's "getScript failed".

### Fish pools (`fish_pool/`)

Official `FishPoolComp` (gadget type `FishPool`, case 61) and `MonsterFishComp`, with every rule
of a cast that stays inside the world; items, the team swap, rewards, quests and watchers are the
seam's (069's "`fishing`"), which calls the steps below in official order.

```rust
/// On a `FishPool` gadget whose script entry carries `fishing_id`.
#[derive(Component)]
pub struct FishPool {
    pub pool_id: u32, pub areas: Vec<u32>,
    stocks: BTreeMap<FishStockType, FishStock>,  // gen and max per stock type
    cached: BTreeMap<u32, u32>,                  // fish id to fish owed, official cached_fish_map
    today: u32, today_refreshed_s: u32,
    last_refresh_s: u32, last_disperse_s: u32,
    fish: BTreeSet<Entity>,
    anglers: BTreeMap<Uid, Angler>,
}

/// On each fish monster, official `MonsterFishComp`.
#[derive(Component)]
pub struct Fish { pub fish_id: u32, pub pool: Entity, pub last_shock_s: u32 }

pub enum FishState { None, Cast, Choose, Bite, Qte, End }   // ordered as official
pub enum Enter { Angling, New(Entity) }
pub enum BattleEnd { Cancelled, Hooked(Catch) }
pub struct Catch { pub pool: Entity, pub pool_id: u32, pub fish: Entity, pub fish_id: u32 }

pub fn angling_pool(world: &World, uid: Uid) -> Option<Entity>;
pub fn check_enter(world: &World, player: Entity, pool: EntityId) -> Result<Enter, Retcode>;
pub fn enter(world: &mut World, player: Entity, pool: Entity);
pub fn start(world: &mut World, player: Entity, rod_entity: EntityId) -> Result<(), Retcode>;
pub fn cast(world: &mut World, player: Entity, cast: Cast, has_bait: bool)
    -> Result<Shocked, Retcode>;
pub fn check_bite(world: &World, player: Entity) -> Result<ItemId, Retcode>;
pub fn bite(world: &mut World, player: Entity);
pub fn begin_battle(world: &mut World, player: Entity) -> Result<(), Retcode>;
pub fn check_battle_end(world: &mut World, player: Entity) -> Result<BattleEnd, Retcode>;
pub fn take_catch(world: &mut World, catch: &Catch) -> Result<(), NoReward>;
pub fn empty_after_catch(world: &mut World, catch: &Catch, guest: bool) -> bool;
pub fn finish_battle(world: &mut World, player: Entity, catch: &Catch, end: BattleEnded);
pub fn exit(world: &mut World, player: Entity, notify: ExitNotify);

/// Emitted on every exit, so the seam restores that pool's saved team (official `recoverAvatar`).
pub struct AnglerExited { pub uid: Uid, pub pool: Entity, pub pool_id: u32 }
```

- `insert_kind` attaches it to type `FishPool` when the script entry has `fishing_id` (046's
  `GadgetScript::fishing_id` and `fishing_areas`, Lua keys `fishing_id` and `fishing_areas`);
  official `initByConfig` refuses the pool otherwise, so a pool without one spawns plain. The pool
  row is `FishPoolExcelConfigData` by `fishing_id`. Each pool starts a repeating one-second wall
  timer (official `onUpdateTimer`): the anglers, the dispersal, the fish refresh, the daily count.
- `FishingRules` (resource, from `CONST_VALUE_FISHING`, 7.2 `["10","10","30","50","1",""]`): the
  3.4 getters are not inlined into the sources, so the slot order is an agent pick: 0 the shock
  time, 1 the disperse time (both 10 s, so their order cannot show), 2 the enter and cast distance
  (30), 3 the auto-exit distance (50, larger than the enter distance), 4 the battle minimum (1 s).
- Refresh (official `refreshFish`), every 5 s once 10 s passed a dispersal: the valid stocks are
  `ANY`, `DAY` at the scene owner's game hours 6 to 17 and `NIGHT` otherwise, among the pool's
  `stockList` and `stockGuarantee` keys. Owed fish of a valid stock are kept first, a fish hooked
  (bite or QTE) is kept, any other fish leaves with `VISION_FISH_REFRESH`. Each guarantee
  `(stock, n)` is then filled from the owed fish and, short of that, picked from its stock. Fish
  over `maxNum` leave, unhooked first. The rest up to `maxNum` comes from the owed fish, then from
  `selectFish`: per stock type a draw by `fishWeight` of the valid stocks, capped by the type's
  stock (`rand(minNum..=maxNum)` of its `stockLimitList` row on first use; a max of 0 is
  unlimited). Official's two quirks stay: the guarantee's `cur - n` wraps, and each type's picks
  are owed again for every earlier type. New fish spawn as the fish row's monster at the pool
  plus `rand(-bornRadius, bornRadius)` on x and z (the gadget's `ConfigGadget.fishingZone`), yaw
  `rand(0..=360)`, the row's `initPose`, level 1 (agent: official's `MonsterParam` level is not
  in the sources), with the pool's group vision type, while the pool holds fewer than `maxNum`.
  The state ends 202 when empty, 203 when a live fish is a furniture fish (`fishCateId`), else 0.
- Dispersal (official `refreshDisperse`, `disperseFishPool`): a current avatar of any player in
  the scene within `fishingZone.fleeRadius` of the pool (plane distance), or a hurt fish
  (`CreatureHurt`, official `MonsterFishComp::doHurt`), at most once a second, kills every
  unhooked fish with `VISION_FISH_BIG_SHOCK`; state 201 when any fish was there.
- The cast state machine is official: `enter` (11004 plane distance, 11005 in combat, 0 when
  already angling here; a second pool exits the first with its notify; the pool row's
  `abilityGroup` on every avatar and `teamAbilityGroup` on the team). Every later step answers
  -1 when the player angles at no pool (official's handlers check the current pool first; 11001
  only for an angler missing from it): `start` (a second start is 0; `FISHING_START` with
  `param1` the config id and `param2` the pool id), `cast` (11002 already cast, -1 for an
  unknown bait, 11003 a bait whose `poolIdList` lacks the pool, 609 without the bait, 11004;
  then the filter below), `check_bite` and `bite` (11002, 11007 a fish gone;
  `FishBaitGoneNotify` to the scene), `begin_battle` (11002), `check_battle_end` (out of QTE
  fails as `CANCEL` and is 0; 11006 before the battle minimum; -1 for a fish gone).
- The filter (official `anglerFilterFish`): on a cast, each free fish within its row's
  `fleeRange` of the cast point is shocked (`FishEscapeNotify` `SHOCKED` to the scene, the count
  returned to the seam); any other not shocked within the shock time is attracted within
  `attractRange * bonusRange` and chosen by the least `distance * weight` above 1.19e-7, where
  the bait's feature is official `findFishBaitFeature` over the fish monster's feature tags (the
  smallest positive weight, else a zero weight). The chosen fish's authority goes to the angler
  (`force_authority`), `FishChosenNotify` to the angler, `FishAttractNotify` to the scene. A cast
  that chose nothing filters again each second.
- The timer ends a cast: a bite left past the fish's `biteTimeout`, a chosen fish left 60 s, fail
  it as `TIMEOUT` with `FishBattleEndRsp` to the angler (and `FISHING_TIMEOUT_FLEE` past the
  choice); an angler past the auto-exit distance, or gone, exits. An angler whose player has no
  current avatar is skipped for that tick, no timeout and no refilter (official
  `checkAndExitFishing` answers -1 and `refreshAngler` does nothing else).
- `take_catch` is official `onFishingSucc`'s pool half: the owed count drops, the daily count
  resets on a new day (`RefreshZone`'s timezone, days turning at 4 am as official
  `getTimeOffsetSec`) and refuses past `dailyLimitNum` (`POOL_LIMIT`) unless the fish is in
  `excludeFish`, else counts and sends `FishPoolDataNotify` to the scene. `empty_after_catch`
  is official `isFishPoolEmpty` (nothing owed, every stock spent), setting state 202 for a host.
- `finish_battle`: the fish leaves (`VISION_FISH_QTE_SUCC` on a success, else
  `VISION_FISH_BIG_SHOCK`), the cast ends, `FISHING_QTE_FINISH` (`param1` fish id, `param2`
  success, `param3` rewarded, `param4` max bonus time, the pool as source).
- `exit` (official `doExitFishing`): the cast fails as `EXIT` with no notify, both ability groups
  detach, the rod and bladder leave with `VISION_MISS` only when each id names a client gadget
  the angler created (official `delRodLocalGadget` takes client gadgets only; the creator check
  is the task's, as the ids come from the client), `FISHING_STOP` and `AnglerExited` (with the
  pool entity, so the seam restores that pool's saved team), then `ExitFishingRsp` when notified.
  It runs on `ExitFishingReq`, 053's `StopFishing`, the player leaving its scene
  (`player_leaving`, official `onLeaveScene` and `onDisconnect`) and the pool leaving (every
  angler, notified, and its fish).
- Info: the pool's `SceneGadgetInfo.fish_pool_info { pool_id, fish_area_list, today_fish_num }`;
  a fish's `SceneMonsterInfo.fish_info { fish_id, fish_pool_entity_id, fish_pool_pos,
  fish_pool_gadget_id, last_shock_time }`.
- Save: official `GadgetFishPoolBin` as `GadgetPartBin.fish_pool` (105, official's number): each
  stock's type (official 3.4 values: `ANY` 1, `DAY` 2, `NIGHT` 3), spent and max, the daily
  count and its last refresh, and the owed fish. Anglers and live fish are runtime only, as
  official.

### Weapon gadgets (`weapon.rs`)

```rust
/// Official `AvatarWeaponGadget`: the field avatar's weapon, `ChildOf(holder)`, never saved.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct WeaponGadget { pub item: Entity, pub gadget_id: GadgetId, pub holder: Entity }

/// React system: spawns, respawns or despawns field weapons to match `OnField` and `Equipment`.
pub(crate) fn sync_field_weapons(world: &mut World);
```

- A weapon entity has category `Weapon`, `ChildOf(avatar)` (020 rule) and no `ObjectGuid`, so 021
  skips it; it is rebuilt from `Equipment` and `EquipSummary` on every scene entry. One react
  system, `Phase::World`, `.before(CombatSet::Recalc)`, reconciles every avatar whose `OnField` or
  `Equipment` changed or whose `OnField` was removed: an avatar on the field (`OnField`, `InScene`)
  whose `Equipment.weapon` has an `EquipSummary` naming a `WeaponExcelConfigData` row wants a weapon
  of that row's `gadgetId`; anything else wants none. A weapon of the same item already under
  `OnField.weapon_id` in the avatar's scene stays (a relic change lands here). Else the old one
  leaves with `VISION_DIE` (official `leaveScene`) and the new one is spawned with `SpawnSpec {
  category: Weapon, visibility: Visibility::Hidden, authority: Owner(uid), id:
  SpawnId::Reserved(on_field.weapon_id), .. }` and `VISION_MEET`, at the avatar's transform. Hidden,
  as official `addGridlessEntity`, so no appear goes out. A refused spawn (the id taken) logs and
  leaves no entity. It runs in the same settle as 041's `join_scene`; world-scene never calls this
  crate.
- Official `EquipComp::createAndSetWeaponGadget` gives the new weapon a new entity id on each
  change: the seam calls 039's `renew_weapon_id` for each avatar a weapon wear changed, then
  `send_equip_change` sends `AvatarEquipChangeNotify` naming the new `OnField.weapon_id`, and the
  react pass respawns the weapon under it. The seam is the only sender of that notify, so this
  crate sends none.
- `weapon_scene_info` is not built: player-core's `scene_weapon` already fills `SceneWeaponInfo`
  (gadget, item, guid, level, promote level, affixes) and world-scene's info hook sets its
  `entity_id` from `OnField.weapon_id`. `init_weapon(world, weapon, gadget_id, owner)` is
  official `WeaponGadget::init` for every weapon, avatar, monster and equip part:
  `init_weapon_props`, 042's `init_gadget_props` at level 1 (`Creature`'s default) with the holder
  as owner, at full HP, then the gadget config's abilities through 044's `init_gadget_abilities`
  (official `initAbility(false)`'s `setInitAbilities`). 044's enter info hooks send a field weapon
  entity's ability state as each avatar's `weapon_ability_info`, 044's entity info hook sends it
  as the avatar appear's `SceneWeaponInfo.ability_info` (official `AvatarWeaponGadget::toClient`),
  and `scene_monster_info` sends
  each monster weapon's as its `SceneWeaponInfo.ability_info` (official `WeaponGadget::toClient`).
  Official instantiates them only at the client's ability init finish; here they are instantiated
  at spawn, as for every gadget.
- Monster weapons: 049 calls `spawn_monster_weapon(world, monster, gadget_id)` for each excel
  `equips` entry; their entity ids go into `SceneMonsterInfo.weapon_list`.

### Client-created gadgets (`client.rs`)

```rust
/// The owner is `Gadget::owner`, read by 043's `KillHooks::gadget_owner` as for server gadgets.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct ClientGadget { pub creator: Uid, pub prop_owner: Option<Entity>,
                          pub life: ClientGadgetLife, pub echo: ClientGadgetEcho }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientGadgetLife { UntilDestroyed, ByOwner }
/// Official `GadgetClientComp`'s copy of the create, only echoed back in `ClientGadgetInfo`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClientGadgetEcho { pub target: Option<EntityId>, pub targets: Vec<EntityId>,
                              pub lock_points: Vec<u32>, pub camp_id: u32, pub camp_type: u32,
                              pub async_load: bool, pub peer_id_from_player: bool }
impl ClientGadgetEcho {
    fn from_create(notify: &EvtCreateGadgetNotify) -> Self;
    pub(crate) fn info(&self, owner_entity_id: u32) -> ClientGadgetInfo;
}

fn on_create(world: &mut World, ctx: &HandlerCtx, notify: EvtCreateGadgetNotify);
fn on_destroy(world: &mut World, ctx: &HandlerCtx, notify: EvtDestroyGadgetNotify);
fn on_left_scene(world: &mut World, left: &LeftScene);      // leave scene, disconnect
fn on_owner_died(world: &mut World, died: &CreatureDied);   // ByOwner gadgets
```

`EvtCreateGadgetNotify` (ability bullets, monster arrows, elemental fields, summons; official
`FightHandler::onEvtCreateGadgetNotify`):

1. The sender has a current scene; `config_id` names a gadget row; `init_pos` and
   `init_euler_angles` are finite; `init_pos` is inside the scene's bounds (`SceneLayouts`, a scene
   without one has none); else drop with a throttled `warn!`.
2. `entity_id` is the client's own and is kept, never remapped (official): 039's
   `SpawnId::FromClient` requires it non-zero, free in the scene and of category `Gadget`, else the
   create is dropped with the same `warn!`. 3.4 marks a client id with its peer above its 24-bit
   layout (`entity_id >> 29`). The 7.2 client gives its arrows its own category 20 (`0xA03xxxxx`,
   Open questions), which 039 reads as `CLIENT_ID_BIT` (bit 31) over `Gadget` 4, and counts the
   index as taken under every category with or without that bit. The id is judged by the
   sender's own allocator layout, as official judges by its own: the mark is
   `open_shen_proto::client_entity_mark` of the sender's `ProtocolVersion` (the gate's
   `Version::name`, carried in `TunnelSessionOpen.protocol_version`), or the common
   `ENTITY_CLIENT_MARK` when the gate named none or a name this build's manifest lacks. A non-zero
   mark drops an id failing `EntityId::is_client_allocated(mark)` with the same `warn!`: official
   requires a non-zero peer, and the 7.2 mask 0x7E00000 is the peer field (Open questions); a zero
   mark (v65, v66, v70: no allocator on record) accepts any free `Gadget` id. A 7.2-only build
   judges every sender by 0x7E00000, as before.
3. The owner is looked up among the living entities of the scene (`entity_by_id`; a die record
   has no entity to own it), a hidden (switched-out) avatar included, whose summons go on creating
   gadgets; official 3.4 does not find one off the scene. `is_true_life_time_by_owner` sets `ByOwner`; a
   living owner of a `ByOwner` gadget gets `LocalGadgetOwner` (official
   `setIsLocalGadgetOwner`), and when a non-zero owner id is missing or not alive, push
   `EvtLocalGadgetOwnerLeaveSceneNotify { entity_id }` to the scene's players (official). The
   prop owner is looked up the same way and kept, and `ClientGadgetEcho` keeps what official
   `GadgetClientComp` copies for the appear: `target_entity_id`, `target_entity_id_list`,
   `camp_id`, `camp_type`, `is_async_load` and `is_peer_id_from_player`, and
   `target_lock_point_index_list` (agent), which official 3.4's `ClientGadgetInfo` lacks and the
   7.2 one carries at 9 under the create field's obfuscated name (009).
   The 7.2 create carries `is_true_life_time_by_owner` at 1817, which the client sets whenever
   its `life_by_owner_type` (126) is `V2` or `V3` (009); official 3.4 reads only the bool, so
   the type is not read.
4. The level by the gadget config's `levelOption` (official: 3 the owner creature's level, 1 the
   dungeon revise level, 2 the sender's world level, else the config's `level`; no `combat.property`
   block or a 0 result is 1), then 042's `init_gadget_props` at it, so a client gadget with HP can
   be hit. Its creator is the prop owner, else the owner (official `assignProp`), so a gadget
   with no props of its own copies theirs and is created alive. `DungeonLevel` reads 049's `dungeon_revise_level` for the sender's scene (its
   `SceneReviseLevel` plus 1, adjusted in a dynamic level dungeon), and keeps the config's `level`
   outside a dungeon, as official without a current dungeon. The owner's level is its
   `CreatureLevel`, which only monsters and gadgets carry, so an avatar owner under `Creator` reads
   1 where official `Creature::getLevel` gives the avatar's level (agent): the avatar level is
   player-core's `AvatarCore`, which world-gadget cannot reach until the seam puts a level on field
   avatars.
5. Spawn with `GadgetBornType::PLAYER`, `Gadget { owner, .. }`, `GadgetStateComp(0)`,
   `StateBeginTime`, `ClientGadget`, world-ability's `init_gadget_abilities`, the notify's
   `room_id` (the 7.2 create carries it at 1, 009), then `SpawnSpec { id:
   SpawnId::FromClient(entity_id), authority: AuthorityRule::Owner(holder), visibility:
   Visibility::Range(level), .. }` through 039's `spawn_entities_except` with `VISION_MEET`, the
   sender's uid as `param` and the sender excluded (official), `level` from the gadget row's
   `vision_level`. The holder is the sender, unless an owner was found that is not an avatar and
   `is_peer_id_from_player` (7.2: 914, 009) is unset: then the player holding the owner's
   authority (official `createClientGadget`), the sender while the owner has no holder (agent;
   official sets the owner's peer, 0 without one). Official `notifyEntityAppear` adds a
   client-created entity to every viewer's view, the creator's included, and leaves only the
   creator, whose client already shows it, out of the appear (`VisionContext.exclude_uid`); the
   appear carries `SceneGadgetInfo.client_gadget` (official `GadgetClientComp::toClient`): the
   owner's entity id, then the echo's target, targets, lock points, camp id and type, async load
   and peer flag; `guid` is never sent. The 7.2 create maps all but async load (009), which stays
   false. Its Beyond pair at 2006 and 2028 (`ClientGadgetInfo` 10 and 11 in 7.2) has no base name
   and stays unmapped. Combat and ability entries about the gadget reach its viewers, the creator
   included, and a server-side despawn sends them all the disappear.
   Under `sight_group_with_owner` with an owner found and not switched out, the gadget joins the
   owner's sight group
   (official `getOrCreateSightGroup`): `Visibility::WithOwner(owner)`, or the owner's own root when
   the owner is itself a member, so it is seen exactly while the group's owner is. The 7.2 create
   carries the flag at 8 (009).
6. Forward the notify unchanged by its `forward_type` over the sender's scene (official
   `forwardSendPacket`, 039's `recipients` with no entity); the 7.2 client sends its monster
   arrows `ONLY_SERVER`, which reaches nobody.

`EvtDestroyGadgetNotify`: only the creator may destroy (else drop with a `debug!`); despawn with
`VISION_MISS` through `despawn_entities_except`, the creator excluded (official), and forward by its
`forward_type`. An id already gone is still forwarded (official forwards whether or not it found the
entity), so peers hear a destroy for a gadget the server despawned first. A `ByOwner` gadget is
despawned on its owner's `CreatureDied` and as an avatar owner leaves the scene or the team.
Removing `LocalGadgetOwner` (the owner's death, its despawn
through the component's `on_remove` hook, or an avatar owner leaving the scene or the team through
039's `InfoHooks::avatar_left`) sends `EvtLocalGadgetOwnerLeaveSceneNotify` to the scene's players
once (official `notifyLocalGadgetOwnerLeaveScene` from `Scene::entityDisappear`). A change of
character sends nothing: the 7.3 client kills all it keeps for the owner the notify names, a second
or two later, so Furina's Salon Members, Emilie's case and Escoffier's machine went with every
switch. Official 3.4 does send it there (`changeCurAvatar`), so this departs from it. At a same-scene
re-entry's `EnterSceneReadyReq` (039's `InfoHooks::avatar_hidden` with an `Entering` of the same
scene) it goes out for each marked avatar of the team, the ones off the field too, and the marks
stay. A hidden avatar leaving the scene or the team tells like any other. The server holds no limit
on a player's summons and no lifetime of its own for them: the creator's client ends each with
`EvtDestroyGadgetNotify`, whoever is on the field. Every client gadget of a player
is despawned on that player's `LeftScene`, which a disconnect also emits (official destroy-on-leave
and destroy-on-disconnect lists); a scene's teardown despawns the rest. A same-scene re-entry
destroys none: official `setCurScene` runs `destroyEntityWhenLeaveScene` only when the scene
changes, and 039 emits no `LeftScene` for it. The creator is found by
scanning `ClientGadget`, not through a `CreatedGadgets` set on the player (agent: the event runs
after the player may be gone). `EvtDestroyServerGadgetNotify` (client asking to destroy a server
gadget), official `onEvtDestroyServerGadgetNotify`: a gadget in the sender's scene whose config
sets `canRemoveByClient` is killed with `CHANGE_HP_SUB_KILL_SERVER_GADGET` when alive, then leaves
with `VISION_DIE`; else dropped with a log. Neither the creator nor the authority is checked, as
official. The 7.2 client sends it on 29377, one entity id at 9, for a server entity from the
collider component its gadget factory attaches (009). The 7.2 owner-left
notify's `life_by_owners` only orders the client's handling (a `V3` entry queues it in another
mode); the destroy itself takes every gadget filed under the owner, whatever its type. Official 3.4
never fills the list, so it stays empty.

### Player vehicles (`vehicle.rs`)

Official 3.4 `GadgetVehicleComp`, `Scene::createPlayerVehicle` and `GadgetHandler`'s two vehicle
requests. Game data: the `BinOutput/Gadget` config's `vehicle` block (017's `GadgetConfigs::vehicle`:
`vehicleType` as `VehicleType`, `defaultLevel`, `serverBuffId` as `server_buff_id` (`None` for 0)
and the `stamina` block as `VehicleStamina` (`staminaUpperLimit`, `dashStaminaCost`,
`sprintStaminaCost`, `staminaRecoverSpeed`, `staminaRecoverWaitTime`), left out when
`vehicleType` is `None`); the 7.2.0 pack has 51 excel rows of type `Vehicle` (Skiff, Sorush,
Natsaurus and ParamMove blocks).

```rust
/// Official `GadgetVehicleComp`, attached by `insert_kind` to every excel type `Vehicle` gadget.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct Vehicle {
    pub owner: Option<Uid>,          // official owner_player_wtr; none for a group's vehicle
    pub seats: BTreeMap<u32, Rider>, // official slot_player_map
    pub cur_stamina: f32,
    pub last_cost_ms: u64,           // scene ms, official last_cost_stamina_time_ms_
    pub motion: MotionState,         // official Entity::motion_state_
}
/// Official `VehicleMember`.
pub struct Rider { pub uid: Uid, pub entered_s: u32 }   // wall clock, official getNow
impl Vehicle {
    pub fn check_seat(&self, slot: u32) -> Result<(), Retcode>;   // slot 0 only, then free
    pub fn slot_of(&self, uid: Uid) -> Option<u32>;
    pub fn leave(&mut self, uid: Uid) -> Option<(u32, Rider)>;
    pub fn change_stamina(&mut self, delta: f32, limit: f32, now_ms: Option<u64>) -> bool;
    pub fn proc_stamina(&mut self, stamina: &VehicleStamina, interval: Duration,
                        force_recover: bool, now_ms: Option<u64>) -> bool;
    pub fn set_motion(&mut self, state: MotionState) -> bool;   // true: a dash starts
}
/// Official `VehicleKilledEvent`, an event to the owner's routes.
pub struct VehicleKilled { pub owner: Uid, pub vehicle_type: VehicleType,
                           pub attacker: Option<EntityCategory> }
/// Official `EnterVehicleEvent` (an event) and `ExitVehicleEvent` (run through the hooks).
pub struct VehicleEntered { pub uid: Uid, pub gadget_id: GadgetId, pub vehicle_type: VehicleType }
pub struct VehicleExited { pub uid: Uid, pub vehicle_type: VehicleType, pub seated_s: u32 }
#[derive(Resource, Default)]
pub struct VehicleExitHooks(pub Vec<fn(&mut World, &VehicleExited)>);
pub struct VehicleSpawn { pub scene: Entity, pub owner: Uid, pub gadget_id: GadgetId,
                          pub pos: Vec3, pub rot: Vec3 }
pub fn create_player_vehicle(world: &mut World, spawn: VehicleSpawn)
    -> Result<Entity, VehicleError>;
pub fn enter(world: &mut World, vehicle: Entity, player: Entity, slot: u32) -> Result<(), Retcode>;
pub fn exit(world: &mut World, vehicle: Entity, uid: Uid) -> Result<(), Retcode>;
pub fn riding(world: &World, uid: Uid) -> Option<(Entity, u32)>;   // official getCurVehicle
fn on_leaving(world: &mut World, player: Entity);                // PlayerPhase::Leaving
fn on_scene_despawning(world: &mut World, scene: Entity);        // InfoHooks::despawning
```

- `create_player_vehicle`: the excel row must be type `Vehicle` with a vehicle block, else
  `VehicleError::NotAVehicle` (official makes a configured gadget of another type without the
  comp, which `CreateVehicle` then removes and `CreateVehicleReq` keeps; agent, one 7.2 row,
  73124008). Spawned as official `GadgetParam`:
  state 0, born `NONE`, interactable, no owner entity, at the requested pose with `VISION_MEET`,
  `AuthorityRule::Viewer`; owned by the uid, `cur_stamina` the block's `staminaUpperLimit`
  (official `initByConfig`), level the block's `defaultLevel` through 042's
  `adjust_monster_level` at the world owner's world level (official `refreshProp`). Then official
  `onVehicleEnterScene`: an older vehicle of the same owner and gadget in the scene dies with
  `SUB_REPLACE`. A group's `Vehicle` gadget gets the component with no owner and stamina 0, as
  official `initByConfig` returns early without a player.
- `enter` in official order: the vehicle in a scene (-1), the player's current avatar alive
  (`AVATAR_NOT_ALIVE`; no `Life` counts as alive), the enter distance (`VehicleLimits.enter_m`, slot
  0 of `CONST_VALUE_VEHICLE_CONFIG`, avatar to vehicle in 3D, -1), the vehicle block (-1), slot 0
  only (-1), the seat free (`VEHICLE_SLOT_OCCUPIED`), then off any other vehicle, seated, the
  vehicle's authority forced to the driver's peer and locked there (039's `AuthorityLocked`,
  official `GadgetVehicleComp::canChangeAuthority`) until `exit` frees the driver seat, which lifts
  the lock and the forced hold together (039's `unlock_authority`),
  `VehicleStaminaNotify { entity_id, cur_stamina }` to the driver, then
  `VehicleInteractRsp { entity_id, interact_type: IN, member { uid, avatar_guid, pos } }` to the
  vehicle's scene. Official `onPlayerEnterVehicle` runs between the seat and the slot 0 steps: the
  block's `server_buff_id`, when set, goes on the rider's team through 042's `add_team_buff` with
  its row's time (a refusal is logged). The slot 0 steps also run `procVehicleStamina` with a forced
  recovery over the scene ms since the last cost, unnotified, before the stamina notify. Official
  `triggerVehicleFriends` is the game seam's `vehicle_entered`
  (`src/open-shen-game/src/seam/watcher.rs`). Official `onPlayerEnterVehicle` also keeps the
  rider's last valid place (`BoardedFrom`: 039's `PlayerLocation` last valid position, rotation
  and scene), which `exit` puts back as the last valid place before it takes the team buff off
  (official `onPlayerExitVehicle`'s `setPlayerLastValidLocation`), so a revive or a resume after
  a ride lands where the rider boarded. As an extra guard official lacks, it is put back only
  while the last valid place is still in the scene it was kept in, so an exit after a scene
  change leaves the new scene's place.
  The seat records the wall clock second of the entry, and after the response
  `VehicleEntered { uid, gadget_id, vehicle_type }` goes to the rider's routes: 059's
  `ENTER_VEHICLE` content (the gadget id) and 061's `ENTER_VEHICLE` watcher (the type).
- `exit`: frees the rider's seat (`NOT_IN_VEHICLE` when none), takes the block's team buff off
  the rider (`del_team_buff_id`, official `onPlayerExitVehicle`; none for a player gone from the
  world), then the `OUT` response, with the same member, to the vehicle's scene, then
  `VehicleExited { uid, vehicle_type, seated_s }` (the
  seconds since the entry, 0 when the clock went back) to each `VehicleExitHooks` hook, where the
  seam feeds 061's `VEHICLE_DURATION`. Every exit raises it, a death's and a scene leave's too,
  as all run official `exitVehicle`. A hook, not a queued event: official notifies inline, and a
  player leaving the world is saved and removed before the signal queue settles.
- Stamina, official `changeCurStamina`, `procVehicleStamina` and `notifyStamina`. A change of no
  more than `f32::EPSILON` does nothing; a gain stops at `upper_limit`, a cost at 0 and stamps
  `last_cost_ms` with the vehicle's scene clock. A notify (`VehicleStaminaNotify { entity_id,
  cur_stamina }`) goes to the slot 0 rider only, and only when the value moved. A step over an
  interval: kept motion `SKIFF_DASH` without a forced recovery costs `dash_cost_per_s` per
  second; otherwise, once `recover_wait_s` has passed since the last cost, it gains
  `recover_per_s` per second (at most 100000 a step). 042's `StaminaHooks::vehicles`
  (`VehicleStaminaHooks { tick, max, change }`) reach it from crates below this one:
  - `tick`: 042's 200 ms timer, in the branch where the avatar would recover and before that
    recovery (official `procStaminaInTimer`'s default branch), steps the vehicle the player rides
    in slot 0 and notifies.
  - `max` and `change`: 045's `AbilityCostStaminaMixin` on a non-avatar costs `(max * ratio +
    delta) * 0.3` of a vehicle's own stamina, and `ReviveStamina` on a non-avatar target fills a
    vehicle's; both notify (official `handleMixinInvokeEntry` and `reviveStaminaHandler`).
  - The motion: an `ENTITY_MOVE` route after 039's (`on_vehicle_move`) keeps a vehicle's motion
    state as official `Entity::setMotionState` (`NONE`, `NOTIFY`, `LAND_SPEED`, `FORCE_SET_POS`
    and the same state keep it), and a turn into `SKIFF_DASH` costs `sprint_cost` once, notified
    (official `GadgetVehicleComp::setMotionState`).
- Riders: an `ENTITY_MOVE` route after 039's and `on_vehicle_move` (`riders::carry_riders`)
  passes a vehicle's applied move to every seated rider through 039's `carry_rider`, as official
  `SceneHandler::processVehicleExtraMove` runs each rider's current avatar's `setMotionInfo` with
  the vehicle's `MotionInfo` (039 drops a refused move, so no later route sees it), a landing
  at x and z below `f32::EPSILON` keeping the avatar's x and z as official. The seated
  avatar, the player location and the sight centre follow the vehicle; official has no other
  rule keeping a vehicle in its rider's view. A move in `MOTION_DESTROY_VEHICLE` carries no rider
  and kills the vehicle instead (the same function's other branch, `subCurHpToZero` with
  `CHANGE_HP_SUB_KILL_SELF` and no killer); its leave takes the riders off (`exit_all`). Tests
  (`riders.rs`): `a_rider_sailing_far_from_where_it_boarded_keeps_its_boat_in_sight`,
  `a_destroy_vehicle_move_kills_the_vehicle_and_leaves_its_rider_behind` (WLD-421).
- Killed: a vehicle with an owner still in the world, dying through its HP (042's
  `CreatureDied`, subscribed before the gadget death pipeline), raises `VehicleKilled { owner,
  vehicle_type, attacker }` (official `onDie`): the killer's top owner through the gadget owners,
  else the killer, as its entity category. The seam feeds 061's `VEHICLE_KILLED_BY_MONSTER`
  (p0 the vehicle type, counted when the attacker is a monster; 7.2's row 81077 carries a p1 3.4
  never reads). A replace or a guest's leave kills too, with no attacker.
- Locations: 039's `InfoHooks::scene_locations` fills `ScenePlayerLocationNotify.vehicle_loc_list`
  with every owned vehicle of the scene, by owner uid then gadget id (official
  `player_vehicle_map_`): `owner_uid`, `gadget_id`, `entity_id`, `pos`, `rot`, `cur_hp`, `max_hp`
  and `uid_list`, the seated uids still in the world (official `getInVehicleUidVec`).
- `VehicleType` is official 3.4 `data::VehicleType`: `Ship` 1, `Skiff` 2, then the post-3.4
  names as recovered from the 7.2 client: `Sorush` 3, `Natsaurus` 4, `ParamMove` 5 (the 7.2
  achievements 81335 and 81336 name type 3 with a Sorush gadget list in a later param 3.4 never
  reads). Any other name reads as `Unrecovered` with no code, so its events move no watcher.
- `VehicleInteractReq` (`on_notify`, official `onVehicleInteractReq`): the entity in the
  sender's scene that carries `Vehicle`, else nothing is sent (official only logs `ENTITY_NOT_EXIST`,
  `GADGET_NOT_EXIST` and `GADGET_NOT_VEHICLE`); `IN` enters at `pos`, any other type exits. Success
  answers only through the scene broadcast; a refusal answers the sender with the retcode,
  `entity_id`, `interact_type` and `member { avatar_guid, pos }`.
- Leaving: a vehicle leaving its scene gets every rider off first, as official
  `onBeforeLeaveScene`: 039's `InfoHooks::leaving` runs `exit_all` inside `despawn_entities` (a
  death, `destroy`, a script or group removal), and `on_scene_despawning` (039's
  `InfoHooks::despawning`) does it for each vehicle of a despawning scene, whose members go
  without `despawn_entities`. `destroy` also gets them off before its kill. A player leaving its
  scene (a transfer, or 041's `leave_world`: logout, kick, a lapsed reconnect grace, co-op leave)
  gets off its vehicle in `on_leaving`, 039's `InfoHooks::player_leaving`, which `leave_scene`
  runs once the avatars have disappeared but still hold the field. Official `Scene::playerLeave`
  deletes the avatar entities, then `PlayerVehicleComp::onLeaveScene` exits with the player's
  current avatar guid; so the `OUT` member keeps that guid, and the exit lands before the save
  and before a room the rider was last in despawns. 039's `LeftScene`, which only `leave_scene`
  emits after that hook: a player other than the world owner loses its vehicles in that scene
  with `SUB_PLAYER_LEAVE` (official `clearPlayerVehicle`). `destroy` is a kill; one its HP rules refuse
  still leaves dead.
- Tests (`vehicle.rs`): `a_rider_leaving_the_world_gets_off_before_its_save`,
  `a_guest_logging_out_seated_tells_the_scene_its_avatar_guid`,
  `a_rider_last_out_of_a_room_gets_off_once_before_the_room_despawns`,
  `a_vehicle_removed_from_its_scene_drops_its_riders`. In-game: log out while seated; in co-op,
  the guest logs out seated and the host sees the vehicle emptied.
- Appear: `SceneGadgetInfo.vehicle_info { owner_uid, cur_stamina, member_list }`, each member its
  slot and avatar guid without a uid, as official `toClient`. 039's `InfoHooks::entity` gives an
  in-scene avatar of a rider `SceneAvatarInfo.cur_vehicle_info { entity_id, pos }` (official
  `fillVehicleInfo`), plus `gadget_id`, `vehicle_type` and the vehicle's current pose as
  `enter_pos` and `enter_rot`, which the 7.2 client reads without a null check.
- `CreateVehicleReq` is the seam's (032, `seam/scene.rs`), since the point record is player-core's:
  the sender in a scene (-1), the point unlocked on the world owner's record
  (`VEHICLE_POINT_NOT_UNLOCK`), then `vehicle_id` echoed, the point's config in that scene (-1),
  `check_create` (official's plane distance from the request position to the point,
  `CREATE_VEHICLE_POS_INVALID` past `VehicleLimits.create_m`, then the player's cooldown,
  `CREATE_VEHICLE_IN_CD` while the wall clock is before `LastVehicleCreate` plus `create_cd_s`),
  `create_player_vehicle` (-1 on a refusal), `start_create_cooldown` (official stamps only a
  summon that succeeded; runtime only, as official never saves it) and the new `entity_id`. A
  script's `CreateVehicle` neither checks nor stamps, as official `Scene::createPlayerVehicle`.
- 053's `CreateVehicle` (`open-shen-script-world-gadget`, `vehicle.rs`) calls
  `create_player_vehicle` for a uid in the frame's scene.
- The ride distance (`check_ride_distance`, an `ENTITY_MOVE` route after `carry_riders`):
  official `Avatar::checkMoveSpeed` runs `checkVehicleDistance` on every move of the player's
  current avatar, so a move of the rider's current avatar whose plane distance from its vehicle
  passes `VehicleLimits.ride_m` gets the rider off. The vehicle's own moves carry the avatar onto
  the vehicle, so only the avatar's own moves can trip it. Official checks a move the speed check
  refused too; here 039 drops such a move first (speed checks are off by default). Official
  `setMotionInfo` runs no check on a `NONE`, `FIGHT` or `LAND_SPEED` move, and checks a
  `FALL_ON_GROUND` move whose x and z are below `f32::EPSILON` (signed) at the avatar's kept x and
  z; here 039's `landing_pos` gives the same position. A vehicle whose config lists no `seats`
  (the 7.2 client's remote-control vehicles; 3.4 had none) is never checked, so it cannot be
  stricter than official. The exit's `VehicleInteractRsp` carries `interact_reason`
  `SPEED_CHECK`, as 7.2 official tags its forced exits.
- The transfer exit (`exit_on_far_transfer`, 039's `InfoHooks::avatar_hidden`): official
  `disappearInCurScene` runs `onDisappearInCurScene` when a same-scene entry hides the avatar at
  `EnterSceneReadyReq`, so a rider whose `Entering` destination lies farther than
  `VehicleLimits.transfer_m` from its vehicle in 3D gets off, its reply carrying
  `interact_reason` `ENTER_SCENE`. A team switch hides the avatar with no entry running, so it
  gets nobody off. Official skips the check on a client relogin; a login's entry is never
  same-scene here, so the same holds.
- The slots: `enter_m` (slot 0, 30 m) and `create_m` (slot 3, 50 m) are inferred. Of the three
  left (`[5, 1, 10]`), `ride_m` takes 10 m (slot 4) and `create_cd_s` 1 s (slot 2), the most
  lenient values the inferred checks leave, so neither refuses more than official;
  `transfer_m` takes the slot left over (slot 1, 5 m), which refuses more than official if
  official's transfer distance is slot 4 (`079#vehicle-const-slot-order`).
- Built since: `VehicleDashEvent` as `VehicleDashEnded` (`vehicle.rs`) and `VehicleFriendsEvent`
  from the game seam's `vehicle_entered`, both feeding 061's watchers
  (`crates/open-shen-player-watcher/src/table.rs`). Not built: `VehicleInteractRsp.vehicle_type`
  and `gadget_id`, which 3.4 does not set.

### General rewards (`reward.rs`)

Official `GadgetGeneralRewardComp` on a gadget a script gave a `GroupGadgetGeneralRewardParam`
(053's slab camp, Aster mid and treasure map spot bindings). Taken through 032's
`GadgetInteractReq`, which answers `INTERACT_TYPE_GENERAL_REWARD` (8), like the statue and the
blossom chest: the seam finds it before `interact::plan`.

```rust
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct GeneralReward {
    pub reward_id: RewardId,
    pub drop: Option<RewardDrop>,
    pub player_drops: BTreeMap<Uid, RewardDrop>, // official `qualify_info_map`, over `drop`
    pub qualified: BTreeSet<Uid>,
    pub remaining: BTreeSet<Uid>,
    pub resin: u32,       // original resin per take, 0 for none
    pub dead_time_s: u32,   // unix, 0 until a co-op take starts `destroy_cd_s`
    pub destroy_cd_s: u32,  // the script creators all pass 10
}

pub struct GeneralRewardPlan { pub gadget: Entity, pub uid: Uid, pub cost: Option<ItemCount>,
    pub reward_id: RewardId, pub drop: Option<RewardDrop>, pub auto_pick: bool }

/// Official `TakeGeneralRewardEvent`, to the taker's activities (062).
pub struct GeneralRewardTaken { pub uid: Uid, pub group_id: GroupId, pub gadget_id: GadgetId }

pub fn is_general_reward(world: &World, gadget: Entity) -> bool;
pub fn plan(world: &World, player: Entity, gadget: Entity, cost_type: ResinCostType)
    -> Result<GeneralRewardPlan, Retcode>;
pub fn apply(world: &mut World, plan: &GeneralRewardPlan);
```

- `plan` is official `interactCheck`, read-only, first failure wins: past a nonzero `dead_time_s`
  `GENERAL_REWARD_LIFE_TIME_OVER` (821); the uid not qualified `GENERAL_REWARD_NO_QUALIFICATION`
  (820); not remaining `GENERAL_REWARD_HAS_TAKEN` (822); `RESIN_COST_TYPE_MATERIAL` `FAIL`, since
  no creator gives a material cost (official's -1 for an empty `item_param`); any other cost type
  costs `resin` original resin, which the seam checks as `RESIN_NOT_ENOUGH` (660).
  `auto_pick` is the gadget's script `autopick` (official copies `is_auto_pick` from the script
  config at creation). The planned drop is the taker's own `player_drops` entry when it has one
  (official keeps a `GeneralRewardBin` per qualified uid; 051's scene play reward pays each
  player its own world level's column), else `drop`.
- The seam's take, official `interact` in order: on `Start` only the checks. On `Finish`, under
  `ACTION_REASON_TAKE_GENERAL_REWARD`: with no `drop_id`, the reward id's items through a strict
  bag check and `grant` (a refusal answers before anything is paid; reward id 0 grants nothing,
  as official's "both empty" warning); with a `drop_id`, `drop_num` rolls at the taker's level,
  to the bag when `auto_pick` and the strict check pass, else dropped at the gadget as
  `Scene::dropItems` (a failure answers its retcode). Each `drop_map` drop then rolls its count
  and drops at the gadget, a failure only logged. Then the resin is paid and `apply` runs.
- `apply` removes the uid from `remaining`, sets state `ChestOpened` (102), emits
  `GeneralRewardTaken`, and raises `EVENT_GENERAL_REWARD_TAKEN` on the group (source the gadget,
  `param1` its config id, `param2` its gadget id). The last taker, or any take outside co-op,
  destroys it; in co-op a first take with `dead_time_s` 0 and a nonzero `destroy_cd_s` sets
  `dead_time_s` to now plus `destroy_cd_s` and starts a wall timer, and every co-op take sends
  `GadgetGeneralRewardInfoNotify` (7.2 id 23495) to the gadget's viewers.
- Destroy is official `destroySelf`: interaction off, dead (`ANY_GADGET_DIE` as the blossom
  chest), `VISION_DIE`, then `EVENT_GENERAL_REWARD_DIE` (`param1` the config id). The life timer
  destroys it once its `dead_time_s` passes.
- The appear's `GadgetGeneralRewardInfo` carries `resin`, `dead_time` and both uid lists
  (official `fillGeneralRewardInfo`).
- The take and its drops count under the creator's `item_limit` (official `item_limit_type`),
  and the destroy emits `GeneralRewardDestroyed` for the scene owner (official
  `GeneralRewardDestroyEvent`, read by the game seam's Aster camp finish).
- Not built: `is_general_reward_hiden` (official copies it into the take's `ActionReason`, so the
  `ItemAddHintNotify` says hidden), `open_state_set` (official's check answers 820 to a gadget state
  outside a non-empty set) and a material `item_param`: no 3.4 or 7.2 creator sets any of them, so
  official's defaults hold (shown, any state, no material cost); open state 45 set by the check (as
  the blossom chest), the other `TakeGeneralRewardEvent` observers (official `AsterActivity`'s mid
  collect count and its `AsterMidInfo` notify; `TreasureMapActivity`'s spot take: bonus challenge,
  `done_group_map`, the spot group's unregister and region progress; 062 has no Aster kind and
  registers no drawn spot group, so only the slab camp kind reads `GeneralRewardTaken`), world
  reward points (`onInteractRewardPoint`, `onDestroyRewardPoint`), the `TRIGGER_TAKE_GENERAL_REWARD`
  watcher, and saving the component with the group (official `toBin`): a group unload loses the
  gadget, as every script-made gadget here.
- Tests (`reward.rs`): `a_take_checks_life_qualification_and_taken_in_official_order`,
  `resin_costs_original_resin_and_a_material_cost_type_is_refused`,
  `a_single_player_take_opens_reports_and_destroys_the_gadget`,
  `a_coop_take_keeps_the_gadget_for_its_destroy_cd_and_notifies_its_viewers`,
  `the_last_coop_taker_destroys_it_at_once`, the appear test with the resin; the seam's
  (`interact.rs`): `a_general_reward_take_grants_its_reward_once_and_a_start_only_checks`,
  `a_general_reward_take_pays_its_resin_and_refuses_when_short`,
  `a_general_reward_drop_goes_to_the_bag_when_auto_picked`. Whether the client shows and
  removes the gadget is an in-game check.

### Multiple claims (`claim_times`, 7.2)

The 7.2 client claims a ley line chest or a domain's reward tree twice for twice the original
resin ("Use 40 Original Resin to claim 2 times"): `GadgetInteractReq.claim_times` (7.2 field 1,
recovered, 009) is 2 with `resin_cost_type` `NORMAL`. Official 3.4 has no such field; its only
multiple claim is condensed resin, which pays one item for `CONDENSED_ROLLS` rolls. The 7.2 one
pays the cost `times` times and rolls the drop `times` times, so a double claim is two single
claims at once (agent).

```rust
// reward.rs
/// Claims one 7.2 request pays for at once; the client offers no more than two.
pub const MAX_CLAIM_TIMES: u32 = 2;

/// 0 and 1 are one claim; more only with original resin, up to `MAX_CLAIM_TIMES`.
pub fn claim_times(cost_type: ResinCostType, times: u32) -> Result<u32, Retcode>;
```

- `claim_times` refuses more than one claim with any other cost type, and more than
  `MAX_CLAIM_TIMES`, with `GADGET_INTERACT_PARAM_ERROR` (official's answer to a bad cost type).
- `blossom_chest::plan` and 050's `statue::plan` take the requested times: the original resin
  cost is multiplied by it and `drop_count` is it. A free chest stays free. General rewards keep
  one claim (no 7.2 page offers a double take on them; the seam ignores the field there).
- Tests (`reward.rs`): `one_claim_is_the_default_and_original_resin_allows_two`,
  `more_claims_than_two_or_with_another_cost_type_are_refused`; (`blossom_chest.rs`):
  `a_double_claim_pays_twice_the_row_resin_for_two_rolls`. The paid resin and the doubled drop
  are an in-game check.

### Resin stand-ins (7.2)

The 7.2 client's claim dialog offers Condensed, Fragile and Transient Resin and Primogems besides
original resin, as `ResinCostType` 2, 6, 7 and 8 (the maintainer-supplied 7.2 version dump).

```rust
// reward.rs
pub enum ClaimCost { Items(ItemCount), Primogems }
/// `None` for a cost type that is no stand-in; else the claim's cost or its refusal.
pub fn stand_in_cost(world: &World, cost_type: ResinCostType, original: Option<ItemCount>)
    -> Option<Result<ClaimCost, Retcode>>;
```

- Condensed, Fragile and Transient Resin pay one item of their `[item, replaced]` const
  (`CONST_VALUE_CONDENSE_RESINRE_PLACE_RESIN_COUNT`, `CONST_VALUE_FRAGILE_RESIN_PARAM`,
  `CONST_VALUE_TIMING_RESIN_PARAM`); Primogems are valid where one resin purchase
  (`CONST_VALUE_RESIN_PARAM` slot 3) is `CONDENSED_ROLLS` claims of the cost. Each pays
  `CONDENSED_ROLLS` rolls, and only where the claim costs exactly the replaced original resin
  (`INVALID_REPLACE_RESIN_COUNT`).
- The seam prices `Primogems` at 054's `purchase_price` (`RESIN_BOUGHT_COUNT_EXCEEDED` past the
  day's list, `HCOIN_NOT_ENOUGH`) and counts the claim as that day's purchase (agent pick).
- `blossom_chest::plan` and 050's `statue::plan` both call it; `BlossomChestPlan.cost` is
  `Option<ClaimCost>`.
- `BlossomChestPlan.item_limit` is the chest's `BlossomRefresh` row's `itemLimitType`, else
  `BLOSSOM_CHEST_DROP`, as official `createBlossomChestByGroup`; it is read at the claim, since
  the save keeps the refresh id and not official `BlossomChestBin`'s `item_limit_type`.

### Death (`death.rs`)

A gadget with HP dies through 042: a hit takes its HP to zero, or a script kill
(`KillEntityByConfigId`, `KillIfAlive`, a suite kill) does it with `HpReason::SubScript`, as
official `ScriptLib::killEntity` calls `subCurHpToZero`. There is no `die` or `DieCause`: an
interaction death (chest, gather, trifle, env animal) keeps its own path. A `KillIfAlive` of an
HP-less gadget sends its dead state and runs the same pipeline from `die_by_script`; a `Kill` of one,
or a kill 042 blocks, despawns it with `VISION_DIE` and no event.

```rust
pub struct GadgetDied { pub scene: Entity, pub entity_id: EntityId, pub pos: Vec3, pub rot: Vec3,
    pub killer: Option<Uid>, pub gadget_id: GadgetId, pub group_id: GroupId,
    pub config_id: ConfigId, pub owners: Vec<Uid>, pub drop: Option<DropId> }
/// Official `drop_id_`: the script's nonzero `drop_id`, never on a chest.
pub struct DieDrop(pub DropId);
pub(crate) fn on_creature_died(world: &mut World, died: &CreatureDied);
```

On world-combat's `CreatureDied` for a gadget, in official `Gadget::onDie` order:

1. Emit `GadgetDied`. The seam's route rolls `drop` alone, once per owner at that owner's
   `PlayerLevel` with a count of 1 (official `Gadget::dropDie` through
   `Entity::dropItemsForPlayers`, whose `processDropNode` reads the receiving player's level;
   `Scene::getOwnPlayer` there only builds the guest-ban list), under `GADGET_DIE`, then
   `check_loose` and `grant` as above. Owners are the killer, else the world owner (agent:
   official's `getDropSurroundPlayers` range is unrecovered).
2. A gather point records its refresh time (official `GatherComp::setGatherTime`).
3. Despawn with `VISION_DIE`.
4. `on_member_died(Killed)` (046), then raise `ANY_GADGET_DIE { param1: config_id, source_eid,
   uid: killer }`. A script kill settles after its action, so when a create in that action has
   refilled the slot the death is recorded as `Removed` (no dead or one-off record) and the event
   still raised. A one-off is recorded at the kill itself, HP or script (`record_oneoff_death`,
   official `Group::onGroupGadgetDieEvent` runs at the kill), so a create of it in that action is
   refused as official `Group::createGadget` refuses a dead one-off.
   A script kill (`remove_member`) runs the death from the kill instead (`die_by_script`), as
   official `Gadget::onDie` runs inside `subCurHpToZero`, and marks the gadget `ScriptDeath` so
   the `CreatureDied` pass skips it. It queues, in official order (`dropDie` and the quest event,
   then `OnDie`, then the group event), `GadgetDied`, then `GadgetDying` (the hooks with the
   gadget still there, the gather refresh, `VISION_DIE` and the dead record), then
   `ANY_GADGET_DIE`, all ahead of whatever the action does next (test
   `a_script_kill_runs_the_die_effects_then_on_die_then_raises_its_death`). `OnDie` cannot run
   inside the action's own Lua call, so a later line of that action does not see it yet. The HP
   path above queues the same three through the same routine (`die`), so its `OnDie` also runs
   after the drop and before `ANY_GADGET_DIE` (test
   `a_gadget_killed_through_its_hp_runs_the_die_effects_then_on_die_then_raises_its_death`).
   Until `GadgetDying` runs, the dead gadget is marked `Dying`, and a group removal of any mode
   (a refresh, a suite change, `KillEntityByConfigId`) leaves it to that queued leave, so a hit
   killing two members whose first trigger removes the second still runs the second's `OnDie`,
   `VISION_DIE` and dead record once (official ran them before any trigger; test
   `a_hit_killing_two_one_offs_whose_first_trigger_refreshes_runs_both_deaths_once`).
   `SetGadgetHp` taking a
   gadget to zero HP is a script kill too (official `setCurHpPercent` ends in `onDie`). A kill
   then an unload of the same group in one action runs the whole death and still delivers
   `ANY_GADGET_DIE` to the unloading group, all of it queued ahead of the unload's finish (agent:
   kept; test `a_gadget_script_killed_then_unloaded_at_once_still_raises_its_death_to_its_group`).
   A group whose option kills its worktop and then starts a gear whose state change starts
   a trigger challenge counting `ANY_GADGET_DIE` (group 133001565, challenge 201) so never counts
   the worktop (test `a_script_kill_before_the_challenge_it_leads_to_does_not_count_toward_it`).

A monster weapon (`MonsterWeapon`, official `MonsterWeaponGadget`) killed through its HP runs the
same pipeline: official `Creature::changeCurHp` calls the virtual `onDie`, which no weapon class
overrides (`WeaponGadget::onChangeHp` only drops the HP-percent group event), so `Gadget::onDie`
runs whole and ends in `leaveScene(VISION_DIE)`. `MonsterWeaponGadget::leaveScene` then calls
`Monster::delWeaponGadget(attach_to, is_clear_entity, is_by_die)`. Here `GadgetDied` carries the
weapon's gadget id with no group, config or drop, and `GadgetDying`'s leave takes the weapon out of
its monster's `weapons` before the despawn, so the monster's next appear no longer carries it.
- A weapon marked `Dying`, or whose `Life` is no longer alive while its `CreatureDied` is still
  queued, stays out of its monster's leave set (`leaving_with`), as `leaving_with_owner` does for
  dying sub creatures: a monster leaving in the same settle no longer drops the weapon's death,
  `OnDie` or leave.
- 053's controller calls (`gadget_call`) take a weapon's gadget id from `MonsterWeapon`, as
  official `Gadget::getScript` serves every gadget class, so a weapon whose gadget id has a
  `GadgetController` row runs its controller, `OnDie` included. No 7.2 monster weapon has one.
- Agent: a weapon already dropped or thrown (out of `weapons`) is despawned too; official's
  `delWeaponGadget` fails to find it and keeps the dead gridless entity, which no client sees.
- Not built: `delWeaponGadget`'s `Scene::onMonsterDelWeapon`, which only feeds the mist trial
  stats (062's kill shield count).
- Tests: `a_monster_weapon_killed_through_its_hp_dies_as_a_gadget_and_leaves_its_monster`,
  `a_dying_weapon_keeps_its_own_leave_when_its_monster_leaves_first`,
  `a_dead_weapon_whose_death_is_still_queued_outlives_its_monsters_leave`, script-world-gadget's
  `a_dead_monster_weapon_runs_its_gadget_controllers_on_die`. In-game: break a shield hilichurl's
  wooden shield and walk out of sight and back (WLD-433); the shield breaks of WLD-267 and WLD-306
  run this path too and are rerun.

`Dying` holds the signal queue's `clears` count from the death. A clear (a settle guard trip, a
wake panic's recovery) drops the queued `GadgetDying` or `MonsterDying`, so the react system
`finish_stranded` runs the leave of every `Dying` entity stamped before the latest clear, in
entity id order: `OnDie`, the despawn and the records, a monster's `OnDie` with no hit element. A
death during that react pass carries the current count and keeps its queued leave. The rerun
happens once: it restamps `Dying` as retried first, so a leave that panics again (its own panic
clears the queue once more) is not rerun on every settle until the panic limit stops the world;
the second strand logs a warning and drops `Dying`, leaving the dead entity to a later group
removal. A leave that panicked after `OnDie` runs `OnDie` a second time on the rerun. Tests (no
in-game check: a trip needs 4096 signals in one settle):
`a_gadget_death_whose_leave_a_queue_clear_dropped_still_leaves`,
`a_monster_death_whose_leave_a_queue_clear_dropped_still_leaves`,
`a_stranded_death_whose_retry_fails_too_is_not_retried_again`, and ecs's
`settle_trips_after_4096_signals_and_clears_the_queue` counting the clear.

### Ability executors (`ability.rs`)

`init_world` registers in 045's `Executors`: the actions `CreateGadget`, `Summon`
(`monster/summon.rs`), `KillServerGadget`, `ChangeGadgetState`, `CreateMovingPlatform` and
`DropSubfield`; the mixin hook `ServerCreateGadgetOnKillMixin` (`on_owner_killed`), and none for
`WindSeedSpawnerMixin`, which no 7.2 ability config holds. `FieldEntityCountChangeMixin` and
`ScenePropSyncMixin` keep only their invoke for the recover info, so world-ability registers them
beside its `MixinState` (agent); `MoveStateMixin` has no official hook. There is no `SpawnTrifles`
intent: `GenerateElemBall` runs here (`elem_ball.rs`) and spawns its trifles itself. What was
built and what waits is in the 20:59:25 progress line of 11-20-2026, as corrected at 22:26:41:
a created gadget is `Viewer`, first held by its owner's authority peer (official
`setAuthorityPeerId` only seeds it), and a moving platform carries `AbilityGadget` as well.
Under `sightGroupWithOwner` a created gadget or moving platform joins its owner's sight group, as
a client gadget does (official `createGadgetHandler`, `createMovingPlatformHandler`), and a
`Summon` its summoner's (official `summonHandler`). All three copy the owner's group vision type
(world-scene's `GroupVisionType`) onto what they create before its appear. An
`Ability` platform has no route: official `PlatformComp::init` routes it by the gadget config's
`move.route` with the offsets, which nothing here reads, since nothing server-side starts an
ability platform (agent). 060's
`SetGadgetState { uid, group_id, config_id, state }` is executed by 032, which resolves the
gadget with 046's `find_group` and `member` and calls `set_state`.

### Errors

```rust
#[derive(Debug, thiserror::Error)]
pub enum SpawnError {
    #[error("gadget {0} is not in GadgetExcelConfigData")]
    UnknownGadget(GadgetId),
    #[error("monster {0} is not in MonsterExcelConfigData")]
    UnknownMonster(MonsterId),
    #[error("npc {0} is not in NpcExcelConfigData")]
    UnknownNpc(NpcId),
    #[error("scene {0:?} has no free entity id")]
    NoEntityId(Entity),
}

#[derive(Debug, thiserror::Error)]
pub enum GadgetError {
    #[error("{0:?} is not a gadget")]
    NotAGadget(Entity),
    #[error("{0:?} is not a worktop")]
    NotAWorktop(Entity),
    #[error("{0:?} is not a platform")]
    NotAPlatform(Entity),
    #[error("route {0} is not in the route data")]
    UnknownRoute(u32),
    #[error("{0:?} follows a point array, its route id is fixed")]
    FixedRoute(Entity),
}

/// Why `create_player_vehicle` made no vehicle, official's null gadget.
#[derive(Debug, thiserror::Error)]
pub enum VehicleError {
    #[error("gadget {0} is no Vehicle with a vehicle config")]
    NotAVehicle(GadgetId),
    #[error(transparent)]
    Spawn(#[from] SpawnError),
}
```

### Functions for 053

`set_state`, `set_interactable`, `set_talk_state`, `set_options`, `del_option`,
`platform::{start, stop, set_route, set_point_array, point_array_point}`,
`gadget_state(world, gadget) -> Option<u32>`, `reset_state`, `state_begin_time`, `Gear` with
`gear_value` and `set_gear_value`,
`spawn_world_drops` (for `ScriptLib.DropSubfield`-style calls), all by entity; 053 resolves `(group, config_id)` through
046's `member`.

## Persistence

Tag `world-gadget/gadgets`, scope `Group`, schema 1, on the group root, holding the gadgets of
that group that are `persistent` in the script or chests (official `GroupGadgetBin` map):

```proto
message GroupGadgetsCompBin { map<uint32, GadgetPartBin> gadgets = 1; }   // by config id
message GadgetPartBin {
  uint32 state = 1;
  bool interact_disabled = 2;
  uint32 talk_state = 3;              // official GroupGadgetBin gadget_talk_state
  WorktopPartBin worktop = 101;       // official GroupGadgetBin field numbers kept for 101 to 107
  PlatformPartBin platform = 102;
}
message WorktopPartBin { repeated uint32 options = 1; }
message PlatformPartBin {
  uint32 route_id = 1; int32 point_index = 2; bool running = 3; uint32 point_id = 4;
}
```

`PlatformPartBin` is official `GadgetPlatformBin` 1 to 4 (`point_index` an `int32` as there), as
official `toBin`: a `Config` platform is simulated to the save and keeps its `route_id`, the
simulated index and its run state only when that index is not 0 and it is off its temp route,
else nothing; a `PointArray` platform with a point array set keeps official `getPointIdToSave`'s
`point_id`: by `record_mode`, `Prereach` the route's last point (a `Reciprocate` route's last is
its first inner point on the way back), `Reach` its first, else the point last reached. The
part's `platform` is 102, not official 101, which `worktop` already holds. Applied as
official `fromBin`: the point id always; a nonzero route id, the index and the run state, with
`start_scene_ms` 0, and a saved running platform does not start again on first sight. A flow
disk platform whose save kept no route still starts at its disk's index. A running `Config`
platform marks the gadget parts changed at every group save, since its saved index moves with
time and nothing writes `Platform` on a route without reach points.

At runtime the group root keeps `SavedGadgets`, the parts restored at load. Each member's first
spawn takes its part out, so the part applies once, as official `initEntity` consumes
`gadget_bin_map_`; a member removed later keeps nothing and comes back in its script state. A save
encodes live members only, as official `toBin`. A suite refresh drops what is left (official
`cleanSuite` ends in `cleanBin`), and so does a load whose suite pick changes the saved suite,
both through 046's `GroupLoadHooks::cleaned` before the suites spawn (official `Group::init`
calls `cleanBin` when `findInitSuiteIndex` returns another suite, 0 for a saved suite the script
no longer has). At
the end of the load, 046's `GroupLoadHooks::created` (official `initEntity`) spawns the gadget of
each part left that is not live, not in an active suite and not a dead one-off, outside the
suites through `spawn_by_config`, which takes its part; a gadget the script lacks only logs.
Every other part is dropped, so no part outlives its load.

`changed` is true when `GadgetStateComp`, `Interactable`, `TalkState`, `Worktop`, `Platform`
or `BlossomChest` changed on any member gadget (021 `DirtyCx` ticks, read through
`GroupMembers`). The blossom chest part is official 103 (069's "The blossom chest"). Boss chest,
general reward and custom gadget parts join with their milestones, as new fields; the fish pool
part is 105 (official `GroupGadgetBin.fish_pool`, "Fish pools").
Runtime only: trifles, client gadgets, weapon gadgets.

## Events and intents

Published (mechanism 1), types in this crate:

- `ChestOpened { uid, gadget_id, chest_kind: ChestKind, group_id, config_id }`: quest
  `OpenChest`, watcher (032 route; adds `group_id` and `config_id` to 032's shape).
- `Gathered { uid, gadget: Entity, gadget_id, group_id, config_id, item: ItemId }`: quest and
  watcher (official `WorldGatherEvent`), 069 routine and 072 widgets (through 032, which reads the
  group from here), 052's home plants (`gadget` names the plant field's gadget). `group_id` and
  `config_id` are 0 for a gadget outside any group, such as a home plant.
- `GadgetStateChanged { gadget_id, group_id, config_id, old: u32, new: u32 }`: quest content
  `GADGET_STATE_CHANGE`.
- `GadgetDied { scene: Entity, entity_id, pos: Vec3, rot: Vec3, killer: Option<Uid>, gadget_id,
  group_id, config_id, owners: Vec<Uid>, drop: Option<DropId> }`: seam drop route (rolled once),
  quest `DESTROY_GADGET`.
- `WorktopSelected { uid, gadget_id, group_id, config_id, option }`: quest and watcher.
- `GadgetInteracted { uid, gadget_id, group_id, config_id, kind: InteractKind }`: quest content
  `INTERACT_GADGET`; never for a caught env animal, monster or gadget.
- `SceneryViewed { uid, scene_id, group_id, config_id }`: 067's codex (`ViewpointUnlocked`),
  through 032.
- `GeneralRewardTaken { uid, group_id, gadget_id }`: 062's activity kinds (official
  `TakeGeneralRewardEvent`), through 032.

Consumed: 043's `CreatureDied` for gadgets and for the owners of `ByOwner` client gadgets;
`LeftScene` for a creator's client gadgets; 041's `OnField` added and removed (weapons).
Transactions (mechanism 5): 032's interact handler calls `plan` and `apply`; 032's item effect
calls `spawn_at_avatar`. Shared components (mechanism 3): `Equipment`, `EquipSummary` read by
`sync_field_weapons`.

## Packets

- Sent: `DropHintNotify` (to the gatherer, before a gathered point dies), `GadgetStateNotify`
  (state change, interactability change), `LifeStateChangeNotify`
  (dead, before a gathered point or opened chest leaves; 042's once built), `WorktopOptionNotify`,
  `PlatformStartRouteNotify`, `PlatformStopRouteNotify`, `PlatformChangeRouteNotify`,
  forwarded `EvtCreateGadgetNotify` and
  `EvtDestroyGadgetNotify`. Appear and disappear notifies are 040's, carrying
  `scene_gadget_info`.
- Handled here (`on_request` or `on_notify`): `SelectWorktopOptionReq` -> `SelectWorktopOptionRsp
  { retcode, gadget_entity_id, option_id }`; `ProjectorOptionReq` -> `ProjectorOptionRsp
  { retcode, op_type, entity_id }`; `EvtCreateGadgetNotify`, `EvtDestroyGadgetNotify`,
  `EvtDestroyServerGadgetNotify` (no response).
- Vehicles (`vehicle.rs`): handled `VehicleInteractReq` (`on_notify`), sent `VehicleInteractRsp`
  (to the scene, or a refusal to the sender) and `VehicleStaminaNotify` (to the driver);
  `CreateVehicleReq` -> `CreateVehicleRsp { retcode, vehicle_id, entity_id }` is the seam's.
- General rewards (`reward.rs`): sent `GadgetGeneralRewardInfoNotify` (to the gadget's viewers,
  on a co-op take that leaves it standing).
- `GadgetInteractReq` is 032's handler. Order to the player for a chest: item notifies from the
  grant, `GadgetStateNotify`, `LifeStateChangeNotify`, the `VISION_DIE` disappear, quest updates, `GadgetInteractRsp { gadget_entity_id,
  interact_type, gadget_id, op_type, retcode }` (032); world drops appear (040) in the same batch.

## Data

All present in animegamedata2 at 7.2 unless stated:

- `GadgetExcelConfigData` (31,682 rows; `type` names as in the classification: `Gadget` 22,392,
  `Platform` 1,863, `GatherObject` 900, `Worktop` 540, `Chest` 321): `GadgetRow { id, type,
  json_name, vision_level, camp_id, interact_name_hash }`, `vision_level` the `visionLevel` name
  string, empty when absent (017).
- `GatherExcelConfigData` (763): `GatherRow { gadget_id, item_id, extra_item_ids, point_type,
  refresh_id, save_type, is_forbid_guest, init_disable_interact, point_location, area_id }`.
- `GadgetInteractExcelConfigData` (370): `GadgetInteractRow { interact_id, action_list,
  cond_list, cost_items, is_mp_mode_interact, is_guest_interact }` (new, Gadget area).
- `RefreshPolicyExcelConfigData` (20): gather respawn period (shared with 046).
- `ConstValueExcelConfigData` through 017's `ConstValues`:
  `CONST_VALUE_GADGET_INTERACT_CHECK_DISTANCE` (`[5]`) and `CONST_VALUE_DISTANCE_CHECK`
  (`[50, 900]`) for `InteractDistance` (017 needs both rows listed).
- `MaterialExcelConfigData`: `gadgetId` for drop appearance, `isSplitDrop` and `materialType`
  (`MATERIAL_FAKE_ABSORBATE`, `MATERIAL_WOOD`); `autoEnterBag`, the pack's seeded column (see
  world drops). `WeaponExcelConfigData` and `ReliquaryExcelConfigData`: `gadgetId`.
- `ConstValueExcelConfigData` `CONST_VALUE_DEFAULT_MATERIAL_GADGET_ID` (`[70600065]`), the drop
  gadget of an item without one.
- `BinOutput/Gadget` configs (704 `ConfigGadget_*.json` files) through 018's path index: HP
  presence, and `entityTags.initTags` through 044's `ConfigEntity` (no 7.2 config lists any). Their `misc.gear` is not read (see Gears); they carry no controller script name.
- `BinOutput/Gadget` `vehicle` blocks (`vehicleType`, `defaultLevel`,
  `stamina.staminaUpperLimit`) for player vehicles. `CONST_VALUE_VEHICLE_CONFIG` (`[30, 5, 1, 50,
  10]` in 7.2) holds official's create distance and cooldown, enter distance, vehicle distance and
  transfer distance (`getCreateVehicleMaxDistance`, `getCreateVehicleCD`,
  `getEnterVehicleMaxDistance`, `getVehicleMaxDistance`, `getVehicleTransferMaxDistance`); the 3.4
  source dump holds none of the getters' bodies and the 7.2 client never reads the row, so which
  slot is which is unrecovered: slot 0 is the enter distance, the other four are guessed
  (`079#vehicle-const-slot-order`).
- `BinOutput/Gadget` `vehicle` blocks' `serverBuffId` and `stamina` block, and their
  `ServerBuffExcelConfigData` rows (Skiff 600201, Sorush 600301, Natsaurus 600401, all team buffs
  of time -1 that leave with the scene).
- Overlay `Server/GadgetController.json` (018): `{"gadgetId": 70210001, "serverController":
  "Chest_Interact"}`, the controller official reads from `server_script`; optional, fan-made.
- Overlay (018's tables): `Server/DropTable` and `Server/DropSubTable` (seeded from
  AstaPS-Resource's drop tables), `Server/ChestDrop` (the chest drop mapping by `drop_tag` and
  `minLevel`, seeded from AstaPS `data/ChestDrop.json`, since AstaPS-Resource's `GadgetMapping`
  carries no tags) and `Server/DropMaterial` (only its `autoPick`, standing in for
  `autoEnterBag`, seeded from `DropMaterialExcelConfigData`; row `{"itemId": 305, "autoPick":
  true}`, the Anemo Sigil, agent; optional, the 7.2.0 pack carries it); all fan-made.
- Blocked: scene route data for platform reach points (hash-named, needs 018's name map).
  `autoEnterBag`, seeded from `DropMaterialExcelConfigData`; row `{"itemId": 221001, "autoPick":
  true}`, agent; optional, and the 7.2.0 pack does not carry it yet); all fan-made.
- Scene route data for platform reach points: 017's `SceneRoutes`, the 7.2 dump's
  `BinOutput/LevelDesign/Routes` through 018's name map (pack format 2.1).
- Scripts: `Scripts/Gadget/*.lua` controller scripts (7.1-era) for M3 gadget controllers.

## Tests

Unit tests:

- `consts.rs`: `gadget_state_values_match_the_official_table`,
  `the_7_1_extra_gadget_states_are_listed`, `gadget_born_type_values_match_the_official_table`,
  `group_scripts_read_the_born_and_route_type_tables`.
- `gadget.rs`: `a_group_gadget_spawns_with_its_script_state`,
  `a_gather_row_with_init_disable_interact_starts_disabled`,
  `a_gather_point_spawns_as_its_rows_gadget`,
  `a_point_type_without_a_row_keeps_the_scripts_gadget`,
  `a_gather_point_takes_its_scripts_vision_level_not_its_rows`,
  `an_in_air_gather_point_appears_born_in_air`,
  `scene_gadget_info_fills_the_worktop_content`, `an_unknown_gadget_id_fails_to_spawn`,
  `a_bramble_chest_appears_with_its_state_and_an_empty_ability_info`,
  `scene_gadget_info_keeps_an_ability_info_another_hook_filled`,
  `a_group_gadget_spawns_and_appears_with_its_script_talk_state`.
- `state.rs`: `setting_the_current_state_sends_nothing`,
  `a_state_change_raises_gadget_state_change_with_new_state_and_config_id`,
  `revert_to_script_restores_state_and_options`, `a_talk_state_change_notifies_the_viewers_once`,
  `a_spawned_gadget_starts_its_state_clock_at_the_spawn`,
  `a_state_change_restarts_the_state_clock`, `setting_the_current_state_keeps_the_state_clock`,
  `resetting_to_the_current_state_restarts_the_clock_and_sends_nothing`.
- `gear.rs`: `a_gear_type_gadget_gets_a_gear_with_zero_values`,
  `setting_a_gear_value_clamps_to_its_maximum_and_notifies_the_viewers`,
  `setting_the_current_gear_value_is_unchanged_and_sends_nothing`,
  `a_gadget_without_a_gear_refuses_a_gear_value`.
- `interact/`: `plan_refuses_a_disabled_gadget`, `plan_refuses_a_gadget_beyond_the_reject_distance`,
  `plan_accepts_a_gadget_at_the_reject_distance`,
  `plan_accepts_a_gadget_between_the_log_and_reject_distances`,
  `interact_distance_reads_both_const_rows`, `interact_distance_falls_back_to_50_without_the_row`,
  `the_reject_log_flushes_on_the_first_record_then_once_per_interval`,
  `the_beyond_log_aggregate_flushes_only_within_its_window_limit`,
  `a_start_op_plans_no_reward`,
  `an_unbuilt_interact_condition_refuses_the_interaction`.
- `chest.rs`: `a_locked_chest_answers_chest_is_locked`, `a_guest_cannot_open_the_hosts_chest`,
  `opening_a_chest_records_it_and_raises_any_gadget_die`,
  `an_opened_chest_leaves_the_scene_as_a_death`,
  `an_opened_chest_dies_for_its_viewers_before_it_disappears`,
  `a_chest_takes_only_its_chest_drop_id_never_the_death_drop_id`,
  `a_chest_drop_id_plans_a_count_of_one_whatever_the_drop_count`,
  `a_chest_without_a_chest_drop_id_or_drop_tag_refuses_with_fail`,
  `a_chest_without_a_drop_starts_and_refuses_only_on_finish`,
  `opening_a_chest_follows_the_official_event_and_packet_order`,
  `a_drop_tag_chest_plans_the_tag_row_at_the_highest_min_level_not_above_its_level`,
  `a_chest_drop_id_wins_over_the_drop_tag`,
  `a_drop_tag_below_its_lowest_min_level_refuses_with_fail`.
- `trifle.rs`: `items_101_102_and_105_and_auto_enter_bag_materials_land_in_the_bag`,
  `a_fake_absorbate_or_wood_bag_item_is_shown_in_the_bag`,
  `weapons_artifacts_and_plain_materials_land_on_the_ground`,
  `a_split_drop_material_becomes_single_count_lines_up_to_the_cap_then_the_rest`,
  `weapons_and_artifacts_drop_one_line_per_piece_and_other_lines_stay_whole`,
  `bag_items_keep_bag_and_shown_lines_in_order`,
  `each_ground_line_spawns_a_trifle_only_its_owner_sees`,
  `a_trifle_takes_its_items_gadget_or_the_default_material_gadget`,
  `a_trifle_lands_inside_the_official_scatter_ring`,
  `a_trifle_appears_with_its_item_and_source_in_the_gadget_info`,
  `a_trifle_whose_gadget_the_excel_lacks_is_skipped`,
  `a_bag_line_spawns_nothing_and_a_shown_line_spawns_a_fake_trifle`,
  `a_trifle_far_away_plans_its_pickup_without_a_distance_check`,
  `picking_up_a_trifle_kills_it_for_its_owner`, `a_fake_trifle_plans_no_reward`,
  `a_trifle_dies_and_leaves_once_its_lifetime_ends`.
- `gather.rs`: `a_forbid_guest_gather_point_refuses_guests`,
  `gathering_records_the_time_and_despawns_the_point`,
  `a_gathered_point_dies_for_its_viewers_before_it_disappears`,
  `gathering_raises_any_gadget_die_then_gather`,
  `a_gather_point_respawns_after_its_refresh_period`,
  `a_due_gather_point_is_back_as_soon_as_its_group_loads`,
  `a_dead_gather_point_without_a_refresh_record_is_back_when_its_group_loads`,
  `a_due_one_off_point_whose_record_expires_with_the_version_is_back_at_load`.
- `death.rs`: `a_gadget_with_config_hp_spawns_alive_at_its_script_level`,
  `a_gadget_killed_through_its_hp_dies_for_its_killer_and_names_its_drop`,
  `a_script_kill_takes_a_living_gadget_through_its_hp_for_the_world_owner`,
  `a_group_gadget_spawns_at_the_world_level_adjusted_level`,
  `a_create_after_a_script_kill_in_one_action_is_not_recorded_dead`,
  `a_chest_killed_through_its_hp_names_no_drop`, `a_broken_gather_gadget_waits_for_its_refresh`.
- `env_animal.rs`: `an_animal_far_from_every_avatar_dies_strictly_after_the_far_away_time`,
  `an_avatar_coming_back_after_the_animal_was_left_alone_kills_it_at_once`,
  `an_animal_never_left_alone_stays`, `an_animal_escapes_strictly_after_its_alive_time`,
  `an_avatar_in_the_escape_radius_starts_a_clock_that_never_resets`,
  `the_far_away_death_comes_before_the_alive_time_and_the_escape`,
  `without_the_rows_nothing_leaves_but_the_alive_time`,
  `the_rules_read_the_refresh_radius_and_time_and_the_fireworm_slots`,
  `rules_without_a_readable_refresh_radius_and_time_refuse_naming_the_const`,
  `catching_a_butterfly_plans_its_gather_items_as_an_env_animal_interaction`,
  `a_gadget_env_animal_without_a_gadget_row_starts_but_refuses_to_finish`,
  `a_caught_butterfly_dies_then_leaves_with_a_pickup_and_stays_recorded`,
  `a_caught_butterfly_raises_no_gadget_interacted`,
  `a_butterfly_left_alone_dies_after_the_far_away_time`,
  `a_butterfly_escapes_once_its_alive_time_is_over`,
  `a_butterfly_escapes_from_an_avatar_inside_its_escape_radius`,
  `a_fireworm_blinks_under_its_count_only_with_both_radii_set`,
  `a_blinking_pass_blinks_with_an_avatar_near_and_never_starts_the_escape_clock`,
  `the_far_away_death_and_the_alive_time_come_before_the_blink`,
  `a_fireworm_near_an_avatar_blinks_five_metres_away_then_leaves`,
  `a_fireworm_past_its_blinks_escapes_like_any_env_animal`,
  `a_fireworm_outside_a_big_world_neither_blinks_nor_escapes`.
- `view.rs`: `a_viewpoint_plans_a_view_with_no_cost_or_reward`,
  `a_start_op_leaves_the_viewpoint_standing`,
  `viewing_reports_the_scene_group_and_config_to_the_viewer`,
  `a_guest_may_view_the_owners_viewpoint`, `a_viewed_viewpoint_dies_then_leaves`,
  `viewing_raises_any_gadget_die`, `a_viewed_one_off_viewpoint_stays_gone_after_its_group_reloads`,
  `a_viewpoint_without_one_off_stays_gone_after_a_reload_but_not_a_suite_refresh`,
  `a_viewpoint_the_overlay_lists_stays_gone_after_a_suite_refresh_and_a_reload`,
  `a_viewpoint_shows_its_gadget_id_as_its_interact_id`.
- `worktop.rs`: `set_options_appends_and_notifies_once`,
  `selecting_a_missing_option_returns_worktop_option_not_exist`,
  `selecting_beyond_the_reject_distance_returns_distance_long`,
  `selecting_an_option_raises_select_option_with_config_and_option`,
  `a_worktop_starts_with_its_scripts_init_options`,
  `a_gm_select_runs_the_request_checks_and_raises_select_option`.
- `client.rs`: `a_client_gadget_keeps_the_clients_entity_id`,
  `a_hit_from_a_client_gadget_answers_for_its_monster_owner`,
  `a_hilichurl_arrow_takes_the_avatars_hp`, `a_bad_client_gadget_is_dropped` (outside the
  bounds, an unknown config, a non-finite angle, a taken id),
  `a_by_owner_gadget_with_a_missing_owner_notifies_owner_left_scene`,
  `only_the_creator_can_destroy_a_client_gadget`,
  `leaving_the_scene_destroys_the_players_client_gadgets`,
  `a_by_owner_client_gadget_dies_with_its_owner`,
  `a_hit_from_an_avatars_client_gadget_credits_its_player`,
  `a_client_gadget_appears_to_every_viewer_but_its_creator`,
  `a_late_guest_sees_the_creates_lock_points_in_the_appear`,
  `a_client_gadgets_move_and_despawn_reach_its_creators_partner`,
  `a_destroy_for_a_gadget_already_gone_is_still_forwarded`,
  `a_by_owner_gadgets_owner_leaving_the_scene_tells_the_scene_once`,
  `an_owner_of_only_until_destroyed_gadgets_leaves_silently`,
  `an_id_must_carry_the_client_mark_once_one_is_recovered`,
  `every_7_2_peer_id_carries_the_client_mark_and_no_server_id_does`,
  `each_sender_version_has_its_own_client_mark`,
  `a_peerless_id_is_judged_by_its_senders_version`,
  `a_7_2_marked_id_is_accepted_from_either_version`. 039's entity tests add
  `a_7_2_client_id_spawns_under_the_id_the_client_gave` and
  `a_7_2_client_id_holds_its_index_under_every_category`.
- `vehicle.rs`: `only_the_free_driver_seat_takes_a_rider`, `leaving_frees_only_the_riders_seat`,
  `a_player_vehicle_appears_owned_with_its_config_stamina`,
  `a_second_vehicle_of_one_gadget_replaces_the_first_and_a_plain_gadget_is_refused`,
  `entering_seats_the_driver_and_tells_the_whole_scene`,
  `a_refused_interact_answers_only_its_sender`,
  `a_taken_seat_is_refused_and_a_rider_switching_vehicles_leaves_the_first`,
  `a_guest_leaving_loses_its_seat_and_vehicles_but_the_owner_keeps_theirs`,
  `a_riders_avatar_names_its_vehicle_and_seat`,
  `a_riders_avatar_off_the_scene_names_no_vehicle`,
  `an_occupied_vehicle_lists_its_seats_by_avatar_guid_without_the_uid`,
  `the_rider_hears_its_entry_and_its_exit_with_the_seconds_seated`,
  `a_rider_holds_the_vehicles_team_buff_only_while_seated`,
  `getting_off_restores_the_last_valid_place_the_rider_boarded_with`,
  `getting_off_leaves_a_last_valid_place_another_scene_holds`,
  `a_cost_stamps_its_scene_time_and_a_gain_stops_at_the_limit`,
  `a_dashing_vehicle_pays_per_second_and_recovery_waits_after_the_last_cost`,
  `only_turning_into_a_dash_starts_one`,
  `the_drivers_timer_drains_a_dashing_vehicle_and_tells_only_the_driver`,
  `the_driver_moving_its_vehicle_into_a_dash_pays_the_sprint_cost_once`,
  `a_player_vehicle_killed_by_a_monster_names_the_attacker_to_its_owner`,
  `scene_locations_list_each_player_vehicle_with_its_riders`. 017 adds
  `a_gadget_config_reads_its_vehicle_block_unless_its_type_is_none` and
  `vehicle_types_carry_their_client_codes_and_unknown_ones_none`; 042 adds
  `the_timer_ticks_the_driven_vehicle_only_where_the_avatar_would_recover`; 045 adds
  `a_vehicle_pays_the_ratio_of_its_own_limit_plus_the_delta_per_interval` and
  `revive_fills_a_vehicles_own_stamina`; 061 adds
  `vehicle_killed_by_monster_counts_only_its_type_killed_by_a_monster`.
- `weapon.rs`: `changing_equipment_replaces_the_weapon_entity`,
  `a_weapon_entity_appears_with_the_id_041_allocated`,
  `leaving_the_field_despawns_the_weapon`, `a_relic_change_keeps_the_weapon_entity`,
  `a_taken_weapon_id_spawns_no_weapon`.
- `client.rs`: `the_creator_option_takes_the_owners_level`,
  `the_world_level_option_takes_the_senders_world_level`,
  `no_option_or_no_property_takes_the_config_level_or_one`,
  `a_client_gadget_with_hp_spawns_with_its_fight_props`,
  `the_dungeon_level_option_takes_the_dungeon_revise_level`.
- `client.rs` sight groups and hidden owners: `a_sight_group_gadget_is_seen_exactly_with_its_owner`,
  `a_sight_group_gadget_owned_by_a_member_joins_the_members_group`,
  `a_sight_group_gadget_without_an_owner_is_seen_by_range`,
  `a_change_of_character_tells_nobody_and_keeps_its_summons`,
  `an_owner_leaving_the_team_from_off_the_field_takes_its_summons`,
  `an_owner_dying_off_the_field_takes_its_summons`,
  `a_same_scene_teleport_tells_the_scene_of_each_owner_in_the_team`,
  `a_switched_out_avatar_owns_what_its_summons_create`. 039 adds
  `switching_runs_the_avatar_hidden_hooks_on_the_old_avatar` and
  `a_same_scene_transfer_runs_the_avatar_hidden_hooks_on_the_current_avatar`.
- `client.rs` server gadget destroy: `a_removable_gadget_the_client_destroys_dies_then_leaves`,
  `a_removable_gadget_without_hp_leaves_with_die`,
  `a_gadget_the_config_keeps_or_a_monster_is_not_destroyed_by_the_client`. 017 adds
  `a_gadget_config_reads_can_remove_by_client`.
- `ability.rs`: `create_gadget_spawns_the_configured_gadget_at_the_target`,
  `create_gadget_with_its_owners_sight_group_is_seen_exactly_with_the_owner`,
  `a_moving_platform_with_its_owners_sight_group_is_seen_exactly_with_the_owner`.
- `persist.rs`: `persistent_gadget_parts_round_trip`, `a_non_persistent_gadget_is_not_saved`,
  `a_persistent_platform_round_trips_its_route_index_and_run_state`,
  `a_worktop_without_is_persistent_comes_back_with_its_init_options`,
  `a_saved_gadget_no_suite_holds_spawns_at_load_with_its_part`,
  `a_saved_part_of_a_dead_one_off_is_dropped_at_load`,
  `a_load_that_picks_another_suite_drops_the_saved_parts`,
  `a_load_that_keeps_the_saved_suite_keeps_the_saved_parts`,
  `a_load_whose_saved_suite_the_script_lacks_drops_the_saved_parts`.
- `platform.rs`: `a_platform_type_gadget_gets_a_config_platform_with_its_route_id`,
  `a_point_array_gadget_gets_a_point_array_platform_whatever_its_type`,
  `a_route_id_on_another_gadget_type_attaches_no_platform`,
  `a_start_route_platform_starts_once_when_it_first_enters_a_view`,
  `a_platform_with_start_route_off_waits_for_a_start`,
  `starting_a_platform_sends_its_info_to_the_viewers_at_the_scene_time`,
  `stopping_a_platform_records_the_stop_time_and_notifies_once`,
  `a_platform_without_a_route_refuses_to_start_or_stop`,
  `a_gadget_without_a_platform_is_not_a_platform`,
  `changing_the_route_resets_the_index_and_notifies_the_change`,
  `a_running_platform_restarts_on_a_route_change_without_a_start_notify`,
  `a_point_array_platform_keeps_its_route_id`,
  `setting_a_point_array_sends_its_route_and_starts_even_when_running`,
  `an_unknown_point_array_or_point_is_an_unknown_route`,
  `build_route_picks_the_official_move_and_rotate_params`,
  `a_reciprocate_route_comes_back_through_its_inner_points`,
  `a_platform_route_carries_no_reach_event_like_official_to_client`,
  `turn_mode_puts_every_point_at_the_gadget`,
  `euler_angles_convert_like_unity_quaternion_euler`, `a_platform_appears_with_its_platform_info`,
  `a_suite_refresh_rebuilds_a_running_platform_stopped_at_its_script_spot`.
- `consts.rs`: `route_type_values_match_the_official_table`.

Pack test, run when `OPEN_SHEN_TEST_PACK` names the 7.2 pack and skipped with a line when unset:

- `tests/pack.rs`: `every_big_world_gather_point_spawns_as_a_modelled_gadget`.

In-game checks live in `docs/CATALOGUE.md` (4, World: gadgets) under the feature each proves:

- `gadget.rs`: WLD-211.
- `chest.rs`: WLD-222 to WLD-227, WLD-229, WLD-240.
- `gather.rs`: WLD-244, WLD-246, WLD-248.
- `env_animal.rs`: WLD-284, WLD-288.
- `interact/`: WLD-217.
- `consts.rs`: WLD-212.
- `trifle.rs`: WLD-222, WLD-252, WLD-253.
- `worktop.rs`: WLD-280.
- `client.rs`: WLD-258, WLD-260.
- `vehicle.rs`: WLD-291, WLD-293, WLD-295.
- `weapon.rs`: WLD-268.

## References

- hk4e-sources: `gameserver/src/entity/entity_mgr.cpp` (`addGadgetComp` attachment rules,
  `createGadget`, `createClientGadget`, `createTrifle`), `gameserver/src/gadget/gadget.cpp`
  (`setState`, `tryTriggerStateChangeEvent`, `interact`, `interactCheck`, `dropDie`, `toBin`,
  `fromBin`, `revertInitState`), `gameserver/src/gadget/chest_comp.cpp`,
  `gameserver/src/gadget/gather_comp.cpp`, `gameserver/src/gadget/worktop_comp.cpp`,
  `gameserver/src/gadget/platform_comp.cpp`, `gameserver/src/gadget/trifle_comp.cpp`,
  `gameserver/src/gadget/gadget_client_comp.cpp`, `gameserver/src/gadget/gadget_interact_comp.cpp`,
  `gameserver/src/gadget/weapon_gadget.cpp`, every other file in `gameserver/src/gadget/` (one per
  classified component), `gameserver/src/handler/fight_handler.cpp`
  (`onEvtCreateGadgetNotify`, `onEvtDestroyGadgetNotify`, `onEvtDestroyServerGadgetNotify`),
  `hk4e_data/src/script_lib_base.cpp` (`GadgetState` table),
  `hk4e_data/src/json_data_auto/ComponentDefines/ConfigEntityType.cpp` (entity type codes),
  `hk4e_proto/src/server_only/bin.block.pb.cc` (`GroupGadgetBin`).
- Grasscutter: `src/main/java/emu/grasscutter/game/entity/EntityGadget.java`,
  `game/entity/gadget/GadgetChest.java`, `game/entity/gadget/GadgetGatherObject.java`,
  `game/entity/gadget/GadgetWorktop.java`, `game/entity/EntityClientGadget.java`,
  `game/entity/EntityItem.java`, `scripts/constants/ScriptGadgetState.java`,
  `server/packet/recv/HandlerSelectWorktopOptionReq.java`.
- AstaPS: `src/main/java/emu/grasscutter/game/entity/EntityGadget.java`,
  `game/entity/gadget/GadgetObject.java`, `game/entity/platform/`.
- AstaPS-Resource: `Server/DropMaterialExcelConfigData.json`, `Server/GadgetMapping.json`.
- hk4e-sources boss chests: `gameserver/src/gadget/boss_chest_comp.cpp` (`isWeeklyBossChest`).
- hk4e-sources drop split: `gameserver/src/item/drop_utils.cpp` (`dropAndSplitItems`,
  `MAX_SPLIT_COUNT`), `gameserver/src/scene/scene.cpp` (`dropItems`, `checkIsDirectAddDropItem`),
  `gameserver/src/gadget/gather_comp.cpp` (gather order), `gameserver/src/group/group.cpp`
  (`onGroupGadgetDieEvent`).
- animegamedata2: `ExcelBinOutput/GadgetExcelConfigData.json`, `GatherExcelConfigData.json`,
  `GadgetInteractExcelConfigData.json`.
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_gadget.proto`, `cmd_fight.proto`,
  `define.proto` (`SceneGadgetInfo`, `GadgetBornType`).

## Tasks

- [x] Crate skeleton `crates/open-shen-world-gadget` with `PLUGIN` depending on world-group;
  `error.rs`; workspace and `crates/INDEX.md` entries.
- [x] 017 rows: `GadgetRow` fields, `GatherRow`, `GadgetInteractRow`, with parse tests.
- [x] `consts.rs` with its value tests.
- [x] `gadget.rs` and `state.rs`: tests, then spawn, scene info, the group builder registration.
- [x] `weapon.rs` for M1: the field weapon entity spawned, respawned on a weapon change and
  despawned off the field (`sync_field_weapons`); `weapon_scene_info` is player-core's
  `scene_weapon` and `AvatarEquipChangeNotify` the seam's.
- [x] A new weapon entity id on each weapon change, as official `createAndSetWeaponGadget`: the
  seam has to respawn the weapon before `send_equip_change` and rewrite `OnField.weapon_id`.
- [x] `ability.rs` (S2 of 045): `CreateGadget`, `CreateMovingPlatform` (an `Ability` platform),
  `KillServerGadget`, the `ServerCreateGadgetOnKillMixin` kill hook with the `CreatureDied`
  subscription, and `spawn_at_avatar` for 032. (`ChangeGadgetState` and `DropSubfield` were built
  earlier; the `SpawnTrifles` intent does not exist, `elem_ball.rs` spawns its trifles itself.)
- [x] Weapon props and HP at spawn, official `WeaponGadget::init` (`calcProp`, full HP): the field
  weapons of `weapon.rs` and 049's monster and equip part weapons through 042's
  `init_gadget_props`.
- [x] `ability.rs` remainder: `Summon`, `FieldEntityCountChangeMixin` and `ScenePropSyncMixin`,
  alive-by-owner sub creatures leaving with their owner, and the caller of `spawn_at_avatar`
  (11-26-2026 progress). `MoveStateMixin` needs nothing: official has no hook for it.
- [x] `Summon`'s 7.2 `affixList` and `levelDelta` keys, and `affixList` applied at the spawn
  (11-27-2026 progress).
- [ ] `Summon`'s 7.2 keys: the obfuscated `hasDrop` and `isElite`, then apply `isElite` at the
  spawn. Server data, not client recovery (`079#summon-drop-and-elite-flags`, 11-28-2026).
- [x] `interact/`: check tests on `&World`, then `plan` and `apply` skeleton.
- [x] `chest.rs`, `gather.rs`, `worktop.rs`: tests, then each kind; record the in-game items.
- [x] `persist.rs` and `proto/save.proto`.
- [x] `platform.rs`: start, stop, route change; reach points once route data is named.
- [x] M3: `trifle.rs` with its tests; the seam lands chest drops through it.
- [x] M3: `death.rs` (with its drops, see Death) and `client.rs` with their tests.
- [x] Seed `Server/DropMaterial.json` in the resource pack repository from AstaPS-Resource
  (`id` written as `itemId`, only `autoPick`, rows the 7.2 material excel lacks left out), so
  sigils and the other `autoPick` items skip the ground.
- [x] `platform.rs`: start, stop, route change, point arrays, first sight start, persistence.
- [x] Platform route simulation for `Config` platforms (reach points, `PLATFORM_REACH_POINT` and
  `PLATFORM_ARRIVAL`, reach stops, the stop position) from the 7.2 scene routes (human).
- [x] `PointArray` route simulation (`ArrayRoutePoint` timing by time and rotation speed), then
  `GetPlatformPointArray` and `SetPlatformRouteIndexToNext`.
- [x] The view exit update, point array rotation, and moving a restored platform to its saved
  point (official `initRouteState` with `is_use_last_index`).
- [x] Rotation along a scene route (017's `rotType`, `rotAngleType` and waypoint rotations, official
  `RoutePoint::simulateTowardsThisPointByTime`), written to the gadget on every update.
- [x] A restored `ROT_ROUND` platform spawns turned to its saved point (official `initRouteState`
  with `is_use_last_index`): `last_point` returns the point's pose and `gadget.rs`'s spawn takes it.
- [x] M3: `trifle.rs`, `death.rs`, `client.rs` with their tests.
- [x] `client.rs`: the `levelOption` level and fight props (017 loads the gadget config's
  `combat.property` `level` and `levelOption`).
- [x] `client.rs`: the `sight_group_with_owner` sight group (the 7.2 flag is unmapped), the
  owner-left notify for an avatar owner switched out or hidden by a same-scene re-entry, and no
  destroy on a same-scene re-entry (official keeps the gadgets); the dungeon revise level was
  built with 049's `dungeon_revise_level` (WLD-302).
- [x] `client.rs`: the 7.2 create's sight group and by-owner life flags (009 maps 8, 1817 and
  126; the bool carries 3.4's rule), and no hidden avatar found as an owner.
- [x] `client.rs`: `EvtDestroyServerGadgetNotify` (017 reads `canRemoveByClient`; 009 maps
  29377).
- [x] `InteractDistance` from `ConstValues` with its fallbacks, `InteractLogLimit` from
  `[game.world.interact_log]` (report the section to 030's owner), the distance check in
  `interact/check.rs` and `InteractLogRecord`, with their tests.
- [x] Recover from the 7.2 client the gadget state values of `GearAction1` to `Action03` (client
  analysis of its gadget state enum; the values already in `consts.rs` match).
- [x] Recover from the 7.2 client the client-allocated entity id mark (handed to 009 for the v72
  manifest's `client_entity_mark`); record how it was obtained. The allocator holds no constant
  mark, so the manifest records the peer field as an any-bit mask, 0x7E00000 (Open questions).
- [ ] Confirm which `CONST_VALUE_DISTANCE_CHECK` element official 3.4 reads as its default check
  distance and which as its log interval (`getDefaultCheckDistance`,
  `getCheckDistanceAnticheatLogInterval`); until then the first and the second. Blocked: the 3.4
  source dump holds no body of the loader or either getter, and no read of the row was found in
  the 7.2 client's native code (`079#distance-check-const-slot-order`).
- [x] Read `autoEnterBag` from the pack's material column, which 018's pack tool seeds from the
  official 3.4 values; `Server/DropMaterial` only on a pack without it.
- [x] `MAX_SPLIT_COUNT`: 30, from 7.2 behaviour (`079#drop-landing-and-spread-constants`).
- [x] Recover the 7.2 client's entity type codes for the gadget types 3.4 lacks; 3.4's
  `ConfigEntityType` codes stand in.
- [x] Gather respawn by save type: `GatherRow.save_type`, the slot order from the 3.4 save types
  and the wiki's respawn times, respawn by interval or day begin; `respawn_after` for a row with
  no save type (`079#gather-respawn-and-gather-point-lists`).
- [x] Respawn due gather points at group load, once 046 has a hook between restore and create.
- [x] Worktop `init_options` and `is_persistent`, once 019 parses `worktop_config`.
- [x] Chest revert under `ChestRecords::Clear`: once 046's suite `clean` runs
  `clean_for_refresh` before its member loop, add the test: open, Keep refresh, Clear refresh;
  `plan` answers `Ok` with `OpenChest`.
- [x] Spawn saved gadgets no suite holds at load as dynamic gadgets (official `initEntity`), or
  drop their parts, once 046 has a hook between restore and create.
- [x] `TalkState` with `SceneGadgetInfo.gadget_talk_state`, `set_talk_state` for 053's
  `SetGadgetTalkByConfigId`, saved as `GadgetPartBin.talk_state`.
- [x] The `GadgetBornType` Lua table.
- [x] `gear.rs`: `Gear` on excel type `Gear` (values, maxima, last times), `gear_value` and
  `set_gear_value` with its `EntityPropNotify`; tests first. 053's `ChangeGroupGadget` sets the
  maxima and last times.
- [x] Gadget state begin time: `StateBeginTime` at spawn and on every change, `reset_state` for
  053's `ResetGadgetStateByConfigId`, `state_begin_time`; tests first.
- [x] Gear `OnTimer` (official `GearComp::start`): the one-second `GearTicked` timer here, the
  controller call and the context-gadget gear and begin time bindings in 053; tests first.
- [x] `INDEX.md` with the in-game items; full gate.
- [x] `ServerCreateGadgetOnKillMixin`'s `on_owner_killed` is a 045 `KillFn`, handed the
  `CreatureDied` death; `ability::on_creature_died` runs `exec::owner_killed` before the death
  handlers despawn the actor.
- [x] Gadget spawn: insert 045's `EntityTags` from the config's `entityTags.initTags`, without
  a notify, as official `Gadget` init's `changeTag(.., false)`; 044's `ConfigEntity` reads the
  field.
- [x] Gadget spawn (and vehicles and ability-made gadgets): insert 039's `AuthorityPrefs` from
  the config's `common` `isForceRefreshAuthotiryToHost` and `isRefreshAuthWhenAuthOutSight`
  (`ConfigCommon`), as official `Gadget::initByConfigWithParam`; none set inserts nothing. Not
  trifles: official `createTrifle` never inits them by config.
- [x] Install 045's `LuaCallHooks::gadget_id` at init (`gadget::lua_gadget_id`), so an ability
  Lua call keeps its source's controller key after a later `KillSelf`; tested with world-group's
  `group_member` on a group gadget.

- [x] Player vehicles (`vehicle.rs`, M8): `Vehicle` on type `Vehicle`, `create_player_vehicle`,
  `VehicleInteractReq`, the leave and death cleanup, the appear info and the avatar's
  `cur_vehicle_info`, 017's vehicle block, the seam's `CreateVehicleReq` and 053's
  `CreateVehicle`, as designed under "Player vehicles"; tests first.
- [x] The enter distance check: slot 0 of `CONST_VALUE_VEHICLE_CONFIG`, inferred
  (`VehicleLimits.enter_m`, avatar to vehicle in 3D, `FAIL` past it, as official `enterVehicle`).
- [x] The create distance and cooldown checks in `CreateVehicleReq`, the exit on a far teleport
  and the exit when the rider drifts away, on guessed slots for the four getters other than the
  enter distance (`079#vehicle-const-slot-order`).
- [x] `VehicleEntered` and `VehicleExited` for 059 and 061, with 017's `VehicleType` and its 3.4
  codes; tests first.
- [x] Vehicle exits that reach 061 before a leaving player's save: `VehicleExitHooks` in place
  of the queued `VehicleExited`, `on_leaving`, and the riders of a vehicle leaving through
  `despawn_entities` or a scene despawn, as designed under "Player vehicles"; tests first.
- [x] Vehicle exit on a scene leave through 039's `InfoHooks::player_leaving`, in official
  `Scene::playerLeave` order, so the `OUT` member keeps the leaver's avatar guid, as designed
  under "Player vehicles"; tests first.
- [x] General reward take (`reward.rs` and 032's `interact.rs`), as designed under "General
  rewards"; tests first.
- [x] Vehicle remainder: the `serverBuffId` team buff on enter and exit (042's team buffs), stamina
  use and recovery (042's timer, 045's stamina mixin and revive action, the dash's sprint cost),
  the killed event for 061, and `ScenePlayerLocationNotify.vehicle_loc_list`, as designed under
  "Player vehicles"; tests first.
- [x] The post-3.4 vehicle types in 017's `VehicleType` (recovered: `Sorush` 3, `Natsaurus` 4,
  `ParamMove` 5), so their enter and exit events reach the watchers.
- [x] Fish pools (`fish_pool.rs`), as designed under "Fish pools": the pool and fish components,
  `FishingRules`, the one-second timer (anglers, dispersal, refresh, daily count), the cast steps
  for the seam, the info hooks, the hurt dispersal, the leaving hooks and save part 105; tests
  first for the pure picks (stock validity, `selectFish`, the guarantee fill, the bait feature,
  the choice, the empty check, the day refresh). In-game checks on the gadget index.
- [x] Every viewpoint one-off (human decision, "Viewpoints"): 017's `ViewpointOneoffs` from
  `Server/ViewpointOneoff.json`, 046's one-off check taking the gadgets it lists, the two
  viewpoint tests; the pack's generated file is the pack repository's (018).
- [x] Integration Q review fixes: `fish_pool.rs` split into `fish_pool/` (types and hooks,
  `angler.rs`, `upkeep.rs`, `stock.rs`); exit removes only the angler's own client gadgets (a
  forged rod id spares the rest, tested); an angler with no current avatar is skipped for the
  tick; `AnglerExited` carries the pool; the live fish are `PoolFish`, not a tuple;
  `CONDENSED_ROLLS` has one home in `reward.rs`, shared with 050's statue.

- [x] Multiple claims, as designed under "Multiple claims": `claim_times` in `reward.rs`, the
  times in `blossom_chest::plan` and 050's `statue::plan`, the seam passing the request's field;
  tests first.
- [x] M8 world boss chests outside dungeons, as designed under "World boss chests": 019's
  `boss_chest` table, `boss_chest.rs` with save part 108, 057's take counts, 061's
  `WORLD_BOSS_REWARD`, the seam's claim; tests on `todo!()` stubs seen failing first.

## Open questions

- Answered (human, 11-24-2026): verify boss chest stand-ins against the 7.2 client; Original
  Resin only unless the client offers Condensed Resin. Boss chests outside dungeons open as
  official 3.4 ("World boss chests"); those in dungeon scenes and blossom chests
  `blossom_chest::create` did not make still refuse.
  - Seen in game (11-29, WLD-241): the 7.2 boss chest dialog offers only 'Use Original Resin', so
    the answer stands and no Condensed Resin path is built.
- Answered (human, 11-19-2026): 7.2.0 pack chests with neither `chest_drop_id` nor `drop_tag`
  (most Radiant Spincrystals and a third of search points, see the 23:08:54 progress line) refuse
  with `FAIL`, as official; community fixes go to `Server/ChestDropFix.json` (below).
- Without simulation a platform never stops on its own: official `checkReachTriggerAndCheckStop`
  calls `stopMove(true)` at a stop point or a one-way end, here `Running` holds until a script
  stops it. So a seelie that starts on first sight restarts on its region enter route at once, and
  the `StartPlatform` from its `AVATAR_NEAR_PLATFORM` is "already started" and sends nothing: the
  seelie stays at its first waiting point. Keep official `startMove` (agent, until simulation), or
  treat a client `AVATAR_NEAR_PLATFORM` as the source platform stopped at point `param3`, so the
  next script start sends its start notify from there?
- Answered (human, 11-19-2026): `plan_changes_nothing_in_the_world` is dropped from the Tests
  list; the compiler proves it (`plan` takes `&World`).
- Where does a community-collected drop for a bare chest go? 018's build has no script overlay
  (018 open question), so `docs/data/chest-drops.md` names the field to fill
  but no file that survives a pack rebuild.
- Answered (human, 11-19-2026): a platform that never stops on its own. The server simulates scene
  routes as official (Platforms): "stop at route end as official, so a finished platform is not
  left 'running' and a later StartPlatform restarts it".
- Answered (human, 11-20-2026): official only, no stricter switch. A one way platform stays
  started at its last point when that point has no `reachStop`, or when it was restarted there
  after its first `reachStop` arrival, as official.
- Answered (human, 11-26-2026): warn only, as built. A pack without
  `BinOutput/LevelDesign/Routes` (built before format 2.1) loads no routes and warns, so every
  `Config` platform is `UnknownRoute` and none moves (017); every format 2.1 pack carries the
  folder.
- Answered (human, 11-19-2026): community drops for bare chests go in the pack overlay
  `Server/ChestDropFix.json`, read over the script's fields (Chests).
- Resolved by 042's gadget HP (agent, 11-19-2026): death drops on a script kill. A script kill
  takes a living gadget's HP to zero, so it drops through `Gadget::onDie` as official; an HP-less
  gadget drops nothing (Death).
- Resolved by client recovery (agent, 11-27-2026): 70900006 `SceneObj_Gear_Combat_Shooter_Elec`'s
  obfuscated `misc.gear.JDELNJFEIPI: 8` is `stopLastTime`. The official 3.4 config of the same
  gadget reads `gearType: Ray`, `startElemType: Electric`, `startValue: 0`, `startLastTime: 16`
  and `stopLastTime: 8`; 7.2 keeps `gearType`, `startElemType` and `startLastTime` under their
  names, drops the default `startValue` and holds the 8 under the obfuscated key. So it is no
  maximum, and official clamps this gadget's values to 0 too until a script sets one (Gears).

- Which mark should the v72 manifest record for the ids the 7.2 client allocates? Human answer
  (11-19-2026): the index bits 0x300000, required on client gadget ids, unless the client's own
  allocator shows the bits vary by version or by allocator. They vary by both, so the requirement
  is not built and the mark stays 0 (any free id passes). Evidence:
  - The 7.2 client's networked id allocator (read in its binary) returns
    `category << 27 | peer << 21 | 0x100000 | sequence`, the sequence 20 bits wide and wrapping
    to 1; its non-networked twin leaves out 0x100000. 0x300000 is therefore peer 1 (bit 21) plus
    the networked bit: a guest at peer 2 sends 0x500000, which the answer's rule would refuse.
  - Every logged arrow id carries the client's category 20 (0xA0000000), which 039 decodes the
    same way as `CLIENT_ID_BIT` (bit 31) over `Gadget` 4.
  - The 2.8 client's runtime id constants give `peer << 29 | category << 24 | 1 << 23 | sequence`
    (3-bit peer, 23-bit sequence), the layout official 3.4's `onEvtCreateGadgetNotify` tests with
    `entity_id >> 29`: a non-zero peer. The 7.1 client's allocator gives
    `peer << 26 | category << 21 | 0x100000 | sequence`.

  Official's rule is "the peer field is non-zero", on 7.2 any of the index bits 21 to 26, which
  008's `client_entity_mark` (all mark bits set) cannot express. Options: (a) keep 0, as today;
  (b) per-version "any bit set" semantics in 003 and 008, 7.2's mask 0x7E00000, matching official;
  (c) the networked bit 0x100000, the same for every peer but inside 039's allocatable indexes
  (`ENTITY_MAX_INDEX` 0x1FFFFF), so a server id could carry it. Agent's pick: (b).
  Human answer (11-20-2026): "PEER NON-ZERO via per-version any-bit mask in 003/008 (7.2:
  0x7E00000), as official". Built as (b) on `feat/proto-client-mark-any-bit`.
- Open (agent, 11-28-2026): who a boss chest qualifies in co-op. Here it is `MonsterDied.owners`
  (the hate list, else the killer) and the scene owner; official `Monster::dropDie` passes
  `Scene::getDropSurroundPlayers(pos)`, every player near the boss. So a guest never on the
  boss's hate list (a healer standing off, say) gets `BOSS_CHEST_NO_QUALIFICATION` where official
  lets them claim, in a co-op weekly boss domain too (050, DUN-44). Not changed: the surround
  range is unrecovered (Death).

## Progress

- [11-17-2026] (20:19:39) 021 agent: `changed` over member gadgets reports a removed component
  only through 021's new `changed_on_entities::<C>(cx, members)`, called once per component with
  the whole `GroupMembers` list; ticks read through `DirtyCx::last` and `now` alone miss
  removals. Ask every component on every call: no `||`, `&&` or early return before an ask, or
  the next save may encode once more than needed.
- [11-17-2026] (22:14:11) Review fix: `GadgetRow.vision_level` is the name string 017 declares;
  `spawn_gadget` maps it with `VisionLevel::from_name` (empty is Normal) before
  `Visibility::Range`.
- [11-18-2026] (17:37:21) M2 build: skeleton, 017 rows, `consts.rs`, `gadget.rs`, `state.rs`,
  `interact/`, `chest.rs`, `gather.rs`, `worktop.rs`, `persist.rs` and the distance rule are in;
  `weapon.rs` (player-core's scene weapon covers M2), `ability.rs`, `platform.rs`, M3 and the 7.2
  recovery tasks are not. The Design sections carry the corrections: retcodes from official 3.4,
  the M2 shapes of `InteractKind`, `InteractEffect`, `InteractReward`, `Chest` and `Gather`, no
  `StateCause`, the builder's saved part order, and the opened chest cleanup through
  `OpenedChest`. The `GadgetState` Lua table goes in through 046's `VmInstallers`; the startup
  `Vm` still needs `SANDBOX_TABLES` from the game preset. No drop table or `drop::roll` exists, so
  no chest drop reaches the bag yet, and gathered materials classify as None until 017's material
  rows exist.
- [11-18-2026] (17:58:30) Review fixes: a recorded opened chest stays opened through a suite
  revert; `SavedGadgets` follows suite removals and clears on refresh; a chest with only an
  unresolved `drop_tag` refuses; the gather fallback skips `Chest` types; gadget type codes follow
  3.4 `ConfigEntityType`; forbid-guest gather answers `FAIL`. The gather respawn premise was wrong
  (official maps refresh ids by save type), and load-time respawn and worktop `init_options` are
  not built; all three are Tasks.
- [11-18-2026] (18:08:42) Review fixes: a saved part reaches only the first spawn after load and
  saves encode live members, as official `initEntity` and `toBin`; a removed member no longer
  keeps its part. The chest revert under `ChestRecords::Clear` needs 046's record order and is a
  Task.
- [11-18-2026] (18:21:04) Follow-ups: 046's suite `clean` now clears the records before its
  reverts, so the chest revert under `ChestRecords::Clear` closes the chest again (test
  `a_clear_refresh_after_a_kept_one_closes_the_opened_chest_again`); `MemberBuilders::alive`
  answers false for every gadget, so 046's new `RemoveMode::KillIfAlive` leaves them (053's
  `KillGroupEntity` policy path). Human answer on a full bag: the chest reward goes through
  `check_loose`, then `grant`; a refusal leaves the chest closed (the seam's `interact.rs`, 032,
  is not built yet).
- [11-18-2026] (18:23:36) Recovered from the 7.2 client by client analysis, no game launch. Gadget
  states: the client's gadget state enum gives `GearAction1` 203, `GearAction2` 204,
  `CrystalResonate1` 301, `CrystalResonate2` 302, `Action01` 901, `Action02` 902 and `Action03`
  903, the values `consts.rs` already has; it also has `Ousia` 501, `Pneuma` 502, `LockOusia` 511
  and `LockPneuma` 512, which no 7.2 script names; 67 group files set raw states 501 and 502, and
  511 and 512 appear nowhere. Gather respawn: not recovered from the client. It has the 3.4
  `GatherSaveType` enum unchanged and stores the row's save type, but no read of const id 412
  (`CONST_VALUE_GATHER_SAVETYPE_TO_GATHERID`) was found in its native code (an immediate id passed
  to its const value readers), so only the 3.4 binary data settles the slot order; the flat 48 h
  `respawn_after` stays (human). `CONST_VALUE_DISTANCE_CHECK`: likewise no read of const id 145
  was found, so its element order is not recovered from the client; the magnitude rule stays.
- [11-18-2026] (18:38:26) Review fixes to the 7.2 recovery: `Ousia` 501 and `Pneuma` 502 are
  used as raw states by 67 7.2 group files (only the names are unused), and the client reads of
  const ids 412 and 145 are recorded as not found by an immediate id search rather than as absent.
- [11-18-2026] (18:47:36) Review fix: `revert_to_script` takes interactability from the script
  flag only; the gather row's `initDisableInteract` applies at creation, not on a refresh, as
  official.
- [11-18-2026] (19:00:25) Second review fix: a `Kill` on an HP-less gadget despawns it with
  `VISION_DIE` and no death, so no `ANY_GADGET_DIE` and no dead or one-off record (test
  `a_kill_despawns_a_gadget_without_hp_and_raises_no_die`).
- [11-18-2026] (19:32:41) Seam follow-up (`feat/game-gadget-interact`): 032's `interact.rs` now
  answers `GadgetInteractReq`: `plan`, `record_distance` (also after a refused plan, so rejects are
  logged), `check_cost`, the `Drop` reward rolled with 017's `drop::roll` at the player's level and
  the chest's `drop_count`, `check_loose` on the batch, then `pay`, `apply` and `grant`. A full bag
  answers before `apply`, so the chest stays closed (human answer). Gathered items take the same
  path. Every item goes to the bag: `split_drops` and world drops are M3. 055's materials now
  classify, so a gathered plant reaches the bag. Still blocked in-game: the 7.2.0 pack has no
  `Server/DropTable.json`, and chests with only a `drop_tag` (most common chests in the 7.1-era
  scripts) refuse, since 018's `GadgetDropTag` seed carries no drop tags. Nothing in this crate
  changed.
- [11-18-2026] (19:48:10) 032's handler refuses a chest whose drop id the pack lacks with
  `GADGET_INTERACT_COND_NOT_MEET` (agent, this plan's unresolved `drop_tag` rule), so on the 7.2.0
  pack, with no drop overlay, chests stay closed instead of opening empty and being recorded.
- [11-18-2026] (20:01:17) Seam review fixes (032): a chest roll that 017's `drop::roll` fails
  answers `FAIL` (official), which replaces the missing-drop refusal above; a chest whose drop can
  reach an item 055 cannot grant (artifacts, furniture, `useOnGain` materials) answers
  `GADGET_INTERACT_COND_NOT_MEET` before the roll (agent, this plan's unresolved loot rule), so it
  refuses every time. Gathered items take `check_grant` (official `GatherComp`), not
  `check_loose`, and rewards go out under `OPEN_CHEST` or `GATHER`. The `InteractReward` and
  `apply` doc comments now say the seam checks the reward before `apply`.
- [11-18-2026] (20:36:45) Chest drop tags (`feat/resources-drop-tags`): `Chest` keeps the script
  `level`, and `chest::reward` resolves a chest without a drop id through 017's new
  `ChestDrops`: the tag's row at the highest `minLevel` not above the script level gives the drop
  and its count, as official `findDropIdCountByFallbackDropIdOrDropTag`. A tag with no row at the
  level refuses with `GADGET_INTERACT_COND_NOT_MEET`, now in `reward` instead of `check`. 3 new
  tests, seen failing on a `todo!()` stub with the 8 existing chest plan tests. The 7.2.0 pack now
  carries `Server/ChestDrop.json` (018). A scan of scene 3's 7.1-era scripts against the pack
  finds no chest tag without a row; of the chests whose drop resolves, about 2,500 reach only
  items 055 grants, about 5,200 can reach an artifact or furniture and so refuse at the seam's
  pre-roll check, and 388 open empty (row `1000100` and other empty rows). Most Mondstadt common
  chests (`解谜低级蒙德` and kin reach 1-star artifacts) therefore still refuse until 055 grants
  artifacts; search points (`搜刮点解谜通用蒙德`) do not. Two open questions recorded: the id
  path's count and field, and the boss chest level.
- [11-18-2026] (20:54:14) Review fix: 019's `GadgetScript` reads `is_boss_chest` and
  `is_blossom_chest`, `Chest` carries `ChestKind` in official `addGadgetComp` order, and boss and
  blossom chests answer `GADGET_INTERACT_COND_NOT_MEET` until their kinds are built. The drop
  overlays had made all 43 7.2 boss chests and the 176 blossom chests resolve as common chests.
- [11-18-2026] (21:04:33) Gather plants were invisible in-game: 7.2 scripts place every gather
  point as the model-less `GatherPoint` 70500000 with a `point_type`, and the spawn kept that id.
  `created_gadget_id` now swaps in the gather row's `gadget_id` (official
  `Group::getModifiedCreateGadgetId`), and a row with `pointLocation` `POINT_AIR` appears with
  `born_type` `IN_AIR` (official `GatherComp::toClient`). The ignored `tests/pack.rs` pins all
  20,136 block-listed scene 3 points (694 around Starfell Valley) to a modelled gadget; before the
  fix every one was the placeholder. In-game check recorded, not run.
- [11-18-2026] (21:20:24) Review fixes to the gather swap: a group gadget's vision level is the
  script's `vision_level`, else its script `gadget_id` row (official
  `GadgetScriptConfig::getVisionLevel`), not the swapped row's, so the 12 non-Normal 7.2 rows keep
  Normal as official does; the Tests section lists the new unit test, the ignored pack test and
  the plant in-game check.
- [11-18-2026] (21:40:00) In-game fix (human, 7.2 client): an opened chest stayed in the world
  until a relog, which kept Radiant Spincrystals (gadget 70217013) and search points (70210101),
  both `Chest` gadgets, visible after their pickup. `chest::open` now ends with `VISION_DIE`, as
  official `ChestComp::interact`; `OpenedChest`, `clear_opened` and `drop_unloaded_chests` went
  with the kept gadget. Gather points already left with `VISION_DIE` (official `GatherComp`); the
  test now pins the disappear notify. `plan` hands a monster target to 049's `env_animal::plan`,
  and `apply` emits no `GadgetInteracted` for a caught animal.
- [11-18-2026] (22:22:37) In-game fix (human, 7.2 client): picked Sweet Flowers and apples and
  investigated search points stayed in the world, still sparkling, though the item reached the
  bag and the `VISION_DIE` disappear was sent. Official `GatherComp` and `ChestComp::interact`
  call `changeLifeState(LIFE_DEAD)` before `leaveScene(VISION_DIE)`, which this crate skipped.
  `gadget::leave_dead` now sends `LifeStateChangeNotify { entity_id, life_state: 2 }` to the
  viewers, then the disappear, for both; 042 records the pull-forward. In-game checks recorded,
  not run.
- [11-18-2026] (22:36:53) Review fixes on `fix/world-gadget-die-life-state`: the harness now
  asserts the disappear comes right after the death notify, once, to the same viewer. Official
  `Gadget::init` sets `LIFE_ALIVE` only for a gadget with HP, so HP-less gadgets (gather points,
  chests, search points) spawn as `LIFE_NONE` (0), and only those take a bare `VISION_DIE` from
  `KillGroupEntity`; an alive gadget dies through `subCurHpToZero`, which ends in
  `changeLifeState`. Ours spawns every entity with `life_state` 1 (world-scene's `info.rs`), so
  a script kill sends a bare `VISION_DIE` to a gadget the client believes alive. Follow-up for
  042, whose `InfoHooks::entity` fills `life_state` over 039's default of 1: spawn HP-less
  gadgets with `life_state` 0. In-game check recorded on `gadget.rs`, not run.
- [11-18-2026] (22:41:15) Second review fixes on `fix/world-gadget-die-life-state`: the spawn
  `life_state` follow-up now names 042 and 039's `info.rs` default, 042's pull-forward line says
  what its info hook writes for an entity with no `Life`, and the `leave_dead` doc comment no
  longer promises 042 takes the notify over.
- [11-18-2026] (22:52:21) Human answer (follow official) on `fix/world-gadget-chest-official-drop`:
  the open question on the chest drop source is closed. `Chest.drop` is the script's
  `chest_drop_id` alone, rolled with a count of 1; `drop_id` and `drop_count` are the death
  drop's. Without it the `drop_tag` row at the script level gives the drop and its count, and a
  chest with neither, or with a tag that has no row, answers `FAIL` and stays closed, as official
  resolves `(0, 0)` and `buildDropParamForPlayer` rejects it (this replaces the agent's
  `GADGET_INTERACT_COND_NOT_MEET` and the old no-reward open). `chest::open` now runs in official
  `ChestComp::interact` order: die event, `ChestOpened`, interact off without a notify, state 102,
  the opened chest record, then `leave_dead`; 032's seam grants before `apply`. 3 new tests and 4
  reworded ones, seen failing before the change; `opening_a_chest_follows_the_official_event_and_packet_order`
  pins the order through the harness's new `sequence` and `sent_kinds`. Not built: official's
  one-off loot ban (`isBanLootByOneoff`), which skips the drop and opens. In-game checks
  recorded, not run.
- [11-18-2026] (23:08:54) Review fixes on `fix/world-gadget-chest-official-drop`: a
  `chest_drop_id` of 0 counts as none and falls to the `drop_tag`, as official's
  `if (fallback_drop_id)`. Start ops run only `chest::check`, as official runs only
  `interactCheck` on `INTER_OP_START`, so a chest without a drop starts and refuses only on
  `Finish`; the boss and blossom refusal moved into `check` so both ops still refuse them. The
  one-off loot ban is reworded to open without a drop, never a retcode. In the 7.2.0 pack's scene
  scripts 61 of 100 Radiant Spincrystals (70217013) and 1388 of 3923 search points (70210101),
  plus 90, 41 and 54 of the 70211101, 70211111 and 70211001 chests, carry neither
  `chest_drop_id` nor `drop_tag`, so they now refuse with `FAIL` where they used to open empty;
  almost all sit in scene 3 and have only `state = 0`, which reads as fields the pack lost. Open
  for the human: keep official, or ask for a pack fix. Spincrystal and search point in-game checks
  now name a gadget with loot, plus one for a bare Spincrystal. 2 tests added to or extended,
  seen failing first. In-game checks recorded, not run.
- [11-18-2026] (23:13:11) Review fix: `chest::check` runs the boss and blossom refusal after the
  state and guest checks, so a locked boss or blossom chest answers `CHEST_IS_LOCKED` and a guest
  `NOT_IN_SELF_SCENE` again, as before the Start op fix. The boss and blossom test now also pins
  the `Start` refusal and the locked retcode, seen failing first.
- [11-18-2026] (23:08:28) In-game fix (human, 7.2 client): chests wrapped in brambles offered
  the interact prompt, which the server then refused. The script state (`ChestBramble`, 104)
  and `is_enable_interact` reach the client at the 7.2 numbers 6 and 10, both named in the 7.2
  dump. The client config differs instead: plain and locked chests switch the prompt with a
  `gadgetStateActionList`, but the bramble, frozen and rock chests have none and switch it in
  their gadget ability, and official `Creature::toClient` (as Grasscutter and Starlight
  (kitkat-multiverse)) always sends `EntityAuthorityInfo.ability_info`, which ours left out.
  `scene_gadget_info` now sends it empty. Burning the brambles still needs 045's
  `ExecuteGadgetLua`. Monsters and avatars lack the block too; left to 044. In-game checks
  recorded on `gadget.rs`, not run.
- [11-18-2026] (23:18:58) Review fixes on `fix/world-gadget-locked-chest-prompt`:
  `scene_gadget_info` now only defaults `ability_info`, so a block 044's hook fills survives in
  either hook order. Since every gadget now gets the block, a regression check for plain chests,
  Sweet Flowers and investigation points is recorded on `gadget.rs`, not run.
- [11-18-2026] (23:21:50) Second review fix: the regression check on `gadget.rs` now describes
  the gadgets that share the empty `ability_info` block instead of naming "the change".
- [11-18-2026] (23:07:11) Picked gather points and opened search points came back after server
  restarts: their `GroupRecords` were right but the block store was never saved (031's block
  saves, now built). `a_picked_gather_point_and_an_opened_search_point_stay_gone_after_a_restart`
  in `persist.rs` pins both through `collect_dirty_blocks` and `insert_loaded_blocks` into a fresh
  world; it passed before the fix, since the loss was in the game's save path.
- [11-19-2026] (00:07:27) Gadget env animals (human, M2 now; `feat/world-gadget-env-animals`):
  `env_animal.rs` builds official 3.4 `GadgetEnvAnimalComp` on every `EnvAnimal` gadget: the
  catch (row by (`Gadget`, id) else `FAIL`, strict check under `GADGET_ENV_ANIMAL`, interact type
  `ENV_ANIMAL`, dead then `VISION_PICKUP`) and the one-second pass (far-away death from
  `CONST_VALUE_ENV_ANIMAL_REFRESH`, 40 m and 5 s in 7.2, including official's reset that kills an
  animal as soon as an avatar returns; `aliveTime` and `escapeRadius`/`escapeTime` escapes with
  `VISION_GATHER_ESCAPE`); every leave records it dead until a refresh, as official
  `Group::delEntity`, through the new shared `gadget::record_left`. 15 tests, seen failing on
  `todo!()` stubs. Findings: crystalflies are `GatherObject` gather points (70590004 and kin by
  `point_type`), not env animals, so they stay on the gather path; no 7.2 group places any of
  the six `EnvAnimal` gadgets, which official spawns only through `SceneEnvAnimalComp` (049,
  blocked on data). Not built: the fireworm blink (70590008 neither blinks nor escapes; needs a
  `VISION_MEET` spawn), `excludeWeathers` (read only for scene-spawned animals) and the player
  `EnvAnimalEvent`. In-game checks recorded, not run.
- [11-19-2026] (00:17:33) Review fixes on `feat/world-gadget-env-animals`: 046 names
  `gadget::record_left` and its callers, the seam index lists `GADGET_ENV_ANIMAL`, and the
  `aliveTime` escape has its own in-game item (61 s between 5 m and 40 m), not run.
- [11-19-2026] (00:09:40) World drops (`feat/world-gadget-drop-items`), human in-game report that
  chest loot went straight to the bag, test-first: `trifle.rs` builds the World drops design
  above from official `ChestComp::interact`, `dropAndSplitItems`, `Scene::dropItem`,
  `checkIsDirectAddDropItem`, `randDropItemPoint`, `createTrifle` and `TrifleComp`. 17 trifle
  tests, plus the distance log skip, seen failing on `todo!()` stubs; 017 reads `gadgetId`,
  `isSplitDrop` and `materialType` on materials, `gadgetId` on artifacts and the optional
  `Server/DropMaterial.json` (`autoPick` into `auto_enter_bag`); 032's seam splits and lands a
  chest roll, grants the bag lines with a drop hint each, spawns the rest, and grants a pickup
  under the trifle's reason. Recovered: the 7.2 protocol has no `trifle_item`, so the item rides
  `trifle_gadget.item` (v72 and AstaPS's 7.2 proto agree; no protocol change). Not recovered:
  `MAX_SPLIT_COUNT` (10 stands in) and `autoEnterBag` (the 3 obfuscated material bools are true
  on 3 exchange rows only; the overlay stands in, and the 7.2.0 pack does not carry it yet, so
  there only items 101, 102 and 105 skip the ground). Official 3.4 reads no fall-to-ground flag
  on drop rows; the seed's `fallToGround` stays unread. Energy particles (2024) and activity coins
  (131, 145) now lie on the ground, so the 428 scene 3 chests no longer refuse because of them
  (human, 055; not rescanned against the pack); a picked particle dies granting nothing until 042, a picked coin refuses as
  `classify` does. Not built: dungeon owners (`getDropSurroundPlayers`, 050), `TrifleEvent`, the
  created item's guid and stats on the wire, `addItemBatchWithStackLimit`, death drops (open
  question). In-game checks recorded, not run.
- [11-19-2026] (00:30:43) Review fixes, test-first: an auto-pick chest (019 reads `autopick`,
  `Chest.auto_pick`) puts its whole roll in the bag when `check_grant` passes, else drops it, as
  official `ChestComp::interact`; `split_drops` gives a weapon or artifact one line per piece, as
  official `createItemBatch`; the pre-roll refusal again refuses an unrollable artifact or an
  unknown id on the ground, exempting only `useOnGain` materials and coins 131 and 145;
  `drop_origin` gives a living monster `MONSTER_HIT`, as official `getBornTypeFromSourceEntity`.
  6 tests added or reworded, seen failing first; the dead monster case waits on 042's life state.
- [11-19-2026] (00:44:23) Review fix: `drop_origin`'s `is_alive` check was always true for a
  monster, so it gives every monster `MONSTER_DIE` again; 042's `Life` brings `MONSTER_HIT`, and
  042 and 049 say so. Test reworded and seen failing first.
- [11-19-2026] (00:06:27) `platform.rs` built as the Platforms section: `Config` and `PointArray`
  platforms, start, stop, route change and point arrays with their notifies, first sight start
  through `ViewHooks::entered`, `PlatformInfo` in the appear, `PlatformPartBin` 102 for `Config`
  platforms, and `RouteType` in `SANDBOX_TABLES`. No server simulation: route ids are relayed,
  not checked, since the pack defines no scene 3 route. `revert_to_script` leaves platforms alone
  (since replaced: a suite refresh rebuilds them, as official). 22 tests, seen failing on
  `todo!()` stubs.
- [11-19-2026] (00:35:40) Review fixes: `set_point_array` refuses an empty point list and resolves
  the point array before its points; routes go out without `has_reach_event`, as official
  `toClient`; `set_route` answers the same route id before `FixedRoute`; `PlatformInfo` always
  carries the zero offsets. A platform that the client stops stays `Running` here, which leaves
  seelies stuck; that is an open question.
- [11-19-2026] (00:05:27) Human answer on the bare chests ("Refuse for now. Mark explicitly what
  needs to be done. Make this location clear. It will be community collected later."): they keep
  refusing with `FAIL`, and the log line is unchanged. The `missing_chest_drops` example writes
  `docs/data/` from a pack: `chest-drops.md` lists the 3,674 common chests (gadget
  type `Chest`, neither boss nor blossom, in block-listed groups; 3,585 in scene 3) with no
  `chest_drop_id` and no `drop_tag`, by scene, block, group, config id, gadget id, EN name and
  position; `chest-empty-drop-rows.md` the 273 on an empty drop row, all `1000100` (205 in scene 3:
  15 of 018's 220 sit in groups `133401xxx` that no block lists, so they never load); and
  `empty-drop-rows.md` the 1,409 empty drop rows, the drop fill run's list, with how many common
  chests name each. Each file says what is missing, what a fix looks like and how to regenerate; the
  output is identical from the 7.2.0 directory and zip. Linked from `docs/INDEX.md` and the
  `chest.rs` entry of the crate index. `tests/pack.rs` now skips with a line when
  `OPEN_SHEN_TEST_PACK` is unset instead of being `#[ignore]` (016 and 019 human answer).
- [11-19-2026] (00:28:32) Review fixes on the missing resource lists: the generator prints and
  counts each scene, block or group script that fails to load (1,469 on the 7.2.0 pack, all listed
  by a scene or block script but absent: 1,467 block scripts and 2 group scripts) and stops on a Lua
  memory failure, and every header states the count. `empty-drop-rows.md` gains a table column (841
  `DropTable`, 568 `DropSubTable`, read from `Server/DropSubTable.json`). The drop row headers
  point at the resource pack repository's `overlay/common/<Table>.json` and 018's layout;
  `chest-drops.md` says where a script fix goes is still open (new open question). Chest counts
  are unchanged; output identical from the 7.2.0 directory and zip. The design text no longer
  calls `tests/pack.rs` ignored.
- [11-19-2026] (01:07:47) Review fixes on `fix/world-gadget-oculus-pickup`: the seam now sends
  the grant's `StoreItemChangeNotify` and `ItemAddHintNotify` at once through 055's new
  `flush_item_notifies`, so a gathered point's drop hint and death follow the items as in
  official `GatherComp::interact`; the `gather.rs` checklist names the Anemoculus at config 1826,
  which the 00:07:27 line called a crystalfly (crystalflies are monster env animals, 28050101 and
  kin). Tests seen failing on a `todo!()` stub; in-game checks recorded, not run.
- [11-19-2026] (01:15:23) Human answer, "Catalogue wins": 002's M2 slice for this plan now names
  platforms (`PlatformComp`, routes, point arrays and the route position that 053's
  `GetPlatformPointArray`, `SetPlatformRouteIndexToNext` and `EVENT_PLATFORM_REACH_POINT` need)
  and the gadget side of 053's context-gadget calls. 053's unbuilt table also keeps these M2 on
  this plan: `GearComp` start and stop values (beyond state only), `TalkState` with its notify,
  a state begin time, and `CreateGather` against the gather points.
- [11-19-2026] (01:36:40) Review fix: 002's M2 row for this plan now names route simulation with
  `EVENT_PLATFORM_REACH_POINT`, `GearComp` start and stop values, `TalkState` and its notify and
  the gadget state begin time, matching 053's unbuilt table; `GearComp` above is no longer state
  only.
- [11-19-2026] (01:01:22) `Server/DropMaterial.json` seeded (018): the rebuilt 7.2.0 pack marks
  1,929 materials `auto_enter_bag`, so a common Mondstadt chest's Anemo Sigils (`305`, three in
  drop 52010400) and the Radiant Spincrystal (`141001`) skip the ground. The sigil in-game item
  named the wrong id (`221001` is an Anemoculus resonance stone recipe) and now names `305` and the
  chest's drop; the common chest and spincrystal items say the `autoPick` materials reach the bag
  at once. All still unticked, not run.
- [11-19-2026] (01:21:03) Review fixes on the seed: the sigil in-game item names a real chest,
  scene 3 group 133007023 config 344 at level 21 (no `解谜低级蒙德` chest sits at level 25), and
  the world-gadget and game test `SIGIL` constants are `305`. Still unticked, not run.
- [11-19-2026] (00:33:28) Human answers on `env_animal.rs`, both as official: a pack without
  readable `CONST_VALUE_ENV_ANIMAL_REFRESH` slots 1 and 2 refuses the start
  (`EnvAnimalRules::from_const_values` answers `NoEnvAnimalRefresh`, which the game's pack load
  returns; the far-away step is skipped only in a test world), and a caught gadget env animal
  raises no `GadgetInteracted`, since official raises `INTERACT_GADGET` only from
  `QuestGadgetComp`. Two tests, seen failing first. The butterfly and firefly in-game checks now
  name 034's console `spawn` as the way in, not run. Not built: official's other
  `checkEnvAnimalConfig` refusals (`CONST_VALUE_FIREWORM_ESCAPE_PARMA` missing, slot ranges).
- [11-19-2026] (00:44:54) Review fixes on the env animal checks: 034's console `spawn gadget`
  has landed and spawns on the avatar, inside the butterfly's 4 m escape radius, so a console
  butterfly flies off 2 to 3 s later. Only the catch check (within 2 s) runs through the console;
  the far-away, alive-time and escape checks now ask for a script spawn more than 4 m away. Not
  run.
- [11-19-2026] (01:19:03) M2 sweep gaps (`feat/world-gadget-sweep-gaps`), test-first, each test
  seen failing on a `todo!()` stub or with its code removed. `GadgetBornType` joins
  `SANDBOX_TABLES` with official 3.4 `script_lib_base`'s two members, `NONE` 0 and `GROUND` 6,
  not the proto's seven (no 7.2 script reads the table); `RouteType` was already installed.
  `TalkState` takes the script's `talk_state` (019 now reads it, 42 7.2 gadgets set one), rides
  `SceneGadgetInfo.gadget_talk_state` (v72 field 26), changes through `set_talk_state` with
  `GadgetTalkChangeNotify` as official `setGadgetTalkState`, and is saved as
  `GadgetPartBin.talk_state` 3 (schema lock blessed); 053 binds `SetGadgetTalkByConfigId`.
  Worktops start with the script's `worktop_config.init_options` (019 now reads the table), a
  refresh reverts to them, and the options are saved only for a `persistent` gadget whose config
  `is_persistent`. 046 gained `GroupLoadHooks` (`restored` after the save restore, `created`
  after the suites): due gather points come back with their group's load, and saved parts no
  suite takes spawn their gadget outside the suites or are dropped, as official `initEntity`.
  Not written: `plan_changes_nothing_in_the_world`. `plan` takes `&World` and no world state in
  this workspace has interior mutability, so the compiler already proves it (testing.md: write
  nothing for what the type system proves); a version checking state, records, outbox and events
  passed, and a sabotaged `plan` mutating the world did not compile. Open question for the human:
  keep it out of the Tests list, or write it anyway. Not built: the script's `is_guest_can_operate`
  (387 7.2 worktops), which official copies into the worktop. In-game checks recorded, not run.
- [11-19-2026] (01:42:53) Review fixes (`feat/world-gadget-sweep-gaps`), each new test seen
  failing first. A load whose suite pick changes the saved suite drops the saved parts through
  046's new `GroupLoadHooks::cleaned` (official `cleanBin`), so a part of the old suite no longer
  spawns outside the suites. The load hook also revives dead gather points with no refresh
  record, as official reads a missing refresh time as due (the earlier note that every gather
  records one was wrong for deaths other than a pick). 046 now expires one-off records before the
  `restored` hooks, so a due one-off point freed by a version bump is not left dead.
- [11-19-2026] (01:53:54) Second review fixes (`feat/world-gadget-sweep-gaps`): a saved suite the
  script no longer has now loads as suite 0 through 046's pick, which runs the `cleaned` hooks, so
  a persistent gadget's part no longer spawns as a stray outside the suites on every load. New
  test seen failing first.
- [11-19-2026] (02:40:23) Platform route simulation, chest drop fixes and idle script eviction
  (`feat/world-gadget-platform-routes`, human answers): `route.rs` holds `SimRoute` and the pure
  official simulation (15 tests seen failing on `todo!()` stubs); `platform.rs` looks a `Config`
  platform's route up in 017's `SceneRoutes`, moves the gadget on start, stop, route change and
  its reach timer, raises `PLATFORM_REACH_POINT` and `PLATFORM_ARRIVAL` to the group and stops at
  reach stops (a one way end without one stays started); an undefined route id is `UnknownRoute`. Its world tests (a
  seelie route stopping at point 2 and raising its end at point 4, a restart at the end, the stop
  position, undefined routes) were written after the wiring and checked by disabling the timer
  and the move. `Chest::from_script` reads 017's `ChestDropFixes` row over the script's fields
  (tests seen failing on a stub), and the missing chest drop generator applies the rows and names
  `overlay/common/ChestDropFix.json` as the fix location. In-game checks recorded, not run.
- [11-19-2026] (03:07:41) Review fixes on `feat/world-gadget-platform-routes`: the docs no longer
  claim a one way end stops a platform (official stops only at `reachStop`; the seelie test is
  renamed to say it stays started at its end, and the question is open above). Every view entry
  now runs official `onEnterPlayerView`'s update, so a restored running platform arms its reach
  timer; `platform_info` sends `route_id` 0 for a `Config` platform whose route is undefined, as
  official. Both tests seen failing first. A pack without `LevelDesign/Routes` now warns.
- [11-19-2026] (03:19:11) Second review fixes on `feat/world-gadget-platform-routes`, docs only:
  a one way `reachStop` end stops a platform only on its first arrival, and a restart there leaves
  it started, as official; the Answered line keeps only the human's words, and the one way and
  missing routes folder questions are open above.
- [11-19-2026] (03:05:11) M2 re-sweep gaps (`feat/world-gadget-gear-state-time`), each test seen failing on a
  `todo!()` stub first. `gear.rs`: `Gear` (official `GearComp`) on excel type `Gear` with its
  values, maxima and last times; `set_gear_value` compares before clamping (official), clamps to
  the maximum and sends `EntityPropNotify` with `PROP_GEAR_START_VAL` 2001 or
  `PROP_GEAR_STOP_VAL` 2002 to the viewers (official `notifyIntProp`, both broadcast). No
  `SceneGadgetInfo` field and no 7.2 proto change: official sends the values only as props. The
  maxima start at 0 (no 7.2 `ConfigGadget` names `startValue` or `stopValue`), so until a
  `ChangeGroupGadget` sets them every value clamps to 0, as official would. `StateBeginTime`:
  written at spawn and on every change, and by `reset_state` on the same state (official
  `setState`'s `is_update_start_time`). Not built: the four gear bindings,
  `GetGadgetStateBeginTime` (official has only the context form) and the gear `OnTimer`, which
  wait for 053's `GadgetLuaCall` executor. Plan tidy: the duplicate platform and M3 Tasks lines
  are gone, the Gear and begin time tasks added; the weapon bag chest and `GearAction1`/`2`
  in-game checks are on the index. Not run.
- [11-19-2026] (03:31:17) Review fixes (`feat/world-gadget-gear-state-time`): world drops now
  start their state clock at the spawn, as every official gadget does (new test seen failing
  first). Gears list the six `misc.gear` fields official `GearComp::initByConfig` copies and
  record why none is read here; 70900006's obfuscated `JDELNJFEIPI` is an open question.
- [11-19-2026] (04:40:00) 049 knock-on: monsters now hold point array routes (049's
  `MonsterRoute`), so the `PLATFORM_ARRIVAL` rule above has a route to read; 046's handler still
  drops it, since world-group sits below this crate. `PointArraySetup` gains `speed_level` and
  `arrive_range`, read only by a monster route, and the point lookup is `array_points`.
- [11-19-2026] (05:00:46) Gear `OnTimer` built: every `Gear` gets a one-second wall timer at
  spawn emitting `GearTicked` (test seen failing first); 053 runs the controller from it. The
  controller name comes from 017's optional `Server/GadgetController.json`, since no 7.2 excel
  or config carries official `server_script`; the 7.2.0 pack does not ship it yet.
- [11-19-2026] (05:18:50) From `fix/m2-resweep2-gaps`: point array platforms are simulated
  (`route.rs`, `rotation.rs`), with `GetPlatformPointArray` and `SetPlatformRouteIndexToNext` bound
  in script-world-gadget; a view exit updates a platform; a restored or flow disk platform spawns
  at its route index. Scene route rotation is not built. In-game checks are on the index, not run.
- [11-19-2026] (05:57:25) Review fixes on `fix/m2-resweep2-gaps`, each new test seen failing
  first: platform saves follow official `toBin` and `fromBin` (simulated index, none at point 0 or
  on the temp route, a point array's `point_id`), a stop keeps the simulated `point_id`, a despawn
  skips the view exit update; 046 stores the entry's replaceable version + 1 and 053's
  `SetGroupReplaceable` returns official's `bool`. In-game checks are on the index, not run.
- [11-19-2026] (06:13:52) Second review round on `fix/m2-resweep2-gaps`, each new test seen
  failing first: a running `Config` platform marks the gadget parts changed at every save, and a
  point array platform saves official `getPointIdToSave`'s point by `SetPlatformPointArray`'s
  `record_mode` (`RouteRecordMode` installed). The new in-game check is on the index, not run.
- [11-19-2026] (04:44:35) Gadget death through HP on `feat/world-combat-gadget-hp-drop-tags`:
  `death.rs` holds `GadgetDied` and `DieDrop` and runs on world-combat's `CreatureDied` for a gadget
  (the event, a gather point's refresh time, `VISION_DIE`, `ANY_GADGET_DIE` with the killer's uid);
  there is no `die`/`DieCause`, the interaction deaths keep their own paths. Corrections from
  official `Gadget::dropDie`: count 1 (the script's `drop_count` plays no part), `drop_id` only, no
  drop for a `Chest`. Agent pick: the drop owners are the killer, else the world owner, since the
  `getDropSurroundPlayers` range is unrecovered. `spawn_gadget` inits props from 042 at
  `GadgetSpawn::level` (the script level; the group revise level is not kept). A script kill of a
  living gadget takes its HP to zero (`HpReason::SubScript`), as official `ScriptLib::killEntity`; a
  blocked kill still despawns it. 4 of its 5 tests seen failing on a `todo!()` stub (the spawn test
  passed on 042's init). The ore vein's item drop is official `DropSubfield` (045), not built here.
- [11-19-2026] (05:15:00) Review fixes on `feat/world-combat-gadget-hp-drop-tags`, correcting the
  line above: a group gadget spawns at `group_spawn_level` (official `Group::createGadget` lifts
  the script level by the owner's world level through `getAdjustedLevel`, as monsters), so only
  a level-less gadget at world level 0, in a dungeon or in a group ignoring the world level keeps
  level 0 and gets no props (refused since, see 11-20-2026); the group revise level is still not
  kept. A gadget death drop rolls
  at each owner's level, not the scene owner's (official `dropItemsForPlayers`). A script kill
  followed by a create of the same config in one action no longer records the new gadget dead.
  The ore vein does not break on this branch: its 7.2 config has 99999 HP and breaks when the
  client shield of `Gather_Ore` runs `KillSelf`, which the ability branch builds (044 E9/E16,
  045); its ore needs `DropSubfield` there too. 2 tests added, both seen failing first. Death
  rewritten to the build; the script-kill drop question resolved.
- [11-19-2026] (06:17:05) Second review fixes on `feat/world-combat-gadget-hp-drop-tags`: a
  script kill of a one-off gadget with HP records its one-off at the kill (046
  `record_oneoff_death`, official `onGroupGadgetDieEvent`), and `spawn_by_config` refuses a dead
  one-off (official `createGadget`), so a kill and create of it in one action leaves it dead.
  1 test added, seen failing first. 032's event routes and the chest drop line now match the
  built `GadgetDied` and `monster_drop` route.
- [11-19-2026] (21:35:44) `client.rs` on `fix/world-gadget-client-gadgets`, for the human's
  "monster arrows deal no damage": the 7.2 client announced each arrow on cmd id 3100, which v72
  did not map, so the hit named an unknown attacker and world-combat cleared its damage (as
  official does). v72 now maps `EvtCreateGadgetNotify` from the 7.2 client's own packets (009),
  039's `SpawnId::FromClient` reads a 7.2 client id's category past the client's top bit, and the
  arrow spawns under the client's id with the hilichurl as `Gadget::owner`, so the hit resolves
  and its reason walks to the monster. Corrections to the design, now in its section: no
  `CreatedGadgets` (a scan by creator on `LeftScene`), `Visibility::Hidden` with the notify
  forwarded by its `forward_type`, no level or props (017 lacks `levelOption`), no sight group
  (unmapped in 7.2), `ClientGadget` without `guid`, camp and a second owner. 8 tests, each seen
  failing on a `todo!()` stub, plus 039's id test seen failing first. The 7.2 id mark is an open
  question; the rest of the section is a Task.
- [11-19-2026] (21:59:49) Server-side-only data this plan meets is recorded in 079 entries
  `079#gadget-and-monster-controllers`, `079#drop-trees`, `079#chest-drop-tags`,
  `079#chest-drop-fields-in-group-scripts`, `079#boss-and-blossom-chests`, `079#subfield-drops`,
  `079#drop-landing-and-spread-constants`, `079#gather-respawn-and-gather-point-lists`,
  `079#gear-start-and-stop-values`.
- [11-19-2026] (22:18:21) Client recovery, kept out of 079 (the 7.2 client holds it): the material
  `autoEnterBag` flag (a 7.2 `MaterialExcelConfigData` column under an unlocated name, 018's name
  map); the `DropSubfield` names, which the 7.2 ability configs carry as `subfieldName`; and the
  drop id of each tree type, the 7.2 `TreeDropExcelConfigData` `dropId` (only the tree behind it is
  `079#drop-trees`).
- [11-19-2026] (22:27:48) Client gadget review fixes on `fix/world-gadget-client-gadgets`:
  client gadgets spawn `Visibility::AllBut` the creator (040's new variant) with
  `ClientGadgetInfo` in the appear, replacing `Hidden`; 043's `original_player` walks the gadget
  owners, so an avatar's skill gadget credits its player; a destroy for a gadget already gone is
  still forwarded; `LocalGadgetOwner` sends the owner-left notify on the owner's death or
  despawn; an id must carry `ENTITY_CLIENT_MARK` once one is set. 039 counts an index held by a
  7.2 client id, and world-ability's `category_of` and script-world-ability's `is_creature` read
  `EntityKind` instead of the id bits. The id mark question now lists both candidates.
- [11-19-2026] (22:56:13) Second client gadget review fixes on `fix/world-gadget-client-gadgets`:
  client gadgets spawn `Visibility::Range` through 039's new `spawn_entities_except`, so the
  creator stays a viewer (TO_ALL entries and server despawns reach it) and only its appear is
  left out, and the creator's own destroy leaves out only its disappear, as official;
  `Visibility::AllBut` is gone. An avatar owner leaving the scene or the team sends the owner-left
  notify through `InfoHooks::avatar_left`. The 7.2 id allocator was read: the human's 0x300000
  mark is peer 1 plus a networked bit, so no mark is required (Open questions). 4 tests added and
  3 extended, each seen failing first but the destroy's check that its creator gets no disappear.
- [11-20-2026] (00:45:02) Human answer (2026-11-19): `plan_changes_nothing_in_the_world` is
  dropped from the Tests list, never written.
- [11-20-2026] (00:58:10) Human answer (2026-11-19) on the platform reach order, "official
  order": `check_reach` raises `PLATFORM_REACH_POINT` and `PLATFORM_ARRIVAL` through 046's new
  `raise_now`, so a reach stop's triggers run before `stop` sends `PlatformStopRouteNotify`. Test
  `a_reach_stop_runs_its_triggers_before_the_stop_notify` (with a `RecordSent` probe in
  `testing.rs`), seen failing first.
- [11-20-2026] (00:59:30) Human answer (2026-11-19) on a route that fails official init, "follow
  official (keep it half-built)": `SimRoute::new` always builds, half built on a too slow
  waypoint or no points; `simulate` reports `failed` on a missing point, which `update` and `stop`
  honour as official; `set_route`, `last_point` and `set_route_index_to_next` follow official
  `initRouteState` and `getNextPoint`. Tests
  `a_half_built_route_travels_to_its_point_then_stays_there`,
  `an_empty_route_starts_and_stops_without_moving` and
  `a_change_to_a_half_built_route_keeps_it_and_sends_nothing`, seen failing first, and
  `a_still_waypoint_leaves_the_route_half_built_with_the_points_before_it`.
- [11-20-2026] (01:02:10) Human answer (2026-11-19) on level-less script gadgets, "follow
  official, refuse to spawn": official `Gadget::init` fails when `assignProp` finds no
  `GadgetCurveExcelConfigData` curve at the level for a `GadgetPropExcelConfigData` row
  ("findCurveInfo hp fails"), so world-combat's `gadget_combat` is now `None` there and
  `spawn_gadget` refuses a script gadget with `SpawnError::NoGadgetCurve` (046 logs it and the
  member stays out). Other spawns (drops, client gadgets) still spawn without props, though
  official refuses those too. The 561 pack gadgets this hits are listed in
  `docs/data/gadget-levels.md`, written by the `missing_chest_drops` example.
  Test `a_script_gadget_without_a_curve_at_its_level_is_refused`, seen failing first. In-game
  check recorded unticked on `gadget.rs`; not run.
- [11-20-2026] (01:05:41) Human answer (2026-11-19) on the drop range: recover official
  `getDropSurroundPlayers`' range and build surround drops. Not recoverable: it reads
  `ConstValueExcelConfigMgr::getKillDropSightRange()`, whose body and member the 3.4 decompile
  lacks, and neither the 3.4 const names nor the 7.2 `ConstValueExcelConfigData` rows hold it.
  Surround drops are not built (no guessed range); the finding is under
  `079#drop-landing-and-spread-constants`. Found for when the value lands: each scene player whose
  current avatar is strictly within the range in 3D gets a separate roll seen by them only, the
  same way the owners loop of `drop_for` already does; callers are `Monster::dropDie`,
  `Monster::dropChangeHp`, `Gadget::dropDie` and `ChestComp::interact` (dungeons only).
- [11-20-2026] (05:46:36) 059's quest entity requests: `spawn_trifle` takes the lifetime as
  `Option<Duration>`. Drops and element balls pass `Some(TRIFLE_LIFETIME)`; quest items pass
  `None`, since their gadgets (Dvalin's tear, 70300038) have no timer.
- [11-20-2026] (03:34:45) `QuestGadgetComp` design on `feat/player-quest-interact-and-refresh`,
  each official 3.4: `spawn_gadget` gives a gadget of excel type `QuestGadget` the `QuestGadget`
  marker unless it has an interact row (official adds `GadgetInteractComp` first, which holds the
  interact slot); `plan` takes it after the env animal, kind `QuestGadget`
  (`INTERACT_TYPE_QUEST_GADGET`), no check, effect `QuestGadget` on `Finish`; `apply` kills it
  (`LifeStateChangeNotify` dead, `VISION_DIE`) and `GadgetInteracted` carries kind `QuestGadget`,
  which the seam turns into 059's `INTERACT_GADGET`. Test
  `a_quest_gadget_dies_when_used_and_reports_its_interaction`.
- [11-20-2026] (03:47:34) `QuestGadgetComp` built as designed above; the used gadget also
  leaves its group through `record_left` (official `Group::delEntity`), as the env animal's
  death does. Test seen failing on a `todo!()` stub first.
- [11-20-2026] (06:59:42) On `fix/world-group-dead-record-gate` (046): a saved part spawns its
  gadget at load unless the main suite takes it, extra suites included, as official `initEntity`
  checks only `suite_index_`; 046 no longer creates an extra suite's gadgets at load. This replaces
  "not in an active suite" in the load rule above. Test
  `an_extra_suite_comes_back_at_load_with_its_saved_gadgets_only`, seen failing first.
- [11-20-2026] (07:13:04) On `fix/world-group-dead-record-gate` (046): the gather respawn
  pass spawns a due point again only when the main suite takes it, the rule the load uses, so a
  picked extra-suite point no longer regrows alone after a reload while its unpicked neighbours
  stay gone. This replaces "in the active suites" under Respawn above. Test
  `a_picked_extra_suite_point_stays_gone_after_a_reload`, seen failing first.
- [11-20-2026] (13:24:34) Human answer (2026-11-20) on the client id mark, option (b), built on
  `feat/proto-client-mark-any-bit`: v72's `client_entity_mark` is 0x7E00000 and 003's
  `is_client_allocated` tests any bit, so `on_create` refuses a client gadget id whose peer is 0, as
  official. Test `every_7_2_peer_id_carries_the_client_mark_and_no_server_id_does` against the real
  `ENTITY_CLIENT_MARK`, seen failing while the mark was 0;
  `an_id_must_carry_the_client_mark_once_one_is_recovered` now checks a peer 2 id. In-game check for
  a guest's client gadget added to the crate's `INDEX.md`, unticked.
- [11-20-2026] (13:49:12) Review fix: step 2 states that the check uses the common `ENTITY_CLIENT_MARK`, so
  v65/v66/v70 clients' gadgets are refused while v72's mark is set; a per-sender check needs the
  session's protocol version carried from the gate (follow-up).
- [11-20-2026] (18:33:55) 045 knock-on, two open tasks: gadget spawn inserts the config's
  `entityTags.initTags` into `EntityTags` without a notify, and `ServerCreateGadgetOnKillMixin`'s
  hook is a `KillFn` handed the `CreatureDied`.
- [11-20-2026] (19:29:00) 045 knock-on from `feat/world-ability-actions-rest`: init installs
  `LuaCallHooks::gadget_id` from `Gadget::gadget_id`, captured when a `ServerLuaCall` runs.
  Test `a_group_gadget_resolves_its_lua_call_group_and_gadget_id_through_the_hooks`, seen failing
  first.
- [11-20-2026] (22:15:12) On `feat/world-group-followups`: the kept-suite saved parts test loads
  plainly, as `a_load_that_keeps_the_saved_suite_keeps_the_saved_parts`.
- [11-20-2026] (20:47:10) Design for the `client.rs` levelOption half, official
  `FightHandler::onEvtCreateGadgetNotify` then `EntityMgr::createClientGadget`:
  - 017 (`binout/gadget.rs`): `GadgetCombatProperty` gains `level` and `level_option`
    (`LevelOption`: `None` 0, `DungeonLevel` 1, `WorldLevel` 2, `Creator` 3, official
    `data::LevelOption` names; an unknown name reads as `None`). The 7.2 pack sets the option on 22
    configs (`Creator` 12, `DungeonLevel` 10).
  - World-gadget (`client.rs`): `client_gadget_level(property, creator_level, world_level) -> u32`,
    official: no `combat.property` block is level 1 (`Creature`'s default, since a 0 level is never
    set); else the property's `level`, replaced under `Creator` by the owner's level (its
    `CreatureLevel`, 1 without one) when there is an owner, under `WorldLevel` by the sender's
    world level; a 0 result reads 1. `DungeonLevel` keeps the property's `level`: official reads
    `AbilityComp::getDungeonReviseLevel` in a dungeon, which nothing models yet (049's
    `SpawnLevelOverride` is open). The spawned client gadget then gets 042's `init_gadget_props`
    at that level, as official `Gadget::init`, so a gadget with HP can be hit and dies through
    `death.rs`; a gadget with no usable curve still spawns bare.
  - Tests: resources `a_config_property_reads_its_level_and_level_option`; world-gadget
    `client.rs` `the_creator_option_takes_the_owners_level`,
    `the_world_level_option_takes_the_senders_world_level`,
    `no_option_or_no_property_takes_the_config_level_or_one`,
    `a_client_gadget_with_hp_spawns_with_its_fight_props`. In-game: unticked on `client.rs`.
  - Not built: `EvtDestroyServerGadgetNotify`. Official honours it for a living or dead gadget
    whose `ConfigGadget.canRemoveByClient` is set (129 7.2 configs), killing it with
    `CHANGE_HP_SUB_KILL_SERVER_GADGET` and leaving with `VISION_DIE`, but the base proto has no
    command id for it and the 7.2 mapping (009) lacks it, so nothing can route it. The owner-left
    notify for a switched-out avatar owner and the destroy on a same-scene re-entry stay open.
- [11-20-2026] (20:52:49) Built the 20:47:10 design: 017's `level` and `LevelOption`, and the client
  gadget's level and fight props in `client.rs`. Each new test was seen failing first (the
  resources one with the unknown-name fallback removed, the world-gadget ones on a `todo!()` stub
  and before the props call). The in-game check (Zharptitsa ice pillars) is on `client.rs`'s
  `INDEX.md` entry, unticked; not run. `EvtDestroyServerGadgetNotify` stays open with the rest of
  the split task.
- [11-20-2026] (20:59:25) Design for `ability.rs` (task 1638), official 3.4
  `AbilityComp::createGadgetHandler`, `createMovingPlatformHandler`, `killServerGadgetHandler`,
  `AbilityServerCreateGadgetOnKillMixin::onKill`, `Creature::onDie` and
  `PlayerItemComp::useItemMakeGadget`. `ExecCtx::entity` is official `source_ptr`, `target` is
  `target_ptr`; no handler status reaches the client, so every refusal is a `debug!`.
  - `AbilityGadget { camp_id, camp_target_type, target_entity_id }` (official
    `GadgetAbilityComp`) fills `SceneGadgetInfo.ability_gadget` through an `InfoHooks::entity` hook
    run after the gadget's; `SubCreature { alive_by_owner }` marks a gadget in its owner's (official
    `Gadget::owner`) sub creature set.
  - `CreateGadget`: only `byServer`; the source in a scene, the payload's
    `AbilityActionCreateGadget` position (`isPosValid`) and rotation (`isValidRot`); owner the
    target under `ownerIsTarget`, else the source; level 1 (official `GadgetParam`'s, `levelOption`
    is read only for a client create); born `NONE`; `AbilityGadget` with the target's entity id;
    `SubCreature`, alive by owner under `lifeByOwnerIsAlive` or `lifeByOwnerV2`; authority the
    owner's peer (`AuthorityRule::Owner`), `Viewer` without one; appears with `VISION_MEET`.
    Not read: `sightGroupWithOwner`, the owner's group vision type.
  - `CreateMovingPlatform`: as `CreateGadget` without the `byServer` check or the payload, at the
    source's position and rotation, with a `PlatformKind::Ability` platform instead of
    `AbilityGadget`: `pos_offset` the source position, `rot_offset` the rotation's quaternion under
    `enableRotationOffset`, else the identity; `is_active` false (official `PlatformComp`
    constructor); no route, so `start` and `stop` are `UnknownRoute`, `set_route` is `FixedRoute`
    as for a point array, and nothing is saved.
  - `KillServerGadget`: every `SubCreature` gadget of the target's with the configured gadget id
    loses its HP (`CHANGE_HP_SUB_ABILITY`); an HP-less one leaves with `VISION_DIE`.
  - `ServerCreateGadgetOnKillMixin` (`on_owner_killed`): at the dying actor's position and
    rotation, owned by it, `AbilityGadget` naming it, one `WorldRng` pick under `randomCreate`
    (else every listed id), authority `Viewer`, `VISION_MEET`; no `SubCreature`, since 7.2 has no
    `lifeByOwnerIsAlive` there. `ability::on_creature_died`, subscribed before the monster and
    gadget death handlers (which despawn the actor), first kills its alive-by-owner sub creatures
    (`CHANGE_HP_SUB_SUMMON`), then runs 045's `owner_killed`.
  - `spawn_at_avatar(world, player, gadget_id)`: one metre ahead of the current avatar
    (`fromEuler(rot)` applied to forward), its rotation, born `GROUND`, no owner, `VISION_MEET`.
    Nothing calls it yet: resources has no `ITEM_USE_MAKE_GADGET` op.
  - Not built: `Summon` (no `ConfigMonster` `summonTags` loader, and 7.2 hides `aliveByOwner`,
    `hasDrop`, `isElite`, `levelDelta`, `affixList`); `FieldEntityCountChangeMixin` and
    `ScenePropSyncMixin` (their payloads only feed `fillRecoverInfo`, which needs new world-ability
    `MixinState` variants); `MoveStateMixin` (official has no hook, only the dash anticheat reads
    its type); `WindSeedSpawnerMixin` (no 7.2 site, and the scene's wind seed play is not built);
    the `SpawnTrifles` intent (no such intent exists: `GenerateElemBall` spawns its trifles in
    `elem_ball.rs`); alive-by-owner sub creatures leaving with their owner (official
    `onBeforeLeaveScene`, needs an owner despawn hook in world-scene).
  - Tests: `create_gadget_spawns_the_configured_gadget_at_the_target`,
    `create_gadget_not_run_by_server_spawns_nothing`,
    `create_gadget_owned_by_its_target_names_the_target_as_owner`,
    `create_gadget_at_an_invalid_position_spawns_nothing`,
    `a_created_gadget_takes_its_owners_authority`,
    `a_created_gadget_alive_by_its_owner_dies_with_it`,
    `create_moving_platform_spawns_an_ability_platform_at_the_source`,
    `kill_server_gadget_kills_only_the_targets_created_gadgets_of_that_id`,
    `a_dying_creature_creates_its_on_kill_gadgets_where_it_died` (through `kill` and the event
    order), `random_create_makes_one_gadget_of_the_list`,
    `spawn_at_avatar_places_the_gadget_a_metre_ahead_of_the_current_avatar`; `platform.rs`
    `an_ability_platform_has_no_route_to_start`. In-game (unticked, on `ability.rs`): Albedo's
    Solar Isotoma, and a Cryo Abyss Mage's on-kill gadget.
- [11-20-2026] (21:10:50) Built `ability.rs` as the 20:59:25 design: `CreateGadget`,
  `CreateMovingPlatform` (`PlatformKind::Ability` with `PlatformOffset` in `platform.rs`, inactive,
  no route), `KillServerGadget`, the `ServerCreateGadgetOnKillMixin` kill hook and
  `spawn_at_avatar`; `ability::on_creature_died` subscribed before both death handlers, and an
  `InfoHooks::entity` hook after the gadget's for `ability_gadget`. Every new test was seen
  failing on a `todo!()` stub first; the on-kill test also fails with the subscription moved after
  the death handlers, which pins the order. Agent picks: ability gadgets are built by hand as client
  gadgets are, since `spawn_gadget` appears with `VISION_BORN` and `Viewer` authority, so they get
  no `Interactable`, `TalkState` or kind component; an owner without an authority peer leaves the
  gadget on `Viewer`; `GadgetError::FixedRoute`'s message still names a point array. Two 7.2 fields
  read nothing here: `sightGroupWithOwner` (no sight groups) and the action payload's `room_id`.
  In-game checks unticked on `ability.rs`; not run.
- [11-20-2026] (21:24:28) Design for `weapon.rs` (M1), official 3.4 `EquipComp::createAndSetWeaponGadget`
  and `WeaponGadget`: one react system, `sync_field_weapons`, before `CombatSet::Recalc`, keeps a
  hidden `Weapon` entity with `WeaponGadget` and `ChildOf(avatar)` under `OnField.weapon_id` for
  each field avatar holding a weapon with an excel row, respawned on a weapon change and despawned
  off the field (see Weapon gadgets). `AvatarEquipChangeNotify` stays the seam's alone and
  `weapon_scene_info` is player-core's `scene_weapon`. Agent pick: the reserved id is kept on a
  change, where official allocates a new one. Unit tests in `weapon.rs` (the Tests list); the
  in-game check stays the weapon switch.
- [11-20-2026] (21:34:27) `weapon.rs` built as the 21:24:28 design: `WeaponGadget` and
  `sync_field_weapons` (react, before `CombatSet::Recalc`), with the five `weapon.rs` tests, each
  seen failing on a `todo!()` stub first. A weapon id built by hand with the avatar's index (as
  some harnesses do) is refused by 039 and leaves no weapon, logged. Not run in-game; the weapon
  switch and a weapon-named hit are unticked on `weapon.rs`.
- [11-20-2026] (21:36:32) Design for scene route rotation (task "Rotation along a scene route"),
  official 3.4 `platform_route.cpp`:
  - 017 (`binout/scene_route.rs`): `SceneRoute.rot_type: RotType` (`ROT_NONE` 0 default,
    `ROT_ANGLE` 1, `ROT_ROUND` 2) and `rot_angle_type: RotAngleType` (`ROT_ANGLE_X` default,
    `ROT_ANGLE_Y`, `ROT_ANGLE_Z`); `RouteWaypoint` gains `rot_round_reach_dir`,
    `rot_round_leave_dir`, `rot_angle_wait_speed`, `rot_angle_move_speed`,
    `rot_round_reach_rounds`, `rot_round_wait_rounds`, all under their 7.2 names (2,205 `ROT_ROUND`
    and 28 `ROT_ANGLE` routes in the 7.2.0 pack).
  - `rotation.rs`: `round_turn(from, to, rounds)` (official `calcAxisAngle` with `round_n`: the short
    turn, then `360 * (n - 1)` more for `n > 0`, `360 * n` for `n < 0`), `angle_axis(RotAngleType)`
    (`getAxisByRotAngleType`: Z, Y, else X) and `turned(base, axis, angle)`.
  - `route.rs`: `SimRoute::new(route, init_rot)`; each point keeps `rot` (the reach dir under a rot
    type, else `init_rot`, the gadget's rotation, as official's `current_transform`) and `leave_rot`
    (the leave dir, else `init_rot`); a fully built route gives each point its wait turn
    (`calcAxisAngleWait`: `ROT_ROUND` the round turn from `rot` to `leave_rot` by the wait rounds,
    `ROT_ANGLE` the angle axis by `(int)wait_ms * wait_speed / 1000`) and, unless it is its own
    next, its move turn (`calcAxisAngleMove`: `ROT_ROUND` the round turn from its `leave_rot` to the
    next point's `rot` by the next's reach rounds, `ROT_ANGLE` `(int)to_next_ms * next move speed /
    1000`); a half built route keeps both zero. `towards` sets the rotation as official
    `RoutePoint::simulateTowardsThisPointByTime`: moving, `ROT_ANGLE` turns `rot` of the target by
    its wait angle plus progress times its own move angle, `ROT_ROUND` turns the target's `leave_rot`
    by progress of its own move turn, both read from the target point (its next leg), not the leg
    travelled, as decompiled; arrived with a wait, by `min(time, wait) / wait` of the target's wait
    turn, the time being the whole span towards the point, not the time since arrival, as
    decompiled; arrived without a wait, the target's `rot`, every rot type; `ROT_NONE` otherwise
    keeps the previous rotation. Point arrays are unchanged.
  - `platform.rs`: the route is built with the gadget's rotation, and `move_to` writes the simulated
    rotation for every route (official `setRotation`), so `platform_info`'s `start_rot`, the
    gadget's rotation, follows it. A restored `ROT_ROUND` platform spawning turned to its saved
    point (official `initRouteState`) followed on 11-25-2026 (WLD-277).
  - Tests: resources `a_route_reads_its_rotation_type_axis_and_waypoint_turns`; `rotation.rs`
    `a_round_turn_adds_a_full_turn_for_each_round_past_the_first`,
    `the_rot_angle_axis_is_x_by_default_and_y_or_z_when_named`; `route.rs`
    `a_rot_angle_route_spins_about_its_axis_while_moving`,
    `a_rot_angle_point_turns_by_its_wait_speed_while_waiting`,
    `a_rot_round_route_turns_from_the_leave_dir_by_the_next_reach_dir`,
    `a_reached_point_without_a_wait_faces_its_reach_dir`,
    `a_route_without_a_rot_type_keeps_the_platform_rotation`, `a_half_built_route_has_no_turns`;
    `platform.rs` `an_updated_rot_round_platform_turns_its_transform`. In-game (unticked, on
    `src/route.rs`): the `ROT_ANGLE` moving target at scene 3 group 133003439 config 3834 and the
    seelie on `ROT_ROUND` route 310600152.
- [11-20-2026] (21:44:59) Scene route rotation built as the 21:36:32 design, with its eleven tests
  (`rotation.rs` adds `a_turn_applies_its_axis_angle_after_the_base`), each seen failing first:
  the resources one with the new fields skipped, the platform one without the rotation write, the
  rest on `todo!()` stubs; the two quirks are pinned: a moving `ROT_ANGLE` platform turns by its target point's own
  next leg, and a waiting one by `min(time, wait) / wait` of the whole span. A `ROT_NONE` route's
  reach of a point without a wait sets the rotation the route was built with, the gadget's current
  one, as official sets the gadget's rotation at init. Open: a restored `ROT_ROUND` platform spawns
  in its script rotation (`gadget.rs`, outside this change). Not run in-game; both checks are
  unticked on `src/route.rs`.
- [11-20-2026] (22:26:41) Review fixes on `feat/world-gadget-monster-gaps`:
  - Authority: ability-created gadgets and moving platforms spawn `Viewer` and are then forced to
    the owner's authority peer (world-scene's `force_authority`), as official only seeds the peer
    and lets a non-client gadget's authority move; equip part weapons spawn `Viewer` like
    `spawn_monster`'s. Before, `AuthorityRule::Owner` left them with no authority once that peer
    left. Tests `a_guest_created_gadget_moves_to_another_peer_when_the_guest_leaves` and 049's
    `a_created_equip_weapon_keeps_an_authority_after_the_monsters_holder_leaves`, both seen
    failing first.
  - `CreateMovingPlatform` adds `AbilityGadget` (camp id, camp target type, the target's entity
    id), as official `createMovingPlatformHandler` fills the same `GadgetParam` fields;
    the 20:59:25 design's "instead of `AbilityGadget`" was wrong. Its test now asserts the
    component and the appear's `ability_gadget` beside `platform`, seen failing first.
  - Agent picks: an `Ability` platform's config route is not modelled (Ability executors); a
    `Creator` client gadget owned by an avatar reads level 1 (Client-created gadgets step 4).
  - New open task: weapon props and HP at spawn (`WeaponGadget::init`). The Platforms design
    block and `PlatformKind::Ability`'s doc comment are corrected.
- [11-21-2026] (00:15:00) In-game on 7.2: B switched Kaeya from Dull Blade to Cool Steel with A in
  B's world, and both saw the new sword; the `weapon.rs` switch check is ticked. The 7.2 client's
  catalyst and bow normal attacks name the avatar or the arrow, never the weapon entity, so the
  weapon attacker check stays open with nothing on this client to drive it.
- [11-21-2026] (13:50:00) Design, per-sender client mark (human ruling 2026-11-21, "Do it now":
  clients of different versions share a world, so version handling must be proper). Step 2 of
  Client-created gadgets judges an id by the sender's own version mark:
  - 013: `TunnelSessionOpen.protocol_version = 8`, the gate session's `Version::name` ("v72"),
    empty while undetected; no tunnel version bump, an older game ignores the field and an older
    gate leaves it empty.
  - 008/007: the base crate emits `client_entity_mark(version: &str) -> Option<u32>` over every
    manifest version by name, enabled or not, since game crates enable no versions; `None` for a
    name the manifest lacks.
  - 020: `ProtocolVersion(pub String)` seam component on the player; writer the game's login
    (031: `enter_world` and `rebind`, so a relogin from another client replaces it), readers world.
  - Here: `sender_mark(Option<&ProtocolVersion>) -> u32`, `client_entity_mark` of the name or
    `ENTITY_CLIENT_MARK` when there is no name or the manifest lacks it, then the unchanged
    `carries_client_mark(raw_id, mark)`.
  - Unit tests: the per-version golden marks (v65, v66, v70 0; v72 0x7E00000; unknown and empty
    names fall back to `ENTITY_CLIENT_MARK`), a peerless id accepted from a v70 sender and
    refused from a v72 one, and a 7.2-marked id accepted from both. The reverse refusal (a 7.2 id
    refused from a 7.0 sender) does not arise: v70's mark is 0 until its allocator is recovered,
    and its 21-bit index cannot carry 7.2's peer bits anyway. 013's round trip, 008's golden
    table, 027's session open and 031's login carry the version end to end.
  - In-game: a 7.2 client's own skill gadget stays unrefused (two clients of different versions
    are not available here).
- [11-21-2026] (14:11:26) Per-sender client mark built as the 13:50:00 design on
  `feat/transport-session-version`. Seen failing first: `every_manifest_version_has_its_client_mark_by_name`
  on a `todo!()` emit, `session_open_carries_the_sessions_protocol_version` (empty name),
  `the_player_carries_its_sessions_protocol_version` (no component),
  `each_sender_version_has_its_own_client_mark` on a `todo!()` stub and
  `a_peerless_id_is_judged_by_its_senders_version` on its v70 sender. Passed from the start, as
  intended: `a_7_2_marked_id_is_accepted_from_either_version`. In-game check for a 7.2 client's
  own skill gadget and arrow added to the crate's `INDEX.md`, unticked, not run.
- [11-21-2026] (14:19:46) Review fixes: the protocol repository's client mark test is rebased onto
  its main and the submodule points at it; `session_open_leaves_an_undetected_protocol_version_empty`
  pins the empty name for an undetected session; 003, 007 and 008 name the per-version mark, with
  `ENTITY_CLIENT_MARK` only the fallback. Different non-zero marks per version stay a `Manifest`
  error: `ENTITY_MAX_INDEX` and the gate's id conversion assume one mark (007).
- [11-21-2026] (15:26:14) Viewpoints built as the `view.rs` design on `feat/world-gadget-viewpoint`
  (human report: viewpoints did nothing, as a `ViewPoint` gadget had no component and answered
  `GADGET_INTERACT_COND_NOT_MEET`). Seen failing first, all eight `view::tests` on a `todo!()`
  `view` with no plan branch. The client sends the existing `GadgetInteractReq` (cmd 1891, in
  AstaPS's 7.2 table): the 7.2 gadget config has only a UI interact button and an `onKill` reach
  effect, so no new command or field is used. 156 of the 279 7.2 `ViewCodexExcelConfigData` rows
  find their group script in the pack, each a `ViewPoint` gadget with no `interact_id`; of the
  other 123, 117 name a group the pack has no script for, 3 a config their script lacks and 3 a
  group no block lists. In-game checks added to the crate's `INDEX.md`, unticked, not run.
- [11-21-2026] (16:53:24) Review fixes for viewpoints: 83 of the 156 spawnable viewpoint
  placements are `isOneoff`; the other 73 stay gone through the group's deleted-entity record,
  as none of their groups refreshes. `view.rs` added to the module layout and test list; the codex
  in-game check moved to the seam's `achievement.rs` entry.
- [11-21-2026] (19:57:56) Env animal spawn (`feat/world-gadget-env-animal-spawn`): official 3.4
  spawns butterflies and fireflies server-side from `SceneEnvAnimalComp` (zones of
  `scene<N>_environment.json`, weights of `EnvAnimalWeightExcelConfigData`), and the pack holds
  that data for scenes 3, 4 and 9, so 049's `scene_env_animal.rs` now builds it. The three
  blocked `env_animal.rs` checks are runnable at `tp 2154 282 -282 3`. In-game checks recorded,
  not run.
- [11-21-2026] (20:43:15) Env animal review fixes: the alive-time leave is now `Leave::Timeout`,
  which hands a scene spawn's zone slot back (official `onEnvAnimalTimeout`, which does have a
  caller in 3.4). The butterfly checks move to `tp -358 202 -695 3`: the old point's zone names
  level-1 area 4 but lies in 7.2 area 3, which 049 now corrects at load. In-game checks
  recorded, not run.
- [11-21-2026] (22:40:03) On `feat/script-player-vision-gadget-bindings`: `spawn_gadget` with an owner and client gadgets take the
  owner's origin owner (046's `inherit_origin_owner`); `wave.rs` holds `wave_layout`, official
  `CreateGadgetWave`'s grid (truncated axes, selection sampling then a shuffle, official's float
  y), for 053's binding. Tests seen failing first; no 7.2 group calls `CreateGadgetWave`.
- [11-22-2026] (00:00:16) `BlossomChestComp` built in `blossom_chest.rs` for 069's
  `CreateBlossomChestByGroupId` (design under 069's "The blossom chest"): the row's
  `chestGadgetId` replaces the script's gadget, and `interact::reachable` gives the seam's statue
  and blossom chest claims the visibility and distance checks. Other blossom chests still refuse.
- [11-22-2026] (00:09:02) No gadget gets 051's `GadgetPlayComp`: its config is server-only
  (`079#gadget-play-configs`); the gadget play `ScriptLib` calls answer official's failure (053).
- [11-21-2026] (23:55:14) Design, for 053's `CreateChannellerSlabCampRewardGadget`
  (`feat/script-effigy-channeller-bindings`): `reward.rs` holds `GeneralReward` (official
  `GroupGadgetGeneralRewardParam`: a reward id, the qualified uids, those still to take),
  inserted on a spawned gadget; `scene_gadget_info` fills `SceneGadgetInfo.general_reward` from
  it. `GadgetGeneralRewardInfoNotify` (7.2 id 23495) is left to the take, as official. Not
  built: taking it (`GadgetInteractReq` with `INTERACT_TYPE_GENERAL_REWARD`, the grant,
  `EVENT_GENERAL_REWARD_TAKEN` and the die at the last taker) and official's world reward points.
  Test: `a_general_reward_gadget_shows_its_uids_on_its_appear_without_a_notify`.
- [11-22-2026] (00:35:02) On `feat/script-effigy-channeller-bindings`: `reward.rs` as designed, without a reason
  field. Test seen failing first. Not run in-game.
- [11-22-2026] (02:52:35) Review fixes on `feat/script-effigy-channeller-bindings`: `put_general_reward` is gone; the component alone is
  inserted and the appear carries it, since official sends `GadgetGeneralRewardInfoNotify` only
  from `GadgetGeneralRewardComp::interact`. For the take path: official
  `CreateChannellerSlabCampRewardGadget` sets `dead_time` 0, `destroy_cd` 10 and `item_limit_type`
  1503, which is `ITEM_LIMIT_ACTIVITY_CHANNELLER_SLAB` (hk4e-sources' `ItemLimitType`), not a
  reason; `GeneralReward` holds none of the three until the take reads them.
- [11-22-2026] (17:38:22) On `feat/script-create-vehicle`: player vehicles as designed under
  "Player vehicles", with 017's vehicle block, the seam's `CreateVehicleReq` and 053's
  `CreateVehicle`; tests written first but not yet seen failing, since the run had no compile
  slot. The vehicle level reuses `monster/level.rs`'s `owner_world_level`. The distance and
  cooldown checks wait on the `CONST_VALUE_VEHICLE_CONFIG` slot order; three vehicle in-game
  checks recorded unticked.
- [11-22-2026] (21:15:45) `fix/world-scene-group-member-room`, rooms as official 3.4 sets them (`GadgetParam.room_id`,
  `TrifleParam.room_id`), through 040's `SpawnRoom`: a client gadget in
  `EvtCreateGadgetNotify.room_id` (the maintainer-supplied 7.2 version dump maps no such field, so
  a 7.2 client's gadgets stay in the lobby until it is recovered); `CreateGadget` in the payload's
  `room_id`; `ServerCreateGadgetOnKillMixin` gadgets in the killed creature's room; element balls in
  `AbilityActionGenerateElemBall.room_id`; `DropOrigin.room` the source's room (official
  `Scene::dropItem`), carried on `MonsterDied.room` and `GadgetDied.room` for the seam's death
  drops; the seam's quest item in the request's `room_id`. `CreateMovingPlatform` and
  `spawn_at_avatar` set none, as official. `GadgetType::IMMOVABLE` (official `Entity::isMovable`:
  types 26, 28, 30, 35, 41, 44, 45 and 47) backs `gadget::movable`, 039's `InfoHooks::movable`.
  Tests `create_gadget_places_the_gadget_in_the_actions_room`,
  `a_client_gadget_spawns_in_the_notifys_room`, `a_drop_takes_the_room_of_its_source`,
  `the_immovable_gadget_types_match_official_is_movable`.
- [11-22-2026] (21:28:09) `fix/world-gadget-dvalin-wall`: an ability-made gadget
  (`CreateGadget`, `CreateMovingPlatform`, on-kill) with no props of its own now takes its owner's
  through 042's `init_gadget_props` creator, as official `Gadget::assignProp`, so a `KillSelf`,
  `KillServerGadget` or owner death on it sends `LifeStateChangeNotify` before `VISION_DIE`.
  Found on Stormterror's climb collider and seal in dungeon 2002, which the 7.2 client kept as an
  invisible wall after the bare disappear; 042 records the cause. `spawn_gadget` passes
  `GadgetSpawn::owner`; client gadgets pass none. In-game check recorded, not run.
- [11-22-2026] (12:28:31) Batch 21 (053, 062) on `feat/script-dormant-activity-bindings`:
  `GeneralReward` gains `drop: Option<RewardDrop>` and `GeneralReward::for_drop` (reward id 0),
  official `GeneralRewardComp`'s drop form for `CreateTreasureMapSpotRewardGadget`. Taking it is
  still open with the rest of the take path.
- [11-23-2026] (03:58:08) On `feat/world-gadget-vehicle-feeds`: `VehicleEntered` and `VehicleExited` as
  official `enterVehicle` and `exitVehicle` raise their events, after the scene response, with
  the seat's `Rider` holding its wall clock entry second for the seconds seated; 017's
  `VehicleConfig` gains `vehicle_type` (`VehicleType`, official 3.4 `Ship` 1 and `Skiff` 2, a
  later name `Unrecovered`). Tests seen failing against `todo!()` first. Not built: the killed
  event and `triggerVehicleFriends` (both built since: `VehicleKilled`, and the game seam's
  `vehicle_entered`).
- [11-23-2026] (04:20:07) `feat/world-gadget-general-reward-take`: the general reward take as
  designed under "General rewards": `GeneralReward` gains `resin`, `dead_time` and `destroy_cd`
  (10 from every script creator), `plan` and `apply` here, the seam's take in `interact.rs`
  (`INTERACT_TYPE_GENERAL_REWARD`), `GeneralRewardTaken` to 062's slab camp rotation. 053's Aster
  mid binding now gives its row's drop and resin, as official. Tests seen failing against
  `todo!()` stubs first, then passing. Gate: `cargo fmt --all --check` and `cargo clippy --workspace --all-targets -- -D warnings`
  pass; the touched crates' unit tests pass. The real-pack tests of resources (`load.rs`) and
  game (`pack.rs`) fail at load on `Server/QuestAccept.json`'s `Inferred` source, which `main`
  reads since this branch was cut; not this change. In-game checks recorded, not run.
- [11-23-2026] (04:18:04) The blossom chest save part (official 103, `BlossomChestPartBin`) is
  built with 069's blossom world side: a reloaded group respawns its chest with its claims and
  restarts the life timer; schema lock updated. `BlossomChestOpened` reports a claim. Tests first,
  gated.
- [11-23-2026] (05:37:02) Review of integration H, on `fix/game-integration-h-review`: a rider
  leaving the world gets off before its save. `VehicleExited` runs through `VehicleExitHooks`
  inline instead of the signal queue, `on_leaving` (`PlayerPhase::Leaving`) unseats the leaver,
  and `exit_all` moved from the die hook to 039's `InfoHooks::leaving` (death, `destroy`, script
  or group removal), with `on_scene_despawning` for a despawning scene. `GeneralReward` names its
  times `dead_time_s` and `destroy_cd_s`; the Aster mid and treasure map take observers are
  listed as not built. The three new vehicle tests were seen failing against `todo!()` hook
  bodies, then passing.
  Gate on the tree merged with `main`: `cargo fmt --all --check` and `cargo clippy --workspace
  --all-targets -- -D warnings` pass; `cargo test --workspace --no-fail-fast` passes (10116
  tests, 0 failed). In-game check (log out while seated, 81075) recorded, not run.
- [11-23-2026] (05:16:48) Client recovery on `fix/proto-v72-client-recovered-ids`, static analysis
  of the 7.2 client, no code change: the post-3.4 vehicle types read as `Sorush` 3, `Natsaurus` 4
  and `ParamMove` 5. The 7.0 and 7.1 clients' vehicle type enum lists `None` 0, `Ship` 1, `Skiff` 2
  and those three in that order. In 7.2 the check that an entity is a Natsaurus vehicle tests a
  gadget's vehicle component for type 4, the vehicle component's animator branch reads its move
  parameter only for type 5, and the achievements above name type 3 with Sorush gadgets. Putting
  them into 017's `VehicleType` stays open under the vehicle remainder task.
- [11-23-2026] (06:58:00) On `feat/proto-base-escoffier-and-reward-plan`: 017's `VehicleType` reads `Sorush` 3, `Natsaurus`
  4 and `ParamMove` 5, so their enter and exit events reach the watchers; test seen failing first.
  The Sorush achievement check is recorded unticked on the game seam index.
- [11-23-2026] (07:18:54) On `fix/world-scene-vehicle-exit-before-leave`: a leaving rider gets
  off in 039's new `InfoHooks::player_leaving`, run by `leave_scene` after the avatars disappear
  and before they leave the field (official `Scene::playerLeave`, then
  `PlayerVehicleComp::onLeaveScene` with `getCurAvatar`), in place of the `PlayerPhase::Leaving`
  hook that ran after `leave_world` and sent avatar guid 0; transfers get the same order. Test
  seen failing first (guid 0). The co-op logout check is recorded unticked on the gadget index.
- [11-23-2026] (08:54:38) Integration N review fix on `fix/game-integration-n-review`:
  `on_left_scene` no longer calls `get_off`, which found no seat since the `player_leaving` hook
  runs first in `leave_scene`, the only emitter of `LeftScene`; it keeps the guest's
  `SUB_PLAYER_LEAVE` vehicles. The test
  `a_guest_leaving_loses_its_seat_and_vehicles_but_the_owner_keeps_theirs` now logs the guest out
  through `leave_world`, so the seat goes through the hook. The world-gadget tests pass.
- [11-23-2026] (11:24:23) On `feat/feature-exploration-fishing`: the fish pool designed under
  "Fish pools" (official `FishPoolComp` and `MonsterFishComp`), save part 105; the player half is
  069's `fishing` and the seam.
- [11-23-2026] (12:19:52) On `feat/feature-exploration-fishing`: built "Fish pools" (`fish_pool.rs`) and save part 105, the lock blessed. The
  pure picks (stock validity and limits, the empty check, `selectFish`, the refresh plan with its
  guarantee fill, the cast filter, the day turn) were seen failing on `todo!()` stubs first. In-game
  checks on the gadget index, unticked. Gate: fmt, workspace clippy with `-D warnings` and workspace tests pass.
- [11-23-2026] (13:56:49) Review fixes on `fix/game-integration-q-review`: `fish_pool.rs` split into
  `fish_pool/` (angler, upkeep, stock); an exit despawns only the angler's own client gadgets as
  its rods (official `delRodLocalGadget`), a tick skips an angler with no current avatar (official
  `checkAndExitFishing`), and `AnglerExited` names the pool. Test
  `exit_takes_only_the_anglers_own_client_gadgets_as_its_rods` seen failing on a stub first.
  Gate: fmt, workspace clippy with `-D warnings` and workspace tests pass.
- [11-23-2026] (16:10:12) Lead in-game R01.1 to R01.3 failed on the 7.2 client: Prepare to Fish
  opens, `EnterFishingReq`/`Rsp` and `StartFishingReq`/`Rsp` (pool id only, no rod entity, as the
  7.2 sender never fills it) all succeed, but the fishing camera faces land and any cast sends
  `ExitFishingReq` with no `FishCastRodReq`. What the server sends matches official 3.4
  `playerEnterFishing` and `playerStartFishing`: the traveler swap (`SceneTeamUpdateNotify`),
  `Avatar_Fishing` and `Avatar_Fishing_OnTeam` attached (the cast, anchor and quit abilities
  reach the client in `AbilityChangeNotify` and the team update), the pool's `fish_pool_info`
  (pool 1002, area 300014) and its fish. Why the 7.2 angling controller quits on the cast is a
  client recovery question (the controller's five exit callers); nothing built
  (`fix/game-ingame-r01-r03-fails`).
- [11-23-2026] (19:20:37) Every viewpoint one-off (human answer "Add the overlay", on
  `feat/world-gadget-viewpoints-and-merchant-spot`). Re-read first: the 73 viewpoints without
  `isOneoff` already stay gone across a reload or relog (saved deleted-entity record, one-suite
  groups, no `refresh_id`); only a suite refresh brings one back, as quests do for six of their
  groups. 046's one-off check now also takes a gadget `Server/ViewpointOneoff.json` lists (017's
  `ViewpointOneoffs`). Tests: `a_viewpoint_the_overlay_lists_stays_gone_after_a_suite_refresh_and_a_reload`,
  seen failing on the missing one-off record first, and
  `a_viewpoint_without_one_off_stays_gone_after_a_reload_but_not_a_suite_refresh`, which pins the
  re-read and passed from the start. The 7.2.0 pack does not carry the overlay yet: its generator
  is the pack repository's (018). In-game check on the crate's `INDEX.md`, not run.
- [11-24-2026] (00:30:00) Multiple claims (in-game R16-1: a ley line chest's 40 resin double
  claim charged 20 and paid once). 009 mapped the 7.2 `GadgetInteractReq` field 1 as base
  `claim_times`; `reward::claim_times` passes 0 to 2 with original resin and refuses the rest
  with 830, and `blossom_chest::plan` and 050's `statue::plan` multiply the resin and roll the
  drop that many times. Tests seen failing on a `todo!()` stub first, then passing; the seam's
  `a_double_blossom_chest_claim_pays_twice_the_resin_and_grants_two_rolls` pays 40 and grants
  two rolls. In-game checks on the gadget and dungeon indexes, not run.
- [11-24-2026] (02:27:35) In-game L3-4 (summoned Waverider never drawn) on
  `fix/game-ingame-lead3-fails`, static read of the 7.2 client, no code change:
  `SceneGadgetInfo.vehicle_info` is oneof field 46 and `VehicleInfo` reads `member_list` 1,
  `owner_uid` 2 and `cur_stamina` 3 (a float) as mapped; 7.2 adds a uint at 4, a float at 5
  and a uint at 6 (AstaPS names them transform entity id, phlogiston and anim hash), none of them
  needed for a skiff. The appear otherwise matches official 3.4 `createPlayerVehicle` (owner,
  meet vision, abilities, authority peer). The cause is not found statically; a runtime trace is
  requested.
- [11-24-2026] (03:50:00) On `fix/world-dungeon-claim-and-rechallenge`: the 7.2 client sends
  `ResinCostType` 7 (Transient Resin) and 8 (Primogems) at a ley line chest, refused 830 before.
  The maintainer-supplied 7.2 version dump numbers 6 `FRAGILE`, 7 `TIMING`, 8 `HCOIN` (client
  recovery, now in base and v72). `reward.rs` gains `ClaimCost` and `stand_in_cost`, shared with
  050's statue: Fragile and Transient Resin pay one item from `CONST_VALUE_FRAGILE_RESIN_PARAM` and
  `CONST_VALUE_TIMING_RESIN_PARAM`, Primogems the day's resin purchase price (054), each for
  `CONDENSED_ROLLS` rolls and only where the claim costs 20 original resin, as condensed resin
  (agent pick: the params say one item replaces 20, the 7.2 client's dialog promises the same
  three rolls). Tests seen failing on a `todo!()` first. In-game checks on `blossom_chest.rs`, not
  run.
- [11-24-2026] (14:15:29) M8 world boss chests on `feat/m8-sweep-e-batch-3`: 019's `boss_chest`
  table, `boss_chest.rs` (official `BossChestComp` outside dungeons: activation from a stored death
  within 300 scene seconds or at once on a live chest with `BossChestActivateNotify`, the
  `interactCheck` order, the drop at the boss's level, the life timer, save part 108), 057's take
  counts, 061's `WORLD_BOSS_REWARD` and the seam's claim (week's takes, original resin with the
  weekly boss discount, `OPEN_WORLD_BOSS_CHEST`, `uid_discount_map` on the appear). Save part 108,
  not the planned 106, which is official's custom gadget tree. Agent picks: `BossDeaths` unsaved,
  the boss chest's roll lands in the bag as `addItemBatch`. Not built: dungeon boss chests (050's
  serial take counts) and condensed resin (open question). Tests seen failing on `todo!()` first;
  in-game checks on world-gadget's `boss_chest.rs` and the seam's `interact.rs`, not run.
- [11-25-2026] (18:27:37) on `fix/game-clock-rewind-stamps`: on `WallClockRewound`, `gather::on_clock_rewound`
  moves every loaded group's `gather_refresh` stamps back by `back`, so a picked point keeps the
  time it had left to respawn; `boss_chest::on_clock_rewound` and `blossom_chest::on_clock_rewound`
  move a timed chest's `dead_time` back by `back_secs` and restart its life timer (the old one
  finds another `dead_time` and does nothing), so a reload's `start` no longer adds the rewind;
  the blossom chest resends `BlossomChestInfoNotify`, the boss chest's appear carries no
  `dead_time`. Agent: keep the time left, never grant time. An unloaded group keeps its stamps.
  Tests seen failing first; in-game checks under WLD-238, WLD-239 and WLD-246, not run.
- [11-25-2026] (19:42:23) On `feat/world-vehicle-team-effects`: the vehicle remainder as designed
  under "Player vehicles": 017's `server_buff_id` and `VehicleStamina`, the rider's team buff on
  enter and exit, vehicle stamina (`Vehicle::change_stamina`, `proc_stamina`, `set_motion`, 042's
  `VehicleStaminaHooks` for the timer, 045's mixin and revive action, an `ENTITY_MOVE` route for
  the sprint cost), `VehicleKilled` for 061's `VEHICLE_KILLED_BY_MONSTER` through the seam, and
  `vehicle_loc_list` through 039's new `InfoHooks::scene_locations`. The
  `CONST_VALUE_VEHICLE_CONFIG` slot order stays unrecovered: the 3.4 source dump calls the five
  getters without their bodies, and in the 7.2 client every call passing the row's type is an
  event raise or a type init; the distance, cooldown and far-teleport checks stay unbuilt
  (`079#vehicle-const-slot-order`). Tests seen failing on `todo!()` first; four in-game checks
  added under WLD-295, not run.
- [11-25-2026] (20:31:25) Fireworm blink (`feat/world-env-animal-escape`, WLD-288), official 3.4
  `firewormSpecialEscape` and `onUpdateTimer`'s blink branch: `EnvAnimalRules.fireworm_blinks`
  became `FirewormEscape`, the three `CONST_VALUE_FIREWORM_ESCAPE_PARMA` slots in the order
  `checkEnvAnimalConfig`'s locals name them (escape radius 3, appear radius 5, two blinks in
  7.2); `EnvAnimal.blinks` is official `escape_num_`; `Leave::Blink` runs 049's `fireworm_blink`,
  then the gadget leaves with `VISION_GATHER_ESCAPE`, in a big world only. `gadget.rs` gained
  `spawn_gadget_as` for the blink's `VISION_MEET`. Tests seen failing on `todo!()` stubs first;
  `a_fireworm_near_an_avatar_neither_blinks_nor_escapes` replaced by the blink tests. In-game
  check under WLD-288, not run.
- [11-25-2026] (20:40:00) on `fix/clock-rewind-weekly-and-fish-refresh`: the fish pool's daily count (official
  `refreshDailyOutput`) reset whenever its stamp's day differed from today, so a `time reset` after
  a `time shift +1d` zeroed it again and the pool's daily limit could be fished twice. A count
  reset stamped at a later clock now holds through its own day (`refreshed_today` replaces
  `same_day`), the rule 064 and 070 follow. Test
  `a_count_reset_at_a_later_clock_holds_through_that_day_after_a_rewind`, seen failing first.
  In-game check under WLD-289, not run.
- [11-25-2026] (22:36:09) Restored `ROT_ROUND` platform rotation
  (`feat/world-platform-rot-round-and-activity-sheets`, WLD-277), official 3.4 `initRouteState`
  with `is_use_last_index`: `last_point` now returns `SimRoute::pose` (official
  `getPositionAndRotationByIndex`), the point's reach dir on a `ROT_ROUND` route and the script
  rotation on any other, sets `from` and `from_rot` to it, and the spawn takes both. Nothing new is
  saved: official `GadgetPlatformBin` holds only the route index. Tests
  `a_restored_rot_round_platform_comes_back_turned_to_its_saved_point` (seen failing first) and
  `a_restored_platform_off_a_rot_round_route_keeps_its_script_rotation`. In-game check under
  WLD-277, not run.
- [11-26-2026] (00:31:02) On `feat/world-gadget-init-tags-and-distance-consts`: WLD-218 not
  built. The 3.4 source dump declares `ConstValueExcelConfigMgr::loadConfig` without a body and
  holds neither getter, and its `checkConfig` (default distance at least the gadget interact
  check distance) passes either order, so the slot order stays the magnitude rule
  (`079#distance-check-const-slot-order`, new). WLD-254 not built: `MAX_SPLIT_COUNT` stays
  `079#drop-landing-and-spread-constants` and `autoEnterBag` client recovery; neither is in the
  7.2.0 pack.
- [11-26-2026] (00:46:10) Initial entity tags (`feat/world-gadget-init-tags-and-distance-consts`,
  WLD-221), official 3.4 `Gadget::initByConfigWithParam`, which `EntityMgr::createGadget` runs
  for every server gadget, vehicles included, and `createClientGadget` does not: design, test
  first. 044's `ConfigEntity` gains `entity_tags: ConfigEntityTags { init_tags }`
  (`entityTags.initTags`); `gadget::insert_init_tags` adds them to 045's `EntityTags` with no
  `EntityTagChangeNotify`, after `init_gadget_abilities` and before the spawn, so the appear's
  `tag_list` carries them; `spawn_gadget_as` and `create_player_vehicle` call it, client gadgets
  do not. A config without tags inserts no component. Unit tests: the config read, a group
  gadget's appear info and no notify, a vehicle's tags; each seen failing first (the field
  skipped, a `todo!()` stub). No 7.2 gadget config lists `entityTags` (two obfuscated
  single-list blocks are empty wherever they appear), so it changes nothing on today's data; the
  in-game check under WLD-221 waits on such a config.
- [11-26-2026] (00:57:05) Design for `feat/world-gadget-weapon-spawn-props` (WLD-269), official
  3.4 `EquipComp::wearEquip` and `createAndSetWeaponGadget`: a weapon wear runs
  `createAndSetWeaponGadget` for the wearer and for the avatar it swapped with, and a field
  avatar's new weapon gadget takes `genNewEntityId(PROT_ENTITY_WEAPON)` before
  `equipChangeNotify` names it; the old one leaves with `VISION_DIE`. 039's team module gains
  `renew_weapon_id(world, avatar)`: a field avatar reserves a new weapon id in its scene, its old
  reservation is freed (a spawned weapon frees its id on despawn) and `OnField.weapon_id` takes
  the new one; anything off the field is left alone. The seam's `try_wear` calls it for each
  changed avatar before `send_equip_change` when the slot is the weapon, so the notify names the
  new id, and `sync_field_weapons` sees the id change and respawns the weapon under it (the
  21:24:28 agent pick of keeping the id is dropped). The field weapon also runs
  `init_weapon_props` (049's design of this hour) with the avatar as owner. Tests: world-scene
  `renewing_a_weapon_id_reserves_a_new_one_and_frees_the_old`; `weapon.rs`
  `a_field_weapon_spawns_with_its_config_props_at_full_hp` (the respawn on an id change is
  `sync_field_weapons`' existing id match). In-game: the weapon switch under WLD-269.
- [11-26-2026] (01:40:00) `autoEnterBag` from the pack
  (`feat/world-gadget-monster-tags-and-auto-enter-bag`, WLD-254), official 3.4
  `Scene::checkIsDirectAddDropItem` (and `checkDropExcelConfig`'s gadget check, not built), which
  read the material row's `auto_enter_bag`: design, test first. The 7.2 data strips the column, so
  018's pack tool now writes it on every material row (format 2.12, branch
  `feat/seed-material-auto-enter-bag` of the resource pack repository, unmerged): true on the
  1,941 materials whose official 3.4 row sets it, false on the rest, materials newer than 3.4
  included. 017's `MaterialRow::auto_enter_bag` becomes an `Option<bool>`: `None` only on a pack
  without the column, where `Server/DropMaterial`'s `autoPick` still fills it; with the column the
  overlay goes unread. `trifle::landing` takes only `Some(true)` to the bag. Tests seen failing
  on `todo!()` stubs first: the column read, the overlay skipped beside the column, a `Some(false)`
  material landing on the ground; 017's real pack test counts 1,941 on a scratch pack carrying the
  column and still 1,929 through the overlay on the 7.2.0 pack without it. 12 materials reach the
  bag that the overlay missed (food 108475 to 108479, 109518, music scores 141088 to 141093); no
  7.2 monster drop holds an `autoEnterBag` material, so the monster drop check under WLD-254 waits
  on one, and the chest check runs on a 2.12 pack. `MAX_SPLIT_COUNT` stays
  `079#drop-landing-and-spread-constants`. The spincrystal check under WLD-223 is unticked, its
  path now the column.
- [11-26-2026] (01:26:34) Built the `ability.rs` remainder (WLD-265) against official 3.4
  `AbilityComp::summonHandler`, `Monster::initAbility`, `canAddSummonMonster`, `addSummonMonster`,
  `onSummonMonsterDie`, `notifySummonInfo`, `Monster::toClient`, `Creature::onBeforeLeaveScene`,
  the two mixins' `handleMixinInvokeEntry` and `fillRecoverInfo`, and
  `PlayerItemComp::useItemMakeGadget`.
  - 017 reads a monster config's `combat.summon.summonTags` (`ConfigSummon`, `SummonTag`: tag and
    `maxNum`, readable in 7.2); `spawn_monster` gives every monster `SummonSlots` from it.
  - `monster/summon.rs`: the summoner is the target when it is a monster, else the source monster
    when the target is a gadget with an owner; the tag must have room; the scene is the target's,
    the pose the `AbilityActionSummon` payload's (`isPosValid`, `isValidRot`); the level is the
    summoner's plus `levelDelta`, born `DEFAULT`, room 0, appearing with `VISION_MEET`
    (`spawn_monster_as`); `Summoned { summoner, alive_by_owner, tag, master, born_slot_index }` is
    on the entity before the appear, so it carries `owner_entity_id`, `summoned_tag` and
    `SceneEntityAiInfo.servant_info` (official `setServantInfo`, written only when the master id or
    slot is nonzero), and the summoner's appear its `summon_tag_map`; authority seeded from the
    summoner's peer (`force_authority`, as created gadgets); `BanAllDrop` without `hasDrop`, which
    only stops HP drops since official `onDie` overwrites the flag with the kill's own;
    `MonsterSummonTagNotify` to the summoner's viewers after each add and each summon's death.
  - Not built: `isElite` and `affixList` (`spawn_monster` takes neither outside a script, and 7.2
    hides both); `sightGroupWithOwner` and the owner's group vision type (no sight groups here).
    The 7.2 keys of `aliveByOwner`, `hasDrop`, `isElite`, `levelDelta` and `affixList` are still
    obfuscated, so on the 7.2 pack every summon reads them false or empty: it outlives its summoner
    and drops no HP drops (WLD-304 and WLD-317 blocked on client recovery).
  - 039's `InfoHooks::leaving_with`: entities named by it join the leaving entity's disappear,
    down the chain; world-gadget registers `leaving_with_owner` (living alive-by-owner
    `SubCreature` gadgets; a dying one leaves through its own death, as official kills it first)
    and `summons_alive_by`.
  - `ITEM_USE_MAKE_GADGET` (017's `ItemUseOp::MakeGadget`, player-core's
    `ItemEffect::MakeGadget`, once per use) makes the game seam call `spawn_at_avatar`.
  - Tests seen failing first on `todo!()` stubs (the resources ones by not compiling, the HP drop
    ban with its check removed); in-game checks under WLD-265, WLD-304 and WLD-317, not run.
- [11-26-2026] (02:08:55) `Summon` reads 7.2's `ODMJLJOHHCN` as `aliveByOwner` (orchestrator
  assumption q162, pending the human): it is set on the 7.2 Summon rows whose official 3.4 rows
  set `aliveByOwner`. WLD-304 and WLD-317 are no longer blocked; their in-game checks stay unrun.
  `hasDrop`, `isElite`, `levelDelta` and `affixList` stay hidden. Test
  `a_7_2_summon_reads_its_alive_by_owner_key`, seen failing before the alias.
- [11-26-2026] (03:45:00) R04-2 on `fix/world-dungeon-quit-countdown-leave`: every avatar's
  `weapon_ability_info` went out empty because the weapon entity had no abilities and no hook read
  it. Field weapons now get their gadget config abilities at spawn, and the enter info and team
  update hooks fill the block from the weapon entity under `OnField.weapon_id` (official
  `AbilityComp::toClient` of the `AvatarWeaponGadget`), empty until it spawns. Tests
  `a_field_weapon_holds_its_gadget_config_abilities`,
  `both_enter_infos_carry_the_weapon_entitys_sync_state`,
  `an_avatar_whose_weapon_has_not_spawned_sends_an_empty_weapon_block`, seen failing first. WLD-395
  added; PRO-27's and WLD-268's first checks unticked for the rerun.
- [11-26-2026] (04:30:00) R04-2 follow-ups on
  `fix/world-scene-enter-info-and-monster-weapon-abilities`: monster and equip part weapons get
  their gadget config abilities at spawn through the new `init_weapon` (official
  `WeaponGadget::init`, shared with field weapons), and a monster's `SceneWeaponInfo` carries each
  weapon's ability state. Tests `a_spawned_monster_weapon_holds_its_gadget_config_abilities`,
  `scene_monster_info_carries_each_weapons_ability_state`,
  `a_created_equip_part_weapon_holds_its_gadget_config_abilities`, seen failing first. WLD-396
  added with its in-game check, not run.
- [11-26-2026] (09:10:00) In-game failure L3-4 (summoned Waverider never drawn), checked against
  official 3.4: the vehicle appear carries what `GadgetVehicleComp::toClient` and
  `Gadget::toClient` fill for a player vehicle (`owner_uid`, `cur_stamina`, the seats, born
  `NONE`, no owner entity or group, level from `refreshProp`), and the 7.2 numbering matches (009
  Progress). The failing appears carried `authority_peer_id` 0 (the builds predate the claim
  before the first appear), but the 11-23 appears that the same 7.2 client drew and boarded did
  too, and a reappear with peer 1 stayed undrawn, so authority is not the cause. The only
  difference left in the logs is the account: boat level 30 drawn, 69 and 90 not. L3-4 is
  reworded, not fixed; WLD-291 gains a world level 0 against 8 check. Test
  `a_player_vehicle_appears_owned_with_its_config_stamina` now also pins the owner's peer as the
  first appear's authority, born `NONE` and no owner entity; it passes on main as a pin.
- [11-26-2026] (05:39:30) WLD-263 on `feat/world-gadget-owner-rules`, each checked against
  official 3.4 `onEvtCreateGadgetNotify`, `createClientGadget`, `Scene::entityDisappear`,
  `Player::enterSceneReady` and `PlayerSceneComp::setCurScene`:
  - `sight_group_with_owner`: the gadget joins the owner's sight group (`Visibility::WithOwner`,
    the owner's own root when the owner is a member). The 7.2 field stays unmapped, so a 7.2
    create never sets it.
  - The owner-left notify for a switched-out avatar: 039's new `InfoHooks::avatar_hidden` runs on
    the old avatar of a switch, and `on_avatar_hidden` sends it while the mark stays (official
    never clears `is_local_gadget_owner_`); a hidden avatar leaving the scene or the team sends
    nothing more, since official has it off the scene already.
  - A same-scene re-entry: official destroys no client gadget (`setCurScene` destroys only on a
    scene change) and 039 emits no `LeftScene` for it, so that already held; its
    `disappearInCurScene` takes the current avatar off the scene, so the hook runs there too.
  - The dungeon revise level was already built with 049's `dungeon_revise_level` (WLD-302).
  - Not built, client recovery: the 7.2 `life_by_owner_type` rule (AstaPS 126, unconfirmed in 7.2;
    which `LifeByOwner` value is 3.4's by-owner life, and what the 7.2 owner-left notify's
    `life_by_owners` carries) and `EvtDestroyServerGadgetNotify` (no cmd id in any 6.5 to 7.2 dump
    or opcode table).
  - Tests seen failing first on a `todo!()` stub or a hook-less `hide_avatar`; in-game checks
    under WLD-263, unticked, not run (the switch-out one blocked until 7.2 marks a by-owner
    gadget).
- [11-26-2026] (05:39:30) R04-2 follow-up on the same branch: 044's entity info hook fills an
  avatar appear's `SceneWeaponInfo.ability_info` from the weapon entity under `OnField.weapon_id`
  (official `AvatarWeaponGadget::toClient`), empty until it spawns. `AvatarEquipChangeNotify` is
  left as it is: the seam renews the weapon id before it, so the new weapon has not spawned yet
  (official's new weapon gadget is as fresh). Test
  `an_avatars_appear_carries_its_weapon_entitys_sync_state`, seen failing first; WLD-395 gains its
  in-game check, not run.
- [11-26-2026] (06:25:04) WLD-263 client recovery on `fix/proto-v72-client-gadget-owner-fields`,
  read statically from the 7.2 client's create sender, writer and gadget factory, whose argument
  order matches the 2.8 client's named gadget factory:
  - The 7.2 create carries `sight_group_with_owner` at 8 and `is_true_life_time_by_owner` at 1817
    (a bool the client sets whenever the gadget's `life_by_owner_type`, 126, is `V2` or `V3`); 009
    maps all three. Official 3.4 reads only the bool, so the existing rules now run on 7.2 and the
    type stays unread. Bools 11 and 914 are the factory's async load and peer flags, not mapped.
  - The 7.2 owner-left notify's `life_by_owners` only picks how the client queues its handling (a
    `V3` entry, another mode); the destroy takes every gadget filed under the owner. Official 3.4
    leaves it empty, and so does this server.
  - `EvtDestroyServerGadgetNotify`: not built. 29377 (one entity id at 9) is sent for a server
    entity by a collider component that destroys a client entity locally instead, but it is not
    told apart from the unmapped `EntityAiKillSelfNotify`.
  - Follow-ups: server `CreateGadget` and `CreateMovingPlatform` join the owner's sight group under
    `sightGroupWithOwner` (official `createGadgetHandler`, WLD-264), and the client gadget owner
    lookup skips a hidden (switched-out) avatar (official `findEntity`).
  - Tests `create_gadget_with_its_owners_sight_group_is_seen_exactly_with_the_owner`,
    `a_moving_platform_with_its_owners_sight_group_is_seen_exactly_with_the_owner`,
    `a_switched_out_avatar_is_neither_owner_nor_prop_owner_of_a_new_gadget` and 009's golden test,
    each seen failing first. In-game checks under WLD-263 and WLD-264, unticked, not run.
- [11-26-2026] (06:53:09) On `fix/resources-post-34-enum-codes`, from static analysis of the 7.2 client: its entity type
  enum keeps 3.4's codes and adds `UgcSpecialGadget` 73 to `BrokenIce` 78, which `GadgetType`
  now carries (WLD-220). Excel types `Avatar` (9 rows), `NPC` (2) and `Monster` (1) are 3.4
  entity types `GadgetType` does not list, so they still code as 0. Test seen failing first;
  in-game check under WLD-220, not run.
- [11-26-2026] (08:07:28) WLD-263 and WLD-264 follow-ups on `fix/world-gadget-owner-followups`,
  each checked against official 3.4 `summonHandler`, `createGadgetHandler`,
  `createMovingPlatformHandler`, `onEvtCreateGadgetNotify` and `createClientGadget`:
  - `Summon` under `sightGroupWithOwner`: the summon joins its summoner's sight group
    (`spawn_monster_as` takes the sight owner; `spawn_monster` passes none).
  - `CreateGadget`, `CreateMovingPlatform` and `Summon` copy the owner's `GroupVisionType` onto
    what they create before its appear (official `setGroupVisionType`); on-kill gadgets and
    client gadgets do not, as official.
  - Client gadget rooms: official reads the notify's `room_id`, which this server already did; the
    7.2 create carries it at 1 (009), so a client gadget now lands in the client's room (WLD-371).
  - `is_peer_id_from_player`: the 7.2 create carries it at 914 (009). Official `createClientGadget`
    gives the gadget the sender's peer when it is set, when there is no owner or when the owner is
    an avatar, else the owner's authority peer; the holder here is that peer's player
    (`AuthorityRule::Owner`), the sender while the owner has no holder (agent; official sets 0).
    The appear's `ClientGadgetInfo` echoes the flag (official `GadgetClientComp::toClient`).
  - Tests `a_summon_with_its_owners_sight_group_is_seen_exactly_with_the_summoner`,
    `created_gadgets_and_moving_platforms_take_their_owners_group_vision_type`,
    `a_summon_takes_its_summoners_group_vision_type`,
    `a_client_gadget_is_held_by_its_monster_owners_holder_unless_the_sender_claims_it`,
    `a_client_gadget_appears_to_every_viewer_but_its_creator` (now with the flag) and 009's
    `v72_evt_create_gadget_notify_carries_the_room_at_1` and
    `v72_evt_create_gadget_notify_carries_the_peer_flag_at_914`, each seen failing first. In-game
    checks under WLD-263, WLD-264, WLD-265 and WLD-371, unticked, not run.
- [11-26-2026] (09:17:33) In-game failure L16-1 (WLD-291 at world level 8) on
  `fix/world-gadget-vehicle-appear-and-logout`, checked against official 3.4 `onCreateVehicleReq`,
  `Scene::createPlayerVehicle`, `onVehicleEnterScene`, `clearPlayerVehicle`, `Scene::toBin`,
  `Scene::fromBin`, `initVehicleEntity` and `Entity::toClient`:
  - The appear's `VISION_MEET` is official (`createPlayerVehicle` enters with the meet context),
    as are the position and rotation from the request; the same shape was drawn on 11-23.
  - The kept boat is official too: the owner's vehicles live as long as the world (only a guest's
    die, `SUB_PLAYER_LEAVE`), and the failing relog was a reconnect into the same world.
  - Fixed: official saves the owner's live vehicles in player scenes with the scene (`SceneBin`
    `vehicle_list`: gadget id, position, rotation) and makes them again when the scene inits, at
    the world level of the time. New WorldOwner part `world-gadget/vehicles` (`vehicle_save.rs`,
    `OwnerVehiclesCompBin`): saved from the live vehicles of each spawned scene, kept for scenes
    not spawned since the load, made again by 039's `spawned` hook. Not built: a room's vehicles
    when the room despawns before the save.
  - Fixed: a player vehicle carries its born pos and its appear the open AI at that pos
    (official `setBornPosition` and `Entity::toClient`). Every other non-monster entity still
    sends neither, nor `client_extra_info` without an anchor or `entity_client_data`; left for
    039.
  - Tests `the_owners_vehicle_comes_back_where_it_was_left_when_its_scene_spawns`,
    `a_saved_vehicle_stays_in_the_save_until_its_scene_spawns`,
    `a_guests_vehicle_stays_out_of_the_owners_save`,
    `a_player_vehicle_appears_born_where_it_was_summoned_with_its_ai_open`, each seen failing
    first. WLD-399 added; WLD-291's world level check reworded (face the water, spot clear). In-game
    checks not run.
- [11-26-2026] (09:27:15) The pack generator for `Server/ViewpointOneoff.json` is built on the pack
  branch `feat/resources-viewpoint-oneoff-build` (018, PLT-286): 73 rows on the 7.2.0 pack, the
  73 viewpoints above. Until a pack built from it is live, the overlay in-game check still waits.
- [11-26-2026] (10:30:00) In-game failure L16-4 on `fix/world-scene-vehicle-rider-sight`: a
  ridden Waverider got `SceneEntityDisappearNotify MISS` to its own rider about 200 m from the
  boarding point, since the 7.2 client moves only the boat and the rider's sight centre stayed
  on the seated avatar's last own position. Fixed to official `processVehicleExtraMove`: the new
  `riders.rs` route carries every rider's current avatar with the vehicle's move (039's
  `carry_rider`). Test seen failing first; in-game check under WLD-400, not run. Follow-up:
  `MOTION_DESTROY_VEHICLE`.
- [11-26-2026] (18:59:11) In-game failure L17-2's side note (the co-op guest did not draw
  Columbina's burst field, gadget 41125001; the host did) on
  `fix/world-scene-guest-avatar-field-gadget`, checked against official 3.4
  `onEvtCreateGadgetNotify`, `createClientGadget`, `Gadget::init`, `Gadget::assignProp`,
  `Creature::toClient` and `GadgetClientComp::toClient`:
  - The host's create was `ONLY_SERVER`, so the guest learns of the field only from its
    `SceneEntityAppearNotify`, as on official. That appear carried no `life_state`: the field's
    config takes `useCreatorProperty`, and `init_props` passed no creator to 042's
    `init_gadget_props`, so it got no props and stayed `LIFE_NONE`. Official copies the prop
    owner's (else the owner's) props and creates it alive. `init_props` now passes that creator.
  - Still different from official, not changed here: the appear's `ClientGadgetInfo` lacks
    `camp_id`, `camp_type`, `async_load`, `is_peer_id_from_player` and `target_entity_id_list`.
    The 7.2 create carried camp type 2 at 5, camp id 1001 at 14 and the peer flag at 914 (AstaPS
    agrees on all three), all unmapped in 009; echoing them needs that mapping first.
  - Tests `a_propless_client_gadget_copies_its_prop_owners_props`,
    `a_propless_client_gadget_without_a_prop_owner_copies_its_owners_props` and
    `a_guest_sees_a_propless_client_gadget_alive`, each seen failing first. WLD-261 gains the
    in-game check, unticked, not run.
- [11-26-2026] (14:15:22) WLD-261 follow-up to the L17-2 guest field: `ClientGadget` keeps a
  `ClientGadgetEcho` of what official 3.4 `GadgetClientComp` copies from the create (target,
  target list, camp id and type, async load, peer flag), and the appear's `ClientGadgetInfo`
  echoes it as official `toClient` does; `guid` is never sent back. 009 maps the 7.2 create's
  `camp_type` 5, `camp_id` 14, `is_peer_id_from_player` 914, `room_id` 1, `guid` 15 and
  `target_entity_id_list` 768, so `SpawnRoom` reads the real room (WLD-371 is built);
  `is_async_load` stays unmapped and reads false.
  - Vehicles: `create_player_vehicle` passes no creator to `init_gadget_props`, as official 3.4
    `Scene::createPlayerVehicle` builds its `GadgetParam` with no owner or prop owner, so
    `assignProp` has none; no change.
  - Follow-ups, not built: official `createClientGadget` sets the gadget's owner and prop owner
    before `Gadget::init`, so `assignProp` copies a creator-property client gadget's props from
    its prop owner, else its owner, where `init_props` passes no creator; and official picks the
    authority peer from `is_peer_id_from_player` and the owner, where `AuthorityRule::Owner`
    always takes the sender.
  - Tests `a_client_gadgets_appear_echoes_the_creates_camp_and_targets` and 009's golden test,
    each seen failing first. In-game checks under WLD-261 and WLD-371, unticked, not run.
- [11-26-2026] (20:00:04) Design for `EvtDestroyServerGadgetNotify` (WLD-263), official 3.4
  `FightHandler::onEvtDestroyServerGadgetNotify`, now routable as 009 maps it to 29377:
  - 017 (`binout/gadget.rs`): `GadgetConfigs::can_remove_by_client(json_name) -> bool`, the
    config's top-level `canRemoveByClient` (129 7.2 configs set it, none to false), with
    `with_removable_by_client` for packs built in code. Test
    `a_gadget_config_reads_can_remove_by_client`.
  - World-gadget (`client.rs`): `on_destroy_server(world, ctx, notify)`, no response and no
    forward. In the sender's scene, an entity that is a `Gadget` whose row's config sets the flag
    is killed through its HP with `HpReason::SubKillServerGadget` when alive and leaves with
    `VISION_DIE` (`ability.rs`'s `kill_or_leave`, which official `killServerGadgetHandler`
    shares); anything else is dropped with a `debug!`. Official checks neither the creator nor
    the authority, so neither is checked here.
  - Tests (harness, as the rest of `client.rs`):
    `a_removable_gadget_the_client_destroys_dies_then_leaves`,
    `a_removable_gadget_without_hp_leaves_with_die`,
    `a_gadget_the_config_keeps_or_a_monster_is_not_destroyed_by_the_client`. In-game check under
    WLD-263.
- [11-26-2026] (20:45:00) Built the 20:00:04 design, with one change: a gadget the kill does not
  take (no HP, or already dead) leaves through `kill_self.rs`'s `leave`, official
  `leaveScene(VISION_DIE)`, rather than `kill_or_leave`'s bare despawn, so a group member leaves
  its group as `Group::delEntity` does. Each new test was seen failing first on a `todo!()` stub.
  WLD-263 is built; its new in-game check is unticked, not run.
- [11-27-2026] (05:35:33) R04-2 rerun (MAIN62, home entry with Kaeya, Zhongli, Amber and Barbara)
  on `fix/world-ability-weapon-info-at-entry`, checked against official 3.4: empty weapon blocks
  and `is_inited` unset at entry are official, so no server change. `AbilityComp::toClient` lists
  every ability only for an avatar or team entity and any other's only with an override, and the
  four weapons' `Avatar_Weapon_Metal` has no specials. `is_inited` is the client init flag,
  cleared by `delAvatarAndWeaponEntity` on leaving a scene; the 7.2 client sends
  `ClientAbilityInitFinishNotify` for the new weapons only after `EnterSceneDoneReq`, and the log
  shows those land on known entities. Official `initOverrideMapByOwnerAvatar` (a weapon ability's
  overrides from its owner's talents) is not built; no 7.2 talent targets an avatar weapon
  ability. Test `a_fresh_weapon_without_overrides_enters_with_an_empty_weapon_block` pins it; it
  passes on main and fails when every weapon ability is listed. PRO-27's check reworded.
- [11-27-2026] (07:01:39) In-game failure L20-4 (WLD-291 l1: after a hard restart the kept
  Waverider at waypoint 1003 showed no board prompt, and a summon said "No space to summon") on
  `fix/world-gadget-kept-boat-board`. No server change:
  - The kept boat's appear matches, field for field, the one an earlier run boarded after a
    restart: `owner_uid`, `cur_stamina` 240, no members, interact on, motion and abilities. The
    owner part keeps only gadget id, position and rotation, so no seat or ride state survives.
  - Client recovery (7.2, from the 7.1 client's vehicle interaction component, matched by its
    fields): the prompt opens only when the local avatar enters the boat's `field` (`CircleR4`) in
    a move, fall, jump, drop, fly or swim state. The prompt then needs a free seat in the member
    list the client holds, the player's own boat or a seat option open to others, and the local
    avatar not already on that entity. Only an `OUT` of the local player hides it, for the
    component's delay.
  - Every L20-4 try was a `tp` that placed the avatar 1.8 to 3.5 m from the boat, and it stayed
    inside 4 m, so it never entered the field. The earlier run also got no prompt after a `tp` to
    3.9 m and boarded once it swam in from 10 m. "No space to summon" with the own boat on the
    spot is official (L16-1). The check now says to swim in from outside 4 m; WLD-291 l1 stays
    unticked, not run.
- [11-27-2026] (12:59:17) In-game failure L20-5 (WLD-291 l1: a guest joining while the host rides
  its Waverider loaded into a broken scene, team slots "?" and the Waverider skill bar) on
  `fix/world-gadget-vehicle-member-uid`, checked against official 3.4:
  - The boat's `vehicle_info` matched official `GadgetVehicleComp::toClient` already: each seat
    as `pos` and `avatar_guid`, no `uid` (only `VehicleInteractRsp` carries the uid, in both its
    success and refusal paths). `an_occupied_vehicle_lists_its_seats_by_avatar_guid_without_the_uid`
    pins it; it passes on main.
  - The deviation: official `Avatar::toClient` calls `fillVehicleInfo` only when the avatar
    `isOnScene`, but our hook named the seat on every avatar of the rider, so the guest's
    `SceneTeamUpdateNotify` (sent before the boat appears) seated the host's off-field avatar
    too. The hook now goes by the team update's `isOnScene` reading (not `Hidden`);
    `a_riders_avatar_off_the_scene_names_no_vehicle` was seen failing first.
  - Not changed: the member `uid`. Whether the 7.2 client resolves a uid-less member differently
    from 3.4 is unknown; a client probe settles it if the rerun still fails. WLD-291's new
    co-op join check is unticked, not run.
- [11-27-2026] (13:46:25) In-game failure L20-5 rerun on main b1a4a558b (the guest still loads
  broken) on `fix/world-gadget-rider-scene-team-on-join`. No server change; every packet the guest
  gets matches official 3.4:
  - Join (13:28): the guest's team update has the host's riding avatar on the scene with
    `cur_vehicle_info`, its other avatar off; the boat then the seated avatar appear MEET. The
    host's single-to-co-op re-entry (`ENTER_GOTO`, reason 58) hides its avatar, the team update
    at its `SceneInitFinishReq` lists it off the scene, and it appears again (TRANSPORT) still
    seated. Official 3.4 does the same: `Player::disappearInCurScene` runs
    `PlayerVehicleComp::onDisappearInCurScene`, which gets the rider off only when the goto moves
    it more than `getVehicleTransferMaxDistance` from the vehicle (here 0 m), and
    `Avatar::toClient` fills the seat only while `isOnScene`. The other `exitVehicle` callers
    (leaving the scene, `checkVehicleDistance` on a move, boarding another, the interact request,
    the vehicle leaving the scene, a GM command) do not run on the world turning co-op.
  - The guest relog at 13:31, while the host rode and with no host re-entry, broke the same way,
    so the re-entry is not the trigger. A relog after the host got off (13:33) loaded fine; the
    only difference is the seated host (its avatar's `cur_vehicle_info`, the boat's member).
  - Client recovery from the 7.0 client, matched by fields: the boat appear and
    `VehicleInteractRsp` both store each member's avatar guid by `pos` on the gadget and never
    read `uid`, so adding the member uid would change nothing. An avatar's `cur_vehicle_info`
    goes onto that avatar's own data object (built per appear from its guid): entity id, seat,
    its `gadget_id` and `vehicle_type`, and the enter pose; leaving with a type of 2 to 5 raises
    a UI event. We send `entity_id` and the seat, as official 3.4 `fillVehicleInfo` does. Where
    the guest's own skill bar and team slots pick up the host's seat was not found statically.
  - Not built: filling `gadget_id`, `vehicle_type` and the enter pose (no evidence the guest
    needs them, and official 3.4 sent none of them). Next is a probe on the guest client after it
    loads: its current avatar entity and guid, that avatar's vehicle fields, the boat's seat guids.
    WLD-291's co-op join check stays unticked, not run.
- [11-27-2026] (08:00:28) Authority review fixes on `fix/world-scene-authority-official-rules`:
  a driver getting off now drops the vehicle's forced hold with its lock (039's
  `unlock_authority`), so the next refresh re-picks it if the driver no longer sees the boat;
  ability-made gadgets take their config's `AuthorityPrefs` before they spawn (tested:
  `create_gadget_takes_its_configs_authority_flags`). The seat releases on a far same-scene
  teleport (`onDisappearInCurScene`) and on drifting from the boat (`checkVehicleDistance`) stay
  unbuilt: their `CONST_VALUE_VEHICLE_CONFIG` slots are still unrecovered
  (`079#vehicle-const-slot-order`). Ability-made gadgets still skip the config's init tags, which
  official `initByConfigWithParam` also sets.
- [11-27-2026] (09:40:57) In-game failures L20-5 and L21-3 (WLD-291 l1's co-op guest, WLD-405 l1
  and l2's screen halves) on `fix/world-gadget-cur-vehicle-enter-pose`:
  - Client recovery (7.2): the avatar data object's vehicle update copies `CurVehicleInfo`'s
    `entity_id`, `pos`, `gadget_id` and `vehicle_type`, then dereferences `enter_pos` (4) and
    `enter_rot` (6) with no null check; the parser allocates a `Vector` only when the field is
    on the wire. The remote avatar appear, the own avatar appear and the team update loop all
    call it before the avatar is built, so a seated avatar's `cur_vehicle_info` without the
    vectors threw on every 7.2 client: the guest's team update stopped at the host's seated
    avatar (L20-5's "?" slots) and the seated guest was never built on the host (L21-3).
  - The deviation: official 3.4 `fillVehicleInfo` sends only `entity_id` and `pos`, since its
    client had no vector fields. `avatar_vehicle_info` now always sends both vectors (the
    vehicle's current position and rotation, since the boarding pose is not kept), the gadget id
    and `VehicleType::code`. Tested: `a_riders_avatar_names_its_vehicle_and_seat`,
    `a_riders_vehicle_info_carries_the_enter_pose_on_the_wire_even_at_zero`, both seen failing
    first.
  - Open: whether the host's empty boat after the guest got off (L21-3's board half) draws once
    the seated guest stops throwing; if not, it has a second cause. All three checks stay
    unticked, not run.
- [11-27-2026] (14:51:05) Client recovery on `fix/proto-v72-excel-keys-and-framing` (WLD-215):
  70900006's `JDELNJFEIPI` is `stopLastTime` (Open questions), matched against the official 3.4
  config of the same gadget. No official 3.4 gadget config sets a non-zero `startValue` or
  `stopValue`, and no 7.2 config carries either, so a gear's maxima come only from scripts and the
  config needs no reader (Gears). No code changed.
- [11-27-2026] (14:40:00) On `fix/proto-v72-combat-avatar-activity-fields` (WLD-265): 7.2's
  `Summon` class (the one action config class holding all six obfuscated keys of the pack's
  `Summon` rows) has exactly one uint array, `DBHGLFOFDIE`, and one `DynamicInt`,
  `PGPKECLLGBH`, as the 2.8 client's named `Summon` has only `affixList` and `levelDelta`; every
  `DBHGLFOFDIE` value in the pack is a `MonsterAffixExcelConfigData` id, and no 7.2 row sets
  `PGPKECLLGBH`. 017 reads them as `affix_list` and `level_delta`, and `summon` hands the list to
  `spawn_monster_as` as the official `summonHandler` adds it to the new monster's affix set. The
  class holds twelve bools (3.4 has five, two of them default true in 7.2's constructor) and its
  own methods read none, so `hasDrop` and `isElite` stay unrecovered. Tests
  `a_7_2_summon_reads_its_affix_list_and_level_delta_keys` and `a_summon_takes_its_actions_affixes`,
  seen failing first; in-game check under WLD-265, not run.
- [11-27-2026] (20:41:44) `fix/world-gadget-owner-authority-at-spawn`: a summon and an ability-made
  gadget or moving platform carry world-scene's `AuthoritySeed` with the summoner's or owner's
  authority peer into the spawn, instead of `force_authority` afterwards, so the appear already
  names that peer and no `EntityAuthorityChangeNotify` follows (official `setAuthorityPeerId`
  before `enterScene`; 039 entry of this date). Tests
  `a_guest_held_summoners_summon_appears_held_by_the_guest_unannounced` and
  `a_guest_created_gadget_appears_held_by_the_guest_unannounced`, seen failing first; two
  in-game checks under WLD-70, not run.
- [11-28-2026] (07:09:56) Coverage sweep of the 46 open items against main
  (`feat/world-gadget-plan-sweep`). Nothing was DONE but unticked and nothing is a GAP, so no code
  changed.
  - STALE, the 40 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under WLD-211 to WLD-295, where their state lives (several are ticked there, none here,
    as none was run in this task). The list now names the catalogue features per file.
  - STALE, `WindSeedSpawnerMixin`: no ability config of the 7.2.0 pack holds the mixin, so no 7.2
    client invokes it. Task removed; Ability executors and WLD-265 reworded.
  - BLOCKED, kept open: `Summon`'s `hasDrop` and `isElite` (client recovery, WLD-265);
    `CONST_VALUE_DISTANCE_CHECK` slots (079 "Distance check const slot order", WLD-218);
    `MAX_SPLIT_COUNT` (079 "Drop landing and spread constants", WLD-254: the 3.4 source dump's
    `dropAndSplitItems` reads a function-local static whose value it never shows); gather save
    types (079 "Gather respawn and gather point lists", WLD-247: `gather_refresh_id_map_` has a
    getter but no filling code in the dump); `CONST_VALUE_VEHICLE_CONFIG` slots (079 "Vehicle
    const slot order", WLD-294).
  - Tests list: `a_pick_item_gadget_skips_the_distance_check` dropped (trifle's
    `a_trifle_far_away_plans_its_pickup_without_a_distance_check` covers it), and two renamed tests
    listed under their names on main
    (`weapons_and_artifacts_drop_one_line_per_piece_and_other_lines_stay_whole`,
    `vehicle_types_carry_their_client_codes_and_unknown_ones_none`).
- [11-28-2026] (16:45:00) WLD-265 on `feat/world-ability-client-recovery`, static only. The 7.2
  `Summon` class (`FIGPPIJKNCE`) defaults three of its twelve bools to true in its constructor
  (0x80, 0x88, 0x91), none of which any 7.2 row sets, and no 7.2 `Summon` row writes a false
  bool; its own methods read none of them. On the 38 7.2 summons whose monsters official 3.4 also summons,
  `ODMJLJOHHCN` is always true and `EPHJMNGALHH` and `KKIEMHEJMHG` never, while every 3.4 row
  writes `hasDrop` false and none sets `isElite`; so none of those three is `hasDrop`, and only
  `KKIEMHEJMHG` (17 post-3.4 summons) or a bool no row sets can be either flag. Only an official
  spawn tells, so the gap moves to `079#summon-drop-and-elite-flags`. Behaviour unchanged: no 7.2
  summon drops or is elite, which every paired row agrees with.
- [11-29-2026] (07:35:43) WLD-258 on `feat/world-gadget-client-gadget-fields`: `ClientGadgetEcho`
  keeps the create's `target_lock_point_index_list` (7.2: 763) and the appear sends it as
  `ClientGadgetInfo` 9, which official 3.4's info lacks (agent: the 7.2 client gives both the same
  obfuscated name; 009). The create's 2006 and 2028 (`ClientGadgetInfo` 10 and 11, Beyond) have no
  base name and are not kept. Test `a_late_guest_sees_the_creates_lock_points_in_the_appear`, seen
  failing first. The guest charged shot and hilichurl arrow checks are unticked until rerun (a
  monster aiming at an avatar may set a lock point); the skill gadget check and WLD-261's
  Columbina field check stay ticked, as their creates carry no 763 and their appear bytes are
  unchanged. The new check runs with the guest already in the scene, which the same `info` serves.
- [11-30-2026] (03:55:00) on `feat/world-gather-drops-misc`:
  - `MAX_SPLIT_COUNT` is 30, from 7.2 behaviour; `[game.world.drop] max_split_count`
    defaults to it (WLD-254). Test
    `the_default_split_cap_lands_35_pieces_as_31_trifles_as_recorded`, seen failing first.
  - Gather respawn by save type (WLD-247), as "Gather points" now says: `GatherRow.save_type`,
    `OWN` slot 0 and `LOW` to `HIGH` slots 1 to 3 from the 3.4 save types and the wiki's respawn
    times, due by official `isTimeToRefresh`, `respawn_after` for rows without one. Tests
    `a_point_is_due_by_its_policy_else_after_the_flat_period`,
    `save_types_take_their_const_slots_and_none_takes_no_policy` and
    `a_low_save_type_point_skips_the_flat_period_for_the_next_day_begin`, the first and last seen
    failing first.
  - The enter distance check of `enter` (WLD-294), slot 0 of `CONST_VALUE_VEHICLE_CONFIG`, as
    inferred; the other four getters wait. Tests
    `a_vehicle_past_the_enter_distance_refuses_the_boarder` and
    `vehicle_limits_read_only_the_recorded_enter_slot`, written with the check.
  - `CONST_VALUE_DISTANCE_CHECK`'s slot order (WLD-218) is settled by server-only data,
    as built; the live pack's 3.4 subfield rows make ore veins drop (WLD-250).
  - Boss chests outside dungeons take original resin only (WLD-241): pinned by the seam test
    `an_open_world_boss_chest_takes_original_resin_only_with_condensed_resin_held`, which passes on
    the existing code.
  - The bramble chest (WLD-370) opens through the pack's `Chest_Interact` controller once its
    `GrassMaterial` modifier's `ExecuteGadgetLua` runs; test
    `burning_the_brambles_off_runs_chest_interact_and_opens_the_chest` (script-world-gadget), which
    passes on the existing code.
- [11-30-2026] (04:10:00) Review fixes on `feat/world-gather-drops-misc`:
  - Day-begin gather points (WLD-247) now count from their group's time per save type, as
    official `group_refresh_time_map_` ("Gather points"), replacing the per-pick agent pick; day
    begin confirmed as local 00:00 (official `TimeUtils::getDayTime`, no 4 h offset). Tests
    `a_day_begin_point_counts_from_its_groups_time_not_its_pick`,
    `a_save_types_group_time_starts_at_its_first_spawn_and_restarts_at_a_due_load` and
    `a_loaded_group_restarts_its_due_time_so_a_later_pick_stays_gone`, seen failing first;
    `an_own_save_type_point_is_back_48_hours_after_its_pick` and resources
    `save_types_round_trip_through_their_values`, which held from the start.
  - `a_vehicle_past_the_enter_distance_refuses_the_boarder` also boards a vehicle 20 m away on
    the ground and 32 m in 3D; a 2D check fails it.
  - The example config's `max_split_count` is 30; the unreproducible 30-particle check under
    WLD-252 is dropped, WLD-247's check is unblocked into WLD 4.4.
- [11-30-2026] (04:10:00) WLD-265 ticked as built on `feat/ability-runtime-gaps`, build-first
  sprint: `MonsterSpawn` gains `is_elite` (official `MonsterParam.is_elite`), which `summon` fills
  from the action's `isElite`, so an elite summon spawns elite with its elite abilities; a
  script's own flag still counts. The 7.2 keys of `hasDrop` and `isElite` stay unknown, so 7.2
  summons keep the 3.4 fallback; the gap stays in `079#summon-drop-and-elite-flags` and on
  WLD-265's new in-game check. Test `an_elite_summon_spawns_elite`, seen failing with the summon
  passing false.
- [11-30-2026] (16:40:00) WLD-294 ticked as built on `feat/player-core-limits-and-vehicles`,
  build-first sprint: the create distance and cooldown (`check_create`,
  `start_create_cooldown`), the ride distance exit (`check_ride_distance`) and the transfer exit
  (`exit_on_far_transfer`), as "Player vehicles" says. The create distance's slot is inferred,
  the other three guessed as "Player vehicles" says (`079#vehicle-const-slot-order`), so the
  in-game checks carry the server data blocker. Tests
  `a_summon_past_the_create_distance_on_the_ground_is_a_bad_position`,
  `a_summon_inside_the_cooldown_is_refused_and_one_after_it_passes`,
  `a_rider_whose_avatar_moves_past_the_ride_distance_gets_off`,
  `the_vehicle_s_own_move_never_trips_the_ride_distance`,
  `a_same_scene_teleport_ending_past_the_transfer_distance_gets_the_rider_off` and
  `hiding_the_avatar_outside_a_same_scene_teleport_keeps_the_rider_seated`, seen failing on
  `todo!()` stubs first; `vehicle_limits_read_only_the_recorded_enter_slot` is now
  `vehicle_limits_read_each_getter_from_its_slot`.
- [11-30-2026] Review fixes on `feat/player-core-limits-and-vehicles` (WLD-294).
  - The ride check skips the moves official `setMotionInfo` never checks (`NONE`, `FIGHT`,
    `LAND_SPEED`, a `FALL_ON_GROUND` at x and z 0) and any vehicle with no `seats`
    (`VehicleConfig.has_seats`); forced exits carry `interact_reason` `SPEED_CHECK` (ride) and
    `ENTER_SCENE` (transfer). The slot comments and docs state the inferred and guessed slots.
  - Tests `a_fight_or_none_move_or_a_landing_at_zero_never_trips_the_ride_distance` and
    `a_seatless_vehicle_s_rider_never_trips_the_ride_distance` seen failing on the code before
    the fix, as were the reason asserts added to the ride and transfer tests.
- [11-30-2026] WLD-352 review fix on `feat/world-play-scene-play-battles`: `GeneralReward` gains
  `player_drops`, official `qualify_info_map`'s drop per uid, which `plan` takes over `drop`. Test
  `a_players_own_drop_is_planned_over_the_shared_one`.
- [12-01-2026] `feat/player-avatar-focus-anim-projector` (WLD-410): `ProjectorOptionReq` (1140)
  is answered on 6901 as "Projectors" above says, with `[game.world] strict_projector_owner` for
  the owner check official only logs. The group's projector entity id and the screen gadget's
  `ScreenInfo` are not built. Tests seen failing on a `todo!()` stub: world-gadget
  `create_raises_the_screen_and_destroy_lowers_it_each_only_once`,
  `an_unknown_op_a_missing_entity_and_another_gadget_type_are_refused`,
  `a_guest_operates_the_projector_unless_strict_projector_owner_is_on`; game
  `a_preset_world_carries_the_group_gather_drop_interact_log_and_projector_sections`. In-game check
  under WLD-410, not run.
- [12-01-2026] WLD-410 review fixes on `feat/player-avatar-focus-anim-projector`: a home world
  refuses with `FAIL` before the owner check, and an entity that is not a gadget is
  `ENTITY_NOT_EXIST`, as official. Tests seen failing first: world-gadget
  `an_entity_that_is_not_a_gadget_does_not_exist`, `a_home_world_refuses_before_the_owner_check`.
- [12-01-2026] `feat/world-gadget-screen-info` (WLD-410): op 1 stores the projector's entity id
  on its group (`GroupProjector`) before the state change, and op 2 leaves it, as official; a
  `Screen` gadget gets `Screen` at creation and appears with `ScreenInfo`, as "Projectors" above
  says. Official sends no screen update, so none is sent. Tests seen failing on a `todo!()` stub:
  world-gadget `create_stores_the_projector_on_its_group_and_destroy_leaves_it`,
  `a_screen_carries_the_projector_its_group_held_when_it_was_created`. In-game check under
  WLD-410, not run.
- [12-02-2026] `feat/feature-exploration-gather-extra-items` (WLD-416): a gather grants its row's
  `extraItemIdVec` one each ahead of its item, in one grant and one drop hint, as "Gather points"
  above says (official `GatherComp::interact`). Tests seen failing on a `todo!()` stub:
  resources `a_gather_row_reads_its_extra_items_and_none_when_absent`; world-gadget
  `a_gather_plans_its_rows_extra_items_before_its_item`,
  `a_drop_hint_names_the_extra_items_then_the_item_in_one_notify`. In-game check under WLD-416,
  not run.
- [12-02-2026] `feat/feature-exploration-gather-extra-items` (WLD-416): an extra `classify`
  refuses (point type 2073's 120961) is left out of the gather's grant and drop hint, which now
  takes the plan's lines, so the point still gives its item. Test seen failing first: game
  `a_gather_leaves_out_an_extra_nothing_takes_and_still_grants_its_item`. In-game check under
  WLD-416, not run.
- [12-02-2026] `feat/player-core-gain-chest-phlogiston` (WLD-416): 055 now uses
  `ITEM_USE_ADD_PHLOGISTON` on gain, so 120961 classifies and the seam's leave-out of refused
  gather extras is removed; the 2073 point's grant and drop hint carry the phlogiston again.
  Test seen failing first: game `a_gather_uses_its_phlogiston_extra_on_gain_and_grants_its_item`.
  In-game check under WLD-416, not run.
- [12-02-2026] `feat/player-core-phlogiston-team-sgv` (WLD-416): the 7.2 phlogiston bar reads
  the team entity's `SGV_PlayerTeam_Phlogiston`, not prop 10054 (055's dated entry), so the 2073
  point's phlogiston now shows on the bar through the game seam's mirror (ACC-305). WLD-416's
  in-game check no longer waits on client recovery.
- [12-03-2026] (02:38:56) `fix/world-gadget-entity-death-gaps` (WLD-421): an applied vehicle
  move in `MOTION_DESTROY_VEHICLE` kills the vehicle through its HP (`SubKillSelf`, no killer) and
  carries no rider, as official `processVehicleExtraMove`. Test seen failing first: world-gadget
  `a_destroy_vehicle_move_kills_the_vehicle_and_leaves_its_rider_behind`. In-game check under
  WLD-421, not run.
- [12-03-2026] (03:37:20) WLD-421 review fix: the destroy test also checks the rider's seat is
  freed and its `VehicleInteractRsp` `OUT` went out.
- [12-02-2026] (22:41:50) `feat/world-gadget-vehicle-enter-lifetime` (WLD-424): official
  `onPlayerEnterVehicle` keeps the rider's last valid place and `onPlayerExitVehicle` puts it
  back, as "Player vehicles" above says, so the "not built" note there is gone. Tests seen failing
  on a `todo!()` stub: world-gadget
  `getting_off_restores_the_last_valid_place_the_rider_boarded_with`,
  `getting_off_leaves_a_last_valid_place_another_scene_holds`. In-game check under WLD-424, not
  run.
- [12-02-2026] (22:41:50) `life_by_owner_type`, left "not built" in the 11-26 WLD-263 entry, is
  built as official 3.4 has it: a client gadget's life follows the create's
  `is_true_life_time_by_owner` (7.2 1817, which the 7.2 client sets for a `V2` or `V3` type), and
  a server `CreateGadget` or `CreateMovingPlatform` dies with its owner when its config sets
  `lifeByOwnerIsAlive` or `lifeByOwnerV2` (`SubCreature::alive_by_owner`). Official 3.4 never
  reads the type itself, so the 7.2 field 126 stays unread and needs no client recovery. Docs
  only; no code changed.
- [12-03-2026] (06:40:09) Env animal drop hint (WLD-284, WLD-285): a catch, gadget or monster env
  animal, sends the catcher one `DropHintNotify` of its items at the animal before it dies, as
  official `notifyDropHint` in both env animal comps. `EnvAnimalEvent` (`EnvAnimalCaught`) and the
  output count were already built; the "Not built" line is reworded. Tests
  `a_caught_butterfly_hints_its_items_to_the_catcher_at_its_position` and
  `a_caught_env_animal_hints_its_items_to_the_catcher_at_its_position`, seen failing first.
  In-game checks under WLD-284 and WLD-285, not run.
- [12-03-2026] (06:40:09) Trifle pickup event (WLD-253, FEA-346): every pickup, fake trifles
  included, emits `TriflePicked` (official `TrifleEvent`), and the game seam counts its item as a
  gacha activity gather target (official `GachaActivity::onTrifleEvent`, its only observer). Test
  `picking_up_a_trifle_or_a_fake_one_tells_the_picker_its_item`, seen failing first. In-game check
  under FEA-346, not run (blocked as that feature's other target check).
- [12-03-2026] (07:08:31) `fix/world-gadget-zero-landing-ride` (WLD-294, WLD-400): the ride check
  runs on a `FALL_ON_GROUND` at x and z below `f32::EPSILON` too, at the avatar's kept x and z
  (039's `landing_pos`), as official `checkVehicleDistance` gets `setMotionInfo`'s rewritten
  position; before, the move was skipped. A carried rider's avatar keeps its x and z on such a
  vehicle landing (039's `carry_rider`). Test
  `a_fight_or_none_move_or_a_landing_at_zero_never_trips_the_ride_distance` is now
  `a_fight_or_none_move_never_trips_the_ride_distance`;
  `a_landing_at_zero_checks_the_ride_distance_at_the_avatar_s_kept_x_and_z` seen failing first.
  In-game check under WLD-400, not run.
- [12-03-2026] (17:10:00) WLD-400 and WLD-421 on `fix/world-combat-client-recovery`, static read
  of the 7.2 client, docs only, neither settled. The 7.2 `MotionState` adds
  `MOTION_VEHICLE_FALL_ON_GROUND` (84) and the other vehicle states (69 to 105) beside 3.4's
  `MOTION_FALL_ON_GROUND` (20), and 039's `landing_pos` only rewrites 20; which of the two a
  vehicle landing sends, and whether its x and z are 0, is not visible statically. The motion
  sync's send (`HEBGFIMGIFF.KNENAAFDALP`, slot 38, an optional position per call) takes its state
  from a field, and no code stores 20, 84 or `MOTION_DESTROY_VEHICLE` (50) into it as a constant,
  so when the client sends a destroy move is not visible either. Both stay on a runtime read.
- [12-03-2026] (12:07:54) On `feat/game-waiting-builds-b`: `chest::set_chest_drop_tag`, a GM's
  `drop_tag` (and level) on a common chest in place of its drop, for 034's `group droptag`
  (WLD-224). Tests `a_gm_drop_tag_replaces_the_chest_drop_and_a_level_below_its_rows_fails` and
  `a_gm_drop_tag_leaves_a_boss_chest_alone` seen failing on `todo!()` stubs first. In-game check
  under WLD-224, not run.
- [12-03-2026] (12:16:53) WLD-400 and WLD-294 on `fix/world-heal-tag-vehicle-landing`: 039's
  `landing_pos` now takes 7.2's `MOTION_VEHICLE_FALL_ON_GROUND` (84) as a landing too, so the ride
  check runs on either state at the avatar's kept x and z. Test
  `a_7_2_vehicle_landing_at_zero_checks_the_ride_distance_at_the_kept_x_and_z`, seen failing
  first. The x and z question stays on WLD-400's in-game check, not run.
- [12-04-2026] On `fix/game-quest-teleport-and-galleries` (D-19): official `Gadget::toClient` sets
  `SceneGadgetInfo.draft_id` from the script entry's `draft_id`; we never read it, so the 7.2
  Windblume record board (795001 of 133003795, `draft_id` 1001) played its cutscene and sent no
  `DraftOwnerStartInviteReq`. The Lua reader keeps `draft_id`, the spawn puts it on a
  `DraftBoard` component and the gadget info sends it. Test
  `a_draft_board_appears_with_its_scripts_draft_id`, seen failing first. The board start is an
  unticked in-game check under FEA-218; whether the console-started gallery's missing HUD also
  clears once the draft runs is part of that rerun.
- [12-04-2026] On `fix/game-quest-teleport-and-galleries`: `cast_by_gm` is official
  `FishPoolComp::castRodByGm` behind the console's `fishing cast` (034, ACC-323): the angler at a
  pool in state none or ended with the bait held gets the named fish of the pool, else its first in
  entity id order, as chosen, its cast point the pool's position, and `FishChosenNotify`. Official
  refreshes an empty pool's stock first; that refresh is left out, and a pool with no fish answers
  `FISH_GONE_AWAY`, as a named fish not of the pool does.
- [12-04-2026] On `fix/game-fishing-cast-mid-rod` (A-33): the 7.2 client ignores
  `FishChosenNotify` while no bobber is out, so `cast_by_gm` also takes an angler in state cast:
  the fish is chosen at once at the bobber's cast point, skipping the server's wait, and the bait
  is the GM's. Choose, bite and QTE stay `FISH_STATE_ERROR`; none and ended keep official's
  choice at the pool. Official refuses the cast state, which leaves the 7.2 client no window. Tests
  `a_gm_cast_while_the_rod_is_cast_chooses_at_once_at_the_bobber` (seen failing on the old
  refusal first) and `a_gm_cast_refuses_a_chosen_fish_or_a_battle_and_keeps_the_bait_checks`.
  In-game check under ACC-323 reworded to cast first, not run.
- [12-04-2026] On `fix/world-gadget-gm-cast-nits`, reviewing `cast_by_gm` against official
  `castRodByGm`: the GM's bait replacing a cast's bait and the first fish in entity id order both
  match official, so they stay. Official's GM path hands the fish no authority; ours forces it to
  the angler as official `anglerFilterFish` does for a cast's choice. It is kept: alone the angler
  already holds the fish, and in co-op the angler's client runs it, as after a real cast.
- [12-04-2026] On `fix/world-boss-pending-chest`: `BossDeaths` is saved, reversing the 11-24
  agent pick. Official `Group::toBin` and `fromBin` keep `boss_die_info_map` and `cleanBin`
  clears it; ours rides in `GroupGadgetsCompBin` field 2 (`BossDeathPartBin`, official
  `BossDieInfoBin`) and `GroupLoadHooks::cleaned` drops it. Test
  `a_boss_death_waiting_for_its_chest_survives_a_group_reload`, seen failing first. In-game check
  under WLD-239, not run.
- [12-05-2026] On `fix/world-boss-pending-chest`: a suite refresh now runs
  `GroupLoadHooks::cleaned`, as official `cleanSuite` ends in `cleanBin`, so it drops the pending
  boss deaths with the saved parts; the per-member `forget_on_refresh` it replaces missed a group
  whose dead boss was its only member. Tests `a_suite_refresh_drops_the_waiting_boss_death` (seen
  failing first), `a_load_that_cleans_the_saved_suite_drops_the_waiting_boss_death`,
  `a_boss_death_a_chest_took_is_not_saved_for_a_second_chest` and
  `a_boss_death_restored_into_a_restarted_scene_clock_still_counts_as_fresh`.
- [12-06-2026] (08:15:00) On `docs/client-recovery-12-06-4`, WLD-400: the landing's x and z no
  longer gate its check. 039's `landing_pos` takes 20 and 84 alike and keeps the rider's x and z
  on a landing at 0, and a landing with a position is applied as sent, so the seated rider stays
  on the boat whichever the 7.2 client sends. The check now records the state and the x and z
  from the gate trace instead of waiting on a runtime read.
- [12-23-2026] (18:58:00) On `fix/world-exploration`, WLD-441: 1,597 `Server/ChestDropFix` rows named
  a drop whose `sourceType` the chest's limit type doesn't match, so the output control refused the
  roll and the chest answered -1. The rule is official's (`getGadgetItemLimitType`, then the drop
  count check): a chest without a drop tag rolls under 14 or 22, a tagged one under its tag row's
  type. The client's enum names the types those rows carry: 15 `GAMEPLAY_NICHE` (shrines), 17
  `ONEOFF_PLUNDER_DROP`, 19 `BIG_WORLD_CHEST` and 24 `DAILY_PLUNDER_DROP` (search points). The rows
  now name tags in the pack, and `ItemLimitType::admits` is the one rule the check and the pack test
  share. A refused roll no longer blames the row's counts.
- [12-23-2026] (18:58:00) A controller's `OnClientExecuteReq` sees the uid whose client sent the
  ability action or the request in `context.uid`, 0 before. Official 3.4 passes none, but a
  controller of a newer gadget can need it, as the snowball launcher's does for `CreateVehicle`.
- [12-23-2026] (20:04:00) Deshret obelisks on `fix/profile-map-friends` (WLD-446), as official
  `DeshretObeliskComp` and `PlayerSceneComp`. The chests of an argument row are the gadgets of its
  `groupIdList` whose id is in its `gadgetIdList`, inferred: the loader that builds official's list
  is not in the sources, and every row of the 7.3 pack matches one-off chests that way.
  `WorldChestOpenNotify` goes out for every opened chest, before its state change; the 7.3 client
  takes the chest's mark away on it. Not sent: the chest's `map_layer_id`, which base lacks. In-game
  check not run.
- [12-24-2026] (04:45:00) Refresh cycles on `feat/server-ability-actions` (CMB-183). The 7.3 client's
  `RefreshCycleDropSubfield` has an empty body; it keeps a list of uses that
  `RefreshCycleDataNotify` clears and refills, and lets an animal give while the cooldown is over and
  the count is under the limit. The server counts the uses per player in `loot/cycle.rs` and refuses
  by the same two rules. The cycles refresh by policy 990110, a `REFRESH_DAY_FOUR_INTERVAL` of 1,
  read as daily at 4:00 by its name. In-game checks not run.
- [12-26-2026] (17:40:00) On `feat/server-0114` (WLD-211, WLD-317): a `KillIfAlive` of a gadget without
  HP is a death: the dead state to its viewers, `GadgetDied`, `ANY_GADGET_DIE`, `VISION_DIE` and the
  records that keep it away (053, same date). Tests seen failing first. In-game checks not run.
- [12-26-2026] (22:40:00) Off-field summons (WLD-262, WLD-263): a change of character no longer sends
  `EvtLocalGadgetOwnerLeaveSceneNotify`, seen in the game to end the character's summons on every
  switch; with the client's handler for it blocked they stayed. A switched-out owner is found for the
  gadgets its summons create, else the first of them would send the notify after all. Leaving the team
  from off the field now tells and takes the by-owner gadgets along. Tests seen failing first but for
  the owner's death off the field, which held already. In-game checks not run.
- [01-01-2027] (09:26:00) WLD-453: read param 0 for `AddSnezhnayaEnergy` in `ball_count`.
  Material 2035 gives 100 per ball. Test the generators' 100 and 300 energy requests and
  rounding before changing the calculation. Keep the existing spawn and pickup paths.
- [01-01-2027] (12:30:22) WLD-453: the regression failed before the fix and passed after it.
  The player confirmed in game that approaching a generator restores Kresnik energy.
