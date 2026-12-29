//! A world from the real scene and group plugins, a test member builder and Lua probes.

use std::sync::Arc;

use open_shen_ecs::persist::{WorldRole, restore_player};
use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::Error;
use open_shen_lua::mlua::{Table, Value};
use open_shen_lua::{FlowPlatform, LuaError, SandboxSpec, ScriptCache, Vm, VmLimits, host};
use open_shen_proto::Command;
use open_shen_proto::game::VisionType;
use open_shen_resources::{
    AbilityConfigs, AbilityGroup, AbilityGroupTable, AbilityTables, AreaPolygon, AvatarTables,
    ChallengeCount, ChallengeCountEvent, ChallengeCountRow, ConfigAbility, ConstValueRow,
    ConstValues, DungeonChallengeRow, DungeonTables, EntityAbility, ItemTables, NpcBornGroups,
    RefreshPolicyRow, RefreshType, ResourcePack, SceneRow, SceneTables, Sites,
    Table as ResourceTable, WeatherAreaShape, WeatherAreaShapes, WeatherRow,
};
use open_shen_types::{
    AbilityHash, AvatarId, ConfigId, EntityCategory, EntityId, FightProp, GadgetId, GroupId, Guid,
    MonsterId, SceneId, SceneType, Uid, UnixMillis, Vec2, Vec3,
};
use open_shen_world_combat::{FightProps, KillHooks, Life, refresh};
use open_shen_world_scene::aoi::{
    LoadAnchor, Visibility, VisionLevel, VisionSpec, VisionTable, activate_view, set_anchor,
};
use open_shen_world_scene::authority::AuthorityRule;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::VisionContext;
use open_shen_world_scene::entity::{
    SpawnId, SpawnSpec as SceneSpawnSpec, Transform, spawn_entities,
};
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::{
    SceneLayout, SceneLayouts, SceneRoot, get_or_spawn_scene_of_kind,
};
use open_shen_world_scene::team::{CurrentAvatar, OnField};

use crate::challenge::mark::ChallengeMarked;
use crate::challenge::{ChallengeFinished, ChallengeId, ChallengeIndex, ChallengeStarted};
use crate::consts::{EventType, SANDBOX_TABLES};
use crate::event::{
    GroupEvent, GroupMonstersCleared, GroupTarget, GroupTriggerFired, GroupsReplaced,
    PlayerEnteredRegion, raise,
};
use crate::group::MemberKind;
use crate::group::variable::GroupVariableSet;
use crate::group::{FromGroup, GroupIndex, GroupKey, GroupOrigin};
use crate::load::{GroupLoadConfig, load_group};
use crate::records::{DeathKind, on_member_died};
use crate::scripts::vm::{CurrentCall, ScriptInputs, VmInstallers};
use crate::scripts::{MemberLevels, RowLevel, load_scene_scripts};
use crate::spawn::{MEET, MISS, MemberBuilders, RemoveMode, SpawnError, SpawnSource, SpawnSpec};
use crate::suite::ChestRecords;

pub(crate) const OWNER: Uid = Uid(1);
pub(crate) const BIG_WORLD: SceneId = SceneId(3);
/// A chest the treasure compasses mark.
pub(crate) const SOUGHT_GADGET: GadgetId = GadgetId(70211012);
pub(crate) const DUNGEON: SceneId = SceneId(1001);
/// The team ability group challenge 15's row grants.
pub(crate) const TEAM_GROUP: &str = "TeamAbility_Test_Challenge";
/// `TEAM_GROUP`'s one target ability, which the test pack has no config for.
pub(crate) const TEAM_GROUP_ABILITY: &str = "TeamAbility_Test_Challenge_Ability";
/// An avatar ability group whose one ability the test pack has a config for.
pub(crate) const SOURCE_GROUP: &str = "AvatarAbility_Test_Source";
pub(crate) const SOURCE_GROUP_ABILITY: &str = "AvatarAbility_Test_Source_Ability";
const START: UnixMillis = UnixMillis(1_700_000_000_000);
/// Big world weather area over x and z 0 to 300, raining.
///
/// `NEAR` in load tests is inside.
const RAINY_AREA: u32 = 10;

/// Scene 3: a 2 km square from the origin, one block, anchored at the origin.
pub(crate) const SCENE_3: &str = "
scene_config = {
    begin_pos = { x = 0.0, z = 0.0 },
    size = { x = 2000.0, z = 2000.0 },
    vision_anchor = { x = 0.0, z = 0.0 }
}
blocks = { 1 }
block_rects = { { min = { x = 0.0, z = 0.0 }, max = { x = 2000.0, z = 2000.0 } } }
";

/// What Lua probes and the test builder wrote, in order.
#[derive(Resource, Debug, Default)]
pub(crate) struct Log(pub Vec<String>);

/// On every member the test builder spawned.
#[derive(Component, Debug)]
pub(crate) struct TestMember;

/// What the test builder spawned a gadget with, `state` following `MemberBuilders::set_state`.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TestGadget {
    pub state: u32,
    pub route_id: Option<u32>,
    pub start_route: bool,
    pub flow_platform: Option<FlowPlatform>,
}

/// A gadget's owner, read by world-combat's `KillHooks::gadget_owner` hook.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct TestOwner(pub Entity);

#[derive(Resource)]
pub(crate) struct Recorded<E: Send + Sync + 'static>(pub Vec<E>);

impl<E: Send + Sync + 'static> Default for Recorded<E> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

fn record<E: Event + Clone>(world: &mut World, event: &E) {
    world
        .get_resource_or_init::<Recorded<E>>()
        .0
        .push(event.clone());
}

const TEST_PLUGIN: Plugin = Plugin {
    name: "test-world-group",
    api: 1,
    build: |r| {
        r.add(crate::PLUGIN);
        r.init_world(|world, _| {
            world.get_resource_or_init::<KillHooks>().gadget_owner =
                Some(|world, gadget| world.get::<TestOwner>(gadget).map(|owner| owner.0));
            world.insert_resource(MemberBuilders {
                spawn: test_spawn,
                revert: |world, entity, gadget| {
                    let line = format!("revert {} {entity}", gadget.config_id);
                    world.resource_mut::<Log>().0.push(line);
                    let state = gadget.state.and_then(|state| u32::try_from(state).ok());
                    test_set_state(world, entity, state.unwrap_or_default());

                    true
                },
                remove: test_remove,
                killable: test_killable,
                state: |world, entity| world.get::<TestGadget>(entity).map(|held| held.state),
                set_state: test_set_state,
                arrival_point: |_, _, index| (index == 2).then_some((40, 41)),
            });
        });

        r.on_event(record::<ChallengeFinished>);
        r.on_event(record::<ChallengeStarted>);
        r.on_event(record::<ChallengeMarked>);
        r.on_event(record::<GroupTriggerFired>);
        r.on_event(record::<GroupMonstersCleared>);
        r.on_event(record::<GroupsReplaced>);
        r.on_event(record::<PlayerEnteredRegion>);
        r.on_event(record::<GroupVariableSet>);
    },
};

fn test_spawn(world: &mut World, spec: &SpawnSpec) -> Result<Entity, SpawnError> {
    let (category, pos, kind) = match &spec.source {
        SpawnSource::Monster(script)
        | SpawnSource::ScriptMonster { script, .. }
        | SpawnSource::TideMonster { script, .. }
        | SpawnSource::PoolMonster(script) => (EntityCategory::Monster, script.pos, "monster"),
        SpawnSource::Gadget(script) => (EntityCategory::Gadget, script.pos, "gadget"),
        SpawnSource::Npc(script) => (EntityCategory::Npc, script.pos, "npc"),
        SpawnSource::Region(script) => (EntityCategory::Region, script.pos, "region"),
    };

    let scene_spec = SceneSpawnSpec {
        scene: spec.scene,
        category,
        transform: Transform { pos, rot: Vec3::ZERO },
        visibility: Visibility::Range(VisionLevel::Normal),
        authority: AuthorityRule::Host,
        id: SpawnId::Allocate,
    };

    let spawned = spawn_entities(world, vec![(Some(spec.entity), scene_spec)], MEET)?[0];
    world.entity_mut(spawned).insert(TestMember);
    if let SpawnSource::Gadget(script) = &spec.source {
        let gadget = TestGadget {
            state: script.state.unwrap_or_default() as u32,
            route_id: script.route_id,
            start_route: script.start_route,
            flow_platform: script.flow_platform,
        };
        world.entity_mut(spawned).insert(gadget);
    }

    let line = format!("spawn {kind} {}", spec.config_id);
    world.resource_mut::<Log>().0.push(line);
    if category == EntityCategory::Gadget {
        let evt = open_shen_lua::ScriptEvent {
            param1: spec.config_id.0.into(),
            ..Default::default()
        };
        let created = GroupEvent::new(EventType::GadgetCreate, GroupTarget::Group(spec.group), evt);
        raise(world, created);
    }

    Ok(spawned)
}

/// A living kill reports the death after the despawn, the order a real death pipeline uses.
fn test_remove(world: &mut World, entity: Entity, mode: RemoveMode) {
    let line = format!("remove {mode:?} {entity}");
    world.resource_mut::<Log>().0.push(line);
    let from = world.get::<FromGroup>(entity).copied();
    let killed = from.filter(|from| match mode {
        RemoveMode::KillIfAlive => test_killable(world, entity),
        RemoveMode::Kill => from.kind == MemberKind::Monster,
        RemoveMode::Silent | RemoveMode::Refresh => false,
    });
    if let Some(from) = killed.filter(|from| from.kind == MemberKind::Monster) {
        crate::challenge::on_monster_died(world, from);
    }

    open_shen_world_scene::entity::despawn_entities(world, &[entity], MISS);
    if let Some(from) = killed {
        on_member_died(world, entity, from, DeathKind::Killed);
    }
}

fn test_set_state(world: &mut World, entity: Entity, state: u32) {
    let Some(mut gadget) = world.get_mut::<TestGadget>(entity) else {
        return;
    };

    if gadget.state == state {
        return;
    }

    gadget.state = state;
    let config = world
        .get::<FromGroup>(entity)
        .map_or(0, |from| from.config_id.0);
    world
        .resource_mut::<Log>()
        .0
        .push(format!("state {config} {state}"));
}

/// No test gadget has HP, and it dies all the same.
fn test_killable(world: &World, entity: Entity) -> bool {
    world
        .get::<FromGroup>(entity)
        .is_some_and(|from| matches!(from.kind, MemberKind::Monster | MemberKind::Gadget))
}

/// Lua probes: `Record(context, tag)` logs `"<group> <tag>"`, `SetVar` writes a variable.
fn install_probes(vm: &mut Vm) -> Result<(), LuaError> {
    let lua = vm.lua();
    let probe =
        |error: Error| LuaError::Runtime { path: "probe".into(), message: error.to_string() };

    let record = lua
        .create_function(|_, (context, tag): (Table, String)| {
            let group: u32 = context.get("group_id")?;
            host(&context, |world: &mut World| {
                world.resource_mut::<Log>().0.push(format!("{group} {tag}"));
            })
        })
        .map_err(probe)?;
    vm.install_global("Record", Value::Function(record))?;
    let set_var = lua
        .create_function(|_, (context, name, value): (Table, String, i64)| {
            host(&context, |world: &mut World| {
                let group = world.resource::<CurrentCall>().group;
                crate::group::variable::set_variable(world, group, &name, value).is_ok()
            })
        })
        .map_err(probe)?;
    vm.install_global("SetVar", Value::Function(set_var))?;
    let refresh = lua
        .create_function(|_, (context, suite): (Table, u32)| {
            host(&context, |world: &mut World| {
                let group = world.resource::<CurrentCall>().group;
                let chest = ChestRecords::Keep;

                crate::suite::set_suite(world, group, suite, chest).is_ok()
            })
        })
        .map_err(probe)?;
    vm.install_global("SetSuite", Value::Function(refresh))?;
    let drop_extra = lua
        .create_function(|_, (context, suite): (Table, u32)| {
            host(&context, |world: &mut World| {
                let group = world.resource::<CurrentCall>().group;
                crate::suite::remove_extra_suite(world, group, suite).is_ok()
            })
        })
        .map_err(probe)?;
    vm.install_global("RemoveExtraSuite", Value::Function(drop_extra))?;
    let stop = lua
        .create_function(|_, (context, index, success): (Table, u32, u32)| {
            host(&context, |world: &mut World| {
                let group = world.resource::<CurrentCall>().group;
                let index = ChallengeIndex(index);

                crate::challenge::stop(world, group, index, success != 0).is_ok()
            })
        })
        .map_err(probe)?;
    vm.install_global("StopChallenge", Value::Function(stop))?;
    let begin = lua
        .create_function(
            |_, (context, index, id, params): (Table, u32, u32, Vec<u32>)| {
                host(&context, |world: &mut World| {
                    let group = world.resource::<CurrentCall>().group;
                    let (index, id) = (ChallengeIndex(index), ChallengeId(id));

                    crate::challenge::begin(world, group, index, id, params).is_ok()
                })
            },
        )
        .map_err(probe)?;
    vm.install_global("BeginChallenge", Value::Function(begin))?;
    let find_or_load = lua
        .create_function(|_, (context, id): (Table, u32)| {
            host(&context, |world: &mut World| {
                let scene = world.resource::<CurrentCall>().scene;
                crate::api::find_or_load_group(world, scene, GroupId(id)).is_some()
            })
        })
        .map_err(probe)?;

    vm.install_global("FindOrLoad", Value::Function(find_or_load))
}

pub(crate) struct Harness {
    pub world: World,
    registry: Arc<Registry>,
    tick: Schedule,
    react: Schedule,
    unread: Vec<Outbound>,
}

pub(crate) struct Setup<'a> {
    pub groups: &'a [(u32, Vec3, &'a str)],
    /// Extra keys of each block entry, by group id, as Lua text.
    pub entry_keys: &'a [(u32, &'a str)],
    pub replacements: &'a str,
    /// Scene 3's `scene3_vision_type_mutex.lua`.
    ///
    /// Empty is no file.
    pub vision_mutex: &'a str,
    pub limits: VmLimits,
    pub config: GroupLoadConfig,
    pub levels: MemberLevels,
    pub world: WorldKind,
    /// The layout begin, so the sight cells can sit apart from the load mesh's.
    pub layout_begin: Vec2,
    /// Scene 3's `SceneNpcBorn` groups and the suites their entries list.
    pub npc_born: &'a [(u32, &'a [u32])],
}

impl Default for Setup<'_> {
    fn default() -> Self {
        let mut levels = MemberLevels::default();
        for id in 1..100 {
            levels
                .monsters
                .insert(MonsterId(id), RowLevel::Level(VisionLevel::Normal));
            levels
                .gadgets
                .insert(GadgetId(id), RowLevel::Level(VisionLevel::Normal));
        }

        let normal = RowLevel::Level(VisionLevel::Normal);
        levels.gadgets.insert(SOUGHT_GADGET, normal);
        levels.sought.insert((MemberKind::Gadget, SOUGHT_GADGET.0));

        Self {
            groups: &[],
            entry_keys: &[],
            replacements: "replacements = {}",
            vision_mutex: "",
            limits: VmLimits::default(),
            config: GroupLoadConfig::default(),
            levels,
            world: WorldKind::Big,
            layout_begin: Vec2::new(0.0, 0.0),
            npc_born: &[],
        }
    }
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

fn pack(npc_born: &[(u32, &[u32])]) -> ResourcePack {
    let mut pack = ResourcePack::for_tests("7.2.0");
    let scenes = [(BIG_WORLD, SceneType::World), (DUNGEON, SceneType::Dungeon)]
        .map(|(id, scene_type)| SceneRow { id, scene_type, ..SceneRow::default() })
        .into_iter()
        .collect();
    let rain = WeatherRow {
        area_id: RAINY_AREA,
        weather_area_id: RAINY_AREA,
        scene_id: BIG_WORLD,
        default_climate: "CLIMATE_RAIN".to_owned(),
        is_default_valid: true,
        ..WeatherRow::default()
    };

    let corners = [(0.0, 0.0), (300.0, 0.0), (300.0, 300.0), (0.0, 300.0)];
    let road_points = corners.map(|(x, z)| Vec3::new(x, 0.0, z)).to_vec();
    let shape = WeatherAreaShape {
        polygon: AreaPolygon { road_points },
        ..WeatherAreaShape::default()
    };

    let areas = [(RAINY_AREA, shape)].into();
    let every_five_minutes = RefreshPolicyRow {
        id: 1,
        refresh_type: RefreshType::Interval,
        time: vec![300],
    };

    pack.set_scene(SceneTables {
        refresh_policies: ResourceTable::from_rows(
            "RefreshPolicyExcelConfigData.json",
            vec![every_five_minutes],
        )
        .unwrap(),
        scenes: ResourceTable::from_rows("SceneExcelConfigData.json", scenes).unwrap(),
        weathers: ResourceTable::from_rows("WeatherExcelConfigData.json", vec![rain]).unwrap(),
        weather_areas: [(BIG_WORLD, WeatherAreaShapes { areas })].into(),
        npc_born: [(BIG_WORLD, npc_born_groups(npc_born))].into(),
        ..SceneTables::default()
    });

    let source = ConfigAbility {
        name: SOURCE_GROUP_ABILITY.to_owned(),
        hash: AbilityHash::of(SOURCE_GROUP_ABILITY),
        is_dynamic: false,
        modifiers: Vec::new(),
        specials: Default::default(),
        sites: Sites::default(),
    };

    pack.set_ability(AbilityTables {
        configs: AbilityConfigs::from_configs("test", [source]).unwrap(),
        ..AbilityTables::default()
    });

    pack.set_avatar(AvatarTables {
        ability_groups: ability_groups(),
        ..AvatarTables::default()
    });

    let boss_countdown = ConstValueRow {
        name: "CONST_VALUE_MP_BOSS_CHEST_COUNT_DOWN_PARAM".to_owned(),
        value: vec!["40".to_owned(), "10".to_owned()],
    };
    pack.set_item(ItemTables {
        const_values: ConstValues::from_rows(
            "ConstValueExcelConfigData.json",
            vec![boss_countdown],
        )
        .unwrap(),
        ..ItemTables::default()
    });
    pack.set_dungeon(DungeonTables {
        challenges: ResourceTable::from_rows("DungeonChallengeConfigData.json", challenges())
            .unwrap(),
        challenge_counts: ResourceTable::from_rows("ChallengeCount.json", challenge_counts())
            .unwrap(),
        ..DungeonTables::default()
    });

    pack
}

fn npc_born_groups(groups: &[(u32, &[u32])]) -> NpcBornGroups {
    let suites = groups
        .iter()
        .map(|(group, suites)| (GroupId(*group), suites.iter().copied().collect()))
        .collect();
    NpcBornGroups { suites, ..NpcBornGroups::default() }
}

fn ability_groups() -> AbilityGroupTable {
    let group = |target_type: &str, ability: &str| AbilityGroup {
        target_type: target_type.to_owned(),
        target_abilities: vec![EntityAbility {
            ability_name: ability.to_owned(),
            ..EntityAbility::default()
        }],
    };
    let team = group("ABILITY_GROUP_TARGET_TEAM", TEAM_GROUP_ABILITY);
    let source = group("ABILITY_GROUP_TARGET_AVATAR", SOURCE_GROUP_ABILITY);

    AbilityGroupTable::from_files(vec![
        [
            (TEAM_GROUP.to_owned(), team),
            (SOURCE_GROUP.to_owned(), source),
        ]
        .into(),
    ])
}

/// Challenge rows by id: 1 timed kills with a record, then one per type or flag the tests start.
fn challenges() -> Vec<DungeonChallengeRow> {
    let row = |id, kind: &str| DungeonChallengeRow {
        id,
        challenge_type: kind.to_owned(),
        ..DungeonChallengeRow::default()
    };

    let mut timed = row(1, "CHALLENGE_KILL_COUNT_IN_TIME");
    timed.record_type = "CHALLENGE_RECORD_TYPE_IN_TIME".to_owned();
    let mut settles = row(6, "CHALLENGE_KILL_COUNT");
    settles.is_settle_when_all_related_player_exit_sight_as_child = true;
    let mut unsettled = row(14, "CHALLENGE_KILL_COUNT");
    unsettled.is_success_when_not_settled = true;
    let mut host_button = row(15, "CHALLENGE_KILL_COUNT");
    host_button.interrupt_button_type = "INTERRUPT_BUTTON_TYPE_HOST".to_owned();
    host_button.team_ability_group_list = vec![TEAM_GROUP.to_owned()];
    let mut trans_back = row(16, "CHALLENGE_KILL_COUNT");
    trans_back.interrupt_button_type = "INTERRUPT_BUTTON_TYPE_ALL".to_owned();
    trans_back.is_trans_back_when_interrupt = true;

    vec![
        timed,
        row(2, "CHALLENGE_KILL_COUNT"),
        row(3, "CHALLENGE_TRIGGER_COUNT"),
        row(4, "CHALLENGE_FATHER_SUCC_IN_TIME"),
        row(5, "CHALLENGE_LUA_COUNT"),
        settles,
        row(7, "CHALLENGE_ELEMENT_TRIAL"),
        row(8, "CHALLENGE_MONSTER_DAMAGE_COUNT"),
        row(9, "CHALLENGE_SURVIVE"),
        row(10, "CHALLENGE_DIE_LESS_IN_TIME"),
        row(11, "CHALLENGE_KILL_COUNT_FROZEN_LESS"),
        row(12, "CHALLENGE_GUARD_HP"),
        row(13, "CHALLENGE_SURVIVE_IN_TIME"),
        unsettled,
        host_button,
        trans_back,
        row(17, "CHALLENGE_ELEMENT_REACTION_COUNT"),
        row(18, "CHALLENGE_FREEZE_ENEMY_IN_TIME"),
        row(19, "CHALLENGE_CRYSTAL_ELEMENT_REACTION_COUNT"),
        row(20, "CHALLENGE_SWIRL_ELEMENT_REACTION_COUNT"),
        row(21, "CHALLENGE_SHEILD_ABSORB_DAMAGE_COUNT"),
        row(22, "CHALLENGE_TRIGGER_COUNT"),
        row(23, "CHALLENGE_LUA_COUNT"),
        row(24, "CHALLENGE_TRIGGER_COUNT"),
        row(25, "CHALLENGE_TRIGGER2_AVOID_TRIGGER1"),
    ]
}

/// What raises 22 to 25: the members of `challenge/count.rs`'s stub group 8, 41 to 43.
fn challenge_counts() -> Vec<ChallengeCountRow> {
    let count = |event, param, state| ChallengeCount {
        event,
        param,
        state,
        param_index: 1,
        other_group: None,
    };

    let gadget_died = count(ChallengeCountEvent::GadgetDie, 41, None);
    let entered_201 = count(ChallengeCountEvent::GadgetState, 42, Some(201));
    let monster_died = count(ChallengeCountEvent::MonsterDie, 43, None);
    let neighbour_gadget_died = ChallengeCount { other_group: Some(GroupId(9)), ..gadget_died };
    let gadget_died_succeeds = ChallengeCount { param_index: 0, ..gadget_died };
    let row = |challenge_id, counts: &[ChallengeCount]| ChallengeCountRow {
        challenge_id,
        counts: counts.to_vec(),
    };

    vec![
        row(22, &[gadget_died, entered_201]),
        row(23, &[monster_died]),
        row(24, &[neighbour_gadget_died]),
        row(25, &[gadget_died_succeeds, monster_died]),
    ]
}

fn sources(setup: &Setup) -> Vec<(String, Vec<u8>)> {
    let mut block = String::from("groups = {\n");
    for (id, pos, _) in setup.groups {
        let keys = setup
            .entry_keys
            .iter()
            .filter(|(group, _)| group == id)
            .map(|(_, keys)| format!(", {keys}"))
            .collect::<String>();
        block.push_str(&format!(
            "  {{ id = {id}, pos = {{ x = {}, y = {}, z = {} }}{keys} }},\n",
            pos.x, pos.y, pos.z
        ));
    }

    block.push('}');
    let mut files = vec![
        ("Scene/3/scene3.lua".to_owned(), SCENE_3.to_owned()),
        ("Scene/3/scene3_block1.lua".to_owned(), block.clone()),
        ("Scene/1001/scene1001.lua".to_owned(), SCENE_3.to_owned()),
        ("Scene/1001/scene1001_block1.lua".to_owned(), block),
        (
            "Scene/groups_replacement.lua".to_owned(),
            setup.replacements.to_owned(),
        ),
    ];
    if !setup.vision_mutex.is_empty() {
        let path = "Scene/3/scene3_vision_type_mutex.lua".to_owned();
        files.push((path, setup.vision_mutex.to_owned()));
    }

    for (id, _, source) in setup.groups {
        for scene in [3, 1001] {
            let path = format!("Scene/{scene}/scene{scene}_group{id}.lua");
            files.push((path, (*source).to_owned()));
        }
    }

    files
        .into_iter()
        .map(|(path, source)| (path, source.into_bytes()))
        .collect()
}

impl Harness {
    pub fn new(setup: Setup) -> Self {
        let cache = ScriptCache::preload(sources(&setup));
        let sandbox = SandboxSpec { constants: SANDBOX_TABLES.to_vec() };
        let mut startup = Vm::new(cache.clone(), &sandbox, VmLimits::default()).unwrap();
        let scripts = load_scene_scripts(
            &mut startup,
            &[BIG_WORLD, DUNGEON],
            &setup.levels,
            &table(),
            &setup.config,
        );
        let inputs = ScriptInputs { cache, limits: setup.limits };
        let mut registrar = Registrar::new();
        registrar.add(TEST_PLUGIN);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: OWNER,
            kind: setup.world,
            seed: 7,
            data: Arc::new(pack(setup.npc_born)),
            now: START,
        };

        let config = setup.config;
        let layout = SceneLayout {
            begin: setup.layout_begin,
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
            world.insert_resource(SceneLayouts(Arc::new(
                [(BIG_WORLD, layout), (DUNGEON, layout)].into(),
            )));
        });

        let mut harness = Self {
            world: parts.world,
            registry,
            tick: parts.tick,
            react: parts.react,
            unread: Vec::new(),
        };

        harness
            .registry
            .restore_player(
                &mut harness.world,
                OWNER,
                &SaveEnvelope::default(),
                WorldRole::Owner,
            )
            .unwrap();

        harness
    }

    pub fn registry(&self) -> &Arc<Registry> {
        &self.registry
    }

    pub fn big_world(&mut self) -> Entity {
        get_or_spawn_scene_of_kind(&mut self.world, BIG_WORLD, SceneKind::BigWorld).unwrap()
    }

    pub fn dungeon(&mut self) -> Entity {
        get_or_spawn_scene_of_kind(&mut self.world, DUNGEON, SceneKind::Dungeon).unwrap()
    }

    /// Scene 1001 spawned as a room instead of a dungeon.
    pub fn room(&mut self) -> Entity {
        get_or_spawn_scene_of_kind(&mut self.world, DUNGEON, SceneKind::Room).unwrap()
    }

    /// Scene 1001 spawned as a home exterior.
    ///
    /// Needs a `WorldKind::Home` setup.
    pub fn home(&mut self) -> Entity {
        get_or_spawn_scene_of_kind(&mut self.world, DUNGEON, SceneKind::HomeWorld).unwrap()
    }

    pub fn player(&self, uid: Uid) -> Entity {
        self.world.resource::<PlayerIndex>().get(uid).unwrap()
    }

    /// Scene membership with an active view and the load anchor at `pos`.
    pub fn enter(&mut self, uid: Uid, scene: Entity, pos: Vec3) -> Entity {
        let player = self.player(uid);
        let root = *self.world.get::<SceneRoot>(scene).unwrap();
        self.world.entity_mut(player).insert(ScenePresence {
            scene,
            scene_id: root.id,
            kind: root.kind,
        });

        activate_view(&mut self.world, player, None);
        set_anchor(&mut self.world, player, scene, pos);

        player
    }

    pub fn move_anchor(&mut self, uid: Uid, pos: Vec3) {
        let player = self.player(uid);
        let scene = self.world.get::<LoadAnchor>(player).unwrap().scene;
        set_anchor(&mut self.world, player, scene, pos);
        self.tick();
    }

    /// The player's avatar, seen by everyone in the scene, standing at `pos`.
    pub fn avatar(&mut self, uid: Uid, scene: Entity, pos: Vec3) -> Entity {
        let player = self.player(uid);
        let avatar = spawn_object(&mut self.world, player, Guid::new(uid, 1)).unwrap();
        let spec = SceneSpawnSpec {
            scene,
            category: EntityCategory::Avatar,
            transform: Transform { pos, rot: Vec3::ZERO },
            visibility: Visibility::Always,
            authority: AuthorityRule::Owner(uid),
            id: SpawnId::Allocate,
        };

        let vision = VisionContext { kind: VisionType::MEET, param: 0 };
        let avatar =
            spawn_entities(&mut self.world, vec![(Some(avatar), spec)], vision).unwrap()[0];
        let weapon_id = EntityId::new(EntityCategory::Weapon, 1).unwrap();
        // Without `Avatar`, leaving the scene despawns it as a plain entity.
        let marker = Avatar { avatar_id: AvatarId(10000007) };
        self.world.entity_mut(avatar).insert((
            marker,
            OnField { slot: 0, weapon_id },
            CurrentAvatar,
        ));
        activate_view(&mut self.world, player, None);

        avatar
    }

    /// The player's active team of living avatars on the field, the first one current.
    pub fn team(&mut self, uid: Uid, avatars: &[Entity]) {
        for (slot, avatar) in (0..).zip(avatars) {
            let avatar_id = AvatarId(u32::from(slot) + 1);
            let weapon_id = EntityId::new(EntityCategory::Weapon, avatar_id.0).unwrap();
            let field = OnField { slot, weapon_id };
            self.world
                .entity_mut(*avatar)
                .insert((Avatar { avatar_id }, Life::ALIVE, field));
        }

        let team = ActiveTeam { avatars: avatars.to_vec(), current: avatars[0] };
        let player = self.player(uid);
        self.world.entity_mut(player).insert(team);
    }

    /// World-combat's props with `hp` max HP, at full HP.
    pub fn give_hp(&mut self, entity: Entity, hp: f32) {
        let mut entry = self.world.entity_mut(entity);
        let mut props = FightProps::default();
        let mut sources = entry.entry::<PropSources>().or_default().into_mut();
        let base = PropMap(vec![(FightProp::BaseHp, hp)]);
        PropSources::set(&mut sources, PropSource::Base, base);
        refresh(&mut props, &sources);
        entry.insert(props);
    }

    pub fn walk(&mut self, entity: Entity, pos: Vec3) {
        self.world.get_mut::<Transform>(entity).unwrap().pos = pos;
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

    pub fn member(&self, group: Entity, kind: MemberKind, config: u32) -> Option<Entity> {
        crate::api::member(&self.world, group, kind, ConfigId(config))
    }

    pub fn kill(&mut self, member: Entity) {
        let from = *self.world.get::<FromGroup>(member).unwrap();
        crate::challenge::on_monster_died(&mut self.world, from);
        open_shen_world_scene::entity::despawn_entities(&mut self.world, &[member], MISS);
        on_member_died(&mut self.world, member, from, DeathKind::Killed);
        self.settle();
    }

    pub fn raise(&mut self, group: Entity, kind: EventType, evt: open_shen_lua::ScriptEvent) {
        raise(
            &mut self.world,
            GroupEvent::new(kind, GroupTarget::Group(group), evt),
        );
        self.settle();
    }

    pub fn log(&mut self) -> Vec<String> {
        std::mem::take(&mut self.world.resource_mut::<Log>().0)
    }

    pub fn events<E: Event + Clone>(&self) -> Vec<E> {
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
    pub fn advance(&mut self, by: std::time::Duration) {
        let step = std::time::Duration::from_secs(1);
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

    /// A fresh world with the owner restored from `envelope`.
    pub fn restore_owner(&self, envelope: &SaveEnvelope) -> (World, Entity) {
        let init = WorldInit {
            owner: OWNER,
            kind: WorldKind::Big,
            seed: 7,
            data: Arc::new(pack(&[])),
            now: START,
        };
        let mut world = self.registry.new_world(&init, &|_| {}).world;
        let owner = restore_player(
            &mut world,
            self.registry.persist(),
            OWNER,
            envelope,
            WorldRole::Owner,
        )
        .unwrap();

        (world, owner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_owner_logs_out_after_entering_with_an_avatar() {
        let mut harness = Harness::new(Setup::default());
        let scene = harness.big_world();
        harness.enter(OWNER, scene, Vec3::ZERO);
        let avatar = harness.avatar(OWNER, scene, Vec3::ZERO);

        harness
            .registry
            .extract_player(&mut harness.world, OWNER)
            .unwrap();

        assert!(harness.world.get::<OnField>(avatar).is_none());
    }
}
