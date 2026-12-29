# Human - World Home

"In the host's world task"

"Official transfer"

"Own schema, modelled on official"

"World / player / features"

"World first"

"World dissolves, guests go home"

---

# Agent - World Home

## Scope

Builds `crates/open-shen-world-home`: everything that exists inside a home world (the Serenitea
Pot), which runs in its own world task keyed by its owner (human). A home world is not a co-op
world: as on the official server, a home keeps its visitors when the owner logs out or leaves
(033's "Home visits" rule moves players; this crate only ends edit mode, refreshes the owner card
and saves when the owner leaves), and the world stops only after the no-player time.

- The home root entity and the `HomeData` aggregate it saves (015's home blob), including the
  trust rank (home level and exp), as the official `HomeBasicComp`.
- Home scenes: the current module's exterior scene and its chosen interior room, scene jumps,
  module changes, home time.
- The official home component list mapped to this crate's components or to 075.
- Furniture arrangement: the stored arrangement, validation of client updates, comfort,
  persistence, and the server-side entities it implies (companions, animals, the teapot spirit).
- Home block groups and home gathering: plant fields and fish ponds.
- Visitors: admission checks, roles and permissions, kicking.
- The limited shop (the weekend merchant), as the official `HomeLimitedShopComp`: goods roll,
  per-home bought counts, the merchant's spot per module, and the shop requests.
- Home galleries (racing, balloon, seek furniture, stake) and their group records.

Left to other plans: the transfer into and out of a home, visit requests, the friend enter
option and node's home online map (033_GAME_COOP_TRANSFER, 028); everything the owner owns as a
player (075_FEATURE_HOME): furniture items and their counts, formulas and suites unlocked, realm
currency and companionship exp production, the trust rank's level rewards and the player-side
copy of the level, the furniture making exp (075 decides when it is earned), furniture making,
the owner's copy of the limited shop info (075 also writes down the shop's window, open and buy
rules, which this crate runs), blueprints, companion talk and reward events, module unlocks, bgm
unlocks; the home blob row and save transport (015, 029, 031).

## Depends on

- 020_ECS_CORE: `Plugin`, `Registrar`, `PlayerPhase`, `HandlerCtx`, `Event`, `emit`, `Outbox`,
  `Recipient`, `Timers`, `schedule`, `PausableClock`, `WallClock`, `WorldKind::Home`,
  `WorldOwner { uid, kind }` (identifies a home world), `GameData`, `PlayerIndex`, `PlayerUid`.
- 021_ECS_PERSIST_MOVE: `PersistEntry`, `PersistScope::Home`, `restore_into`, `snapshot`,
  `needs_save`, `SaveCx`, `LoadCx`, `changed_on_root`. 015: `HomeData`, `encode_home`,
  `decode_home`, `HOME_FORMAT`.
- 051_WORLD_PLAY: `GalleryKindDef`, `register_gallery_kind`, `Gallery`, `GalleryResult`,
  `gallery::start`.
- 003_TYPES: `Uid`, `SceneId`, `ItemId`, `AvatarId`, `MonsterId`, `GadgetId`, `NpcId`,
  `GroupId`, `Vec3`, `UnixMillis`, `Retcode`.
- 039_WORLD_SCENE_CORE: `get_or_spawn_scene(&mut World, SceneId) -> Result<Entity, SceneError>`,
  `despawn_scene`, `despawn_entities`, `players_in_scene`, events `EnteredScene`, `LeftScene`.
- 041_WORLD_SCENE_ENTER: `begin_transfer` with `TransferDest::{Pos, Born}`.
- 046_WORLD_GROUP: `register_dynamic_group(world, owner, scene_id, group, None)`,
  `unregister_dynamic_group(world, owner, scene_id, group)`.
- 048 and 049 world-gadget: `spawn_gadget`, `spawn_monster`, `spawn_npc` (each `->
  Result<Entity, SpawnError>`), event `Gathered { uid, gadget: Entity, gadget_id, group_id,
  config_id, item }`.
- 075_FEATURE_HOME, through seam routes: the `AddHomeExp { owner, exp, reason }` intent (075's exp
  source), events `HomeCreated { uid, module }`, `FriendEnterHomeOptionChanged { owner, option }`,
  `HomeUnlocksChanged { uid, modules, suites, bgms }`; the limited shop's window, open and buy
  rules (075 "Limited shop", from the 3.4 code), which `shop.rs` implements.
- 033_GAME_COOP_TRANSFER: the transfer out of a home, `JoinHomeWorldFailNotify` on a failed one, the
  home world's no-player stop, and the uids its `AllowedGuests` holds for this home (passed to
  `admission`).

## Design

### Module layout

```
crates/open-shen-world-home/src/
  lib.rs           PLUGIN, init_world (home worlds only), re-exports
  root.rs          HomeRoot, HomeOwnerCard, HomeLevel, HomeClock, add_home_exp(), restore_home(),
                   new_home()
  module.rs        HomeModules, ModuleState, change_module(), live scenes
  scenes.rs        spawning the exterior and room scenes, jump, home transfer points
  arrangement.rs   SceneArrangement and its parts, from_client(), to_client()
  bgm.rs           check_bgm(), change_bgm(): the realm music
  validate.rs      validate(), ArrangementFacts, ArrangementError (pure)
  defaults.rs      default_grant(): the default furniture an entered scene gives its owner (pure)
  comfort.rs       comfort per block and module (pure)
  spawn.rs         entities implied by an arrangement: companions, animals, djinn, server gadgets
  groups.rs        home block groups from arrangement and scene scripts
  plant.rs         HomeFields, sow, weed, status by time
  crops.rs         HomeCrops: the crop gadgets of the live scenes, the growth timer, harvest
  fish.rs          HomeFish, ponds and scene point fish
  frames.rs        HomePictureFrames, HomeCustomFurniture
  custom_tree.rs   check_tree(): a custom gadget's part tree against its slots (pure)
  visitors.rs      HomeRole, HomeAction, allowed(), admission(), kick()
  shop.rs          HomeLimitedShop, DjinnSpot, HomeShopPools, refresh, the three limited shop
                   crossings
  edit.rs          edit mode state machine
  summon.rs        HomeSummons: the companion summon events running in the realm
  records.rs       HomeGroupRecords, the stake play and the record board answers
  galleries.rs     the home gallery kinds
  persist.rs       the PersistEntry of every home tag
  handlers.rs      world-only home packets
  events.rs        HomeArrangementChanged, HomeComfortChanged, HomeVisitorEntered, ...
  error.rs         HomeError
```

### The home world

A home world is a 020 `World` with `WorldOwner { uid: owner, kind: WorldKind::Home }`. The
plugin's `init_world` returns at once for `WorldKind::Big`; for `Home` it spawns the root:

```rust
#[derive(Component)]
pub struct HomeRoot { pub owner: Uid }

#[derive(Component, Clone, Debug, Default)]
pub struct HomeOwnerCard { pub nickname: String, pub enter_option: u32 }

/// The trust rank, as the official `HomeBasicComp` level and exp.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HomeLevel { pub level: u32, pub exp: u64 }   // a new home starts at level 1, exp 0

/// Adds exp and levels up through `HomeworldLevelExcelConfigData.exp` (exp needed per level,
/// capped at the last row); emits `HomeLevelChanged` when level or exp changed. A level change
/// unlocks blocks, emits `HomeComfortChanged` for each module whose comfort moved (official
/// `onHomeLevelChange`) and respawns the live scenes (the level row's `djinnGadgetId`).
pub fn add_home_exp(world: &mut World, exp: u64, reason: HomeExpReason) -> LevelChange;
pub fn level_up(levels: &[HomeworldLevelRow], level: HomeLevel, exp: u64) -> HomeLevel;  // pure
/// Official `HomeBasicComp::setLevelByGm`: a level with a row, exp kept, then as a level up.
pub fn set_level_by_gm(world: &mut World, level: u32) -> Option<LevelChange>;

/// 075's unlocked modules, suites and bgms, cached for checks.
#[derive(Component, Default)]
pub struct HomeUnlocks { pub modules: BTreeSet<u32>, pub suites: BTreeSet<u32>,
                         pub bgms: BTreeSet<u32> }

#[derive(Component)]
pub struct HomeClock { pub clock: PausableClock, pub total_home_time_s: u32 }

/// Loads the home aggregate into this world; an empty envelope is a first visit.
pub fn restore_home(world: &mut World, registry: &PersistRegistry, envelope: &SaveEnvelope)
    -> Result<Entity, PersistError>;
```

`restore_home` is 021's `restore_into(root, PersistScope::Home, envelope)`. Who fetches the blob
and when (the first entrant's transfer, owner or visitor) is 033's; saving uses 021's
`needs_save` and `snapshot` on the root, on 031's home cadence and when the world task stops. The
world keeps running while visitors are in it and the owner is elsewhere in the game or
offline. When the owner leaves the home world, by logout or transfer, this crate does what the
official `Home::onOwnerPlayerLeave` does: it ends edit mode if it is on (`HomeChangeEditModeReq
(false)`'s path), refreshes `HomeOwnerCard.nickname` and emits `HomeOwnerLeft`, on which the game
saves the home if it is dirty (033's `home_save::owner_left`); visitors are not sent home
(official `HomeWorld::playerLeave` only calls `Home::onOwnerPlayerLeave`, which kicks nobody). An
empty home world stops only after it has had no player for the no-player time (033: the
official `home_no_player_destroy_time`, never on the owner's logout); this crate only saves.

### Official home components, mapped

| Official comp | Owner | Here | Tag |
|---|---|---|---|
| `HomeBasicComp` (level, exp, name, home time) | 052 | `HomeLevel`, `HomeClock`, `HomeOwnerCard` | `world-home/basic` |
| `HomeSceneComp` (modules, scenes, arrangements) | 052 | `HomeModules` | `world-home/scene` |
| `HomeOfflineMsgComp` | 036 offline msg, 033 applies | none | none |
| `HomeFurnitureMakeComp` | 075 | `HomeMakeCopy` (075's, on the root) | `feature-home/make-copy` |
| `HomeLimitedShopComp` | 052 | `HomeLimitedShop` | `world-home/limited-shop` |
| `HomePlantComp` | 052 | `HomeFields` | `world-home/plant` |
| `HomeFishFarmingComp` | 052 | `HomeFish` | `world-home/fish` |
| `HomeCustomFurnitureComp` | 052 | `HomeCustomFurniture` | `world-home/custom-furniture` |
| `HomePictureFrameComp` | 052 | `HomePictureFrames` | `world-home/picture-frame` |
| `HomeGroupRecordComp` | 052 | `HomeGroupRecords` | `world-home/group-record` |
| `HomeBlueprintComp` | 075 with 036 | export and import of `SceneArrangement` only | none |

Trust rank level and exp live in the home aggregate, as on the official server (`HomeBasicCompBin`).
The exp sources are the official ones, `HomeBasicComp::addExp`'s two callers: a crafted furniture
collected from Tubby for the first time (075's `AddHomeExp`) and GM. Placing a furniture for the
first time adds no exp (no 3.4 caller; the furniture rows carry no exp field). 075 decides the
amount and pushes `AddHomeExp`, which the seam executes with `add_home_exp` in the owner's home
world. When no
home world of that owner is loaded, the exp is logged with `warn!` and dropped, as the official
`FurnitureMake::addHomeExp` does when `findMyHome` finds no home. `HomeLevelChanged { owner, level,
exp }` is routed to the owner's player side, where 075 keeps the copy it reads while the home is not
loaded (the official `HomeBasicCompSnapshotBin`): store caps, level rewards, the friend list's home
level.

Other facts copied from 075 by seam routes (mechanism 6, kept on the root):
`HomeCreated { uid, module }` runs `choose_first_module`; `HomeUnlocksChanged { uid, modules,
suites, bgms }` fills `HomeUnlocks` (module change, suite and bgm checks);
`FriendEnterHomeOptionChanged { owner, option }` sets `HomeOwnerCard.enter_option` (the copy in
the home aggregate, saved in `world-home/basic`).

### Modules and scenes (`module.rs`, `scenes.rs`)

```rust
#[derive(Component, Default)]
pub struct HomeModules {
    pub current: Option<u32>,                      // module id; None until chosen
    pub modules: BTreeMap<u32, ModuleState>,
}
pub struct ModuleState {
    pub module_id: u32,
    pub room_scene: SceneId,                       // the chosen interior
    pub scenes: BTreeMap<SceneId, SceneArrangement>,
}

#[derive(Component)]   // on the root while scenes are live
pub struct LiveScenes { pub exterior: Entity, pub room: Entity }

pub fn choose_first_module(world: &mut World, module_id: u32) -> Result<(), HomeError>;
pub fn change_module(world: &mut World, module_id: u32) -> Result<(), HomeError>;
```

- 7.2 has 8 modules (`HomeworldModuleExcelConfigData`): an exterior `worldSceneId` (2001 to
  2007, plus one more) and `optionalRoomSceneIdVec` interiors (2201 to 2207).
- A module's state is created from `BinOutput/HomeworldDefaultSave/scene<id>_home_config.json`
  for its exterior and default room the first time it is used. The default saves carry no guids
  (official leaves them to the client); this crate numbers them across the module's scenes, so a
  guid names one piece module wide.
- The room is the one the exterior's main house opens (its furniture row's `roomSceneID`, when
  that room has a default save), else the module row's `defaultRoomSceneId`. Official 3.4 takes
  `defaultRoomSceneId` and keeps the room equal to the house's after every save
  (`changeRoomScene`); the 7.2 rows of realms 1 and 2 name 2201 while their default house 3750102
  opens 2202, so the house wins (agent pick; `HomeBasicInfo.cur_room_scene_id` said 2201 and the
  main house door stayed inert). A realm stored with another room moves to the house's room on
  restore (`follow_house`).
- Only the current module's two scenes are live entities; the others are data. The exterior and
  room are spawned on restore when `current` is set; their groups start fresh (`groups.rs`).
  `spawn_live` runs the shop's `check_refresh` first, as official `HomeLimitedShopComp::start`,
  so a home loaded or a module picked inside the shop window has its merchant at once.
- `change_module` (owner only, no visitors, `HOME_HAS_GUEST`): spawn the new module's scenes,
  transfer the owner to the new exterior's born point, and despawn the old live scenes the new
  module does not reuse: at once when nobody is in one, else when its last player leaves it
  (039's `LeftScene`), since the owner still stands in the old exterior until the transfer ends.
  Whether the module is unlocked is 075's fact, read from `HomeUnlocks`.
- `HomeSceneJumpReq { is_enter_room_scene }`: transfer the player between exterior and room.
  Into the room: its scene script born point. Out of it, official `jumpToSceneBornPosition` lands
  at the exterior's born point (the arrangement born pose), some 15 m from the door facing away;
  beyond official and on by default (human, 11-28-2026: "Land at the door", "On by default";
  `[game.home] leave_room_at_main_house`, world-home's `HomeSceneConfig`), at the main house's
  stored pose, the spot the map's main house teleport lands on, or the born point for an exterior
  with no main house. `HomeTransferReq { guid, .. }`: transfer to a
  teleport point by guid in either live scene of the module (official `getTransferScenePoint`
  searches every scene of the module and moves the player to the scene it is found in) or, with
  the post-3.4 `is_transfer_to_main_house` flag, to the main house's stored pose (3.4 has no such
  flag). The point is official's transfer map (`fillTransferPoint`, `scenes::transfer_points`):
  every `TeleportPoint` piece among the unlocked blocks' `deployed`, moved by `groups::absolute`
  (the block centre), then `getFurnitureTransferPoint`: the position plus the 017
  `TransferOffset` position turned by the piece's rotation, the rotation composed with the
  offset's yaw (world-gadget `child_pose`); a piece without an offset row sends to its own moved
  pose. Any other guid answers `FAIL` (official -1). The safe point, as official: the exterior's scene script `born_pos` and
  `born_rot` (`TransferDest::Born` on the module's exterior), from either live scene.
- Every home scene entry after the first of a world, the room jump and the way back included, is
  sent `HomeBasicInfoNotify` again (client recovery, 7.2): the 7.2 client asks for the scene's
  arrangement (`HomeGetArrangementInfoReq` with the current scene and the room) only from its
  `HomeBasicInfoNotify` handler, once per loaded home scene, and draws only the arrangement
  answered for the scene it stands in. Official 3.4 sends the notify on world entry only
  (`HomeWorld::playerEnter`, `Home::notifyAllDataToPlayer`); without the resend a 7.2 room loads
  as an empty starfield and the exterior comes back empty from it.

### Arrangements (`arrangement.rs`)

Stored form mirrors the official bins and the base `HomeSceneArrangementInfo`, without client
comfort:

```rust
pub struct SceneArrangement {
    pub scene_id: SceneId,
    pub blocks: BTreeMap<u32, BlockArrangement>,
    pub born: Option<(Vec3, Vec3)>,       // is_set_born_pos
    pub djinn_pos: Vec3,
    pub main_house: Option<Furniture>,
    pub doors: Vec<Furniture>,
    pub stairs: Vec<Furniture>,
    pub bgm_id: u32,
    pub tmp_version: u32,
}
pub struct BlockArrangement {
    pub block_id: u32,
    pub unlocked: bool,
    pub persistent: Vec<Furniture>,       // fixed pieces; position may change, identity may not
    pub deployed: Vec<Furniture>,
    pub suites: Vec<FurnitureSuite>,
    pub custom_suites: Vec<CustomSuite>,
    pub groups: Vec<FurnitureGroup>,      // virtual furniture lists
    pub npcs: Vec<PlacedNpc>,
    pub animals: Vec<PlacedAnimal>,
    pub fields: Vec<PlacedField>,
    pub weekend_djinn: Vec<(Vec3, Vec3)>, // from the scene home config, server only
}
pub struct Furniture { pub furniture_id: ItemId, pub pos: Vec3, pub rot: Vec3,
                       pub parent: Option<u32>, pub guid: u32, pub version: u32 }
pub struct PlacedNpc { pub avatar_id: AvatarId, pub pos: Vec3, pub rot: Vec3, pub costume_id: u32 }
pub struct PlacedAnimal { pub furniture_id: ItemId, pub pos: Vec3, pub rot: Vec3 }
pub struct PlacedField { pub guid: u32, pub furniture_id: ItemId, pub pos: Vec3, pub rot: Vec3,
                         pub sub_fields: Vec<(Vec3, Vec3)> }

impl SceneArrangement {
    pub fn from_client(info: &HomeSceneArrangementInfo) -> Self;
    pub fn to_client(&self, comfort: &SceneComfort) -> HomeSceneArrangementInfo;
    /// Official `furniture_arrange_count_map`: each door and stair id once, then every
    /// persistent and deployed piece; the main house, animals and fields are deployed pieces.
    pub fn arrange_counts(&self) -> BTreeMap<ItemId, u32>;
}
```

A stored group whose root piece has a group config but not the config's number of virtual pieces
is dropped on load (`persist.rs`, `BlockArrangement::drop_unmatched_groups`), with its root piece,
so the piece is back in the bag and the block saves again. Only saves made before 7.2's virtual
pieces were mapped (009, B-15) hold one; official stores what the client sends and never repairs
on load, and its `checkArrangementData` refuses such a group on every later save, so keeping it
would lock the block. `remove_deployed` renumbers the block's group roots and its suites' and
custom suites' piece indexes; a piece's own `parent` is kept as sent, as official never reads it.

`weekend_djinn` never crosses the wire: official 3.4 never fills `weekend_djinn_info_list` (the
merchant's one spot reaches the client only as `HomeLimitedShopInfo.djinn_pos`), and the 7.2
client spawns a Tubby on every spot it is sent. `from_client` ignores the list and `apply` keeps
the stored block's spots. The limited shop does not read them: it rolls among the scene default
saves' spots, as official `randomDjinnPos` reads the scene config, so a save stored without them
still has a merchant (L18-4).

### Validation (`validate.rs`)

Pure, so it is unit tested against hand-built arrangements and tables. The player-side facts are
passed in by the seam, which runs `HomeUpdateArrangementInfoReq` as a 032 transaction (check
here plus 075's facts, apply here, then 075 reacts to the event).

```rust
pub struct ArrangementFacts {
    pub owned_furniture: BTreeMap<ItemId, u32>,   // 075: owned furniture items
    pub owned_avatars: BTreeSet<AvatarId>,        // player-core roster
    pub unlocked_suites: BTreeSet<u32>,           // 075
    pub unlocked_bgms: BTreeSet<u32>,             // 075: by item; default rows from the table
    pub home_level: u32,                          // HomeLevel, for block and npc limits
    pub home_avatar_open: bool,                   // 054: OPEN_STATE_HOME_AVATAR (1503)
    pub entered_scenes: BTreeMap<SceneId, BTreeSet<u32>>, // 075: granted blocks per entered scene
}

pub fn validate(
    tables: &HomeTables,
    scenes: &SceneTables,                         // the main house room's scene type
    module: &ModuleState,
    current: &SceneArrangement,
    proposed: &SceneArrangement,
    facts: &ArrangementFacts,
) -> Result<(), ArrangementError>;
```

Checks, in this order, the first failure wins (retcodes are the base names):

1. `scene_id` is the module's exterior or its current room: `HOME_CLIENT_PARAM_INVALID`.
2. The block set equals the current block set; a block the current arrangement has locked holds
   no deployed furniture, npcs, animals or fields: `HOME_BLOCK_FURNITURE_LIMIT`. The 7.2 client
   saves only the blocks it lists (one edited block of scene 2001's four), so before the check the
   seam fills the blocks a save leaves out from the current arrangement, unchanged
   (`SceneArrangement::keep_unsent_blocks`; orchestrator decision of 11-23). Every sent block
   still goes through every check, and a block id the scene lacks still fails this one.
3. Persistent furniture per block (official `HomeBlockData::checkValid` against `ConfigHomeBlock`,
   a block of the server's `scene<N>_home_config.json`, the file the client ships as the scene's
   `HomeworldDefaultSave`): for each block of the scene's default save that the update holds, the
   same count, and per index a piece whose furniture row has the same surface type as the default
   piece's (a piece with no row fails): `HOME_PERSISTENT_CHECK_FAIL`; a scene with no default save
   fails it too. It compares with the default save, not the current arrangement. Then, in every scene
   (official `HomeSceneArrangementData::checkValid`), the door count equals the scene's default
   save door list, every door's surface type is `Door` and every stair's `Stair`:
   `HOME_PERSISTENT_CHECK_FAIL`. Official compares no stair count.
4. Exterior: a main house is present (`HOME_SAVE_NO_MAIN_HOUSE`), and its furniture row's
   `roomSceneID` is a `SCENE_HOME_ROOM` scene (`FAIL`, official -1). Room: no main house (`FAIL`,
   official -1).
5. Block by block, in official `checkArrangementData` order (the update's check; official
   `checkArrangementDataNoPlayer` serves only blueprints), so a fault in an earlier block wins
   over any in a later one:
   1. Each persistent, then each deployed piece: a finite position and rotation (official
      `HomeFurnitureData::isValid`): `POS_ROT_INVALID`; then its guid unique in the scene:
      `HOME_CLIENT_PARAM_INVALID`. Official has no rule for guid 0.
   2. Load cost (official `HomeBlockData::checkLoadCost`): for each furniture id in the block with
      count `n`, `cost + discountCost * (n - 1)` from `HomeWorldFurnitureExcelConfigData`, summed,
      is at most the block's `highLoadLimit` in `HomeWorldAreaComfortExcelConfigData` (by scene and
      area id): `HOME_FURNITURE_COST_LIMIT`. In 7.2 that is the obfuscated `JABJNJJJIGA` (16000
      outside, 6400 in a room); the 7.2 key spelled `highLoadLimit` holds the low limit (10000).
   3. The animals of each furniture id have a `HomeworldAnimalExcelConfigData` row and number its
      persistent and deployed pieces (`HOME_INVALID_ARRANGE_ANIMAL_PARAM`), then each companion's
      `HomeWorldNPCExcelConfigData` `furnitureID` has as many persistent and deployed pieces in
      the block as that companion is placed there (`HOME_INVALID_ARRANGE_NPC_PARAM`).
   4. Each suite's furniture indices name deployed pieces: `HOME_INVALID_ARRANGE_SUITE_PARAM`.
   5. Each field's guid names a persistent or deployed piece of its block or an earlier one with
      the field's furniture id, whose `HomeWorldFarmFieldExcelConfigData` row exists and whose
      `fieldSlotNum` equals the field's sub field count: `HOME_CLIENT_PARAM_INVALID`.
   6. Each group, as official `checkFurnitureGroupValid`: its root index in range of the deployed
      pieces, then the root's furniture id not the root of an earlier group of the block and its
      row's `specialFurnitureType` `GroupFurnitrue` (`HOME_INVALID_ARRANGE_GROUP_PARAM`, all before
      any config lookup, as official). Then, for a root whose `HomeGroupConfig` exists (017,
      `079#home-furniture-group-configs`; none without the overlay): the scene in its
      `sceneGroupMap`, its virtual pieces numbering its `groupUnits`, each with a finite pose
      (`POS_ROT_INVALID`), a unit of the config and inside the cylinder of `radius` about the root
      on the plane and `height` above and below it, each skipped when absent:
      `HOME_INVALID_ARRANGE_GROUP_PARAM`. The cylinder is checked on the client's positions. A root
      with no config (agent: official refuses it, which without the overlay would refuse every
      group piece) has only its virtual pieces' poses checked (`POS_ROT_INVALID`). Official counts
      no virtual piece as owned furniture, and neither does step 7.
   7. Each custom suite's furniture indices name deployed pieces: `HOME_INVALID_ARRANGE_SUITE_PARAM`.
6. Every furniture id, virtual pieces included, is a `HomeWorldFurnitureExcelConfigData` row:
   `HOME_CLIENT_PARAM_INVALID`. Official checks no parent index, and the 7.2 default saves would
   fail a range check.
7. Counts: the main house id appears exactly once among the scene's persistent and deployed
   pieces (`HOME_INVALID_ARRANGE_MAIN_HOUSE_PARAM`); then each furniture id among the persistent
   and deployed pieces of `proposed` and of the module's other live scene, each counted only in
   the blocks `entered_scenes` lists for it (official counts the blocks its `PlayerHomeBlock`
   marks unlocked, and the other scene only once its `PlayerHomeScene` is unlocked),
   id by id as official, first passes `checkArrangeLimit` (the special types `Fish` and
   `CustomNodeFurnitrue`: `HOME_FURNITURE_CANNOT_ARRANGE`; more than a nonzero `arrangeLimit`:
   `HOME_FURNITURE_ARRANGE_LIMIT`), then is at most `owned_furniture`, except the special types
   `NPC`, `FurnitureSuite` and `Paimon`, which official `checkFurnitureItemCount` never counts:
   `HOME_FURNITURE_COUNT_NOT_ENOUGH`. Doors and stairs are not owned items.
8. Npcs: each avatar owned and present in `HomeWorldNPCExcelConfigData`, no avatar twice in the
   module: `HOME_INVALID_ARRANGE_NPC_PARAM`. Companions deployed across the module's scenes, with
   `proposed` replacing `current`, need `home_avatar_open` (`HOME_AVATAR_STATE_NOT_OPEN`) and
   number at most the home level row's `deployNpcCount` (`FAIL`), as the official
   `PlayerHomeHandler::checkArrangementData`, which counts `proposed` and the other live scene.
   In 7.2 that field is the obfuscated `MOJLHFEFMBB`
   (1 to 8), named through its 3.4 name `deploy_npc_count` in 018's map.
9. Suites name unlocked suite ids: `HOME_FURNITURE_SUITE_NOT_UNLOCKED`.
10. The saved `bgm_id` passes `bgm::check_bgm` against `proposed` (official `checkHomeBgmUsable`
   last in `checkArrangementData`): `HOME_BGM_FURNITURE_NOT_FOUND`, `HOME_BGM_ID_NOT_FOUND`,
   `HOME_BGM_NOT_UNLOCKED`.

Official checks no position against block bounds: `ConfigHomeBlock` holds a block's default
pieces, not its extent (step 3), so positions are accepted as the client sends them.

The client's `comfort_value` fields are ignored; comfort is recomputed (`comfort.rs`).

### Default furniture (`defaults.rs`)

Official `PlayerHomeComp::onEnterSelfHomeScene`, `addHomeBlockDefaultFurniture` and
`HomeSceneComp::onHomeLevelChange`: the owner owns, as furniture items, every piece a home scene
starts with. 075 keeps, per module and scene, the scenes the owner entered and the blocks whose
pieces were granted (official `PlayerHomeModule`, `PlayerHomeScene`, `PlayerHomeBlock`); the
count check (step 7) reads them through `ArrangementFacts::entered_scenes`.

```rust
pub struct DefaultGrant {
    pub items: BTreeMap<ItemId, u32>,   // one item per piece
    pub blocks: BTreeSet<u32>,          // blocks granted now
}

/// `granted` is `None` for a scene the owner never entered.
pub fn default_grant(scene: &SceneArrangement, granted: Option<&BTreeSet<u32>>) -> DefaultGrant;
```

- Every unlocked block of `scene` not in `granted` gives one item per persistent and deployed
  piece of its current arrangement (the main house is a deployed piece) and is granted.
- A scene never entered also gives one item per door and stair.
- The seam calls it on each owner entry into a scene of the owner's home, and for each entered
  scene of every module on `HomeLevelChanged` (the blocks a new trust rank unlocks), grants the
  items with `ACTION_REASON_HOME_DEFAULT_FURNITURE` and records the scene and blocks in 075.
- Official also unlocks the block's suites; no 7.2 default save holds a suite and a block is
  granted before the owner can save into it, so no suite is unlocked here.
- Agent pick: an owner whose realm was entered before this rule existed has no record, so the
  next entry grants the current arrangement's pieces once.

Apply (`arrangement::apply(world, proposed)`): replace the stored arrangement, keeping the
client's `tmp_version` as official `fromClient` does. When the exterior's main house furniture id
changed, change the room as official `changeRoomScene`: the old room's arrangement, fields and
frames go, the house's `roomSceneID` becomes the room from its default save, and the live room
scene is swapped (the old one despawned once empty). Then run the shop's `check_refresh` (a
removed merchant spot rolls again), respawn implied entities (`spawn.rs`) and groups (`groups.rs`) of that
scene if live, move plant fields by guid (crops keep their timers), drop fields whose guid
vanished (their crops are lost, as officially), size a new field's sub fields from its
`fieldSlotNum`, then emit `HomeArrangementChanged` (`furniture_counts` from the exterior's and
the current room's `arrange_counts`) and, when it changed, `HomeComfortChanged`. A new main house
also emits `HomeArrangementChanged` for the old room, with no suites, and for the new room, so
075's snapshot keeps no suite of a room that is gone.

### Comfort (`comfort.rs`)

The official 3.4 rule (`HomeBlockData::onDataChanged`, `HomeSceneArrangementData::onDataChanged`,
`HomeModuleData::getComfortValue`):

- Block: the `comfort` of every persistent and deployed furniture of the block, summed, capped at
  the block's `maxComfort` (`HomeWorldAreaComfortExcelConfigData`, by scene and area id).
- Scene: each distinct door furniture id once, each distinct stair furniture id once, plus the
  capped comfort of every unlocked block.
- Module: the exterior scene plus the current room scene, capped at the home level row's
  `comfortPointLimit` (`HomeworldLevelExcelConfigData`).

Per module, the exterior's blocks and the room are reported separately (`HomeModuleComfortInfo`).
The comfort in-game check compares the result with the client's display; if the client disagrees,
the plain sum of every piece is the fallback. Pure, tested.

### Implied entities (`spawn.rs`)

For a live scene, from its arrangement:

- Companions: each `PlacedNpc` spawns an NPC with the `npcID` of its `HomeWorldNPCExcelConfigData`
  row at its position (048 `spawn_npc`); talk and reward events on them are 075's.
- Animals: each `PlacedAnimal` spawns the `monsterID` of its `HomeworldAnimalExcelConfigData`
  row as a non-hostile monster (049).
- The teapot spirit: gadget `djinnGadgetId` of the owner's home level row at `djinn_pos`.
- Server gadgets: each deployed piece of special type `ServerGadget` spawns the `serverGadgetId`
  of its `HomeWorldServerGadgetExcelConfigData` row at the piece's pose, after the animals and the
  crops, as official `refreshArrangement` runs `refreshAllServerGadget` (`fillServerGadgetInfo`
  keeps one per piece). A piece without a row, or a row of gadget 0, spawns nothing. 7.2 scrambles
  the table's keys; they read by value shape against 3.4's `furnitureId` and `serverGadgetId`
  (HOM-109).
- No limited shop merchant: official 3.4 spawns no entity for it, and the 7.2 client builds the
  merchant itself from `HomeLimitedShopInfo`'s pose while its server time is from
  `next_guest_open_time` to `next_close_time` (`shop.rs`, L18-4, L19-11).

Spawned entities carry `HomeSpawned { scene_id, source: SpawnSource }`; a respawn despawns every
`HomeSpawned` of the scene first, then spawns again (agent: arrangements change rarely and
diffing is not worth the code).

### Home block groups (`groups.rs`)

As official 3.4 (`SceneHomeBlockGroupComp`, `HomeSceneArrangementData::updateSceneGroups`,
`HomeSceneComp::updateHomeGroupData`, `SceneBlockGroupComp::overrideGroupParam`), a home scene
loads none of its block scripts' groups around its players: it loads the groups its arrangement's
group pieces name, each with its members posed by the placed pieces. The layout's own groups,
numbered above 10 in their scene, 046 loads by itself ("Home scene groups").

```rust
/// The groups `arrangement` loads, each with its member poses (046's `GroupOverride`).
pub fn home_groups(
    configs: &HashMap<ItemId, HomeGroupConfig>,
    centers: Option<&BTreeMap<u32, HomeBlockCenter>>,
    arrangement: &SceneArrangement,
) -> BTreeMap<GroupId, GroupOverride>;
/// Hands the current module's set for `scene_id` to 046's `reload_home_groups`.
pub fn reload(world: &mut World, scene_id: SceneId);
```

- Blocks in id order, each block's `groups` in order. The root is `deployed[group_furniture_index]`
  (out of range: skipped), its `HomeGroupConfig` (017 `furniture_groups`; none: skipped), the
  config's group for this scene (`scene_groups`; none: skipped).
- The group's `center` is the root's pose; each virtual piece whose furniture id the config's
  `units` names poses that member config id (a piece it does not name is skipped). A later root
  naming the same group replaces the earlier one, as official's map assignment.
- Poses are official `HomeFurnitureData::updateAbsolutePosition`: `centerPos` plus the stored
  position turned by `centerRot` (Unity Euler order), the rotation kept, with the block's
  `ConfigHomeBlockAutoGen` (017 `block_centers`; none: the stored pose). The 7.2 exteriors'
  centres are all zero and no room scene names a group, so no group pose moves today.
- `reload` runs from `spawn::respawn`: scene start, module change, leaving edit mode, and an
  applied arrangement. Official reloads on the first two and on leaving edit mode only; an apply
  inside edit mode only refreshes the poses for the next reload (agent pick: kept with the rest
  of `respawn`).
- 046 does the loading (`reload_home_groups`): the set becomes the scene's wanted groups, every
  loaded group of the scene unloads, and each wanted group loads from a copy of its script with
  official `overrideGroupParam` applied: a listed member takes its pose, and with a nonzero
  centre every other monster, NPC, gadget and region moves by `center - entry.pos`, keeping its
  rotation. Then official `pos_follow_config_id_map`: each follower takes its leader's override
  position (its own rotation kept): a listed leader's listed position even outside the script,
  else with a nonzero centre a script leader's moved one, else nothing. The Lua key that fills
  the map is not in the 3.4 sources and the 7.2 client carries no follow field, so it is server
  data
  ([079 "Home group follow members"](079_SERVER_DATA.md#home-group-follow-members)); built on
  the candidate key, `follow_entity` on a monster, gadget or region (046's
  `GroupScript::pos_follow`), which the pack's home group scripts carry (racing group
  420010001: worktop 1004 on gadget 1001, region 1005 on gadget 1002).
- `HomeGetGroupRecordRsp.record_type` is the `groupRecordType` of the furniture whose config
  names the group in any scene (official `getRecordTypeByGroupId`), 0 for none.

Group state is not saved, as official (human): the home scenes' `saveGroupToBin` is a no-op, so
the `SceneBin` inside `HomeSceneBin` never carries group state, and a home group starts fresh each
time its scene loads. Nothing goes into the owner's block blobs either.

### Music (`bgm.rs`)

Official 3.4 `PlayerHomeHandler::onHomeChangeBgmReq` and `checkHomeBgmUsable`.

```rust
/// Official `checkHomeBgmUsable`; `module` says whether `scene` is the exterior or the room.
pub fn check_bgm(
    tables: &HomeTables,
    unlocked: &BTreeSet<u32>,
    module: &ModuleState,
    scene: &SceneArrangement,
    bgm_id: u32,
) -> Result<(), Retcode>;
/// Official `onHomeChangeBgmReq`: the owner's scene takes the music, told to its players.
pub fn change_bgm(world: &mut World, uid: Uid, bgm_id: u32) -> Result<(), Retcode>;
```

- `change_bgm`, in official order: not in a home world `HOME_PLAYER_NOT_IN_HOME_WORLD`; not the
  owner `HOME_PLAYER_NOT_IN_SELF_HOME_WORLD`; edit mode (entering or editing)
  `HOME_IN_EDIT_MODE`; no current scene `CUR_SCENE_IS_NULL`; no current module `HOME_UNKOWN`;
  the player's scene not a scene of the module `HOME_PLAYER_NOT_IN_HOME_WORLD`; then
  `check_bgm`. On success the scene's `bgm_id` is stored (saved with the module, sent in
  `HomeSceneArrangementInfo.bgm_id` on every arrangement answer) and `HomeChangeBgmNotify` goes
  to the players of that scene (official `Scene::notifyAllPlayer`, not the whole home).
- `check_bgm`: `bgm_id` 0 passes; else the scene's `arrange_counts` must hold a piece of special
  type `ChangeBgmFurniture` (official `has_change_bgm_furniture`,
  `HOME_BGM_FURNITURE_NOT_FOUND`), the bgm must have a `HomeWorldBgmExcelConfigData` row
  (`HOME_BGM_ID_NOT_FOUND`) and be `isDefaultUnlock` or in `HomeUnlocks::bgms`
  (`HOME_BGM_NOT_UNLOCKED`, official `isHomeBgmUnlocked`); last, a scene that is the module's
  exterior needs the row's `is_world_scene_usable` and the module's room its
  `is_room_scene_usable` (`HOME_BGM_NOT_SUPPORT_BY_CUR_SCENE`, 9795).
- The two flags (client recovery, 7.2 static): 017 reads `HLMIJBGKOCO` as `is_room_scene_usable`
  and `NKMBDGCHEMA` as `is_world_scene_usable`. The 7.2 home module's music list builder
  (0x151B8F230) keeps a row by its byte at +0x49 (`HLMIJBGKOCO` in the row class's field list)
  when the module's room check (0x151B8AB00) holds, else by its byte at +0x39 (`NKMBDGCHEMA`);
  that check is the current level's `SceneScriptData.stageType` (+0x70) equal to 4,
  `HomeworldInternal` (3 is `HomeworldExternal`). Both are true on all 232 7.2 rows, as both
  columns are on every 3.4 row, so the check refuses nothing with today's pack.
- The same check runs on a saved arrangement's `bgm_id` (validation step 10), with the owner's
  item unlocks in `ArrangementFacts::unlocked_bgms` from the seam.
- `HomeBasicInfo` has no music field in 3.4 or 7.2; the music on entry is the arrangement's.

### Mark points (`marks.rs`)

Official 3.4 `HomeSceneComp::fillHomeMarkPointNotify` and `sendHomeMarkPointNotify`: the realm
map's companions, fields, suites, teleport points, main house, Paimon pieces, teapot spirit and
safe point.

```rust
/// One `HomeMarkPointSceneData` per scene of `module`; `safe_point` answers only exteriors.
pub fn mark_points(
    tables: &HomeTables,
    suite_furniture: ItemId,
    module: &ModuleState,
    safe_point: impl Fn(SceneId) -> Option<Vec3>,
) -> HomeMarkPointNotify;
/// The current module's notify to `to`; nothing outside a home or before a first module.
pub fn send_mark_points(world: &mut World, to: Recipient);
/// The current module's notify; none outside a home or before a first module.
pub fn current_mark_points(world: &World) -> Option<HomeMarkPointNotify>;
```

- Each scene of the module in scene id order, `module_id` and `scene_id` set. Its
  `furniture_list`, blocks in id order: each companion (guid 0, the `HomeWorldNPCExcelConfigData`
  furniture of its avatar, 0 without a row; `npc_data` with avatar and costume), each field
  (guid, furniture id), each suite (guid, `CONST_VALUE_HOME_SUITE_FURNITURE_ID`, the suite's
  `pos`; `suite_data` with the suite id). Then the `TeleportPoint` pieces of the unlocked blocks'
  `deployed`, by guid, then the main house, then every block's `Paimon` pieces in block and
  `deployed` order.
- Every entry carries `furniture_type`, the piece's `specialFurnitureType` as the 7.2 client's
  enum numbers it (`NormalFurnitrue` 0 to `LavaFishpond` 19; the 3.4 numbers up to `Fishtank`
  17 are unchanged), 0 for an empty or unknown type or a piece with no row.
- Positions as official: companions, fields, suites and the main house at their stored
  position; deployed pieces moved by `groups::absolute` (the block's centre, official
  `updateAbsolutePosition`); a teleport point at its transfer point (`scenes::transfer_points`,
  the same map `HomeTransferReq` reads).
- `teapot_spirit_pos` is the scene's `djinn_pos` on every scene; `safe_point_pos` only where
  `safe_point` answers, which `send_mark_points` does for a `SCENE_HOME_WORLD` scene with its
  scene script `born_pos` (`SceneLayouts`).
- Sent to the player after `HomeSceneInitFinishReq` (between the fish and custom furniture
  notifies, official `notifyHomeDataAftereSceneInitFinish`) and to the saving player after an
  applied `HomeUpdateArrangementInfoReq` (the seam, official `onHomeUpdateArrangementInfoReq`
  after the comfort notify).
- Outside the home, official `PlayerHomeComp::sendHomeMarkPointNotify` sends the notify kept
  in the owner's snapshot: the seam's leave hook keeps `current_mark_points` (empty before a
  first module) in 075's snapshot and sends it as the owner leaves (official
  `Home::onOwnerPlayerLeave`), and the login burst outside a home sends the kept one before
  `HomeBasicInfoNotify` (official `notifyAllData`). The kept notify reuses this builder, so its
  entry order is the in-home one, not official `toSnapshotBin`'s (agent; the client keys marks
  by scene and furniture).
- A placed companion's costume change (official `HomeAvatar::onAvatarCosumeChangeEvent`, then
  `notifyHomeAvatarCostumeChange`): the seam reads player-core's `CostumeChanged` in a home world
  only, and only for an avatar in 075's `HomeSnapshot::deployed` (official `isAvatarInHome`). In
  the player's own home, `module::change_companion_costume` dresses every placed copy of the
  avatar in the current module (official `HomeModuleData::modifyHomeAvatarCostume`, through
  `ModuleState::wear_costume`), sends `HomeAvatarCostumeChangeNotify` (7.2 25647) to everyone in
  the home, then the mark points to everyone in it (official
  `sendAllPlayerHomeMarkPointNotify`). In another player's home, 075's
  `snapshot::on_companion_costume` dresses the companion in the kept realm map (official
  `modifySnapShotAvatarCostume`) and sends that map to the player. Outside any home world nothing
  happens, as official. A costume changed outside any home reaches the realm through official
  `updateAllHomeAvatarCostumeInfo`: the seam's `dress_companions` takes every avatar placed in
  the current module, the owner's worn costume of each (0 for none; an avatar the owner lacks is
  left out, as official logs and skips it) and hands the map to `module::dress_companions`
  (official `HomeModuleData::modifyHomeAvatarCostume` over a map: every placed copy of a listed
  avatar wears its costume, nothing is sent). It runs on the owner's `HomeSceneInitFinishReq`
  before the companion event data and the mark points (official
  `notifyHomeDataAftereSceneInitFinish`), and through official `updateAvatarsInHome` after an
  applied `HomeUpdateArrangementInfoReq` (before the mark points to the saver) and an accepted
  `HomeChangeModuleReq`. Player-core
  raises `CostumeChanged` for a request naming the worn costume too, where official raises its
  event only on a real change, so that request resends the same costume (agent: harmless, and
  the event is shared with the skill info, which official sends on every success).
- Tests: the builder's order, positions, types and the safe point only on the exterior;
  017's offset parse. In-game: the realm map shows the marks.

### Plants (`plant.rs`, `crops.rs`)

```rust
#[derive(Component, Default)]
pub struct HomeFields(BTreeMap<(u32, SceneId, u32), Field>);   // (module, scene, field guid)
pub struct Field { pub furniture_id: ItemId, pub subs: Vec<SubField> }
pub struct SubField {
    pub seed: Option<ItemId>, pub planted_at: Option<UnixMillis>,
    pub home_gather_id: u32, pub gathers_left: BTreeSet<u32>,   // official bundle_index_set
}
pub enum SubFieldStatus { None, Seed, Sprout, Gather }   // HomePlantFieldStatus
pub fn status(sub: &SubField, row: &HomePlantRow, now: UnixMillis) -> SubFieldStatus;  // pure
pub fn fresh_gathers(gather: &HomeGather, bundles: &Table<GatherBundleRow>) -> BTreeSet<u32>;
pub fn next_change(sub: &SubField, row: &HomePlantRow, now: UnixMillis) -> Option<Duration>;
#[derive(Component, Default)]   // on the root, not saved
pub struct HomeCrops { spots: BTreeMap<Entity, CropSpot>, shown: BTreeMap<SubKey, SubFieldStatus>,
                       timer: Option<TimerId> }
pub fn refresh_crops(world: &mut World, scene_id: SceneId, refresh: Refresh);  // All | Changed
pub(crate) fn on_gathered(world: &mut World, event: &Gathered);
```

- `HomePlantSeedReq` is a 032 transaction: here, the field exists, its type matches the seed's
  field id, the sub fields are empty (`HOME_PLANT_FIELD_NOT_EMPTY`,
  `HOME_PLANT_FIELD_TYPE_ERROR`, `HOME_PLANT_SUB_FIELD_NUM_NOT_ENOUGH`); the seed items are 055's
  cost; apply sets the seed, `planted_at`, picks `home_gather_id` by weight from the row's
  `configHomeGather` with `WorldRng`, fills `gathers_left` (official `HomeSubFieldData::seed`:
  the index of every non-zero `pointType` of the gather's `bundleID` row in
  `GatherBundleExcelConfigData`, else `{0}`, also `{0}` when the bundle row is missing), then
  refreshes the scene's crops and the timer.
- Status by time: `Seed` until `sproutTime`, `Sprout` until `time`, then `Gather`; a home
  restored after downtime computes status from `planted_at`, so growth continues while the home
  is unloaded.
- Crop gadgets, official `SceneHomeComp::createHomePlantGadget`: none for `Seed`; the row's
  `sproutGadgetID` for `Sprout`; for `Gather`, without a bundle the gather gadget of the
  `home_gather_id` row of `GatherExcelConfigData` (keyed by `pointType`, `isForbidGuest` set on
  every home row), with a bundle the bundle's `baseGadgetId` plus, for each index still in
  `gathers_left`, the gather gadget of that point's `pointType` at the sub field pose turned by
  the point's offset and rotation (official `createHomeGatherBundle`: `rotateVector3` of the
  offset by the sub field's rotation, the two rotations composed). Every gadget stands at the
  placed field's `sub_fields[index]` pose. `HomeCrops` maps each spawned gadget to its sub field
  and bundle index and remembers the status it was spawned for.
- `refresh_crops(All)` runs from `spawn::respawn` (scene start, module and arrangement
  changes): the scene's crop gadgets go (`VISION_MISS`) and come back from the fields. One wall
  timer on the root fires at the earliest `next_change` of the current module's sown sub fields
  (official `next_plant_refresh_time_`, per scene there, one per home here), then
  `refresh_crops(Changed)` swaps only the sub fields whose status moved and sends
  `HomePlantFieldNotify` for their fields, as official `refreshHomePlant(false)`.
- Harvest: the gather gadget is 048's gather point (its `Gather` component from the gather row),
  so the interaction, the guest refusal (`isForbidGuest`, official
  `HomeGatherComp::interactCheck`), the item and the gadget's death are 048's. This crate
  subscribes to `Gathered`; a gadget `HomeCrops` names is a crop: official
  `HomePlantComp::gather` removes its index from `gathers_left`, and the last one despawns the
  rest of the sub field's gadgets (`VISION_DIE`) and clears it; then `HomePlantFieldNotify` and
  `HomePlantGathered { owner, uid, furniture_id, home_gather_id }`, which 032 turns into 075's
  `HOME_GATHER_COUNT` and `HOME_FIELD_GATHER_COUNT` reports. Official grants the
  `configHomeGather` `dropID` (reason `ACTION_REASON_HOME_PLANT_GATHER`); 048's path grants the
  gather row's item once. The pack holds 33 of the 58 drop rows, each exactly that item once, so
  the two agree; the other 25 are `079#drop-trees` (agent pick).
- `HomePlantWeedReq` clears a sub field and its gadgets (`VISION_MISS`).
- Every clear of a sub field's gadgets (refresh, harvest, weeding) is official
  `HomeSubFieldData::clearGadget`: in spawn order (the base, then the points by index), each
  gadget dies with a `LifeStateChangeNotify` (dead) to its viewers and then leaves with the
  clear's vision type. The harvested point itself has already died through 048, so on the last
  harvest it leaves before the base, where official kills it inside the clear, after the base.
- A save from before `gathers_left` existed loads a sown sub field with `fresh_gathers`, where
  official clears a sown sub field whose set is empty (agent pick, so no crop is lost).
- `HomePlantInfoNotify` (after scene init, and to the owner after every arrangement save, as
  official `HomePlantComp::onUpdateArrangementInfo`) and `HomePlantInfoReq` (once its 7.2 id is
  recovered) list every field of the current module.
- Official pauses growth of fields outside the current module (`setPause` on a module change);
  here growth follows wall time in every module, as before (not changed by this task).

### Fish (`fish.rs`)

Official `HomeFishFarmingComp`, ponds only:

```rust
pub struct Pond { pub scene_id: SceneId, pub furniture_id: ItemId, pub fish: Vec<ItemId> }
#[derive(Component)] pub struct HomeFish(pub BTreeMap<u32, BTreeMap<u32, Pond>>); // module, guid
pub struct FishPlan { /* module, its synced ponds with the new fish */ pub needed: BTreeMap<ItemId, u32> }

pub(crate) fn sync_ponds(tables: &HomeTables, module: &ModuleState, stored: &BTreeMap<u32, Pond>)
    -> BTreeMap<u32, Pond>;
pub fn check_update(world: &World, uid: Uid, info: &HomeFishFarmingInfo) -> Result<FishPlan, Retcode>;
pub fn apply_update(world: &mut World, plan: FishPlan);
pub fn info_notify(world: &World) -> HomeFishFarmingInfoNotify;
pub(crate) fn on_arranged(world: &mut World);
```

- A pond is a deployed piece whose `specialFurnitureType` is a pond type of
  `HomeWorldRaiseFishExcelConfigData` (7.2: `Fishpond`, `Fishtank`, `LavaFishpond`; official 3.4
  knew the first two). `sync_ponds` is official `fromData` over every scene of the module: a pond
  keeps its fish while its guid holds the same furniture, a new or swapped piece starts empty, a
  removed one is dropped. The stored ponds are synced on every read, so a save from an older
  layout cannot list a pond that is gone.
- `check_update`, official `onHomeUpdateFishFarmingInfoReq` in its order: the owner in their home
  (`HOME_PLAYER_NOT_IN_SELF_HOME_WORLD`), the guid a pond of the current module
  (`HOME_FURNITURE_GUID_ERROR`), the pond's capacity from 017's `fishponds` (`FAIL`, official -1,
  when the pond has no config), at most `maxFishCount` fish (`HOME_FISH_FARMING_LIMIT`), each fish
  of a type the pond's raise fish row lists (`HOME_INVALID_CLIENT_PARAM`; official 3.4 checks
  type `Fish`). `needed` counts the fish of every pond of the module with the update applied; the
  seam refuses a count above the owner's item count with `HOME_FISH_COUNT_NOT_ENOUGH` (fish are
  held, not spent). On success the seam applies it and sends the requester
  `HomeFishFarmingInfoNotify`.
- `on_arranged`, called by `arrangement::apply`: the current module's ponds re-synced and
  stored, and `HomeFishFarmingInfoNotify` to the owner when they are in the world.
- `notify_after_init` sends `info_notify` after the plant notify.
- Capacities (client recovery): the 7.2 client's `BinOutput/HomeFurniture/Fishpond/Fishpond.json`,
  the file official reads as `home_furniture/Fishpond/Fishpond.json`, carried by packs of format
  2.11 (`maxFishCount` 5 for 373601 and 373603). A tank (`Fishtank`) reads its capacity from
  `BinOutput/HomeFurniture/Fishtank/Fishtank.json` instead, the file official reads as
  `home_furniture/Fishtank/Fishtank.json` (`ConfigHomeFishtank`: `maxFishCount`, `waterHeight`,
  `fishMinHeightLimit`, `fishScale`, `initialPose`, `fishBornPosMap`; 017 reads all but
  `fishMinHeightLimit` into `HomeTables::fishtanks`); a tank without an entry answers `FAIL`, as
  official without the config. The 7.2 dump decodes its `Fishtank.json` with another class's
  layout, so the pack needs the file from elsewhere: official 3.4's lists only 373602
  (`maxFishCount` 3, the 7.2 misdecode's three poses match its born map), and 373604, post-3.4,
  holds three by the Fandom wiki (client recovery: a runtime read of the 7.2 tank config).
- Not built: `HomeGetFishFarmingInfoReq` (no command id in base or 7.2). The fish tanks' monsters
  are built below (Fish monsters and scene point fish).
  `HomeUpdateFishFarmingInfoRsp` is 7.2 21303 and is sent beside the notify (Progress 11-28-2026
  00:32:02).

#### Fish monsters and scene point fish

Official `SceneHomeComp` fish and `onHomeUpdateScenePointFishFarmingInfoReq`, 3.4:

```rust
pub struct HomeFish {
    pub ponds: BTreeMap<u32, BTreeMap<u32, Pond>>,                 // module, guid
    pub points: BTreeMap<u32, BTreeMap<(SceneId, u32), Vec<ItemId>>>, // module, scene and local id
}
pub struct PointFishPlan { /* module, point, its fish */ pub needed: BTreeMap<ItemId, u32> }
#[derive(Component)] pub(crate) enum FishPond { Furniture(u32), ScenePoint(u32) } // on each fish

pub(crate) fn pick_born(rng: &mut WorldRng, list: &[HomeCommonPos], count: usize) -> Vec<HomeCommonPos>;
pub(crate) fn place_fish(tables: &HomeTables, fish: &[ItemId], parent: Pose, born: &[HomeCommonPos])
    -> Vec<(MonsterId, Pose)>;
pub(crate) fn spawn_scene_fish(world: &mut World, scene: Entity, scene_id: SceneId);
pub fn check_point_update(world: &World, player: Entity, uid: Uid, info: &HomeScenePointFishFarmingInfo)
    -> Result<PointFishPlan, Retcode>;
pub fn apply_point_update(world: &mut World, plan: PointFishPlan);
pub fn point_info_notify(world: &World) -> HomeScenePointFishFarmingInfoNotify;
```

- Data (client recovery, in the pack): each `Fishpond.json` entry's `fishBornPosList` (10 points
  for 373601 and 373603), and the `ConfigFishpondScenePoint` local entities of
  `BinOutput/Scene/Point/scene<N>_point.json` (`entities`, keyed by local entity id: 2 in 2005, 5
  in 2006, `maxFishCount` 5, five born points each). Both are official `ConfigHomeCommonPos`
  lists; the scene points name the position `position`, the 7.2 `Fishpond.json` names it
  `eulerAngles` (its values are pond-relative offsets, a rotation sits beside it), so 017 reads
  either name (agent). 017's `FishpondConfig` gains the list; the point file splits its fishpond
  local entities into `SceneTables::fishpond_points` (`FishpondPoint`, keyed by scene and local
  id), so `ScenePoints` keeps its shape.
- Placement, official `fillFishAnimalInfo`: `pick_born` is official `randomSelect` over the born
  list for as many fish as the pond holds (all in order when it has no more points, one by index
  when one fish, else selection sampling); fish `i` goes on picked point `i`, stopping when the
  points run out; a fish whose furniture id has no `HomeworldAnimalExcelConfigData` row is left
  out and keeps its point. Pose: 048's `child_pose` of the pond's furniture pose (official
  `spawn_pos`, `spawn_rot`) with the point's position and rotation; a scene point's parent pose
  is zero, so its points are absolute. Each fish spawns as a level 1 monster like a home animal,
  marked `HomeSpawned` (source `Fish`) and `FishPond`.
- `spawn::respawn` (official `refreshAllAnimal` with `fillAllHomeFishMonsterInfo`) spawns the
  fish of every pond and scene point of that scene in the current module. A pond spawns fish only
  with a `Fishpond.json` entry: 373601 and the 7.2 lava pond 373603 (agent: official 3.4 gates
  on `Fishpond`, the lava pond is post-3.4 and has its entry in the same file). A tank
  (`Fishtank`) takes the tank path below instead, as official `fillAllHomeFishMonsterInfo`
  branches on the special type.
- Tank fish, official `fillHomeFishtankMonsterInfo` and `createFishWithRelativeBornPos`:

  ```rust
  #[derive(Component)] pub(crate) struct TankFish {    // official MonsterFishtankFishComp
      pub distance_from_water: f32, pub scale: f32, pub initial_rotation_y: f32, pub pose_id: u32,
  }
  pub(crate) fn pick_tank_born(rng: &mut WorldRng, tank: &FishtankConfig, count: usize)
      -> Option<Vec<HomeCommonPos>>;
  pub(crate) fn tank_fish(tank: &FishtankConfig, born: &HomeCommonPos, pose: Pose) -> TankFish;
  ```

  `pick_tank_born` spawns nothing (`None`) for a tank without a `Fishtank.json` entry or with
  more fish than its `maxFishCount`; otherwise `pick_born` samples as many levels of
  `fishBornPosMap` as there are fish (official walks its unordered map's keys; here they are in
  ascending order, agent), nothing when none are picked, then one point of each picked level, the
  whole tank failing on a level with no point. Each point's height becomes
  `waterHeight - y`, as official writes it back before placing. `place_fish` then places fish `i`
  on point `i` as for a pond (it now also hands back the point). `tank_fish`: distance from the
  water `waterHeight` minus the placed point's height (so the file's own `y`), the tank's
  `fishScale`, the placed yaw as `initial_rotation_y`, and `initialPose` as the pose. The fish
  entity carries `TankFish`; world-home's `InfoHooks::entity` hook writes `pose_id` and
  `init_pose_id` (official `MonsterParam.init_pose`) and, for a `MONSTER_ORDINARY` monster only
  (official adds the comp only to those; every 7.2 fish is one), `fishtank_fish_info`
  (`FishtankFishInfo`, 7.2 `SceneMonsterInfo` field 51). A hook rather than a script pose, so the
  fish keep official's scriptless names.
- Tank data: the pack's `Fishtank.json` holds official 3.4's 373602 (three levels of one point,
  `waterHeight` 3.2, `fishScale` 0.8, `initialPose` 201). 373604 is post-3.4 and has a capacity
  only, so its fish spawn nothing, as official without born points (client recovery: a runtime
  read of the 7.2 tank config of 373604, its born map, water height, scale and pose).
- An applied pond update refreshes that pond's fish alone in its live scene (official
  `refreshHomeFishMonster`: clear the pond's fish, place anew), as does an applied scene point
  update for its point (`refreshHomeScenePointFishMonster`).
- `check_point_update`, official order: the owner in their home (`HOME_PLAYER_NOT_IN_SELF_HOME_WORLD`),
  a current scene (`CUR_SCENE_IS_NULL`), the request's scene the player's (`FAIL`), a fishpond
  scene point of that scene and local id (`FAIL`), at most its `maxFishCount` fish (`FAIL`, not
  the pond's `HOME_FISH_FARMING_LIMIT`), each fish of special type `Fish`
  (`HOME_INVALID_CLIENT_PARAM`). `needed` counts this point's new fish, every other point of the
  module and every pond; the seam refuses a count above the owner's with
  `HOME_FISH_COUNT_NOT_ENOUGH`. On success: stored under the current module, the point's fish
  refreshed, `HomeScenePointFishFarmingInfoNotify` (2070) to the requester and
  `HomeUpdateScenePointFishFarmingInfoRsp` (6433). Official's `HOME_UNKOWN` branches (scene
  lookup, `fromClient`) cannot fail here and are not built.
- The pond check's `needed` also counts the module's scene point fish, as official.
- `notify_after_init` sends the scene point notify right after the pond notify, as official
  `notifyHomeDataAftereSceneInitFinish`.
- Save: `world-home/fish` adds `HomeScenePointFishBin` (module, scene, local id, fish ids) at field
  2 of `HomeFishCompBin`; additive, schema 1 kept.

Tests (pure, no client): resources `the_fishpond_file_reads_born_points_under_either_position_name`,
`a_point_file_splits_off_its_fishpond_local_entities`, real pack
`the_real_pack_carries_the_pond_and_scene_point_fish_born_points`; `fish.rs`
`born_points_are_all_kept_in_order_when_the_pond_has_no_more`,
`born_points_are_a_sample_in_list_order_when_the_pond_has_more`,
`each_fish_lands_on_its_born_point_turned_by_the_ponds_pose`,
`a_fish_without_an_animal_row_is_left_out_and_keeps_its_point`,
`a_scene_point_update_is_refused_in_check_order`,
`a_scene_point_update_needs_the_fish_of_every_pond_and_other_point`,
`an_applied_scene_point_update_is_stored_and_notified`,
`the_pond_check_counts_the_scene_point_fish`; persist's `every_home_tag_round_trips` carries a
scene point; handlers
`after_init_sends_plants_pond_and_scene_point_fish_marks_custom_furniture_then_frames`.
Spawning, despawning and the requests through the seam are in-game checks.

### Picture frames and custom furniture (`frames.rs`)

`HomePictureFrames` (frame guid to picture id) and `HomeCustomFurniture` (custom assembled
furniture: node trees of furniture ids and slots) per module and scene, with their update
requests and notifies.

Custom furniture follows official `HomeCustomFurnitureComp`:

```rust
pub struct TreeNode { pub parent_index: i32, pub config_id: u32, pub slot: String }  // custom_tree.rs
pub struct TreeParts { pub needed: BTreeMap<ItemId, u32>, pub pass: BTreeMap<ItemId, u32> }
/// Official `convertCustomTreeInfo` and `checkCustomTreeInfo`; `None` where official refuses.
pub fn check_tree(home: &HomeTables, gadgets: &GadgetTables, max_parts: usize, root: GadgetId,
                  nodes: &[TreeNode]) -> Option<TreeParts>;
pub struct CustomFurniture { pub scene_id: SceneId, pub furniture_id: ItemId,
                             pub nodes: Vec<TreeNode>, pub parts: TreeParts }
#[derive(Component)]
pub struct HomeCustomFurniture(pub BTreeMap<(u32, u32), CustomFurniture>);  // (module, guid)
pub fn check_custom_edit(world: &World, uid: Uid, info: &HomeCustomFurnitureInfo)
    -> Result<CustomEdit, Retcode>;
pub fn custom_edit_items(world: &World, edit: &CustomEdit) -> BTreeSet<ItemId>;
pub fn apply_custom_edit(world: &mut World, edit: CustomEdit, owned: &BTreeMap<ItemId, u32>);
pub fn custom_info(world: &World) -> HomeCustomFurnitureInfoNotify;
```

- Every deployed piece of special type `CustomBaseFurnitrue` holds an entry (official `fromData`):
  a new piece, or one whose furniture id changed, starts with no nodes; an entry whose piece left
  its scene goes. `arrangement::apply` syncs each scene it stores (the old and new room on a
  house swap) and sends `HomeCustomFurnitureInfoNotify` with the changed and deleted guids to the
  whole home; a module's first selection syncs its default scenes; `restore_home` rechecks every
  stored tree (official `checkAndInitSubFurnitureData`: one the pack no longer allows is emptied)
  and syncs every module's scenes (official `initCustomFurnitureData`).
- The tree check: the root is the piece's first `furnitureGadgetID`; each node hangs under an
  earlier one; at most `CONST_VALUE_CUSTOM_GADGET_PARTS_MAX_NUM` nodes; breadth first from the
  root, every slot of the gadget's `misc.customGadgetNode.slotMap` names a
  `CusmtomGadgetSlotExcelConfigData` row; a filled slot takes a part from the row's optional
  list, counted by its `CusmtomGadgetConfigIdExcelConfigData` item unless it is a default part
  (pass parts apart), and a part whose gadget is a `CustomGadget` has its own slots checked; an
  empty necessary slot, a second node in one slot or a node in no slot refuses the tree.
- `HomeEditCustomFurnitureReq` is a seam handler (the owner's item counts): the owner in the own
  home (`HOME_PLAYER_NOT_IN_SELF_HOME_WORLD`), an entry of the current module
  (`HOME_FURNITURE_GUID_ERROR`), a tree that checks (`HOME_CUSTOM_FURNITURE_INVALID`); then the
  tree is stored and the module repaired as official `checkAndRepaireCustomFurniture`: pieces in
  guid order share the owned counts, and a part past them, or a pass part not owned, goes with
  every node under it. The answer carries the retcode only, as official.
- Official validation does not count custom parts (step 7 refuses only arranging the special
  types `Fish` and `CustomNodeFurnitrue`); the repair is what bounds parts by owned items.
- `HomeCustomFurnitureInfoNotify` after scene init lists every entry of the current module with
  `used_sub_furniture_count_map`, the module's needed part counts.
- `HomeUpdatePictureFrameInfoReq` is a seam handler too (the owner's hangout pictures and gender),
  in official `onHomeUpdatePictureFrameInfoReq`'s order: the owner in the own home, a frame of the
  current module (`HOME_FURNITURE_GUID_ERROR`), then 060's `check_picture` (official
  `checkPictureValid`): a picture with no `CoopCGExcelConfigData` row fails, a `CG_MALE` or
  `CG_FEMALE` one needs a born traveller of that gender
  (`HOME_PICTURE_FRAME_COOP_CG_GENDER_ERROR`), and a locked one is refused
  (`HOME_PICTURE_FRAME_COOP_CG_NOT_UNLOCK`). Picture 0 has no row, so it fails as official
  (HOM-111).

### Visitors and permissions (`visitors.rs`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HomeRole { Owner, Visitor }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HomeAction {
    Edit, ChangeModule, ChangeBgm, Sow, Weed, Harvest, PlaceFish, EditFrames, Kick,
    StartHomeGallery, Jump, Transfer, ClearGroupRecord,
}
pub const MAX_PLAYERS: usize = 4;

pub fn role(world: &World, uid: Uid) -> HomeRole;
pub const fn allowed(role: HomeRole, action: HomeAction) -> bool;
/// World-side admission for 033: capacity, edit mode, running home gallery, change in progress.
/// `allowed` is the uids 033's `AllowedGuests` holds for this home.
pub fn admission(world: &World, uid: Uid, allowed: &BTreeSet<Uid>) -> Result<(), Retcode>;
pub fn kick(world: &mut World, target: Uid) -> Result<(), HomeError>;
```

- `allowed`: visitors may `Jump`, `Transfer` and `StartHomeGallery`; everything else, harvest
  included, is owner only. Harvest follows the official `HomeGatherComp::interactCheck`, which
  lets only a player in its own home world gather; the client hides edit, planting and frames
  from visitors.
- `admission`: capacity as the official `HomeWorld::canTryEnter`: the owner and a uid already in
  `allowed` always pass; anyone else needs fewer than 4 players in every state (distinct uids
  allowed, entering this world with 041's `Entering`, or present) when the owner is present,
  entering or allowed, else fewer than 3, so a slot stays free for the owner; otherwise
  `HOME_PLAYER_FULL`. Then owner in edit mode (`HOME_CANT_ENTER_BY_IN_EDIT_MODE`), a home gallery
  running (`HOME_ANY_HOME_GALLERY_STARTED`). The friend option, friendship and apply flow are 033
  and 075.
- `kick` (owner, `HomeKickPlayerReq`): sends `PlayerQuitFromHomeNotify` to the target and asks 033
  to transfer it out through the seam (`HomeVisitorKicked` event); `is_kick_all` kicks each
  visitor.
- `HomeKickPlayerReq` outside a home world answers `HOME_PLAYER_NOT_IN_SELF_HOME_WORLD`; the
  handlers are registered for every world task.
- A visitor's first `EnteredScene` (039) in a home scene emits `HomeVisitorEntered` and sends
  `OtherPlayerEnterHomeNotify` (`REASON_ENTER`, the visitor's nickname) to the owner if present;
  official sends it to the owner wherever they are (`notifyPlayerEnterToOwner`), which needs a
  seam route. Leaving the world (`PlayerPhase::Leaving`) emits `HomeVisitorLeft` with
  `REASON_LEAVE` for a visitor and runs `on_owner_leave` for the owner.
- `on_world_enter`, a `joined` hook (041) of a home world: a player's `SceneInitFinishReq` that
  enters the world (a login or an arrival, not a move between the exterior and a room) sends
  `WorldPlayerInfoNotify` to every player in it, owner included, as official
  `HomeWorld::playerEnter`'s `notifyAllPlayerInfo`. A leave sends it to those who stay (041's
  `leave_world`, as official `HomeWorld::playerLeave`). Unit test.
- `HomeGetOnlineStatusReq` (`handlers.rs`, official `onServerHomeGetOnlineStatusReq`): the 7.2
  client's map guest list ("Guest of the Realm", the kick list) is filled only from
  `HomeGetOnlineStatusRsp`'s `player_info_list`, which the map asks for when it opens in a home.
  The answer lists each player in the home but the owner, by `PlayerCard`. Official looks up the
  asker's own home wherever they stand (`-1` when it is not loaded); here the world answers its
  owner only, and anyone else (a visitor, the owner in another world) gets an empty list, which
  misses visitors left in a realm whose owner is away (HOM-68). Unit tests; the list is an
  in-game check (HOM-70).

### Limited shop (`shop.rs`)

The weekend merchant is home aggregate state, as the official `HomeLimitedShopComp`, shared by
the owner and visitors:

```rust
#[derive(Component, Default)]   // on the root, saved in world-home/limited-shop
pub struct HomeLimitedShop {
    pub last_refresh: UnixMillis,
    pub goods: BTreeMap<u32, u32>,               // this period's goods id -> bought, all buyers
    pub pool_record: BTreeMap<u32, BTreeSet<u32>>, // pool id -> goods already rolled this cycle
    pub djinn: BTreeMap<u32, DjinnSpot>,         // module id -> merchant spot
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DjinnSpot { pub scene_id: SceneId, pub block: u32, pub index: u32 }

/// Official checkRefreshTime; run on the home's timer and before every shop request.
pub fn check_refresh(world: &mut World, now: UnixMillis);
/// A wall timer at the next open or close, which runs `check_refresh` and schedules the next one.
pub(crate) fn start_timer(world: &mut World);

/// 030's preset copies `[game.daily] timezone` here; 054's `DailyRules` is player-side.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct HomeWeekClock { pub timezone: TimeZone }

/// 030's preset builds this from `[game.home] limited_shop_pools`, for packs without the table.
#[derive(Resource, Clone, Debug, Default)]
pub struct HomeShopPools { pub rows: Vec<HomeWorldLeastShopRow> }   // level, pool_id, count
/// The pack's `HomeWorldLeastShopExcelConfigData` rows when it has any, else `fallback`.
pub fn pool_rows<'a>(tables: &'a HomeTables, fallback: &'a HomeShopPools)
    -> &'a [HomeWorldLeastShopRow];   // pure

pub struct ShopTime { pub open: UnixMillis, pub close: UnixMillis, pub guest_open: UnixMillis }
/// Official getShopTime; `params` is `CONST_VALUE_HOME_WEEKEND_DJINN_PARAM`.
pub fn shop_time(now: UnixMillis, zone: TimeZone, params: &[u32]) -> ShopTime;   // pure
/// Official isOpen for `uid` (owner or visitor); `Err` is `HomeLimitedShopClose`.
pub fn check_open(world: &World, uid: Uid, now: UnixMillis) -> Result<ShopTime, Retcode>;
/// This period's goods id and bought count, all buyers.
pub fn goods_list(world: &World) -> Vec<(u32, u32)>;

pub struct BuyPlan {
    pub goods: u32,
    pub count: u32,
    pub cost: Vec<(ItemId, u32)>,    // costItems * count, paid by the buyer
    pub grant: Vec<(ItemId, u32)>,   // itemID * count, granted to the buyer
}
/// Official buyGoods' checks; the seam answers the `cond` quests from the buyer's player side.
/// The client's count is checked for overflow (`FAIL`).
pub fn check_buy(
    world: &World,
    uid: Uid,
    goods: u32,
    count: u32,
    now: UnixMillis,
    quest_finished: &dyn Fn(u32) -> bool,
) -> Result<BuyPlan, Retcode>;
/// Adds `count` to the goods' bought count and sends `HomeLimitedShopInfoChangeNotify` with the
/// goods to every other player in the home (official `notifyGoodsInfo`); the buyer's own answer
/// is the seam's. `disable_type` is player-side (055's shop) and left 0.
pub fn apply_buy(world: &mut World, uid: Uid, plan: &BuyPlan);
```

- Window and open: 075's rules (`HomeLimitedShopCommon::getShopTime`,
  `HomeLimitedShopComp::isOpen`). `shop_time` computes open, close and guest open from the
  `HomeWeekClock` time zone (the region's daily reset zone, so the week starts with 054's) and
  the constant; `check_open` lets the owner (`role`) in from the open time and a visitor from
  the guest open time, until the close; outside them a request answers `HomeLimitedShopClose`.
- Refresh (official `refreshShopGoods`): when the shop's open time has come and its week start is
  after `last_refresh`, clear `goods` and, for each pool and count of the home level
  (`HomeWorldExcelConfigMgr::findGoodsPoolInfo`, from `HomeWorldLeastShopExcelConfigData` rows
  `level`, `poolID`, `count`), pick that many distinct goods of the pool
  (`HomeWorldLimitShopExcelConfigData` `poolID`) by `weight` with 020's `WorldRng`, skipping the
  pool's `pool_record`; when the pool runs short, pick the rest from the whole pool except this
  roll's picks and clear the record, so goods repeat only after the pool is used up. Each pick
  enters `pool_record`. The pool rows come from `pool_rows`. `HomeWorldLeastShopExcelConfigData`
  is absent from the 7.2 dump; its rows are recovered from the 7.2 client into the pack (017's
  `HomeWorldLeastShopRow { level, pool_id, count }` in `HomeTables`, marked recovered), and while
  the pack has none the refresh reads the `HomeShopPools` resource, which 030's `WorldPreset`
  builds from `game.home.limited_shop_pools` (030's `[game.home]`, default: AstaPS-Resource's
  `HomeWorldLeastShopExcelConfigData`) into every home world. The in-game check below compares
  the goods count with the client's shop.
- Merchant spot (official `getWeekendDjinnInfo`, `checkDjinnInfo`,
  `HomeLimitedShopCommon::randomDjinnPos`): per module, one of the `weekendDjinnInfoList` spots of
  the scene default saves (`findSceneHomeConfig`), over the blocks unlocked in any scene of the
  module (`getUnlockBlockID`), scenes by id and blocks in the save's order; rolled when the module
  has none or its stored spot is no longer such a spot (`findWeekendDjinnPosConfig` fails, or its
  block is locked). The arrangement's own `weekend_djinn` is never read, so a save without it
  still rolls (L18-4). A new week's refresh drops every stored spot (`refreshShop`). The
  pick is seeded as official `randomModuleIndex` seeds it: owner uid plus module id plus the
  week start in seconds (of the current window's open), wrapping in `u32`, so the same owner,
  realm and week always pick the same spot inside the home and outside it.
- Shop info in the home (official `HomeLimitedShopComp::fillShopInfo`, `shop_info`): the window's
  times, the owner's uid and the current realm's spot pose from the scene's default save
  (`findWeekendDjinnPosConfig`, `spot_pose`), open or not, the same for owner and visitors. The
  7.2 client builds the merchant itself from that pose and the times, so a realm entered before
  the opening needs the pose already (L17-6). Client recovery (L19-11): it draws the merchant and
  its realm map icon, for the owner too, only from `next_guest_open_time` to `next_close_time`,
  never from the owner's `next_open_time`, and nothing is sent at either edge.
- Requests, each a 032 crossing run in the home world for the sender, owner or visitor, after
  `check_refresh`: `HomeLimitedShopInfoReq` (`check_open`'s times and the module's spot),
  `HomeLimitedShopGoodsListReq` (`check_open`, then `goods_list`), `HomeLimitedShopBuyGoodsReq {
  goods, count }` (075's buy rule, official `buyGoods`): `check_buy` requires `check_open`, the
  goods in `goods`, `bought + count <= buyLimit` across every buyer of this home and the goods'
  `cond` for the buyer (every `HOMEWORLD_LIMIT_SHOP_COND_TYPE_QUEST_FINISH` quest answered by
  `quest_finished`, which 032 answers with 058's `is_quest_finished`), and returns the
  `BuyPlan`; the seam then runs `check_cost` on `plan.cost` and `check_grant` on `plan.grant` (a
  purchase), applies `pay`, `apply_buy`, `grant`, and reports watcher `HomeLimitedShopBuy` for
  the buyer.
- After a refresh or a spot change, emit `HomeShopRefreshed { owner, refresh, djinn }`, which
  032 routes to 075's `shop::on_refreshed` for the owner's copy (`PlayerHomeLimitedShopBin`).
- Outside the home (official `LimitedShop::fillShopInfo`, human decision to roll as official):
  `owner_shop_info` takes the owner's copy for the current realm (075's `LimitedShopInfo` spot,
  its `last_refresh`, the realm and the trust rank) and drops the spot once a newer week has
  opened (`checkRefreshTime`: the week of the open time past `last_refresh` and now past the
  open). A spot then missing is rolled (`getWeekendDjinnInfo` without a loaded home, then
  `randomDjinnPos`) among the `weekend_djinn` positions of the realm's unlocked blocks, which
  are those `ModuleState::new` builds from the default saves at that trust rank (the exterior's
  blocks up to `outdoorUnlockBlockCount`, every room block), picked by `check_spot` with the
  same uid, module and week seed as inside the home. The pose comes from the scene's default save
  (`findWeekendDjinnPosConfig`), and the roll goes back to the seam with the copy's new
  `last_refresh` (the new week when the old spot was stale, else unchanged), which 075's
  `shop::on_spot_rolled` stores, so the next login sends the same spot until the next week.
  No realm or no unlocked spot sends no pose, as official's empty roll does. Both rolls share
  official's seed, so the home's first roll lands on the spot the menu showed.

```rust
pub struct OwnerShopCopy { pub last_refresh: UnixMillis, pub module_id: Option<u32>,
                           pub home_level: u32, pub spot: Option<DjinnSpot> }
pub struct OwnerSpotRoll { pub last_refresh: UnixMillis, pub module_id: u32, pub spot: DjinnSpot }
pub fn owner_shop_info(world: &mut World, uid: Uid, copy: OwnerShopCopy)
    -> (HomeLimitedShopInfo, Option<OwnerSpotRoll>);
/// The realm's spots at `home_level`, one picked; `None` with no realm row or no spot.
pub(crate) fn roll_outside_spot(tables: &HomeTables, module_id: u32, home_level: u32,
                                owner: Uid, week: UnixMillis) -> Option<DjinnSpot>;   // pure
pub(crate) fn check_spot(tables: &HomeTables, module: &ModuleState, spot: Option<DjinnSpot>,
                         owner: Uid, week: UnixMillis) -> Option<DjinnSpot>;   // pure
```

- Tests (`shop.rs`): a missing spot rolls and is handed back with the copy's refresh; a stale
  spot rerolls with the new week's refresh; a fresh spot is kept with no roll; the roll stays
  among the unlocked blocks' spots across weeks; the home's roll and the one outside it pick
  the same spot for the same owner and week. In-game: log in outside the home on an account
  whose copy has no spot, in the merchant window.

### Edit mode (`edit.rs`)

```
Normal --HomeChangeEditModeReq(true), owner, no visitors--> Entering  HomePreChangeEditModeNotify
Entering --HomeEnterEditModeFinishReq--> Editing
Editing --HomeUpdateArrangementInfoReq (seam)--> Editing
Editing --HomeSaveArrangementNoChangeReq--> Editing  update cooldown stamped
Editing --HomeChangeEditModeReq(false)--> Normal  respawn implied entities, HomeBasicInfoNotify
```

`HomeSaveArrangementNoChangeReq` is the 7.2 Save with nothing changed (official
`onHomeSaveArrangementNoChangeReq`): owner only, then `HOME_NOT_IN_EDIT_MODE` outside `Editing`,
`HOME_UPDATE_FURNITURE_CD` within the update cooldown, `HOME_INVALID_CLIENT_PARAM` when its scene
is not the edit scene; else the update cooldown restarts and the answer is `SUCC`. The edit scene
is the owner's scene when `HomeChangeEditModeReq` entered edit mode (`EditState::scene`, official
`setEditSceneId`). Official also stamps the player's last save time; nothing here reads one, so it
is not kept.

Both changes send the owner `HomeBasicInfoNotify` and `HomeComfortInfoNotify` after
`HomePreChangeEditModeNotify`, as official `Home::changeEditMode`.

Refusals: visitors present `HOME_HAS_GUEST`; not owner `HOME_PLAYER_NOT_IN_SELF_HOME_WORLD`;
entering edit mode within the edit-mode cooldown `HOME_EDIT_MODE_CD` (official
`Home::isInEditModeCD`); an update outside `Editing` `HOME_NOT_IN_EDIT_MODE`; two updates within
the update cooldown `HOME_UPDATE_FURNITURE_CD` (`isInUpdateArrangementCD`). The cooldowns are the
official `getHomeEditModeCD` and `getHomeFurnitureUpdateCD` constants, `CONST_VALUE_HOME_CD_LIMIT`
in the 7.2 table (10 and 10 seconds).

### Home galleries and group records (`records.rs`, `galleries.rs`)

Official `HomeGroupRecordComp` keeps one record per home group, made on its first use from the
`groupRecordType` of the piece whose group config names the group (`groups::record_type`;
`NONE` and `EXPLOSION` make none, so `_0009`'s explosion piece never gets one). `records.rs`
holds it on the root, saved as `world-home/group-record`:

```rust
/// Official `group_record_map_`.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct HomeGroupRecords(pub BTreeMap<GroupId, GroupRecord>);

pub enum GroupRecord {
    /// Fastest first, one entry per run (a player may hold several).
    Racing(Vec<RacingRecord>),
    /// Highest first, one entry per run.
    Balloon(Vec<BalloonRecord>),
    /// Newest first.
    Stake(VecDeque<StakePlay>),
    /// Newest first.
    Seek(VecDeque<SeekRound>),
}
```

`HomeGetGroupRecordReq` and `HomeClearGroupRecordReq` (owner) read and clear them (7.2 ids 26657
and 25578, see Packets). Until this section is built, `handlers.rs` answers them as official
`onHomeGetGroupRecordReq` and `onHomeClearGroupRecordReq` with no record: outside a home world
both answer `HOME_PLAYER_NOT_IN_SELF_HOME_WORLD`, a get answers no `group_record` and
the `groupRecordType` of the piece whose `Server/HomeworldGroup` config names the group
(`groups::record_type`, 0 for a group no config names), and a clear by anyone but the
owner answers `HOME_PLAYER_NOT_IN_SELF_HOME_WORLD`, else succeeds, echoing the group id.
The settle notifies (`HomeRacingGallerySettleNotify`,
`HomeBalloonGallerySettleNotify`) are sent by the kind.
Every entry names its players with official `HomeGroupPlayerInfo` (uid, nickname, level, profile
picture, online id, psn id), taken from the player's `PlayerCard` when the entry is written
(official `fromPlayer`) and kept as written. Timestamps are unix seconds. Each kind trims to
`CONST_VALUE_HOME_FURNITURE_GROUP_RECORD_NUM_LIMIT` (20 in 7.2). Official `addRecord` order: the
record is created and kept first, then the kind's add may still fail (a wrong kind for the group,
a bad player count), leaving it empty.

The stake record has no gallery: Lua `UpdateStakeHomePlayRecord(uid_list)` adds it (official
`StakeHomeGroupRecord::addRecord`). Official needs a home scene, 1 to 4 engaged players (the
listed uids standing in it, duplicates skipped), the group's record (created on first use from `groupRecordType` of the furniture
that placed the group, `GROUP_RECORD_TYPE_STAKE` on 376161 in the 7.2 table), then pushes a play
of the current time and the engaged players to the front and trims to
`CONST_VALUE_HOME_FURNITURE_GROUP_RECORD_NUM_LIMIT` (20 in 7.2). `groups.rs` now links the
group to 376161 through the pack's `HomeworldGroup_0007`, but no record is kept, so 053's
`open-shen-script-world-home` answers official's -1 until this section is built.
- Racing (official `RacingHomeGroupRecord::addRecord`): the run goes before the first entry with
  a longer `use_time` (ties after), else at the end while under the limit; `rank` is its 1-based
  place, `is_new_record` false when an entry of the same uid stands before it.
- Balloon: the same over `score`, before the first entry with a lower score.
- Stake: a play of 1 to 4 players pushed to the front, the oldest trimmed.
- Seek: a round of 1 to 4 player scores pushed to the front, the oldest trimmed.

Lua `UpdateStakeHomePlayRecord(uid_list)` (053's `open-shen-script-world-home`, calling
`records::add_stake_play`): a home scene (`SceneRoot` kind `HomeWorld` or `HomeRoom`), the listed
uids standing in it with duplicates skipped, at least one of them, the home root, then the stake
add for the frame's group, -1 on any failure, as official. More than 4 uids only warns before the
add refuses them.

The three kinds are 051 gallery kinds that `galleries.rs` registers in a home world's
`init_world`; Lua `StartHomeGallery(gallery_id, owner_uid)` (053's crate, official: the scene's
players, then 051's `start_home`) starts them. Shared by all three (official `BaseHomeGallery`):

- `init` sets the gallery's control group to official `getControlGroupId`: the group that the
  row's `groupFurnitureId` config names for the gallery's scene (017 reads the column), so the
  gallery events reach the home group. `can_start` is official `isCurSceneValid`: that config
  names the scene.
- The record's group is that control group; a gallery whose control group is 0 records nothing.
- `on_player_enter`: `HomeGalleryInPlayingNotify` to a player entering who is not in the started
  gallery.
- A player other than the starter leaving the scene while a gallery is not stopped (official
  `BaseHomeGallery::onPlayerLeaveScene`, after 051's leave): with the starter online, the leaver
  drops out of the gallery's players and gets `GalleryStopNotify` with the gallery id alone.
  `galleries::on_left_scene` runs after 051's subscriber, which world-home's plugin adds first,
  so 051 still raises the leave event for them.
- Notifies go to the gallery's players in its scene (051's `recipients`), before 051's
  `GalleryStopNotify`.

Kinds:

- `HOME_RACING`: Lua `UpdatePlayerGalleryScore({uid})` names the winner, who must stand in the
  scene and be a gallery player; `use_time` is the scene seconds since the start. At the stop: a
  Lua success adds the winner's run and sends `HomeRacingGallerySettleNotify` with its rank, and
  sends nothing without a winner, with the winner gone from the scene or when the add fails; any
  other reason sends the notify with rank 0.
- `HOME_BALLOON`: `UpdatePlayerGalleryScore({score})` adds to the gallery's score and hit count
  and sends `HomeBalloonGalleryScoreNotify`; `home_balloon_info` carries the score. At the stop,
  with the starting player in the world (else nothing): a time-up adds their run, then
  `HomeBalloonGallerySettleNotify` (nothing when the add fails); any other reason sends the notify
  alone.
- `HOME_SEEK_FURNITURE`: at the start each gallery player's card and a score of 0; the update adds
  `score` to the caller's score and sets `cur_tide_total_num`, `cur_tide_left_num` and the tide
  time (`stage_time`, 0 when absent), then the gallery info notify. At the stop, with the starting
  player in the world: the scores, highest first, as one round; a time-up adds it, then
  `HomeSeekFurnitureGalleryScoreNotify` with the round.

The 7.2 protocol maps the balloon score notify whole (`add_score` 6, `trigger_entity_id` 8,
recovered from the 7.2 client) and the seek info's `player_score_map` and
`cur_tide_duration_time` (3); `cur_tide_left_num` and `cur_tide_total_num` are the 7.2 client's
uint32s at 6 and 14, which the client's code cannot tell apart, so the codec drops them.

A save (official `onHomeUpdateArrangementInfoReq`) clears the record of every group of the saved
scene whose root piece's guid changed or which is gone (`groups::moved_groups`, official
`group_furniture_map`), after the arrangement is stored.

`HomeGetGroupRecordReq` and `HomeClearGroupRecordReq` (7.2 26657 and 25578): outside a home world
both answer `HOME_PLAYER_NOT_IN_SELF_HOME_WORLD`; a get answers the group's record, if any, and
`record_type`; a clear by anyone but the owner answers `HOME_PLAYER_NOT_IN_SELF_HOME_WORLD`, else
drops the record, echoing the group id.

### Companion summon events (`summon.rs`)

A placed companion's `HOME_AVATAR_SUMMON_EVENT` row (`HomeWorldEventExcelConfigData`, 236 in the
7.2 table, one per companion and suite, each with `lasttime` 300) is an event the owner starts
from a placed suite: the 7.2 summon panel picks a companion and sends `HomeAvatarSummonEventReq
{ suit_id, avatar_id, guid }` (7.2 25293), the client then runs the event (the companion walks
to the suite, its `talkID` talk) and sends `HomeAvatarSummonFinishReq { event_id }` (2982) when it
ends. Official keeps the running events in the home (`Home::event_data_.summon_event_map`), never
saves them and records nothing when one finishes: no finished set, no reward (summon rows carry
no `rewardID`) and no watcher. So this crate owns it, and 075 has nothing to record.

```rust
/// Official `summon_event_map` by event id; on the root, never saved.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct HomeSummons(pub BTreeMap<u32, SummonEvent>);

/// Official `HomeEventInfo`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SummonEvent {
    pub event_id: u32,
    pub avatar: AvatarId,
    pub suite_id: u32,
    pub over_secs: u32,          // unix seconds: start plus the row's `lasttime`
    pub random_position: u32,    // 1 to 100
    pub guid: u32,               // the request's suite guid, as sent
}

/// Official `isEventCanSummon` without its two server-only conditions.
pub fn summon_row<'a>(tables: &'a HomeTables, module: &ModuleState, avatar: AvatarId,
    suite_id: u32) -> Result<&'a HomeEventRow, Retcode>;
impl HomeSummons {
    /// Official `updateSummonEventInfo`: one running event per companion and per suite guid.
    pub fn start(&mut self, event: SummonEvent);
    /// Official `summonEventFinish`: the event goes; an unknown id changes nothing.
    pub fn finish(&mut self, event_id: u32);
    /// The events not over at `now_secs`; the rest are dropped, as official's notify does.
    pub fn running(&mut self, now_secs: u32) -> Vec<SummonEvent>;
}
pub fn summon(world: &mut World, uid: Uid, avatar: AvatarId, suite_id: u32, guid: u32)
    -> Result<u32, Retcode>;
pub fn finish(world: &mut World, uid: Uid, event_id: u32) -> Result<(), Retcode>;
/// Official `clearAllSummonEvent`, then the empty list to everyone in the home.
pub fn clear_all(world: &mut World);
```

- `HomeAvatarSummonEventReq` (official `onHomeAvatarSummonEventReq`): outside a home world `FAIL`
  (official -1). `summon_row`, in official order, each refusal `FAIL`: the avatar is placed in
  any scene of the current module (official `isAvatarInHome`, filled by
  `fillModuleShowNpcAllAvatarId` over every scene of the module), a suite of `suit_id` is placed
  in any scene of it (official `isFurnitureSuitShowInModule`; its `is_allow_summon` is not
  checked), the companion has a summon row naming that suite. Official then checks the row's
  `conditionType1`/`conditionParam1` and `conditionType2`/`conditionParam2` (friendship level 1,
  avatar level 2) against the companion; the 7.2 table carries none of the four columns, so they
  are not checked (`079#home-reward-event-conditions`). The event starts (official
  `updateSummonEventInfo`): any running event of the same companion or the same guid goes, the new
  one runs until now plus `lasttime` with a `random_position` drawn from 1 to 100 (`WorldRng`),
  and `HomeAvatarSummonAllEventNotify` with the running events goes to everyone in the home
  (official `notifyHomeSummonEventToAllPlayer`). The reply carries `event_id`.
- `HomeAvatarSummonFinishReq` (official `onHomeAvatarSummonFinishReq`): outside a home world
  `FAIL`; otherwise the event goes and the notify goes to everyone in the home, even for an id
  not running, and the reply echoes `event_id` with success.
- A visitor (agent pick): official runs both requests against the asker's own home, which Open
  Shen does not host while the asker visits; a visitor's summon answers `FAIL` and a visitor's
  finish answers success, both changing nothing in the realm they stand in. The 7.2 client offers
  the summon panel on the owner's own suites only.
- An applied `HomeUpdateArrangementInfoReq` and an accepted `HomeChangeModuleReq` end every
  running event and send the empty list to everyone in the home (official
  `HomeAvatar::updateAvatarsAction`, then `clearAllSummonEvent`); the seam calls `clear_all` right
  after `dress_companions`.
- `HomeSceneInitFinishReq` (official `notifyHomeSummonEventInfo`, owner and visitor alike): when
  any event is kept, the running ones go to the asker first in `notify_after_init`, before the
  plant notify; nothing is sent when none is kept.
- Tests: `summon_row` (an unplaced companion, an unplaced suite, a suite the companion has no row
  for, a suite placed in the room), `start` (one per companion, one per guid), `finish` (once,
  unknown id), `running` (an event past its end dropped), the request handlers (the reply, the
  notify to everyone, a visitor, outside a home), `clear_all` and the init notify. In-game: the
  summon panel on a placed suite starts the companion's event and the event ends cleanly.

### Errors

```rust
#[derive(Debug, thiserror::Error)]
pub enum HomeError {
    #[error("not a home world")]
    NotHome,
    #[error("module {0} has no table row")]
    UnknownModule(u32),
    #[error("{action:?} refused for {role:?}")]
    Forbidden { role: HomeRole, action: HomeAction },
    #[error("arrangement refused: {0:?}")]
    Arrangement(ArrangementError),
    #[error("refused: {0:?}")]
    Refused(Retcode),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArrangementError { pub code: Retcode, pub block: Option<u32>, pub index: Option<u32> }
```

## Persistence

The home aggregate (015 `HomeData`): the home root is one `SaveEnvelope`, which the game binary
maps to `HomeData` with 015's `encode_home` (`decode_home` on load). Every tag scope `Home`,
schema 1, payload messages in
`crates/open-shen-world-home/proto/save.proto` named `<Component>CompBin`:

| Tag | Component | Payload outline |
|---|---|---|
| `world-home/basic` | `HomeLevel`, `HomeClock`, `HomeOwnerCard` | level, exp, home time, total, name, enter option |
| `world-home/scene` | `HomeModules` | current module; per module: room, layout |
| `world-home/plant` | `HomeFields` | per field: module, scene, guid, furniture, sub fields |
| `world-home/fish` | `HomeFish` | per module and pond guid: scene, furniture, fish ids; per module and scene point: scene, local id, fish ids |
| `world-home/custom-furniture` | `HomeCustomFurniture` | per module and guid: scene, furniture, nodes (parts rechecked on restore) |
| `world-home/picture-frame` | `HomePictureFrames` | per scene: guid, furniture, picture id |
| `world-home/group-record` | `HomeGroupRecords` | per group: record kind and entries |
| `world-home/limited-shop` | `HomeLimitedShop` | last refresh, goods and bought counts, pool records, spot per module |

Sizes: a full arrangement of one module is about 3,000 furniture entries of roughly 40 bytes,
well under 015's 896 KiB home ceiling even with all 8 modules filled (agent estimate; the
`block_and_home_envelopes_round_trip` test in 015 gets a large-home case from this plan).

## Events and intents

Published (mechanism 1):

- `HomeArrangementChanged { owner, module_id, scene_id, furniture_counts, placed_avatars,
  suites_with_avatar, unlocked_blocks }` (`suites_with_avatar` as suite id and guid pairs), also
  for each live scene when a module is chosen or changed: 075 updates arranged counts
  (`FurnitureCurModuleArrangeCountNotify`) and companion state, and builds its `HomeSnapshot`
  from this event and `HomeComfortChanged` in the seam route (075's type is never named here).
- `HomeLevelChanged { owner, level, exp }`: 075 refreshes its player-side copy, store caps and
  rewards; watchers count `HomeLevel`.
- `HomeComfortChanged { owner, modules: Vec<ModuleComfort> }`: 075 uses comfort for realm
  currency production; the owner is always present when it fires (only the owner edits).
- `HomeVisitorEntered { owner, uid }`, `HomeVisitorLeft { owner, uid }`, `HomeVisitorKicked {
  owner, uid }`: 033 moves the kicked player out; 075 and watcher may count visits.
- `HomeOwnerLeft { owner }`: after `on_owner_leave`; 033's home save saves a dirty home on it.
- `HomeGallerySettled` is 051's `GallerySettled` for the home kinds.
- `HomeShopRefreshed { owner, refresh: UnixMillis, djinn: Vec<(u32, DjinnSpot)> }` (module id
  and spot): 075's `shop::on_refreshed` keeps the owner's copy.

Consumed: 075 `HomeCreated`, `HomeUnlocksChanged`, `FriendEnterHomeOptionChanged` through seam
routes and 075's `AddHomeExp` intent (see "The home world");
048 `Gathered`; 051 gallery stops of home kinds; 039 `EnteredScene`, `LeftScene`.

Transactions run by 032 with this crate's check and apply: `HomeUpdateArrangementInfoReq`
(`validate` with `ArrangementFacts`, `arrangement::apply`), `HomePlantSeedReq`,
`HomeUpdateFishFarmingInfoReq`, `HomeChangeModuleReq` (module unlocked fact from `HomeUnlocks`),
`HomeLimitedShopInfoReq` and `HomeLimitedShopGoodsListReq` (`shop::check_open`, `goods_list`),
`HomeLimitedShopBuyGoodsReq` (`shop::check_buy`, `apply_buy`).

## Packets

Handled here: `HomeChangeEditModeReq`, `HomeEnterEditModeFinishReq`, `HomeGetArrangementInfoReq`,
`HomeSaveArrangementNoChangeReq` (7.2 21325, 009), `HomeSceneJumpReq`, `HomeTransferReq`,
`HomeKickPlayerReq`, `HomeChangeBgmReq`, `HomePlantWeedReq`, `HomeGetFishFarmingInfoReq`,
`HomeUpdatePictureFrameInfoReq`, `HomeGetBasicInfoReq` (7.2 28172, 009: official
`onHomeGetBasicInfoReq`, no reply, `HomeBasicInfoNotify` to the asker in a home world and
nothing outside one), `HomeAvatarSummonEventReq` (7.2 25293, recovered from the 7.2 client) and
`HomeAvatarSummonFinishReq` (2982), both in `summon.rs`.
`HomeEditCustomFurnitureReq` (2609) is the seam's, with the owner's item counts. `HomePlantInfoReq`
is not in the maintainer-supplied 7.2 version
dump (only its response is) and was not found in the 7.2 client, so it has no command id to
register. `HomeGetGroupRecordReq` (26657) and `HomeClearGroupRecordReq` (25578) were recovered
from the 7.2 client (009); `handlers.rs` answers both from `records.rs`. `HomeGetOnlineStatusReq` is not in the
7.2 version dump either; its 7.2 cmd id, 3385, was recovered from the 7.2 client (009, and below,
11-27 entry). Handled by 032 with this crate:
the four transactions above and `HomeSceneInitFinishReq` (the seam handler below).
`TryEnterHomeReq` is 075's (it pushes `EnterHome`, executed by 033);
`PlayerApplyEnterHomeResultReq` is 033's; `JoinHomeWorldFailNotify` is sent by 033's login when a
home transfer falls back. Sent here: `HomeComfortInfoNotify`,
`HomeMarkPointNotify`, `HomePreChangeEditModeNotify`, `HomeChangeBgmNotify`, `HomePlantInfoNotify`,
`HomePlantFieldNotify`, `HomeFishFarmingInfoNotify`, `HomeScenePointFishFarmingInfoNotify`,
`HomePictureFrameInfoNotify`, `HomeCustomFurnitureInfoNotify`, `HomeAvatarSummonAllEventNotify`
(2245), `OtherPlayerEnterHomeNotify`,
`PlayerQuitFromHomeNotify`, home gallery settle notifies, and `HomeBasicInfoNotify`
(`root::notify_basic_info`, official `Home::notifyHomeBasicInfo`: module, room, edit mode, level
and exp, owner card, limited shop info, every input a home world component). `add_home_exp` sends
it to everyone in the home when the exp or level changes, as official `HomeBasicComp::addExp` and
`levelUp`; the seam sends it on every home scene entry and after a room change.

Orderings (official `Home::notifyAllDataToPlayer` then `notifyHomeDataAftereSceneInitFinish`): on
entering a home scene, `HomeBasicInfoNotify`, `HomeComfortInfoNotify`, the limited shop info
(`shop.rs`); after `HomeSceneInitFinishReq`, companion and reward event data (075), the running
summon events (`summon.rs`, only when any is kept), plant field data, fish data, `HomeMarkPointNotify`, custom furniture, picture frames, blueprint info (075),
then `HomeSceneInitFinishRsp`. The seam's handler for `HomeSceneInitFinishReq` calls this crate's
`notify_after_init` and 075's in that interleaved order. `comfort::info_notify` builds
`HomeComfortInfoNotify` for the seam (every module: the exterior's block comfort in block order and
the room's comfort). `notify_after_init(world, uid)` sends `HomeAvatarSummonAllEventNotify` (when any event is
kept), `HomePlantInfoNotify`,
`HomeFishFarmingInfoNotify`, `HomeScenePointFishFarmingInfoNotify`, `HomeMarkPointNotify`
(`marks.rs`), `HomeCustomFurnitureInfoNotify`, then `HomePictureFrameInfoNotify`.

## Data

| Table | Use | 7.2 |
|---|---|---|
| `HomeworldModuleExcelConfigData` | modules, scenes | present (8) |
| `BinOutput/HomeworldDefaultSave` | first arrangement per scene | present (14 files) |
| `HomeWorldFurnitureExcelConfigData` | ids, comfort, cost, surface type | present (2,541) |
| `HomeWorldNPCExcelConfigData` | companions | present |
| `HomeworldAnimalExcelConfigData` | animals | present; some fields obfuscated |
| `HomeworldLevelExcelConfigData` | djinn gadget, block and npc limits | present |
| `HomeWorldPlantExcelConfigData`, `HomeWorldFarmFieldExcelConfigData` | plants | present |
| `HomeWorldServerGadgetExcelConfigData` | server gadgets | present; fields obfuscated, blocked |
| `HomeWorldAreaComfortExcelConfigData` | block `maxComfort`, `highLoadLimit` (`JABJNJJJIGA`) | present (81) |
| `HomeWorldFurnitureExcelConfigData` `cost`, `discountCost`, `comfort` | load cost, comfort | present |
| `HomeWorldFurnitureExcelConfigData` `roomSceneID`, `arrangeLimit` | main house room (validation step 4, apply), arrange limit (step 7) | present (7 house rows, 60 limited rows) |
| `HomeworldLevelExcelConfigData` `exp`, `comfortPointLimit` | trust rank, module comfort cap | present |
| `HomeworldLevelExcelConfigData` `MOJLHFEFMBB` | `deployNpcCount`, companions per module (validation step 9) | present, obfuscated; named through 018's map |
| `HomeWorldLimitShopExcelConfigData` | limited shop goods (`poolID`, `weight`, `buyLimit`, `cond`, `costItems`) | present (65) |
| `HomeWorldLeastShopExcelConfigData` | goods count per pool and home level | absent; recovered from the 7.2 client into the pack, else the `HomeShopPools` resource from `game.home.limited_shop_pools` |
| `ConstValueExcelConfigData` `CONST_VALUE_HOME_WEEKEND_DJINN_PARAM` | shop window | present |
| `ConstValueExcelConfigData` `CONST_VALUE_HOME_CD_LIMIT` | edit cooldowns | present (10, 10) |
| `ConfigHomeBlock` | persistent check (step 3) | present: the blocks of `BinOutput/HomeworldDefaultSave`, the client's copy of official `scene<N>_home_config.json` |
| `BinOutput/HomeFurniture/Fishpond/Fishpond.json` `maxFishCount`, `fishBornPosList` | pond capacity, fish born points | present from pack format 2.11 (2 ponds, the position named `eulerAngles`); `Fishtank.json` unreadable in the 7.2 dump |
| `BinOutput/HomeFurniture/Fishtank/Fishtank.json` `maxFishCount`, `waterHeight`, `fishScale`, `initialPose`, `fishBornPosMap` | tank capacity, tank fish born points and `FishtankFishInfo` | unreadable in the 7.2 dump; the pack carries official 3.4's 373602 whole and 373604's capacity alone (the wiki's three) |
| `BinOutput/Scene/Point/scene<N>_point.json` `ConfigFishpondScenePoint` | scene point capacity and fish born points | present (scenes 2005 and 2006, one each) |
| `HomeWorldRaiseFishExcelConfigData` `HKBEDFHPPID`, `BHGPIELAGNI` | pond type, the fish types it takes | present (3), obfuscated, read by key (post-3.4 table) |
| `HomeWorldFurnitureExcelConfigData` `furnitureGadgetID` | custom furniture root gadget (the first) | present |
| `CusmtomGadgetSlotExcelConfigData` (sic) | custom slots: optional, pass and default parts, necessary | present (90); the two part lists named the other way round, 018 |
| `CusmtomGadgetConfigIdExcelConfigData` (sic) | a part's gadget and item | present (299) |
| `BinOutput/Gadget` `misc.customGadgetNode.slotMap` | a custom gadget's slots | present (39 configs) |
| `ConstValueExcelConfigData` `CONST_VALUE_CUSTOM_GADGET_PARTS_MAX_NUM` | nodes per tree | present (20) |
| `HomeWorldBgmExcelConfigData` `bgmID`, `isDefaultUnlock` | the realm music check (`bgm.rs`) | present (232, 6 default); the room and exterior usable flags as `HLMIJBGKOCO` and `NKMBDGCHEMA` (client recovery above) |
| `HomeWorldExtraFurnitureExcelConfigData` `ICAAMNNDCNM` | a teleport point's offset and yaw | present (one teleport row, 373501: `0, 0, 2, 45`) |
| home scene Lua (`scene2001` ...) | home groups | 7.1-era set; check coverage in 018 |

## Tests

Unit tests:

- `validate.rs`: `an_arrangement_for_another_module_scene_is_refused`,
  `deploying_into_a_locked_block_is_refused`,
  `changing_a_persistent_furnitures_surface_type_is_refused`,
  `the_persistent_check_compares_with_the_default_save_not_the_current_layout`,
  `a_persistent_piece_unknown_to_the_furniture_table_is_refused`,
  `an_exterior_without_a_main_house_is_refused`, `an_exterior_gaining_a_door_is_refused`,
  `a_room_keeps_its_default_saves_door_count`,
  `a_door_or_stair_swapped_for_other_furniture_is_refused`,
  `a_room_with_a_main_house_is_refused`, `the_main_house_must_be_deployed_exactly_once`,
  `an_unknown_furniture_id_is_refused`, `duplicate_guids_are_refused`,
  `a_guid_of_zero_is_accepted`, `a_field_placed_with_its_deployed_piece_passes`,
  `a_field_without_its_deployed_piece_is_refused`,
  `a_field_with_other_than_its_slot_count_of_sub_fields_is_refused`,
  `using_more_furniture_than_owned_across_the_module_is_refused`,
  `moving_furniture_between_scenes_of_one_module_counts_once`,
  `a_companions_furniture_needs_no_owned_item`,
  `furniture_in_a_room_not_chosen_does_not_count`,
  `the_furniture_needed_counts_the_main_house_once`,
  `a_main_house_that_opens_no_home_room_is_refused`,
  `another_house_piece_may_become_the_main_house`,
  `more_copies_than_the_arrange_limit_across_the_live_scenes_are_refused`,
  `the_arrange_limit_is_checked_before_ownership`,
  `fish_and_custom_node_pieces_cannot_be_arranged`,
  `a_companion_needs_its_furniture_in_its_own_block`,
  `a_locked_suite_is_refused`, `a_saved_tune_in_a_scene_without_a_music_furnishing_is_refused`,
  `a_saved_tune_must_be_unlocked_and_passes_once_it_is`,
  `a_locked_suite_is_refused_before_a_saved_tune`, `placing_one_companion_twice_is_refused`,
  `more_companions_than_deploy_npc_count_are_refused`,
  `companions_with_the_home_avatar_state_closed_are_refused`,
  `animals_must_number_their_deployed_pieces`,
  `the_first_failing_check_decides_the_retcode`.
- `comfort.rs`: `block_comfort_is_capped_at_the_area_max`,
  `a_door_id_counts_once_per_scene`, `a_locked_block_adds_no_comfort`,
  `module_comfort_is_capped_by_the_home_level`, `client_comfort_values_are_ignored`,
  `the_comfort_notify_lists_each_module_with_its_blocks_and_room`.
- `validate.rs` (load cost): `a_repeated_piece_costs_its_discount_cost`,
  `a_block_over_its_high_load_limit_is_refused`, `positions_are_accepted_without_block_config`.
- `validate.rs` (groups): `a_unit_on_the_rim_of_the_configs_cylinder_passes`,
  `a_unit_past_the_radius_or_the_height_is_refused`,
  `a_config_without_radius_and_height_skips_the_size_check`,
  `a_group_its_config_has_no_group_for_in_this_scene_is_refused`,
  `units_other_than_the_configs_are_refused`, `the_same_group_piece_twice_in_a_block_is_refused`,
  `a_unit_off_the_number_line_is_a_pos_rot_error`,
  `a_group_whose_root_index_is_past_the_deployed_pieces_is_refused`,
  `a_placed_piece_off_the_number_line_is_refused_before_any_count`,
  `a_group_on_a_piece_that_is_not_group_furniture_is_refused`,
  `a_group_piece_without_a_config_still_has_its_units_posed_and_its_piece_unique`,
  `an_earlier_block_s_duplicate_guid_is_found_before_a_later_block_s_bad_pose`,
  `an_overloaded_block_is_refused_before_the_furniture_counts`.
- `root.rs`: `home_exp_levels_up_through_the_level_table`, `home_exp_stops_at_the_last_level`,
  `exp_for_an_unloaded_home_is_dropped_with_a_warning`,
  `exp_that_changes_nothing_emits_no_level_event`,
  `a_level_up_reports_each_module_whose_comfort_moved`.
- `arrangement.rs`: `a_client_arrangement_round_trips_except_comfort`,
  `arrange_counts_take_each_door_and_stair_id_once_and_every_placed_piece`,
  `applying_keeps_block_unlocks_and_the_clients_version`,
  `a_new_main_house_swaps_the_live_room_for_its_own`.
- `plant.rs`: `a_seed_sprouts_after_sprout_time`, `a_sprout_is_ready_after_grow_time`,
  `growth_continues_while_the_home_is_unloaded`, `moving_a_field_keeps_its_crops`,
  `removing_a_field_drops_its_crops`, `sowing_a_non_empty_sub_field_is_refused`,
  `a_new_field_takes_its_sub_fields_from_the_slot_count`.
- `plant.rs` (crops): `a_bundle_crop_keeps_every_point_with_a_type`,
  `a_crop_without_a_bundle_or_its_row_keeps_index_zero`,
  `the_next_change_is_the_sprout_then_the_ripe_time`,
  `sowing_fills_the_gathers_of_the_picked_crop`.
- `crops.rs`: `a_sprouting_sub_field_shows_its_sprout_gadget`,
  `a_ripe_bundle_shows_its_base_and_a_gadget_per_point_left`,
  `a_respawn_brings_the_scenes_crops_back`, `a_respawn_drops_the_crops_of_a_removed_field`,
  `the_crop_timer_swaps_the_sprout_for_the_crop_and_tells_the_home`,
  `a_harvest_takes_one_point_and_reports_the_field_and_gather`,
  `harvesting_the_last_point_clears_the_sub_field_and_its_gadgets`,
  `a_gather_of_another_gadget_changes_no_crop`, `weeding_takes_the_crop_away`.
- `persist.rs` (crops): `an_old_save_without_gathers_left_refills_them`.
- `persist.rs` (groups): `a_stored_group_without_its_configs_units_is_dropped_with_its_piece`.
- `arrangement.rs` (groups): `removing_a_deployed_piece_renumbers_the_blocks_indexes`,
  `a_group_short_of_its_configs_units_is_dropped_with_its_piece`,
  `a_group_without_a_config_or_with_its_units_is_kept`.
- `edit.rs` (no change save): `a_no_change_save_restarts_the_update_cooldown`,
  `a_no_change_save_outside_edit_mode_is_refused`,
  `a_no_change_save_inside_the_update_cooldown_is_refused`,
  `a_no_change_save_of_another_scene_is_refused`.
- `handlers.rs` (group records): `a_group_record_request_outside_a_home_world_is_refused`,
  `a_home_answers_no_group_record_of_type_none`, `a_get_answers_the_groups_record_and_type`,
  `only_the_owner_clears_a_group_record`.
- `records.rs`: `a_group_player_is_the_cards_uid_name_level_picture_and_ids`,
  `a_stake_play_lists_each_listed_player_standing_in_the_scene_once`,
  `a_new_stake_play_goes_first_and_the_oldest_past_the_limit_goes`,
  `a_stake_play_outside_a_home_scene_or_with_nobody_listed_present_is_refused`,
  `a_group_no_piece_gives_a_record_type_keeps_no_record`,
  `five_engaged_players_are_refused_and_leave_the_new_record_empty`,
  `a_racing_run_goes_before_the_first_slower_one_and_ranks_new_unless_the_player_is_ahead`,
  `a_balloon_run_ties_after_the_equal_score`,
  `a_seek_round_goes_first_and_needs_one_to_four_players`,
  `a_run_on_a_group_keeping_another_kind_is_refused`.
- `galleries.rs`: `a_home_gallery_sends_its_events_to_the_group_its_piece_names_in_the_scene`,
  `a_home_gallery_whose_piece_names_no_group_in_the_scene_cannot_start`,
  `a_racing_win_records_the_winners_time_and_settles_with_its_rank`,
  `a_racing_stop_other_than_a_lua_success_settles_unranked_and_records_nothing`,
  `a_lua_success_without_a_winner_sends_no_settle`,
  `balloon_hits_add_up_and_a_time_up_records_the_starters_run`,
  `a_balloon_update_without_a_score_is_refused`,
  `a_seek_round_lists_the_players_highest_first_and_a_time_up_records_it`,
  `a_seek_score_for_someone_outside_the_gallery_is_refused`,
  `a_player_entering_a_started_home_gallery_they_are_not_in_is_told`,
  `a_guest_leaving_a_running_home_gallery_drops_out_and_is_told_it_stopped`,
  `the_starter_leaving_keeps_their_place_and_is_told_nothing_here`.
- `arrangement.rs` (record clear):
  `applying_drops_the_record_of_a_group_whose_root_piece_changed_guid`.
- `groups.rs`: `a_group_piece_names_its_scenes_group_centred_on_the_root`,
  `each_named_virtual_piece_poses_its_member`, `a_virtual_piece_the_config_does_not_name_is_left_out`,
  `a_root_index_past_the_deployed_pieces_names_no_group`,
  `a_piece_without_a_config_or_a_group_for_this_scene_names_no_group`,
  `a_block_centre_moves_and_turns_the_poses`,
  `the_record_type_is_the_naming_pieces_and_none_for_an_unknown_group`,
  `a_group_moves_when_its_root_piece_leaves_or_changes_guid`.
- `visitors.rs`: `visitors_may_not_edit_or_sow`, `visitors_may_not_harvest`,
  `admission_refuses_a_fifth_player`, `admission_keeps_a_slot_for_an_absent_owner`,
  `the_owner_and_allowed_visitors_always_pass_capacity`,
  `an_entering_player_counts_once_toward_capacity`, `admission_refuses_entry_during_edit_mode`.
- `shop.rs`: `the_shop_refreshes_once_per_period_after_the_open_time`,
  `shop_time_puts_the_close_in_the_next_week`, `a_now_past_the_close_moves_the_window_a_week_on`,
  `a_roll_picks_the_pool_count_without_repeating_recorded_goods`,
  `a_short_pool_fills_from_the_whole_pool_and_clears_its_record`,
  `pool_rows_reads_the_config_pools_only_when_the_pack_has_no_rows`,
  `buying_past_the_buy_limit_across_buyers_is_refused`,
  `a_goods_quest_cond_not_finished_refuses_the_buy`,
  `a_visitor_cannot_buy_before_the_guest_open_time`,
  `the_merchant_spot_is_rerolled_when_its_position_is_gone`,
  `a_buy_count_that_overflows_is_refused`, `a_buy_notifies_the_other_players_of_the_goods`,
  `the_shop_timer_fires_at_each_close_and_open`, `a_buy_of_nothing_is_refused`,
  `a_module_chosen_or_changed_while_open_has_its_merchant_at_once`,
  `a_missing_copy_spot_rolls_one_and_hands_it_back`,
  `a_stale_copy_spot_rerolls_with_the_new_weeks_refresh`,
  `a_fresh_copy_spot_is_kept_without_a_roll`, `a_copy_without_a_realm_rolls_nothing`,
  `the_outside_roll_stays_among_the_unlocked_blocks_spots`,
  `a_spot_pose_is_read_from_the_scenes_default_save`,
  `the_shop_info_in_the_home_carries_the_merchant_spot_outside_the_window`,
  `a_save_without_weekend_djinn_spots_still_rolls_the_configs_spot`.
- `edit.rs`: `edit_mode_is_refused_with_visitors`, `an_update_outside_edit_mode_is_refused`,
  `a_second_update_inside_the_cooldown_is_refused`, `cooldowns_come_from_the_home_cd_constant`.
- `persist.rs`: `every_home_tag_round_trips` (the fish tag too),
  `a_first_visit_creates_the_default_arrangement`.
- `fish.rs`: `every_pond_type_piece_of_the_module_is_a_pond_and_new_ones_start_empty`,
  `a_pond_keeps_its_fish_a_swapped_piece_empties_and_a_removed_one_goes`,
  `the_owner_may_fill_a_pond_and_needs_the_fish_of_every_other_pond_too`,
  `a_fish_update_is_refused_in_check_order`,
  `an_applied_update_fills_the_pond_and_the_notify_lists_every_pond`,
  `a_new_layout_drops_a_removed_ponds_fish_and_tells_the_owner`; 017's
  `the_fishpond_file_reads_each_ponds_capacity_by_furniture_id`,
  `a_raise_fish_row_reads_its_pond_type_and_fish_types`. The fish update through the seam, the
  fish notifies and the safe point transfer are in-game checks.
- `module.rs`: `changing_to_a_module_missing_from_home_unlocks_is_refused`,
  `default_guids_are_unique_across_the_module`,
  `changing_module_despawns_the_old_scenes_it_does_not_reuse`,
  `an_old_scene_goes_when_its_last_player_leaves_it`,
  `a_room_change_replaces_the_old_room_with_the_new_ones_default`.
- `scenes.rs`: `a_teleport_point_lands_past_its_block_centre_by_its_turned_offset_and_yaw`,
  `only_the_open_blocks_teleport_points_are_transfer_points`,
  `a_teleport_point_without_an_offset_row_sends_to_its_own_pose`,
  `a_transfer_point_is_found_in_the_other_live_scene_and_no_other_piece_is_one`.
- `bgm.rs`: `no_music_is_always_usable_even_without_a_music_box`,
  `a_scene_without_a_music_box_is_refused_any_music`, `music_missing_from_the_table_is_refused`,
  `locked_music_needs_its_unlock_and_default_music_is_open_to_all`,
  `the_owner_sets_the_music_of_their_scene_and_its_players_are_told`,
  `a_visitor_and_an_owner_in_edit_mode_are_refused`,
  `a_request_outside_a_home_is_refused_as_not_in_a_home_world`. The music heard by the scene's
  players and the landing at a teleport point are in-game checks (`docs/CATALOGUE.md` HOM-34,
  HOM-102).
- `custom_tree.rs`: `a_tree_counts_its_parts_but_not_a_slots_default`,
  `a_pass_part_is_counted_apart_from_the_needed_ones`,
  `a_custom_gadget_part_has_its_own_slots_checked`, `an_empty_necessary_slot_is_refused`,
  `a_part_outside_its_slots_optional_list_is_refused`,
  `a_node_in_a_slot_the_gadget_lacks_or_filled_twice_is_refused`,
  `a_parent_index_naming_a_later_node_is_refused`, `more_parts_than_the_limit_are_refused`.
- `frames.rs` (custom furniture): `custom_pieces_follow_the_arrangement_and_a_new_one_starts_empty`,
  `only_the_owner_edits_a_known_piece_with_a_valid_tree`,
  `an_edit_is_stored_and_the_home_told_the_piece_and_the_part_counts`,
  `a_part_the_owner_lacks_goes_with_everything_under_it`,
  `a_repair_keeps_the_parts_the_owner_still_has_and_renumbers_their_parents`,
  `a_restored_tree_the_data_no_longer_allows_is_emptied`.
- `handlers.rs`:
  `after_init_sends_plants_pond_and_scene_point_fish_marks_custom_furniture_then_frames`,
  `a_kick_outside_a_home_world_is_refused`.
- `summon.rs`: `a_companion_placed_with_its_suite_finds_its_summon_row_not_the_reward_row`,
  `a_summon_of_a_companion_not_placed_in_the_realm_is_refused`,
  `a_summon_to_a_suite_not_placed_in_the_realm_is_refused`,
  `a_suite_the_companion_has_no_summon_row_for_is_refused`,
  `a_companion_and_suite_in_any_scene_of_the_realm_count`,
  `a_new_summon_ends_the_running_one_of_the_same_companion_or_guid`,
  `finishing_ends_the_event_once_and_an_unknown_id_changes_nothing`,
  `an_event_past_its_end_is_dropped_from_the_running_list`,
  `a_summon_starts_the_rows_event_and_tells_everyone_in_the_home`,
  `a_visitors_summon_is_refused_and_changes_nothing`,
  `a_finish_ends_the_event_and_tells_everyone_even_for_an_unknown_id`,
  `a_visitors_finish_succeeds_and_leaves_the_owners_event_running`,
  `both_requests_outside_a_home_world_are_refused`,
  `clearing_ends_every_event_and_sends_the_empty_list_to_everyone`,
  `the_init_notify_sends_the_running_events_to_the_asker_only_when_any_is_kept`.
- `visitors.rs` (world test): `visitors_stay_when_the_owner_logs_out`,
  `the_owner_leaving_ends_edit_mode_and_refreshes_the_card`,
  `the_owner_leaving_asks_for_a_save_and_a_visitor_leaving_does_not` (and 033's
  `the_owner_leaving_saves_a_changed_home_without_waiting_for_the_timer`),
  `a_visitors_first_home_scene_is_announced_to_the_owner_once`,
  `a_visitor_leaving_the_home_is_announced_to_the_owner`,
  `a_world_enter_tells_everyone_in_the_home_who_is_here_and_a_room_move_does_not`.

In-game checks live in `docs/CATALOGUE.md` (11, Serenitea Pot) under the feature each proves:

- `module.rs`: HOM-4, HOM-18.
- `edit.rs`: HOM-24.
- `validate.rs`: HOM-25.
- `arrangement.rs`: HOM-20.
- `scenes.rs`: HOM-19.
- `spawn.rs`: HOM-43.
- `frames.rs`: HOM-59.
- `plant.rs`: HOM-47, HOM-48.
- `visitors.rs`: HOM-68, HOM-69, HOM-70.
- `shop.rs`: HOM-60, HOM-62.
- `root.rs`: HOM-35.
- `comfort.rs`: HOM-29.
- `galleries.rs`: HOM-81.

## References

- hk4e-sources: `gameserver/src/home/home.cpp` (`notifyAllDataToPlayer`,
  `notifyHomeDataAftereSceneInitFinish`, `onUpdateArrangementInfo`, `changeEditMode`),
  `home/home_mgr.cpp`, `home/home_session.cpp`, `home/home_scene_comp.cpp`,
  `home/home_basic_comp.cpp` (`addExp`, `levelUp`, `toBin`), `home/home_module_data.cpp`
  (`HomeBlockData::checkValid`, `checkLoadCost`, `onDataChanged` and its scene and module
  counterparts for comfort, `HomeSceneArrangementData::checkValid`, `updateSceneGroups`),
  `home/home.cpp` (`onOwnerPlayerLeave`, `isInEditModeCD`, `isInUpdateArrangementCD`),
  `handler/player_home_handler.cpp` (`getBlockLoadCost`), `gadget/home_gather_comp.cpp`
  (`interactCheck`), `player/home/furniture_make.cpp` (`addHomeExp`),
  `home/home_plant/home_plant_field.cpp`, `home/home_fish_farming/`, `home/home_custom_furniture/`,
  `home/home_picture_frame/`, `home/home_group/`, `home/home_blueprint/`,
  `gameserver/src/scene/home_world.cpp` (`getMaxPlayerCount`, `kickPlayer`, `changeRoomScene`,
  `canTryEnter`, `getPlayerCountAllState`, `playerLeave`), `home/home_limited_shop_comp.cpp`
  (`checkRefreshTime`, `refreshShopGoods`, `isOpen`, `buyGoods`, `getWeekendDjinnInfo`,
  `checkDjinnInfo`, and `HomeLimitedShopCommon::getShopTime`, `randomDjinnPos`),
  `hk4e_data/src/txt_data_manual/HomeWorldExcelConfig.cpp` (`findGoodsPoolInfo`,
  `rewriteLimitedShopExcelConfig`), `handler/player_home_handler.cpp` (`checkArrangementData`:
  `deploy_npc_count`), `scene/home_world_scene.cpp`, `scene/home_room_scene.cpp`,
  `scene/scene_home_comp.cpp` (animals, plants, fish, server gadgets),
  `scene/scene_home_block_group_comp.cpp`, `scene/scene_gallery/base_home_gallery.cpp`,
  `gameserver/src/player/home/player_home_comp.cpp` (the player half), `hk4e_proto` server
  `bin.home` (`HomeDataBin` and its per-comp bins).
- Grasscutter: `src/main/java/emu/grasscutter/game/home/GameHome.java`, `HomeWorld.java`,
  `HomeSceneItem.java`, `HomeBlockItem.java`, `HomeModuleManager.java`,
  `HomeWorldMPSystem.java`, `server/packet/recv/HandlerHomeUpdateArrangementInfoReq.java` (no
  validation: what not to copy).
- AstaPS: `src/main/java/emu/grasscutter/game/home/`.
- AstaPS-Resource: `ExcelBinOutput/HomeWorldLeastShopExcelConfigData.json` (the pool count
  fallback).
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_home.proto`, `retcode.proto` (the `HOME_*`
  codes), `define.proto` (`FriendEnterHomeOption`).
- animegamedata2: `ExcelBinOutput/HomeworldModuleExcelConfigData.json`,
  `HomeWorldFurnitureExcelConfigData.json`, `HomeWorldPlantExcelConfigData.json`,
  `BinOutput/HomeworldDefaultSave/`.

## Tasks

- [x] Crate skeleton, `PLUGIN` depending on world-play; add to `crates/INDEX.md`.
- [x] 017 rows for the home tables (`excel/home.rs`) and `HomeTables`.
- [x] `arrangement.rs`: round-trip tests, then the stored form and conversions.
- [x] `validate.rs` and `comfort.rs`: the test list red, then the checks in order.
- [x] `root.rs`, `module.rs`, `persist.rs`: first visit from default saves, restore, tag tests.
- [x] `scenes.rs`: live scenes, jump and transfer handlers (needs 039 and 041).
- [x] `edit.rs`: edit mode, cooldowns and the world half of the arrangement update check.
- [x] The seam transaction for arrangement updates with 075.
- [x] `spawn.rs`.
- [x] `groups.rs`: the configs load (017's `furniture_groups`); world-group loads a home scene's
  groups from the home group set with official's `overrideGroupParam` poses; tests first.
- [x] Official `pos_follow_config_id_map` for home groups (racing and seek groups' following
  members), built on the candidate key `follow_entity` until 079 "Home group follow members"
  confirms it (Progress 11-30-2026 05:34:56).
- [x] Validation step 6's group checks against `HomeGroupConfig`.
- [x] Integration Q review fixes: a group root index out of range refused before any config
  lookup, and step 5's pose check on every placed piece; tests first.
- [x] Integration R review fixes: step 5 block by block in official order, the group checks the
  loaded excel allows without a config (duplicate root, `GroupFurnitrue` type, unit poses).
- [x] `visitors.rs`: `admission` for 033's call (`allowed` from `AllowedGuests`).
- [x] 033's admission call.
- [x] `shop.rs`: tests, then `HomeShopPools`, `pool_rows`, refresh, spot and the three crossings;
  the 7.2 pack carries `HomeWorldLeastShopExcelConfigData`.
- [x] Tell 075 to build `HomeSnapshot` from `HomeArrangementChanged` and `HomeComfortChanged`
  instead of `HomeArrangementSaved`, that trust rank level and exp live here (`AddHomeExp`,
  `HomeLevelChanged`), and that the limited shop publishes `HomeShopRefreshed`.
- [x] Recover `ConfigHomeBlock`: it is a block of official `scene<N>_home_config.json`, which the
  client ships as `HomeworldDefaultSave`; official checks no bounds, so the old step 10 is gone and
  step 3 compares with the default save (Progress 11-24-2026 08:36).
- [x] `plant.rs`: sub field status, sow check and apply, weed, fields following the arrangement.
- [x] Plant sprout and gather gadgets, the growth timer and harvest on `Gathered`.
- [x] The sow transaction in 032.
- [x] `fish.rs`: ponds, `HomeUpdateFishFarmingInfoReq` through the seam, the notifies, the
  `world-home/fish` save; pond capacities from the pack's `Fishpond.json` (format 2.11).
- [x] Fish monsters in live ponds (official `refreshHomeFishMonster` with `fishBornPosList`).
- [x] Fish tank capacities (373602, 373604) from the pack's `Fishtank.json`; the pack still
  lacks the file (Progress 11-30-2026 05:25:28).
- [x] Fish tank monsters (official `fillHomeFishtankMonsterInfo`) with their `FishtankFishInfo`;
  373604 spawns none until its born map is recovered (Progress 12-03-2026 06:09:42).
- [x] Scene point fish: a loader for the fishpond scene points, then
  `HomeUpdateScenePointFishFarmingInfoReq` (22050, 6433) and its notify (2070).
- [x] `HomeGetFishFarmingInfoReq`: no command id in base or 7.2, and none needed: the 7.2 client
  handles no `HomeGetFishFarmingInfoRsp` (HOM-57, Progress 11-30-2026 05:17:21).
  `HomeUpdateFishFarmingInfoRsp` is 7.2 21303 and sent (Progress 11-28-2026 00:32:02).
- [x] `frames.rs`: picture frames.
- [x] Custom furniture in `frames.rs`.
- [x] A guest leaving the scene drops out of a running home gallery and is told it stopped
  (official `BaseHomeGallery::onPlayerLeaveScene`); tests first.
- [x] `SceneGalleryHomeSeekFurnitureInfo`'s `cur_tide_left_num` and `cur_tide_total_num`: tell the
  7.2 client's uint32s at 6 and 14 apart. Settled by a runtime read: the seek text the client
  builds (0x151F53430) reads "Remaining: {6}/{14}", so 6 is the left count and 14 the total; the
  v72 codec carries both (HOM-81, Progress 12-03-2026).
- [x] `records.rs`: `HomeGroupRecords` with the stake record, its `world-home/group-record` save
  part, the players' `HomeGroupPlayerInfo` and `UpdateStakeHomePlayRecord` in 053's
  `open-shen-script-world-home`; tests first.
- [x] `galleries.rs` on 051's base: the racing, balloon and seek kinds with their records and
  settle notifies, 017's `groupFurnitureId`, `StartHomeGallery`; tests first.
- [x] The record clear on a save that changes or drops a group's root piece (official
  `onHomeUpdateArrangementInfoReq`); tests first.
- [x] `HomeGetGroupRecordReq` answers the group's record and `HomeClearGroupRecordReq` drops it;
  tests first.
- [x] `HomeGetGroupRecordReq` and `HomeClearGroupRecordReq`: recover their command ids from the
  7.2 client (the 7.2 version dump has only the responses).
- [x] `HomePlantInfoReq`: no 7.2 command id, and none needed: the 7.2 client handles no
  `HomePlantInfoRsp` (HOM-51, Progress 11-30-2026 05:17:21).
- [x] `HomeGetGroupRecordReq` and `HomeClearGroupRecordReq` handlers, answering no record until
  `galleries.rs`.
- [x] The safe point transfer: the exterior's scene script born pose, as official.
- [x] `HomeMarkPointNotify` in the home (`marks.rs`): after `HomeSceneInitFinishReq` and an
  applied save, deployed pieces moved by the block centre, teleport points by their offset.
- [x] `HomeMarkPointNotify` outside the home (official `PlayerHomeComp::sendHomeMarkPointNotify`
  on login and when the owner leaves), from the notify kept in 075's snapshot.
- [x] A placed companion's costume change: in the own home the module's copies dressed,
  `HomeAvatarCostumeChangeNotify` and `HomeMarkPointNotify` to everyone in the home; in another
  home the kept map dressed and sent to the player (075's `on_companion_costume`); tests first.
- [x] Official `updateAllHomeAvatarCostumeInfo`: on the owner's `HomeSceneInitFinishReq`, an
  applied save and an accepted realm change, the current module's companions wear their
  avatars' worn costumes (`module::dress_companions`, the seam's `dress_companions`); tests first.
- [x] `HomeGetBasicInfoReq` (28172) answered with `HomeBasicInfoNotify` to the asker; test first.
- [x] Companion summon events (`summon.rs`): `HomeAvatarSummonEventReq` (map its 7.2 id first),
  `HomeAvatarSummonFinishReq`, the clear on a save or realm change, the init notify; tests first.
- [x] `HomeChangeBgmReq` handler (`bgm.rs`): official's checks, the scene's `bgm_id` stored,
  `HomeChangeBgmNotify` to the scene's players; tests first.
- [x] The music's room and exterior usability (9795): client recovery of the two 7.2 keys.
- [x] The music check on a saved arrangement (official `checkArrangementData`), the seam passing
  the owner's unlocked bgms; tests first.
- [x] `HomeTransferReq` by guid to the transfer map's point (block centre, offset, yaw), as
  official; tests first.
- [x] A save when the owner leaves the home: `HomeOwnerLeft`, saved by 033's home save.
- [x] `INDEX.md` with in-game items; full gate.
- [x] A 7.2 save listing only some blocks: the rest kept as they are (step 2); tests first.
- [x] The merchant spot rolled outside the home (human decision, "Limited shop"):
  `owner_shop_info` rolls a missing or stale spot and hands it back for 075's
  `shop::on_spot_rolled`; tests first.
- [x] Both merchant spot rolls on official's uid, module and week seed, and a new week's refresh
  dropping the stored spots; test
  `the_home_and_the_menu_outside_it_roll_the_same_merchant_spot`.
- [x] Leaving the room lands at the main house (human, `HomeSceneConfig`, on by default); tests
  first.

## Open questions

None.

## Progress

- [11-18-2026] (18:10:26) Human answer: no home group persistence, as official. `ModuleState`
  loses `groups`, `change_module` no longer snapshots groups, and 046's `GroupSeeds`,
  `snapshot_groups` and `load_instance_groups` are no longer dependencies; doc only, this crate
  has no code yet. 046's world-group code still saves a home scene's groups into seeds when a
  caller attaches them (`load_instance_groups`); left as is, reported.
- [11-18-2026] (18:27:35) Review fixes: the `world-home/scene` payload drops the per module
  seeds, and the groups text says the `SceneBin` in `HomeSceneBin` never carries group state
  because the home `saveGroupToBin` is a no-op.
- [11-19-2026] (21:59:49) Server-side-only data this plan meets is recorded in 079 entry
  `079#server-group-block-and-scene-lua`.
- [11-21-2026] (08:50:26) Built on `feat/world-home`: `excel/home.rs` (with the special furniture
  type) and the crate up to `shop.rs`, `plant.rs` and `frames.rs`. Agent picks: no parent index
  check (official has none, default saves would fail it); leaving edit mode outside it succeeds
  and entering inside it is `HOME_IN_EDIT_MODE`, as official; a merchant spot rolls among the
  unlocked blocks of the live scenes; the home jump uses `TransferReason::TransPoint` until 041
  has a home reason; the safe-point transfer answers `HOME_NOT_SUPPORT`. Skipped: `groups.rs`
  and `galleries.rs` (`079#home-furniture-group-configs`), plant gadgets and harvest (no gather
  row lookup by gather id), fish, custom furniture, `HomeChangeBgmReq`. The 7.2 data has no
  default save for module 8's scene 2008.
- [11-21-2026] (10:22:58) Review fixes on `feat/world-home`: validation follows official
  `checkArrangementData` (piece guids, fields on their deployed pieces and slot counts, doors and
  stairs in every scene, the main house once, ownership over the two live scenes without the
  NPC, suite and Paimon types, animals on their pieces, `HOME_CLIENT_PARAM_INVALID` for guids),
  `arrange_counts` for `HomeArrangementChanged`, module-wide default guids and transfers, the
  client's `tmp_version`, old module scenes despawned, comfort and respawn on a level change, the
  shop timer and merchant respawn, checked buy arithmetic, the goods notify to other players, the
  comfort notify and `notify_after_init`, visitor announcements and the owner's leave, and a kick
  outside a home refused. Agent picks: a transfer looks in the two live scenes only; only the
  door count is compared (official compares no stair count). Not built: `HomePlantInfoReq` and
  the group record requests (no 7.2 command ids), `HomeMarkPointNotify`, the save on the owner's
  leave.
- [11-21-2026] (11:59:46) Second review fixes on `feat/world-home`: the exterior's main house
  must open a home room (`roomSceneID`), and a new main house changes the module's room as
  official `changeRoomScene`; `checkArrangeLimit` (fish and custom node pieces, `arrangeLimit`)
  runs id by id before ownership; each companion needs its furniture piece in its block, and
  animals count persistent pieces too; `spawn_live` checks the merchant spot first, so a home
  started or a module picked in the shop window has its merchant. A zero-count buy was already
  refused; now tested. Agent pick: a new main house that opens the current room resets that room
  to its default save, as official's erase and re-create.
- [11-21-2026] (12:53:23) 075 stage 1 on `feat/feature-home`: `excel/home.rs` gained the level
  row's reward, store caps and craft slot count, comfort level, furniture type, furniture make,
  event and wood rows and the npc row's `talkIDs`; this crate's test harness fills them with
  defaults. The game now registers this plugin under the `world-home` feature and routes
  `HomeArrangementChanged`, `HomeComfortChanged`, `HomeLevelChanged` and `HomeShopRefreshed` to
  075, and 075's first module, unlocks and friend option into a loaded home world.
- [11-21-2026] (13:48:33) 075's first review fixes on `feat/feature-home`: `choose_first_module`
  and `change_module` emit `HomeArrangementChanged` for the new module's live scenes and its
  `HomeComfortChanged`, so the owner's snapshot follows a realm change; `HomeArrangementChanged`
  carries each summon suite's guid; `shop::shop_info` and `goods_infos` serve the seam's
  `HomeBasicInfoNotify` and merchant answers, and `notify_field` is public for the sow
  transaction. `HomeUnlocks` is not saved, so the seam copies the owner's unlocks again when the
  owner enters a home scene.
- [11-21-2026] (14:21:29) 075's second review fixes on `feat/feature-home`: a new main house
  emits `HomeArrangementChanged` for the emptied old room and the new room too;
  `root::basic_info` and `notify_basic_info` moved here from the seam, sent by `add_home_exp` to
  the whole home and by `change_edit_mode` to the owner with the comfort info.
- [11-21-2026] (12:26:53) `HomeGetGroupRecordReq` is 26657 and `HomeClearGroupRecordReq` 25578,
  each with `group_id` at 6, from static analysis of the 7.2 client (009). Nothing is registered:
  no handler exists until `galleries.rs` writes records. `HomePlantInfoReq` stays unmapped; its
  reply 26057 has no client handler or sender to tie a request to.
- [11-21-2026] (21:17:39) On `fix/game-home-follow-ups`: `HomePreChangeEditModeNotify` goes to
  every player in the home, as official `Home::changeEditMode` sends it through `notifyAllPlayer`;
  the basic and comfort notifies stay the owner's. `HomeArrangementChanged` now carries the
  module's room scene, exterior block comfort and room comfort (official `HomeModuleSnapshotBin`)
  for 075's snapshot, and `shop::owner_shop_info` is official `LimitedShop::fillShopInfo` outside
  the home: this week's times and the copied spot's default save pose
  (`findWeekendDjinnPosConfig`), dropped once a newer week has opened (`checkRefreshTime`). Agent
  picks: a missing or stale spot sends no pose instead of official `randomDjinnPos`; outside a home
  the week starts at UTC, as `HomeWeekClock` is only in home worlds. Tests
  `the_pre_change_notify_goes_to_every_player_in_the_home`,
  `each_arrangement_change_carries_the_modules_room_and_comfort_parts` and
  `the_owners_copy_puts_the_merchant_at_its_default_spot_until_the_next_open`, seen failing
  first. Not run in-game.
- [11-21-2026] (22:59:02) Review fixes on `fix/game-home-follow-ups`, after merging main's region
  time zone: `owner_shop_info` reads `HomeWeekClock.timezone`, which 030's preset now inserts in
  every world, so the copy written inside the home and the check outside it start the week in
  the same zone. The pick above that the week starts at UTC outside a home is withdrawn. Tests
  `a_copy_refreshed_inside_the_home_stays_fresh_outside_in_the_same_time_zone` (seen failing with
  UTC outside) and `each_arrangement_change_carries_the_modules_room_and_comfort_parts`, which
  now pins the three events. Not run in-game.
- [11-22-2026] (00:05:12) 033's admission call is built on `feat/game-home-entry`: `judge_entry`
  passes the uids of the home's `AllowedGuests` to `admission`, and `HomeVisitorKicked` sends the
  kicked visitor to its own world. A new home world takes its owner's current realm and trust rank
  (032's `OwnerFacts`), since nothing saves the home yet. `HomeSceneJumpReq` is mapped in 7.2
  (25477, `is_enter_room_scene` at 9); its response still has no 7.2 id. Not run in-game.
- [11-22-2026] (03:26:23) 033's home save is built on `feat/game-home-save`: `start_home` claims
  the home in node, loads it (the newest queued save, else dbgate's row) and runs `restore_home`
  on the new world before the owner's facts and the pending calls, so a realm keeps its layout
  across the 600 s idle unload and a server restart. The root saves with `needs_save` and
  `snapshot` every `home_save_interval_ms` (300 s) and always when the world task stops. The
  owner's facts still build a home that was never saved. Not run in-game.
- [11-22-2026] (04:00:14) Correction to the line above: the owner's facts build any home
  restored with no realm yet, saved or not; a home started without a realm still saves at its
  stop and comes back realm-less.
- [11-22-2026] (19:14:28) On `feat/world-home-rest`: the owner's leave emits `HomeOwnerLeft` and
  033's home save saves a dirty home on it; custom furniture in `frames.rs` with `custom_tree.rs`
  (official `fromData`, `checkCustomTreeInfo`, `onHomeEditCustomFurnitureReq` as a seam handler,
  `checkAndRepaireCustomFurniture`, the scene init notify and the `world-home/custom-furniture`
  tag), with 017's custom slot, config id and gadget slot data. The plan line that custom node ids
  count towards validation step 7 is dropped: official validation does not count them, the repair
  bounds them. Agent picks: the repair runs only on an edit, not after an arrangement update or
  a room change (official also repairs after an update, which only matters when owned counts
  drop); `HomeCustomFurnitureChangeEvent` is not sent (only activities consume it); a clean home
  is not saved on the owner's leave. Not built: plant sprout and gather gadgets and harvest, and
  `fish.rs` (kept out of this branch; `HomePlantSeedReq`, `HomeGetFishFarmingInfoReq` and
  `HomeUpdateFishFarmingInfoRsp` have no 7.2 ids). Not compiled or run in-game yet.
- [11-22-2026] (19:38:22) On `docs/m8-plan-tidy`, docs only: the "tell 075" box is ticked. 075's
  Depends on and `snapshot.rs` design take `HomeArrangementChanged`, `HomeComfortChanged`,
  `HomeLevelChanged`, `HomeShopRefreshed` and this side's `AddHomeExp`, and main's
  `feature-home` has `snapshot::on_arrangement`, `on_comfort`, `on_level` and
  `shop::on_refreshed`.
- [11-22-2026] (12:11:18) The stake record's official rules written under "Home galleries" on
  `feat/script-ugc-home-records`; `HomeGroupRecords` stays unbuilt, so 053's
  `UpdateStakeHomePlayRecord` answers -1 (079 home furniture group configs).
- [11-23-2026] (02:59:37) 053's `open-shen-script-world-home` built and gated on
  `feat/script-ugc-home-records`: `UpdateStakeHomePlayRecord` answers -1 until `HomeGroupRecords`
  and the group to furniture link exist.
- [11-23-2026] (11:13:30) Client recovery batch 5 on `fix/proto-v72-client-recovered-ids-5` (009):
  `HomeEnterEditModeFinishReq` is 7.2 7167 (the home module's sender sets the pending flag the 7570
  reply clears), so its handler can put a 7.2 client in edit mode before an arrangement save;
  `HomePlantSeedReq` is 20900 (`seed_id_list` 10, `index` 3, `field_guid` 9). Not recovered:
  `HomeSceneInitFinishReq` (several empty requests leave the home module; none is tied to the empty
  2648 reply handler); `HomePlantSeedRsp` and `HomeLimitedShopGoodsListReq` were not reached in this
  batch. The in-game checks are recorded in the v72 `INDEX.md`, not run.
- [11-23-2026] (11:40:27) The group configs load from the optional
  `Server/HomeworldGroup/<jsonName>.json` and step 6 checks each block's group pieces against
  them on `feat/resources-home-group-and-fleur-fair-overlays`; `groups.rs` stays unbuilt, as
  loading the home group set with override poses is world-group's. Tests seen failing on a
  `todo!()` stub first; fmt, workspace clippy and workspace tests pass. Both in-game checks
  recorded, not run.
- [11-23-2026] (12:59:14) Client recovery batch 6 on `fix/proto-v72-client-recovered-ids-6` (009):
  `HomeSceneJumpRsp` is 7.2 6728 (`is_enter_room_scene` 7, `retcode` 11), so the jump handler's
  answer reaches a 7.2 client; `HomeTransferReq` is 20057 with `guid` at 11. Its two flags (9 and
  2, named like `TryEnterHomeReq`'s 14 and 2) were not told apart and stay unmapped, so a 7.2
  main house teleport arrives as a guid 0 transfer and answers `HOME_CLIENT_PARAM_INVALID`. Not
  recovered:
  `HomeGetArrangementInfoReq`, `HomeLimitedShopGoodsListReq`, `HomePlantSeedRsp`,
  `HomeSceneInitFinishReq`. The in-game checks are recorded in the v72 `INDEX.md`, not run.
- [11-23-2026] (13:19:56) Client recovery batch 6 (009): `HomeGetArrangementInfoReq` is 7.2 28756
  with `scene_id_list` at 3, so a 7.2 client's edit mode request reaches `on_get_arrangement`
  (reply 8885). The in-game check is recorded in the v72 `INDEX.md`, not run.
- [11-23-2026] (13:56:49) Review fixes on `fix/game-integration-q-review`: step 5 checks every
  placed piece's pose first (551) and step 6 refuses a group whose root index is past the deployed
  pieces (9781) before reading its config. Tests
  `a_placed_piece_off_the_number_line_is_refused_before_any_count` and
  `a_group_whose_root_index_is_past_the_deployed_pieces_is_refused` seen failing on a stub first.
  Gate: fmt, workspace clippy with `-D warnings` and workspace tests pass.
- [11-23-2026] (14:15:39) Client recovery batch 7 (009): the 7.2 `HomeTransferReq` carries
  `is_transfer_to_main_house` at 9 (the map's no-argument sender, as the 6.7 one) and
  `is_transfer_to_safe_point` at 2 (the map's mark sender), so a 7.2 main house teleport now
  reaches `scenes::transfer` as a main house transfer instead of a guid 0 transfer answered
  `HOME_CLIENT_PARAM_INVALID`; a safe point transfer is still `HOME_NOT_SUPPORT`.
  `HomeLimitedShopGoodsListReq` is 7.2 8208 (sent by the shop page for shop 1049) and
  `HomePlantSeedRsp` 25392 with `retcode` at 10, so the limited shop list and the sowing reply
  reach the client. In-game checks recorded in the v72 `INDEX.md`, not run.
- [11-23-2026] (15:40:00) In-game lead's R01 home save refusal (9733), client recovery batch 7
  (009): the 7.2 `HomeBlockArrangementInfo` carries `deploy_furniture_list` at 1 and
  `persistent_furniture_list` at 9, and `HomeSceneArrangementInfo.is_set_born_pos` is 4; all
  three were unmapped, so a 7.2 save reached the server with no placed pieces and no born pose.
  `HomeFurnitureData` and `block_place_pos_list` (1093) were already right; 7.2's
  `HomeBlockPlaceInfo` adds a block id at 3, and the scene adds two vectors (3, 512) and a bool
  (11), none of which base has. The two scene furniture lists at 8 and 10 (`stair_list`,
  `door_list`) were not told apart and stay unmapped, so a room save still drops its stairs and
  doors. The mapping alone does not clear the 9733 of that save: the traced request lists only
  block 1 while the exterior's default save (scene 2001) holds blocks 1 to 4, and `check_blocks`
  refuses any save whose block set differs from the current one with
  `HOME_BLOCK_FURNITURE_LIMIT`. Why the 7.2 client sends one block was not settled (its
  converters copy every block both ways); not changed here. In-game check recorded in the v72
  `INDEX.md`, not run.
- [11-23-2026] (16:12:55) Integration R review fixes on `fix/game-integration-r-review`:
  `validate` runs official `checkArrangementData`'s block loop (each piece's pose then guid, load,
  animals and companions, suite indexes, fields, groups, custom suite indexes), then ids, counts,
  companions and unlocked suites; a group root must be a `GroupFurnitrue` piece and not a second
  root of its block before any config lookup, and a root with no json config still has its
  virtual pieces' poses checked, replacing the agent pick that let such a group pass unchecked.
  Tests written before the code; failed first and passed the gate. In-game check recorded in
  `INDEX.md`, not run.
- [11-23-2026] (16:41:48) `fix/world-home-batch7-follow-ups`, the R01 home save refusal (9733):
  `SceneArrangement::keep_unsent_blocks` fills the blocks a 7.2 save leaves out from the current
  arrangement, and the seam's `update_arrangement` calls it before the facts and the check, so a
  save of block 1 alone keeps blocks 2 to 4 and passes. Step 2's design line records the
  orchestrator's decision. Tests `a_save_of_only_the_edited_block_keeps_the_others_and_passes`,
  `a_sent_block_is_still_checked_when_the_others_are_kept` and
  `a_save_naming_an_unknown_block_is_refused_when_the_others_are_kept`, seen failing on a
  `todo!()` stub first. The scene's stair and door lists (7.2 fields 8 and 10) are still unmapped, so a
  room save keeps failing the door count. In-game check on `arrangement.rs`, not run.
- [11-23-2026] (19:20:37) The merchant spot rolls outside the home (human answer "Roll it as official", on
  `feat/world-gadget-viewpoints-and-merchant-spot`): `owner_shop_info` takes an `OwnerShopCopy`,
  rolls a missing or stale spot with `roll_outside_spot` (the default save module at the copy's
  trust rank, `check_spot` on the world's `WorldRng`) and hands it back as `OwnerSpotRoll` for
  075's `on_spot_rolled`, replacing the earlier pick of sending no pose. Tests
  `a_missing_copy_spot_rolls_one_and_hands_it_back`,
  `a_stale_copy_spot_rerolls_with_the_new_weeks_refresh`, `a_fresh_copy_spot_is_kept_without_a_roll`,
  `a_copy_without_a_realm_rolls_nothing` and `the_outside_roll_stays_among_the_unlocked_blocks_spots`,
  seen failing on `todo!()` stubs first; the old stale test became the stale reroll test. Official
  seeds the pick with uid, module and week, so its roll outside matches the home's; ours does not.
  In-game check on the crate's `INDEX.md`, not run.
- [11-23-2026] (21:11:08) On `feat/world-home-garden-and-ponds`: crops (`crops.rs`) show the
  sprout, the gather gadget or a tree's base and its points left (`GatherBundleExcelConfigData`,
  now loaded by 044), on one wall timer per home, and harvest through 048's `Gathered`, emitting
  `HomePlantGathered` for 075's `HOME_GATHER_COUNT` and `HOME_FIELD_GATHER_COUNT`. Sub fields save
  `gathers_left`; an older save refills them. The group record requests answer no record. Tests
  written first and seen failing on `todo!()` stubs. `fish.rs` stays unbuilt (box above). In-game
  checks on the crate's `INDEX.md`, not run.
- [11-23-2026] (22:10:00) In-game R11-1 and R11-2 on `fix/game-ingame-t2-findings`. R11-1: every
  save was 9721 because the owner never owned the main house piece (3750102) or a room's fixed
  pieces: official grants a scene's default pieces as items on the owner's first entry and on
  each block a trust rank unlocks (`defaults.rs`, 075's entered scenes), and counts only granted
  blocks and an entered other scene; both are built. The 7.2 request's unknown scene fields 3
  and 512 and the block place info's block id at 3 were already known (batch 7) and play no part
  in the count. R11-2: the realm's room now follows its main house (see "Modules and scenes").
  Tests `a_first_entry_grants_the_unlocked_blocks_pieces_doors_and_stairs`,
  `a_scene_entered_before_grants_no_doors_stairs_or_granted_blocks`,
  `a_block_unlocked_after_the_entry_grants_its_pieces_once`,
  `the_other_scene_counts_only_once_the_owner_entered_it`,
  `a_block_not_granted_to_the_owner_does_not_count`,
  `a_new_module_starts_in_the_room_its_main_house_opens`,
  `a_stored_room_other_than_the_main_houses_follows_the_house` and the seam's
  `the_owners_first_entry_grants_the_realms_default_furniture_once` seen failing on `todo!()`
  stubs first. In-game checks recorded in `INDEX.md`, not run.
- [11-23-2026] (22:45:00) On `feat/m8-small-leftovers`: the merchant spot is picked on official
  `randomModuleIndex`'s seed (owner uid plus module id plus the week start in seconds) inside
  the home and outside it, replacing each world's own rng, and `check_refresh` drops the stored
  spots on a new week's refresh as official `refreshShop` does. Test
  `the_home_and_the_menu_outside_it_roll_the_same_merchant_spot` failed on a `todo!()` seed and
  on the kept spot before the drop; the outside roll test now walks weeks instead of seeds.
  In-game check on the crate's `INDEX.md`, not run.
- [11-23-2026] (23:25:14) `HomeSceneInitFinishReq` is recovered as 7.2 9118 (009), so the seam's
  `on_scene_init_finish` runs on a 7.2 client and `notify_after_init` sends `HomePlantInfoNotify`,
  the custom furniture and the picture frames after home scene init, as official does. In-game
  check recorded in the v72 `INDEX.md`, not run.
- [11-24-2026] (02:53:13) Client recovery batch R2 on `feat/proto-v72-m8-recovery-r2` (009): the 7.2
  `HomePlantSubFieldData` carries `home_gather_id` at 5 and `seed_id` at 15 (the client looks 15
  up in the plant table, keyed by seed id), so `plant.rs`'s fields now reach a 7.2 client.
  In-game check in the v72 `INDEX.md`, not run.
- [11-24-2026] (10:40:00) In-game lead's L3-15 on `fix/world-home-room-interior`: entering the
  Floating Abode mansion (2202) loaded an empty starfield. The arrangement for 2202 was sent once at
  realm entry and was right; the 7.2 client caches the room's copy but draws only an arrangement
  answered while it stands in that scene, and asks again only from its `HomeBasicInfoNotify`
  handler, once per loaded home scene. The seam now resends `HomeBasicInfoNotify` on every later
  home scene entry (see "Modules and scenes"). Test
  `a_move_between_home_scenes_resends_only_the_basic_info` replaces the old no-resend test and was
  seen failing first. Also read: the 7.2 reader puts field 8 in the model's list at +0x18 and field
  10 at +0x20, but which is doors and which stairs was not reached, so `stair_list` and
  `door_list` stay unmapped and a room still reaches the client without its doors and stairs. The
  in-game check is on the game seam's `INDEX.md`, not run.
- [11-24-2026] (06:37:05) In-game lead's L3-15 again (mansion 2202 still a starfield after the
  resend) on `fix/world-home-room-arrangement`. Read from the 7.2 client: the scene's stair list
  is field 8 and its door list field 10 (the room build falls back to the room default save's
  door list for an empty 10, and places a piece of surface `Door` by its index in the same layout
  list), so both are now mapped in the 7.2 protocol and a room's doors and stairs reach the client
  and come back in its saves (the door count check no longer fails a room save on them). The
  block's `persistent_furniture_list` (9) is the list the room build reads as four shell slots in
  order WallBody, Floor, Ceil, Chandelier (furniture types 7, 6, 2, 5), placing each by block and
  slot, never by position, so the default save's empty spawn poses are right; official 3.4 sends
  the same save. The draw model keeps only the scene id, blocks, stairs and doors, so the 7.2-only
  scene fields 3, 11 and 512 (two vectors and a bool) are not needed to draw. Why the room still
  draws nothing is not settled statically: with no arrangement at all the client fills every room
  block with its default shell, so the empty starfield points at the room's furniture manager or
  its block list not being set up, which needs a runtime trace (L3-15b). In-game check in the v72
  `INDEX.md`, not run.
- [11-24-2026] (08:36:59) M8 recovery batch R5 on `feat/m8-recovery-r5`:
  - `ConfigHomeBlock` is not block bounds: official `JsonConfigMgr::loadSceneHomeConfig` reads
    `scene<N>_home_config.json` as `ConfigSceneHomeInfo` (`blockArrangementInfoList` of
    `ConfigHomeBlock`: `blockId`, the persistent and deployed lists, suites, animals, merchant
    spots), which is the client's `HomeworldDefaultSave` file by name and shape, and
    `HomeBlockData::checkValid` compares only the persistent count and surface types (9743). Step 3
    now compares with the default save, step 10 is gone. Tests seen failing first.
  - The safe point is the exterior's scene script born pose (official `onHomeTransferReq` reads
    the main world scene's `born_pos` and `born_rot`), so it is no client asset; built.
  - `maxFishCount`: 5 for both entries of the 7.2 `Fishpond.json` (373601 `Fishpond`, 373603
    `LavaFishpond`); the pack carries it from format 2.11 (Open-Shen-Resources, built to
    `packs/7.2.0-r5`). The 7.2 `Fishtank.json` decodes as another class (float garbage in
    `lerpInTime`), so the tanks stay without capacity.
  - `fish.rs` built as designed above; the seam's `HomeUpdateFishFarmingInfoReq` (7256) checks
    the owner's fish. Tests seen failing first. In-game checks in the crate's and the seam's
    `INDEX.md`, not run.
- [11-24-2026] (11:49:27) M8 sweep E on `feat/m8-sweep-e-batch-1`: fish monsters and scene point
  fish built as designed under "Fish monsters and scene point fish" (official
  `refreshHomeFishMonster`, `fillFishAnimalInfo`, `randomSelect`,
  `onHomeUpdateScenePointFishFarmingInfoReq`). The born points and the 2005/2006 fishpond scene
  points are client data already in the pack (client recovery, nothing for 079). Tests seen
  failing first. The changed fish code unticks the earlier fish in-game checks; three new ones in
  the crate's and the seam's `INDEX.md`, none run. Tanks still have no capacity, so no tank fish.
- [11-24-2026] (15:47:21) In-game lead's L3-15 once more on `fix/game-teapot-home-room`. The
  room shell's empty spawn poses are what official sends too: official `HomeBlockData` copies
  `persistent_furniture_list` from `scene<N>_home_config.json`, whose pieces carry no pose in the
  3.4 copy or the 7.2 client's, so nothing goes to 079. Compared with official, the room jump,
  `HomeTransferReq` and the safe point all entered with `TransPoint` (42), the placeholder noted
  on 11-21; official `onHomeSceneJumpReq` and `onHomeTransferReq` use
  `ENTER_REASON_HOME_SCENE_JUMP` (68), so 041 now has `TransferReason::HomeSceneJump` and the
  three moves use it. Whether the 7.2 client builds the room only on that reason is not settled
  statically; the in-game check on the crate's `INDEX.md` asks for the trace, not run.
- [11-24-2026] (20:25:31) In-game lead's B-6 on `fix/world-home-interior-and-fields`: a save at
  load 11605 was refused (9779) while the 7.2 client showed the load as a warning. The 7.2
  `HomeWorldAreaComfortExcelConfigData` holds three limits; AstaPS-Resource names the same rows'
  values `lowLoadLimit` 10000, `middleLoadLimit` 15000 and `highLoadLimit` 16000 (rooms 4000,
  6000, 6400), while the pack's key `highLoadLimit` sits on the 10000 one and the other two are
  `BADLOFIAFHC` and `JABJNJJJIGA`. Official `checkLoadCost` compares with `highLoadLimit`, so the
  reader now takes it from `JABJNJJJIGA`. Client data, nothing for 079. Test seen failing first.
- [11-24-2026] (20:28:43) In-game lead's B-5 on `fix/world-home-interior-and-fields`: a field
  placed by a save showed "Fallow Fields 0/0" until the realm was entered again. Official
  `HomePlantComp::onUpdateArrangementInfo` runs `updateFieldData` and then `notifyCurFieldData`
  (`HomePlantInfoNotify` to the owner when in the home); `apply` synced the fields but sent
  nothing. `plant::on_arranged` now sends it, before the pond notify. Test seen failing first.
  A relog straight into the realm sends no `HomeSceneInitFinishReq` (step 4 of the report), so no
  field list either; not changed, that path is the login seam's.
- [11-24-2026] (20:32:58) In-game lead's L3-15c (room starfield) on
  `fix/world-home-interior-and-fields`, static reading of the 7.2 client, no server change:
  - The guid 0 the trace saw at the shell spawn (0x14C222BD0) is what official sends and what the
    client handles: the default-shell path (0x14C204FC0) passes 0 itself, and 0x14C2008B0 numbers
    a zero guid with 0x14C207E00. Official `HomeFurnitureData::fromConfig` copies the config's
    guid, absent from every default save, and no official code assigns furniture guids. Ours are
    numbered module wide and also accepted (stored in the manager's guid map). Not the cause.
  - 0x14C222FB0 runs only when the slot already holds an older piece (0x14B5A86E0 non-null); a
    first build creates through 0x14C21BD50 alone and finishes in 0x14C211660 (0x14C200E20, or the
    delegate at `+0xF8`). Its missing calls on a first entry are expected, not a failed load.
  - The five doors and the stair (0x14C1FE270) did reach 0x14C222FB0, yet no door was seen
    either, so the cause is common to every room piece after it is created. Shells and doors
    take their pose from anchors under the block objects, never from `spawn_pos`.
  - Next runtime step: for one shell and one door from 0x14C200230, the world position against
    the avatar's, `activeInHierarchy` and the renderers; the manager bytes `+0x583`, `+0x4B9` and
    `+0x4F9`; and one block anchor transform's position. The crate's room check stays unticked.
- [11-24-2026] (20:32:58) In-game lead's B-7 (a placed balloon gallery, 376151, never appears) on
  `fix/world-home-interior-and-fields`: 376151 is `GroupFurnitrue` (`HomeworldGroup_0006`), which
  official spawns as a home block group through `getHomeGroupSet` and the config's scene group
  map. That is the unbuilt `groups.rs` above, which needs the server-only `sceneGroupMap`
  (`079#home-furniture-group-configs`) and the group's server Lua; not built in this task.
- [11-24-2026] (21:09:30) In-game lead's L3-15d (room starfield with every shell created, placed,
  active and partly visible) on `fix/world-home-room-render`, static comparison, no server change:
  - Official 3.4 sends nothing room-specific on entering a `SCENE_HOME_ROOM`. The entry rows are
    `notifySceneAndHostData`'s (forces, host, `SceneDataNotify`, `SceneTimeNotify`, the home's own
    `PlayerGameTimeNotify`, the avatar rows) and `notifyHomeDataAftereSceneInitFinish`, the same
    set the exterior gets and the same one we send; the exterior 2001 draws with it.
  - Neither the 3.4 nor the 7.2 tables hold a weather row or scene tag for 2001 or 2202 (the home
    weather rows are only 2004 to 2006), and 2202 has no `levelEntityConfig`, so no weather area,
    climate, tag or level ability decides how the room looks. Nothing for 079.
  - 7.2 client: its scene type is 3 for a home exterior and 4 for a room. The `HomeBasicInfoNotify`
    handler (0x151B7A350 -> 0x151B7AD60) clears the environment manager's home profile in a room
    and sets it from the home level in the exterior; it reads no field we leave empty. The 7.2-only
    `HomeBasicInfo` 12 and `HomeSceneArrangementInfo` 3, 11 and 512 were not seen read on these
    paths. What hides the drawn room (another camera, a camera effect, the sky or the room's
    materials) needs a runtime read, requested as L3-15e. The crate's room check stays unticked.
- [11-24-2026] (21:35:21) In-game lead's L3-15e (the room entry lands outside the built room) on
  `fix/world-home-room-entry`:
  - Official 3.4 `onHomeSceneJumpReq` calls `jumpToSceneBornPosition` on the target scene, which
    takes the scene's virtual `getBornPoint`. Only `HomeWorldScene` (the exterior) overrides it
    with the arrangement's `born_pos` and `born_rot` when `is_set_born_pos`; `HomeRoomScene` is a
    `RoomScene` with no override, so a room always uses `Scene::getBornPoint`, the scene script's
    `born_pos` and `born_rot` (2202: `(0, 0.1, -10)`). The room arrangement's own born pose
    (`(-12, 11)` in the 2201 to 2203 default saves) stays in the arrangement and on the wire only.
  - Built: `scenes::born_point` picks per scene as official; `jump` and the exterior send-back use
    it. The coop arrival keeps `born_dest` on the exterior, which is unchanged. The server has
    no other way into a room: no door handler, and `HomeTransferReq` goes to a piece's own pose.
    Client data only, nothing for 079. The room entry check is unticked.
- [11-24-2026] (23:55:52) In-game lead's B-7 on `fix/world-home-furniture-groups`: `groups.rs` built.
  - A home scene now loads only the groups its placed group pieces name (046 `home.rs`), each
    centred on the root piece with its virtual pieces posing their members; before, the realm
    loaded all eight 2001 gallery groups of the block script at their script spots, and a placed
    piece's group never moved there.
  - The poses go through `Server/HomeworldSceneAutoGen` (017 `block_centers`, official
    `updateAbsolutePosition`); every exterior centre is zero, so no group pose moves today.
  - `HomeGetGroupRecordRsp.record_type` answers the naming piece's `groupRecordType` (official
    `getRecordTypeByGroupId`); no record is kept yet (`galleries.rs`).
  - `GetAllSceneGalleryInfoReq` answering empty is official while no gallery runs
    (`SceneGalleryComp::getAllGalleryInfo` lists started galleries the player is in), so it is
    unchanged. The piece's own `furnitureGadgetID` (77015008) is never spawned by official: the
    board and areas are the group's gadgets (77307012 to 77307015).
  - Not built: `pos_follow_config_id_map`; `HomeworldGroup_0009` and `_0010` have no file or
    group in the pack (079). Tests seen failing on `todo!()` stubs first. In-game checks recorded
    in the crate's `INDEX.md`, not run.
- [11-25-2026] (01:12:19) In-game lead's B-15 on `fix/proto-v72-home-group-virtual` (009): the
  7.2 `HomeFurnitureGroupData` carries its virtual pieces at 11, which v72 did not map, so a
  group piece's units never reached `arrangement.rs` and the echo sent the group without them.
  Mapped; `arrangement.rs` and `groups.rs` already store, send and pose them, now pinned by a
  round trip of the traced save through the v72 codec. A realm saved before the fix keeps its
  unitless group until the client saves the piece again. 7.2's `HomeBlockPlaceInfo.block_id` (3)
  is mapped too, but `block_places` still stores only the poses, so the server sends it back as
  0: the save's `HomePoseBin` has no slot for it, and a new one needs a save format change. Client
  recovery, nothing for 079. Test seen failing first. In-game check recorded in the crate's
  `INDEX.md`, not run.
- [11-25-2026] (04:14:52) In-game lead's B-17 on `fix/world-home-legacy-group-units`:
  - A realm saved before B-15 stores the 'On the Pulse' group (376151) with no units, and every
    later save of its block was refused 9781 by step 5's unit count. Official 3.4 never checks or
    repairs a stored arrangement on load (`HomeSceneArrangementData::checkValid` runs only for a
    save and a blueprint; `updateHomeGroupData` skips a bad group with a log), and its
    `checkArrangementData` refuses the same group, so official has no repair to copy: such a group
    only exists because of our old v72 mapping. Built: on load, a group whose root has a config
    but not its unit count is dropped with its root piece, which goes back to the bag (official
    counts placed pieces from the arrangement), so the client can place it again with its units.
    075's arranged counts (`FurnitureCurModuleArrangeCountNotify`) still list the piece until the
    next accepted save sends `HomeArrangementChanged`; the load sends no event.
  - The 7.2 Save with nothing changed is `HomeSaveArrangementNoChangeReq` (21325, scene at 12),
    mapped in 009. `edit::save_no_change` answers it as official
    `onHomeSaveArrangementNoChangeReq`; `EditState` keeps the edit scene, set on entering edit
    mode. Official's player last save time is not kept (nothing reads it).
  - Client recovery, nothing for 079. Tests seen failing on `todo!()` stubs first. In-game checks
    recorded in the crate's `INDEX.md`, not run.
- [11-25-2026] (04:45:39) On `fix/player-core-daily-roll-future-stamp`: a limited shop
  `last_refresh` later than now, in the home or on an owner's copy (034's admin clock went back), is
  due once the shop is open, like a newer week. Tests seen failing first. Gate: fmt, workspace
  clippy with `-D warnings` and workspace tests pass.
- [11-25-2026] (06:25:32) `fix/proto-v72-home-bgm-make-help-world-level`: `marks.rs` built
  (design in "Mark points"), with 017's `transfer_offsets` and the seam's send after a save.
  - Official 3.4 sends `HomeMarkPointNotify` from two places: `HomeSceneComp` inside the home
    (after scene init, after `HomeUpdateArrangementInfoReq` to the saver, to everyone in the
    home on a companion's costume change) and `PlayerHomeComp` from the player's snapshot when
    not in the home (login's `notifyAllData`, the owner leaving). Only the first two are built.
  - Room positions are block relative in 7.2: `HomeworldSceneAutoGen` gives rooms 2201 to 2204
    nonzero centres and rotations, and the 2201 default save keeps every room piece at the
    origin of its block. Applying official's block centre is right; exteriors' centres are zero.
  - Official keeps companions, fields, suites and the main house at their stored position (only
    `HomeFurnitureData` pieces are moved); built so.
  - Outside this task, `scenes::transfer` (`HomeTransferReq`) goes to a piece's stored pose,
    where official goes to the transfer map's moved and offset point; reported, not changed.
  - Tests seen failing on `todo!()` first. In-game checks recorded unticked in the crate's
    `INDEX.md`.
- [11-25-2026] (08:37:22) `fix/world-home-bgm-and-transfer-point`: `bgm.rs` (design in "Music")
  and the transfer point (design in "Modules and scenes").
  - `HomeChangeBgmReq` is handled (official order of checks, the scene keeps the music,
    `HomeChangeBgmNotify` to that scene's players as official `Scene::notifyAllPlayer`, not to
    the whole home). 017 reads `HomeWorldBgmExcelConfigData`; the types crate gains
    `HOME_UNKOWN` and the three `HOME_BGM_*` retcodes used.
  - Not built: the room and exterior usability refusal (9795; the 7.2 keys are not told apart,
    client recovery, both candidates true on every row) and the bgm check on a saved
    arrangement (needs the unlocked bgms in `ArrangementFacts`).
  - `HomeTransferReq` by guid now lands at official's transfer point, shared with the map marks:
    017's `TransferOffset` keeps the yaw official composes into the rotation. A guid that is no
    teleport point of an unlocked block answers `FAIL` as official, where any piece was a target
    before.
  - Outside this task: 075's `HomeAllUnlockedBgmIdListNotify` lists only items unlocked, where
    official `sendAllUnlockedBgmIdListNotify` adds every `isDefaultUnlock` row; reported.
  - Client recovery, nothing for 079. Tests seen failing on `todo!()` first. In-game checks in
    `docs/CATALOGUE.md` (HOM-34, HOM-102), unticked.
- [11-25-2026] (09:06:48) `fix/feature-home-default-bgm-list`: validation step 10 built, the saved
  `bgm_id` checked as official `checkArrangementData` does, with `ArrangementFacts::unlocked_bgms`
  filled by the seam's `layout_facts` (test
  `the_layout_facts_carry_the_owners_item_unlocked_bgms`). Tests seen failing on `todo!()` first.
  In-game check in `docs/CATALOGUE.md` (HOM-34), unticked.
- [11-25-2026] (10:21:15) `fix/world-home-waypoint-landing`: the B-25 report (map teleport to a
  placed 373501 "lands on its own pose") is not a server fault. The map sends
  `HomeTransferReq { guid }` alone; the save put the piece at (825.07, 318.15, 102.79), yaw 0, and
  the transfer landed at (825.07, 318.15, 104.79) facing y 45, the official transfer point (offset
  `0, 0, 2`, yaw 45, read from the pack); the report took the mark position for the piece's.
  The 7.2 waypoint's pad sits 2 m ahead of its anchor, so the avatar stands on the pad, inside
  the waypoint's frame. HOM-102's check is reworded to the pad and the trace values, and a pack
  test pins the 373501 offset row. No code change.
- [11-25-2026] (11:49:00) On `fix/proto-v72-gcg-unlock-and-make-help`: `HomeMarkPointNotify`
  outside the home ("Mark points"). Official 3.4 sends it from `PlayerHomeComp` when the player
  is not in the home world: in `notifyAllData` at login, before the basic and comfort info, and
  from `Home::onOwnerPlayerLeave` after `toSnapshotBin` keeps the realm's marks. `marks.rs` gained
  `current_mark_points`; the seam keeps and sends it in a `PlayerPhase::Leaving` hook (an event
  would run after extraction) and sends the kept notify in the login burst outside a home. Tests
  `only_the_owner_leaving_its_home_keeps_and_sends_the_realm_map` and the login burst order, seen
  failing first. In-game check under HOM-22, not run. Still not built: the costume change resend.
- [11-25-2026] (12:51:30) On `fix/proto-v72-gcg-delete-and-home-basic`: `HomeGetBasicInfoReq`
  recovered as 7.2 28172 (009), which the 7.2 client sends once per home entry and after the
  current scene's arrangement reply. `handlers::on_get_basic_info` answers it as official
  `onHomeGetBasicInfoReq`: `notify_basic_info` to the asker, nothing outside a home world. Test
  `a_basic_info_request_is_answered_to_the_asker_in_a_home_only`, seen failing first. In-game
  checks under HOM-105 and PRO-295, not run. The costume change resend stays unbuilt: official
  runs it from `HomeAvatar`'s companion costume change, which Open Shen does not have ("Mark
  points").
- [11-25-2026] (14:40:00) On `fix/feature-home-companion-costume`: a placed companion's costume
  change (official `HomeAvatar::onAvatarCosumeChangeEvent` and
  `notifyHomeAvatarCostumeChange`), described under Mark points. `ModuleState::wear_costume` and
  `module::change_companion_costume` here, 075's `snapshot::on_companion_costume` for the player
  in another's home, the seam's `companion_costume_changed` on player-core's `CostumeChanged`.
  `HomeAvatarCostumeChangeNotify` was already mapped (7.2 25647); no protocol change. Tests
  `wearing_a_costume_dresses_every_placed_copy_of_that_avatar_only`,
  `a_companion_costume_change_tells_the_home_then_resends_the_map_to_everyone` and the game's
  `a_placed_companions_costume_reaches_the_owners_home_and_a_visitors_kept_map`,
  `a_costume_change_of_an_avatar_not_placed_in_the_realm_sends_nothing`, each seen failing
  first. In-game checks under HOM-106 and HOM-22, not run.
- [11-25-2026] (16:00:00) On `feat/feature-codex-and-home-costume-entry`: official
  `HomeAvatar::updateAllHomeAvatarCostumeInfo`, described under Mark points.
  `module::dress_companions` here (official `modifyHomeAvatarCostume` over a map); the seam's
  `dress_companions` and `worn_costumes` read the owner's worn costumes and run on the owner's
  `HomeSceneInitFinishReq`, after an applied `HomeUpdateArrangementInfoReq` and after an accepted
  `HomeChangeModuleReq` (official `updateAvatarsInHome`). Tests
  `dressing_the_companions_sets_each_listed_avatars_costume_and_sends_nothing` and the game's
  `the_worn_costumes_leave_out_an_avatar_the_owner_lacks`, seen failing first. In-game check
  under HOM-106, not run.
- [11-25-2026] (16:36:52) On `feat/world-home-companion-summon`: companion summon events (HOM-92),
  described under Companion summon events. Official 3.4 records nothing when a summon event
  finishes (`Home::summonEventFinish` only drops it from the running map), so the planned
  `HomeSummonFinished` event to 075 is dropped and 075 keeps nothing for summon events.
  `HomeAvatarSummonEventReq` was missing from the 7.2 proto: mapped at 25293 from the 7.2 client
  (suite 3, avatar 5, guid 11) in the protocol repository. `HomeEventRow` reads `lasttime` as
  `duration_secs`. The seam ends the running events after an applied save and an accepted realm
  change. Agent pick: a visitor's summon answers `FAIL` and a visitor's finish succeeds, both
  changing nothing (official runs them against the asker's own home). Not checked: the rows' two
  conditions (`079#home-reward-event-conditions`). Tests seen failing first; in-game checks under
  HOM-92, not run.
- [11-25-2026] (17:47:00) on `fix/game-clock-rewind-deadlines`: `crops::on_clock_rewound` moves every sown sub field's
  `planted_at` back by `WallClockRewound::back` in the running home, reschedules the crop timer
  and sends `HomePlantFieldNotify` for each moved field of the current realm (agent: keep the
  growth, never grant time). An unloaded home keeps its stamps. Test seen failing first; in-game
  check under HOM-47, not run.
- [11-25-2026] (23:16:45) on `fix/player-core-daily-reset-later-clock`: the later clock rule replaces the 04:45:39
  stale rule (054, q151, never grant twice): the limited shop's `refresh_due` is only "a newer
  week opened", so a `last_refresh` in a later week, in the home or on an owner's copy, keeps its
  goods, bought counts and spot until that week has passed. Tests
  `a_refresh_stamped_in_a_later_week_holds_its_goods_until_that_week_has_passed` and
  `a_copy_refreshed_in_a_later_week_keeps_its_spot_until_that_week_has_passed` replace the stale
  ones, seen failing first.
- [11-26-2026] (13:29:50) On `fix/game-home-visit-world-player-info`: L17-1. A visitor's world
  enter sent `WorldPlayerInfoNotify` only in its own enter burst, so the owner's map guest list
  stayed empty. Official 3.4 `HomeWorld::playerEnter` and `notifyWorldData` both call
  `notifyAllPlayerInfo`, which reaches every player in the home; `visitors::on_world_enter`, a
  `joined` hook of home worlds, now sends it to everyone at a login or arrival (not a room move).
  The leave side already matched (`leave_world` to those who stay, then `REASON_LEAVE` to the
  owner). Not built: `WorldPlayerRTTNotify`, which official sends every second from both world
  kinds' timers and Open Shen sends from neither. Test
  `a_world_enter_tells_everyone_in_the_home_who_is_here_and_a_room_move_does_not`, seen failing
  first. In-game check under HOM-70, not run.
- [11-26-2026] (14:51:09) on `fix/feature-home-plant-tree-base-disappear` (L17-5): a tree crop's
  base stayed drawn after its last fruit was picked, having had only a `VISION_DIE` disappear.
  Official `HomePlantComp::gather` takes the index (`removeBundleIndex`), and the last one runs
  `clearGadget(VISION_DIE)`, which calls `changeLifeState(LIFE_DEAD)` with its notify on each
  gadget before it leaves, base first; then the drop and `HomePlantFieldNotify`. `crops.rs` now
  clears every sub field that way (048's `leave_dead_as`, now public), for the `VISION_MISS`
  clears too. Test `the_last_harvest_kills_the_tree_base_then_its_fruit_each_before_it_leaves`
  seen failing first. Not changed: 048 kills the picked fruit before the home side runs, so a
  last harvest kills it before the base and any harvest before the field notify (official: after
  both); the 7.2 client's disappear handling was not read. In-game: HOM-48 tree check rerun, and
  the HOM-47 sprout swap and HOM-50 weeding checks unticked; none run.
- [11-26-2026] (16:26:57) On `fix/home-realm-djinn-pos`: L17-6. In the realm `shop_info` took the
  merchant pose from `merchant_pose`, which needs the shop open, so the realm's
  `HomeBasicInfoNotify` carried no `djinn_pos`/`djinn_rot` outside the window while the copies
  sent outside the home did. Official 3.4 `HomeLimitedShopComp::fillShopInfo` always fills the
  current realm's spot from the scene config; `shop_info` now reads the stored spot through
  `spot_pose`, shared with `owner_shop_info`. Official spawns no merchant entity (the client
  builds its own); the server-side merchant gadget (`spawn.rs`) is left as is and the reworded
  HOM-60 check looks for exactly one merchant. Tests
  `a_spot_pose_is_read_from_the_scenes_default_save` and
  `the_shop_info_in_the_home_carries_the_merchant_spot_outside_the_window`, seen failing first.
  In-game: HOM-60 rerun, not run.
- [11-26-2026] (18:37:10) On `fix/world-home-merchant-spot-from-scene-config`: L18-4, the L17-6
  rerun. `check_spot` rolled among the saved layout's `weekend_djinn` spots, and a save stored
  without them (uid 100000012's) had no spot, so no pose and no merchant. Official 3.4
  `randomDjinnPos` lists the spots of the scene config (`findSceneHomeConfig`) over the blocks
  `getUnlockBlockID` returns for every scene of the module, and `checkDjinnInfo` rerolls a spot
  `findWeekendDjinnPosConfig` no longer finds; `check_spot` now does both. A relog inside the
  realm sent no `HomeBasicInfoNotify`: official `notifyAllData` ends with
  `Home::notifyAllDataToPlayer` whenever the player's current world is a home, so the login burst
  there now sends that home's basic and comfort info (075, login burst). The server-side merchant
  gadget (77015005) and its respawns at the open and close are removed: official spawns no
  merchant, the client builds it from the pose. Tests
  `a_save_without_weekend_djinn_spots_still_rolls_the_configs_spot` and the game's
  `a_relog_inside_a_home_sends_that_homes_basic_and_comfort_info`, seen failing first. In-game:
  HOM-60 rerun and its new relog check, not run.
- [11-27-2026] (00:18:01) On `fix/world-home-realm-guest-list`: L19-6. With prop 2 = 1 the
  owner's map guest list still stayed empty with a visitor inside. Client recovery: the 7.2 map
  guest dialog's controller lists the mp module's visitor uid list, which only
  `HomeGetOnlineStatusRsp` fills (it clears the list and the info cache, adds each
  `player_info_list` entry's uid and info, then refreshes the open page); the map page sends
  `HomeGetOnlineStatusReq` from its home-map branch when it opens. Read statically from the 7.1
  client with names and carried to 7.2 by byte pattern: the 7.2 sender's request class has the
  cmd id getter `mov ax,0D39h`, so 3385; the same class in 7.1 returns 6555, the 7.1 id AstaPS
  gives `HomeGetOnlineStatusReq`, and the 7.1 response getter returns 23294, AstaPS's 7.1
  `HomeGetOnlineStatusRsp`. The 7.2 codec lacked 3385, so the request was dropped as unknown; it
  maps it now (009, same day). Official 3.4 `onHomeGetOnlineStatusReq` asks the asker's own home,
  whose `onServerHomeGetOnlineStatusReq` answers every player in it but the owner
  (`fillOnlinePlayerInfo`); `handlers::on_get_online_status` does that for the owner standing in
  the realm. Tests `the_owners_online_status_lists_each_visitor_but_not_the_owner` and
  `online_status_outside_the_askers_own_home_lists_nobody`, seen failing first. In-game: HOM-70's
  guest list check and HOM-67's kick check, not run.
- [11-27-2026] (01:56:07) On `fix/feature-home-merchant-open`: L19-11, the L18-4 rerun. Pose and
  times now arrive, yet no merchant came at the Friday `next_open_time`. Official 3.4 sends
  nothing at the open or close (`notifyShopInfo` is empty; `fillShopInfo` only fills
  `HomeBasicInfo`), so the window is the client's. Client recovery, read statically from the 7.2
  client: its home module re-checks every 5 seconds and builds the merchant as a local gadget
  (config 2000 of group 999999900 at `djinn_pos`/`djinn_rot`) only while its server time in
  seconds is at least the shop info's field at 0x34 and below the one at 0x30, and destroys it
  otherwise; the realm map's merchant mark reads the same pair, and a per-week seen flag compares
  the field at 0x34. The maintainer-supplied 7.2 version dump puts wire field 1
  (`next_guest_open_time` in the v72 schema) at 0x34 and field 3 (`next_close_time`) at 0x30, so
  the merchant shows from the Saturday 04:00 guest open for everyone, the owner included. Server
  unchanged:
  `shop_time` already sends official's three times
  (`the_shop_info_names_this_weeks_times_and_lists_the_goods`). The HOM-60 checks now wait for
  the guest open. Not recovered: the module state the 5-second check also requires (a value
  of 3 or 4 on a client singleton), which a Saturday rerun will show. In-game: HOM-60 rerun, not
  run.
- [11-27-2026] (02:55:37) Client recovery on `fix/proto-v72-undecided-cmd-ids` (009):
  `HomeUpdateFishFarmingInfoRsp` is still unmapped. Of its three candidates, 314 and 23189 raise
  events another home page listens for, so only 28284 is left, by elimination; its listener was
  not found. HOM-57 stays blocked.
- [11-27-2026] (13:25:42) Home client recovery on `feat/world-home-client-recovery`, from static
  reading of the 7.2 client (addresses at image base 0x140000000):
  - HOM-34: the music check's room and exterior flags are recovered and built (design in
    "Music"): `HLMIJBGKOCO` is `is_room_scene_usable`, `NKMBDGCHEMA` is
    `is_world_scene_usable`, `check_bgm` takes the module and answers 9795 last. Tests seen
    failing first. In-game: the two ticked HOM-34 checks are unticked (the check behind them
    changed) and one for a room is added; none run.
  - HOM-56: no raw copy of the 7.2 `Fishtank.json` is at hand, and a misdecode cannot be read
    back, so the tank capacities still need a runtime read.
  - HOM-100: the 7.2 client's `HomeworldGroup_*` binout carries no follow field and the map is
    read from group Lua, so it is server data (079 "Home group follow members").
- [11-28-2026] (00:32:02) `fix/proto-v72-command-id-recovery` (009): `HomeUpdateFishFarmingInfoRsp`
  is 7.2 21303 (`retcode` 13): the fish page registers its own packet listener for it rather than
  the home dispatcher, so 28284 is not it. The existing handler's reply now reaches the client;
  HOM-57 keeps only the get request's prerequisite and gains an in-game check.
- [11-28-2026] (07:18:36) Coverage sweep of the 28 open items against main
  (`docs/plan-sweep-069-034-052`). No small GAP, so no code changed.
  - DONE, the music's room and exterior usability: `HLMIJBGKOCO` and `NKMBDGCHEMA` recovered and
    read (11-27-2026 13:25:42), tests `the_exterior_takes_only_music_its_row_allows_outside` and
    `the_room_takes_only_music_its_row_allows_indoors` in `bgm.rs`.
  - STALE in part, `HomeUpdateFishFarmingInfoRsp`: mapped at 21303 and sent (00:32:02 above); the
    item now names `HomeGetFishFarmingInfoReq` alone, and the fish design and HOM-52 no longer
    say the reply is dropped.
  - STALE, the 22 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under HOM-4 to HOM-81, where their state lives (most are ticked there, none here, as
    none was run in this task). The list now names the catalogue features per file.
  - BLOCKED, kept open: `pos_follow_config_id_map` (079 "Home group follow members", HOM-100);
    the fish tank capacities (client recovery, a runtime read, HOM-56); `HomeGetFishFarmingInfoReq`
    and `HomePlantInfoReq` (no 7.2 command id, and the 7.2 client handles neither reply, HOM-57
    and HOM-51).
  - GAP, not built: `galleries.rs` (HOM-81), large: the racing, balloon and seek gallery kinds on
    051's base, `HomeGroupRecords` with its save part and the guid change clear, the settle
    notifies, the records in `HomeGetGroupRecordReq` and the clear, and the stake record behind
    `UpdateStakeHomePlayRecord` (itself medium: the record, its save part, the engaged players'
    `HomeGroupPlayerInfo` and the script binding). No longer blocked: the pack's
    `HomeworldGroup_0001` to `_0008` link the racing, balloon, stake and seek pieces to their
    groups, so the record type is known; only the explosion record (`_0009`) still lacks its
    config. HOM-81 moves from the blocked list to the unbuilt work in `docs/CHECKLIST.md`.
- [11-28-2026] (08:22:23) Home galleries and group records on `feat/world-home-galleries`, the four tasks
  above, as designed under "Home galleries and group records": `records.rs` keeps the racing,
  balloon, stake and seek records (saved as `world-home/group-record`), `galleries.rs` registers
  the three gallery kinds with their control group from 017's new `groupFurnitureId`, 053's crate
  binds `StartHomeGallery`, a save drops the records of groups whose root piece left or changed
  guid, and the get and clear requests answer and drop them. Each test seen failing first. The
  7.2 balloon score notify maps no `add_score` or `trigger_entity_id` and the seek info only
  `player_score_map`, so the rest is built and dropped by the codec. In-game: seven HOM-81 checks
  in `docs/CATALOGUE.md`, none run.
- [11-28-2026] (18:01:18) On `feat/feature-home-answered-decisions` (HOM-19, HOM-87), backlog
  q123 answered (human): "Land at the door", note "On by default". `scenes::jump` out of the room
  now lands at the main house's stored pose, the spot `HomeTransferReq`'s main house teleport
  uses, behind `HomeSceneConfig.leave_room_at_main_house` (`[game.home]`, on by default, inserted
  by the game's preset); off, or with no main house, it lands at the exterior's born point as
  official `jumpToSceneBornPosition`. The coop arrival and the module change keep the born
  point. Tests `leaving_the_room_lands_at_the_main_house_by_default_and_at_the_born_point_when_off`
  and `leaving_a_room_with_no_main_house_lands_at_the_born_point`, seen failing on a `todo!()`
  stub first. HOM-19's leave check is reworded and unticked; not run.
- [11-29-2026] (04:06:59) HOM-81 checked against official 3.4 on `feat/world-home-gallery-records`.
  The records (racing and balloon placement, rank and new record mark, stake and seek fronts and
  the limit), the three kinds' start, score updates and settles, the record board and the clear
  already match. Built the one gap: a guest leaving the scene drops out of a running home gallery
  and gets `GalleryStopNotify` (official `BaseHomeGallery::onPlayerLeaveScene`), tests seen
  failing on a `todo!()` stub first. The protocol now maps the balloon score notify's `add_score`
  (6) and `trigger_entity_id` (8) and the seek info's `cur_tide_duration_time` (3) from the 7.2
  client; the two tide counts stay open. The stale open `galleries.rs` item and HOM-81's stale
  partial line in `docs/CATALOGUE.md` are gone. In-game: one new check, none run.
- [11-29-2026] (07:54:34) L28-2 on `fix/feature-home-blueprint-refusal-reply`: the create seam's
  `CreateHome` no longer reads the owner's nickname off the home root, since a refused friend
  blueprint copy now answers with a create retcode instead of a named 1537 (075, same entry).
- [11-30-2026] (05:17:21) On `feat/home-gaps`, HOM-51 and HOM-57 closed as built: neither
  `HomePlantInfoReq` nor `HomeGetFishFarmingInfoReq` has a 7.2 command id, and neither needs one,
  since the 7.2 client handles no `HomePlantInfoRsp` (26057) or `HomeGetFishFarmingInfoRsp`
  (9614) and reads the fields and ponds from `HomePlantInfoNotify` and
  `HomeFishFarmingInfoNotify`, which are sent. No code change.
- [11-30-2026] (05:25:28) On `feat/home-gaps`, HOM-56: a tank's capacity comes from the optional
  `BinOutput/HomeFurniture/Fishtank/Fishtank.json` (017's `HomeTables::fishtanks`, official
  `ConfigHomeFishtank`'s `maxFishCount`), as official `onHomeUpdateFishFarmingInfoReq` reads it
  for a `Fishtank` piece; every other pond keeps `Fishpond.json`. Official 3.4's file lists
  373602 (3); 373604 is post-3.4 and takes the Fandom wiki's three (client recovery kept on its
  in-game check). The next pack needs the file; until then tanks answer `FAIL` as before. Tank
  fish monsters stay unbuilt. Tests seen failing on `todo!()` stubs first. In-game: two checks,
  none run.
- [11-30-2026] (05:34:56) On `feat/home-gaps`, HOM-100: `GroupScript::pos_follow` (046) reads
  `follow_entity` on a gadget or region as official `pos_follow_config_id_map`, and
  `overrideGroupParam` puts each follower on its leader's override position after the poses,
  keeping its rotation, skipped when the leader has none, as official. Built on the candidate
  key, until server-only data for 079 "Home group follow members" confirms it. Tests seen failing on
  stubs first (the leader-without-override test passes on the stub, as it pins what must not
  change). In-game: one check, not run.
- [11-30-2026] (06:07:42) On `feat/home-tanks-cooldowns-followers`, HOM-100 review: `pos_follow`
  also reads `follow_entity` on a monster, as official `MonsterScriptConfig` carries
  `pos_follow_config_id` (an NPC does not). One lua test seen failing before the change.
- [11-30-2026] (06:31:10) On `feat/home-tanks-cooldowns-followers`, HOM-100 review: a leader the
  override lists takes its listed position for its followers even when the script has no such
  member, as official copies any `entity_override_param_map` entry. One world-group test seen
  failing before the change.
- [12-02-2026] (18:48:00) On `feat/world-home-play-table-readers`: server gadget furnishings spawn
  their `HomeWorldServerGadgetExcelConfigData` gadget (HOM-109), and `HomeUpdatePictureFrameInfoReq`
  moves to the seam to check the picture against the owner's hangout pictures and gender
  (HOM-111). Tests seen failing first. Not run in game.
- [12-03-2026] (06:09:42) On `feat/world-home-fish-tank-monsters`, HOM-56: a tank's fish spawn
  as official `fillHomeFishtankMonsterInfo` (a sampled `fishBornPosMap` level each, one point of
  it, the height flipped under `waterHeight`), each carrying `TankFish`, which world-home's entity
  info hook sends as `FishtankFishInfo` with `initialPose` as the pose; 017's `FishtankConfig`
  reads the whole tank entry. 373604 has a capacity only and spawns no fish (client recovery on
  its in-game check). Tests seen failing on `todo!()` stubs first. In-game: two checks, none run.
- [12-03-2026] (09:48:24) On `docs/protocol-client-field-recovery-12-03`, HOM-81: the seek
  info's uint32s at 6 and 14 cannot be told apart from the 7.2 client's code. The gallery module
  copies both (0x151F36D60); the only reader (0x151F53430) formats one text with 6 as its first
  argument and 14 as its second, and which of them is the total lives in the text map's wording.
  The codec keeps dropping both; no code changed.
- [12-03-2026] (17:20:01) On `feat/resources-client-runtime-recovery-12-03`, HOM-81, client
  recovery (runtime read of the 7.2 client; nothing for 079): the seek text (0x151F53430) called
  on a gallery module object holding 111 at the copy of 6 (offset 0x2B0) and 999 at the copy of
  14 (offset 0x364) returned "Confuzzled Tubbers Remaining: 111/999". So 6 is
  `cur_tide_left_num` and 14 `cur_tide_total_num`; the protocol repository's v72 overrides map
  both, and world-home's seek info reaches the client whole. Test
  `v72_home_seek_info_carries_the_tide_left_at_6_and_the_total_at_14`. In-game: HOM-81's seek
  check, not run.
- [12-03-2026] (17:58:00) On `feat/resources-client-runtime-recovery-12-03`, HOM-56, client
  recovery (runtime read of the 7.2 client; nothing for 079): the 7.2 tank config is the class
  whose table maps a furniture id to a uint, three floats, a uint and a born map of position and
  rotation pairs, the `fishtankMap` root holding it. Unlike the widget table it is not loaded at
  the title screen: only the home fish page's state holds it. Still waiting on a runtime read in
  the own realm with the fish page of 373604 open; nothing changed.
- [12-03-2026] On `feat/game-console-gcg-deck`: `root::set_level_by_gm` (official
  `HomeBasicComp::setLevelByGm`) behind 034's admin `home level` (ACC-317); it shares the level up's
  tail (`HomeLevel`, `onHomeLevelChange`, `HomeBasicInfoNotify`, `HomeLevelChanged`). Tests
  `a_gm_level_keeps_the_exp_and_moves_everything_a_level_up_does`,
  `a_gm_level_without_a_row_changes_nothing`, seen failing on `todo!()` first.
- [12-26-2026] (21:30:00) On `feat/server-0114` (HOM-112): the real pack test
  `every_group_a_piece_names_has_a_number_kept_for_pieces` guards the number rule by which 046
  tells a piece's group from the layout's own.
