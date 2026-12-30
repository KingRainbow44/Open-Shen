//! A world from the real scene, group and gadget plugins with a small gadget pack and Lua probes.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use open_shen_ecs::persist::WorldRole;
use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{Table, Value};
use open_shen_lua::{LuaError, SandboxSpec, ScriptCache, Vm, VmLimits, host};
use open_shen_proto::game::{LifeStateChangeNotify, SceneEntityDisappearNotify, VisionType};
use open_shen_proto::{Command, MessageKind};
use open_shen_resources::{
    AbilityConfigs, AbilityTables, ActionKind, ActionParams, ActionTarget, AnimalEntity,
    ArcLightRow, Area, AvatarCurveRow, BlossomChestRow, BlossomRefreshRow, BlossomRefreshType,
    BuffRow, ChangePhlogistonActionParams, ChestDropFixRow, ChestDropFixes, ChestDropRow,
    ChestDrops, ConfigAbility, ConfigAction, ConfigAiBeta, ConfigEntity, ConfigEntityTags,
    ConfigTypeName, ConstValueRow, ConstValues, CountRange, CurveInfo, CustomConfigRow,
    CustomSlotRow, DeshretObeliskRow, DropEntry, DropRow, DropTables, DungeonChallengeRow,
    DungeonTables, DynamicFloat, EntityAbility, EntityMultiPlayerRow, EnvAnimalGatherRow,
    ExplorationTables, FrigidCostType, GadgetCombatProperty, GadgetConfigs, GadgetCurveInfo,
    GadgetCurvePathRow, GadgetCurveRow, GadgetInteractRow, GadgetPropRow, GadgetRow, GadgetTables,
    GatherRow, GatherSaveType, HomeTables, HpDrop, InteractAction, InteractCond, ItemTables,
    ItemUse, ItemUseOp, LevelBankRow, LocalId, MaglevLineRow, MaterialRow, MaterialType,
    MonsterDropTagLimits, MonsterRelationshipRow, MonsterRow, MonsterTables, MultiPlayerProp,
    NpcRow, NpcTables, PathHash, PathHashIndex, PathHashRow, PhlogistonTarget, PlatformPoint,
    PointArray, PropGrowCurve, RefreshCycleRow, RefreshPolicyRow, RefreshType, ReliquaryRow,
    ResourcePack, ResourcesConfig, RotType, RouteFile, RouteWaypoint, ScenePointArrays, SceneRoute,
    SceneRoutes, SceneRow, SceneTables, ServerBuffType, Site, Sites, SnezhnayaTrackCurveRow,
    SnezhnayaTrainOverallRow, SnezhnayaTrainPathRow, SnezhnayaTrainRideRow,
    SnezhnayaTrainStationRow, SnezhnayaTrainTables, SnezhnayaTrainTrackRow, SummonTag,
    Table as ResourceTable, TrueIceRow, VehicleConfig, VehicleStamina, VehicleType, WeaponRow,
    WeaponTables, WorldLevelRow,
};
use open_shen_types::{
    AbilityHash, AvatarId, ConfigId, DropId, EntityCategory, EntityId, FightProp, GadgetId,
    GroupId, Guid, ItemCount, ItemId, ItemLimitType, ItemType, LifeState, MonsterId, NpcId,
    SceneId, SceneType, Uid, UnixMillis, Vec2, Vec3,
};
use open_shen_world_ability::{InstancedModifierId, ModifierScope, PhlogistonChanged};
use open_shen_world_combat::{BuffId, FightProps, HpGuards, Life, refresh};
use open_shen_world_group::challenge::{ChallengeId, ChallengeIndex, begin};
use open_shen_world_group::consts::{EventType, SANDBOX_TABLES};
use open_shen_world_group::event::GroupMonstersCleared;
use open_shen_world_group::group::{Group, GroupIndex, GroupKey, GroupOrigin, MemberKind};
use open_shen_world_group::load::{GroupLoadConfig, load_group};
use open_shen_world_group::scripts::{MemberLevels, RowLevel, load_scene_scripts};
use open_shen_world_group::suite::{
    ChestRecords, RefreshRequest, SuiteRef, refresh as refresh_group,
};
use open_shen_world_group::{ScriptInputs, VmInstallers};
use open_shen_world_scene::aoi::{
    Visibility, VisionLevel, VisionSpec, VisionTable, activate_view, set_anchor,
};
use open_shen_world_scene::authority::AuthorityRule;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::{SpawnId, SpawnSpec, Transform, VisionContext, spawn_entities};
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::{
    SceneLayout, SceneLayouts, SceneRoot, get_or_spawn_scene_of_kind,
};
use open_shen_world_scene::team::{CurrentAvatar, OnField};

use crate::chest::ChestOpened;
use crate::chest::blossom::BlossomChestOpened;
use crate::gadget::death::GadgetDied;
use crate::gadget::state::{GadgetStateChanged, InteractEnabled};
use crate::gather::Gathered;
use crate::gear::GearTicked;
use crate::interact::true_ice::{BuiltIceMelted, TrueIceRefunded};
use crate::interact::view::SceneryViewed;
use crate::interact::worktop::WorktopSelected;
use crate::interact::{EnvAnimalCaught, GadgetInteracted};
use crate::loot::reward::{GeneralRewardDestroyed, GeneralRewardTaken};
use crate::loot::subfield::SubfieldDropped;
use crate::loot::trifle::TriflePicked;
use crate::monster::death::{BossKilledByHate, MonsterDied};
use crate::monster::hp_drop::MonsterHpDropped;
use crate::monster::watcher::WatcherProgressAdded;
use crate::platform::PlatformStarted;
use crate::play::GadgetPlayStageChanged;
use crate::vehicle::operate::Operator;
use crate::vehicle::{
    VehicleDashEnded, VehicleEntered, VehicleExitHooks, VehicleExited, VehicleKilled,
};

pub(crate) const OWNER: Uid = Uid(1);
pub(crate) const GUEST: Uid = Uid(2);
pub(crate) const BIG_WORLD: SceneId = SceneId(3);
pub(crate) const MAGLEV_LINE: u32 = 360100018;
pub(crate) const ARC_LIGHT: u32 = 10003;
pub(crate) const ARC_LIGHT_START: (GroupId, ConfigId) = (DYNAMIC_GROUP, ConfigId(10002));
/// The one `dynamic_load` group among a harness's groups.
pub(crate) const DYNAMIC_GROUP: GroupId = GroupId(7001);
pub(crate) const ROOM: SceneId = SceneId(1001);
const START: UnixMillis = UnixMillis(1_700_000_000_000);

pub(crate) const PLAIN: GadgetId = GadgetId(70000001);
pub(crate) const GEAR: GadgetId = GadgetId(70000002);
/// Interact row 3's cost, a Mondstadt Shrine of Depths key.
pub(crate) const SHRINE_KEY: ItemCount = ItemCount { item: ItemId(107006), count: 1 };
pub(crate) const HALF_REMOTE: GadgetId = GadgetId(70000005);
pub(crate) const CHEST: GadgetId = GadgetId(70210101);
/// `BLOSSOM_CHEST`'s `chest_gadget_id`, which replaces the script's gadget.
pub(crate) const BLOSSOM_CHEST_GADGET: GadgetId = GadgetId(70210109);
/// Typed `Chest` in the excel, yet named by a gather row, like 7.2's search points.
pub(crate) const SEARCH_POINT: GadgetId = GadgetId(70210102);
/// A 7.2 search point with no gather row, so it opens as a chest.
pub(crate) const AUDIO_SEARCH_POINT: GadgetId = GadgetId(70210137);
/// 7.2's Natlan crude chest, a common chest by its config name.
pub(crate) const CRUDE_CHEST: GadgetId = GadgetId(73003003);
pub(crate) const REWARD_POINT: GadgetId = GadgetId(70210114);
pub(crate) const FLOWER: GadgetId = GadgetId(70520001);
/// Typed `GatherPoint`, the model-less id 7.2 scripts give every gather point.
pub(crate) const GATHER_POINT: GadgetId = GadgetId(70500000);
/// Names `FLOWER` with `POINT_AIR`, like 7.2's apples.
pub(crate) const IN_AIR_POINT: u32 = 3011;
/// Names `NEARBY_PLANT`, a `VISION_LEVEL_NEARBY` row, like 7.2's point 2036.
pub(crate) const NEARBY_POINT: u32 = 2036;
pub(crate) const NEARBY_PLANT: GadgetId = GadgetId(70520028);
/// Named by a gather row that starts it uninteractable, and placed with no `point_type`.
pub(crate) const SHY_PLANT: GadgetId = GadgetId(70520029);
pub(crate) const WORKTOP: GadgetId = GadgetId(70360001);
/// Typed `OfferingGadget`, 7.2's Frostbearing Tree.
pub(crate) const OFFERING_TREE: GadgetId = GadgetId(70290032);
pub(crate) const PROJECTOR: GadgetId = GadgetId(70360275);
/// Typed `Screen`, the one 7.2's projector group 111101178 creates.
pub(crate) const SCREEN: GadgetId = GadgetId(70360278);
pub(crate) const PLATFORM: GadgetId = GadgetId(70310006);
pub(crate) const QUEST_HARP: GadgetId = GadgetId(70700016);
/// 7.2's Thunder Sakura seed, on chain `SAKURA_CHAIN`.
pub(crate) const THUNDER_SEED: GadgetId = GadgetId(70330064);
pub(crate) const SAKURA_CHAIN: u32 = 100002;
/// Typed `ViewPoint`, 7.2's only viewpoint gadget.
///
/// Its config gives it 20 HP.
pub(crate) const VIEWPOINT: GadgetId = GadgetId(70800028);
/// Typed `EchoShell`, 7.2's dream conch.
pub(crate) const ECHO_CONCH: GadgetId = GadgetId(70500033);
/// Typed `DeshretObeliskGadget`, and the argument row naming group 7's `CHEST`s.
pub(crate) const OBELISK: GadgetId = GadgetId(70290641);
pub(crate) const OBELISK_ARGUMENT: u32 = 16;
/// Typed `UIInteractGadget`, 7.2's balloon gallery record board.
pub(crate) const UI_BOARD: GadgetId = GadgetId(77307012);
pub(crate) const CARRY_BANK: u32 = 10004;
pub(crate) const CARRY_STUFF: &str = "Lotus";
/// Typed `Vehicle`, 7.2's skiff, with its config's level 30 and 240 stamina.
pub(crate) const SKIFF: GadgetId = GadgetId(45001001);
pub(crate) const SKIFF_BUFF: BuffId = BuffId(600201);
/// Typed `Vehicle`, 7.2's remote-control robot vacuum, whose config lists no `seats`.
pub(crate) const ROBOT_VACUUM: GadgetId = GadgetId(45005001);
/// Typed `CurveMoveGadget`, 7.2's player train, the overall row's.
pub(crate) const PLAYER_TRAIN: GadgetId = GadgetId(73094085);
/// Typed `CurveMoveGadget`, the scene 3 station train of a track over two curves.
pub(crate) const STATION_TRAIN: GadgetId = GadgetId(73094006);
pub(crate) const STATION_TRAIN_CURVE_ROUTES: [u32; 2] = [371200008, 371200038];
/// A scene 3 train curve: (150, 0, 150), then 20 m along z, then 20 m along x.
pub(crate) const TRAIN_PATH: u32 = 371200099;
/// `Server/GadgetCurves.json`'s, numbered as each scene numbers its own.
pub(crate) const GADGET_CURVE: u32 = 10001;
/// The curve after `TRAIN_PATH`, 20 m further along x.
pub(crate) const TRAIN_PATH_ON: u32 = 371200100;
pub(crate) const TRAIN_PATH_ON_THROUGH: u32 = 371200101;
/// The curve after `TRAIN_PATH_ON`, 100 m long.
pub(crate) const TRAIN_PATH_FAR: u32 = 371200102;
/// Ends at `NEAR_STATION`, 10 m past the end of `TRAIN_PATH`.
pub(crate) const TRAIN_PATH_NEAR: u32 = 371200103;
/// The end of `TRAIN_PATH`, of `TRAIN_PATH_FAR`, and one with a siding.
pub(crate) const MID_STATION: u32 = 2;
pub(crate) const FAR_STATION: u32 = 3;
pub(crate) const SIDING_STATION: u32 = 5;
pub(crate) const NEAR_STATION: u32 = 6;
pub(crate) const SIDING: u32 = 371200115;
/// Leads into `SIDING_STATION`, but has no points.
pub(crate) const SIDING_ARRIVAL: u32 = 371200045;
/// Typed `CurveMoveGadget`, a quest's copy of a station train that no track names.
pub(crate) const QUEST_TRAIN: GadgetId = GadgetId(74058007);
/// The group whose config 1 rides both curves.
pub(crate) const RIDE_GROUP: u32 = 8;
const PATH_LEG: u32 = 3;
const PATH_ON_LEG: u32 = 4;
/// A Fontaine launcher cannon.
const CANNON: GadgetId = GadgetId(70330512);
/// Typed `Vehicle`, the drillhead saurian a player indwells.
pub(crate) const SAURIAN: GadgetId = GadgetId(45003011);
pub(crate) const MOTH_SPIRIT: GadgetId = GadgetId(45003201);
pub(crate) const SAURIAN_TOTEM: GadgetId = GadgetId(70801016);
const SAURIAN_JSON: &str = "Natsaurus_Drillhead_Vehicle_01";
/// Typed `Vehicle`, 7.2's collaboration drillhead saurian, placed only by groups.
pub(crate) const DRILLHEAD: GadgetId = GadgetId(45003012);
pub(crate) const DRILLHEAD_JSON: &str = "Natsaurus_Drillhead_Vehicle_HumanDragonCollaboration_01";
/// Scene 3's point array 900: points 1, 2 and 3 along x, point 3 a reach event.
pub(crate) const POINT_ARRAY: u32 = 900;
/// Scene routes 7 and 8: one way from (150, 0, 150), 20 m along x and z at 2 m/s.
pub(crate) const ALONG_X: u32 = 7;
pub(crate) const ALONG_Z: u32 = 8;
/// One way along x from 150 to 190 at 10 m/s: a stop at point 2, a reach event and stop at 4.
pub(crate) const SEELIE_ROUTE: u32 = 9;
/// Has a `GadgetPropExcelConfigData` row whose HP curve exists at level 1 only.
pub(crate) const LEVELED: GadgetId = GadgetId(70000010);
/// Fails the route init at its still second point, keeping (160, 0, 150) only.
pub(crate) const HALF_BUILT_ROUTE: u32 = 10;
/// A route with no points, half built as well.
pub(crate) const EMPTY_ROUTE: u32 = 11;
/// `ROT_ROUND`, one way along x from 150 to 170 at 2 m/s, the end point facing y 90.
pub(crate) const ROUND_ROUTE: u32 = 12;
/// Group 8's config 1 opens with tag `low chest` from `Server/ChestDropFix`.
pub(crate) const FIXED_GROUP: u32 = 8;
pub(crate) const FLOWER_ITEM: ItemId = ItemId(101001);
/// A `Gadget` whose config gives it 100 HP and lets the client remove it.
pub(crate) const CRATE: GadgetId = GadgetId(70220013);
/// What melting a `CRATE` gives back.
pub(crate) const ICE_MATERIAL: u32 = 50;
/// A `Gadget` without HP whose config lets the client remove it.
pub(crate) const REMOVABLE: GadgetId = GadgetId(70000011);
/// A `Chest` whose config gives it 100 HP.
pub(crate) const HP_CHEST: GadgetId = GadgetId(70210103);
/// A `GatherObject` whose config gives it 99999 HP, like 7.2's ore vein at gather point 7002.
pub(crate) const ORE_VEIN: GadgetId = GadgetId(70520005);
pub(crate) const ORE_VEIN_POINT: u32 = 7002;
/// 7.2's highest monster curve level, where a group monster's level is capped.
pub(crate) const TOP_CURVE_LEVEL: u32 = 200;
/// A custom gadget whose `Shed` slot starts with `SHED_PART`, like 7.2's Vintage booth.
pub(crate) const BOOTH: GadgetId = GadgetId(70800253);
/// The part that is itself a custom gadget: `Deco1` starts with `PLAIN_PART`, `Deco2` empty.
pub(crate) const SHED_PART: u32 = 10092;
pub(crate) const PLAIN_PART: u32 = 10111;
pub(crate) const DECO_PART: u32 = 374702;
const SHED: GadgetId = GadgetId(70800254);
/// Attaches to `equip01`, by its config's `equipment.attachTo`.
///
/// Its config gives it 10 HP.
pub(crate) const MONSTER_WEAPON: GadgetId = GadgetId(50004025);
/// Attaches to `equip03`, like 7.2's Cryo Hilichurl spear.
pub(crate) const MONSTER_SPEAR: GadgetId = GadgetId(42101019);
/// Typed `EnvAnimal`: 60 s alive, a 4 m escape radius, 1 s to escape, one wing, no rain.
pub(crate) const BUTTERFLY: GadgetId = GadgetId(70590006);
pub(crate) const BUTTERFLY_WING: ItemId = ItemId(100072);
/// Typed `EnvAnimal` without a gather row.
pub(crate) const ROWLESS_BUTTERFLY: GadgetId = GadgetId(70590007);
/// The fireworm that blinks away, typed `EnvAnimal` with a gather row.
pub(crate) const FIREFLY: GadgetId = GadgetId(70590008);

/// `CONST_VALUE_DEFAULT_MATERIAL_GADGET_ID`, 7.2's value.
pub(crate) const DEFAULT_DROP: GadgetId = GadgetId(70600065);
pub(crate) const MORA: ItemId = ItemId(202);
pub(crate) const MORA_DROP: GadgetId = GadgetId(70590011);
/// `isSplitDrop`.
///
/// Its drop gadget is a `GatherObject` that a gather row also names.
pub(crate) const ORE: ItemId = ItemId(101003);
pub(crate) const ORE_DROP: GadgetId = GadgetId(70560002);
/// `autoEnterBag`, like the Anemo Sigil.
pub(crate) const SIGIL: ItemId = ItemId(305);
/// `MATERIAL_FAKE_ABSORBATE` and `autoEnterBag`: bag, plus a fake trifle.
pub(crate) const FAKE: ItemId = ItemId(145);
pub(crate) const FAKE_DROP: GadgetId = GadgetId(70590029);
/// `useOnGain`, the energy particle: 2 energy for the whole team.
pub(crate) const PARTICLE: ItemId = ItemId(2024);
pub(crate) const PARTICLE_DROP: GadgetId = GadgetId(70610008);
/// `ITEM_USE_ADD_PHLOGISTON` 20, as the 7.2 saurian's phlogiston ball.
pub(crate) const PHLOGISTON_BALL: ItemId = ItemId(2030);
pub(crate) const PHLOGISTON_BALL_DROP: GadgetId = GadgetId(70331081);
/// The same use as `PHLOGISTON_BALL` but no `gadgetId`, as 7.2's consumable 120961.
pub(crate) const PHLOGISTON_FOOD: ItemId = ItemId(120961);
/// No `gadgetId`, so it drops as `DEFAULT_DROP`.
pub(crate) const COIN: ItemId = ItemId(131);
pub(crate) const SWORD: ItemId = ItemId(11101);
/// Its config gives it 9999999 HP, as 7.2's sword configs do.
pub(crate) const SWORD_DROP: GadgetId = GadgetId(50011101);
pub(crate) const RELIC: ItemId = ItemId(81544);
pub(crate) const RELIC_DROP: GadgetId = GadgetId(70600043);
/// A material whose `gadgetId` the gadget excel lacks.
pub(crate) const LOST: ItemId = ItemId(104013);

/// Excel affix 9009, `VISION_LEVEL_REMOTE` and an AI config.
///
/// The other monsters have none.
pub(crate) const HILI: MonsterId = MonsterId(21010101);
/// An AI config with friendliness 1, as 7.2's wild boar.
pub(crate) const FRIENDLY: MonsterId = MonsterId(28020301);
pub(crate) const SLIME: MonsterId = MonsterId(20010101);
/// At 75, 50 and 25 percent HP, listed highest first as the excel has them.
pub(crate) const SLIME_HP_DROPS: [DropId; 3] = [DropId(9_075), DropId(9_050), DropId(9_025)];
pub(crate) const HILI_KILL_DROP: DropId = DropId(22010010);
/// Holds `MONSTER_WEAPON`.
pub(crate) const WEAPON_HILI: MonsterId = MonsterId(25010105);
/// `MONSTER_ENV_ANIMAL` with a gather row giving one `LIZARD_TAIL`.
pub(crate) const LIZARD: MonsterId = MonsterId(28010201);
pub(crate) const LIZARD_TAIL: ItemId = ItemId(100083);
/// `MONSTER_ENV_ANIMAL` without a gather row.
pub(crate) const ROWLESS_ANIMAL: MonsterId = MonsterId(28010202);
/// Curves at level 1 give 100 HP and 10 attack.
///
/// Mp row 1 adds 50 and 10 percent for two players.
pub(crate) const MP_HILI: MonsterId = MonsterId(21020101);
pub(crate) const NPC: NpcId = NpcId(1);
/// A `BlossomChestExcelConfigData` row costing 20 original resin, refresh type 1.
pub(crate) const BLOSSOM_CHEST: u32 = 1;
/// One with no resin, as the Dragonspine chests.
pub(crate) const FREE_BLOSSOM_CHEST: u32 = 3;
/// A `BlossomRefreshExcelConfigData` row with its own item limit, as 7.2's row 13.
pub(crate) const DRAGON_SPINE_REFRESH: u32 = 13;
pub(crate) const CONDENSED_RESIN: ItemId = ItemId(220007);
pub(crate) const FRAGILE_RESIN: ItemId = ItemId(107009);
pub(crate) const TRANSIENT_RESIN: ItemId = ItemId(107012);

/// Gather points of save type `LOW`, `OWN` and `HIGH`.
pub(crate) const LOW_POINT: u32 = 1004;
pub(crate) const OWN_POINT: u32 = 1005;
pub(crate) const HIGH_POINT: u32 = 1006;
/// A flower point whose row also grants `EXTRA_ITEM`, like 7.2's sky crystals.
pub(crate) const EXTRA_POINT: u32 = 1007;
pub(crate) const EXTRA_ITEM: ItemId = ItemId(101713);

/// Point types: 1001 a plain flower, 1002 one guests may not pick, 1003 one born disabled.
const GATHERS: [(u32, bool, bool); 3] = [
    (1001, false, false),
    (1002, true, false),
    (1003, false, true),
];

const SCENE_3: &str = "
scene_config = {
    begin_pos = { x = 0.0, z = 0.0 },
    size = { x = 2000.0, z = 2000.0 },
    vision_anchor = { x = 0.0, z = 0.0 }
}
blocks = { 1 }
block_rects = { { min = { x = 0.0, z = 0.0 }, max = { x = 2000.0, z = 2000.0 } } }
";

/// What the Lua probe `Record(context, tag)` wrote, as `"<group> <tag>"`.
#[derive(Resource, Debug, Default)]
pub(crate) struct Log(pub Vec<String>);

#[derive(Resource)]
pub(crate) struct Recorded<E: Send + Sync + 'static>(pub Vec<E>);

/// Probe tags and recorded event type names, interleaved in delivery order.
#[derive(Resource, Debug, Default)]
pub(crate) struct Sequence(pub Vec<String>);

fn record<E: Clone + Send + Sync + 'static>(world: &mut World, event: &E) {
    if !world.contains_resource::<Recorded<E>>() {
        world.insert_resource(Recorded::<E>(Vec::new()));
    }

    world.resource_mut::<Recorded<E>>().0.push(event.clone());

    let name = std::any::type_name::<E>()
        .rsplit("::")
        .next()
        .unwrap_or_default();
    world.resource_mut::<Sequence>().0.push(name.to_owned());
}

const TEST_PLUGIN: Plugin = Plugin {
    name: "test-world-gadget",
    api: 1,
    build: |r| {
        r.add(crate::PLUGIN);
        r.on_event(record::<GearTicked>);
        r.on_event(record::<GadgetStateChanged>);
        r.on_event(record::<InteractEnabled>);
        r.on_event(record::<ChestOpened>);
        r.on_event(record::<BlossomChestOpened>);
        r.on_event(record::<Gathered>);
        r.on_event(record::<PlatformStarted>);
        r.on_event(record::<GadgetPlayStageChanged>);
        r.on_event(record::<WorktopSelected>);
        r.on_event(record::<GadgetInteracted>);
        r.on_event(record::<EnvAnimalCaught>);
        r.on_event(record::<PhlogistonChanged>);
        r.on_event(record::<TriflePicked>);
        r.on_event(record::<GeneralRewardTaken>);
        r.on_event(record::<GeneralRewardDestroyed>);
        r.on_event(record::<SceneryViewed>);
        r.on_event(record::<MonsterDied>);
        r.on_event(record::<TrueIceRefunded>);
        r.on_event(record::<BuiltIceMelted>);
        r.on_event(record::<BossKilledByHate>);
        r.on_event(record::<GadgetDied>);
        r.on_event(record::<MonsterHpDropped>);
        r.on_event(record::<WatcherProgressAdded>);
        r.on_event(record::<SubfieldDropped>);
        r.on_event(record::<VehicleDashEnded>);
        r.on_event(record::<VehicleEntered>);
        r.on_event(record::<VehicleKilled>);
        r.on_event(record::<open_shen_world_combat::CreatureDied>);
        r.on_event(record::<GroupMonstersCleared>);
        r.on_event(record::<open_shen_world_combat::WatchedReaction>);
        r.on_event(record::<open_shen_world_ability::AvatarSkillStarted>);
        r.on_event(record::<open_shen_world_ability::PlayerTrainCalled>);

        r.init_world(|world, _| {
            let mut hooks = world.resource_mut::<VehicleExitHooks>();
            hooks.0.push(record::<VehicleExited>);
        });
    },
};

fn install_probes(vm: &mut Vm) -> Result<(), LuaError> {
    let record = vm
        .lua()
        .create_function(|_, (context, tag): (Table, String)| {
            let group: u32 = context.get("group_id")?;
            host(&context, |world: &mut World| {
                let line = format!("{group} {tag}");
                world.resource_mut::<Sequence>().0.push(line.clone());
                world.resource_mut::<Log>().0.push(line);
            })
        })
        .map_err(|error| LuaError::Runtime { path: "probe".into(), message: error.to_string() })?;
    vm.install_global("Record", Value::Function(record))?;

    let record_sent = vm
        .lua()
        .create_function(|_, (context, tag): (Table, String)| {
            let group: u32 = context.get("group_id")?;
            host(&context, |world: &mut World| {
                let line = format!("{group} {tag} after {}", pending_kinds(world));
                world.resource_mut::<Log>().0.push(line);
            })
        })
        .map_err(|error| LuaError::Runtime { path: "probe".into(), message: error.to_string() })?;
    vm.install_global("RecordSent", Value::Function(record_sent))?;

    let refresh = vm
        .lua()
        .create_function(|_, (context, suite): (Table, u32)| {
            let group_id: u32 = context.get("group_id")?;
            host(&context, |world: &mut World| {
                refresh_probe(world, group_id, suite)
            })
        })
        .map_err(|error| LuaError::Runtime { path: "probe".into(), message: error.to_string() })?;

    vm.install_global("Refresh", Value::Function(refresh))
}

/// The Lua probe `Refresh(context, suite)`: the caller's group to `suite`, as `RefreshGroup`.
fn refresh_probe(world: &mut World, group_id: u32, suite: u32) {
    let mut groups = world.query::<(Entity, &Group)>();
    let group = groups
        .iter(world)
        .find(|(_, held)| held.key.group == GroupId(group_id))
        .map(|(group, _)| group)
        .expect("the probe runs inside a loaded group");
    let request = RefreshRequest {
        suite: SuiteRef::Index(suite),
        exclude_current: false,
        chest_records: ChestRecords::Clear,
    };

    refresh_group(world, group, request).expect("the test script holds the suite");
}

/// The kinds still in the outbox, left there for the harness.
fn pending_kinds(world: &mut World) -> String {
    let mut outbox = world.resource_mut::<Outbox>();
    let pending = outbox.take();
    let kinds: Vec<String> = pending
        .iter()
        .map(|entry| format!("{:?}", entry.packet.kind()))
        .collect();
    for entry in pending {
        outbox.send_packet(entry.to, entry.packet);
    }

    kinds.join(",")
}

pub(crate) fn table() -> VisionTable {
    let spec = |grid_width_m, range_m| VisionSpec { grid_width_m, range_m };
    VisionTable::from_rows(&[
        (VisionLevel::Normal, spec(100, 250)),
        (VisionLevel::LittleRemote, spec(250, 500)),
        (VisionLevel::Remote, spec(500, 1000)),
        (VisionLevel::Super, spec(1000, 4000)),
        (VisionLevel::Nearby, spec(20, 40)),
        (VisionLevel::SuperNearby, spec(10, 20)),
    ])
    .unwrap()
}

/// The 7.2 `Skiff_Normal_01` block.
const SKIFF_CONFIG: VehicleConfig = VehicleConfig {
    vehicle_type: VehicleType::Skiff,
    default_level: 30,
    server_buff_id: Some(SKIFF_BUFF.0),
    stamina: VehicleStamina {
        upper_limit: 240.0,
        dash_cost_per_s: 10.2,
        sprint_cost: 1.0,
        recover_per_s: 25.0,
        recover_wait_s: 1.5,
    },
    has_seats: true,
};

/// The 7.2 `Vehicle_RobotVacuum` block, without its team buff.
const ROBOT_VACUUM_CONFIG: VehicleConfig = VehicleConfig {
    vehicle_type: VehicleType::Natsaurus,
    server_buff_id: None,
    has_seats: false,
    ..SKIFF_CONFIG
};

const SAURIAN_CONFIG: VehicleConfig = VehicleConfig {
    vehicle_type: VehicleType::Natsaurus,
    server_buff_id: None,
    ..SKIFF_CONFIG
};

fn hp_row(id: GadgetId, gadget_type: &str, json_name: &str) -> GadgetRow {
    GadgetRow {
        json_name: json_name.to_owned(),
        ..gadget_row(id, gadget_type, "")
    }
}

fn gadget_row(id: GadgetId, gadget_type: &str, vision_level: &str) -> GadgetRow {
    GadgetRow {
        id,
        gadget_type: gadget_type.to_owned(),
        vision_level: vision_level.to_owned(),
        ..GadgetRow::default()
    }
}

fn gadget_tables() -> GadgetTables {
    let gadgets = vec![
        gadget_row(PLAIN, "Gadget", ""),
        gadget_row(GEAR, "Gear", ""),
        gadget_row(HALF_REMOTE, "Gadget", "VISION_LEVEL_HALF_REMOTE"),
        GadgetRow {
            json_name: "SceneObj_Chest_Default_Lv1".to_owned(),
            ..gadget_row(CHEST, "Chest", "VISION_LEVEL_LITTLE_REMOTE")
        },
        gadget_row(BLOSSOM_CHEST_GADGET, "Chest", ""),
        gadget_row(SEARCH_POINT, "Chest", ""),
        GadgetRow {
            json_name: "SearchPoint_HasAudio".to_owned(),
            ..gadget_row(AUDIO_SEARCH_POINT, "Chest", "")
        },
        GadgetRow {
            json_name: "SceneObj_Area_Nt_Property_Prop_NataCrudeChest_01".to_owned(),
            ..gadget_row(CRUDE_CHEST, "Chest", "")
        },
        gadget_row(REWARD_POINT, "GeneralRewardPoint", ""),
        gadget_row(FLOWER, "GatherObject", ""),
        gadget_row(GATHER_POINT, "GatherPoint", ""),
        gadget_row(NEARBY_PLANT, "GatherObject", "VISION_LEVEL_NEARBY"),
        gadget_row(SHY_PLANT, "GatherObject", ""),
        gadget_row(WORKTOP, "Worktop", ""),
        gadget_row(OFFERING_TREE, "OfferingGadget", ""),
        gadget_row(PROJECTOR, "Projector", ""),
        gadget_row(SCREEN, "Screen", ""),
        gadget_row(PLATFORM, "Platform", ""),
        gadget_row(QUEST_HARP, "QuestGadget", ""),
        GadgetRow {
            chain_id: SAKURA_CHAIN,
            ..gadget_row(THUNDER_SEED, "Gadget", "")
        },
        hp_row(VIEWPOINT, "ViewPoint", "ViewPoint"),
        gadget_row(ECHO_CONCH, "EchoShell", ""),
        gadget_row(OBELISK, "DeshretObeliskGadget", ""),
        gadget_row(UI_BOARD, "UIInteractGadget", ""),
        hp_row(MONSTER_WEAPON, "MonsterEquip", "MonEquip_Club"),
        hp_row(MONSTER_SPEAR, "MonsterEquip", "MonEquip_Spear"),
        gadget_row(BUTTERFLY, "EnvAnimal", ""),
        gadget_row(ROWLESS_BUTTERFLY, "EnvAnimal", ""),
        gadget_row(FIREFLY, "EnvAnimal", ""),
        gadget_row(DEFAULT_DROP, "Gadget", ""),
        gadget_row(MORA_DROP, "Gadget", ""),
        gadget_row(ORE_DROP, "GatherObject", ""),
        gadget_row(FAKE_DROP, "Gadget", ""),
        gadget_row(PARTICLE_DROP, "EnergyBall", ""),
        gadget_row(PHLOGISTON_BALL_DROP, "EnergyBall", ""),
        hp_row(SWORD_DROP, "Equip", "Weapon_Sword_Metal"),
        gadget_row(RELIC_DROP, "Gadget", ""),
        hp_row(CRATE, "Gadget", "Crate"),
        hp_row(REMOVABLE, "Gadget", "Removable"),
        hp_row(HP_CHEST, "Chest", "HpChest"),
        hp_row(ORE_VEIN, "GatherObject", "Ore"),
        gadget_row(LEVELED, "Gadget", ""),
        hp_row(SKIFF, "Vehicle", "Skiff_Normal_01"),
        hp_row(BOOTH, "CustomGadget", "Booth"),
        hp_row(SHED, "CustomGadget", "Shed"),
        hp_row(ROBOT_VACUUM, "Vehicle", "Vehicle_RobotVacuum"),
        gadget_row(PLAYER_TRAIN, "CurveMoveGadget", "VISION_LEVEL_REMOTE"),
        gadget_row(STATION_TRAIN, "CurveMoveGadget", "VISION_LEVEL_REMOTE"),
        gadget_row(QUEST_TRAIN, "CurveMoveGadget", "VISION_LEVEL_REMOTE"),
        hp_row(DRILLHEAD, "Vehicle", DRILLHEAD_JSON),
        hp_row(SAURIAN, "Vehicle", SAURIAN_JSON),
        hp_row(MOTH_SPIRIT, "Vehicle", SAURIAN_JSON),
        hp_row(SAURIAN_TOTEM, "Gadget", ""),
        gadget_row(CANNON, "Gadget", ""),
    ];
    let mut gathers: Vec<GatherRow> = GATHERS
        .iter()
        .map(
            |(point_type, is_forbid_guest, init_disable_interact)| GatherRow {
                point_type: *point_type,
                gadget_id: FLOWER,
                item_id: FLOWER_ITEM,
                refresh_id: 999930,
                is_forbid_guest: *is_forbid_guest,
                init_disable_interact: *init_disable_interact,
                ..GatherRow::default()
            },
        )
        .collect();
    for (point_type, save_type) in [
        (LOW_POINT, GatherSaveType::Low),
        (OWN_POINT, GatherSaveType::Own),
        (HIGH_POINT, GatherSaveType::High),
    ] {
        gathers.push(GatherRow {
            point_type,
            gadget_id: FLOWER,
            item_id: FLOWER_ITEM,
            save_type,
            ..GatherRow::default()
        });
    }

    gathers.push(GatherRow {
        point_type: IN_AIR_POINT,
        gadget_id: FLOWER,
        item_id: FLOWER_ITEM,
        point_location: "POINT_AIR".into(),
        ..GatherRow::default()
    });

    gathers.push(GatherRow {
        point_type: EXTRA_POINT,
        gadget_id: FLOWER,
        item_id: FLOWER_ITEM,
        extra_item_ids: vec![EXTRA_ITEM],
        ..GatherRow::default()
    });

    gathers.push(GatherRow {
        point_type: NEARBY_POINT,
        gadget_id: NEARBY_PLANT,
        item_id: FLOWER_ITEM,
        ..GatherRow::default()
    });

    gathers.push(GatherRow {
        point_type: 7001,
        gadget_id: ORE_DROP,
        item_id: ORE,
        ..GatherRow::default()
    });

    gathers.push(GatherRow {
        point_type: ORE_VEIN_POINT,
        gadget_id: ORE_VEIN,
        item_id: ORE,
        ..GatherRow::default()
    });

    gathers.push(GatherRow {
        point_type: 1008,
        gadget_id: SHY_PLANT,
        item_id: FLOWER_ITEM,
        init_disable_interact: true,
        ..GatherRow::default()
    });

    gathers.push(GatherRow {
        point_type: 9111,
        gadget_id: SEARCH_POINT,
        item_id: ItemId(100467),
        ..GatherRow::default()
    });

    let state = InteractAction {
        action_type: "INTERACT_ACTION_STATE".into(),
        param: vec![201, 0],
    };

    let widget = InteractCond {
        cond_type: "INTERACT_COND_WIDGET_ON".into(),
        param: vec!["1".into(), String::new()],
    };

    let interacts = vec![
        GadgetInteractRow {
            interact_id: 1,
            action_list: vec![state],
            is_mp_mode_interact: true,
            ..GadgetInteractRow::default()
        },
        GadgetInteractRow {
            interact_id: 2,
            cond_list: vec![widget],
            is_mp_mode_interact: true,
            ..GadgetInteractRow::default()
        },
        GadgetInteractRow {
            interact_id: 3,
            action_list: vec![InteractAction {
                action_type: "INTERACT_ACTION_STATE".into(),
                param: vec![201, 0],
            }],
            cost_items: vec![SHRINE_KEY],
            is_mp_mode_interact: true,
            ..GadgetInteractRow::default()
        },
        GadgetInteractRow {
            interact_id: 4,
            action_list: vec![
                InteractAction {
                    action_type: "INTERACT_ACTION_STATE".into(),
                    param: vec![201, 0],
                },
                InteractAction {
                    action_type: "INTERACT_ACTION_SET_GADGET_CHAIN_BUFF".into(),
                    param: vec![0, 0],
                },
            ],
            is_mp_mode_interact: true,
            is_guest_interact: true,
            ..GadgetInteractRow::default()
        },
        GadgetInteractRow {
            interact_id: 5,
            action_list: vec![InteractAction {
                action_type: "INTERACT_ACTION_STATE".into(),
                param: vec![201, 0],
            }],
            cond_list: vec![InteractCond {
                cond_type: "INTERACT_COND_PLAYER_LEVEL_GREATER_EQUAL_THAN".into(),
                param: vec!["45".into(), String::new()],
            }],
            is_mp_mode_interact: true,
            ..GadgetInteractRow::default()
        },
    ];

    GadgetTables {
        gadgets: ResourceTable::from_rows("GadgetExcelConfigData.json", gadgets).unwrap(),
        gathers: ResourceTable::from_rows("GatherExcelConfigData.json", gathers).unwrap(),
        interacts: ResourceTable::from_rows("GadgetInteractExcelConfigData.json", interacts)
            .unwrap(),
        configs: [
            ("Crate", 100.0),
            ("HpChest", 100.0),
            ("Ore", 99999.0),
            ("ViewPoint", 20.0),
            ("MonEquip_Club", 10.0),
            ("MonEquip_Spear", 10.0),
            ("Weapon_Sword_Metal", 9999999.0),
        ]
        .into_iter()
        .map(|(name, hp)| {
            let property = GadgetCombatProperty { hp, ..GadgetCombatProperty::default() };
            (name.to_owned(), property)
        })
        .collect::<GadgetConfigs>()
        .with_attach_point("MonEquip_Club", "equip01")
        .with_attach_point("MonEquip_Spear", "equip03")
        .with_vehicle("Skiff_Normal_01", SKIFF_CONFIG)
        .with_vehicle("Vehicle_RobotVacuum", ROBOT_VACUUM_CONFIG)
        .with_vehicle(SAURIAN_JSON, SAURIAN_CONFIG)
        .with_removable_by_client("Crate")
        .with_removable_by_client("Removable")
        .with_custom_slots("Booth", &[("Shed", 41)])
        .with_custom_slots("Shed", &[("Deco1", 51), ("Deco2", 52)]),
        props: ResourceTable::from_rows("GadgetPropExcelConfigData.json", vec![leveled_prop()])
            .unwrap(),
        curves: ResourceTable::from_rows("GadgetCurveExcelConfigData.json", vec![level_1_curve()])
            .unwrap(),
        snezhnaya_trains: snezhnaya_trains(),
        curve_paths: ResourceTable::from_rows("GadgetCurves.json", vec![gadget_curve()]).unwrap(),
        deshret_obelisks: ResourceTable::from_rows(
            "DeshretObeliskArgumentExcelConfigData.json",
            vec![DeshretObeliskRow {
                argument_id: OBELISK_ARGUMENT,
                group_id_list: vec![GroupId(7)],
                gadget_id_list: vec![CHEST],
            }],
        )
        .unwrap(),
        true_ice: ResourceTable::from_rows(
            "TrueIceResourceExcelConfigData.json",
            vec![TrueIceRow { gadget_id: CRATE, material: ICE_MATERIAL }],
        )
        .unwrap(),
        ..GadgetTables::default()
    }
}

/// 40 m around a corner.
fn gadget_curve() -> GadgetCurvePathRow {
    GadgetCurvePathRow {
        scene_id: BIG_WORLD,
        curve_id: GADGET_CURVE,
        points: vec![
            Vec3::new(150.0, 0.0, 150.0),
            Vec3::new(150.0, 0.0, 170.0),
            Vec3::new(170.0, 0.0, 170.0),
        ],
        ..GadgetCurvePathRow::default()
    }
}

fn snezhnaya_trains() -> SnezhnayaTrainTables {
    let overall = SnezhnayaTrainOverallRow { player_train_gadget_id: PLAYER_TRAIN };
    let track = SnezhnayaTrainTrackRow {
        id: 1,
        gadget_id: STATION_TRAIN,
        scene_id: BIG_WORLD,
        speed: 16.0,
        curve_ids: vec![1, 2],
    };
    let curves = vec![
        SnezhnayaTrackCurveRow {
            id: 1,
            route_ids: STATION_TRAIN_CURVE_ROUTES.to_vec(),
            ..SnezhnayaTrackCurveRow::default()
        },
        SnezhnayaTrackCurveRow {
            id: 2,
            route_ids: vec![371200039],
            ..SnezhnayaTrackCurveRow::default()
        },
        SnezhnayaTrackCurveRow {
            id: PATH_LEG,
            route_ids: vec![TRAIN_PATH],
            ..SnezhnayaTrackCurveRow::default()
        },
        SnezhnayaTrackCurveRow {
            id: PATH_ON_LEG,
            route_ids: vec![TRAIN_PATH_ON],
            first_through: TRAIN_PATH_ON_THROUGH,
            ..SnezhnayaTrackCurveRow::default()
        },
    ];
    let path = SnezhnayaTrainPathRow {
        id: TRAIN_PATH,
        scene_id: BIG_WORLD,
        points: vec![
            Vec3::new(150.0, 0.0, 150.0),
            Vec3::new(150.0, 0.0, 170.0),
            Vec3::new(170.0, 0.0, 170.0),
        ],
    };
    let path_on = SnezhnayaTrainPathRow {
        id: TRAIN_PATH_ON,
        scene_id: BIG_WORLD,
        points: vec![Vec3::new(170.0, 0.0, 170.0), Vec3::new(190.0, 0.0, 170.0)],
    };
    let path_far = SnezhnayaTrainPathRow {
        id: TRAIN_PATH_FAR,
        scene_id: BIG_WORLD,
        points: vec![Vec3::new(190.0, 0.0, 170.0), Vec3::new(290.0, 0.0, 170.0)],
    };
    let path_near = SnezhnayaTrainPathRow {
        id: TRAIN_PATH_NEAR,
        scene_id: BIG_WORLD,
        points: vec![Vec3::new(170.0, 0.0, 170.0), Vec3::new(180.0, 0.0, 170.0)],
    };
    let siding = SnezhnayaTrainPathRow {
        id: SIDING,
        scene_id: BIG_WORLD,
        points: vec![
            Vec3::new(150.0, 0.0, 130.0),
            Vec3::new(160.0, 0.0, 130.0),
            Vec3::new(160.0, 0.0, 145.0),
        ],
    };
    let station = |id, arrival: u32, siding| SnezhnayaTrainStationRow {
        id,
        scene_id: BIG_WORLD,
        siding,
        arrival_curves: vec![arrival],
    };
    let stations = vec![
        station(MID_STATION, TRAIN_PATH, 0),
        station(FAR_STATION, TRAIN_PATH_FAR, 0),
        station(SIDING_STATION, SIDING_ARRIVAL, SIDING),
        station(NEAR_STATION, TRAIN_PATH_NEAR, 0),
    ];
    let ride = SnezhnayaTrainRideRow {
        group_id: GroupId(RIDE_GROUP),
        config_id: ConfigId(1),
        legs: vec![PATH_LEG, PATH_ON_LEG],
    };

    SnezhnayaTrainTables {
        overall: ResourceTable::from_rows("SnezhnayaTrainOverall.json", vec![overall]).unwrap(),
        tracks: ResourceTable::from_rows("SnezhnayaTrainTrack.json", vec![track]).unwrap(),
        curves: ResourceTable::from_rows("SnezhnayaTrackToCurve.json", curves).unwrap(),
        paths: ResourceTable::from_rows(
            "SnezhnayaTrainCurves.json",
            vec![path, path_on, path_far, path_near, siding],
        )
        .unwrap(),
        stations: ResourceTable::from_rows("SnezhnayaTrainStationMap.json", stations).unwrap(),
        rides: ResourceTable::from_rows("SnezhnayaTrainRide.json", vec![ride]).unwrap(),
    }
}

/// The booth's slots and parts.
///
/// `Deco2` has no start part.
fn custom_home_tables() -> HomeTables {
    let slot = |slot_id, init_parts_id, optional: &[u32]| CustomSlotRow {
        slot_id,
        init_parts_id,
        optional_parts: optional.to_vec(),
        default_parts: vec![init_parts_id],
        is_necessary: init_parts_id != 0,
        ..CustomSlotRow::default()
    };
    let slots = vec![
        slot(41, SHED_PART, &[SHED_PART]),
        slot(51, PLAIN_PART, &[PLAIN_PART]),
        slot(52, 0, &[DECO_PART]),
    ];
    let config = |part: u32, gadget_id| CustomConfigRow {
        config_id: part,
        gadget_id,
        item_id: ItemId(part),
    };
    let configs = vec![
        config(SHED_PART, SHED),
        config(PLAIN_PART, PLAIN),
        config(DECO_PART, PLAIN),
    ];

    HomeTables {
        custom_slots: ResourceTable::from_rows("custom slots", slots).unwrap(),
        custom_configs: ResourceTable::from_rows("custom configs", configs).unwrap(),
        ..HomeTables::default()
    }
}

fn leveled_prop() -> GadgetPropRow {
    GadgetPropRow {
        id: LEVELED,
        hp: 100.0,
        hp_curve: "GROW_CURVE_HP".into(),
        ..GadgetPropRow::default()
    }
}

fn level_1_curve() -> GadgetCurveRow {
    let hp = GadgetCurveInfo {
        grow_curve: "GROW_CURVE_HP".to_owned(),
        arith: "ARITH_MULTI".to_owned(),
        value: 2.0,
    };
    GadgetCurveRow { level: 1, curve_infos: vec![hp] }
}

fn const_values() -> ConstValues {
    let row = |name: &str, slots: &[&str]| ConstValueRow {
        name: name.to_owned(),
        value: slots.iter().map(|slot| (*slot).to_owned()).collect(),
    };
    let rows = vec![
        row("CONST_VALUE_GADGET_INTERACT_CHECK_DISTANCE", &["5", ""]),
        row("CONST_VALUE_DISTANCE_CHECK", &["50", "900"]),
        row("CONST_VALUE_MP_BOSS_CHEST_COUNT_DOWN_PARAM", &["40", "10"]),
        row(
            "CONST_VALUE_ENV_ANIMAL_REFRESH",
            &["6", "40", "5", "5", "200", ""],
        ),
        row(
            "CONST_VALUE_FIREWORM_ESCAPE_PARMA",
            &["3", "5", "2", "", "", ""],
        ),
        row("CONST_VALUE_DEFAULT_MATERIAL_GADGET_ID", &["70600065", ""]),
        row(
            "CONST_VALUE_WORLD_LEVEL_FORMULA",
            &["-15", "15", "60", "", "", ""],
        ),
        row(
            "CONST_VALUE_CONDENSE_RESINRE_PLACE_RESIN_COUNT",
            &["220007", "20", "", "", "", ""],
        ),
        row(
            "CONST_VALUE_FRAGILE_RESIN_PARAM",
            &["107009", "20", "", "", "", ""],
        ),
        row(
            "CONST_VALUE_TIMING_RESIN_PARAM",
            &["107012", "20", "", "", "", ""],
        ),
        row(
            "CONST_VALUE_RESIN_PARAM",
            &["2000", "200", "8", "60", "50,100,100,150,200,200", ""],
        ),
        row(
            "CONST_VALUE_GATHER_SAVETYPE_TO_GATHERID",
            &["990000", "990010", "990020", "990030", "", ""],
        ),
        row(
            "CONST_VALUE_VEHICLE_CONFIG",
            &["30", "5", "1", "50", "10", ""],
        ),
        row("CONST_VALUE_VEHICLE_PHLOGISTON_LIMIT", &["50", ""]),
    ];

    ConstValues::from_rows("ConstValueExcelConfigData.json", rows).unwrap()
}

fn exploration_tables() -> ExplorationTables {
    let chest = |id, resin, chest_gadget_id, refresh_type| BlossomChestRow {
        id,
        resin,
        chest_gadget_id,
        refresh_type,
    };
    let chests = vec![
        chest(
            BLOSSOM_CHEST,
            20,
            BLOSSOM_CHEST_GADGET,
            BlossomRefreshType::Scoin,
        ),
        chest(
            FREE_BLOSSOM_CHEST,
            0,
            GadgetId(0),
            BlossomRefreshType::DragonSpineA,
        ),
    ];
    let refresh = |id, item_limit_type| BlossomRefreshRow {
        id,
        item_limit_type,
        ..BlossomRefreshRow::default()
    };
    let refreshes = vec![
        refresh(1, ItemLimitType::NONE),
        refresh(
            DRAGON_SPINE_REFRESH,
            ItemLimitType::ACTIVITY_DRAGON_SPINE_DROP,
        ),
    ];

    ExplorationTables {
        blossom_chests: ResourceTable::from_rows("BlossomChestExcelConfigData.json", chests)
            .unwrap(),
        blossom_refreshes: ResourceTable::from_rows(
            "BlossomRefreshExcelConfigData.json",
            refreshes,
        )
        .unwrap(),
        ..ExplorationTables::default()
    }
}

fn monster_tables() -> MonsterTables {
    let monster = |id, monster_type: &str, vision_level: &str| MonsterRow {
        id,
        monster_type: monster_type.to_owned(),
        vision_level: vision_level.to_owned(),
        equips: vec![GadgetId(0), GadgetId(0)],
        ..MonsterRow::default()
    };

    let hili = MonsterRow {
        affix: vec![9009],
        kill_drop_id: HILI_KILL_DROP,
        combat_config_hash: HILI_CONFIG.0,
        ..monster(HILI, "MONSTER_ORDINARY", "VISION_LEVEL_REMOTE")
    };

    let weapon_hili = MonsterRow {
        equips: vec![MONSTER_WEAPON, GadgetId(0)],
        ..monster(WEAPON_HILI, "MONSTER_ORDINARY", "")
    };

    let slime = MonsterRow {
        hp_drops: SLIME_HP_DROPS
            .iter()
            .zip([75.0, 50.0, 25.0])
            .map(|(drop_id, hp_percent)| HpDrop { drop_id: *drop_id, hp_percent })
            .collect(),
        ..monster(SLIME, "MONSTER_ORDINARY", "")
    };

    let grow = |prop_type, grow_curve: &str| PropGrowCurve {
        prop_type,
        grow_curve: grow_curve.to_owned(),
    };

    let mp_hili = MonsterRow {
        hp_base: 100.0,
        attack_base: 10.0,
        defense_base: 1.0,
        prop_grow_curves: vec![
            grow(FightProp::BaseHp, "GROW_CURVE_HP"),
            grow(FightProp::BaseAttack, "GROW_CURVE_ATTACK"),
            grow(FightProp::BaseDefense, "GROW_CURVE_DEFENSE"),
        ],
        mp_prop_id: 1,
        ..monster(MP_HILI, "MONSTER_ORDINARY", "")
    };

    let friendly = MonsterRow {
        combat_config_hash: FRIENDLY_CONFIG.0,
        ..monster(FRIENDLY, "MONSTER_ORDINARY", "")
    };

    let rows = vec![
        hili,
        friendly,
        slime,
        weapon_hili,
        mp_hili,
        monster(LIZARD, "MONSTER_ENV_ANIMAL", ""),
        monster(ROWLESS_ANIMAL, "MONSTER_ENV_ANIMAL", ""),
    ];
    let info = |grow_curve: &str| CurveInfo { grow_curve: grow_curve.to_owned(), value: 1.0 };
    let curve = |level| AvatarCurveRow {
        level,
        curve_infos: ["GROW_CURVE_HP", "GROW_CURVE_ATTACK", "GROW_CURVE_DEFENSE"]
            .map(info)
            .into(),
    };

    let mp_prop = |prop_type, prop_value| MultiPlayerProp { prop_type, prop_value };
    let mp = EntityMultiPlayerRow {
        id: 1,
        prop_per: vec![
            mp_prop(FightProp::HpMpPercent, vec![0.5, 1.0, 1.5]),
            mp_prop(FightProp::AttackMpPercent, vec![0.1, 0.25, 0.4]),
        ],
    };

    let tail = ItemCount { item: LIZARD_TAIL, count: 1 };
    let unset = ItemCount { item: ItemId(100084), count: 0 };
    let lizard = EnvAnimalGatherRow {
        animal_id: LIZARD.0,
        entity_type: AnimalEntity::Monster,
        gather_items: vec![tail, unset],
        ..EnvAnimalGatherRow::default()
    };

    let same_id_gadget = EnvAnimalGatherRow {
        animal_id: ROWLESS_ANIMAL.0,
        entity_type: AnimalEntity::Gadget,
        gather_items: vec![tail],
        ..EnvAnimalGatherRow::default()
    };

    let wing = ItemCount { item: BUTTERFLY_WING, count: 1 };
    let butterfly = EnvAnimalGatherRow {
        animal_id: BUTTERFLY.0,
        entity_type: AnimalEntity::Gadget,
        gather_items: vec![wing, unset],
        alive_time_s: 60,
        escape_radius_m: 4,
        escape_time_s: 1,
        exclude_weathers: "雨,雷雨".to_owned(),
    };

    let firefly = EnvAnimalGatherRow {
        animal_id: FIREFLY.0,
        entity_type: AnimalEntity::Gadget,
        gather_items: vec![wing],
        alive_time_s: 30,
        escape_radius_m: 3,
        escape_time_s: 3,
        ..EnvAnimalGatherRow::default()
    };

    let hilichurl_relationship = MonsterRelationshipRow {
        tag_str: "丘丘人".to_owned(),
        monster_rarity: "MONSTER_RARITY_SMALL_MONSTER".to_owned(),
        ..MonsterRelationshipRow::default()
    };

    MonsterTables {
        monsters: ResourceTable::from_rows("MonsterExcelConfigData.json", rows).unwrap(),
        curves: ResourceTable::from_rows(
            "MonsterCurveExcelConfigData.json",
            vec![curve(1), curve(TOP_CURVE_LEVEL)],
        )
        .unwrap(),
        multi_players: ResourceTable::from_rows("EntityMultiPlayerExcelConfigData.json", vec![mp])
            .unwrap(),
        env_animal_gathers: ResourceTable::from_rows(
            "EnvAnimalGatherExcelConfigData.json",
            vec![lizard, same_id_gadget, butterfly, firefly],
        )
        .unwrap(),
        drop_tag_limits: MonsterDropTagLimits::from_rows(
            "MonsterRelationshipExcelConfigData.json",
            vec![hilichurl_relationship],
        )
        .unwrap(),
        ..MonsterTables::default()
    }
}

fn material_rows() -> Vec<MaterialRow> {
    let row = |id, item_type, gadget_id| MaterialRow {
        id,
        item_type,
        stack_limit: 9999,
        gadget_id,
        ..MaterialRow::default()
    };
    vec![
        row(MORA, ItemType::Virtual, MORA_DROP),
        MaterialRow {
            is_split_drop: true,
            ..row(ORE, ItemType::Material, ORE_DROP)
        },
        MaterialRow {
            auto_enter_bag: Some(true),
            ..row(SIGIL, ItemType::Material, DEFAULT_DROP)
        },
        MaterialRow {
            auto_enter_bag: Some(true),
            material_type: MaterialType::FakeAbsorbate,
            ..row(FAKE, ItemType::Virtual, FAKE_DROP)
        },
        MaterialRow {
            use_on_gain: true,
            item_use: vec![ItemUse {
                use_op: ItemUseOp::AddAllEnergy,
                use_param: vec!["2".to_owned(), String::new()],
            }],
            ..row(PARTICLE, ItemType::Material, PARTICLE_DROP)
        },
        MaterialRow {
            use_on_gain: true,
            item_use: vec![ItemUse {
                use_op: ItemUseOp::AddPhlogiston,
                use_param: vec!["20".to_owned(), String::new()],
            }],
            ..row(PHLOGISTON_BALL, ItemType::Material, PHLOGISTON_BALL_DROP)
        },
        MaterialRow {
            use_on_gain: true,
            item_use: vec![ItemUse {
                use_op: ItemUseOp::AddPhlogiston,
                use_param: vec!["20".to_owned(), String::new()],
            }],
            ..row(PHLOGISTON_FOOD, ItemType::Material, GadgetId(0))
        },
        row(COIN, ItemType::Virtual, GadgetId(0)),
        row(LOST, ItemType::Material, GadgetId(70699999)),
    ]
}

/// The scene area of [`pack`], for a test that changes one of its tables.
pub(crate) fn scene_tables() -> SceneTables {
    let scene = SceneRow {
        id: BIG_WORLD,
        scene_type: SceneType::World,
        ..SceneRow::default()
    };
    let room = SceneRow {
        id: ROOM,
        scene_type: SceneType::Room,
        ..SceneRow::default()
    };

    let line = MaglevLineRow { id: MAGLEV_LINE, scene_id: BIG_WORLD };
    let light = ArcLightRow {
        id: ARC_LIGHT,
        scene_id: BIG_WORLD,
        group_id: ARC_LIGHT_START.0,
        config_id: ARC_LIGHT_START.1,
    };

    SceneTables {
        scenes: ResourceTable::from_rows("SceneExcelConfigData.json", vec![scene, room]).unwrap(),
        point_arrays: point_arrays(),
        routes: routes(),
        world_levels: world_levels(),
        refresh_policies: refresh_policies(),
        refresh_cycles: refresh_cycles(),
        maglev_lines: ResourceTable::from_rows("Server/MaglevLine.json", vec![line]).unwrap(),
        arc_lights: ResourceTable::from_rows("Server/ArcLight.json", vec![light]).unwrap(),
        ..SceneTables::default()
    }
}

/// The wolverine's two digs a day and the reindeer's warmth.
pub(crate) const DIG_CYCLE: u32 = 1002;
pub(crate) const WARMTH_CYCLE: u32 = 1001;

fn refresh_cycles() -> ResourceTable<RefreshCycleRow> {
    let cycle = |id, cd, limit| RefreshCycleRow { id, cd, limit, refresh_id: 990110 };
    let rows = vec![cycle(WARMTH_CYCLE, 900, 22), cycle(DIG_CYCLE, 300, 2)];

    ResourceTable::from_rows("RefreshCycleExcelConfigData.json", rows).unwrap()
}

/// The 7.2 gather policies, a 48 h interval, then 1, 2 and 3 day begins, and the cycles' day.
fn refresh_policies() -> ResourceTable<RefreshPolicyRow> {
    let policy = |id, refresh_type, time| RefreshPolicyRow { id, refresh_type, time: vec![time] };
    let rows = vec![
        policy(990000, RefreshType::Interval, 172_800),
        policy(990010, RefreshType::DayBeginInterval, 1),
        policy(990020, RefreshType::DayBeginInterval, 2),
        policy(990030, RefreshType::DayBeginInterval, 3),
        policy(990110, RefreshType::DayFourInterval, 1),
    ];

    ResourceTable::from_rows("RefreshPolicyExcelConfigData.json", rows).unwrap()
}

const HILI_CONFIG: (PathHash, &str) = (
    PathHash(1),
    "BinOutput/Monster/ConfigMonster_Hili_None_01.json",
);
const FRIENDLY_CONFIG: (PathHash, &str) =
    (PathHash(2), "BinOutput/Monster/ConfigMonster_Boar_01.json");

pub(crate) fn monster_configs() -> AbilityTables {
    let friendly = ConfigEntity {
        ai: ConfigAiBeta { friendliness: 1 },
        ..ConfigEntity::default()
    };
    let entities = [
        (HILI_CONFIG.1.to_owned(), ConfigEntity::default()),
        (FRIENDLY_CONFIG.1.to_owned(), friendly),
    ];

    let carried = LevelBankRow {
        id: 1,
        bank_id: CARRY_BANK,
        stuff: CARRY_STUFF.to_owned(),
        max: Some(1),
        values: vec!["SGV_Carried".to_owned()],
        ..LevelBankRow::default()
    };

    AbilityTables {
        entities: entities.into(),
        level_banks: ResourceTable::from_rows("Server/LevelBank.json", vec![carried]).unwrap(),
        ..AbilityTables::default()
    }
}

/// Gives `HILI`'s config these summon slots.
pub(crate) fn with_summon_tags(pack: &mut ResourcePack, tags: Vec<SummonTag>) {
    let mut tables = monster_configs();
    let hili = tables
        .entities
        .get_mut(HILI_CONFIG.1)
        .expect("the hili config is in the test pack");
    hili.combat.summon.summon_tags = tags;
    pack.set_ability(tables);
}

fn path_hashes() -> PathHashIndex {
    let rows = [HILI_CONFIG, FRIENDLY_CONFIG]
        .map(|(hash, path)| PathHashRow { hash, path: path.to_owned() });
    PathHashIndex::from_rows(rows.into()).unwrap()
}

/// `pack` with `json_name`'s gadget config starting on `tags`.
pub(crate) fn tagged_pack(json_name: &str, tags: &[&str]) -> ResourcePack {
    let ability = AbilityTables {
        gadgets: [(json_name.to_owned(), tagged_config(tags))].into(),
        ..AbilityTables::default()
    };
    let mut data = pack();
    data.set_ability(ability);

    data
}

/// `pack` with `HILI`'s monster config starting on `tags`.
pub(crate) fn tagged_monster_pack(tags: &[&str]) -> ResourcePack {
    let mut ability = monster_configs();
    ability
        .entities
        .insert(HILI_CONFIG.1.to_owned(), tagged_config(tags));

    let mut data = pack();
    data.set_ability(ability);

    data
}

pub(crate) const WEAPON_ABILITY: &str = "MonEquip_Test_Ability";

/// `pack` with each of `json_names`' gadget configs granting `WEAPON_ABILITY`.
pub(crate) fn weapon_ability_pack(json_names: &[&str]) -> ResourcePack {
    let config = ConfigAbility {
        name: WEAPON_ABILITY.to_owned(),
        hash: AbilityHash::of(WEAPON_ABILITY),
        is_dynamic: false,
        modifiers: Vec::new(),
        specials: BTreeMap::new(),
        sites: Sites::default(),
    };

    let gadget = ConfigEntity {
        abilities: vec![EntityAbility {
            ability_name: WEAPON_ABILITY.to_owned(),
            ..EntityAbility::default()
        }],
        ..ConfigEntity::default()
    };

    let mut ability = monster_configs();
    ability.configs = AbilityConfigs::from_configs("test", [config]).unwrap();
    for name in json_names {
        ability.gadgets.insert((*name).to_owned(), gadget.clone());
    }

    let mut data = pack();
    data.set_ability(ability);

    data
}

pub(crate) const OPERATE: (ModifierScope, InstancedModifierId) =
    (ModifierScope::Ability, InstancedModifierId(7));

/// `uid` operating through the `OPERATE` modifier.
pub(crate) fn operated_by(uid: Uid) -> Operator {
    Operator { uid, modifier: OPERATE }
}

const PHLOGISTON_ABILITY: &str = "Vehicle_Test_SpendOwnPhlogiston";

/// `pack` with each of `json_names`' gadget configs holding `ability` with `action` in it.
pub(crate) fn ability_pack(
    json_names: &[&str],
    ability: &str,
    action: ConfigAction,
) -> ResourcePack {
    let site = LocalId::AbilityAction { config: 0, action: 0 };
    let config = ConfigAbility {
        name: ability.to_owned(),
        hash: AbilityHash::of(ability),
        is_dynamic: false,
        modifiers: Vec::new(),
        specials: BTreeMap::new(),
        sites: [(site, Site::Action(action))].into_iter().collect(),
    };

    let gadget = ConfigEntity {
        abilities: vec![EntityAbility {
            ability_name: ability.to_owned(),
            ..EntityAbility::default()
        }],
        ..ConfigEntity::default()
    };

    let mut tables = monster_configs();
    tables.configs = AbilityConfigs::from_configs("test", [config]).unwrap();
    for name in json_names {
        tables.gadgets.insert((*name).to_owned(), gadget.clone());
    }

    let mut data = pack();
    data.set_ability(tables);

    data
}

/// `pack` with each of `json_names`' gadget configs spending their own `Vehicle` phlogiston.
pub(crate) fn phlogiston_pack(json_names: &[&str]) -> ResourcePack {
    let params = ChangePhlogistonActionParams {
        value: DynamicFloat::Const(0.6),
        cost_type: FrigidCostType::Cost,
        target_type: PhlogistonTarget::Vehicle,
    };

    let spend = ConfigAction {
        kind: ActionKind::ChangePhlogiston,
        type_name: ConfigTypeName("ChangePhlogiston".into()),
        target: ActionTarget::SelfEntity,
        predicates: Vec::new(),
        params: ActionParams::ChangePhlogiston(params),
    };

    ability_pack(json_names, PHLOGISTON_ABILITY, spend)
}

fn tagged_config(tags: &[&str]) -> ConfigEntity {
    let entity_tags = ConfigEntityTags {
        init_tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
    };
    ConfigEntity { entity_tags, ..ConfigEntity::default() }
}

/// The pack every harness world loads.
///
/// Drop tests read it directly too.
pub(crate) fn pack() -> ResourcePack {
    let mut pack = ResourcePack::for_tests("7.2.0");
    pack.set_ability(monster_configs());
    pack.set_avatar(open_shen_resources::AvatarTables::default());
    pack.set_scene(scene_tables());
    let relic = ReliquaryRow {
        id: RELIC,
        gadget_id: RELIC_DROP,
        ..ReliquaryRow::default()
    };

    let skiff_buff = BuffRow {
        server_buff_id: SKIFF_BUFF.0,
        server_buff_type: ServerBuffType::Team,
        time_s: -1.0,
        is_del_when_leave_scene: true,
        ..BuffRow::default()
    };

    pack.set_item(ItemTables {
        const_values: const_values(),
        buffs: ResourceTable::from_rows("ServerBuffExcelConfigData.json", vec![skiff_buff])
            .unwrap(),
        materials: ResourceTable::from_rows("MaterialExcelConfigData.json", material_rows())
            .unwrap(),
        reliquaries: ResourceTable::from_rows("ReliquaryExcelConfigData.json", vec![relic])
            .unwrap(),
        ..ItemTables::default()
    });

    let sword = WeaponRow {
        id: SWORD,
        gadget_id: SWORD_DROP,
        ..WeaponRow::default()
    };

    pack.set_weapon(WeaponTables {
        weapons: ResourceTable::from_rows("WeaponExcelConfigData.json", vec![sword]).unwrap(),
        ..WeaponTables::default()
    });

    pack.set_gadget(gadget_tables());
    pack.set_home(custom_home_tables());
    pack.set_monster(monster_tables());
    pack.set_path_hashes(path_hashes());
    pack.set_exploration(exploration_tables());
    let npcs = vec![NpcRow { id: NPC, ..NpcRow::default() }];
    pack.set_npc(NpcTables {
        npcs: ResourceTable::from_rows("NpcExcelConfigData.json", npcs).unwrap(),
    });

    let fix = ChestDropFixRow {
        scene_id: BIG_WORLD,
        group_id: GroupId(FIXED_GROUP),
        config_id: ConfigId(1),
        chest_drop_id: None,
        drop_tag: Some("low chest".to_owned()),
    };

    pack.set_drops(DropTables {
        drops: ResourceTable::from_rows("Server/DropTable.json", drop_rows()).unwrap(),
        chest_drops: chest_drops(),
        chest_drop_fixes: ChestDropFixes::from_rows("Server/ChestDropFix.json", vec![fix]).unwrap(),
        ..DropTables::default()
    });

    let kills = DungeonChallengeRow {
        id: 1,
        challenge_type: "CHALLENGE_KILL_COUNT".to_owned(),
        ..DungeonChallengeRow::default()
    };

    let triggers = DungeonChallengeRow {
        id: 2,
        challenge_type: "CHALLENGE_TRIGGER_COUNT".to_owned(),
        ..DungeonChallengeRow::default()
    };

    let challenges = vec![kills, triggers];
    pack.set_dungeon(DungeonTables {
        challenges: ResourceTable::from_rows("DungeonChallengeConfigData.json", challenges)
            .unwrap(),
        ..DungeonTables::default()
    });

    pack
}

/// 7.2's monster levels for world levels 1 and 8.
fn world_levels() -> ResourceTable<WorldLevelRow> {
    let row = |level, monster_level| WorldLevelRow { level, monster_level };
    let rows = vec![row(1, 26), row(8, 90)];

    ResourceTable::from_rows("WorldLevelExcelConfigData.json", rows).unwrap()
}

fn point_arrays() -> ScenePointArrays {
    let point = |point_id: u32, x: f32| PlatformPoint {
        point_id,
        position: Vec3::new(x, 0.0, 150.0),
        velocity: 2.0,
        arrive_range: 0.5,
        is_reach_event: point_id == 3,
        ..PlatformPoint::default()
    };
    let array = PointArray {
        point_array_id: POINT_ARRAY,
        platform_point_list: vec![point(1, 150.0), point(2, 160.0), point(3, 170.0)],
        ..PointArray::default()
    };
    let mut arrays = ScenePointArrays::default();
    arrays
        .insert("scene3_point_array.json", BIG_WORLD, vec![array])
        .unwrap();

    arrays
}

fn routes() -> SceneRoutes {
    let point = |x: f32, z: f32, velocity: f32| RouteWaypoint {
        pos: Vec3::new(x, 0.0, z),
        target_velocity: velocity,
        ..RouteWaypoint::default()
    };

    let route = |local_id, points| SceneRoute { local_id, points, ..SceneRoute::default() };
    let mut seelie: Vec<RouteWaypoint> = [150.0, 160.0, 170.0, 180.0, 190.0]
        .into_iter()
        .map(|x| point(x, 150.0, 10.0))
        .collect();
    seelie[2].reach_stop = true;
    seelie[4].reach_stop = true;
    seelie[4].has_reach_event = true;
    let mut round = vec![point(150.0, 150.0, 2.0), point(170.0, 150.0, 2.0)];
    round[1].rot_round_reach_dir = Vec3::new(0.0, 90.0, 0.0);
    round[1].rot_round_leave_dir = Vec3::new(0.0, 90.0, 0.0);
    let file = RouteFile {
        scene_id: BIG_WORLD,
        routes: vec![
            route(
                ALONG_X,
                vec![point(150.0, 150.0, 2.0), point(170.0, 150.0, 2.0)],
            ),
            route(
                ALONG_Z,
                vec![point(150.0, 150.0, 2.0), point(150.0, 170.0, 2.0)],
            ),
            route(SEELIE_ROUTE, seelie),
            route(
                HALF_BUILT_ROUTE,
                vec![
                    point(160.0, 150.0, 2.0),
                    point(170.0, 150.0, 0.0),
                    point(180.0, 150.0, 2.0),
                ],
            ),
            route(EMPTY_ROUTE, Vec::new()),
            SceneRoute {
                rot_type: RotType::Round,
                ..route(ROUND_ROUTE, round)
            },
        ],
    };

    SceneRoutes::from_files(
        "BinOutput/LevelDesign/Routes",
        vec![("scene3_routes.json".to_owned(), file)],
    )
    .unwrap()
}

/// Tag `low chest`: drop 3001 once from level 1, drop 3006 twice from level 6.
///
/// Tag `gone chest` names drop 3999, which no row holds, and the fallback tags follow 3.4 data.
///
/// Only the level 26 band of `解谜低级须弥` is made up, so a world level lift shows.
fn chest_drops() -> ChestDrops {
    let row = |drop_tag: &str, min_level, drop_id, drop_count, source_type| ChestDropRow {
        drop_tag: drop_tag.to_owned(),
        min_level,
        drop_id: DropId(drop_id),
        drop_count,
        source_type,
    };
    let rows = vec![
        row("low chest", 1, 3001, 1, 19),
        row("low chest", 6, 3006, 2, 19),
        row("gone chest", 1, 3999, 1, 19),
        row("解谜低级须弥", 1, 52040000, 1, 19),
        row("解谜低级须弥", 26, 52040500, 1, 19),
        row("解谜中级须弥", 1, 52042000, 1, 19),
        row("解谜高级须弥", 1, 52043000, 1, 19),
        row("解谜超级须弥", 1, 52044000, 1, 19),
        row("搜刮点解谜通用须弥", 1, 20000300, 1, 24),
        row("摩拉石箱须弥", 1, 8100300, 1, 19),
        row("无相之雷", 1, 401000000, 1, 34),
        row("公子", 1, 453000000, 1, 35),
    ];

    ChestDrops::from_rows("Server/ChestDrop.json", rows).unwrap()
}

/// One Mora each, but empty `1000100` as in 3.4 data, under the source types of 3.4 data's rows.
fn drop_rows() -> Vec<DropRow> {
    let row = |id, source_type| DropRow {
        id: DropId(id),
        random_type: 1,
        entries: vec![DropEntry {
            id: MORA.0,
            count: CountRange::Fixed(1),
            weight: 10_000,
        }],
        source_type: ItemLimitType(source_type),
        ..DropRow::default()
    };
    let empty = DropRow { entries: Vec::new(), ..row(1000100, 0) };

    vec![
        empty,
        row(2000, 0),
        row(3001, 19),
        row(3006, 19),
        row(52040000, 19),
        row(52040500, 19),
        row(52042000, 19),
        row(52043000, 19),
        row(52044000, 19),
        row(20000300, 24),
        row(8100300, 19),
        row(401000000, 34),
        row(453000000, 35),
    ]
}

fn sources(groups: &[(u32, Vec3, &str)]) -> Vec<(String, Vec<u8>)> {
    let mut block = String::from("groups = {\n");
    for (id, pos, _) in groups {
        let dynamic = GroupId(*id) == DYNAMIC_GROUP;
        block.push_str(&format!(
            "  {{ id = {id}, dynamic_load = {dynamic}, pos = {{ x = {}, y = {}, z = {} }} }},\n",
            pos.x, pos.y, pos.z
        ));
    }

    block.push('}');
    let mut files = vec![
        ("Scene/3/scene3.lua".to_owned(), SCENE_3.to_owned()),
        ("Scene/3/scene3_block1.lua".to_owned(), block),
        (
            "Scene/groups_replacement.lua".to_owned(),
            "replacements = {}".to_owned(),
        ),
    ];
    for (id, _, source) in groups {
        files.push((
            format!("Scene/3/scene3_group{id}.lua"),
            (*source).to_owned(),
        ));
    }

    files
        .into_iter()
        .map(|(path, source)| (path, source.into_bytes()))
        .collect()
}

fn levels() -> MemberLevels {
    let mut levels = MemberLevels::default();
    for gadget in [
        PLAIN,
        GEAR,
        HALF_REMOTE,
        CHEST,
        SEARCH_POINT,
        FLOWER,
        GATHER_POINT,
        WORKTOP,
        OFFERING_TREE,
        PROJECTOR,
        SCREEN,
        BUTTERFLY,
        ROWLESS_BUTTERFLY,
        FIREFLY,
        PLATFORM,
    ] {
        levels
            .gadgets
            .insert(gadget, RowLevel::Level(VisionLevel::Normal));
    }

    for monster in [
        HILI,
        FRIENDLY,
        SLIME,
        WEAPON_HILI,
        MP_HILI,
        LIZARD,
        ROWLESS_ANIMAL,
    ] {
        levels
            .monsters
            .insert(monster, RowLevel::Level(VisionLevel::Normal));
    }

    levels
}

pub(crate) struct Harness {
    pub world: World,
    registry: Arc<Registry>,
    tick: Schedule,
    react: Schedule,
    unread: Vec<Outbound>,
}

const RACE_TAG: u32 = 218;

/// A group of one member, whose `death` event counts for the race and which logs its end.
///
/// `kind` is `"gadgets"` or `"monsters"`, `member` its other fields.
pub(crate) fn race(kind: &str, member: &str, death: EventType) -> String {
    let death = death.lua_name();
    format!(
        "{kind} = {{ {{ config_id = 1, {member}, \
           pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
         triggers = {{ \
           {{ config_id = 11, name = \"won\", event = EventType.EVENT_CHALLENGE_SUCCESS, \
             source = \"\", action = \"action_won\", trigger_count = 0 }}, \
           {{ config_id = 12, name = \"lost\", event = EventType.EVENT_CHALLENGE_FAIL, \
             source = \"\", action = \"action_lost\", trigger_count = 0 }}, \
           {{ config_id = 13, name = \"counted\", event = EventType.{death}, \
             source = \"\", action = \"\", trigger_count = 0, tag = \"{RACE_TAG}\" }} }}\n\
         init_config = {{ suite = 1 }}\n\
         suites = {{ {{ {kind} = {{ 1 }}, triggers = {{ \"won\", \"lost\", \"counted\" }}, \
           rand_weight = 100 }} }}\n\
         function action_won(context, evt) Record(context, \"won\") end\n\
         function action_lost(context, evt) Record(context, \"lost\") end\n"
    )
}

impl Harness {
    /// Groups by id, block entry position and script source.
    pub fn new(groups: &[(u32, Vec3, &str)]) -> Self {
        Self::with_data(groups, pack())
    }

    /// [`Self::new`] over `data` in place of the small test pack.
    pub fn with_data(groups: &[(u32, Vec3, &str)], data: ResourcePack) -> Self {
        let cache = ScriptCache::preload(sources(groups));
        let sandbox = SandboxSpec {
            constants: [SANDBOX_TABLES, crate::SANDBOX_TABLES].concat(),
        };

        let mut startup = Vm::new(cache.clone(), &sandbox, VmLimits::default()).unwrap();
        let config = GroupLoadConfig::default();
        let scripts = load_scene_scripts(&mut startup, &[BIG_WORLD], &levels(), &table(), &config);
        let inputs = ScriptInputs { cache, limits: VmLimits::default() };
        let mut registrar = Registrar::new();
        registrar.add(TEST_PLUGIN);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: OWNER,
            kind: WorldKind::Big,
            seed: 7,
            data: Arc::new(data),
            now: START,
        };

        let layout = SceneLayout {
            begin: Vec2::new(0.0, 0.0),
            size: Vec2::new(2000.0, 2000.0),
            born_pos: Vec3::ZERO,
            born_rot: Vec3::ZERO,
            die_y: -500.0,
        };

        let parts = registry.new_world(&init, &|world| {
            world.insert_resource(table());
            world.insert_resource(inputs.clone());
            world.insert_resource(scripts.clone());
            world.insert_resource(config);
            world.insert_resource(VmInstallers(vec![install_probes]));
            world.insert_resource(Log::default());
            world.insert_resource(Sequence::default());
            world.insert_resource(SceneLayouts(Arc::new([(BIG_WORLD, layout)].into())));
        });

        let mut harness = Self {
            world: parts.world,
            registry,
            tick: parts.tick,
            react: parts.react,
            unread: Vec::new(),
        };

        harness.restore(OWNER, WorldRole::Owner);

        harness
    }

    fn restore(&mut self, uid: Uid, role: WorldRole) {
        self.registry
            .restore_player(&mut self.world, uid, &SaveEnvelope::default(), role)
            .unwrap();
    }

    pub fn add_guest(&mut self) {
        self.restore(GUEST, WorldRole::Guest);
    }

    /// The owner as if logged in from `envelope` instead of the empty save it started with.
    pub fn restore_owner(&mut self, envelope: &SaveEnvelope) {
        self.log_out_saved(OWNER);
        self.registry
            .restore_player(&mut self.world, OWNER, envelope, WorldRole::Owner)
            .unwrap();
    }

    /// A logout: the `Leaving` hooks, then the save the player leaves with.
    pub fn log_out_saved(&mut self, uid: Uid) -> SaveEnvelope {
        self.registry.extract_player(&mut self.world, uid).unwrap()
    }

    /// A periodic save, which leaves the player in the world.
    pub fn snapshot(&mut self, uid: Uid) {
        let player = self.player(uid);
        self.registry
            .snapshot_player(&mut self.world, player)
            .unwrap();
    }

    pub fn big_world(&mut self) -> Entity {
        get_or_spawn_scene_of_kind(&mut self.world, BIG_WORLD, SceneKind::BigWorld).unwrap()
    }

    pub fn room(&mut self) -> Entity {
        get_or_spawn_scene_of_kind(&mut self.world, ROOM, SceneKind::Room).unwrap()
    }

    pub fn player(&self, uid: Uid) -> Entity {
        self.world.resource::<PlayerIndex>().get(uid).unwrap()
    }

    /// In the scene with an active view, the load anchor and current avatar at `pos`.
    pub fn enter(&mut self, uid: Uid, scene: Entity, pos: Vec3) -> Entity {
        let player = self.player(uid);
        let root = *self.world.get::<SceneRoot>(scene).unwrap();
        self.world.entity_mut(player).insert(ScenePresence {
            scene,
            scene_id: root.id,
            kind: root.kind,
        });

        let avatar = spawn_object(&mut self.world, player, Guid::new(uid, 1)).unwrap();
        let spec = SpawnSpec {
            scene,
            category: EntityCategory::Avatar,
            transform: Transform { pos, rot: Vec3::ZERO },
            visibility: Visibility::Always,
            authority: AuthorityRule::Owner(uid),
            id: SpawnId::Allocate,
        };

        let meet = VisionContext { kind: VisionType::MEET, param: 0 };
        let avatar = spawn_entities(&mut self.world, vec![(Some(avatar), spec)], meet).unwrap()[0];
        let weapon_id = EntityId::new(EntityCategory::Weapon, u32::from(uid.0 as u16)).unwrap();
        // Without `Avatar`, leaving the scene despawns it as a plain entity.
        let marker = Avatar { avatar_id: AvatarId(10000007) };
        self.world.entity_mut(avatar).insert((
            marker,
            OnField { slot: 0, weapon_id },
            CurrentAvatar,
        ));
        activate_view(&mut self.world, player, None);
        set_anchor(&mut self.world, player, scene, pos);
        self.tick();

        avatar
    }

    /// Runs the registered notify handler for `msg` as `uid` sent it, then settles.
    pub fn notify<M: Command>(&mut self, uid: Uid, msg: M) {
        let ctx = HandlerCtx {
            uid,
            player: self.player(uid),
            client_seq: open_shen_types::ClientSeq(1),
            sent_ms: None,
        };

        let registry = self.registry.clone();
        let Some(Handler::Notify(handler)) = registry.handler(M::KIND) else {
            panic!("no notify handler for {:?}", M::KIND);
        };

        handler(&mut self.world, &ctx, msg.into());
        self.settle();
    }

    /// The `PlayerPhase::Leaving` hooks a logout runs before the save, with no settle.
    pub fn run_leaving_hooks(&mut self, uid: Uid) {
        let player = self.player(uid);
        self.registry
            .run_player_hooks(&mut self.world, PlayerPhase::Leaving, player);
    }

    /// World-combat's props and life with `hp` max HP, as a monster row with curves would give.
    pub fn give_hp(&mut self, entity: Entity, hp: f32) {
        let mut entry = self.world.entity_mut(entity);
        let mut props = FightProps::default();
        {
            let mut sources = entry.entry::<PropSources>().or_default().into_mut();
            let base = PropMap(vec![(FightProp::BaseHp, hp)]);
            PropSources::set(&mut sources, PropSource::Base, base);
            refresh(&mut props, &sources);
        }

        entry.insert((props, Life::ALIVE, HpGuards::default()));
    }

    pub fn walk(&mut self, avatar: Entity, pos: Vec3) {
        self.world.get_mut::<Transform>(avatar).unwrap().pos = pos;
        let player = owner_of(&self.world, avatar).unwrap().0;
        let scene = self.world.get::<ScenePresence>(player).unwrap().scene;
        set_anchor(&mut self.world, player, scene, pos);
        self.tick();
    }

    pub fn load(&mut self, scene: Entity, group: u32) -> Entity {
        let loaded = load_group(&mut self.world, scene, GroupId(group), GroupOrigin::Block);
        let group = loaded.unwrap();
        self.settle();

        group
    }

    pub fn group(&self, scene: Entity, group: u32) -> Option<Entity> {
        self.world
            .resource::<GroupIndex>()
            .get(GroupKey { scene, group: GroupId(group) })
    }

    pub fn gadget(&self, group: Entity, config: u32) -> Option<Entity> {
        open_shen_world_group::member(&self.world, group, MemberKind::Gadget, ConfigId(config))
    }

    pub fn monster(&self, group: Entity, config: u32) -> Option<Entity> {
        open_shen_world_group::member(&self.world, group, MemberKind::Monster, ConfigId(config))
    }

    pub fn npc(&self, group: Entity, config: u32) -> Option<Entity> {
        open_shen_world_group::member(&self.world, group, MemberKind::Npc, ConfigId(config))
    }

    pub fn entity_id(&self, entity: Entity) -> EntityId {
        self.world.get::<InScene>(entity).unwrap().id
    }

    /// Starts a race in `group` that one death of a member of `race` wins.
    pub fn begin_race(&mut self, group: Entity, death: EventType) {
        let (index, id) = (ChallengeIndex(666), ChallengeId(2));
        begin(
            &mut self.world,
            group,
            index,
            id,
            vec![death.code(), RACE_TAG, 1],
        )
        .unwrap();
        self.settle();
        self.log();
    }

    pub fn log(&mut self) -> Vec<String> {
        std::mem::take(&mut self.world.resource_mut::<Log>().0)
    }

    pub fn sequence(&mut self) -> Vec<String> {
        std::mem::take(&mut self.world.resource_mut::<Sequence>().0)
    }

    /// Takes everything sent and not yet read, as kinds in send order.
    pub fn sent_kinds(&mut self) -> Vec<MessageKind> {
        let pushed = self.world.resource_mut::<Outbox>().take();
        self.unread.extend(pushed);
        let unread = std::mem::take(&mut self.unread);

        unread.iter().map(|entry| entry.packet.kind()).collect()
    }

    pub fn events<E: Clone + Send + Sync + 'static>(&self) -> Vec<E> {
        self.world
            .get_resource::<Recorded<E>>()
            .map(|recorded| recorded.0.clone())
            .unwrap_or_default()
    }

    pub fn tick(&mut self) {
        self.tick.run(&mut self.world);
        self.settle();
    }

    pub fn settle(&mut self) {
        settle(
            &mut self.world,
            self.registry.routes(),
            &mut self.react,
            SettleLimits::default(),
        );
    }

    /// Moves the wall clock a second at a time, firing every due timer and settling after each.
    pub fn advance(&mut self, by: Duration) {
        let step = Duration::from_secs(1);
        let mut left = by;
        while !left.is_zero() {
            let now = self
                .world
                .resource::<WallClock>()
                .now()
                .saturating_add(left.min(step));
            left = left.saturating_sub(step);
            self.world.resource_mut::<WallClock>().set(now);
            advance_clocks(&mut self.world);
            let registry = self.registry.clone();
            let react = &mut self.react;
            fire_due(&mut self.world, &mut |world| {
                settle(world, registry.routes(), react, SettleLimits::default());
            });
        }
    }

    /// Asserts `id` died to `OWNER` then left with `VISION_DIE`, nothing between.
    pub fn assert_died_then_left(&mut self, id: EntityId) {
        let pushed = self.world.resource_mut::<Outbox>().take();
        self.unread.extend(pushed);

        let life = self
            .unread
            .iter()
            .position(|entry| entry.packet.kind() == MessageKind::LifeStateChangeNotify)
            .expect("no LifeStateChangeNotify sent");
        let next = self.unread.get(life + 1).map(|entry| entry.packet.kind());
        assert_eq!(next, Some(MessageKind::SceneEntityDisappearNotify));

        let died = LifeStateChangeNotify {
            entity_id: id.raw(),
            life_state: LifeState::Dead.code(),
            ..LifeStateChangeNotify::default()
        };

        assert_eq!(
            self.sent::<LifeStateChangeNotify>(),
            [(Recipient::Players(vec![OWNER]), died)]
        );

        let gone = self.sent::<SceneEntityDisappearNotify>();
        assert_eq!(gone.len(), 1);
        assert_eq!(gone[0].0, Recipient::Player(OWNER));
        assert_eq!(gone[0].1.entity_list, [id.raw()]);
        assert_eq!(gone[0].1.disappear_type, VisionType::DIE);
    }

    pub fn sent<M: Command>(&mut self) -> Vec<(Recipient, M)> {
        let pushed = self.world.resource_mut::<Outbox>().take();
        self.unread.extend(pushed);
        let (wanted, rest) = std::mem::take(&mut self.unread)
            .into_iter()
            .partition(|entry| entry.packet.kind() == M::KIND);
        self.unread = rest;

        wanted
            .into_iter()
            .map(|entry: Outbound| {
                let message = M::try_from(entry.packet).unwrap_or_else(|_| unreachable!());
                (entry.to, message)
            })
            .collect()
    }
}

/// What a `Harness` over the real pack needs loaded.
pub(crate) const HARNESS_AREAS: [Area; 10] = [
    Area::Avatar,
    Area::Weapon,
    Area::Item,
    Area::Scene,
    Area::Monster,
    Area::Gadget,
    Area::Npc,
    Area::Ability,
    Area::Drop,
    Area::Dungeon,
];

/// Loads the real pack, None while `OPEN_SHEN_TEST_PACK` is unset.
pub(crate) fn test_pack(areas: &[Area]) -> Option<ResourcePack> {
    let Some(path) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return None;
    };

    let config = ResourcesConfig { path: path.into() };

    Some(ResourcePack::load(&config, areas).expect("a pack that loads"))
}

/// A plain gadget entry, for the fields a test overrides.
pub(crate) fn gadget_script() -> open_shen_lua::GadgetScript {
    open_shen_lua::GadgetScript {
        config_id: ConfigId(1),
        gadget_id: PLAIN,
        pos: Vec3::ZERO,
        rot: Vec3::ZERO,
        level: 1,
        state: None,
        area_id: None,
        room: 0,
        drop_tag: None,
        drop_id: None,
        chest_drop_id: None,
        drop_count: None,
        boss_chest: None,
        is_blossom_chest: false,
        route_id: None,
        start_route: true,
        flow_platform: None,
        point_type: None,
        interact_id: None,
        owner: None,
        explore: None,
        is_oneoff: false,
        persistent: false,
        showcutscene: false,
        autopick: false,
        is_use_point_array: false,
        mark_flag: None,
        draft_id: None,
        offering_id: 0,
        vision_level: None,
        is_enable_interact: true,
        talk_state: 0,
        worktop_config: None,
        arguments: Vec::new(),
        is_guest_can_operate: false,
        fishing_id: None,
        fishing_areas: Vec::new(),
        guest_ban_drop: 0,
        crucible_config: None,
        server_global_values: BTreeMap::new(),
    }
}
