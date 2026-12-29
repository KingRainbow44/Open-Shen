//! Scene 3 from the real plugins, the owner standing in it, one control group, a probe.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use open_shen_ecs::persist::WorldRole;
use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{Table, Value};
use open_shen_lua::{LuaError, SandboxSpec, ScriptCache, ScriptEvent, Vm, VmLimits, host};
use open_shen_proto::Command;
use open_shen_proto::game::{
    EnterSceneDoneReq, EnterSceneReadyReq, PostEnterSceneReq, SceneAvatarInfo, SceneInitFinishReq,
};
use open_shen_resources::{
    AbilityGroup, AbilityGroupTable, AbilityTables, ActivityTables, AvatarTables,
    CharAmusementLevelRow, CharAmusementStageRow, CharAmusementTables, ChessCardRow, ChessCardType,
    ChessLevelRow, ChessMapRow, ChessTables, CoinCollectSkillRow, DropTables, DungeonRow,
    DungeonTables, EntityAbility, FleurFairDungeonRow, GadgetRow, GadgetTables, GalleryRow,
    HideAndSeekMapRow, HideAndSeekTables, InstableSprayBuffRow, InstableSprayGachaRow,
    InstableSprayLevelRow, IrodoriChessGearRow, IrodoriChessMapRow, IrodoriChessTables, ItemTables,
    MonsterTables, MpPlayGroupRow, MpPlayReward, NpcTables, ResourcePack, SceneRow, SceneTables,
    Table as ResourceTable, WeaponTables,
};
use open_shen_types::{
    AvatarId, ConfigId, DropId, DungeonId, FightProp, GadgetId, GroupId, Guid, SceneId, SceneType,
    Uid, UnixMillis, Vec2, Vec3,
};
use open_shen_world_combat::{FightProps, HpGuards, Life, refresh};
use open_shen_world_dungeon::{DungeonDef, DungeonScene};
use open_shen_world_group::consts::{EventType, SANDBOX_TABLES};
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::GroupOrigin;
use open_shen_world_group::load::{GroupLoadConfig, load_group};
use open_shen_world_group::scripts::{MemberLevels, load_scene_scripts};
use open_shen_world_group::{ScriptInputs, VmInstallers};
use open_shen_world_play::multistage::char_amusement::CharAmusementContext;
use open_shen_world_play::multistage::chess::ChessReads;
use open_shen_world_play::multistage::fleur_fair::FleurFairReads;
use open_shen_world_play::multistage::irodori_chess::IrodoriChessContext;
use open_shen_world_scene::aoi::{VisionLevel, VisionSpec, VisionTable};
use open_shen_world_scene::enter::{LoginEnter, LoginEnterKind, begin_login_enter};
use open_shen_world_scene::scene::{SceneLayout, SceneLayouts, scene_entity};

pub(crate) const OWNER: Uid = Uid(1);
pub(crate) const GUEST: Uid = Uid(2);
pub(crate) const CONTROL_GROUP: GroupId = GroupId(9);
pub(crate) const SEAL: ConfigId = ConfigId(91);
/// Scene 3, a general gallery with group 9 as its control group and every ability group list.
pub(crate) const GENERAL: u32 = 1001;
/// A row without a control group, as the darts of 91401.
pub(crate) const UNCONTROLLED: u32 = 1002;
/// `GENERAL`'s `abilityGroupList`.
pub(crate) const START_GROUP: &str = "AbilityGroup_Test_Start";
/// `GENERAL`'s `teamAbilityGroupList`.
pub(crate) const TEAM_START_GROUP: &str = "AbilityGroup_Test_TeamStart";
/// `GENERAL`'s `selectableAbilityGroups`, by index.
pub(crate) const PICKS: [&str; 2] = ["AbilityGroup_Test_Pick0", "AbilityGroup_Test_Pick1"];
/// `GENERAL`'s only `selectableTeamAbilityGroupList` entry.
pub(crate) const TEAM_PICK: &str = "AbilityGroup_Test_TeamPick";
/// Scene 3, a luminance stone challenge scoring monster 7 at 100.
pub(crate) const LUMINANCE: u32 = 19001;
/// Scene 5 only.
pub(crate) const ELSEWHERE: u32 = 1003;
/// Scene 3, a handball target marker, as 7.2's 9001.
pub(crate) const HANDBALL: u32 = 9001;
/// Scene 3, a coin collect level, as 7.2's 33001.
pub(crate) const COIN_COLLECT: u32 = 33001;
/// Scene 3, an instable spray level, as 7.2's 46001 (whose own scene is 35910).
pub(crate) const INSTABLE_SPRAY: u32 = 46001;
/// Scene 3, char amusement level 9's football gallery.
pub(crate) const FOOTBALL: u32 = 28009;
/// Map 1001039's row, moved onto group 9 with no transport points.
pub(crate) const HIDE_MAP: u32 = 1_001_039;
/// A plain group 9 gadget outside its suite.
pub(crate) const FOUNDATION: ConfigId = ConfigId(93);
pub(crate) const CHESS_POINTS: u32 = 800;
pub(crate) const IRODORI_POINTS: u32 = 600;
/// Scene play 2's entry 2 names group 9 and pays gadget 93, `FOUNDATION`, as its general reward.
pub(crate) const SCENE_PLAY: u32 = 2;
/// Entry 2's world level 0 and 1 columns.
pub(crate) const SCENE_PLAY_DROPS: [DropId; 2] = [DropId(210_020_000), DropId(210_020_010)];
/// A `DUNGEON_THEATRE_MECHANICUS` row on scene 3, as 7.2's 7001.
const DUNGEON: DungeonId = DungeonId(7001);
const BIG_WORLD: SceneId = SceneId(3);
const SEAL_GADGET: GadgetId = GadgetId(70_210_001);
const PLAIN_GADGET: GadgetId = GadgetId(70_210_002);
const START: UnixMillis = UnixMillis(1_700_000_000_000);

/// Group 9: `EVENT_LUA_NOTIFY` runs `action_call`, the rest record.
///
/// A battle interrupt fails it.
const CONTROL_SCRIPT: &str = r#"
gadgets = {
    { config_id = 91, gadget_id = 70210001, pos = { x = 10, y = 0, z = 10 }, rot = { x = 0, y = 0, z = 0 }, level = 1 },
    { config_id = 92, gadget_id = 70210002, pos = { x = 12, y = 0, z = 10 }, rot = { x = 0, y = 0, z = 0 }, level = 1 },
    { config_id = 93, gadget_id = 70210002, pos = { x = 14, y = 0, z = 10 }, rot = { x = 0, y = 0, z = 0 }, level = 1 },
}
points = { { config_id = 901, pos = { x = 30, y = 5, z = 40 }, rot = { x = 0, y = 180, z = 0 } } }
triggers = {
    { config_id = 1, name = "call", event = EventType.EVENT_LUA_NOTIFY, source = "", action = "action_call", trigger_count = 0 },
    { config_id = 2, name = "stop", event = EventType.EVENT_GALLERY_STOP, source = "", action = "action_stop", trigger_count = 0 },
    { config_id = 3, name = "stage_start", event = EventType.EVENT_SCENE_MULTISTAGE_PLAY_STAGE_START, source = "", action = "action_stage", trigger_count = 0 },
    { config_id = 4, name = "stage_end", event = EventType.EVENT_SCENE_MULTISTAGE_PLAY_STAGE_END, source = "", action = "action_stage", trigger_count = 0 },
    { config_id = 5, name = "result", event = EventType.EVENT_SCENE_MP_PLAY_BATTLE_RESULT, source = "", action = "action_result", trigger_count = 0 },
    { config_id = 6, name = "interrupt", event = EventType.EVENT_SCENE_MP_PLAY_BATTLE_INTERRUPT, source = "", action = "action_interrupt", trigger_count = 0 },
}
init_config = { suite = 1 }
suites = { { gadgets = { 91, 92 }, triggers = { "call", "stop", "stage_start", "stage_end", "result", "interrupt" }, rand_weight = 100 } }
function action_stop(context, evt)
    Record(context, "stop " .. evt.param1 .. " " .. evt.param2 .. " " .. evt.param3)
end
function action_result(context, evt)
    local host = ScriptLib.GetScenePlayBattleHostUid(context, 0)
    Record(context, "result " .. evt.param3 .. " " .. ScriptLib.GetScenePlayBattleUidValue(context, 0, host, "circle_ptr"))
end
function action_interrupt(context, evt)
    Record(context, "interrupt " .. ScriptLib.FailScenePlayBattle(context, 0))
end
function action_stage(context, evt)
    Record(context, "stage " .. evt.type .. " " .. evt.param1 .. " " .. evt.param2 .. " " .. evt.param3 .. " " .. evt.source_name)
end
"#;

const SCENE_SCRIPT: &str = "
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
    name: "test-script-world-play",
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

fn vision_table() -> VisionTable {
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

fn galleries() -> Vec<GalleryRow> {
    let row = |id, gallery_type: &str, scene_id| GalleryRow {
        id,
        gallery_type: gallery_type.to_owned(),
        scene_id,
        control_group_id: CONTROL_GROUP,
        duration_secs: 60,
        ..GalleryRow::default()
    };
    let luminance = GalleryRow {
        param: vec![
            "7:100".to_owned(),
            "8:500".to_owned(),
            "300".to_owned(),
            String::new(),
        ],
        ..row(
            LUMINANCE,
            "GALLERY_TYPE_LUMINANCE_STONE_CHALLENGE",
            BIG_WORLD,
        )
    };
    let general = GalleryRow {
        ability_group_list: vec![START_GROUP.to_owned()],
        team_ability_group_list: vec![TEAM_START_GROUP.to_owned()],
        selectable_ability_groups: PICKS.map(str::to_owned).to_vec(),
        selectable_team_ability_group_list: vec![TEAM_PICK.to_owned()],
        ..row(GENERAL, "GALLERY_TYPE_GENERAL", BIG_WORLD)
    };

    vec![
        general,
        row(ELSEWHERE, "GALLERY_TYPE_GENERAL", SceneId(5)),
        GalleryRow {
            control_group_id: GroupId(0),
            ..row(UNCONTROLLED, "GALLERY_TYPE_GENERAL", BIG_WORLD)
        },
        luminance,
        row(HANDBALL, "GALLERY_TYPE_HANDBALL", BIG_WORLD),
        row(COIN_COLLECT, "GALLERY_TYPE_COIN_COLLECT", BIG_WORLD),
        row(INSTABLE_SPRAY, "GALLERY_TYPE_INSTABLE_SPRAY", BIG_WORLD),
        row(FOOTBALL, "GALLERY_TYPE_CHAR_AMUSE_FOOT_BALL", BIG_WORLD),
    ]
}

/// Stage 1 runs levels 9 (targets 35 and 75), 11 and 13 on galleries 28009, 28011 and 28013.
fn char_amusement() -> CharAmusementTables {
    let level = |level_id, gallery_id, trials: &[u32]| CharAmusementLevelRow {
        level_id,
        gallery_id,
        single_target: 35,
        mp_target: 75,
        trial_avatar_list: trials.to_vec(),
    };
    let stage = CharAmusementStageRow {
        stage_id: 1,
        day_index: 1,
        level_list: vec![9, 11, 13],
    };
    let levels = vec![
        level(9, 28009, &[6003, 6044]),
        level(11, 28011, &[6035]),
        level(13, 28013, &[]),
    ];

    CharAmusementTables {
        levels: ResourceTable::from_rows("levels", levels).unwrap(),
        stages: ResourceTable::from_rows("stages", vec![stage]).unwrap(),
        ..CharAmusementTables::default()
    }
}

fn hide_and_seek() -> HideAndSeekTables {
    let map = HideAndSeekMapRow {
        id: HIDE_MAP,
        gallery_id: 7055,
        group_id: CONTROL_GROUP,
        scene_id: BIG_WORLD,
        duration_list: vec![10, 70, 40, 240, 20],
        transport_point_list: Vec::new(),
        cond: Vec::new(),
    };
    HideAndSeekTables {
        maps: ResourceTable::from_rows("HideAndSeekMatchExcelConfigData.json", vec![map]).unwrap(),
        ..HideAndSeekTables::default()
    }
}

/// Coin collect skill 3 (both flags) and 4 (range only), instable spray buff 22, and
/// `INSTABLE_SPRAY`'s level of four buffs whose only gacha stage always draws three.
fn activity_tables() -> ActivityTables {
    let skill = |id, recharge_speed_faster| CoinCollectSkillRow {
        id,
        recharge_speed_faster,
        collect_range_bigger: true,
        ..CoinCollectSkillRow::default()
    };

    let buff = InstableSprayBuffRow {
        id: 22,
        sgv: "SGV_ELEC_BUFF".to_owned(),
        ability_group_name: String::new(),
    };

    let level = InstableSprayLevelRow {
        level_id: 101,
        gallery_id: INSTABLE_SPRAY,
        buff_id_list: vec![22, 23, 40, 33],
        buff_weight_list: vec![40, 40, 10, 10],
        trail_avatar_list: Vec::new(),
    };

    let gacha = InstableSprayGachaRow {
        stage: 1,
        stage_end_time: 40,
        buff_count_weight_list: vec![0, 0, 1, 0],
    };

    ActivityTables {
        coin_collect_skills: ResourceTable::from_rows(
            "CoinCollectSkillExcelConfigData.json",
            vec![skill(3, true), skill(4, false)],
        )
        .unwrap(),
        instable_spray_buffs: ResourceTable::from_rows(
            "InstableSprayBuffExcelConfigData.json",
            vec![buff],
        )
        .unwrap(),
        instable_spray_levels: ResourceTable::from_rows(
            "InstableSprayLevelExcelConfigData.json",
            vec![level],
        )
        .unwrap(),
        instable_spray_gacha: ResourceTable::from_rows("InstableSprayGacha.json", vec![gacha])
            .unwrap(),
        char_amusement: char_amusement(),
        hide_and_seek: hide_and_seek(),
        chess: chess(),
        irodori_chess: irodori_chess(),
        fleur_fair_dungeons: fleur_fair_sections(),
        ..ActivityTables::default()
    }
}

/// Fleur fair activity 2003's section 1: galleries 6006 and 6003, energy 100 of 500.
fn fleur_fair_sections() -> ResourceTable<FleurFairDungeonRow> {
    let section = FleurFairDungeonRow {
        id: 20031,
        activity_id: 2003,
        section_id: 1,
        dungeon_id: DUNGEON,
        energy_grade_list: vec![100],
        initial_energy: 100,
        energy_limit: 500,
        gallery_weights: vec![BTreeMap::from([(6006, 1)]), BTreeMap::from([(6003, 1)])],
        ability_groups: vec![vec![13]],
        ..FleurFairDungeonRow::default()
    };
    ResourceTable::from_rows("FleurFairDungeonExcelConfigData.json", vec![section]).unwrap()
}

/// `DUNGEON` plays Irodori chess map 1 from `IRODORI_POINTS`, and gadget 92's id is a tower gear's.
fn irodori_chess() -> IrodoriChessTables {
    let map = IrodoriChessMapRow {
        map_id: 1,
        dungeon_id: DUNGEON.0,
        init_building_points: IRODORI_POINTS,
        ..IrodoriChessMapRow::default()
    };
    let gear = IrodoriChessGearRow {
        gear_id: 1,
        gadget_id: 70210002,
        ..IrodoriChessGearRow::default()
    };

    IrodoriChessTables {
        maps: ResourceTable::from_rows("IrodoriChessMapExcelConfigData.json", vec![map]).unwrap(),
        gears: ResourceTable::from_rows("IrodoriChessGearExcelConfigData.json", vec![gear])
            .unwrap(),
        ..IrodoriChessTables::default()
    }
}

/// `DUNGEON` plays chess map 1, whose level 1 starts players at `CHESS_POINTS`.
fn chess() -> ChessTables {
    let map = ChessMapRow {
        chess_map_id: 1,
        dungeon_id: DUNGEON.0,
        ..ChessMapRow::default()
    };

    let level = ChessLevelRow {
        level: 1,
        initial_build: CHESS_POINTS,
        home_hp: 20,
        card_count: 1,
        fortune_list: vec![100, 0, 0],
        ..ChessLevelRow::default()
    };

    let card = ChessCardRow {
        id: 1,
        card_type: ChessCardType::Strengthen,
        need_chess_level: 1,
        card_count: 1,
        ..ChessCardRow::default()
    };

    let curse = ChessCardRow {
        id: 2,
        curse_weight: 100,
        need_chess_level: 1,
        ..ChessCardRow::default()
    };

    ChessTables {
        maps: ResourceTable::from_rows("ActivityChessMapExcelConfigData.json", vec![map]).unwrap(),
        levels: ResourceTable::from_rows("ActivityChessLevelExcelConfigData.json", vec![level])
            .unwrap(),
        cards: ResourceTable::from_rows("ActivityChessCardExcelConfigData.json", vec![card, curse])
            .unwrap(),
        ..ChessTables::default()
    }
}

/// Every test group, each with one target ability the test pack has no config for.
fn ability_groups() -> AbilityGroupTable {
    let names = [START_GROUP, TEAM_START_GROUP, PICKS[0], PICKS[1], TEAM_PICK];
    let groups = names.map(|name| {
        let group = AbilityGroup {
            target_type: "ABILITY_GROUP_TARGET_AVATAR".to_owned(),
            target_abilities: vec![EntityAbility {
                ability_name: format!("{name}_Ability"),
                ..EntityAbility::default()
            }],
        };
        (name.to_owned(), group)
    });

    AbilityGroupTable::from_files(vec![groups.into_iter().collect()])
}

fn pack() -> ResourcePack {
    let gadget = |id, gadget_type: &str| GadgetRow {
        id,
        gadget_type: gadget_type.to_owned(),
        ..GadgetRow::default()
    };

    let gadgets = vec![
        gadget(SEAL_GADGET, "SealGadget"),
        gadget(PLAIN_GADGET, "Gadget"),
    ];
    let scene = SceneRow {
        id: BIG_WORLD,
        scene_type: SceneType::World,
        ..SceneRow::default()
    };

    let mut pack = ResourcePack::for_tests("7.2.0");
    pack.set_ability(AbilityTables::default());
    pack.set_avatar(AvatarTables {
        ability_groups: ability_groups(),
        ..AvatarTables::default()
    });

    pack.set_weapon(WeaponTables::default());
    pack.set_item(ItemTables::default());
    pack.set_scene(SceneTables {
        scenes: ResourceTable::from_rows("SceneExcelConfigData.json", vec![scene]).unwrap(),
        ..SceneTables::default()
    });

    pack.set_gadget(GadgetTables {
        gadgets: ResourceTable::from_rows("GadgetExcelConfigData.json", gadgets).unwrap(),
        ..GadgetTables::default()
    });

    pack.set_monster(MonsterTables::default());
    pack.set_npc(NpcTables::default());
    pack.set_drops(DropTables::default());
    let dungeon = DungeonRow {
        id: DUNGEON,
        scene_id: BIG_WORLD,
        dungeon_type: "DUNGEON_THEATRE_MECHANICUS".to_owned(),
        ..DungeonRow::default()
    };

    let scene_play = MpPlayGroupRow {
        entry_id: SCENE_PLAY,
        play_id: SCENE_PLAY,
        activate_group_list: vec![CONTROL_GROUP],
        reward_group_id: CONTROL_GROUP,
        general_reward_config_id: FOUNDATION,
        center_pos_list: vec![10.0, 0.0, 10.0],
        center_radius: 250,
        prepare_secs: 20,
        resin_cost: 40,
        reward_vec: SCENE_PLAY_DROPS
            .map(|drop_id| MpPlayReward { drop_id, reward_preview: 0 })
            .to_vec(),
        ..MpPlayGroupRow::default()
    };

    pack.set_dungeon(DungeonTables {
        galleries: ResourceTable::from_rows("GalleryExcelConfigData.json", galleries()).unwrap(),
        dungeons: ResourceTable::from_rows("DungeonExcelConfigData.json", vec![dungeon]).unwrap(),
        mp_play_groups: ResourceTable::from_rows(
            "MpPlayGroupExcelConfigData.json",
            vec![scene_play],
        )
        .unwrap(),
        ..DungeonTables::default()
    });

    pack.set_activity(activity_tables());

    pack
}

fn sources(call: &str) -> Vec<(String, Vec<u8>)> {
    let group = format!("{CONTROL_SCRIPT}function action_call(context, evt)\n{call}\nend\n");
    [
        ("Scene/3/scene3.lua", SCENE_SCRIPT.to_owned()),
        (
            "Scene/3/scene3_block1.lua",
            "groups = { { id = 9, pos = { x = 10, y = 0, z = 10 } } }".to_owned(),
        ),
        ("Scene/3/scene3_group9.lua", group),
        (
            "Scene/groups_replacement.lua",
            "replacements = {}".to_owned(),
        ),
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
}

impl Harness {
    /// The owner at scene 3's born point, group 9 loaded, its `action_call` running `call`.
    pub fn new(call: &str) -> Self {
        let cache = ScriptCache::preload(sources(call));
        let sandbox = SandboxSpec {
            constants: [SANDBOX_TABLES, open_shen_world_gadget::SANDBOX_TABLES].concat(),
        };

        let mut startup = Vm::new(cache.clone(), &sandbox, VmLimits::default()).unwrap();
        let config = GroupLoadConfig {
            pass_every: Duration::from_secs(3600),
            ..GroupLoadConfig::default()
        };

        let scripts = load_scene_scripts(
            &mut startup,
            &[BIG_WORLD],
            &MemberLevels::default(),
            &vision_table(),
            &config,
        );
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
            world.insert_resource(vision_table());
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
        let mut harness = Self {
            world,
            registry,
            react: parts.react,
            group: Entity::PLACEHOLDER,
        };

        harness.enter_scene();
        let scene = scene_entity(&harness.world, BIG_WORLD).unwrap();
        harness.group =
            load_group(&mut harness.world, scene, CONTROL_GROUP, GroupOrigin::Block).unwrap();
        harness.settle();

        harness
    }

    /// Logs in with one avatar and runs the four handshake requests.
    fn enter_scene(&mut self) {
        let player = self.player();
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

        let login = LoginEnter { kind: LoginEnterKind::Fresh };
        begin_login_enter(&mut self.world, player, login).unwrap();
        let token = self
            .world
            .get::<open_shen_world_scene::enter::Entering>(player)
            .unwrap()
            .token
            .0;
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
            player: self.player(),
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

    /// `uid` restored into the owner's world, with no avatar and no scene.
    pub fn add_guest(&mut self, uid: Uid) -> Entity {
        self.registry
            .restore_player(
                &mut self.world,
                uid,
                &SaveEnvelope::default(),
                WorldRole::Guest,
            )
            .unwrap();

        self.world.resource::<PlayerIndex>().get(uid).unwrap()
    }

    pub fn player(&self) -> Entity {
        self.world.resource::<PlayerIndex>().get(OWNER).unwrap()
    }

    pub fn scene(&self) -> Entity {
        scene_entity(&self.world, BIG_WORLD).unwrap()
    }

    /// Stage 1's char amusement context for the owner on scene 3, as a dungeon entry leaves it.
    pub fn put_amusement_context(&mut self) {
        let data = self.world.resource::<GameData>().0.clone();
        let tables = &data.activity().char_amusement;
        let team = BTreeSet::from([OWNER]);
        let mut context = CharAmusementContext::new(tables, 1, &team).unwrap();
        context.assign_trial_avatars(tables, &mut WorldRng::from_seed(7));
        let scene = self.scene();
        self.world.entity_mut(scene).insert(context);
    }

    /// Scene 3 as the owner's mechanicus dungeon.
    pub fn make_dungeon(&mut self) {
        let def = DungeonDef::resolve(self.world.resource::<GameData>(), DUNGEON).unwrap();
        let scene = self.scene();
        self.world
            .entity_mut(scene)
            .insert(DungeonScene::new(def, OWNER, None));
    }

    /// `make_dungeon` with the owner on its team at chess level 1.
    pub fn make_chess_dungeon(&mut self) {
        self.world
            .insert_resource(ChessReads { level: |_, uid| (uid == OWNER).then_some(1) });
        self.make_dungeon();
        let scene = self.scene();
        let mut instance = self.world.get_mut::<DungeonScene>(scene).unwrap();
        instance.team = BTreeSet::from([OWNER]);
    }

    /// `make_dungeon` with the owner on its team, its opening fleur fair on section 1.
    pub fn make_fleur_fair_dungeon(&mut self) {
        self.world.insert_resource(FleurFairReads {
            section: |_, uid| (uid == OWNER).then_some((2003, 1)),
        });

        self.make_dungeon();
        let scene = self.scene();
        let mut instance = self.world.get_mut::<DungeonScene>(scene).unwrap();
        instance.team = BTreeSet::from([OWNER]);
    }

    /// `make_dungeon` with the owner alone on its team, entered with Irodori cards 7 and 9.
    pub fn make_irodori_dungeon(&mut self) {
        self.make_dungeon();
        let scene = self.scene();
        let mut instance = self.world.get_mut::<DungeonScene>(scene).unwrap();
        instance.team = BTreeSet::from([OWNER]);
        let context = IrodoriChessContext {
            card_ids: BTreeSet::from([7, 9]),
            level_id: 1,
            is_hard_map: false,
        };

        self.world.entity_mut(scene).insert(context);
    }

    /// Group 9's spawned gadget: 91 the seal, 92 plain, 93 the foundation outside the suite.
    pub fn gadget(&self, config_id: ConfigId) -> Entity {
        self.find_gadget(config_id).unwrap()
    }

    pub fn find_gadget(&self, config_id: ConfigId) -> Option<Entity> {
        open_shen_world_group::member(
            &self.world,
            self.group,
            open_shen_world_group::group::MemberKind::Gadget,
            config_id,
        )
    }

    /// Raises `EVENT_LUA_NOTIFY` on group 9 from `uid` and returns what it recorded.
    pub fn call_as(&mut self, uid: Option<Uid>) -> Vec<String> {
        let evt = ScriptEvent { uid, ..ScriptEvent::default() };
        let event = GroupEvent::new(EventType::LuaNotify, GroupTarget::Group(self.group), evt);
        raise(&mut self.world, event);
        self.settle();

        std::mem::take(&mut self.world.resource_mut::<Log>().0)
    }

    pub fn call(&mut self) -> Vec<String> {
        self.call_as(Some(OWNER))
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
