//! Scene 3 from the real plugins, the owner standing in it, two groups, a probe.

use std::collections::BTreeMap;
use std::sync::Arc;

use open_shen_ecs::persist::WorldRole;
use open_shen_ecs::prelude::*;
use open_shen_feature_exploration::open_world::blossom::{
    Blossoms, Camp, RefreshRecord, STATE_IN_PROGRESS,
};
use open_shen_feature_exploration::open_world::group_link::{GroupLinks, LinkedBundle};
use open_shen_feature_exploration::open_world::hunting::{HuntingPair, OngoingHunt};
use open_shen_feature_exploration::open_world::regional_play::death_zone::DeathZones;
use open_shen_feature_exploration::open_world::regional_play::{self, DARK_PRESSURE_MAX};
use open_shen_lua::mlua::{Table, Value};
use open_shen_lua::{LuaError, SandboxSpec, ScriptCache, ScriptEvent, Vm, VmLimits, host};
use open_shen_proto::Command;
use open_shen_proto::game::{
    EnterSceneDoneReq, EnterSceneReadyReq, PostEnterSceneReq, SceneAvatarInfo, SceneInitFinishReq,
};
use open_shen_resources::{
    AbilityTables, AranaraCollectionRow, AranaraCollectionType, AvatarTables, BlossomCampRow,
    BlossomChestRow, BlossomDrop, BlossomRefreshRow, BlossomRefreshType, ConstValueRow,
    ConstValues, DeathZoneConfig, DropTables, ExplorationTables, GadgetRow, GadgetTables,
    GatherRow, GroupLinksBundleRow, HuntingClueGatherRow, HuntingClueMonsterRow, HuntingGroupRow,
    HuntingMonsterRow, HuntingPointType, ItemTables, MichiaeAntiErosionRow, MichiaeErosionAreaRow,
    MonsterRow, MonsterTables, NpcTables, RegionSearchCondRow, RegionSearchRow, RegionalPlayConfig,
    RegionalPlayConfigs, RegionalPlayType, RegionalPlayVar, RegionalPlayVarType, ResourcePack,
    SceneRow, SceneTables, Table as ResourceTable, WatcherTables, WeaponTables,
};
use open_shen_types::{
    AvatarId, ConfigId, DropId, FightProp, GadgetId, GroupId, Guid, MonsterId, SceneId, SceneType,
    Uid, UnixMillis, Vec2, Vec3,
};
use open_shen_world_combat::{FightProps, HpGuards, Life, refresh};
use open_shen_world_group::consts::{EventType, SANDBOX_TABLES};
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::find_group;
use open_shen_world_group::group::{GroupMembers, GroupOrigin, MemberKind};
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
/// Over groups 7 and 8.
///
/// `IDLE_BUNDLE` is over group 10, which has no script.
pub(crate) const LINK_BUNDLE: u32 = 20160112;
pub(crate) const IDLE_BUNDLE: u32 = 20160113;
const SCENE: SceneId = SceneId(3);
const GADGET: GadgetId = GadgetId(70_210_002);
/// Group 7's blossom chest gadget, config 702, outside every suite.
pub(crate) const CHEST_CONFIG: u32 = 702;
/// Group 7's outcrop, created by suite 2's `EVENT_GROUP_REFRESH`.
pub(crate) const OUTCROP_CONFIG: u32 = 703;
const CHEST_GADGET: GadgetId = GadgetId(70_210_106);
pub(crate) const BLOSSOM_CHEST: u32 = 1;
pub(crate) const BLOSSOM_DROP: DropId = DropId(5001);
/// Group 7 is a monster clue group too, two points for three clue rows.
pub(crate) const CLUE_POINTS: [Vec3; 2] = [Vec3::new(20.0, 0.0, 20.0), Vec3::new(30.0, 0.0, 20.0)];
const CLUE_SET: u32 = 1001;
pub(crate) const CLUE_MONSTER: u32 = 20001;
pub(crate) const OTHER_CLUE_MONSTERS: [u32; 2] = [20002, 20003];
const CLUE_MONSTER_ID: MonsterId = MonsterId(21_010_101);
/// `CONST_VALUE_CITY_REPUTATION_PARAM` slot 3.
pub(crate) const CLUE_AFFIX: u32 = 4043;
pub(crate) const GATHER_GROUP: GroupId = GroupId(9);
pub(crate) const GATHER_POINT: Vec3 = Vec3::new(20.0, 0.0, 30.0);
const GATHER_SET: u32 = 2001;
pub(crate) const GATHER_ID: u32 = 9130;
const GATHER_GADGET: GadgetId = GadgetId(70_520_023);
pub(crate) const FINAL_GROUP: GroupId = GroupId(10);
/// A monster clue group whose clue monster has no monster row, so its spawn fails.
pub(crate) const BROKEN_GROUP: GroupId = GroupId(11);
const BROKEN_SET: u32 = 1002;
pub(crate) const UNBROKEN_CLUE_MONSTER: u32 = 20005;
/// The bounty's `HuntingMonster` config id, its config id in the final group too.
pub(crate) const BOUNTY: u32 = 33009;
pub(crate) const BOUNTY_MONSTER: u32 = 22_110_301;
/// Searched by region search play 1001's search group.
pub(crate) const SEARCHED_REGION: u32 = 3_102_001;
/// Covers groups 7 and 8, where `CLOSED_ZONE` covers none.
pub(crate) const OPEN_ZONE: u32 = 330_101;
pub(crate) const CLOSED_ZONE: u32 = 330_111;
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
    { id = 9, pos = { x = 170, y = 0, z = 150 } },
    { id = 10, pos = { x = 180, y = 0, z = 150 } },
    { id = 11, pos = { x = 190, y = 0, z = 150 } },
    { id = 12, pos = { x = 200, y = 0, z = 150 } },
}";

/// Gadget 701 at the born point makes the owner a viewer, and finish and collected get recorded.
///
/// Its load refreshes a live camp to suite 2, whose refresh creates the outcrop 703, as a camp.
const GROUP_7: &str = r#"
gadgets = {
    { config_id = 701, gadget_id = 70210002, pos = { x = 10, y = 0, z = 10 }, rot = { x = 0, y = 0, z = 0 }, level = 1 },
    { config_id = 702, gadget_id = 70210106, pos = { x = 12, y = 0, z = 10 }, rot = { x = 0, y = 0, z = 0 }, level = 1 },
    { config_id = 703, gadget_id = 70210002, pos = { x = 14, y = 0, z = 10 }, rot = { x = 0, y = 0, z = 0 }, level = 1, persistent = true },
}
points = {
    { config_id = 711, pos = { x = 20, y = 0, z = 20 }, rot = { x = 0, y = 0, z = 0 } },
    { config_id = 712, pos = { x = 30, y = 0, z = 20 }, rot = { x = 0, y = 0, z = 0 } },
}
triggers = {
    { config_id = 100, name = "call", event = EventType.EVENT_LUA_NOTIFY, source = "", action = "action_call", trigger_count = 0 },
    { config_id = 101, name = "finish", event = EventType.EVENT_BLOSSOM_PROGRESS_FINISH, source = "", action = "action_finish", trigger_count = 0 },
    { config_id = 102, name = "collected", event = EventType.EVENT_ARANARA_COLLECTION_COLLECTED, source = "", action = "action_collected", trigger_count = 0 },
    { config_id = 103, name = "zone", event = EventType.EVENT_DEATH_ZONE_STATUS_CHANGE, source = "", action = "action_zone", trigger_count = 0 },
    { config_id = 104, name = "refreshed", event = EventType.EVENT_GROUP_REFRESH, source = "", action = "action_refreshed" },
    { config_id = 105, name = "loaded", event = EventType.EVENT_GROUP_LOAD, source = "", action = "action_loaded" },
}
init_config = { suite = 1 }
suites = {
    { gadgets = { 701 }, triggers = { "call", "finish", "collected", "zone", "loaded" }, rand_weight = 100 },
    { gadgets = { 701 }, triggers = { "call", "finish", "collected", "zone", "refreshed" }, rand_weight = 100 },
}
function action_loaded(context, evt)
    ScriptLib.RefreshBlossomGroup(context, { group_id = 0, suite = 2, exclude_prev = true })
end
function action_refreshed(context, evt)
    local operator = { [1] = 703 }
    local refresh_type = ScriptLib.GetBlossomRefreshTypeByGroupId(context, 7)
    Record(context, "refreshed " .. refresh_type)
    Record(context, ScriptLib.CreateGadget(context, { config_id = operator[refresh_type] }))
end
function action_finish(context, evt)
    Record(context, "finish " .. evt.param1 .. " " .. evt.param2 .. " " .. evt.param3 .. " " .. evt.uid)
end
function action_collected(context, evt)
    Record(context, "collected " .. evt.param1 .. " " .. evt.param2 .. " " .. evt.uid)
end
function action_zone(context, evt)
    Record(context, "zone " .. evt.param1 .. " " .. evt.param2 .. " " .. evt.uid)
end
"#;

const GROUP_8: &str = "init_config = { suite = 1 }\nsuites = { { rand_weight = 100 } }\n";

/// A hunting group: `param1` 1 records `RefreshHuntingClueGroup`, else the extra suites.
fn hunting_group(points: &[Vec3]) -> String {
    let points: String = points
        .iter()
        .zip(1..)
        .map(|(point, config_id)| {
            format!(
                "    {{ config_id = {config_id}, pos = {{ x = {}, y = {}, z = {} }}, \
                 rot = {{ x = 0, y = 0, z = 0 }} }},\n",
                point.x, point.y, point.z
            )
        })
        .collect();
    format!(
        r#"
points = {{
{points}}}
triggers = {{
    {{ config_id = 100, name = "call", event = EventType.EVENT_LUA_NOTIFY, source = "", action = "action_call", trigger_count = 0 }},
}}
init_config = {{ suite = 1 }}
suites = {{ {{ triggers = {{ "call" }}, rand_weight = 100 }} }}
function action_call(context, evt)
    if evt.param1 == 1 then
        Record(context, ScriptLib.RefreshHuntingClueGroup(context))
        return 0
    end
    local suites = ScriptLib.GetHuntingMonsterExtraSuiteIndexVec(context)
    Record(context, #suites)
    for _, suite in ipairs(suites) do
        Record(context, suite)
    end
end
"#
    )
}

/// Loaded with the camp in one pass, its gadgets as many as a dense teleport's group burst.
const CROWD_GROUP: GroupId = GroupId(12);
const CROWD_GADGETS: u32 = 900;

fn crowd_group() -> String {
    let gadgets: String = (1..=CROWD_GADGETS)
        .map(|config_id| {
            format!(
                "    {{ config_id = {config_id}, gadget_id = 70210002, \
                 pos = {{ x = 16, y = 0, z = 10 }}, rot = {{ x = 0, y = 0, z = 0 }}, level = 1 }},\n"
            )
        })
        .collect();
    let configs: Vec<String> = (1..=CROWD_GADGETS).map(|id| id.to_string()).collect();

    format!(
        "gadgets = {{\n{gadgets}}}\ninit_config = {{ suite = 1 }}\n\
         suites = {{ {{ gadgets = {{ {} }}, rand_weight = 100 }} }}\n",
        configs.join(", ")
    )
}

/// What `Record(context, value)` wrote, each value through `tostring`.
#[derive(Resource, Debug, Default)]
struct Log(Vec<String>);

const TEST_PLUGIN: Plugin = Plugin {
    name: "test-script-feature-exploration",
    api: 1,
    build: |r| {
        r.add(crate::PLUGIN);
        r.add(open_shen_script_world_gadget::PLUGIN);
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

fn exploration() -> ExplorationTables {
    let refresh = BlossomRefreshRow {
        id: REFRESH,
        city_id: 1,
        refresh_type: BlossomRefreshType::Scoin,
        blossom_chest_id: BLOSSOM_CHEST,
        drop_vec: vec![BlossomDrop { drop_id: BLOSSOM_DROP, ..BlossomDrop::default() }],
        ..BlossomRefreshRow::default()
    };

    let chest = BlossomChestRow {
        id: BLOSSOM_CHEST,
        resin: 20,
        refresh_type: BlossomRefreshType::Scoin,
        ..BlossomChestRow::default()
    };

    let camp = BlossomCampRow {
        id: CAMP,
        city_id: 1,
        refresh_type_vec: vec![1],
        new_group_vec: vec![CAMP_GROUP],
        finish_progress: 2,
        ..BlossomCampRow::default()
    };

    let collection = |id| AranaraCollectionRow { id, kind: AranaraCollectionType::CatalogV1 };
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

    let play = RegionSearchRow {
        id: 1001,
        search_group_id: 100_101,
        ..RegionSearchRow::default()
    };
    let search = RegionSearchCondRow {
        id: 1,
        group_id: 100_101,
        region_list: vec![SEARCHED_REGION],
        ..RegionSearchCondRow::default()
    };

    let zone = |id, is_default_open, group_list| DeathZoneConfig {
        id,
        is_default_open,
        group_list,
        ..DeathZoneConfig::default()
    };
    let zones = vec![
        zone(OPEN_ZONE, true, vec![CAMP_GROUP, OTHER_GROUP]),
        zone(CLOSED_ZONE, false, Vec::new()),
    ];

    let (regional_plays, michiae_anti_erosions, michiae_erosion_areas) = michiae();

    ExplorationTables {
        death_zones: ResourceTable::from_rows("death zones", zones).unwrap(),
        regional_plays,
        michiae_anti_erosions,
        michiae_erosion_areas,
        region_searches: ResourceTable::from_rows("region searches", vec![play]).unwrap(),
        region_search_conds: ResourceTable::from_rows("searches", vec![search]).unwrap(),
        group_link_bundles: ResourceTable::from_rows("bundles", bundles).unwrap(),
        aranara_collections: ResourceTable::from_rows("aranara", collections).unwrap(),
        blossom_camps: ResourceTable::from_rows("camps", vec![camp]).unwrap(),
        blossom_refreshes: ResourceTable::from_rows("refreshes", vec![refresh]).unwrap(),
        blossom_chests: ResourceTable::from_rows("chests", vec![chest]).unwrap(),
        ..hunting()
    }
}

fn hunting() -> ExplorationTables {
    let group = |group_id, point_type, ref_index| HuntingGroupRow {
        group_id,
        point_type,
        ref_index: vec![ref_index],
        ..HuntingGroupRow::default()
    };
    let groups = vec![
        group(CAMP_GROUP, HuntingPointType::Monster, CLUE_SET),
        group(GATHER_GROUP, HuntingPointType::Gather, GATHER_SET),
        group(FINAL_GROUP, HuntingPointType::Final, 0),
        group(BROKEN_GROUP, HuntingPointType::Monster, BROKEN_SET),
    ];

    let clue_monster = |config_id, is_clue_monster| HuntingClueMonsterRow {
        config_id,
        monster_group_id: CLUE_SET,
        monster_id: CLUE_MONSTER_ID,
        level: 1,
        is_clue_monster,
        ..HuntingClueMonsterRow::default()
    };
    let mut clue_monsters = vec![
        clue_monster(CLUE_MONSTER, true),
        clue_monster(OTHER_CLUE_MONSTERS[0], false),
        clue_monster(OTHER_CLUE_MONSTERS[1], false),
    ];
    clue_monsters.push(HuntingClueMonsterRow {
        config_id: 20004,
        monster_group_id: BROKEN_SET,
        monster_id: MonsterId(21_010_999),
        level: 1,
        is_clue_monster: true,
        ..HuntingClueMonsterRow::default()
    });
    clue_monsters.push(HuntingClueMonsterRow {
        config_id: UNBROKEN_CLUE_MONSTER,
        monster_group_id: BROKEN_SET,
        ..clue_monster(UNBROKEN_CLUE_MONSTER, false)
    });

    let clue_gather = HuntingClueGatherRow {
        config_id: 30001,
        gather_group_id: GATHER_SET,
        gather_id: GATHER_ID,
        is_clue_gather: true,
    };

    let bounty = HuntingMonsterRow {
        config_id: BOUNTY,
        monster_id: MonsterId(BOUNTY_MONSTER),
        level: 3,
        suite_id: vec![2, 3],
        ..HuntingMonsterRow::default()
    };

    ExplorationTables {
        hunting_groups: ResourceTable::from_rows("groups", groups).unwrap(),
        hunting_clue_monsters: ResourceTable::from_rows("clues", clue_monsters).unwrap(),
        hunting_clue_gathers: ResourceTable::from_rows("gathers", vec![clue_gather]).unwrap(),
        hunting_monsters: ResourceTable::from_rows("bounties", vec![bounty]).unwrap(),
        ..ExplorationTables::default()
    }
}

const MICHIAE_SCENE: SceneId = SceneId(7);

type MichiaeTables = (
    RegionalPlayConfigs,
    ResourceTable<MichiaeAntiErosionRow>,
    ResourceTable<MichiaeErosionAreaRow>,
);

/// The 3.4 Michiae Matsuri play over scene 7, a 300 crystal and dark pressure areas 0 and 1.
fn michiae() -> MichiaeTables {
    let var = |var_type, init_value| RegionalPlayVar {
        var_type,
        init_value,
        is_can_be_reset_after_respawn: false,
    };

    let play = RegionalPlayConfig {
        name: String::new(),
        play_type: RegionalPlayType::MichiaeMatsuri,
        bind_scene: MICHIAE_SCENE,
        ability_group_name_list: vec!["DynamicAbility_MichiaeMatsuri_Pressure".into()],
        is_team: true,
        var_list: vec![
            var(RegionalPlayVarType::MichiaeMatsuriDarkPressure, 0.0),
            var(RegionalPlayVarType::MichiaeMatsuriCrystalEnergy, 300.0),
        ],
        offering_id: 4,
        sgvs: Default::default(),
    };
    let plays = [("MichiaeMatsuri".to_owned(), play)].into();
    let anti = MichiaeAntiErosionRow {
        foundation_level: 0,
        crystal_energy_max_limit: 300.0,
        ..Default::default()
    };
    let area = |area_id| MichiaeErosionAreaRow { area_id, ..Default::default() };

    (
        RegionalPlayConfigs::new("plays", plays).unwrap(),
        ResourceTable::from_rows("anti erosions", vec![anti]).unwrap(),
        ResourceTable::from_rows("areas", vec![area(0), area(1)]).unwrap(),
    )
}

fn pack() -> ResourcePack {
    let mut pack = ResourcePack::for_tests("7.2.0");
    pack.set_ability(AbilityTables::default());
    pack.set_avatar(AvatarTables::default());
    pack.set_weapon(WeaponTables::default());
    pack.set_item(item_tables());
    pack.set_gadget(gadget_tables());
    pack.set_monster(monster_tables());
    pack.set_npc(NpcTables::default());
    pack.set_drops(DropTables::default());
    pack.set_watcher(WatcherTables::default());
    pack.set_exploration(exploration());
    pack.set_scene(scene_tables());

    pack
}

fn item_tables() -> ItemTables {
    let reputation = ConstValueRow {
        name: "CONST_VALUE_CITY_REPUTATION_PARAM".into(),
        value: ["2", "3", "", "4043", "", ""].map(String::from).to_vec(),
    };
    let dark_pressure = ConstValueRow {
        name: DARK_PRESSURE_MAX.into(),
        value: ["100", "100", "", "", "", ""].map(String::from).to_vec(),
    };

    ItemTables {
        const_values: ConstValues::from_rows("consts", vec![reputation, dark_pressure]).unwrap(),
        ..ItemTables::default()
    }
}

fn gadget_tables() -> GadgetTables {
    let gadget = |id, kind: &str| GadgetRow {
        id,
        gadget_type: kind.to_owned(),
        ..GadgetRow::default()
    };
    let gadgets = vec![
        gadget(GADGET, "Gadget"),
        gadget(CHEST_GADGET, "Chest"),
        gadget(GATHER_GADGET, "GatherObject"),
    ];
    let gather = GatherRow {
        point_type: GATHER_ID,
        gadget_id: GATHER_GADGET,
        ..GatherRow::default()
    };

    GadgetTables {
        gadgets: ResourceTable::from_rows("GadgetExcelConfigData.json", gadgets).unwrap(),
        gathers: ResourceTable::from_rows("GatherExcelConfigData.json", vec![gather]).unwrap(),
        ..GadgetTables::default()
    }
}

fn monster_tables() -> MonsterTables {
    let monster = |id| MonsterRow {
        id,
        monster_type: "MONSTER_ORDINARY".to_owned(),
        ..MonsterRow::default()
    };
    let monsters = vec![monster(CLUE_MONSTER_ID), monster(MonsterId(BOUNTY_MONSTER))];

    MonsterTables {
        monsters: ResourceTable::from_rows("MonsterExcelConfigData.json", monsters).unwrap(),
        ..MonsterTables::default()
    }
}

fn scene_tables() -> SceneTables {
    let scene = SceneRow {
        id: SCENE,
        scene_type: SceneType::World,
        ..SceneRow::default()
    };
    SceneTables {
        scenes: ResourceTable::from_rows("SceneExcelConfigData.json", vec![scene]).unwrap(),
        ..SceneTables::default()
    }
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
        ("Scene/3/scene3_group9.lua", hunting_group(&[GATHER_POINT])),
        (
            "Scene/3/scene3_group10.lua",
            hunting_group(&[Vec3::new(30.0, 0.0, 30.0)]),
        ),
        ("Scene/3/scene3_group11.lua", hunting_group(&CLUE_POINTS)),
        ("Scene/3/scene3_group12.lua", crowd_group()),
    ]
    .into_iter()
    .map(|(path, source)| (path.to_owned(), source.into_bytes()))
    .collect()
}

/// A fresh world with the real plugins and the owner restored in it.
fn owner_world(call: &str) -> (Arc<Registry>, World, Schedule) {
    let cache = ScriptCache::preload(sources(call));
    let sandbox = SandboxSpec { constants: SANDBOX_TABLES.to_vec() };
    let mut startup = Vm::new(cache.clone(), &sandbox, VmLimits::default()).unwrap();
    let levels = MemberLevels::default();
    let config = GroupLoadConfig::default();
    let scripts = load_scene_scripts(&mut startup, &[SCENE], &levels, &table(), &config);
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

    (registry, world, parts.react)
}

#[derive(PartialEq, Eq)]
enum Camped {
    No,
    Yes,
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
        Self::build(call, Camped::No)
    }

    /// As `new`, with group 7's camp live before any group loads and a crowd group loading with it.
    pub fn camped() -> Self {
        Self::build("", Camped::Yes)
    }

    fn build(call: &str, camped: Camped) -> Self {
        let (registry, world, react) = owner_world(call);
        let mut harness = Self {
            world,
            registry,
            react,
            group: Entity::PLACEHOLDER,
            unread: Vec::new(),
        };

        if camped == Camped::Yes {
            harness.put_camp();
        }
        harness.enter_scene();
        harness.load_groups(camped);
        harness.settle();
        harness.world.resource_mut::<Outbox>().take();

        harness
    }

    fn load_groups(&mut self, camped: Camped) {
        let scene = scene_entity(&self.world, SCENE).unwrap();
        self.group = load_group(&mut self.world, scene, CAMP_GROUP, GroupOrigin::Block).unwrap();
        for group in [OTHER_GROUP, GATHER_GROUP, FINAL_GROUP, BROKEN_GROUP] {
            load_group(&mut self.world, scene, group, GroupOrigin::Block).unwrap();
        }
        if camped == Camped::Yes {
            load_group(&mut self.world, scene, CROWD_GROUP, GroupOrigin::Block).unwrap();
        }
    }

    /// Logs in with one avatar and runs the four handshake requests.
    fn enter_scene(&mut self) {
        let player = self.owner();
        self.spawn_avatar(player);

        let login = LoginEnter { kind: LoginEnterKind::Fresh };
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

    fn spawn_avatar(&mut self, player: Entity) {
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
            Avatar { avatar_id: AvatarId(10000001) },
            AvatarSceneInfo(info),
            props,
            Life::ALIVE,
            HpGuards::default(),
        ));

        self.world
            .entity_mut(player)
            .insert(ActiveTeam { current: avatar, avatars: vec![avatar] });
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

    /// The owner holds the Michiae Matsuri play, as on entering scene 7.
    pub fn put_michiae(&mut self) {
        let owner = self.owner();
        regional_play::enter_scene(&mut self.world, owner, MICHIAE_SCENE, |_, _| {});
    }

    /// The owner's map as the login seeds it: `OPEN_ZONE` open, `CLOSED_ZONE` closed.
    pub fn put_death_zones(&mut self) {
        let zones = DeathZones(BTreeMap::from([(OPEN_ZONE, true), (CLOSED_ZONE, false)]));
        let owner = self.owner();
        self.world.entity_mut(owner).insert(zones);
    }

    pub fn links(&self) -> GroupLinks {
        let links = self.world.get::<GroupLinks>(self.owner());
        links.cloned().unwrap_or_default()
    }

    pub fn camp(&self) -> Camp {
        let blossoms = self.world.get::<Blossoms>(self.owner()).unwrap();
        blossoms.refreshes[&REFRESH].camps[&CAMP].clone()
    }

    /// A started chase of the bounty `BOUNTY`, the given group loaded for it.
    pub fn put_hunt(&mut self, group: GroupId) {
        let ref_index = match group {
            GATHER_GROUP => GATHER_SET,
            BROKEN_GROUP => BROKEN_SET,
            _ => CLUE_SET,
        };
        let hunt = OngoingHunt {
            pair: HuntingPair { refresh_id: 1, monster: BOUNTY },
            started: true,
            loaded_group: Some(group),
            ref_index,
            ..OngoingHunt::default()
        };
        let owner = self.owner();
        self.world.entity_mut(owner).insert(hunt);
    }

    pub fn group(&self, group: GroupId) -> Entity {
        let scene = scene_entity(&self.world, SCENE).unwrap();
        find_group(&self.world, scene, group).unwrap()
    }

    pub fn members(&self, group: Entity, kind: MemberKind) -> Vec<(ConfigId, Entity)> {
        let members = self.world.get::<GroupMembers>(group).unwrap();
        members.of_kind(kind).collect()
    }

    pub fn member(&self, group: Entity, kind: MemberKind, config: u32) -> Entity {
        let members = self.world.get::<GroupMembers>(group).unwrap();
        members.get(kind, ConfigId(config)).unwrap()
    }

    /// Raises `EVENT_LUA_NOTIFY` on group 7 from the owner and returns what it recorded.
    pub fn call(&mut self) -> Vec<String> {
        let group = self.group;
        self.notify(group, 0)
    }

    /// Runs a hunting group's `action_call`, `name` the binding it records.
    pub fn call_on(&mut self, group: GroupId, name: &str) -> Vec<String> {
        let param1 = i64::from(name == "RefreshHuntingClueGroup");
        let group = self.group(group);

        self.notify(group, param1)
    }

    fn notify(&mut self, group: Entity, param1: i64) -> Vec<String> {
        let evt = ScriptEvent { param1, uid: Some(OWNER), ..ScriptEvent::default() };
        let event = GroupEvent::new(EventType::LuaNotify, GroupTarget::Group(group), evt);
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
