//! A world from the real scene, group, ability and script plugins, with one group and a Lua probe.

use std::collections::BTreeMap;
use std::sync::Arc;

use open_shen_ecs::persist::WorldRole;
use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{Table, Value};
use open_shen_lua::{LuaError, SandboxSpec, ScriptCache, ScriptEvent, Vm, VmLimits, host};
use open_shen_proto::Command;
use open_shen_proto::game::VisionType;
use open_shen_resources::{
    AbilityConfigs, AbilityTables, ConfigAbility, ItemTables, ResourcePack, SceneRow, SceneTables,
    Sites, Table as ResourceTable, WeaponTables,
};
use open_shen_types::{
    AbilityHash, AvatarId, ConfigId, EntityCategory, GadgetId, GroupId, MonsterId, SceneId,
    SceneType, Uid, UnixMillis, Vec2, Vec3,
};
use open_shen_world_ability::key_hash;
use open_shen_world_group::consts::{EventType, SANDBOX_TABLES};
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::{GroupOrigin, MemberKind};
use open_shen_world_group::load::{GroupLoadConfig, load_group};
use open_shen_world_group::scripts::{MemberLevels, RowLevel, load_scene_scripts};
use open_shen_world_group::spawn::{MemberBuilders, SpawnError, SpawnSource, SpawnSpec};
use open_shen_world_group::{ScriptInputs, VmInstallers};
use open_shen_world_scene::aoi::{Visibility, VisionLevel, VisionSpec, VisionTable};
use open_shen_world_scene::authority::AuthorityRule;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::{
    PlayerOwned, SpawnId, SpawnSpec as SceneSpawnSpec, Transform, VisionContext, despawn_entities,
    spawn_entities,
};
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::{
    SceneLayout, SceneLayouts, SceneRoot, get_or_spawn_scene_of_kind,
};
use open_shen_world_scene::team::entities::TeamEntity;

use crate::PLUGIN;

pub(crate) const OWNER: Uid = Uid(1);
pub(crate) const OTHER_UID: u32 = 2;
pub(crate) const AVATAR: AvatarId = AvatarId(10000007);
/// The one ability of the test pack.
pub(crate) const LOAN: &str = "Test_Loan";
/// A name a `ServerUpdateGlobalValueMixin` takes.
pub(crate) const UPDATED_VALUE: &str = "_Ability_FistTarget_HitResult";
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

/// Monster 1, gadget 2 and NPC 3.
///
/// `EVENT_LUA_NOTIFY` runs `action_call`.
const GROUP_7: &str = "\
monsters = { { config_id = 1, monster_id = 1, pos = { x = 150, y = 0, z = 150 }, level = 1 } }
gadgets = { { config_id = 2, gadget_id = 2, pos = { x = 150, y = 0, z = 150 }, level = 1 } }
npcs = { { config_id = 3, npc_id = 3, pos = { x = 150, y = 0, z = 150 } } }
triggers = { { config_id = 100, name = \"call\", event = EventType.EVENT_LUA_NOTIFY, source = \"\",
    action = \"action_call\", trigger_count = 0 } }
init_config = { suite = 1 }
suites = { { monsters = { 1 }, gadgets = { 2 }, npcs = { 3 }, triggers = { \"call\" },
    rand_weight = 100 } }
";

const MEET: VisionContext = VisionContext { kind: VisionType::MEET, param: 0 };

/// What `Record(context, value)` wrote, each value through `tostring`.
#[derive(Resource, Debug, Default)]
struct Log(Vec<String>);

const TEST_PLUGIN: Plugin = Plugin {
    name: "test-script-world-ability",
    api: 1,
    build: |r| {
        r.add(PLUGIN);
        r.init_world(|world, _| {
            world.insert_resource(MemberBuilders {
                spawn: test_spawn,
                revert: |_, _, _| true,
                remove: |world, entity, _| despawn_entities(world, &[entity], MEET),
                killable: |_, _| true,
                state: |_, _| None,
                set_state: |_, _, _| {},
                arrival_point: |_, _, _| None,
            });
            world.resource_mut::<VmInstallers>().0.push(install_probe);
        });
    },
};

fn test_spawn(world: &mut World, spec: &SpawnSpec) -> Result<Entity, SpawnError> {
    let (category, pos) = match &spec.source {
        SpawnSource::Monster(script)
        | SpawnSource::ScriptMonster { script, .. }
        | SpawnSource::TideMonster { script, .. }
        | SpawnSource::PoolMonster(script) => (EntityCategory::Monster, script.pos),
        SpawnSource::Gadget(script) => (EntityCategory::Gadget, script.pos),
        SpawnSource::Npc(script) => (EntityCategory::Npc, script.pos),
        SpawnSource::Region(script) => (EntityCategory::Region, script.pos),
    };
    let scene_spec = SceneSpawnSpec {
        scene: spec.scene,
        category,
        transform: Transform { pos, rot: Vec3::ZERO },
        visibility: Visibility::Range(VisionLevel::Normal),
        authority: AuthorityRule::Host,
        id: SpawnId::Allocate,
    };

    Ok(spawn_entities(world, vec![(Some(spec.entity), scene_spec)], MEET)?[0])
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

fn pack() -> ResourcePack {
    let mut pack = ResourcePack::for_tests("7.2.0");
    let loan = ConfigAbility {
        name: LOAN.to_owned(),
        hash: AbilityHash::of(LOAN),
        is_dynamic: true,
        modifiers: Vec::new(),
        specials: BTreeMap::new(),
        sites: Sites::default(),
    };
    pack.set_ability(AbilityTables {
        configs: AbilityConfigs::from_configs("test", [loan]).unwrap(),
        updated_value_keys: [key_hash(UPDATED_VALUE)].into(),
        ..AbilityTables::default()
    });
    pack.set_item(ItemTables::default());
    pack.set_weapon(WeaponTables::default());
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
}

impl Harness {
    /// Group 7 loaded, its `action_call` running `call`.
    ///
    /// The owner is in no scene yet.
    pub fn new(call: &str) -> Self {
        let cache = ScriptCache::preload(sources(call));
        let sandbox = SandboxSpec { constants: SANDBOX_TABLES.to_vec() };
        let mut startup = Vm::new(cache.clone(), &sandbox, VmLimits::default()).unwrap();
        let mut levels = MemberLevels::default();
        levels
            .monsters
            .insert(MonsterId(1), RowLevel::Level(VisionLevel::Normal));
        levels
            .gadgets
            .insert(GadgetId(2), RowLevel::Level(VisionLevel::Normal));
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
        let mut harness = Self { world, registry, react: parts.react, scene, group };
        harness.settle();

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

    pub fn enter_owner(&mut self) -> Entity {
        self.enter_owner_in(self.scene)
    }

    /// Scene 4, holding no group.
    pub fn other_scene(&mut self) -> Entity {
        get_or_spawn_scene_of_kind(&mut self.world, OTHER_WORLD, SceneKind::BigWorld).unwrap()
    }

    /// Puts the owner in `scene` with a team entity, which it returns.
    pub fn enter_owner_in(&mut self, scene: Entity) -> Entity {
        let player = self.player();
        let root = *self.world.get::<SceneRoot>(scene).unwrap();
        self.world.entity_mut(player).insert(ScenePresence {
            scene,
            scene_id: root.id,
            kind: root.kind,
        });

        let spec = SceneSpawnSpec {
            scene,
            category: EntityCategory::Team,
            transform: Transform::default(),
            visibility: Visibility::Hidden,
            authority: AuthorityRule::Owner(OWNER),
            id: SpawnId::Allocate,
        };

        let team = spawn_entities(&mut self.world, vec![(None, spec)], MEET).unwrap()[0];
        self.world
            .entity_mut(team)
            .insert((TeamEntity { owner: OWNER }, PlayerOwned(OWNER)));

        team
    }

    pub fn scene(&self) -> Entity {
        self.scene
    }

    pub fn player(&self) -> Entity {
        self.world.resource::<PlayerIndex>().get(OWNER).unwrap()
    }

    pub fn member(&self, kind: MemberKind, config: u32) -> Entity {
        open_shen_world_group::member(&self.world, self.group, kind, ConfigId(config)).unwrap()
    }

    pub fn sent<M: Command>(&mut self) -> Vec<(Recipient, M)> {
        let pushed = self.world.resource_mut::<Outbox>().take();
        pushed
            .into_iter()
            .filter(|entry| entry.packet.kind() == M::KIND)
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
