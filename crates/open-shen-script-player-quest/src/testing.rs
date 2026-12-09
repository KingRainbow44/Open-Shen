//! A world from the real scene, group, quest and script plugins, one group, two quests, a probe.

use std::sync::Arc;

use open_shen_ecs::persist::WorldRole;
use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{Table, Value};
use open_shen_lua::{LuaError, SandboxSpec, ScriptCache, ScriptEvent, Vm, VmLimits, host};
use open_shen_player_quest::state::QuestState;
use open_shen_player_quest::{Gate, force_accept, state};
use open_shen_proto::game::VisionType;
use open_shen_resources::{
    AbilityTables, AcceptData, AvatarTables, GivingMethod, GivingRow, GivingType, GroupVarEvent,
    GroupVarOp, GroupVarWriterRow, ItemTables, LogicType, MainQuestRow, MultiTable, OverlaySource,
    QuestContent, QuestContentType, QuestTables, ResourcePack, SceneRow, SceneTables, SubQuestRow,
    Table as ResourceTable, TalkRow, TalkTables, TypeName, WeaponTables,
};
use open_shen_types::{
    ConfigId, EntityCategory, EntityId, GroupId, Guid, MainQuestId, QuestId, SceneId, SceneType,
    TalkId, Uid, UnixMillis, Vec2, Vec3,
};
use open_shen_world_group::consts::{EventType, SANDBOX_TABLES};
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::GroupOrigin;
use open_shen_world_group::load::{GroupLoadConfig, load_group};
use open_shen_world_group::scripts::{MemberLevels, load_scene_scripts};
use open_shen_world_group::{ScriptInputs, VmInstallers};
use open_shen_world_scene::aoi::{Visibility, VisionLevel, VisionSpec, VisionTable};
use open_shen_world_scene::authority::AuthorityRule;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::{
    SpawnId, SpawnSpec as SceneSpawnSpec, Transform, VisionContext, spawn_entities,
};
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::{
    SceneLayout, SceneLayouts, SceneRoot, get_or_spawn_scene_of_kind,
};

pub(crate) const OWNER: Uid = Uid(1);
pub(crate) const GUEST: Uid = Uid(2);
/// Finished by the Lua notify key `Q90101`.
pub(crate) const QUEST: QuestId = QuestId(90101);
/// A talk of `QUEST`'s parent.
pub(crate) const TALK: TalkId = TalkId(9010101);
/// A gadget giving of one material, taken back.
pub(crate) const GIVING: u32 = 9304;
/// The global var group 7's `group_load` row adds 5 to.
pub(crate) const WRITTEN_ON_LOAD: u32 = 104;
const MAIN: MainQuestId = MainQuestId(901);
const GROUP: u32 = 7;
const BIG_WORLD: SceneId = SceneId(3);
const OTHER_WORLD: SceneId = SceneId(4);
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

/// `EVENT_LUA_NOTIFY` runs `action_call` and both gadget giving events record with no suite gadget.
const GROUP_7: &str = "\
gadgets = { { config_id = 5, gadget_id = 70500000, pos = { x = 150, y = 0, z = 150 }, level = 1 },
  { config_id = 701, gadget_id = 70310344, pos = { x = 150, y = 0, z = 150 },
    rot = { x = 0, y = 0, z = 0 }, level = 1 } }
triggers = { { config_id = 100, name = \"call\", event = EventType.EVENT_LUA_NOTIFY, source = \"\",
    action = \"action_call\", trigger_count = 0 },
  { config_id = 101, name = \"given\", event = EventType.EVENT_GADGET_GIVING_FINISHED,
    source = \"\", action = \"action_giving\", trigger_count = 0 },
  { config_id = 102, name = \"taken\", event = EventType.EVENT_GADGET_GIVING_TAKEBACK,
    source = \"\", action = \"action_giving\", trigger_count = 0 } }
init_config = { suite = 1 }
suites = { { triggers = { \"call\", \"given\", \"taken\" }, rand_weight = 100 } }
function action_giving(context, evt)
    Record(context, evt.type .. ' ' .. evt.param1 .. ' ' .. evt.param2 .. ' ' .. tostring(evt.uid))
end
";

const MEET: VisionContext = VisionContext { kind: VisionType::MEET, param: 0 };

/// What `Record(context, value)` wrote, each value through `tostring`.
#[derive(Resource, Debug, Default)]
struct Log(Vec<String>);

const TEST_PLUGIN: Plugin = Plugin {
    name: "test-script-player-quest",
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

fn quests() -> QuestTables {
    let notified = QuestContent {
        kind: TypeName::Known(QuestContentType::LuaNotify),
        params: vec![0, 0],
        param_str: "Q90101".into(),
        count: 1,
    };
    let sub = SubQuestRow {
        id: QUEST,
        main: MAIN,
        order: 1,
        accept: Some(AcceptData {
            cond_comb: LogicType::None,
            conds: Vec::new(),
            begin_exec: Vec::new(),
            source: OverlaySource::Curated,
        }),
        finish_cond: vec![notified],
        ..SubQuestRow::default()
    };
    let main = MainQuestRow { id: MAIN, ..MainQuestRow::default() };
    let talk = TalkRow { id: TALK, quest_id: MAIN, ..TalkRow::default() };

    let mut tables = QuestTables::new(
        ResourceTable::from_rows("mains", vec![main]).unwrap(),
        ResourceTable::from_rows("subs", vec![sub]).unwrap(),
        ResourceTable::from_rows("chapters", Vec::new()).unwrap(),
        ResourceTable::from_rows("global vars", Vec::new()).unwrap(),
    );
    tables.talk = TalkTables::new(ResourceTable::from_rows("talks", vec![talk]).unwrap());

    tables
}

/// Group 7's var writes: gadget 5 at state 201 and gadget 701 at 202, monster 9, the load.
fn writers() -> MultiTable<GroupVarWriterRow> {
    let row = |event, config_id, param, var_id, op, value| GroupVarWriterRow {
        group_id: GroupId(GROUP),
        event,
        config_id: ConfigId(config_id),
        param,
        var_id,
        op,
        value,
    };
    let rows = vec![
        row(
            GroupVarEvent::GadgetState,
            5,
            201,
            7006702,
            GroupVarOp::Set,
            1,
        ),
        row(GroupVarEvent::MonsterDie, 9, 0, 7609101, GroupVarOp::Set, 1),
        row(
            GroupVarEvent::GadgetState,
            701,
            202,
            90700002,
            GroupVarOp::Add,
            1,
        ),
        row(GroupVarEvent::GadgetDie, 5, 0, 101, GroupVarOp::Set, 2),
        row(GroupVarEvent::MonsterLive, 9, 0, 102, GroupVarOp::Set, 3),
        row(GroupVarEvent::GadgetCreate, 701, 0, 103, GroupVarOp::Add, 4),
        row(
            GroupVarEvent::GroupLoad,
            0,
            0,
            WRITTEN_ON_LOAD,
            GroupVarOp::Add,
            5,
        ),
    ];

    MultiTable::from_rows("Server/GroupQuestVarWriter.json", rows)
}

fn pack() -> ResourcePack {
    let mut pack = ResourcePack::for_tests("7.2.0");
    pack.set_ability(AbilityTables::default());
    pack.set_avatar(AvatarTables::default());
    pack.set_item(ItemTables::default());
    pack.set_weapon(WeaponTables::default());
    let mut quests = quests();
    let giving = GivingRow {
        id: GIVING,
        giving_method: GivingMethod::Exact,
        giving_type: GivingType::Gadget,
        is_remove_item: true,
        is_repeatable: true,
        is_take_back: true,
        ..GivingRow::default()
    };

    quests.giving.givings = ResourceTable::from_rows("givings", vec![giving]).unwrap();
    quests.group_var_writers = writers();
    pack.set_quest(quests);
    let scenes = [BIG_WORLD, OTHER_WORLD].map(|id| SceneRow {
        id,
        scene_type: SceneType::World,
        ..SceneRow::default()
    });

    pack.set_scene(SceneTables {
        scenes: ResourceTable::from_rows("SceneExcelConfigData.json", scenes.into()).unwrap(),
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
    guids: u32,
}

impl Harness {
    /// Group 7 loaded, its `action_call` running `call`.
    ///
    /// The owner is in no scene yet.
    pub fn new(call: &str) -> Self {
        let cache = ScriptCache::preload(sources(call));
        let sandbox = SandboxSpec { constants: SANDBOX_TABLES.to_vec() };
        let mut startup = Vm::new(cache.clone(), &sandbox, VmLimits::default()).unwrap();
        let levels = MemberLevels::default();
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
        registry
            .restore_player(
                &mut world,
                OWNER,
                &SaveEnvelope::default(),
                WorldRole::Owner,
            )
            .unwrap();
        let scene = get_or_spawn_scene_of_kind(&mut world, BIG_WORLD, SceneKind::BigWorld).unwrap();
        let group = load_group(&mut world, scene, GroupId(GROUP), GroupOrigin::Block).unwrap();
        let mut harness = Self {
            world,
            registry,
            react: parts.react,
            scene,
            group,
            guids: 0,
        };

        harness.settle();

        harness
    }

    /// Raises `EVENT_LUA_NOTIFY` on group 7 and returns what it recorded.
    pub fn call(&mut self) -> Vec<String> {
        self.call_with(ScriptEvent::default())
    }

    pub fn call_with(&mut self, evt: ScriptEvent) -> Vec<String> {
        self.raise(EventType::LuaNotify, evt)
    }

    /// Raises `kind` on group 7 and returns what it recorded.
    pub fn raise(&mut self, kind: EventType, evt: ScriptEvent) -> Vec<String> {
        let event = GroupEvent::new(kind, GroupTarget::Group(self.group), evt);
        raise(&mut self.world, event);

        self.log()
    }

    /// Settles, then takes what the groups recorded.
    pub fn log(&mut self) -> Vec<String> {
        self.settle();
        std::mem::take(&mut self.world.resource_mut::<Log>().0)
    }

    pub fn add_guest(&mut self) {
        self.registry
            .restore_player(
                &mut self.world,
                GUEST,
                &SaveEnvelope::default(),
                WorldRole::Guest,
            )
            .unwrap();
    }

    /// Scene 4, holding no group.
    pub fn other_scene(&mut self) -> Entity {
        get_or_spawn_scene_of_kind(&mut self.world, OTHER_WORLD, SceneKind::BigWorld).unwrap()
    }

    pub fn scene(&self) -> Entity {
        self.scene
    }

    /// Group 7's scene as another kind, for the checks that read it.
    pub fn set_scene_kind(&mut self, kind: SceneKind) {
        self.world.get_mut::<SceneRoot>(self.scene).unwrap().kind = kind;
    }

    pub fn enter(&mut self, uid: Uid, scene: Entity) {
        let player = self.player(uid);
        let root = *self.world.get::<SceneRoot>(scene).unwrap();
        self.world.entity_mut(player).insert(ScenePresence {
            scene,
            scene_id: root.id,
            kind: root.kind,
        });
    }

    /// An entity of `uid`'s in `scene`, a child of the player as avatars are.
    pub fn owned(&mut self, uid: Uid, category: EntityCategory, scene: Entity) -> EntityId {
        let player = self.player(uid);
        self.guids += 1;
        let object = spawn_object(&mut self.world, player, Guid::new(uid, self.guids)).unwrap();

        let spec = SceneSpawnSpec {
            scene,
            category,
            transform: Transform::default(),
            visibility: Visibility::Always,
            authority: AuthorityRule::Owner(uid),
            id: SpawnId::Allocate,
        };

        let spawned = spawn_entities(&mut self.world, vec![(Some(object), spec)], MEET).unwrap();

        self.world.get::<InScene>(spawned[0]).unwrap().id
    }

    pub fn accept(&mut self, uid: Uid) {
        let player = self.player(uid);
        force_accept(&mut self.world, player, QUEST, Gate::Honour).unwrap();
        self.settle();
    }

    pub fn state(&self, uid: Uid) -> QuestState {
        state(&self.world, self.player(uid), QUEST)
    }

    pub fn player(&self, uid: Uid) -> Entity {
        self.world.resource::<PlayerIndex>().get(uid).unwrap()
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
