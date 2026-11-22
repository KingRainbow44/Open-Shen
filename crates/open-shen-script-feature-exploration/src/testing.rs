//! Scene 3 from the real plugins, the owner standing in it, two groups, a probe.

use std::collections::BTreeMap;
use std::sync::Arc;

use open_shen_ecs::persist::WorldRole;
use open_shen_ecs::prelude::*;
use open_shen_feature_exploration::blossom::{Blossoms, Camp, RefreshRecord, STATE_IN_PROGRESS};
use open_shen_feature_exploration::group_link::{GroupLinks, LinkedBundle};
use open_shen_lua::mlua::{Table, Value};
use open_shen_lua::{LuaError, SandboxSpec, ScriptCache, ScriptEvent, Vm, VmLimits, host};
use open_shen_proto::Command;
use open_shen_proto::game::{
    EnterSceneDoneReq, EnterSceneReadyReq, PostEnterSceneReq, SceneAvatarInfo, SceneInitFinishReq,
};
use open_shen_resources::{
    AbilityTables, AranaraCollectionRow, AranaraCollectionType, AvatarTables, BlossomCampRow,
    BlossomRefreshRow, BlossomRefreshType, DropTables, ExplorationTables, GadgetRow, GadgetTables,
    GroupLinksBundleRow, ItemTables, MonsterTables, NpcTables, ResourcePack, SceneRow, SceneTables,
    Table as ResourceTable, WatcherTables, WeaponTables,
};
use open_shen_types::{
    AvatarId, FightProp, GadgetId, GroupId, Guid, SceneId, SceneType, Uid, UnixMillis, Vec2, Vec3,
};
use open_shen_world_combat::{FightProps, HpGuards, Life, refresh};
use open_shen_world_group::consts::{EventType, SANDBOX_TABLES};
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::GroupOrigin;
use open_shen_world_group::load::{GroupLoadConfig, load_group};
use open_shen_world_group::scripts::{MemberLevels, load_scene_scripts};
use open_shen_world_group::{ScriptInputs, VmInstallers};
use open_shen_world_scene::aoi::{VisionLevel, VisionSpec, VisionTable};
use open_shen_world_scene::enter::{Entering, LoginEnter, LoginEnterKind, begin_login_enter};
use open_shen_world_scene::scene::{SceneLayout, SceneLayouts, scene_entity};

pub(crate) const OWNER: Uid = Uid(1);
pub(crate) const REFRESH: u32 = 1001;
/// Group 7's camp, finished at two kills.
pub(crate) const CAMP: u32 = 11;
pub(crate) const CAMP_GROUP: GroupId = GroupId(7);
/// Loaded, and no camp's.
pub(crate) const OTHER_GROUP: GroupId = GroupId(8);
/// Over groups 7 and 8; `IDLE_BUNDLE` is over group 10, which has no script.
pub(crate) const LINK_BUNDLE: u32 = 20160112;
pub(crate) const IDLE_BUNDLE: u32 = 20160113;
const SCENE: SceneId = SceneId(3);
const GADGET: GadgetId = GadgetId(70_210_002);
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

const BLOCK: &str = "groups = {
    { id = 7, pos = { x = 150, y = 0, z = 150 } },
    { id = 8, pos = { x = 160, y = 0, z = 150 } },
}";

/// Gadget 701 at the born point makes the owner a viewer; finish and collected get recorded.
const GROUP_7: &str = r#"
gadgets = {
    { config_id = 701, gadget_id = 70210002, pos = { x = 10, y = 0, z = 10 }, rot = { x = 0, y = 0, z = 0 }, level = 1 },
}
triggers = {
    { config_id = 100, name = "call", event = EventType.EVENT_LUA_NOTIFY, source = "", action = "action_call", trigger_count = 0 },
    { config_id = 101, name = "finish", event = EventType.EVENT_BLOSSOM_PROGRESS_FINISH, source = "", action = "action_finish", trigger_count = 0 },
    { config_id = 102, name = "collected", event = EventType.EVENT_ARANARA_COLLECTION_COLLECTED, source = "", action = "action_collected", trigger_count = 0 },
}
init_config = { suite = 1 }
suites = {
    { gadgets = { 701 }, triggers = { "call", "finish", "collected" }, rand_weight = 100 },
    { gadgets = { 701 }, triggers = { "call", "finish", "collected" }, rand_weight = 100 },
}
function action_finish(context, evt)
    Record(context, "finish " .. evt.param1 .. " " .. evt.param2 .. " " .. evt.param3 .. " " .. evt.uid)
end
function action_collected(context, evt)
    Record(context, "collected " .. evt.param1 .. " " .. evt.param2 .. " " .. evt.uid)
end
"#;

const GROUP_8: &str = "init_config = { suite = 1 }\nsuites = { { rand_weight = 100 } }\n";

/// What `Record(context, value)` wrote, each value through `tostring`.
#[derive(Resource, Debug, Default)]
struct Log(Vec<String>);

const TEST_PLUGIN: Plugin = Plugin {
    name: "test-script-feature-exploration",
    api: 1,
    build: |r| {
        r.add(crate::PLUGIN);
        r.add(open_shen_world_gadget::PLUGIN);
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

fn exploration() -> ExplorationTables {
    let refresh = BlossomRefreshRow {
        id: REFRESH,
        city_id: 1,
        refresh_type: BlossomRefreshType::Scoin,
        ..BlossomRefreshRow::default()
    };
    let camp = BlossomCampRow {
        id: CAMP,
        city_id: 1,
        refresh_type_vec: vec![1],
        new_group_vec: vec![CAMP_GROUP],
        finish_progress: 2,
        ..BlossomCampRow::default()
    };
    let collection = |id| AranaraCollectionRow {
        id,
        kind: AranaraCollectionType::CatalogV1,
    };
    let collections = (1..=4).map(collection).collect();
    let bundle = |id, group_list: Vec<GroupId>| GroupLinksBundleRow {
        id,
        hint_group: group_list[0],
        group_list,
        is_default_show_mark: true,
        ..GroupLinksBundleRow::default()
    };
    let bundles = vec![
        bundle(LINK_BUNDLE, vec![CAMP_GROUP, OTHER_GROUP]),
        bundle(IDLE_BUNDLE, vec![GroupId(10)]),
    ];
    ExplorationTables {
        group_link_bundles: ResourceTable::from_rows("bundles", bundles).unwrap(),
        aranara_collections: ResourceTable::from_rows("aranara", collections).unwrap(),
        blossom_camps: ResourceTable::from_rows("camps", vec![camp]).unwrap(),
        blossom_refreshes: ResourceTable::from_rows("refreshes", vec![refresh]).unwrap(),
        ..ExplorationTables::default()
    }
}

fn pack() -> ResourcePack {
    let gadget = GadgetRow {
        id: GADGET,
        gadget_type: "Gadget".to_owned(),
        ..GadgetRow::default()
    };
    let mut pack = ResourcePack::for_tests("7.2.0");
    pack.set_ability(AbilityTables::default());
    pack.set_avatar(AvatarTables::default());
    pack.set_weapon(WeaponTables::default());
    pack.set_item(ItemTables::default());
    pack.set_gadget(GadgetTables {
        gadgets: ResourceTable::from_rows("GadgetExcelConfigData.json", vec![gadget]).unwrap(),
        ..GadgetTables::default()
    });
    pack.set_monster(MonsterTables::default());
    pack.set_npc(NpcTables::default());
    pack.set_drops(DropTables::default());
    pack.set_watcher(WatcherTables::default());
    pack.set_exploration(exploration());
    let scene = SceneRow {
        id: SCENE,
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
        ("Scene/3/scene3_group8.lua", GROUP_8.to_owned()),
    ]
    .into_iter()
    .map(|(path, source)| (path.to_owned(), source.into_bytes()))
    .collect()
}

pub(crate) struct Harness {
    pub world: World,
    registry: Arc<Registry>,
    react: Schedule,
    group: Entity,
    unread: Vec<Outbound>,
}

impl Harness {
    /// The owner at scene 3's born point, groups 7 and 8 loaded, 7's `action_call` running `call`.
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
            born_pos: Vec3::new(10.0, 0.0, 10.0),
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
        let mut harness = Self {
            world,
            registry,
            react: parts.react,
            group: Entity::PLACEHOLDER,
            unread: Vec::new(),
        };
        harness.enter_scene();
        let scene = scene_entity(&harness.world, SCENE).unwrap();
        harness.group =
            load_group(&mut harness.world, scene, CAMP_GROUP, GroupOrigin::Block).unwrap();
        load_group(&mut harness.world, scene, OTHER_GROUP, GroupOrigin::Block).unwrap();
        harness.settle();
        harness.world.resource_mut::<Outbox>().take();

        harness
    }

    /// Logs in with one avatar and runs the four handshake requests.
    fn enter_scene(&mut self) {
        let player = self.owner();
        let guid = Guid::new(OWNER, 1);
        let avatar = spawn_object(&mut self.world, player, guid).unwrap();
        let info = SceneAvatarInfo {
            uid: OWNER.0,
            avatar_id: 10000001,
            guid: guid.0,
            ..SceneAvatarInfo::default()
        };
        let mut entry = self.world.entity_mut(avatar);
        let mut props = FightProps::default();
        {
            let mut sources = entry.entry::<PropSources>().or_default().into_mut();
            let base = PropMap(vec![(FightProp::BaseHp, 1000.0)]);
            PropSources::set(&mut sources, PropSource::Base, base);
            refresh(&mut props, &sources);
        }
        entry.insert((
            Avatar {
                avatar_id: AvatarId(10000001),
            },
            AvatarSceneInfo(info),
            props,
            Life::ALIVE,
            HpGuards::default(),
        ));
        self.world.entity_mut(player).insert(ActiveTeam {
            current: avatar,
            avatars: vec![avatar],
        });

        let login = LoginEnter {
            kind: LoginEnterKind::Fresh,
        };
        begin_login_enter(&mut self.world, player, login).unwrap();
        let token = self.world.get::<Entering>(player).unwrap().token.0;
        self.request(EnterSceneReadyReq {
            enter_scene_token: token,
            ..EnterSceneReadyReq::default()
        });
        self.request(SceneInitFinishReq {
            enter_scene_token: token,
            ..SceneInitFinishReq::default()
        });
        self.request(EnterSceneDoneReq {
            enter_scene_token: token,
            ..EnterSceneDoneReq::default()
        });
        self.request(PostEnterSceneReq {
            enter_scene_token: token,
            ..PostEnterSceneReq::default()
        });
    }

    fn request<Q: Command>(&mut self, req: Q) {
        let ctx = HandlerCtx {
            uid: OWNER,
            player: self.owner(),
            client_seq: open_shen_types::ClientSeq(1),
            sent_ms: None,
        };
        let registry = self.registry.clone();
        let Some(Handler::Request(handler)) = registry.handler(Q::KIND) else {
            panic!("no request handler for {:?}", Q::KIND);
        };
        handler(&mut self.world, &ctx, req.into());
        self.settle();
    }

    pub fn owner(&self) -> Entity {
        self.world.resource::<PlayerIndex>().get(OWNER).unwrap()
    }

    /// Round 1 of group 7's camp, in progress, on the owner's blossoms.
    pub fn put_camp(&mut self) {
        let camp = Camp {
            refresh_id: REFRESH,
            round: 1,
            state: STATE_IN_PROGRESS,
            ..Camp::default()
        };
        let record = RefreshRecord {
            camps: BTreeMap::from([(CAMP, camp)]),
            ..RefreshRecord::default()
        };
        let blossoms = Blossoms {
            refreshes: BTreeMap::from([(REFRESH, record)]),
            ..Blossoms::default()
        };
        let owner = self.owner();
        self.world.entity_mut(owner).insert(blossoms);
    }

    /// `LINK_BUNDLE` registered on the owner, deactivated, its mark shown.
    pub fn put_bundle(&mut self) {
        let bundle = LinkedBundle {
            activity_id: 2016,
            schedule_id: 2016001,
            activated: false,
            show_mark: true,
        };
        let links = GroupLinks {
            bundles: BTreeMap::from([(LINK_BUNDLE, bundle)]),
            ..GroupLinks::default()
        };
        let owner = self.owner();
        self.world.entity_mut(owner).insert(links);
    }

    pub fn links(&self) -> GroupLinks {
        let links = self.world.get::<GroupLinks>(self.owner());
        links.cloned().unwrap_or_default()
    }

    pub fn camp(&self) -> Camp {
        let blossoms = self.world.get::<Blossoms>(self.owner()).unwrap();
        blossoms.refreshes[&REFRESH].camps[&CAMP].clone()
    }

    /// Raises `EVENT_LUA_NOTIFY` on group 7 from the owner and returns what it recorded.
    pub fn call(&mut self) -> Vec<String> {
        let evt = ScriptEvent {
            uid: Some(OWNER),
            ..ScriptEvent::default()
        };
        let event = GroupEvent::new(EventType::LuaNotify, GroupTarget::Group(self.group), evt);
        raise(&mut self.world, event);
        self.settle();

        std::mem::take(&mut self.world.resource_mut::<Log>().0)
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

    fn settle(&mut self) {
        settle(
            &mut self.world,
            self.registry.routes(),
            &mut self.react,
            SettleLimits::default(),
        );
    }
}
