//! A world from the real scene, group, dungeon and script plugins, one group, a probe.

use std::sync::Arc;

use open_shen_ecs::persist::WorldRole;
use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{Table, Value};
use open_shen_lua::{LuaError, SandboxSpec, ScriptCache, ScriptEvent, Vm, VmLimits, host};
use open_shen_resources::{
    AbilityTables, AvatarTables, DropTables, DungeonRosterPool, DungeonRosterRow, DungeonRow,
    DungeonTables, GadgetTables, ItemTables, LocalTime, MonsterTables, NpcTables, ResourcePack,
    ScenePoint, ScenePointKind, ScenePoints, SceneRow, SceneTables, Table as ResourceTable,
    WeaponTables,
};
use open_shen_types::{
    AvatarId, DungeonId, EntityCategory, EntityId, GroupId, Guid, PointId, SceneId, SceneType, Uid,
    UnixMillis, Vec2, Vec3,
};
use open_shen_world_dungeon::{
    DungeonDef, DungeonPhase, DungeonScene, DungeonSettled, TowerLevelPlan, TowerRun,
};
use open_shen_world_group::consts::{EventType, SANDBOX_TABLES};
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::GroupOrigin;
use open_shen_world_group::load::{GroupLoadConfig, load_group};
use open_shen_world_group::scripts::{MemberLevels, load_scene_scripts};
use open_shen_world_group::{ScriptInputs, VmInstallers};
use open_shen_world_scene::aoi::{VisionLevel, VisionSpec, VisionTable};
use open_shen_world_scene::enter::{Entering, ScenePresence};
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::{SceneLayout, SceneLayouts, get_or_spawn_scene_of_kind};
use open_shen_world_scene::team::{CurrentAvatar, OnField};

pub(crate) const OWNER: Uid = Uid(1);
pub(crate) const DUNGEON: DungeonId = DungeonId(6);
/// In a persistent dungeon scene, past any player's level.
pub(crate) const PERSISTENT: DungeonId = DungeonId(7);
/// In the same scene, open to any level.
pub(crate) const OPEN_PERSISTENT: DungeonId = DungeonId(8);
pub(crate) const WAY_POINT: PointId = PointId(4);
pub(crate) const SLIP_POINT: PointId = PointId(5);
const GROUP: u32 = 7;
const SCENE: SceneId = SceneId(3);
const PERSISTENT_SCENE: SceneId = SceneId(20);
/// 2023-11-14 22:13:20 UTC, 142 whole weeks after the roster opens in UTC.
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
    let persistent_scene = SceneRow {
        id: PERSISTENT_SCENE,
        scene_type: SceneType::Dungeon,
        subtype: "SCENE_SUB_TYPE_PERSISTENT_DUNGEON".to_owned(),
        ..SceneRow::default()
    };
    let point = |kind| ScenePoint {
        kind,
        ..ScenePoint::default()
    };
    let points = ScenePoints {
        points: [
            (WAY_POINT, point(ScenePointKind::DungeonWayPoint)),
            (SLIP_POINT, point(ScenePointKind::DungeonSlipRevivePoint)),
        ]
        .into(),
    };
    let scenes = vec![scene, persistent_scene];
    pack.set_scene(SceneTables {
        scenes: ResourceTable::from_rows("SceneExcelConfigData.json", scenes).unwrap(),
        points: [(SCENE, points)].into(),
        ..SceneTables::default()
    });
    let dungeon = DungeonRow {
        id: DUNGEON,
        scene_id: SCENE,
        involve_type: "INVOLVE_ONLY_SINGLE".to_owned(),
        ..DungeonRow::default()
    };
    let persistent = DungeonRow {
        id: PERSISTENT,
        scene_id: PERSISTENT_SCENE,
        limit_level: 99,
        ..DungeonRow::default()
    };
    let pool = |ids: &[u32]| DungeonRosterPool {
        dungeon_list: ids.iter().copied().map(DungeonId).collect(),
    };
    let roster = DungeonRosterRow {
        id: 1,
        cycle_time: 10080,
        open_time: LocalTime::parse("2021-02-22 04:00:00").unwrap(),
        roster_pool: vec![pool(&[110]), pool(&[115, 114]), pool(&[118])],
    };
    let open = DungeonRow {
        id: OPEN_PERSISTENT,
        scene_id: PERSISTENT_SCENE,
        ..DungeonRow::default()
    };
    let dungeons = vec![dungeon, persistent, open];
    pack.set_dungeon(DungeonTables {
        dungeons: ResourceTable::from_rows("DungeonExcelConfigData.json", dungeons).unwrap(),
        rosters: ResourceTable::from_rows("DungeonRosterConfigData.json", vec![roster]).unwrap(),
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

    pub fn instance(&mut self) -> Mut<'_, DungeonScene> {
        self.world.get_mut::<DungeonScene>(self.scene).unwrap()
    }

    pub fn set_scene_ms(&mut self, ms: u64) {
        let clock = PausableClock::new(ms, START);
        self.world.entity_mut(self.scene).insert(clock);
    }

    /// Puts the owner in group 7's scene, as `findPlayer` on it sees players.
    pub fn enter_owner(&mut self) {
        let player = self.world.resource::<PlayerIndex>().get(OWNER).unwrap();
        self.world.entity_mut(player).insert(ScenePresence {
            scene: self.scene,
            scene_id: SCENE,
            kind: SceneKind::BigWorld,
        });
    }

    /// The owner's current avatar, on the field of group 7's scene.
    pub fn field_owner(&mut self) {
        let player = self.world.resource::<PlayerIndex>().get(OWNER).unwrap();
        let avatar = spawn_object(&mut self.world, player, Guid::new(OWNER, 1)).unwrap();
        let weapon_id = EntityId::new(EntityCategory::Weapon, 1).unwrap();
        let field = OnField { slot: 0, weapon_id };
        let marker = Avatar {
            avatar_id: AvatarId(10000007),
        };
        self.world
            .entity_mut(avatar)
            .insert((marker, field, CurrentAvatar));
    }

    /// The owner's tower run on group 7's scene, with `teams` chosen.
    pub fn put_tower_run(&mut self, teams: Vec<Vec<Guid>>) {
        let plan = TowerLevelPlan {
            attempt: 1,
            dungeon_id: DUNGEON,
            floor_id: 1,
            level_index: 1,
            entry_point: None,
            buffs: Vec::new(),
            stars: Vec::new(),
            monster_level: 0,
            teams,
            monthly_level_config_id: 0,
            floor_level_config_id: 0,
        };
        let run = TowerRun::new(OWNER, plan);
        self.world.entity_mut(self.scene).insert(run);
    }

    pub fn tower_run(&self) -> &TowerRun {
        self.world.get::<TowerRun>(self.scene).unwrap()
    }

    pub fn owner_entering(&self) -> Option<Entering> {
        let player = self.world.resource::<PlayerIndex>().get(OWNER).unwrap();
        self.world.get::<Entering>(player).copied()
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
