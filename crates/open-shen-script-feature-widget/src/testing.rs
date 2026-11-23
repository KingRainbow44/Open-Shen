//! A world from the real scene, group, widget and script plugins, one group, widget rows, a probe.

use std::sync::Arc;

use open_shen_ecs::persist::WorldRole;
use open_shen_ecs::prelude::*;
use open_shen_feature_widget::config::CdGroupId;
use open_shen_feature_widget::slot::WidgetSlots;
use open_shen_lua::mlua::{Table, Value};
use open_shen_lua::{LuaError, SandboxSpec, ScriptCache, ScriptEvent, Vm, VmLimits, host};
use open_shen_proto::Command;
use open_shen_resources::{
    AbilityTables, AvatarTables, CaptureRow, CaptureTag, CdGroupRow, ItemTables, MonsterTables,
    ResourcePack, SceneRow, SceneTables, Table as ResourceTable, WeaponTables, WidgetOccupyTag,
    WidgetRow, WidgetTables,
};
use open_shen_types::{
    GroupId, ItemId, MonsterId, SceneId, SceneType, Uid, UnixMillis, Vec2, Vec3,
};
use open_shen_world_group::consts::{EventType, SANDBOX_TABLES};
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::GroupOrigin;
use open_shen_world_group::load::{GroupLoadConfig, load_group};
use open_shen_world_group::scripts::{MemberLevels, load_scene_scripts};
use open_shen_world_group::{ScriptInputs, VmInstallers};
use open_shen_world_scene::aoi::{VisionLevel, VisionSpec, VisionTable};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::{
    SceneLayout, SceneLayouts, SceneRoot, get_or_spawn_scene_of_kind,
};

pub(crate) const OWNER: Uid = Uid(1);
pub(crate) const GUEST: Uid = Uid(2);
pub(crate) const START: UnixMillis = UnixMillis(1_700_000_000_000);
/// Client detector 220003's group: 30 s on success, 5 s on a miss.
pub(crate) const DETECTOR_GROUP: CdGroupId = CdGroupId(2);
const GROUP: u32 = 7;
const BIG_WORLD: SceneId = SceneId(3);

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

const TEST_PLUGIN: Plugin = Plugin {
    name: "test-script-feature-widget",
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

/// Detector 220003, Kamera 220018 and capture net 220043, named as their 7.2 legacy kinds.
fn widgets() -> WidgetTables {
    let row = |material, type_name: &str, cd_group| WidgetRow {
        material: ItemId(material),
        type_name: type_name.to_owned(),
        cd_group,
        tags: vec![WidgetOccupyTag::ActionPanel],
        ..WidgetRow::default()
    };
    let net = WidgetRow {
        capture_tag_array: vec![1001, 1003],
        ..row(220043, "ConfigWidgetToyCaptureAnimal", 22)
    };
    let rows = [
        row(220003, "ConfigWidgetToyClintDetector", DETECTOR_GROUP.0),
        row(220018, "ConfigWidgetToyCamera", 6),
        net,
    ];
    let mut tables: WidgetTables = rows.into_iter().collect();
    let detector = CdGroupRow {
        success_s: 30.0,
        fail_s: 5.0,
        is_under_time_scale: false,
    };
    tables.cd_groups.insert(DETECTOR_GROUP.0, detector);
    tables
}

/// Monster 28030301 carries capture tags 1001 and 1002.
fn monsters() -> MonsterTables {
    let tag = |capture_type| CaptureTag {
        capture_type,
        ..CaptureTag::default()
    };
    let crab = CaptureRow {
        monster_id: MonsterId(28030301),
        tags: vec![tag(1001), tag(1002), tag(0)],
    };
    MonsterTables {
        captures: ResourceTable::from_rows("captures", vec![crab]).unwrap(),
        ..MonsterTables::default()
    }
}

fn pack() -> ResourcePack {
    let mut pack = ResourcePack::for_tests("7.2.0");
    pack.set_ability(AbilityTables::default());
    pack.set_avatar(AvatarTables::default());
    pack.set_item(ItemTables::default());
    pack.set_weapon(WeaponTables::default());
    pack.set_widget(widgets());
    pack.set_monster(monsters());
    let scene = SceneRow {
        id: BIG_WORLD,
        scene_type: SceneType::World,
        ..SceneRow::default()
    };
    pack.set_scene(SceneTables {
        scenes: ResourceTable::from_rows("SceneExcelConfigData.json", vec![scene]).unwrap(),
        ..SceneTables::default()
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
    /// The owner and a guest restored, in no scene yet; group 7's `action_call` runs `call`.
    pub fn new(call: &str) -> Self {
        let cache = ScriptCache::preload(sources(call));
        let sandbox = SandboxSpec {
            constants: SANDBOX_TABLES.to_vec(),
        };
        let mut startup = Vm::new(cache.clone(), &sandbox, VmLimits::default()).unwrap();
        let levels = MemberLevels::default();
        let config = GroupLoadConfig::default();
        let scripts = load_scene_scripts(&mut startup, &[BIG_WORLD], &levels, &table(), &config);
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
            world.insert_resource(SceneLayouts(Arc::new([(BIG_WORLD, layout)].into())));
        });

        let mut world = parts.world;
        for (uid, role) in [(OWNER, WorldRole::Owner), (GUEST, WorldRole::Guest)] {
            registry
                .restore_player(&mut world, uid, &SaveEnvelope::default(), role)
                .unwrap();
        }
        let scene = get_or_spawn_scene_of_kind(&mut world, BIG_WORLD, SceneKind::BigWorld).unwrap();
        let group = load_group(&mut world, scene, GroupId(GROUP), GroupOrigin::Block).unwrap();
        let mut harness = Self {
            world,
            registry,
            react: parts.react,
            scene,
            group,
        };
        harness.settle();
        harness.world.resource_mut::<Outbox>().take();

        harness
    }

    /// Raises `EVENT_LUA_NOTIFY` on group 7 and returns what it recorded.
    pub fn call(&mut self) -> Vec<String> {
        let event = GroupEvent::new(
            EventType::LuaNotify,
            GroupTarget::Group(self.group),
            ScriptEvent::default(),
        );
        raise(&mut self.world, event);
        self.settle();

        std::mem::take(&mut self.world.resource_mut::<Log>().0)
    }

    pub fn enter(&mut self, uid: Uid) {
        let player = self.player(uid);
        let root = *self.world.get::<SceneRoot>(self.scene).unwrap();
        self.world.entity_mut(player).insert(ScenePresence {
            scene: self.scene,
            scene_id: root.id,
            kind: root.kind,
        });
    }

    pub fn quick_use(&mut self, uid: Uid, material: u32) {
        self.edit_slots(uid, |slots| slots.quick_use = Some(ItemId(material)));
    }

    pub fn attach_avatar(&mut self, uid: Uid, material: u32) {
        self.edit_slots(uid, |slots| slots.attach_avatar = Some(ItemId(material)));
    }

    fn edit_slots(&mut self, uid: Uid, edit: impl FnOnce(&mut WidgetSlots)) {
        let player = self.player(uid);
        let mut entity = self.world.entity_mut(player);
        edit(&mut entity.entry::<WidgetSlots>().or_default().into_mut());
    }

    pub fn player(&self, uid: Uid) -> Entity {
        self.world.resource::<PlayerIndex>().get(uid).unwrap()
    }

    pub fn sent<M: Command>(&mut self) -> Vec<(Recipient, M)> {
        let pushed = self.world.resource_mut::<Outbox>().take();
        let wanted = pushed
            .into_iter()
            .filter(|entry| entry.packet.kind() == M::KIND);
        wanted
            .map(|entry| {
                let message = M::try_from(entry.packet).unwrap_or_else(|_| unreachable!());
                (entry.to, message)
            })
            .collect()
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
