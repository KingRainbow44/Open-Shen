//! A world from the real scene, group, dungeon and script plugins, one group, a probe.

use std::sync::Arc;

use open_shen_ecs::persist::WorldRole;
use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{Table, Value};
use open_shen_lua::{LuaError, SandboxSpec, ScriptCache, ScriptEvent, Vm, VmLimits, host};
use open_shen_resources::{
    AbilityTables, AvatarTables, DropTables, DungeonRow, DungeonTables, GadgetTables, ItemTables,
    MonsterTables, NpcTables, ResourcePack, SceneRow, SceneTables, Table as ResourceTable,
    WeaponTables,
};
use open_shen_types::{DungeonId, GroupId, SceneId, SceneType, Uid, UnixMillis, Vec2, Vec3};
use open_shen_world_dungeon::{DungeonDef, DungeonPhase, DungeonScene, DungeonSettled};
use open_shen_world_group::consts::{EventType, SANDBOX_TABLES};
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::GroupOrigin;
use open_shen_world_group::load::{GroupLoadConfig, load_group};
use open_shen_world_group::scripts::{MemberLevels, load_scene_scripts};
use open_shen_world_group::{ScriptInputs, VmInstallers};
use open_shen_world_scene::aoi::{VisionLevel, VisionSpec, VisionTable};
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::{SceneLayout, SceneLayouts, get_or_spawn_scene_of_kind};

pub(crate) const OWNER: Uid = Uid(1);
pub(crate) const DUNGEON: DungeonId = DungeonId(6);
const GROUP: u32 = 7;
const SCENE: SceneId = SceneId(3);
const START: UnixMillis = UnixMillis(1_700_000_000_000);

const SCENE_3: &str = "
scene_config = {
    begin_pos = { x = 0.0, z = 0.0 },
    size = { x = 2000.0, z = 2000.0 },
    vision_anchor = { x = 0.0, z = 0.0 }
}
blocks = { 1 }
block_rects = { { min = { x = 0.0, z = 0.0 }, max = { x = 2000.0, z = 2000.0 } } }
";

const BLOCK: &str = "groups = { { id = 7, pos = { x = 150, y = 0, z = 150 } } }";

/// `EVENT_LUA_NOTIFY` runs `action_call`.
const GROUP_7: &str = "\
triggers = { { config_id = 100, name = \"call\", event = EventType.EVENT_LUA_NOTIFY, source = \"\",
    action = \"action_call\", trigger_count = 0 } }
init_config = { suite = 1 }
suites = { { triggers = { \"call\" }, rand_weight = 100 } }
";

/// What `Record(context, value)` wrote, each value through `tostring`.
#[derive(Resource, Debug, Default)]
struct Log(Vec<String>);

#[derive(Resource, Debug, Default)]
struct Settled(usize);

const TEST_PLUGIN: Plugin = Plugin {
    name: "test-script-world-dungeon",
    api: 1,
    build: |r| {
        r.add(crate::PLUGIN);
        r.on_event(count_settled);
        r.init_world(|world, _| {
            world.init_resource::<Settled>();
            world.resource_mut::<VmInstallers>().0.push(install_probe);
        });
    },
};

fn count_settled(world: &mut World, _: &DungeonSettled) {
    world.resource_mut::<Settled>().0 += 1;
}

fn install_probe(vm: &mut Vm) -> Result<(), LuaError> {
    let record = vm
        .lua()
        .create_function(|_, (context, value): (Table, Value)| {
            let text = value.to_string()?;
            host(&context, |world: &mut World| {
                world.resource_mut::<Log>().0.push(text);
            })
        })
        .map_err(|error| LuaError::Runtime {
            path: "probe".into(),
            message: error.to_string(),
        })?;
    vm.install_global("Record", Value::Function(record))
}

fn table() -> VisionTable {
    let spec = |grid_width_m, range_m| VisionSpec {
        grid_width_m,
        range_m,
    };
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

fn pack() -> ResourcePack {
    let mut pack = ResourcePack::for_tests("7.2.0");
    pack.set_ability(AbilityTables::default());
    pack.set_avatar(AvatarTables::default());
    pack.set_weapon(WeaponTables::default());
    pack.set_item(ItemTables::default());
    pack.set_gadget(GadgetTables::default());
    pack.set_monster(MonsterTables::default());
    pack.set_npc(NpcTables::default());
    pack.set_drops(DropTables::default());
    let scene = SceneRow {
        id: SCENE,
        scene_type: SceneType::World,
        ..SceneRow::default()
    };
    pack.set_scene(SceneTables {
        scenes: ResourceTable::from_rows("SceneExcelConfigData.json", vec![scene]).unwrap(),
        ..SceneTables::default()
    });
    let dungeon = DungeonRow {
        id: DUNGEON,
        scene_id: SCENE,
        involve_type: "INVOLVE_ONLY_SINGLE".to_owned(),
        ..DungeonRow::default()
    };
    pack.set_dungeon(DungeonTables {
        dungeons: ResourceTable::from_rows("DungeonExcelConfigData.json", vec![dungeon]).unwrap(),
        ..DungeonTables::default()
    });
    pack
}

fn sources(call: &str) -> Vec<(String, Vec<u8>)> {
    let group = format!("{GROUP_7}function action_call(context, evt)\n{call}\nend\n");
    [
        ("Scene/3/scene3.lua", SCENE_3.to_owned()),
        ("Scene/3/scene3_block1.lua", BLOCK.to_owned()),
        (
            "Scene/groups_replacement.lua",
            "replacements = {}".to_owned(),
        ),
        ("Scene/3/scene3_group7.lua", group),
    ]
    .into_iter()
    .map(|(path, source)| (path.to_owned(), source.into_bytes()))
    .collect()
}

pub(crate) struct Harness {
    pub world: World,
    registry: Arc<Registry>,
    react: Schedule,
    scene: Entity,
    group: Entity,
}

impl Harness {
    /// Group 7 loaded in scene 3, its `action_call` running `call`; no dungeon instance yet.
    pub fn new(call: &str) -> Self {
        let cache = ScriptCache::preload(sources(call));
        let sandbox = SandboxSpec {
            constants: SANDBOX_TABLES.to_vec(),
        };
        let mut startup = Vm::new(cache.clone(), &sandbox, VmLimits::default()).unwrap();
        let levels = MemberLevels::default();
        let config = GroupLoadConfig::default();
        let scripts = load_scene_scripts(&mut startup, &[SCENE], &levels, &table(), &config);
        let inputs = ScriptInputs {
            cache,
            limits: VmLimits::default(),
        };

        let mut registrar = Registrar::new();
        registrar.add(TEST_PLUGIN);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: OWNER,
            kind: WorldKind::Big,
            seed: 7,
            data: Arc::new(pack()),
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
            world.insert_resource(SceneLayouts(Arc::new([(SCENE, layout)].into())));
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
        let scene = get_or_spawn_scene_of_kind(&mut world, SCENE, SceneKind::BigWorld).unwrap();
        let group = load_group(&mut world, scene, GroupId(GROUP), GroupOrigin::Block).unwrap();
        let mut harness = Self {
            world,
            registry,
            react: parts.react,
            scene,
            group,
        };
        harness.settle();

        harness
    }

    /// Raises `EVENT_LUA_NOTIFY` on group 7 and returns what it recorded.
    pub fn call(&mut self) -> Vec<String> {
        let evt = ScriptEvent::default();
        let event = GroupEvent::new(EventType::LuaNotify, GroupTarget::Group(self.group), evt);
        raise(&mut self.world, event);
        self.settle();

        std::mem::take(&mut self.world.resource_mut::<Log>().0)
    }

    /// Puts `DUNGEON`'s instance on group 7's scene in `phase`.
    pub fn put_instance(&mut self, phase: DungeonPhase) {
        let def = DungeonDef::resolve(self.world.resource::<GameData>(), DUNGEON).unwrap();
        let mut instance = DungeonScene::new(def, OWNER, None);
        instance.phase = phase;
        self.world.entity_mut(self.scene).insert(instance);
    }

    pub fn phase(&self) -> DungeonPhase {
        self.world.get::<DungeonScene>(self.scene).unwrap().phase
    }

    pub fn settled(&self) -> usize {
        self.world.resource::<Settled>().0
    }

    fn settle(&mut self) {
        settle(
            &mut self.world,
            self.registry.routes(),
            &mut self.react,
            SettleLimits::default(),
        );
    }
}
