//! A world from the real scene, group, gadget and script plugins with a small gadget pack.

use std::sync::Arc;
use std::time::Duration;

use bevy_ecs::resource::Resource;
use open_shen_ecs::persist::WorldRole;
use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{Table, Value};
use open_shen_lua::{LuaError, SandboxSpec, ScriptCache, ScriptEvent, Vm, VmLimits, host};
use open_shen_proto::Command;
use open_shen_resources::{
    AbilityTables, AreaPolygon, DropSubfieldId, DropSubfieldRow, DropTables, DungeonChallengeRow,
    DungeonTables, EntitySubfieldRow, EnvironmentZone, EnvironmentZones, GadgetConfigs,
    GadgetControllerRow, GadgetRow, GadgetTables, GatherRow, ItemTables, MonsterRow, MonsterTables,
    PlatformPoint, PointArray, ResourcePack, RouteFile, RouteWaypoint, ScenePointArrays,
    SceneRoute, SceneRoutes, SceneRow, SceneTables, SnezhnayaTrainOverallRow,
    SnezhnayaTrainPathRow, SnezhnayaTrainTables, SubfieldDrops, SubfieldEntityType, SubfieldEntry,
    Table as ResourceTable, VehicleConfig, VehicleStamina, VehicleType, ZONE_AMBUSH_MONSTER,
};
use open_shen_types::{
    ConfigId, DropId, EntityId, FightProp, GadgetId, GroupId, ItemId, MonsterId, SceneId,
    SceneType, Uid, UnixMillis, Vec2, Vec3,
};
use open_shen_world_combat::{FightProps, HpGuards, Life, refresh};
use open_shen_world_group::ScriptInputs;
use open_shen_world_group::VmInstallers;
use open_shen_world_group::consts::EventType;
use open_shen_world_group::consts::SANDBOX_TABLES;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::{GroupOrigin, MemberKind};
use open_shen_world_group::load::{GroupLoadConfig, UnloadReason, load_group, unload_group};
use open_shen_world_group::scripts::{MemberLevels, RowLevel, load_scene_scripts};
use open_shen_world_scene::aoi::{VisionLevel, VisionSpec, VisionTable};
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::{SceneLayout, SceneLayouts, get_or_spawn_scene_of_kind};

pub(crate) const OWNER: Uid = Uid(1);
pub(crate) const BIG_WORLD: SceneId = SceneId(3);
const START: UnixMillis = UnixMillis(1_700_000_000_000);
const GROUP_POS: Vec3 = Vec3::new(150.0, 0.0, 150.0);
pub const AMBUSH_AREA: u32 = 4;

pub(crate) const PLAIN: GadgetId = GadgetId(70000001);
pub(crate) const WORKTOP: GadgetId = GadgetId(70360001);
/// Its row carries affix 9009.
pub(crate) const HILI: MonsterId = MonsterId(21010101);
/// Its row names controller `MonsterProbe`, `MONSTER_PROBE` below.
///
/// It drops `MoraDrop_Die` once.
pub(crate) const MOLE: MonsterId = MonsterId(28050201);
/// Holds a `PLAIN` weapon.
pub(crate) const ARMED: MonsterId = MonsterId(21020101);
pub(crate) const PLATFORM: GadgetId = GadgetId(70310006);
pub(crate) const GEAR: GadgetId = GadgetId(70000002);
pub(crate) const FLOWER: GadgetId = GadgetId(70520001);
/// Typed `Vehicle` with a vehicle config, 7.2's skiff.
pub(crate) const SKIFF: GadgetId = GadgetId(45001001);
/// Typed `CurveMoveGadget`, the player's own train.
pub(crate) const PLAYER_TRAIN: GadgetId = GadgetId(73094085);
/// A scene 3 train curve, 20 m along z from (150, 0, 150).
pub(crate) const TRAIN_CURVE: u32 = 371200099;
/// The gather row that makes `FLOWER` a gather point.
pub(crate) const FLOWER_POINT: u32 = 1001;
/// 7.2's challenge 201, a `CHALLENGE_TRIGGER_IN_TIME`.
pub(crate) const TRIGGER_IN_TIME: u32 = 201;
/// 7.2's challenge 1, a `CHALLENGE_KILL_COUNT`.
pub(crate) const KILL_COUNT: u32 = 1;
/// Scene 3's point array 900: points 1 to 3 along x, point 2 turned 90 degrees.
pub(crate) const POINT_ARRAY: u32 = 900;

const SCENE_3: &str = "
scene_config = {
    begin_pos = { x = 0.0, z = 0.0 },
    size = { x = 2000.0, z = 2000.0 },
    vision_anchor = { x = 0.0, z = 0.0 }
}
blocks = { 1 }
block_rects = { { min = { x = 0.0, z = 0.0 }, max = { x = 2000.0, z = 2000.0 } } }
";

/// What `Record(context, value)` wrote, each value through `tostring`.
#[derive(Resource, Debug, Default)]
struct Log(Vec<String>);

const TEST_PLUGIN: Plugin = Plugin {
    name: "test-script-world-gadget",
    api: 1,
    build: |r| {
        r.add(crate::PLUGIN);
        r.init_world(|world, _| {
            world.resource_mut::<VmInstallers>().0.push(install_probe);
        });
    },
};

fn install_probe(vm: &mut Vm) -> Result<(), LuaError> {
    let record = vm
        .lua()
        .create_function(|_, (context, value): (Table, Value)| {
            let text = value.to_string()?;
            host(&context, |world: &mut World| {
                world.resource_mut::<Log>().0.push(text);
            })
        })
        .map_err(|error| LuaError::Runtime { path: "probe".into(), message: error.to_string() })?;

    vm.install_global("Record", Value::Function(record))
}

fn table() -> VisionTable {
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

/// `controllers` names each gadget's `Gadget/<name>.lua`, as `Server/GadgetController.json`.
fn pack(controllers: &[Controller]) -> ResourcePack {
    let mut pack = ResourcePack::for_tests("7.2.0");
    pack.set_ability(AbilityTables::default());
    let scene = SceneRow {
        id: BIG_WORLD,
        scene_type: SceneType::World,
        ..SceneRow::default()
    };

    pack.set_scene(SceneTables {
        scenes: ResourceTable::from_rows("SceneExcelConfigData.json", vec![scene]).unwrap(),
        point_arrays: point_arrays(),
        routes: routes(),
        environment_zones: [(BIG_WORLD, ambush_zones())].into(),
        ..SceneTables::default()
    });

    pack.set_item(ItemTables::default());
    let row = |id, gadget_type: &str| GadgetRow {
        id,
        gadget_type: gadget_type.to_owned(),
        ..GadgetRow::default()
    };

    let gadgets = vec![
        row(PLAIN, "Gadget"),
        row(WORKTOP, "Worktop"),
        row(PLATFORM, "Platform"),
        row(GEAR, "Gear"),
        row(FLOWER, "GatherObject"),
        GadgetRow {
            json_name: "Skiff_Normal_01".to_owned(),
            ..row(SKIFF, "Vehicle")
        },
        row(PLAYER_TRAIN, "CurveMoveGadget"),
    ];
    let skiff = VehicleConfig {
        vehicle_type: VehicleType::Skiff,
        default_level: 30,
        server_buff_id: None,
        stamina: VehicleStamina { upper_limit: 240.0, ..VehicleStamina::default() },
        has_seats: true,
    };

    let flower = GatherRow {
        point_type: FLOWER_POINT,
        gadget_id: FLOWER,
        item_id: ItemId(101001),
        ..GatherRow::default()
    };

    let controllers = controllers
        .iter()
        .map(|(gadget_id, name, _)| GadgetControllerRow {
            gadget_id: *gadget_id,
            server_controller: (*name).to_owned(),
        })
        .collect();
    pack.set_gadget(GadgetTables {
        gadgets: ResourceTable::from_rows("GadgetExcelConfigData.json", gadgets).unwrap(),
        gathers: ResourceTable::from_rows("GatherExcelConfigData.json", vec![flower]).unwrap(),
        controllers: ResourceTable::from_rows("Server/GadgetController.json", controllers).unwrap(),
        configs: GadgetConfigs::default().with_vehicle("Skiff_Normal_01", skiff),
        snezhnaya_trains: player_train(),
        ..GadgetTables::default()
    });

    let hili = MonsterRow {
        id: HILI,
        monster_type: "MONSTER_ORDINARY".to_owned(),
        affix: vec![9009],
        ..MonsterRow::default()
    };

    let mole = MonsterRow {
        id: MOLE,
        monster_type: "MONSTER_ORDINARY".to_owned(),
        server_script: "MonsterProbe".to_owned(),
        ..MonsterRow::default()
    };

    let armed = MonsterRow {
        id: ARMED,
        monster_type: "MONSTER_ORDINARY".to_owned(),
        equips: vec![PLAIN],
        ..MonsterRow::default()
    };

    let monsters = vec![hili, mole, armed];
    pack.set_monster(MonsterTables {
        monsters: ResourceTable::from_rows("MonsterExcelConfigData.json", monsters).unwrap(),
        ..MonsterTables::default()
    });

    pack.set_drops(DropTables { subfields: subfields(), ..DropTables::default() });
    let barrels = DungeonChallengeRow {
        id: TRIGGER_IN_TIME,
        challenge_type: "CHALLENGE_TRIGGER_IN_TIME".to_owned(),
        ..DungeonChallengeRow::default()
    };

    let kills = DungeonChallengeRow {
        id: KILL_COUNT,
        challenge_type: "CHALLENGE_KILL_COUNT".to_owned(),
        ..DungeonChallengeRow::default()
    };

    pack.set_dungeon(DungeonTables {
        challenges: ResourceTable::from_rows(
            "DungeonChallengeConfigData.json",
            vec![kills, barrels],
        )
        .unwrap(),
        ..DungeonTables::default()
    });

    pack
}

fn player_train() -> SnezhnayaTrainTables {
    let overall = SnezhnayaTrainOverallRow { player_train_gadget_id: PLAYER_TRAIN };
    let path = SnezhnayaTrainPathRow {
        id: TRAIN_CURVE,
        scene_id: BIG_WORLD,
        points: vec![Vec3::new(150.0, 0.0, 150.0), Vec3::new(150.0, 0.0, 170.0)],
    };

    SnezhnayaTrainTables {
        overall: ResourceTable::from_rows("SnezhnayaTrainOverall.json", vec![overall]).unwrap(),
        paths: ResourceTable::from_rows("SnezhnayaTrainCurves.json", vec![path]).unwrap(),
        ..SnezhnayaTrainTables::default()
    }
}

/// One `ZONE_AMBUSH_MONSTER` zone of level-1 area `AMBUSH_AREA`, 0 to 300 on x and z.
fn ambush_zones() -> EnvironmentZones {
    let corners = [(0.0, 0.0), (300.0, 0.0), (300.0, 300.0), (0.0, 300.0)];
    let zone = EnvironmentZone {
        area_id: AMBUSH_AREA,
        polygon: AreaPolygon {
            road_points: corners.map(|(x, z)| Vec3::new(x, 0.0, z)).to_vec(),
        },
        zone_bits: ZONE_AMBUSH_MONSTER,
        ..EnvironmentZone::default()
    };

    EnvironmentZones { zones: vec![zone] }
}

/// `PLAIN` drops subfield `Ore_Dig` once, `MOLE` `MoraDrop_Die` once.
fn subfields() -> SubfieldDrops {
    let drop = DropSubfieldRow {
        id: DropSubfieldId(101),
        max_level: 1000,
        drop_id: DropId(21000400),
        source_type: 0,
    };
    let plain = EntitySubfieldRow {
        entity_type: SubfieldEntityType::Gadget,
        entity_id: PLAIN.0,
        max_count: 1,
        subfields: vec![SubfieldEntry {
            name: "Ore_Dig".to_owned(),
            drop_subfield_id: DropSubfieldId(101),
        }],
    };
    let mole = EntitySubfieldRow {
        entity_type: SubfieldEntityType::Monster,
        entity_id: MOLE.0,
        max_count: 1,
        subfields: vec![SubfieldEntry {
            name: "MoraDrop_Die".to_owned(),
            drop_subfield_id: DropSubfieldId(101),
        }],
    };
    let entities = vec![plain, mole];

    SubfieldDrops::from_rows("Server/EntityDropSubfield.json", vec![drop], entities).unwrap()
}

/// Scene routes 7 and 8, one way from the group's position.
fn routes() -> SceneRoutes {
    let route = |local_id, to: Vec3| SceneRoute {
        local_id,
        points: [GROUP_POS, to]
            .map(|pos| RouteWaypoint {
                pos,
                target_velocity: 2.0,
                ..RouteWaypoint::default()
            })
            .to_vec(),
        ..SceneRoute::default()
    };
    let file = RouteFile {
        scene_id: BIG_WORLD,
        routes: vec![
            route(7, Vec3::new(170.0, 0.0, 150.0)),
            route(8, Vec3::new(150.0, 0.0, 170.0)),
        ],
    };
    let files = vec![("scene3_routes.json".to_owned(), file)];

    SceneRoutes::from_files("BinOutput/LevelDesign/Routes", files).unwrap()
}

fn point_arrays() -> ScenePointArrays {
    let point = |point_id: u32, x: f32, yaw: f32| PlatformPoint {
        point_id,
        position: Vec3::new(x, 0.0, 150.0),
        rotation: Vec3::new(0.0, yaw, 0.0),
        velocity: 2.0,
        ..PlatformPoint::default()
    };
    let array = PointArray {
        point_array_id: POINT_ARRAY,
        platform_point_list: vec![
            point(1, 150.0, 0.0),
            point(2, 160.0, 90.0),
            point(3, 170.0, 0.0),
        ],
        ..PointArray::default()
    };
    let mut arrays = ScenePointArrays::default();
    arrays
        .insert("scene3_point_array.json", BIG_WORLD, vec![array])
        .unwrap();

    arrays
}

fn sources(groups: &[(u32, &str)], controllers: &[Controller]) -> Vec<(String, Vec<u8>)> {
    let mut block = String::from("groups = {\n");
    for (id, _) in groups {
        block.push_str(&format!(
            "  {{ id = {id}, pos = {{ x = {}, y = {}, z = {} }} }},\n",
            GROUP_POS.x, GROUP_POS.y, GROUP_POS.z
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
    for (id, source) in groups {
        files.push((
            format!("Scene/3/scene3_group{id}.lua"),
            (*source).to_owned(),
        ));
    }

    files.push((
        "Monster/MonsterProbe.lua".to_owned(),
        MONSTER_PROBE.to_owned(),
    ));
    for (_, name, source) in controllers {
        let path = format!("Gadget/{name}.lua");
        if !files.iter().any(|(held, _)| *held == path) {
            files.push((path, (*source).to_owned()));
        }
    }

    files
        .into_iter()
        .map(|(path, source)| (path, source.into_bytes()))
        .collect()
}

/// A gadget, its controller's name and the controller's source.
pub(crate) type Controller<'a> = (GadgetId, &'a str, &'a str);

pub(crate) struct Harness {
    pub world: World,
    registry: Arc<Registry>,
    react: Schedule,
    scene: Entity,
}

impl Harness {
    pub fn new(groups: &[(u32, &str)]) -> Self {
        Self::with_controllers(groups, &[])
    }

    pub fn with_controllers(groups: &[(u32, &str)], controllers: &[Controller]) -> Self {
        let cache = ScriptCache::preload(sources(groups, controllers));
        let sandbox = SandboxSpec {
            constants: [SANDBOX_TABLES, open_shen_world_gadget::SANDBOX_TABLES].concat(),
        };

        let mut startup = Vm::new(cache.clone(), &sandbox, VmLimits::default()).unwrap();
        let mut levels = MemberLevels::default();
        for gadget in [PLAIN, WORKTOP, PLATFORM, GEAR, FLOWER] {
            levels
                .gadgets
                .insert(gadget, RowLevel::Level(VisionLevel::Normal));
        }

        for monster in [HILI, MOLE] {
            levels
                .monsters
                .insert(monster, RowLevel::Level(VisionLevel::Normal));
        }

        let config = GroupLoadConfig::default();
        let scripts = load_scene_scripts(&mut startup, &[BIG_WORLD], &levels, &table(), &config);
        let inputs = ScriptInputs { cache, limits: VmLimits::default() };
        let mut registrar = Registrar::new();
        registrar.add(TEST_PLUGIN);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: OWNER,
            kind: WorldKind::Big,
            seed: 7,
            data: Arc::new(pack(controllers)),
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
            world.insert_resource(Log::default());
            world.insert_resource(SceneLayouts(Arc::new([(BIG_WORLD, layout)].into())));
        });

        let mut world = parts.world;
        registry
            .restore_player(
                &mut world,
                OWNER,
                &SaveEnvelope::default(),
                WorldRole::Owner,
            )
            .unwrap();
        let scene = get_or_spawn_scene_of_kind(&mut world, BIG_WORLD, SceneKind::BigWorld).unwrap();

        Self { world, registry, react: parts.react, scene }
    }

    pub fn load(&mut self, group: u32) -> Entity {
        let loaded = load_group(
            &mut self.world,
            self.scene,
            GroupId(group),
            GroupOrigin::Block,
        );
        let group = loaded.unwrap();
        self.settle();
        self.log();

        group
    }

    /// Raises `EVENT_LUA_NOTIFY` on the group and settles.
    pub fn notify(&mut self, group: Entity) {
        self.raise(group, EventType::LuaNotify, ScriptEvent::default());
    }

    pub fn raise(&mut self, group: Entity, kind: EventType, evt: ScriptEvent) {
        let event = GroupEvent::new(kind, GroupTarget::Group(group), evt);
        raise(&mut self.world, event);
        self.settle();
    }

    pub fn unload(&mut self, group: Entity) {
        unload_group(&mut self.world, group, UnloadReason::OutOfRange);
        self.settle();
    }

    pub fn gadget(&self, group: Entity, config: u32) -> Option<Entity> {
        open_shen_world_group::member(&self.world, group, MemberKind::Gadget, ConfigId(config))
    }

    pub fn monster(&self, group: Entity, config: u32) -> Option<Entity> {
        open_shen_world_group::member(&self.world, group, MemberKind::Monster, ConfigId(config))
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

    pub fn player(&self) -> Entity {
        self.world.resource::<PlayerIndex>().get(OWNER).unwrap()
    }

    pub fn scene(&self) -> Entity {
        self.scene
    }

    pub fn entity_id(&self, entity: Entity) -> EntityId {
        self.world.get::<InScene>(entity).unwrap().id
    }

    /// World-combat's props and life with `hp` max HP, as a row with curves would give.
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

    /// Drains the outbox, counting the packets of `M`.
    pub fn sent_count<M: Command>(&mut self) -> usize {
        let sent = self.world.resource_mut::<Outbox>().take();
        sent.iter()
            .filter(|entry| entry.packet.kind() == M::KIND)
            .count()
    }

    pub fn log(&mut self) -> Vec<String> {
        std::mem::take(&mut self.world.resource_mut::<Log>().0)
    }

    pub fn settle(&mut self) {
        settle(
            &mut self.world,
            self.registry.routes(),
            &mut self.react,
            SettleLimits::default(),
        );
    }
}

/// One controller for `PLAIN` and `GEAR`.
///
/// `param1` picks what `OnClientExecuteReq` does.
pub(crate) const PROBE: &str = "\
count = 0
function OnClientExecuteReq(context, a, b, c)
    if a == 1 then
        Record(context, ScriptLib.GetContextGadgetConfigId(context))
        Record(context, ScriptLib.GetContextGadgetEntityId(context))
        Record(context, ScriptLib.GetGadgetState(context))
        local args = ScriptLib.GetGadgetArguments(context)
        Record(context, #args .. ' ' .. args[1] .. ' ' .. args[2])
        Record(context, ScriptLib.GetGadgetStateBeginTime(context))
    elseif a == 2 then
        Record(context, ScriptLib.SetGadgetState(context, 201))
        Record(context, ScriptLib.GetGadgetState(context))
    elseif a == 3 then
        Record(context, ScriptLib.ResetGadgetState(context, 201))
    elseif a == 4 then
        Record(context, ScriptLib.SetGearStartValue(context, b))
        Record(context, ScriptLib.GetGearStartValue(context))
        Record(context, ScriptLib.SetGearStopValue(context, c))
        Record(context, ScriptLib.GetGearStopValue(context))
    elseif a == 6 then
        count = count + 1
        Record(context, count)
    elseif a == 7 and b == 7 then
        Record(context, 'by ' .. context.uid)
    elseif a == 11 then
        Record(context, ScriptLib.DropSubfield(context, { subfield_name = '' }))
        Record(context, ScriptLib.DropSubfield(context, {}))
        Record(context, ScriptLib.DropSubfield(context, { subfield_name = 'Ore_Dig' }))
        Record(context, ScriptLib.DropSubfield(context, { subfield_name = 'Ore_Dig' }))
    else
        Record(context, 'exec ' .. a .. ' ' .. b .. ' ' .. c .. ' ' .. context.group_id)
    end
end
function OnDie(context, element_type, strike_type)
    Record(context, 'die ' .. element_type .. ' ' .. strike_type .. ' '
        .. ScriptLib.GetContextGadgetConfigId(context) .. ' ' .. context.group_id)
end
function OnBeHurt(context, element_type, strike_type, is_host)
    Record(context, 'hurt ' .. element_type .. ' ' .. strike_type .. ' ' .. tostring(is_host)
        .. ' ' .. context.group_id .. ' ' .. context.uid)
end
function OnTimer(context, now)
    Record(context, 'timer ' .. context.group_id .. ' ' .. now .. ' '
        .. ScriptLib.GetContextGadgetConfigId(context))
end
";

/// `MOLE`'s controller.
///
/// Its drop needs the monster still in its scene.
const MONSTER_PROBE: &str = "\
function OnDie(context, element_type, strike_type)
    Record(context, 'die ' .. element_type .. ' ' .. strike_type .. ' ' .. context.group_id .. ' '
        .. ScriptLib.DropSubfield(context, { subfield_name = 'MoraDrop_Die' }))
end
";

/// Group 7: `PLAIN` 1 (arguments 4, 5), `GEAR` 2, `WORKTOP` 3 (no functions), `FLOWER` 4 (none).
pub(crate) fn controller_harness(action: &str) -> (Harness, Entity) {
    let group = format!(
        "gadgets = {{\n\
           {{ config_id = 1, gadget_id = {PLAIN}, pos = {{ x = 150, y = 0, z = 150 }}, level = 1, \
              arguments = {{ 4, 5 }} }},\n\
           {{ config_id = 2, gadget_id = {GEAR}, pos = {{ x = 151, y = 0, z = 150 }}, level = 1 }},\n\
           {{ config_id = 3, gadget_id = {WORKTOP}, pos = {{ x = 152, y = 0, z = 150 }}, level = 1 }},\n\
           {{ config_id = 4, gadget_id = {FLOWER}, pos = {{ x = 153, y = 0, z = 150 }}, level = 1, \
              point_type = {FLOWER_POINT} }},\n\
         }}\n\
         triggers = {{ {{ config_id = 100, name = \"call\", event = EventType.EVENT_LUA_NOTIFY, \
           source = \"\", action = \"action_call\", trigger_count = 0 }} }}\n\
         init_config = {{ suite = 1 }}\n\
         suites = {{ {{ gadgets = {{ 1, 2, 3, 4 }}, triggers = {{ \"call\" }}, rand_weight = 100 }} }}\n\
         function action_call(context, evt)\n{action}\nend\n"
    );
    let controllers = [
        (PLAIN, "probe", PROBE),
        (GEAR, "probe", PROBE),
        (WORKTOP, "bare", "local unused = 0"),
    ];
    let mut harness = Harness::with_controllers(&[(7, group.as_str())], &controllers);
    let loaded = harness.load(7);

    (harness, loaded)
}
